//! Questions the API asks about a snapshot.

use crate::store::{Folder, Live, Snapshot};
use std::{cmp::Reverse, collections::BinaryHeap, fmt, str::FromStr};

/// A version being replaced, or a file without versions being added. Ordered
/// newest first, then by folder and path.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Event {
    time: Reverse<i64>,
    pub folder: usize,
    pub file: usize,
    /// The version that was replaced; `None` if the file was added.
    pub version: Option<usize>,
}

impl Event {
    pub fn time(&self) -> i64 {
        self.time.0
    }
}

/// Position in the event list: a time, and how many events of that same second
/// were already returned. New events appear at the front, so it survives rescans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    time: i64,
    seen: usize,
}

impl Cursor {
    pub fn after(previous: Option<Cursor>, events: &[Event]) -> Option<Cursor> {
        let time = events.last()?.time();
        let same = events.iter().rev().take_while(|e| e.time() == time).count();
        let before = previous.filter(|c| c.time == time && same == events.len()).map_or(0, |c| c.seen);
        Some(Cursor { time, seen: before.saturating_add(same) })
    }
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.time, self.seen)
    }
}

impl FromStr for Cursor {
    type Err = ();
    fn from_str(s: &str) -> Result<Cursor, ()> {
        let (time, seen) = s.split_once('.').ok_or(())?;
        Ok(Cursor { time: time.parse().map_err(drop)?, seen: seen.parse().map_err(drop)? })
    }
}

/// The next `count` events, newest first. Keeps only that many in memory.
pub fn events(snapshot: &Snapshot, folder: Option<usize>, cursor: Option<Cursor>, count: usize) -> Vec<Event> {
    let seen = cursor.map_or(0, |c| c.seen);
    let keep = count.saturating_add(seen);
    let mut heap = BinaryHeap::new();
    let mut offer = |event: Event| {
        if cursor.is_some_and(|c| event.time() > c.time) {
            return;
        }
        if heap.len() < keep {
            heap.push(event);
        } else if heap.peek().is_some_and(|worst| event < *worst) {
            heap.pop();
            heap.push(event);
        }
    };
    for (f, data) in snapshot.folders.iter().enumerate() {
        if folder.is_some_and(|wanted| wanted != f) {
            continue;
        }
        for file in 0..data.index.file_count() {
            let versions = data.index.versions(file);
            if versions.is_empty() {
                offer(Event { time: Reverse(data.index.changed(file)), folder: f, file, version: None });
            }
            for (version, v) in versions.iter().enumerate() {
                offer(Event { time: Reverse(v.replaced), folder: f, file, version: Some(version) });
            }
        }
    }
    let mut events = heap.into_sorted_vec();
    let skip = events.iter().take(seen).take_while(|e| cursor.is_some_and(|c| e.time() == c.time)).count();
    events.drain(..skip);
    events
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Added,
    Changed,
    Deleted,
    Unknown,
}

/// What happened when this version was replaced. If a newer version exists the
/// file lived on; otherwise the live file decides.
pub fn change(folder: &Folder, event: &Event) -> Change {
    let Some(version) = event.version else { return Change::Added };
    if version + 1 < folder.index.versions(event.file).len() {
        return Change::Changed;
    }
    match folder.live(folder.index.path(event.file)) {
        Live::File { .. } => Change::Changed,
        Live::Gone => Change::Deleted,
        Live::Unknown => Change::Unknown,
    }
}

/// The words of a search, in lower case.
pub fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(lowercase).collect()
}

/// Greek has a second small sigma for the end of a word. Here both are the same,
/// so that the start of a word is found too.
pub fn lowercase(text: &str) -> String {
    let lower = text.to_lowercase();
    if lower.contains('ς') { lower.replace('ς', "σ") } else { lower }
}

/// Files whose path contains every word, ignoring case. Matches in the file
/// name come before matches in the directory part.
pub fn search(snapshot: &Snapshot, folder: Option<usize>, text: &str, limit: usize) -> (Vec<(usize, usize)>, bool) {
    let words = words(text);
    let (mut in_name, mut in_path) = (Vec::new(), Vec::new());
    if words.is_empty() {
        return (in_name, false);
    }
    let mut more = false;
    let mut lower = String::new();
    for (f, data) in snapshot.folders.iter().enumerate() {
        if folder.is_some_and(|wanted| wanted != f) {
            continue;
        }
        for file in 0..data.index.file_count() {
            lower.clear();
            let chars = data.index.path(file).chars().flat_map(char::to_lowercase);
            lower.extend(chars.map(|c| if c == 'ς' { 'σ' } else { c }));
            if !words.iter().all(|w| lower.contains(w)) {
                continue;
            }
            let name = lower.rsplit('/').next().unwrap_or_default();
            let hits = if words.iter().all(|w| name.contains(w)) { &mut in_name } else { &mut in_path };
            if hits.len() < limit {
                hits.push((f, file));
            } else {
                more = true;
            }
        }
    }
    more |= in_name.len() + in_path.len() > limit;
    in_name.extend(in_path);
    in_name.truncate(limit);
    (in_name, more)
}
