//! Line diff with marks on the words that changed.

use crate::text::lines;
use imara_diff::{Algorithm, Diff, Hunk as Change, InternedInput, Token};
use serde::{Serialize, Serializer, ser::SerializeSeq};
use std::ops::Range;

/// Unchanged lines shown around each change.
const CONTEXT: u32 = 3;
/// More rows than this are slow to display and nobody reads them.
const MAX_ROWS: usize = 5000;
/// Blocks with more words than this get no word marks.
const MAX_WORDS: usize = 4000;
/// The same for all blocks together. Browsers need seconds for more marks, or run out of memory.
const MAX_ALL_WORDS: usize = 100_000;
/// A row with more parts than this gets no marks, as nobody can tell them apart.
const MAX_PARTS: usize = 100;
/// Lines that occur more often do not help the library to find what belongs together.
const MAX_REPEATS: u32 = 63;
/// About as much as takes a second on a small computer; see [`work`].
const MAX_WORK: u64 = 400_000_000;
/// Texts that would take too long are compared in parts of this many lines.
const PART: usize = 1000;
/// So many equal lines in a row show which parts of such texts belong together.
const BLOCK: usize = 32;

#[derive(Debug, Default, Serialize)]
pub struct Changes<'a> {
    pub added: u32,
    pub removed: u32,
    /// Number of lines in the newer text.
    pub lines: u32,
    pub hunks: Vec<Hunk<'a>>,
    /// True when `hunks` stops at the row limit.
    pub truncated: bool,
    /// Whether the texts would fit within the limit with all unchanged lines.
    pub unchanged_fits: bool,
}

/// One text alone. If it is too long to show, only a part of it.
#[derive(Debug, Serialize)]
pub struct Part<'a> {
    /// Number of lines in the whole text.
    pub lines: u32,
    /// Number of the first line in `text`, counted from 1.
    pub first: u32,
    pub text: Vec<&'a str>,
}

/// A run of changed lines with context. `from` and `to` are the line numbers it
/// starts at in the older and newer text, counted from 1.
#[derive(Debug, PartialEq, Serialize)]
pub struct Hunk<'a> {
    pub from: u32,
    pub to: u32,
    pub rows: Vec<Row<'a>>,
}

/// One line. In JSON it is `[op, part, part, ...]` with `op` one of ` `, `-`
/// and `+`. Every second part is a marked change: `["+", "same ", "new"]`.
#[derive(Debug, PartialEq)]
pub struct Row<'a> {
    pub op: char,
    pub parts: Vec<&'a str>,
}

impl Serialize for Row<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.parts.len() + 1))?;
        seq.serialize_element(&self.op)?;
        for part in &self.parts {
            seq.serialize_element(part)?;
        }
        seq.end()
    }
}

/// The diff library counts in `u32`. Texts are far below that limit.
fn position(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Compares two texts. With `unchanged`, all unchanged lines are included.
/// `cut` tells which of the texts go on after their last line.
pub fn compare<'a>(a: &'a str, b: &'a str, unchanged: bool, cut: (bool, bool)) -> Changes<'a> {
    let mut input = InternedInput::default();
    input.update_before(lines(a));
    input.update_after(lines(b));
    let mut changes = find_changes(&input);
    // Lines left over at the end of one text may follow in the other, where it was cut.
    if let Some(last) = changes.pop_if(|last| {
        let at_end = (last.before.end, last.after.end) == (position(input.before.len()), position(input.after.len()));
        at_end && (cut.1 && last.after.is_empty() || cut.0 && last.before.is_empty())
    }) {
        input.before.truncate(last.before.start as usize);
        input.after.truncate(last.after.start as usize);
    }

    let (len_a, len_b) = (position(input.before.len()), position(input.after.len()));
    let line_a = |i: u32| input.interner[input.before[i as usize]];
    let line_b = |i: u32| input.interner[input.after[i as usize]];
    let context = if unchanged { u32::MAX } else { CONTEXT };

    let removed = changes.iter().map(|c| c.before.end - c.before.start).sum();
    let mut result = Changes {
        added: changes.iter().map(|c| c.after.end - c.after.start).sum(),
        removed,
        lines: len_b,
        unchanged_fits: input.after.len() + removed as usize <= MAX_ROWS,
        ..Changes::default()
    };
    // Changes whose context would touch or overlap are shown as one hunk.
    let groups: Vec<_> = changes.chunk_by(|x, y| y.before.start - x.before.end <= context.saturating_mul(2)).collect();
    let mut limit = Limit { left: MAX_ROWS, reached: false };
    let mut words = MAX_ALL_WORDS;
    if groups.is_empty() && unchanged && len_b > 0 {
        let mut hunk = Hunk { from: 1, to: 1, rows: Vec::new() };
        limit.extend(&mut hunk, (0..len_b).map(|i| same(line_b(i))));
        result.hunks.push(hunk);
    }
    for group in groups {
        let (Some(first), Some(last)) = (group.first(), group.last()) else { continue };
        let lead = context.min(first.before.start);
        let mut pos = first.before.start - lead;
        let mut hunk = Hunk { from: pos + 1, to: first.after.start - lead + 1, rows: Vec::new() };
        for change in group {
            limit.extend(&mut hunk, (pos..change.before.start).map(|i| same(line_a(i))));
            let (removed, added) = (change.before.clone().map(line_a), change.after.clone().map(line_b));
            if change.before.len() + change.after.len() <= limit.left {
                let (removed, added): (Vec<_>, Vec<_>) = (removed.collect(), added.collect());
                limit.extend(&mut hunk, mark_words(&removed, &added, &mut words));
            } else {
                let removed = removed.map(|line| plain('-', line));
                limit.extend(&mut hunk, removed.chain(added.map(|line| plain('+', line))));
            }
            pos = change.before.end;
        }
        let tail = last.before.end.saturating_add(context).min(len_a);
        limit.extend(&mut hunk, (pos..tail).map(|i| same(line_a(i))));
        if !hunk.rows.is_empty() {
            result.hunks.push(hunk);
        }
        if limit.reached {
            break;
        }
    }
    result.truncated = limit.reached;
    result
}

/// Returns all of a text, or the part around `line` if it is too long to show.
pub fn part(text: &str, line: u32) -> Part<'_> {
    let (all, most) = (position(lines(text).count()), position(MAX_ROWS));
    let start = line.saturating_sub(most / 2).min(all.saturating_sub(most));
    Part { lines: all, first: start + 1, text: lines(text).skip(start as usize).take(MAX_ROWS).collect() }
}

/// Finds the changed lines.
fn find_changes(input: &InternedInput<&str>) -> Vec<Change> {
    let (before, after) = (input.before.as_slice(), input.after.as_slice());
    let kinds = input.interner.num_tokens();
    // Whatever is the same at the start and the end needs no work.
    let start = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let (a, b) = (&before[start..], &after[start..]);
    let end = a.iter().rev().zip(b.iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&a[..a.len() - end], &b[..b.len() - end]);
    let mut diff = Diff::default();
    if work(a, b, kinds) <= MAX_WORK {
        diff.compute_with(Algorithm::Histogram, before, after, kinds);
        diff.postprocess_lines(input);
        return diff.hunks().collect();
    }

    // For each repeated line, imara-diff 0.2.0 looks at all lines before it, which takes
    // minutes for a long text. So it only gets the lines between blocks that are the same.
    let mut changes = Vec::new();
    let (mut a_from, mut b_from) = (0_usize, 0_usize);
    for (a_start, b_start) in common_blocks(a, b).into_iter().chain([(a.len(), b.len())]) {
        // Blocks may overlap.
        let known = a_from.saturating_sub(a_start).max(b_from.saturating_sub(b_start));
        let (a_to, b_to) = (a_start + known, b_start + known);
        if a_from < a_to || b_from < b_to {
            compare_parts(&a[a_from..a_to], &b[b_from..b_to], start + a_from, start + b_from, &mut changes);
        }
        (a_from, b_from) = (a_start + BLOCK, b_start + BLOCK);
    }
    changes
}

/// Finds blocks of lines that are in both texts, once in each, and in the same order.
/// Returns where they start.
fn common_blocks(a: &[Token], b: &[Token]) -> Vec<(usize, usize)> {
    let bits = (a.len() + b.len() + 1).ilog2().clamp(8, 21) + 2;
    let mut pairs: Vec<(usize, usize)> = block_starts(a, bits)
        .into_iter()
        .zip(block_starts(b, bits))
        .filter(|(x, y)| x.max(y) < &SEVERAL)
        .map(|(x, y)| (x as usize, y as usize))
        .filter(|&(x, y)| a[x..x + BLOCK] == b[y..y + BLOCK])
        .collect();
    pairs.sort_unstable();

    // The longest series that is in order in `b` too. For each length, `ends` has the pair
    // with which such a series can end earliest; `before` has the pair before each one.
    let mut ends: Vec<usize> = Vec::new();
    let mut before = Vec::with_capacity(pairs.len());
    for (i, pair) in pairs.iter().enumerate() {
        let length = ends.partition_point(|&end| pairs[end].1 < pair.1);
        before.push(length.checked_sub(1).map(|n| ends[n]));
        if length == ends.len() {
            ends.push(i);
        } else {
            ends[length] = i;
        }
    }
    let mut series: Vec<_> = std::iter::successors(ends.last().copied(), |&i| before[i]).map(|i| pairs[i]).collect();
    series.reverse();
    series
}

/// Marks places in [`block_starts`] with no block, and with more than one.
const FREE: u32 = u32::MAX;
const SEVERAL: u32 = u32::MAX - 1;

/// Where each block of lines starts, at the place that its hash gives.
fn block_starts(tokens: &[Token], bits: u32) -> Vec<u32> {
    const FACTOR: u64 = 0x9E37_79B9_7F4A_7C15;
    let value = |token: Token| u64::from(token.0) + 1;
    // What a line still counts after a whole block of others was added.
    let oldest = (0..BLOCK).fold(1_u64, |n, _| n.wrapping_mul(FACTOR));
    let mut starts = vec![FREE; 1 << bits];
    let mut hash = 0_u64;
    for (i, token) in tokens.iter().enumerate() {
        hash = hash.wrapping_mul(FACTOR).wrapping_add(value(*token));
        if i >= BLOCK {
            hash = hash.wrapping_sub(oldest.wrapping_mul(value(tokens[i - BLOCK])));
        }
        if i + 1 >= BLOCK {
            let place = usize::try_from(hash >> (64 - bits)).unwrap_or(0);
            starts[place] = if starts[place] == FREE { position(i + 1 - BLOCK) } else { SEVERAL };
        }
    }
    starts
}

/// Compares one part after the other.
/// `first_a` and `first_b` are the positions of the lines in the whole texts.
fn compare_parts(before: &[Token], after: &[Token], first_a: usize, first_b: usize, changes: &mut Vec<Change>) {
    let mut part = InternedInput::default();
    let mut diff = Diff::default();
    let (mut a, mut b) = (0, 0);
    while a < before.len() || b < after.len() {
        let (mut end_a, mut end_b) = ((a + PART).min(before.len()), (b + PART).min(after.len()));
        // The library needs memory for the highest token, so the part gets its own ones.
        part.clear();
        part.update_before(before[a..end_a].iter().map(|token| token.0));
        part.update_after(after[b..end_b].iter().map(|token| token.0));
        diff.compute_with(Algorithm::MyersMinimal, &part.before, &part.after, part.interner.num_tokens());
        for change in diff.hunks() {
            let (start_a, start_b) = (a + change.before.start as usize, b + change.after.start as usize);
            let (stop_a, stop_b) = (a + change.before.end as usize, b + change.after.end as usize);
            let more = end_a < before.len() || end_b < after.len();
            if more && (start_a - a).max(start_b - b) >= PART * 3 / 4 {
                // Near its end a part misses the lines that follow, so the next one starts here.
                (end_a, end_b) = (start_a, start_b);
                break;
            }
            changes.push(Change {
                before: position(first_a + start_a)..position(first_a + stop_a),
                after: position(first_b + start_b)..position(first_b + stop_b),
            });
        }
        (a, b) = (end_a, end_b);
    }
}

/// Estimates how many pairs of lines the library may have to look at. Between two
/// lines that are rare enough to find their counterpart, it can be all of them.
fn work(a: &[Token], b: &[Token], kinds: u32) -> u64 {
    let count = |tokens: &[Token]| {
        let mut counts = vec![0_u32; kinds as usize];
        for token in tokens {
            counts[token.0 as usize] += 1;
        }
        counts
    };
    let (in_a, in_b) = (count(a), count(b));
    let squares = |tokens: &[Token], own: &[u32], other: &[u32]| {
        let (mut sum, mut run) = (0_u64, 0_u64);
        for i in tokens.iter().map(|t| t.0 as usize).filter(|&i| other[i] > 0) {
            if own[i] > MAX_REPEATS {
                run += 1;
            } else {
                sum += run * run;
                run = 0;
            }
        }
        (sum + run * run).isqrt()
    };
    squares(a, &in_a, &in_b) * squares(b, &in_b, &in_a)
}

/// Counts down the rows that may still be added, over all hunks.
struct Limit {
    left: usize,
    reached: bool,
}

impl Limit {
    /// Stops at the limit without producing the remaining rows, of which there
    /// can be millions.
    fn extend<'a>(&mut self, hunk: &mut Hunk<'a>, rows: impl IntoIterator<Item = Row<'a>>) {
        for row in rows {
            if self.left == 0 {
                self.reached = true;
            }
            if self.reached {
                return;
            }
            self.left -= 1;
            hunk.rows.push(row);
        }
    }
}

fn plain(op: char, line: &str) -> Row<'_> {
    Row { op, parts: vec![line] }
}

fn same(line: &str) -> Row<'_> {
    plain(' ', line)
}

/// The words of several lines, and which line each belongs to.
struct Words<'a> {
    words: Vec<&'a str>,
    lines: Vec<Range<usize>>,
}

impl<'a> Words<'a> {
    fn new(lines: &[&'a str]) -> Words<'a> {
        let mut result = Words { words: Vec::new(), lines: Vec::new() };
        for line in lines {
            let start = result.words.len();
            result.words.extend(split_words(line));
            result.lines.push(start..result.words.len());
        }
        result
    }

    fn rows(&self, op: char, source: &[&'a str], changed: impl Fn(usize) -> bool) -> Vec<Row<'a>> {
        self.lines.iter().zip(source).map(|(range, line)| self.row(op, line, range.clone(), &changed)).collect()
    }

    fn row(&self, op: char, line: &'a str, range: Range<usize>, changed: impl Fn(usize) -> bool) -> Row<'a> {
        let blank = |i: usize| self.words[i].trim().is_empty();
        let mut marks: Vec<bool> = range.clone().map(&changed).collect();
        // A space between two changed words is marked too, which reads as one change.
        for i in 1..marks.len().saturating_sub(1) {
            if blank(range.start + i) && marks[i - 1] && marks[i + 1] {
                marks[i] = true;
            }
        }
        // Marking a whole line says nothing that its colour does not.
        if range.clone().zip(&marks).all(|(i, marked)| *marked || blank(i)) {
            return plain(op, line);
        }
        let mut parts = Vec::new();
        let (mut start, mut end, mut marked) = (0, 0, false);
        for (i, mark) in range.zip(marks) {
            if mark != marked {
                parts.push(&line[start..end]);
                (start, marked) = (end, mark);
            }
            end += self.words[i].len();
        }
        parts.push(&line[start..end]);
        if parts.len() > MAX_PARTS { plain(op, line) } else { Row { op, parts } }
    }
}

/// Splits into words, runs of white space, and single other characters.
fn split_words(line: &str) -> impl Iterator<Item = &str> {
    let class = |c: char| match c {
        c if c.is_alphanumeric() || c == '_' => 0,
        c if c.is_whitespace() => 1,
        _ => 2,
    };
    let mut rest = line;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let end = match class(first) {
            2 => first.len_utf8(),
            kind => rest.find(|c| class(c) != kind).unwrap_or(rest.len()),
        };
        let (word, tail) = rest.split_at(end);
        rest = tail;
        Some(word)
    })
}

/// Rows for one block of removed lines and the added lines that replaced them.
/// `left` is the number of words that may still be compared.
fn mark_words<'a>(removed: &[&'a str], added: &[&'a str], left: &mut usize) -> Vec<Row<'a>> {
    let unmarked = || {
        let removed = removed.iter().map(|line| plain('-', line));
        removed.chain(added.iter().map(|line| plain('+', line))).collect()
    };
    if removed.is_empty() || added.is_empty() {
        return unmarked();
    }
    let (a, b) = (Words::new(removed), Words::new(added));
    let count = a.words.len() + b.words.len();
    if count > MAX_WORDS.min(*left) {
        return unmarked();
    }
    *left -= count;
    let mut input = InternedInput::default();
    input.update_before(a.words.iter().copied());
    input.update_after(b.words.iter().copied());
    let mut diff = Diff::compute(Algorithm::MyersMinimal, &input);
    diff.postprocess_no_heuristic(&input);

    // Unrelated lines share a few words by chance. Marking those only adds noise.
    let letters = |words: &[&str]| words.iter().map(|w| w.trim().len()).sum::<usize>();
    let kept: usize =
        a.words.iter().enumerate().filter(|(i, _)| !diff.is_removed(position(*i))).map(|(_, w)| w.trim().len()).sum();
    if kept * 3 < letters(&a.words).max(letters(&b.words)) {
        return unmarked();
    }
    let mut rows = a.rows('-', removed, |i| diff.is_removed(position(i)));
    rows.extend(b.rows('+', added, |i| diff.is_added(position(i))));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compare<'a>(a: &'a str, b: &'a str, whole: bool) -> Changes<'a> {
        super::compare(a, b, whole, (false, false))
    }

    #[test]
    fn says_whether_the_whole_text_can_be_shown() {
        let short = numbered(0..100, |_| None);
        assert!(compare(&short, "", false).unchanged_fits);
        let long = numbered(0..6000, |_| None);
        let changed = numbered(0..6000, |i| (i == 5900).then(|| "changed".into()));
        let result = compare(&long, &changed, false);
        assert!(!result.unchanged_fits && !result.truncated);
        assert_eq!(result.hunks.len(), 1);
    }

    /// Renders like `diff -u`, with changed words in brackets.
    fn show(changes: &Changes<'_>) -> Vec<String> {
        let mut out = Vec::new();
        for hunk in &changes.hunks {
            out.push(format!("@ {} {}", hunk.from, hunk.to));
            for row in &hunk.rows {
                let part = |(i, p): (usize, &&str)| if i % 2 == 1 { format!("[{p}]") } else { (*p).to_owned() };
                out.push(format!("{}{}", row.op, row.parts.iter().enumerate().map(part).collect::<String>()));
            }
        }
        out
    }

    fn numbered(range: Range<u32>, change: impl Fn(u32) -> Option<String>) -> String {
        range.map(|i| change(i).unwrap_or_else(|| format!("line {i}")) + "\n").collect()
    }

    #[test]
    fn marks_changed_words() {
        let changes = compare("a\nmilk and bread\nz\n", "a\noat milk and rye bread\nz\n", false);
        assert_eq!((changes.added, changes.removed, changes.lines), (1, 1, 3));
        assert_eq!(show(&changes), ["@ 1 1", " a", "-milk and bread", "+[oat ]milk and [rye ]bread", " z"]);
    }

    #[test]
    fn marks_words_when_a_line_is_split() {
        let changes = compare("one two three four\n", "one two\nthree four\n", false);
        assert_eq!(show(&changes), ["@ 1 1", "-one two[ ]three four", "+one two", "+three four"]);
    }

    #[test]
    fn leaves_unrelated_lines_unmarked() {
        let changes = compare("the quick brown fox\n", "completely different the text\n", false);
        assert_eq!(show(&changes), ["@ 1 1", "-the quick brown fox", "+completely different the text"]);
    }

    #[test]
    fn joins_neighbouring_changes_and_separates_distant_ones() {
        let old = numbered(1..41, |_| None);
        let new = numbered(1..41, |i| [10, 17, 30].contains(&i).then(|| format!("LINE {i}")));
        let changes = compare(&old, &new, false);
        let hunks: Vec<_> = changes.hunks.iter().map(|h| (h.from, h.to, h.rows.len())).collect();
        // 10 and 17 have exactly six lines in between, so they touch.
        assert_eq!(hunks, [(7, 7, 3 + 2 + 6 + 2 + 3), (27, 27, 3 + 2 + 3)]);
        let whole = compare(&old, &new, true);
        assert_eq!(whole.hunks.len(), 1);
        assert_eq!(whole.hunks[0].rows.len(), 40 + 3);
    }

    #[test]
    fn line_numbers_follow_insertions() {
        let old = numbered(1..21, |_| None);
        let new = format!("new 1\nnew 2\n{}", numbered(1..21, |i| (i == 15).then(|| "changed".into())));
        let changes = compare(&old, &new, false);
        assert_eq!(changes.hunks.iter().map(|h| (h.from, h.to)).collect::<Vec<_>>(), [(1, 1), (12, 14)]);
    }

    #[test]
    fn ignores_line_endings_and_final_newline() {
        let changes = compare("a\r\nb\r\n", "a\nb", false);
        assert_eq!((changes.added, changes.removed, changes.hunks.len()), (0, 0, 0));
    }

    #[test]
    fn lines_after_a_cut_are_not_changes() {
        let (all, none) = (numbered(0..60, |_| None), String::new());
        let counts = |old: &str, new: &str, cut| {
            let changes = super::compare(old, new, false, cut);
            (changes.added, changes.removed, changes.lines)
        };
        // Both texts were cut at the same size, and one has new lines at its start.
        let longer = format!("new 1\nnew 2\n{}", numbered(0..58, |_| None));
        assert_eq!(counts(&all, &longer, (true, true)), (2, 0, 60));
        assert_eq!(counts(&longer, &all, (true, true)), (0, 2, 58));
        // The end of a text that was not cut is known.
        assert_eq!(counts(&all, &longer, (true, false)), (2, 2, 60));
        assert_eq!(counts(&longer, &all, (false, true)), (2, 2, 60));
        assert_eq!(counts(&all, &longer, (false, true)), (2, 0, 60));
        assert_eq!(counts(&all, &none, (true, false)), (0, 60, 0));
        assert_eq!(counts(&all, "other\n", (true, true)), (1, 60, 1));
    }

    #[test]
    fn handles_empty_texts() {
        assert_eq!(show(&compare("", "a\n", false)), ["@ 1 1", "+a"]);
        assert_eq!(show(&compare("a\n", "", false)), ["@ 1 1", "-a"]);
        assert_eq!(show(&compare("", "", true)), Vec::<String>::new());
        assert_eq!(show(&compare("x\ny\n", "x\ny\n", true)), ["@ 1 1", " x", " y"]);
    }

    #[test]
    fn stops_at_the_row_limit_but_counts_everything() {
        let lines = position(MAX_ROWS) + 500;
        let text = numbered(0..lines, |_| None);
        for (a, b, whole) in [("", text.as_str(), false), (&text, "", false), (&text, &text, true)] {
            let changes = compare(a, b, whole);
            assert!(changes.truncated);
            assert_eq!(changes.hunks.iter().map(|h| h.rows.len()).sum::<usize>(), MAX_ROWS);
            assert_eq!(changes.added + changes.removed, if whole { 0 } else { lines });
        }
    }

    #[test]
    fn repetitive_texts_are_compared_quickly() {
        let mut seed = 1_u32;
        let mut random = |lines: u32| -> Vec<String> {
            let mut next = || {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                format!("{}\n", (seed >> 16) % 3)
            };
            (0..lines).map(|_| next()).collect()
        };
        let old = random(30_000);
        let mut new = old.clone();
        new[70] = "new\n".into();
        new.remove(29_000);
        let (old, new) = (old.concat(), new.concat());
        let changes = compare(&old, &new, false);
        assert_eq!((changes.added, changes.removed), (1, 2), "only a few changes");

        // Lines were removed at the start and added at the end, like in a log.
        let rotated =
            format!("{}new\n{}", old.split_inclusive('\n').skip(1000).collect::<String>(), random(200).concat());
        let changes = compare(&old, &rotated, false);
        assert_eq!((changes.added, changes.removed), (201, 1000));
        let changes = compare(&rotated, &old, false);
        assert_eq!((changes.added, changes.removed), (1000, 201));
        let longer = format!("{}{old}", random(1500).concat());
        let changes = compare(&old, &longer, false);
        assert_eq!((changes.added, changes.removed), (1500, 0));

        let new = random(25_000).concat();
        let changes = compare(&old, &new, false);
        assert!(changes.truncated);
        assert_eq!(30_000 - changes.removed + changes.added, 25_000);
        // What is shown must still be the lines of the two texts, in order.
        for (op, text) in [('-', &old), ('+', &new)] {
            let mut shown = 0;
            for hunk in &changes.hunks {
                let first = if op == '-' { hunk.from } else { hunk.to } as usize - 1;
                let rows = hunk.rows.iter().filter(|r| r.op == op || r.op == ' ');
                for (row, line) in rows.zip(lines(text).skip(first)) {
                    assert_eq!(row.parts.concat(), line);
                    shown += 1;
                }
            }
            assert!(shown > 1000);
        }
    }

    #[test]
    fn limits_the_marks() {
        // The numbers of both texts have two digits, and none is in both.
        let row = |cells: u32, first: u32| {
            let numbers: Vec<_> = (0..cells).map(|i| (first + i % 40).to_string()).collect();
            numbers.join("--") + "\n"
        };
        let parts = |old: &str, new: &str| {
            let changes = compare(old, new, false);
            let rows = changes.hunks.iter().flat_map(|h| &h.rows);
            rows.map(|r| r.parts.len()).collect::<Vec<_>>()
        };
        assert!(parts(&row(30, 10), &row(30, 50)).iter().all(|n| *n > 30), "some changed words");
        assert_eq!(parts(&row(300, 10), &row(300, 50)), [1, 1], "too many in one row");
        let many = |first| (0..1500).map(|i| format!("same {i}\n") + &row(40, first)).collect::<String>();
        let marked = parts(&many(10), &many(50)).iter().filter(|n| **n > 1).count();
        assert!((500..1500).contains(&marked), "too many in all rows: {marked}");
    }

    #[test]
    fn shows_the_part_around_a_line() {
        let text = numbered(1..20_001, |_| None);
        for (line, first) in [(0, 1), (2000, 1), (12_000, 9501), (19_999, 15_001), (99_999, 15_001)] {
            let part = part(&text, line);
            assert_eq!((part.lines, part.first, part.text.len()), (20_000, first, MAX_ROWS));
            assert_eq!(part.text[0], format!("line {first}"));
        }
        let short = part("x\ny\n", 2);
        assert_eq!((short.lines, short.first, short.text), (2, 1, vec!["x", "y"]));
        assert_eq!(part("", 0).text, Vec::<&str>::new());
    }

    #[test]
    fn rows_always_reproduce_the_line() {
        let old = "  let über = naïve(x,  y);\n\treturn 値 + 1\n";
        let new = "  let uber = naïve(y,  x) ;\n\treturn 値 - 1;\n";
        let changes = compare(old, new, false);
        for (op, text) in [('-', old), ('+', new)] {
            let rows = changes.hunks[0].rows.iter().filter(|r| r.op == op);
            assert_eq!(rows.map(|r| r.parts.concat() + "\n").collect::<String>(), text);
        }
        let json = serde_json::to_value(&changes.hunks[0].rows[0]).unwrap();
        assert_eq!(json[0], "-");
    }
}
