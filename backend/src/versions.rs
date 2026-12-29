//! Names of files inside `.stversions`.
//!
//! Simple and staggered versioning insert `~YYYYMMDD-HHMMSS` before the last
//! extension; old Syncthing releases appended it instead. Trash can versioning
//! keeps the name unchanged.

use jiff::{civil::DateTime, tz::TimeZone};

/// When a version was replaced, as written in its file name: local time with no
/// zone, packed as the decimal number `YYYYMMDDHHMMSS`. Kept in this form so it
/// always converts back to the exact file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tag(u64);

impl Tag {
    /// Marks a file without a tag (trash can versioning).
    pub const NONE: Tag = Tag(0);

    /// Parses exactly `YYYYMMDD-HHMMSS`, rejecting impossible dates.
    pub fn parse(text: &str) -> Option<Tag> {
        let bytes = text.as_bytes();
        if bytes.len() != 15 || bytes[8] != b'-' {
            return None;
        }
        let mut packed = 0;
        for (i, b) in bytes.iter().enumerate() {
            match b {
                b'0'..=b'9' => packed = packed * 10 + u64::from(b - b'0'),
                b'-' if i == 8 => {}
                _ => return None,
            }
        }
        let tag = Tag(packed);
        tag.civil().map(|_| tag)
    }

    fn civil(self) -> Option<DateTime> {
        let part = |div: u64| i8::try_from(self.0 / div % 100).ok();
        DateTime::new(
            i16::try_from(self.0 / 10_000_000_000).ok()?,
            part(100_000_000)?,
            part(1_000_000)?,
            part(10_000)?,
            part(100)?,
            part(1)?,
            0,
        )
        .ok()
    }

    /// Unix time of this tag in Syncthing's time zone.
    pub fn to_unix(self, tz: &TimeZone) -> Option<i64> {
        let zoned = tz.to_ambiguous_zoned_datetime(self.civil()?).compatible().ok()?;
        Some(zoned.timestamp().as_second())
    }

    /// The id used by the API: the tag text, or `trash` when there is none.
    pub fn id(self) -> String {
        if self == Tag::NONE {
            return "trash".into();
        }
        format!("{:08}-{:06}", self.0 / 1_000_000, self.0 % 1_000_000)
    }
}

/// Names a version of `path` may have on disk: the current style first, then the
/// one of old Syncthing releases. The reverse of [`untag`].
pub fn tagged_paths(path: &str, tag: Tag) -> Vec<String> {
    if tag == Tag::NONE {
        return vec![path.to_owned()];
    }
    let name = path.rfind('/').map_or(0, |slash| slash + 1);
    let old_style = format!("{path}~{}", tag.id());
    match path[name..].rfind('.') {
        Some(dot) => {
            let (stem, extension) = path.split_at(name + dot);
            vec![format!("{stem}~{}{extension}", tag.id()), old_style]
        }
        None => vec![old_style],
    }
}

/// Splits a file name from `.stversions` into the original name and its tag.
///
/// A name without a valid tag is a trash can file. That includes names that
/// merely contain a tilde, such as `a~b.txt`, which Syncthing's own version
/// list leaves out.
pub fn untag(name: &str) -> (String, Tag) {
    // Old style (`foo.txt~TAG`) and files without an extension (`Makefile~TAG`).
    if let Some((stem, tag)) = split_tag(name)
        && !stem.is_empty()
    {
        return (stem.to_owned(), tag);
    }
    // `foo~TAG.txt`, where the stem may be empty: `.bashrc` becomes `~TAG.bashrc`.
    if let Some(dot) = name.rfind('.')
        && let Some((stem, tag)) = split_tag(&name[..dot])
    {
        return (format!("{stem}{}", &name[dot..]), tag);
    }
    (name.to_owned(), Tag::NONE)
}

fn split_tag(text: &str) -> Option<(&str, Tag)> {
    let (stem, tag) = text.rsplit_once('~')?;
    Some((stem, Tag::parse(tag)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "20261229-101112";

    #[test]
    fn untags_like_syncthing() {
        for (file, original) in [
            ("notes~20261229-101112.md", "notes.md"),
            ("archive.tar~20261229-101112.gz", "archive.tar.gz"),
            ("~20261229-101112.bashrc", ".bashrc"),
            ("Makefile~20261229-101112", "Makefile"),
            ("foo.txt~20261229-101112", "foo.txt"),
            ("a~b~20261229-101112.txt", "a~b.txt"),
            ("Crème brûlée~20261229-101112.docx", "Crème brûlée.docx"),
            // The original name already contained something that looks like a tag.
            ("x~20200101-000000~20261229-101112.txt", "x~20200101-000000.txt"),
            (
                "n.sync-conflict-20260101-000000-ABCDEFG~20261229-101112.md",
                "n.sync-conflict-20260101-000000-ABCDEFG.md",
            ),
        ] {
            let (name, tag) = untag(file);
            assert_eq!((name.as_str(), tag.id().as_str()), (original, T), "{file}");
            let on_disk = tagged_paths(&format!("dir.d/{original}"), tag);
            assert!(on_disk.contains(&format!("dir.d/{file}")), "{file}: {on_disk:?}");
        }
    }

    #[test]
    fn keeps_untagged_names() {
        for file in [
            "notes.md",
            "a~b.txt",
            "backup~",
            "~",
            "~20261229-101112",
            "x~20261329-101112.txt", // month 13
            "x~20260230-101112.txt", // 30 February
            "x~20261229-251112.txt", // hour 25
            "x~2026122-9101112.txt",
            "x~20261229-1011123.txt",
            "x~20261229-10111é.txt",
        ] {
            assert_eq!(untag(file), (file.to_owned(), Tag::NONE), "{file}");
            assert_eq!(tagged_paths(file, Tag::NONE), [file]);
        }
    }

    #[test]
    fn converts_to_unix_time_in_the_given_zone() {
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        let unix = |tag| Tag::parse(tag).unwrap().to_unix(&berlin).unwrap();
        assert_eq!(unix("20260115-120000"), 1_768_474_800); // UTC+1
        assert_eq!(unix("20260715-120000"), 1_784_109_600); // UTC+2
        // Skipped and repeated hours at DST changes must still give a time.
        assert_eq!(unix("20260329-023000"), unix("20260329-033000"));
        assert_eq!(unix("20261025-023000") - unix("20261025-013000"), 3600);
        assert_eq!(Tag::NONE.to_unix(&berlin), None);
    }
}
