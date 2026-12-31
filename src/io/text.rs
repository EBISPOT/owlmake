//! Text as a command reads it: a table, a list of terms, a query, an ontology document.
//!
//! What is no UTF-8 in it is read as the replacement character `�`, one for each run of bytes
//! that might have begun a character and does not go on as one, and a warning says where the
//! first is. A table that a spreadsheet saved in another encoding is read so, and what it says
//! in ASCII stands.

use std::fmt::Display;
use std::path::Path;

/// The text of the file at `path`.
pub(crate) fn read(path: &Path) -> std::io::Result<String> {
    Ok(of(std::fs::read(path)?, path.display()))
}

/// `bytes` as text. `named` is what the warning calls them.
pub(crate) fn of(bytes: Vec<u8>, named: impl Display) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| {
        let Replaced { text, count, line } = replaced(e.as_bytes());
        let places = if count == 1 { "one place".to_string() } else { format!("{count} places") };
        eprintln!("warning: {named} holds what is no UTF-8 in {places}, the first on line {line}: read as `�`");
        text
    })
}

/// A text with `�` for what was no UTF-8 in it.
struct Replaced {
    text: String,
    /// How many there are.
    count: usize,
    /// The line of the first, from 1.
    line: usize,
}

fn replaced(bytes: &[u8]) -> Replaced {
    let mut out = Replaced { text: String::with_capacity(bytes.len()), count: 0, line: 1 };
    let mut rest = bytes;
    loop {
        let valid = match std::str::from_utf8(rest) {
            Ok(text) => {
                out.text.push_str(text);
                return out;
            }
            Err(e) => {
                let (valid, wrong) = rest.split_at(e.valid_up_to());
                // One that writes half of a pair of UTF-16 is one character.
                let is_a_half = matches!(wrong, [0xED, 0xA0..=0xBF, 0x80..=0xBF, ..]);
                rest = &wrong[if is_a_half { 3 } else { e.error_len().unwrap_or(wrong.len()) }..];
                valid
            }
        };
        out.text.push_str(&String::from_utf8_lossy(valid));
        if out.count == 0 {
            out.line += valid.iter().filter(|b| **b == b'\n').count();
        }
        out.count += 1;
        out.text.push(char::REPLACEMENT_CHARACTER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_no_utf8_is_read_as_the_replacement_character() {
        let said = |bytes: &[u8]| replaced(bytes).text;
        assert_eq!(said(b"K\xe1rm\xe1n line"), "K\u{fffd}rm\u{fffd}n line");
        assert_eq!(said("é \u{1F600}".as_bytes()), "é \u{1F600}");
        // A character that is cut short is one, whatever there is of it, and so is each byte that
        // begins none.
        assert_eq!(said(b"a\xe2\x82"), "a\u{fffd}");
        assert_eq!(said(b"\xf0\x9f\x98a"), "\u{fffd}a");
        assert_eq!(said(b"\xf0\x9fa\xff\xfe"), "\u{fffd}a\u{fffd}\u{fffd}");
        assert_eq!(said(b"\xe0\x80\xc0\xaf"), "\u{fffd}\u{fffd}\u{fffd}\u{fffd}");
        assert_eq!(said(b"\xed\xa0\x80-\xed\xa0"), "\u{fffd}-\u{fffd}\u{fffd}");
    }

    #[test]
    fn the_first_place_is_told_by_its_line() {
        let read = replaced(b"a\nb\nc \xe1\nd \x92 \x92\n");
        assert_eq!((read.count, read.line), (3, 3));
    }
}
