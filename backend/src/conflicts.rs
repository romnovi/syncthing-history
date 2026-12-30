//! Copies that Syncthing makes when a file was changed on two devices at once.
//!
//! The newer change wins. The other one is renamed to
//! `name.sync-conflict-YYYYMMDD-HHMMSS-DEVICE.ext`, and is an ordinary file from then
//! on. Little can be learned from that name: the time is local to whichever device
//! renamed the file, and `DEVICE` is the one whose change won.

use crate::{index::Index, versions::Tag};

const MARK: &str = ".sync-conflict-";
/// Starts the version id of a conflict copy.
const PREFIX: &str = "conflict-";
/// Length of the time in a name.
const TIME: usize = 15;

/// A name that Syncthing gave to a conflict copy.
#[derive(Debug, PartialEq, Eq)]
pub struct ConflictCopy {
    /// Path of the file that this is a copy of.
    pub original: String,
    /// Its version id, which is unique among the versions of that file.
    pub id: String,
    /// The first characters of the ID of the device whose change won.
    pub winner: Option<String>,
    /// When it was made, in the time zone of the device that did it.
    pub made: Tag,
}

impl ConflictCopy {
    /// Returns `None` for an ordinary file.
    pub fn parse(path: &str) -> Option<ConflictCopy> {
        let name = path.rfind('/').map_or(0, |slash| slash + 1);
        let mark = name + path[name..].rfind(MARK)?;
        let rest = &path[mark + MARK.len()..];
        let (label, extension) = rest.split_at(rest.find('.').unwrap_or(rest.len()));
        // The extension starts at the last dot of a name, so it cannot have another.
        let is_copy = is_label(label) && !extension[extension.len().min(1)..].contains('.');
        let made = Tag::parse(label.get(..TIME)?)?;
        let original = format!("{}{extension}", &path[..mark]);
        let winner = label.get(TIME + 1..).filter(|device| !device.is_empty()).map(Into::into);
        (is_copy && original.len() > name).then(|| ConflictCopy {
            original,
            id: format!("{PREFIX}{label}"),
            winner,
            made,
        })
    }
}

/// The time, and the first seven characters of a device's ID. Releases before 2017
/// left out the device, and it is empty if Syncthing does not know it.
fn is_label(text: &str) -> bool {
    let Some((time, device)) = text.split_at_checked(TIME) else { return false };
    let known = |id: &str| id.is_empty() || is_device(id);
    Tag::parse(time).is_some() && (device.is_empty() || device.strip_prefix('-').is_some_and(known))
}

/// Whether this is the short form of a device's ID.
pub fn is_device(id: &str) -> bool {
    id.len() == 7 && id.bytes().all(|b| matches!(b, b'A'..=b'Z' | b'2'..=b'7'))
}

/// The copies of a file that existed when the folder was scanned: their numbers in
/// the index, and their ids. `path` does not have to be in the index itself.
pub fn copies_of(index: &Index, path: &str) -> Vec<(usize, String)> {
    let name = path.rfind('/').map_or(0, |slash| slash + 1);
    let stem = path[name..].rfind('.').map_or(path, |dot| &path[..name + dot]);
    // They all start the same, so they are next to each other.
    let found = index.with_prefix(&format!("{stem}{MARK}")).filter(|file| index.exists(*file));
    found.filter_map(|f| ConflictCopy::parse(index.path(f)).filter(|c| c.original == path).map(|c| (f, c.id))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_the_names_of_syncthing() {
        // Made by Syncthing 2.2, except for the last two.
        for (copy, original, id) in [
            ("d/notes.sync-conflict-20261230-174542-POHDJWO.md", "d/notes.md", "conflict-20261230-174542-POHDJWO"),
            ("d.x/Makefile.sync-conflict-20261230-174542-POHDJWO", "d.x/Makefile", "conflict-20261230-174542-POHDJWO"),
            (".sync-conflict-20261230-174542-POHDJWO.bashrc", ".bashrc", "conflict-20261230-174542-POHDJWO"),
            ("a.tar.sync-conflict-20261230-174542-POHDJWO.gz", "a.tar.gz", "conflict-20261230-174542-POHDJWO"),
            ("old.sync-conflict-20150102-030405.txt", "old.txt", "conflict-20150102-030405"),
            ("unknown.sync-conflict-20261230-174542-.txt", "unknown.txt", "conflict-20261230-174542-"),
        ] {
            let winner = id.ends_with("POHDJWO").then(|| "POHDJWO".into());
            let made = Tag::parse(&id[PREFIX.len()..][..TIME]).unwrap();
            assert_eq!(
                ConflictCopy::parse(copy),
                Some(ConflictCopy { original: original.into(), id: id.into(), winner, made }),
                "{copy}"
            );
        }
    }

    #[test]
    fn leaves_other_names_alone() {
        for name in [
            "notes.md",
            "about.sync-conflict-files.md",
            "x.sync-conflict-20261330-174542-POHDJWO.md", // month 13
            "x.sync-conflict-20261230-174542-pohdjwo.md",
            "x.sync-conflict-20261230-174542-POHDJW.md",
            "x.sync-conflict-20261230-174542-POHDJWOX.md",
            "x.sync-conflict-20261230-174542-POHDJWO.tar.gz",
            "x.sync-conflict-20261230-17454é-POHDJWO.md",
            "x.sync-conflict-20261230-174542-POHDJWO/notes.md",
            "d/.sync-conflict-20261230-174542-POHDJWO",
            ".sync-conflict-",
            "",
        ] {
            assert_eq!(ConflictCopy::parse(name), None, "{name}");
        }
    }

    #[test]
    fn finds_the_copies_of_one_file() {
        let mut index = Index::default();
        let mut names = [
            "a.md",
            "a.sync-conflict-20260101-000000-AAAAAAA.md",
            "a.sync-conflict-20260102-000000-AAAAAAA.md",
            "a.sync-conflict-20260102-000000-AAAAAAA.txt",
            "a.sync-conflict-20260103-000000-AAAAAAA.md",
            "a.b.sync-conflict-20260101-000000-AAAAAAA.md",
            "ab.sync-conflict-20260101-000000-AAAAAAA.md",
        ];
        names.sort_unstable();
        for name in names {
            // One was deleted since.
            assert!(index.push("d/", name, (!name.contains("0103")).then_some(1), &mut Vec::new()));
        }
        let ids = |path| copies_of(&index, path).into_iter().map(|(_, id)| id).collect::<Vec<_>>();
        assert_eq!(ids("d/a.md"), ["conflict-20260101-000000-AAAAAAA", "conflict-20260102-000000-AAAAAAA"]);
        assert_eq!(ids("d/a.txt"), ["conflict-20260102-000000-AAAAAAA"], "the file itself is gone");
        assert_eq!(ids("d/a.b.md").len(), 1);
        assert_eq!((ids("d/a"), ids("a.md"), ids("")), (vec![], vec![], vec![]));
        assert_eq!(index.conflicts().len(), 5);
    }
}
