//! The characters an XML document can hold.

use std::io::{Error, ErrorKind, Result, Write};

/// A writer of an XML document that fails at the first character XML 1.0 does not have: a
/// control character but a tab or the end of a line, U+FFFE and U+FFFF. No reference stands
/// for one either.
pub(super) struct Checked<W>(pub W);

/// Whether a write failed at such a character.
pub(super) fn is_refusal(error: &Error) -> bool {
    error.get_ref().is_some_and(|inner| inner.is::<Foreign>())
}

/// What a [`Checked`] fails with.
#[derive(Debug)]
struct Foreign {
    character: u32,
    /// The end of the line ahead of it.
    ahead: String,
}

impl std::error::Error for Foreign {}

impl std::fmt::Display for Foreign {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Foreign { character, ahead } = self;
        write!(f, "no XML document can hold the character U+{character:04X}, which stands behind `{ahead}`")
    }
}

/// Where `text` has such a character, and the character.
fn foreign(text: &[u8]) -> Option<(usize, u32)> {
    let control = |b: &u8| *b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r');
    if let Some(at) = text.iter().position(control) {
        return Some((at, text[at].into()));
    }
    let noncharacter = |of: &[u8]| of[0] == 0xEF && of[1] == 0xBF && matches!(of[2], 0xBE | 0xBF);
    let at = text.windows(3).position(noncharacter)?;
    Some((at, 0xFF40 + u32::from(text[at + 2])))
}

impl<W: Write> Write for Checked<W> {
    fn write(&mut self, text: &[u8]) -> Result<usize> {
        let Some((at, character)) = foreign(text) else { return self.0.write(text) };
        let line = String::from_utf8_lossy(&text[..at]);
        let ahead: String = line.rsplit('\n').next().unwrap_or_default().trim_start().chars().rev().take(120).collect();
        Err(Error::new(ErrorKind::InvalidData, Foreign { character, ahead: ahead.chars().rev().collect() }))
    }

    fn flush(&mut self) -> Result<()> {
        self.0.flush()
    }
}
