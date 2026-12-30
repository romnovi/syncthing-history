//! The patterns in a folder's `.stignore` file, for files Syncthing leaves alone.
//!
//! Follows Syncthing's code where <https://docs.syncthing.net/users/ignoring.html>
//! is not exact. Assumes that Syncthing does not run on Windows or a Mac, where
//! upper and lower case are the same in all patterns.

use std::{
    collections::HashSet,
    fs, io,
    iter::{self, Peekable},
    path::{Path, PathBuf},
    str::Chars,
};

/// Far more than anyone needs, but few enough for the stack.
const MAX_NESTING: usize = 20;

/// The first pattern that matches a file decides.
#[derive(Default)]
pub struct Ignore(Vec<Pattern>);

struct Pattern {
    effect: Effect,
    any_case: bool,
    /// Starts with `/`: matches only from the top of the folder.
    rooted: bool,
    glob: Vec<Token>,
}

enum Effect {
    Ignore,
    /// Starts with `!`: what matches is not ignored.
    Keep,
    /// The same, also in directories that are ignored themselves.
    KeepInside,
}

enum Token {
    Text(String),
    /// One character in, or not in, any of the ranges.
    One {
        not: bool,
        ranges: Vec<(char, char)>,
    },
    /// Any number of characters, with or without `/`.
    Many {
        slash: bool,
    },
    Either(Vec<Vec<Token>>),
}

impl Ignore {
    pub fn load(folder: &Path) -> Result<Ignore, String> {
        let file = folder.join(".stignore");
        let mut ignore = Ignore::default();
        if !fs::metadata(&file).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
            ignore.read(&file, &mut HashSet::new())?;
        }
        Ok(ignore)
    }

    fn read(&mut self, file: &Path, seen: &mut HashSet<PathBuf>) -> Result<(), String> {
        let unreadable = |e: io::Error| format!("{}: {e}", file.display());
        // Patterns that are included again change nothing, as the first match decides.
        if !seen.insert(file.canonicalize().map_err(unreadable)?) {
            return Ok(());
        }
        if !file.is_file() {
            return Err(format!("{}: not a file", file.display()));
        }
        let text = fs::read_to_string(file).map_err(unreadable)?;
        let mut escape = '\\';
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            let invalid = || format!("{}: line {} is not valid", file.display(), i + 1);
            if line.is_empty() || line.starts_with("//") {
                continue;
            }
            if let Some(rest) = line.strip_prefix("#escape") {
                let mut value = rest.trim_start().strip_prefix('=').unwrap_or_default().trim().chars();
                escape = value.next().filter(|_| value.next().is_none()).ok_or_else(invalid)?;
                continue;
            }
            let mut line = line.to_owned();
            if escape != '\\' {
                line = line.replace(escape, "\\").replace("\\\\", &format!("\\{escape}"));
            }
            if line.starts_with("#include") {
                let name = line.split_once(' ').map(|(_, name)| name.trim()).filter(|name| !name.is_empty());
                let name = name.ok_or_else(invalid)?.trim_start_matches('/');
                self.read(&file.parent().unwrap_or(file).join(name), seen)?;
            } else {
                self.0.push(Pattern::parse(&line).ok_or_else(invalid)?);
            }
        }
        Ok(())
    }

    /// Whether to leave out a file, or a directory with all that is in it. The
    /// path of a directory ends with `/`.
    pub fn leaves_out(&self, path: &str) -> bool {
        let (path, is_dir) = path.strip_suffix('/').map_or((path, false), |dir| (dir, true));
        let names = names(path);
        let mut lower = None;
        let mut keeps_inside = false;
        for pattern in &self.0 {
            let (path, names) = if pattern.any_case {
                let (path, names) = lower.get_or_insert_with(|| {
                    let lower = path.to_lowercase();
                    let names = self::names(&lower);
                    (lower, names)
                });
                (path.as_str(), names.as_slice())
            } else {
                (path, names.as_slice())
            };
            if pattern.matches(path, names) {
                return matches!(pattern.effect, Effect::Ignore) && !(is_dir && keeps_inside);
            }
            keeps_inside |= matches!(pattern.effect, Effect::KeepInside);
        }
        false
    }
}

impl Pattern {
    fn parse(mut line: &str) -> Option<Pattern> {
        let (mut keep, mut any_case, mut deletable) = (false, false, false);
        loop {
            if let Some(rest) = line.strip_prefix('!').filter(|_| !keep) {
                (line, keep) = (rest, true);
            } else if let Some(rest) = line.strip_prefix("(?i)").filter(|_| !any_case) {
                (line, any_case) = (rest, true);
            } else if let Some(rest) = line.strip_prefix("(?d)").filter(|_| !deletable) {
                (line, deletable) = (rest, true);
            } else {
                break;
            }
        }
        if line.is_empty() {
            return None;
        }
        let mut line = if any_case { line.to_lowercase() } else { line.to_owned() };
        if line.ends_with('/') {
            line.push_str("**"); // what is in the directory, but not itself
        }
        let rooted = line.starts_with('/');
        let glob = line.strip_prefix('/').or_else(|| line.strip_prefix("**/")).unwrap_or(&line);
        // Syncthing does not look into an ignored directory for a name at the top.
        let name = glob.strip_suffix("/**").unwrap_or(glob);
        let at_top = rooted && !name.contains('/') && !name.strip_suffix("**").unwrap_or(name).contains("**");
        let effect = match (keep, at_top) {
            (false, _) => Effect::Ignore,
            (true, true) => Effect::Keep,
            (true, false) => Effect::KeepInside,
        };
        Some(Pattern { effect, any_case, rooted, glob: parse(&mut glob.chars().peekable(), 0)? })
    }

    /// Also true for everything in a directory that matches. `names` are the places
    /// where the names in the path start.
    fn matches(&self, path: &str, names: &[usize]) -> bool {
        // Most files do not match most patterns, which their last or first part often shows at once.
        if let Some(Token::Text(text)) = self.glob.last() {
            let mut ends = names[1..].iter().map(|start| start - 1).chain([path.len()]);
            if !ends.any(|end| path.as_bytes()[..end].ends_with(text.as_bytes())) {
                return false;
            }
        }
        let starts = if self.rooted { &names[..1] } else { names };
        let starts: Vec<_> = match self.glob.first() {
            Some(Token::Text(text)) => starts.iter().copied().filter(|&i| path[i..].starts_with(text)).collect(),
            _ => starts.to_vec(),
        };
        if starts.is_empty() {
            return false;
        }
        advance(&self.glob, path, starts).into_iter().any(|end| matches!(path.as_bytes().get(end), None | Some(b'/')))
    }
}

/// Where the names in a path start.
fn names(path: &str) -> Vec<usize> {
    iter::once(0).chain(path.match_indices('/').map(|(i, _)| i + 1)).collect()
}

/// Reads up to the end, or up to the `,` or `}` that ends an alternative.
fn parse(chars: &mut Peekable<Chars<'_>>, nesting: usize) -> Option<Vec<Token>> {
    if nesting > MAX_NESTING {
        return None;
    }
    let mut tokens = Vec::new();
    while let Some(c) = chars.next_if(|c| nesting == 0 || !matches!(c, ',' | '}')) {
        let c = match c {
            '*' => {
                tokens.push(Token::Many { slash: chars.next_if_eq(&'*').is_some() });
                continue;
            }
            '?' => {
                tokens.push(Token::One { not: true, ranges: vec![('/', '/')] });
                continue;
            }
            '[' => {
                tokens.push(parse_range(chars)?);
                continue;
            }
            '{' => {
                let mut either = vec![parse(chars, nesting + 1)?];
                while chars.next() == Some(',') {
                    either.push(parse(chars, nesting + 1)?);
                }
                tokens.push(Token::Either(either));
                continue;
            }
            '\\' => match chars.next() {
                Some(c) => c,
                None => break,
            },
            c => c,
        };
        if let Some(Token::Text(text)) = tokens.last_mut() {
            text.push(c);
        } else {
            tokens.push(Token::Text(c.into()));
        }
    }
    Some(tokens)
}

/// Reads `a-z]` or `abc]`. Syncthing does not accept a mix of both.
fn parse_range(chars: &mut Peekable<Chars<'_>>) -> Option<Token> {
    let not = chars.next_if_eq(&'!').is_some();
    let mut ahead = chars.clone();
    let mut ranges = Vec::new();
    if let (Some(first), Some('-')) = (ahead.next(), ahead.next()) {
        *chars = ahead;
        let last = chars.next()?;
        if first > last || chars.next()? != ']' {
            return None;
        }
        ranges.push((first, last));
    } else {
        loop {
            let c = match chars.next()? {
                ']' => break,
                '\\' => chars.next()?,
                c => c,
            };
            ranges.push((c, c));
        }
    }
    (!ranges.is_empty()).then_some(Token::One { not, ranges })
}

/// Returns all places in the path where the tokens can end if they start at one of
/// the given places. Both are in ascending order. Going through all places at once
/// keeps this fast for any pattern.
fn advance(tokens: &[Token], path: &str, starts: Vec<usize>) -> Vec<usize> {
    tokens.iter().fold(starts, |starts, token| match token {
        Token::Text(text) => {
            starts.into_iter().filter(|&i| path[i..].starts_with(text)).map(|i| i + text.len()).collect()
        }
        Token::One { not, ranges } => {
            let accepted = |c: &char| ranges.iter().any(|(first, last)| (first..=last).contains(&c)) != *not;
            let next = |i: usize| path[i..].chars().next().filter(accepted).map(|c| i + c.len_utf8());
            starts.into_iter().filter_map(next).collect()
        }
        Token::Many { slash } => {
            let mut ends: Vec<usize> = Vec::new();
            for i in starts {
                if ends.last().is_some_and(|&last| i <= last) {
                    continue;
                }
                let stop = path[i..].find('/').filter(|_| !slash).map_or(path.len(), |n| i + n);
                ends.extend(path[i..stop].char_indices().map(|(n, _)| i + n));
                ends.push(stop);
            }
            ends
        }
        Token::Either(either) => {
            let mut ends: Vec<_> = either.iter().flat_map(|tokens| advance(tokens, path, starts.clone())).collect();
            ends.sort_unstable();
            ends.dedup();
            ends
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ignore(lines: &str) -> Ignore {
        Ignore(lines.lines().map(|line| Pattern::parse(line.trim()).unwrap()).collect())
    }

    /// The example in Syncthing's documentation.
    #[test]
    fn the_first_match_decides() {
        let ignore = ignore("(?d).DS_Store\n!frobble\n!quuz\nfoo\n*2\nqu*\n(?i)my pictures");
        for path in [".DS_Store", "foo", "bar/quux", "bar2/baz", "My Pictures/Img15.PNG"] {
            assert!(ignore.leaves_out(path), "{path}");
        }
        for path in ["foofoo", "bar/", "bar/baz", "bar/quuz", "bar2/", "bar2/frobble", "My Pictures/"] {
            assert!(!ignore.leaves_out(path), "{path}");
        }
    }

    #[test]
    fn exceptions_in_ignored_directories() {
        for (lines, yes, no) in [
            ("!/a\n*", "b/ b/a", "a/ a/b"),
            ("!/a/b\n*", "a/c b", "a/ a/b a/b/c"),
            ("!/a/**\n*", "a/", "a/b"),
            ("/a\n!b\n*", "a/ a/b", "c/ c/b"),
        ] {
            let ignore = ignore(lines);
            yes.split(' ').for_each(|path| assert!(ignore.leaves_out(path), "{lines} should leave out {path}"));
            no.split(' ').for_each(|path| assert!(!ignore.leaves_out(path), "{lines} should not leave out {path}"));
        }
    }

    #[test]
    fn patterns() {
        for (pattern, yes, no) in [
            ("foo", "foo a/foo foo/a a/foo/b", "foob a/bfoo Foo"),
            ("/foo", "foo foo/a", "a/foo"),
            ("foo/", "foo/a b/foo/a", "foo b/foo"),
            ("a/b", "a/b x/a/b/c", "a b a/x/b"),
            ("te*ne", "telephone tene a/telephone", "tele/phone"),
            ("te**ne", "telephone tele/sub/dir/phone", "telephones"),
            ("**/foo", "foo a/b/foo", "xfoo"),
            ("te??st", "tebest te\u{e9}\u{e9}st", "teb/st test"),
            ("*.[a-c]", "x.a x.c", "x.d x.-"),
            ("*.[!a-c]", "x.d", "x.a"),
            ("[ab\\]]x", "ax ]x", "cx"),
            ("{banana,pine*}.md", "banana.md pineapple.md", "apple.md {banana,pine}.md"),
            ("a{,b{c,d}}e", "ae abce abde", "abe"),
            ("\\{a\\}\\*", "{a}*", "a {a}b"),
            ("a,b}", "a,b}", "a"),
            ("(?i)\u{c9}t\u{e9}", "\u{e9}T\u{c9}", "ete"),
        ] {
            let ignore = ignore(pattern);
            yes.split(' ').for_each(|path| assert!(ignore.leaves_out(path), "{pattern} should match {path}"));
            no.split(' ').for_each(|path| assert!(!ignore.leaves_out(path), "{pattern} should not match {path}"));
        }
        for pattern in ["!", "(?i)", "[a", "[]", "[z-a]", "[a-zA-Z]", &"{".repeat(100_000)] {
            assert!(Pattern::parse(pattern).is_none(), "{pattern}");
        }
    }
}
