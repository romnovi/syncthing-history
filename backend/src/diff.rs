//! Line diff with marks on the words that changed.

use crate::text::lines;
use imara_diff::{Algorithm, Diff, InternedInput};
use serde::{Serialize, Serializer, ser::SerializeSeq};
use std::ops::Range;

/// Unchanged lines shown around each change.
const CONTEXT: u32 = 3;
/// More rows than this are slow to display and nobody reads them.
const MAX_ROWS: usize = 5000;
/// Blocks with more words than this get no word marks.
const MAX_WORDS: usize = 4000;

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
    pub whole_fits: bool,
}

/// A run of changed lines with context. `a` and `b` are the line numbers it
/// starts at in the older and newer text, counted from 1.
#[derive(Debug, PartialEq, Serialize)]
pub struct Hunk<'a> {
    pub a: u32,
    pub b: u32,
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

/// Compares two texts. With `whole`, unchanged lines are all included.
pub fn compare<'a>(a: &'a str, b: &'a str, whole: bool) -> Changes<'a> {
    let mut input = InternedInput::default();
    input.update_before(lines(a));
    input.update_after(lines(b));
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);

    let (len_a, len_b) = (position(input.before.len()), position(input.after.len()));
    let line_a = |i: u32| input.interner[input.before[i as usize]];
    let line_b = |i: u32| input.interner[input.after[i as usize]];
    let context = if whole { u32::MAX } else { CONTEXT };

    let mut result = Changes {
        added: diff.count_additions(),
        removed: diff.count_removals(),
        lines: len_b,
        whole_fits: input.after.len() + diff.count_removals() as usize <= MAX_ROWS,
        ..Changes::default()
    };
    let changes: Vec<_> = diff.hunks().collect();
    // Changes whose context would touch or overlap are shown as one hunk.
    let groups: Vec<_> = changes.chunk_by(|x, y| y.before.start - x.before.end <= context.saturating_mul(2)).collect();
    let mut limit = Limit { left: MAX_ROWS, reached: false };
    if groups.is_empty() && whole && len_b > 0 {
        let mut hunk = Hunk { a: 1, b: 1, rows: Vec::new() };
        limit.extend(&mut hunk, (0..len_b).map(|i| same(line_b(i))));
        result.hunks.push(hunk);
    }
    for group in groups {
        let (Some(first), Some(last)) = (group.first(), group.last()) else { continue };
        let lead = context.min(first.before.start);
        let mut pos = first.before.start - lead;
        let mut hunk = Hunk { a: pos + 1, b: first.after.start - lead + 1, rows: Vec::new() };
        for change in group {
            limit.extend(&mut hunk, (pos..change.before.start).map(|i| same(line_a(i))));
            let (removed, added) = (change.before.clone().map(line_a), change.after.clone().map(line_b));
            if change.before.len() + change.after.len() <= limit.left {
                let (removed, added): (Vec<_>, Vec<_>) = (removed.collect(), added.collect());
                limit.extend(&mut hunk, mark_words(&removed, &added));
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
        Row { op, parts }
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
fn mark_words<'a>(removed: &[&'a str], added: &[&'a str]) -> Vec<Row<'a>> {
    let unmarked = || {
        let removed = removed.iter().map(|line| plain('-', line));
        removed.chain(added.iter().map(|line| plain('+', line))).collect()
    };
    if removed.is_empty() || added.is_empty() {
        return unmarked();
    }
    let (a, b) = (Words::new(removed), Words::new(added));
    if a.words.len() + b.words.len() > MAX_WORDS {
        return unmarked();
    }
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

    #[test]
    fn says_whether_the_whole_text_can_be_shown() {
        let short = numbered(0..100, |_| None);
        assert!(compare(&short, "", false).whole_fits);
        let long = numbered(0..6000, |_| None);
        let changed = numbered(0..6000, |i| (i == 5900).then(|| "changed".into()));
        let result = compare(&long, &changed, false);
        assert!(!result.whole_fits && !result.truncated);
        assert_eq!(result.hunks.len(), 1);
    }

    /// Renders like `diff -u`, with changed words in brackets.
    fn show(changes: &Changes<'_>) -> Vec<String> {
        let mut out = Vec::new();
        for hunk in &changes.hunks {
            out.push(format!("@ {} {}", hunk.a, hunk.b));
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
        let hunks: Vec<_> = changes.hunks.iter().map(|h| (h.a, h.b, h.rows.len())).collect();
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
        assert_eq!(changes.hunks.iter().map(|h| (h.a, h.b)).collect::<Vec<_>>(), [(1, 1), (12, 14)]);
    }

    #[test]
    fn ignores_line_endings_and_final_newline() {
        let changes = compare("a\r\nb\r\n", "a\nb", false);
        assert_eq!((changes.added, changes.removed, changes.hunks.len()), (0, 0, 0));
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
