//! Compact in-memory list of the versions in one folder.
//!
//! All paths share one string and all versions share one vector, so 100k
//! versions cost a few megabytes and no per-file allocations.

use crate::versions::Tag;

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
    pub bytes: u64,
}

#[derive(Clone, Copy)]
struct FileRecord {
    path: u32,
    path_len: u32,
    first: u32,
    count: u32,
}

/// One directory level: subdirectories with their file count, and file numbers.
pub struct Listing<'a> {
    pub dirs: Vec<(&'a str, usize)>,
    pub files: Vec<usize>,
}

impl Index {
    /// Adds a file. Paths must arrive in sorted order. Returns false if the
    /// index is full, which takes 4 GB of paths.
    #[must_use]
    pub fn push(&mut self, dir: &str, name: &str, versions: &mut Vec<Version>) -> bool {
        versions.sort_by_key(|v| (v.replaced, v.tag));
        // The same tag in the current and in the old naming style.
        versions.dedup_by_key(|v| v.tag);
        let (Ok(path), Ok(path_len), Ok(first), Ok(count)) = (
            u32::try_from(self.text.len()),
            u32::try_from(dir.len() + name.len()),
            u32::try_from(self.versions.len()),
            u32::try_from(versions.len()),
        ) else {
            return false;
        };
        self.files.push(FileRecord { path, path_len, first, count });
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
        self
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn version_count(&self) -> usize {
        self.versions.len()
    }

    pub fn path(&self, file: usize) -> &str {
        self.path_of(&self.files[file])
    }

    fn path_of(&self, record: &FileRecord) -> &str {
        &self.text[record.path as usize..][..record.path_len as usize]
    }

    pub fn versions(&self, file: usize) -> &[Version] {
        let record = self.files[file];
        &self.versions[record.first as usize..][..record.count as usize]
    }

    /// The newest version. Every file in the index has at least one.
    pub fn latest(&self, file: usize) -> &Version {
        let record = self.files[file];
        &self.versions[record.first as usize + record.count as usize - 1]
    }

    pub fn find(&self, path: &str) -> Option<usize> {
        self.files.binary_search_by(|r| self.path_of(r).cmp(path)).ok()
    }

    /// Lists one directory. `dir` has no trailing slash; the root is empty.
    pub fn list(&self, dir: &str) -> Listing<'_> {
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let mut listing = Listing { dirs: Vec::new(), files: Vec::new() };
        let mut file = self.files.partition_point(|r| self.path_of(r) < prefix.as_str());
        let end = file + self.count_with_prefix(file, &prefix);
        while file < end {
            let path = self.path(file);
            if let Some(slash) = path[prefix.len()..].find('/') {
                let sub = &path[..=prefix.len() + slash];
                let count = self.count_with_prefix(file, sub);
                listing.dirs.push((&sub[prefix.len()..sub.len() - 1], count));
                file += count;
            } else {
                listing.files.push(file);
                file += 1;
            }
        }
        listing
    }

    /// Paths sharing a prefix are adjacent, so this is a binary search.
    fn count_with_prefix(&self, from: usize, prefix: &str) -> usize {
        self.files[from..].partition_point(|r| self.path_of(r).starts_with(prefix))
    }
}
