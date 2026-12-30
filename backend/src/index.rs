//! Compact in-memory list of the files in one folder and their versions.
//!
//! All paths share one string and all versions share one vector, so 100k
//! versions cost a few megabytes and no per-file allocations.

use crate::{conflicts::ConflictCopy, versions::Tag};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub tag: Tag,
    /// Unix time at which Syncthing moved this version away.
    pub replaced: i64,
    /// Unix time at which the content was written, or [`UNKNOWN`].
    pub written: i64,
    pub size: u64,
}

/// Trash can files keep only the time they were replaced.
pub const UNKNOWN: i64 = i64::MIN;

/// Files are sorted by path (byte order), and each file's versions oldest first.
#[derive(Default)]
pub struct Index {
    text: String,
    files: Vec<FileRecord>,
    versions: Vec<Version>,
    /// Numbers of the files that are conflict copies and exist.
    conflicts: Vec<u32>,
    pub bytes: u64,
}

#[derive(Clone, Copy)]
struct FileRecord {
    path: u32,
    path_len: u32,
    first: u32,
    count: u32,
    changed: i64,
    /// Whether the file existed when the folder was scanned.
    exists: bool,
}

/// One directory level: subdirectories with their file count, and file numbers.
pub struct Listing<'a> {
    pub dirs: Vec<(&'a str, usize)>,
    pub files: Vec<usize>,
}

impl Index {
    /// Adds a file that has versions, or exists since `arrived`, or both. Paths
    /// must come in sorted order. Returns false if the index is full, which takes
    /// 4 GB of paths.
    #[must_use]
    pub fn push(&mut self, dir: &str, name: &str, arrived: Option<i64>, versions: &mut Vec<Version>) -> bool {
        versions.sort_by_key(|v| (v.replaced, v.tag));
        // The same tag in the current and in the old naming style.
        versions.dedup_by_key(|v| v.tag);
        let (Ok(number), Ok(path), Ok(path_len), Ok(first), Ok(count)) = (
            u32::try_from(self.files.len()),
            u32::try_from(self.text.len()),
            u32::try_from(dir.len() + name.len()),
            u32::try_from(self.versions.len()),
            u32::try_from(versions.len()),
        ) else {
            return false;
        };
        let changed = versions.last().map(|v| v.replaced).or(arrived).unwrap_or(UNKNOWN);
        if arrived.is_some() && ConflictCopy::parse(name).is_some() {
            self.conflicts.push(number);
        }
        self.files.push(FileRecord { path, path_len, first, count, changed, exists: arrived.is_some() });
        self.text.push_str(dir);
        self.text.push_str(name);
        self.bytes += versions.iter().map(|v| v.size).sum::<u64>();
        self.versions.extend_from_slice(versions);
        debug_assert!(self.files.len() < 2 || self.path(self.files.len() - 2) < self.path(self.files.len() - 1));
        true
    }

    #[must_use]
    pub fn finish(mut self) -> Index {
        self.text.shrink_to_fit();
        self.files.shrink_to_fit();
        self.versions.shrink_to_fit();
        self.conflicts.shrink_to_fit();
        self
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn version_count(&self) -> usize {
        self.versions.len()
    }

    /// The files that are conflict copies and existed when the folder was scanned.
    pub fn conflicts(&self) -> impl ExactSizeIterator<Item = usize> {
        self.conflicts.iter().map(|file| *file as usize)
    }

    /// Whether the file existed when the folder was scanned.
    pub fn exists(&self, file: usize) -> bool {
        self.files[file].exists
    }

    pub fn path(&self, file: usize) -> &str {
        self.path_of(&self.files[file])
    }

    fn path_of(&self, record: &FileRecord) -> &str {
        &self.text[record.path as usize..][..record.path_len as usize]
    }

    /// Empty for a file that has not changed since it arrived.
    pub fn versions(&self, file: usize) -> &[Version] {
        let record = self.files[file];
        &self.versions[record.first as usize..][..record.count as usize]
    }

    /// When the newest version was replaced. For a file without versions, when it
    /// arrived.
    pub fn changed(&self, file: usize) -> i64 {
        self.files[file].changed
    }

    pub fn find(&self, path: &str) -> Option<usize> {
        self.files.binary_search_by(|r| self.path_of(r).cmp(path)).ok()
    }

    /// The number of files up to and including this path.
    pub fn count_up_to(&self, path: &str) -> usize {
        self.files.partition_point(|r| self.path_of(r) <= path)
    }

    /// Lists one directory, with or without files that no longer exist. `dir` has
    /// no trailing slash; the root is empty.
    pub fn list(&self, dir: &str, deleted: bool) -> Listing<'_> {
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let mut listing = Listing { dirs: Vec::new(), files: Vec::new() };
        let Range { start: mut file, end } = self.with_prefix(&prefix);
        while file < end {
            let path = self.path(file);
            if let Some(slash) = path[prefix.len()..].find('/') {
                let sub = &path[..=prefix.len() + slash];
                let next = file + self.count_with_prefix(file, sub);
                let count = self.files[file..next].iter().filter(|r| deleted || r.exists).count();
                if count > 0 {
                    listing.dirs.push((&sub[prefix.len()..sub.len() - 1], count));
                }
                file = next;
            } else {
                if deleted || self.files[file].exists {
                    listing.files.push(file);
                }
                file += 1;
            }
        }
        listing
    }

    /// The files whose path starts like this.
    pub fn with_prefix(&self, prefix: &str) -> Range<usize> {
        let start = self.files.partition_point(|r| self.path_of(r) < prefix);
        start..start + self.count_with_prefix(start, prefix)
    }

    /// Paths sharing a prefix are adjacent, so this is a binary search.
    fn count_with_prefix(&self, from: usize, prefix: &str) -> usize {
        self.files[from..].partition_point(|r| self.path_of(r).starts_with(prefix))
    }
}
