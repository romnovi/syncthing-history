//! Searches inside files and all their versions. There is no index of their text,
//! so this reads every one of them, in portions that take a moment each. The browser asks for one after
//! the other, which gives it progress, and a search ends when it stops asking.

use crate::{
    query::{lowercase, words},
    store::{Folder, Snapshot},
    text,
    versions::Tag,
};
use std::{
    fmt,
    fs::File,
    io::Read,
    iter,
    str::FromStr,
    time::{Duration, Instant},
};

const PORTION: Duration = Duration::from_millis(400);
const MAX_MATCHES: usize = 100;
/// Enough to recognise most images, archives and the like without reading them whole.
const START: u64 = 8 * 1024;

/// A file with a line that contains all words.
pub struct Match {
    pub folder: usize,
    pub file: usize,
    /// The newest version with such a line; `None` for the current file.
    pub version: Option<Tag>,
    /// Counted from 1.
    pub line: usize,
    /// The line, or the part of it around the first word.
    pub text: String,
}

/// The last file of a portion. Files that come or go before the next portion
/// do not move it.
#[derive(Debug, PartialEq, Eq)]
pub struct Position {
    folder: usize,
    path: String,
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.folder, self.path)
    }
}

impl FromStr for Position {
    type Err = ();
    fn from_str(s: &str) -> Result<Position, ()> {
        let (folder, path) = s.split_once(':').ok_or(())?;
        Ok(Position { folder: folder.parse().map_err(drop)?, path: path.to_owned() })
    }
}

#[derive(Default)]
pub struct Portion {
    pub matches: Vec<Match>,
    /// How many files were searched, together with all earlier portions.
    pub searched: usize,
    pub total: usize,
    pub next: Option<Position>,
}

pub fn search(
    snapshot: &Snapshot,
    folder: Option<usize>,
    text: &str,
    after: Option<&Position>,
    max_bytes: u64,
) -> Portion {
    let started = Instant::now();
    let words = words(text);
    let mut portion = Portion::default();
    if words.is_empty() {
        return portion;
    }
    for (f, data) in snapshot.folders.iter().enumerate() {
        if folder.is_some_and(|wanted| wanted != f) {
            continue;
        }
        let count = data.index.file_count();
        portion.total += count;
        let first = match after {
            Some(position) if f < position.folder => count,
            Some(position) if f == position.folder => data.index.count_up_to(&position.path),
            _ => 0,
        };
        portion.searched += first;
        if portion.next.is_some() {
            continue; // only counts the files that are left
        }
        for file in first..count {
            if let Some((version, line, text)) = search_file(data, file, &words, max_bytes) {
                portion.matches.push(Match { folder: f, file, version, line, text });
            }
            portion.searched += 1;
            if portion.matches.len() == MAX_MATCHES || started.elapsed() >= PORTION {
                portion.next = Some(Position { folder: f, path: data.index.path(file).to_owned() });
                break;
            }
        }
    }
    portion
}

/// Looks at the current file and then at its versions, newest first, until one
/// has a line with all words.
fn search_file(folder: &Folder, file: usize, words: &[String], max_bytes: u64) -> Option<(Option<Tag>, usize, String)> {
    let path = folder.index.path(file);
    let versions = folder.index.versions(file).iter().rev();
    let versions = versions.map(|v| (Some(v.tag), folder.open_version(path, v.tag)));
    iter::once((None, folder.open_live(path))).chain(versions).find_map(|(version, opened)| {
        let (handle, size) = opened.ok()?;
        let (line, text) = find(&read(handle, size, max_bytes)?, words)?;
        Some((version, line, text))
    })
}

/// Returns `None` for files that are not text, too large or not readable.
fn read(mut file: File, size: u64, max_bytes: u64) -> Option<String> {
    if size > max_bytes {
        return None;
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    file.by_ref().take(START.min(max_bytes)).read_to_end(&mut bytes).ok()?;
    if text::is_binary(&bytes) {
        return None;
    }
    // The file may be growing, so the size alone is not a safe limit.
    file.take(max_bytes.saturating_sub(START)).read_to_end(&mut bytes).ok()?;
    Some(text::decode(bytes)?.content)
}

/// The first line that contains all words, which must be in lower case.
fn find(content: &str, words: &[String]) -> Option<(usize, String)> {
    let lower = lowercase(content);
    let all_in = |text: &str| words.iter().all(|w| text.contains(w.as_str()));
    if !all_in(&lower) {
        return None;
    }
    let mut lines = text::lines(content).zip(text::lines(&lower)).enumerate();
    let (number, (line, lower)) = lines.find(|(_, (_, lower))| all_in(lower))?;
    Some((number + 1, excerpt(line, lower, words)))
}

fn excerpt(line: &str, lower: &str, words: &[String]) -> String {
    const BEFORE: usize = 30;
    const LENGTH: usize = 200;
    let first = words.iter().filter_map(|w| lower.find(w.as_str())).min().unwrap_or(0);
    // Counted in characters, because the two can differ in bytes.
    let skip = lower[..first].trim_start().chars().count().saturating_sub(BEFORE);
    let part: String = line.trim_start().chars().skip(skip).take(LENGTH).collect();
    format!("{}{}", if skip > 0 { "…" } else { "" }, part.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_line_with_all_words() {
        let find = |content, text| find(content, &words(text));
        let content = "Milk\nbread\n\tOat MILK, Crème\r\noat milk\n";
        assert_eq!(find(content, "milk"), Some((1, "Milk".into())));
        assert_eq!(find(content, "milk OAT"), Some((3, "Oat MILK, Crème".into())));
        assert_eq!(find(content, "crème"), Some((3, "Oat MILK, Crème".into())));
        assert_eq!(find(content, "bread oat"), None, "on different lines");
        assert_eq!(find(content, "eggs"), None);
        for greek in ["ΛΟΓΟΣ", "λογος", "ΛΟΓΟΣ ΣΑΒΒΑΤΟ", "λογοσ"] {
            assert!(find("ο λογος, το σαββατο\n", greek).is_some(), "{greek}");
        }
    }

    #[test]
    fn shortens_long_lines_around_the_match() {
        let line = format!("{}needle{}", "ü ".repeat(500), " x".repeat(500));
        let (_, text) = find(&line, &words("NEEDLE")).unwrap();
        assert!(text.starts_with("…ü ü "), "{text}");
        assert_eq!(text.find("needle"), Some("…".len() + 15 * "ü ".len()));
        assert!(text.chars().count() <= 201);
    }

    #[test]
    fn positions_survive_a_round_trip() {
        let position = Position { folder: 2, path: "a: b/ü.md".into() };
        assert_eq!(position.to_string().parse(), Ok(position));
        assert_eq!("x".parse::<Position>(), Err(()));
    }
}
