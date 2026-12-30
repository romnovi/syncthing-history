//! Turns file contents into text, or decides that they are not text.

use serde::Serialize;

pub struct Text {
    pub content: String,
    pub info: TextInfo,
}

/// Details that a line-by-line view cannot show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TextInfo {
    pub encoding: &'static str,
    /// `LF`, `CRLF`, `mixed`, or `none` for a single line.
    pub line_endings: &'static str,
    pub final_newline: bool,
}

/// Whether the start of a file is enough to tell that it is not text.
pub fn is_binary(start: &[u8]) -> bool {
    start.contains(&0) && !matches!(start, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..])
}

/// Removes the unfinished line at the end, for a file of which only the start was read.
pub fn cut(start: &mut Vec<u8>) {
    let newline: &[u8] = match start.as_slice() {
        [0xFF, 0xFE, ..] => b"\n\0",
        [0xFE, 0xFF, ..] => b"\0\n",
        _ => b"\n",
    };
    let lines = start.chunks_exact(newline.len()).rposition(|unit| unit == newline);
    start.truncate(lines.map_or(0, |i| (i + 1) * newline.len()));
}

/// Returns `None` for binary content.
pub fn decode(bytes: Vec<u8>) -> Option<Text> {
    let (content, encoding) = match bytes.as_slice() {
        [0xEF, 0xBB, 0xBF, rest @ ..] => (String::from_utf8(rest.to_vec()).ok()?, "UTF-8 with BOM"),
        [0xFF, 0xFE, rest @ ..] => (utf16(rest, u16::from_le_bytes)?, "UTF-16 LE"),
        [0xFE, 0xFF, rest @ ..] => (utf16(rest, u16::from_be_bytes)?, "UTF-16 BE"),
        start if is_binary(start) => return None,
        _ => match String::from_utf8(bytes) {
            Ok(content) => (content, "UTF-8"),
            Err(error) => {
                // An older 8-bit encoding. Which one cannot be known, but Latin-1
                // maps every byte to a character, so the diff itself is still right.
                let bytes = error.into_bytes();
                if bytes.iter().any(|b| matches!(b, 0..=8 | 11 | 14..=26 | 28..=31 | 127)) {
                    return None;
                }
                (bytes.iter().map(|b| char::from(*b)).collect(), "unknown, shown as Latin-1")
            }
        },
    };
    if content.contains('\0') {
        return None;
    }
    let newlines = content.matches('\n').count();
    let crlf = content.matches("\r\n").count();
    let info = TextInfo {
        encoding,
        line_endings: match (newlines, crlf) {
            (0, _) => "none",
            (_, 0) => "LF",
            (all, crlf) if all == crlf => "CRLF",
            _ => "mixed",
        },
        final_newline: content.ends_with('\n'),
    };
    Some(Text { content, info })
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (units, []) = bytes.as_chunks::<2>() else { return None };
    char::decode_utf16(units.iter().map(|pair| unit(*pair))).collect::<Result<_, _>>().ok()
}

/// Lines without their line endings, so that a file converted from CRLF to LF
/// does not show up as completely rewritten. [`TextInfo`] reports that instead.
pub fn lines(content: &str) -> impl Iterator<Item = &str> {
    content.split_inclusive('\n').map(|line| {
        let line = line.strip_suffix('\n').unwrap_or(line);
        line.strip_suffix('\r').unwrap_or(line)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> Option<(String, &'static str)> {
        decode(bytes.to_vec()).map(|t| (t.content, t.info.encoding))
    }

    #[test]
    fn recognises_encodings() {
        assert_eq!(read("Crème brûlée".as_bytes()), Some(("Crème brûlée".into(), "UTF-8")));
        assert_eq!(read(b"\xEF\xBB\xBFhi"), Some(("hi".into(), "UTF-8 with BOM")));
        assert_eq!(read(b"\xFF\xFEh\0i\0"), Some(("hi".into(), "UTF-16 LE")));
        assert_eq!(read(b"\xFE\xFF\0h\0i"), Some(("hi".into(), "UTF-16 BE")));
        assert_eq!(read(b"caf\xE9\n"), Some(("café\n".into(), "unknown, shown as Latin-1")));
        assert_eq!(read(b""), Some((String::new(), "UTF-8")));
    }

    #[test]
    fn cuts_after_a_full_line() {
        for (start, end) in [
            (b"a\nb\n\xC3".as_slice(), b"a\nb\n".as_slice()),
            (b"no line", b""),
            (b"\xFF\xFE\x0A\x0A\n\0h\0i", b"\xFF\xFE\x0A\x0A\n\0"),
            (b"\xFE\xFF\0h\0\n\x0A\0\0", b"\xFE\xFF\0h\0\n"),
        ] {
            let mut bytes = start.to_vec();
            cut(&mut bytes);
            assert_eq!(bytes, end);
        }
    }

    #[test]
    fn rejects_binary_content() {
        for bytes in [
            b"\x89PNG\r\n\x1a\n\0\0".as_slice(),
            b"%PDF-1.7\n\xE2\xE3\x01",
            b"text\0",
            b"\xFF\xFEh\0i",     // odd length
            b"\xFF\xFE\x00\xD8", // half a surrogate pair
            b"\xFF\xFE\0\0",
        ] {
            assert_eq!(read(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn describes_line_endings() {
        let info = |s: &str| {
            let info = decode(s.as_bytes().to_vec()).unwrap().info;
            (info.line_endings, info.final_newline)
        };
        assert_eq!(info("a\nb"), ("LF", false));
        assert_eq!(info("a\r\nb\r\n"), ("CRLF", true));
        assert_eq!(info("a\r\nb\n"), ("mixed", true));
        assert_eq!(info("a"), ("none", false));
        assert_eq!(lines("a\r\n\nb\n").collect::<Vec<_>>(), ["a", "", "b"]);
        assert_eq!(lines("").count(), 0);
    }
}
