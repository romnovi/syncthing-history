//! Finds Syncthing folders, and lists their files and versions.

use crate::{
    config::ScanEntry,
    conflicts::ConflictCopy,
    files,
    ignore::Ignore,
    index::{Index, UNKNOWN, Version},
    versions::{Tag, untag},
};
use jiff::tz::TimeZone;
use std::{
    fs, io, mem,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

const VERSIONS_DIR: &str = ".stversions";
const MARKER: &str = ".stfolder";

#[derive(Debug, PartialEq, Eq)]
pub struct FolderPaths {
    pub name: String,
    pub live: PathBuf,
    pub versions: PathBuf,
}

/// Finds the folders for all `SCAN_DIRS` entries, plus messages for the user
/// about entries that could not be read or contained nothing.
pub fn discover(entries: &[ScanEntry], depth: usize) -> (Vec<FolderPaths>, Vec<String>) {
    let mut folders: Vec<FolderPaths> = Vec::new();
    let mut problems = Vec::new();
    for entry in entries {
        let base_name = || {
            entry.name.clone().unwrap_or_else(|| {
                let name = entry.dir.file_name().unwrap_or(entry.dir.as_os_str());
                name.to_string_lossy().into_owned()
            })
        };
        let mut found = Vec::new();
        if let Some(versions) = &entry.versions {
            if let Err(e) = fs::read_dir(versions) {
                problems.push(format!("Cannot read {}: {}", versions.display(), describe(&e)));
                continue;
            }
            if !has_entries(&entry.dir) {
                problems.push(format!(
                    "Cannot see any files in {}. Until that is fixed, deleted files cannot be recognised.",
                    entry.dir.display()
                ));
            }
            found.push(FolderPaths { name: base_name(), live: entry.dir.clone(), versions: versions.clone() });
        } else if is_folder(&entry.dir) {
            found.push(FolderPaths {
                name: base_name(),
                live: entry.dir.clone(),
                versions: entry.dir.join(VERSIONS_DIR),
            });
        } else if let Err(e) = fs::read_dir(&entry.dir) {
            problems.push(format!("Cannot read {}: {}", entry.dir.display(), describe(&e)));
            continue;
        } else {
            let prefix = entry.name.as_ref().map_or_else(String::new, |n| format!("{n}/"));
            let mut unreadable = Vec::new();
            search(&entry.dir, &prefix, depth, &mut found, &mut unreadable);
            if !unreadable.is_empty() {
                problems.push(format!(
                    "Cannot look into {} in {}. If a Syncthing folder is missing here, run the container as the \
                     same user as Syncthing.",
                    unreadable.join(", "),
                    entry.dir.display()
                ));
            } else if found.is_empty() {
                problems.push(format!("No Syncthing folders found in {}", entry.dir.display()));
            }
        }
        for mut folder in found {
            if folders.iter().any(|f| f.versions == folder.versions) {
                continue;
            }
            let name = folder.name.clone();
            let mut n = 2;
            while folders.iter().any(|f| f.name == folder.name) {
                folder.name = format!("{name} ({n})");
                n += 1;
            }
            folders.push(folder);
        }
    }
    (folders, problems)
}

/// False if a directory is missing, unreadable or empty. A synced folder always
/// contains at least Syncthing's marker, so an empty one is a mount gone wrong.
pub fn has_entries(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

fn is_folder(dir: &Path) -> bool {
    dir.join(VERSIONS_DIR).is_dir() || dir.join(MARKER).exists()
}

/// Does not look inside a folder it has found. To the outer folder, the files of
/// a folder in it are ordinary files.
fn search(dir: &Path, prefix: &str, depth: usize, found: &mut Vec<FolderPaths>, unreadable: &mut Vec<String>) {
    if depth == 0 {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            // Every ext4 disk has a private `lost+found` directory.
            if e.kind() == io::ErrorKind::PermissionDenied && !dir.ends_with("lost+found") {
                unreadable.push(prefix.trim_end_matches('/').to_owned());
            }
            return;
        }
    };
    let mut dirs: Vec<_> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    dirs.sort();
    for (name, path) in dirs {
        let name = format!("{prefix}{name}");
        if is_folder(&path) {
            found.push(FolderPaths { name, versions: path.join(VERSIONS_DIR), live: path });
        } else {
            search(&path, &format!("{name}/"), depth - 1, found, unreadable);
        }
    }
}

pub struct ScanResult {
    pub index: Index,
    /// Entries left out: unreadable, or with a name that is not valid UTF-8.
    pub skipped: usize,
    /// Set when the folder, its version directory or its ignore patterns could not be read.
    pub error: Option<String>,
}

pub fn scan(paths: &FolderPaths, tz: &TimeZone) -> ScanResult {
    let (ignore, problem) = match Ignore::load(&paths.live) {
        Ok(ignore) => (ignore, None),
        Err(e) => (Ignore::default(), Some(format!("Ignored files are listed too, because of a problem in {e}"))),
    };
    let mut scanner = Scanner { paths, tz, ignore, index: Index::default(), skipped: 0 };
    let mut items = Vec::new();
    let mut error = None;
    for tree in [Tree::Versions, Tree::Live] {
        match scanner.read_dir(tree, "", &mut items) {
            Ok(()) => {}
            // Normal for a folder with versioning off or nothing archived yet.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                error.get_or_insert(format!("Cannot read {}: {}", scanner.root(tree).display(), describe(&e)));
            }
        }
    }
    scanner.add(items, "");
    ScanResult { index: scanner.index.finish(), skipped: scanner.skipped, error: error.or(problem) }
}

fn describe(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => {
            "permission denied. Run the container as the same user as Syncthing (user: \"UID:GID\")".into()
        }
        io::ErrorKind::NotFound => "it does not exist. Check the volume mount".into(),
        _ => error.to_string(),
    }
}

/// The two places with files: the synced folder, and the versions kept of it.
#[derive(Clone, Copy)]
enum Tree {
    Live,
    Versions,
}

struct Scanner<'a> {
    paths: &'a FolderPaths,
    tz: &'a TimeZone,
    ignore: Ignore,
    index: Index,
    skipped: usize,
}

enum Item {
    Version(Version),
    /// The current file, with the time it arrived.
    Current(i64),
    Dir(Tree),
}

enum Entry {
    Item(String, Item),
    Ignored,
    Unreadable,
}

impl Scanner<'_> {
    fn root(&self, tree: Tree) -> &Path {
        match tree {
            Tree::Live => &self.paths.live,
            Tree::Versions => &self.paths.versions,
        }
    }

    fn read_dir(&mut self, tree: Tree, dir: &str, items: &mut Vec<(String, Item)>) -> io::Result<()> {
        for entry in fs::read_dir(self.root(tree).join(dir))? {
            match entry.map_or(Entry::Unreadable, |e| self.read(tree, &e)) {
                // Versions too: they are from before the file was ignored.
                Entry::Item(name, _) if self.ignore.leaves_out(&format!("{dir}{name}")) => {}
                Entry::Item(name, item) => items.push((name, item)),
                Entry::Ignored => {}
                Entry::Unreadable => self.skipped += 1,
            }
        }
        Ok(())
    }

    /// Adds one directory, given its entries from both trees. Goes through them
    /// in the byte order of their full paths, which is what [`Index`] needs.
    /// Sorting a directory as `name/` achieves that without ever holding more
    /// than one directory's entries per level.
    fn add(&mut self, mut items: Vec<(String, Item)>, prefix: &str) {
        items.sort_by(|a, b| a.0.cmp(&b.0));
        let (mut arrived, mut versions, mut inside) = (None, Vec::new(), Vec::new());
        let mut items = items.into_iter().peekable();
        while let Some((name, item)) = items.next() {
            match item {
                Item::Version(version) => versions.push(version),
                Item::Current(time) => arrived = Some(time),
                Item::Dir(tree) => {
                    if self.read_dir(tree, &format!("{prefix}{name}"), &mut inside).is_err() {
                        self.skipped += 1;
                    }
                }
            }
            if items.peek().is_some_and(|(next, _)| *next == name) {
                continue;
            }
            if name.ends_with('/') {
                self.add(mem::take(&mut inside), &format!("{prefix}{name}"));
            } else {
                if !self.index.push(prefix, &name, arrived.take(), &mut versions) {
                    self.skipped += 1;
                }
                versions.clear();
            }
        }
    }

    fn read(&self, tree: Tree, entry: &fs::DirEntry) -> Entry {
        let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
            return Entry::Unreadable;
        };
        // The versions may be in the folder under another name.
        if matches!(tree, Tree::Live) && (is_internal(&name) || entry.path() == self.paths.versions) {
            return Entry::Ignored;
        }
        if kind.is_dir() {
            return Entry::Item(name + "/", Item::Dir(tree));
        }
        if !kind.is_file() {
            return Entry::Ignored; // symlinks and special files, as Syncthing does
        }
        let Ok(meta) = entry.metadata() else { return Entry::Unreadable };
        if matches!(tree, Tree::Live) {
            // Syncthing keeps the time a file was written, so only the file system
            // knows when it got here. If it does not, the time of writing has to do.
            let arrived = files::created(&entry.path()).unwrap_or(meta.mtime());
            let arrived = match ConflictCopy::parse(&name).and_then(|copy| copy.made.to_unix(self.tz)) {
                Some(made) => conflict_time(arrived, made, meta.ctime()),
                None => arrived,
            };
            return Entry::Item(name, Item::Current(arrived));
        }
        let (name, tag) = untag(&name);
        let version = match tag.to_unix(self.tz) {
            Some(replaced) => Version { tag, replaced, written: meta.mtime(), size: meta.len() },
            None => Version { tag: Tag::NONE, replaced: meta.mtime(), written: UNKNOWN, size: meta.len() },
        };
        Entry::Item(name, Item::Version(version))
    }
}

/// When a conflict arose here. If this device made the copy, it renamed the file, which
/// is as old as before. The time in the name is then right. If another device did, that
/// can be in another time zone, but never after the last change to the file's entry.
fn conflict_time(arrived: i64, made: i64, entry_changed: i64) -> i64 {
    made.min(entry_changed).max(arrived)
}

/// Syncthing's own files, and downloads that are not complete yet.
fn is_internal(name: &str) -> bool {
    matches!(name, VERSIONS_DIR | MARKER | ".stignore")
        || name.starts_with(".syncthing.")
        || name.starts_with("~syncthing~")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicts_are_dated_when_they_arose() {
        // Made here from an old file, and received from a device whose clock is ahead or behind.
        assert_eq!(conflict_time(1000, 5000, 5001), 5000);
        assert_eq!(conflict_time(5000, 9000, 5001), 5001);
        assert_eq!(conflict_time(5000, 2000, 5001), 5000);
    }
}
