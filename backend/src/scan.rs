//! Finds Syncthing folders and reads their version directories.

use crate::{
    config::ScanEntry,
    index::{Index, UNKNOWN, Version},
    versions::{Tag, untag},
};
use jiff::tz::TimeZone;
use std::{
    fs, io,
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

/// Does not look inside a folder it has found: that would mean reading through
/// the synced files on every scan.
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
    /// Set when the version directory itself could not be read.
    pub error: Option<String>,
}

pub fn scan(versions_dir: &Path, tz: &TimeZone) -> ScanResult {
    let mut scanner = Scanner { tz, index: Index::default(), skipped: 0 };
    let error = match scanner.walk(versions_dir, "") {
        Ok(()) => None,
        // Normal for a folder with versioning off or nothing archived yet.
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => Some(format!("Cannot read {}: {}", versions_dir.display(), describe(&e))),
    };
    ScanResult { index: scanner.index.finish(), skipped: scanner.skipped, error }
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

struct Scanner<'a> {
    tz: &'a TimeZone,
    index: Index,
    skipped: usize,
}

enum Item {
    File(Version),
    Dir,
}

enum Entry {
    Item(String, Item),
    Ignored,
    Unreadable,
}

impl Scanner<'_> {
    /// Visits entries in the byte order of their full paths, which is what
    /// [`Index`] needs. Sorting a directory as `name/` achieves that without
    /// ever holding more than one directory's entries per level.
    fn walk(&mut self, dir: &Path, prefix: &str) -> io::Result<()> {
        let mut items: Vec<(String, Item)> = Vec::new();
        for entry in fs::read_dir(dir)? {
            match entry.map_or(Entry::Unreadable, |e| self.read(&e)) {
                Entry::Item(name, item) => items.push((name, item)),
                Entry::Ignored => {}
                Entry::Unreadable => self.skipped += 1,
            }
        }
        items.sort_by(|a, b| a.0.cmp(&b.0));

        let mut versions = Vec::new();
        let mut items = items.into_iter().peekable();
        while let Some((name, item)) = items.next() {
            match item {
                Item::Dir => {
                    let sub = format!("{prefix}{name}");
                    if self.walk(&dir.join(&name), &sub).is_err() {
                        self.skipped += 1;
                    }
                }
                Item::File(version) => {
                    versions.push(version);
                    if items.peek().is_none_or(|(next, _)| *next != name) {
                        if !self.index.push(prefix, &name, &mut versions) {
                            self.skipped += 1;
                        }
                        versions.clear();
                    }
                }
            }
        }
        Ok(())
    }

    fn read(&self, entry: &fs::DirEntry) -> Entry {
        let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
            return Entry::Unreadable;
        };
        if kind.is_dir() {
            return Entry::Item(name + "/", Item::Dir);
        }
        if !kind.is_file() {
            return Entry::Ignored; // symlinks and special files, as Syncthing does
        }
        let Ok(meta) = entry.metadata() else { return Entry::Unreadable };
        let (name, tag) = untag(&name);
        let version = match tag.to_unix(self.tz) {
            Some(replaced) => Version { tag, replaced, written: meta.mtime(), size: meta.len() },
            None => Version { tag: Tag::NONE, replaced: meta.mtime(), written: UNKNOWN, size: meta.len() },
        };
        Entry::Item(name, Item::File(version))
    }
}
