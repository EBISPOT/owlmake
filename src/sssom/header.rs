//! The metadata header of a table, as YAML.
//!
//! In the Python convention a line of the header is folded where a space stands past the eightieth column, a text
//! is quoted where it would otherwise be read as something else, and a date is a date
//! only where the set was given one.

use std::fmt::Write;

use serde_yaml::{Mapping, Value};

/// `header` as YAML with nothing folded, each text plain where YAML can have it so and in
/// double quotes elsewhere, and the items of a list deeper than the key they belong to.
pub fn to_plain_yaml(header: &Mapping) -> String {
    let mut out = String::new();
    for (key, value) in header {
        plain_entry(&mut out, key, value, 0);
    }
    out
}

/// A key and its value, at `indent`, which the line is at already.
fn plain_entry(out: &mut String, key: &Value, value: &Value, indent: usize) {
    out.push_str(&plain_text(key));
    out.push(':');
    match value {
        Value::Sequence(items) if !items.is_empty() => {
            out.push('\n');
            for item in items {
                out.extend(std::iter::repeat_n(' ', indent + INDENT));
                out.push_str("- ");
                match item {
                    Value::Mapping(entries) => plain_entries(out, entries, indent + 2 * INDENT),
                    item => {
                        out.push_str(&plain_text(item));
                        out.push('\n');
                    }
                }
            }
        }
        Value::Mapping(entries) if !entries.is_empty() => {
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', indent + INDENT));
            plain_entries(out, entries, indent + INDENT);
        }
        Value::Sequence(_) => out.push_str(" []\n"),
        Value::Mapping(_) => out.push_str(" {}\n"),
        value => {
            out.push(' ');
            out.push_str(&plain_text(value));
            out.push('\n');
        }
    }
}

/// The entries of a mapping, whose first stands where the line is.
fn plain_entries(out: &mut String, entries: &Mapping, indent: usize) {
    for (at, (key, value)) in entries.iter().enumerate() {
        if at > 0 {
            out.extend(std::iter::repeat_n(' ', indent));
        }
        plain_entry(out, key, value, indent);
    }
}

/// A scalar, in double quotes where a plain one would not be read as the text it is.
fn plain_text(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Null => return "null".to_string(),
        other => return super::value_to_cell(other),
    };
    let ends_word = |c: Option<char>| c.is_none_or(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{feff}'));
    let mut chars = text.chars();
    let mut quoted = match chars.next() {
        None | Some(' ' | '!' | '"' | '#' | '%' | '&' | '\'' | '*' | ',' | '>' | '@' | '[' | ']' | '`' | '{' | '|' | '}') => true,
        Some('-' | ':' | '?') => ends_word(chars.next()),
        // One that a reader takes for no value at all.
        _ => matches!(text.as_str(), "~" | "null" | "Null" | "NULL"),
    };
    let mut written = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let escape = match c {
            '\0' => "\\0",
            '\u{7}' => "\\a",
            '\u{8}' => "\\b",
            '\t' => "\\t",
            '\n' => "\\n",
            '\u{b}' => "\\v",
            '\u{c}' => "\\f",
            '\r' => "\\r",
            '\u{1b}' => "\\e",
            '\\' => "\\\\",
            '\u{85}' => "\\N",
            '\u{a0}' => "\\_",
            '\u{2028}' => "\\L",
            '\u{2029}' => "\\P",
            '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' => {
                quoted = true;
                let _ = write!(written, "\\x{:02x}", c as u32);
                continue;
            }
            _ => {
                quoted |= match c {
                    ':' => chars.peek().is_none_or(|next| *next == ' '),
                    ' ' => chars.peek().is_none_or(|next| *next == '#'),
                    _ => false,
                };
                written.push(c);
                continue;
            }
        };
        quoted = true;
        written.push_str(escape);
    }
    match quoted {
        true => format!("\"{}\"", written.replace('"', "\\\"")),
        false => written,
    }
}

/// The column past which a line is folded at the next space.
const WIDTH: usize = 80;
/// How much deeper the lines of what belongs to a key or an item stand.
const INDENT: usize = 2;

/// `header` as YAML, its keys in the order they are in and those of a mapping in it sorted. A text in a slot `is_date` answers
/// for is written as a date; where not `unicode`, a character outside ASCII is written as
/// its escape.
pub fn to_yaml(header: &Mapping, is_date: impl Fn(&str) -> bool, unicode: bool) -> String {
    let mut out = Yaml { text: String::new(), column: 0, unicode };
    for (key, value) in header {
        match (key, value) {
            (Value::String(slot), Value::String(date)) if is_date(slot) => {
                out.put(&format!("{slot}: {date}"));
                out.new_line(0);
            }
            _ => out.entry(key, value, 0),
        }
    }
    out.text
}

/// Whether a value is a list or a mapping with something in it, which has lines of its own.
fn has_lines(value: &Value) -> bool {
    match value {
        Value::Sequence(items) => !items.is_empty(),
        Value::Mapping(entries) => !entries.is_empty(),
        _ => false,
    }
}

struct Yaml {
    text: String,
    /// The column the next character stands in.
    column: usize,
    unicode: bool,
}

impl Yaml {
    fn put(&mut self, text: &str) {
        self.text.push_str(text);
        self.column += text.chars().count();
    }

    fn new_line(&mut self, indent: usize) {
        self.text.push('\n');
        self.text.extend(std::iter::repeat_n(' ', indent));
        self.column = indent;
    }

    /// A key of a mapping at `indent`, which the line is at, and its value, to the end of
    /// the last line of it. The items of a list stand where the key does.
    fn entry(&mut self, key: &Value, value: &Value, indent: usize) {
        self.scalar(key, indent + INDENT, false);
        self.put(":");
        if has_lines(value) {
            let indent = if value.is_sequence() { indent } else { indent + INDENT };
            self.new_line(indent);
            self.lines(value, indent);
        } else {
            self.put(" ");
            self.scalar(value, indent + INDENT, true);
            self.new_line(0);
        }
    }

    /// The lines of a list or a mapping at `indent`, which the line is at.
    fn lines(&mut self, value: &Value, indent: usize) {
        match value {
            Value::Sequence(items) => {
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        self.pad(indent);
                    }
                    self.put("- ");
                    if has_lines(item) {
                        self.lines(item, indent + INDENT);
                    } else {
                        self.scalar(item, indent + INDENT, true);
                        self.new_line(0);
                    }
                }
            }
            // The keys of a mapping are in order.
            Value::Mapping(entries) => {
                let mut entries: Vec<_> = entries.iter().collect();
                entries.sort_by_key(|(key, _)| super::value_to_cell(key));
                for (i, (key, value)) in entries.into_iter().enumerate() {
                    if i > 0 {
                        self.pad(indent);
                    }
                    self.entry(key, value, indent);
                }
            }
            _ => {}
        }
    }

    fn pad(&mut self, indent: usize) {
        self.put(&" ".repeat(indent));
    }

    /// A value that is no list and no mapping with anything in it. Its further lines stand
    /// at `indent`; it has none where not `fold`.
    fn scalar(&mut self, value: &Value, indent: usize, fold: bool) {
        match value {
            Value::Null => self.put("null"),
            Value::Bool(truth) => self.put(if *truth { "true" } else { "false" }),
            Value::Number(number) => {
                let text = match number.as_f64().filter(|_| number.is_f64()) {
                    Some(f) if f.is_nan() => ".nan".to_string(),
                    Some(f) if f.is_infinite() => if f > 0.0 { ".inf" } else { "-.inf" }.to_string(),
                    Some(f) => super::table::number_cell(f),
                    None => number.to_string(),
                };
                // `1e-07` is a text; the number has a point.
                self.put(&if text.contains('e') && !text.contains('.') { text.replacen('e', ".0e", 1) } else { text });
            }
            Value::String(text) => self.string(text, indent, fold),
            Value::Sequence(_) => self.put("[]"),
            Value::Mapping(_) => self.put("{}"),
            Value::Tagged(tagged) => self.scalar(&tagged.value, indent, fold),
        }
    }

    fn string(&mut self, text: &str, indent: usize, fold: bool) {
        match style_of(text, self.unicode) {
            Style::Plain => self.folded(text, indent, fold, false),
            Style::Single => {
                self.put("'");
                self.folded(&text.replace('\'', "''"), indent, fold, true);
                self.put("'");
            }
            Style::Double => self.double_quoted(text, indent, fold),
        }
    }

    /// The words of `text`, a new line in place of a space that stands past the width. A
    /// run of several spaces is never folded, nor, between quotes, one at either end.
    fn folded(&mut self, text: &str, indent: usize, fold: bool, quoted: bool) {
        let mut rest = text;
        while !rest.is_empty() {
            let word = rest.find(' ').unwrap_or(rest.len());
            self.put(&rest[..word]);
            rest = &rest[word..];
            let spaces = rest.len() - rest.trim_start_matches(' ').len();
            let at_an_end = quoted && (rest.len() == text.len() || rest.len() == spaces);
            if spaces == 1 && fold && self.column > WIDTH && !at_an_end {
                self.new_line(indent);
            } else {
                self.put(&rest[..spaces]);
            }
            rest = &rest[spaces..];
        }
    }

    fn double_quoted(&mut self, text: &str, indent: usize, fold: bool) {
        self.put("\"");
        let characters: Vec<char> = text.chars().collect();
        // The characters from `start` on are still to be written.
        let mut start = 0;
        for end in 0..=characters.len() {
            let c = characters.get(end).copied();
            if c.is_none_or(|c| escape_of(c, self.unicode).is_some()) {
                let run: String = characters[start.min(end)..end].iter().collect();
                self.put(&run);
                start = end;
                if let Some(escape) = c.and_then(|c| escape_of(c, self.unicode)) {
                    self.put(&escape);
                    start = end + 1;
                }
            }
            let inside = end > 0 && end + 1 < characters.len();
            if fold && inside && (c == Some(' ') || start >= end) && self.column + end > WIDTH + start {
                if start < end {
                    let run: String = characters[start..end].iter().collect();
                    self.put(&run);
                    start = end;
                }
                self.put("\\");
                self.new_line(indent);
                if characters.get(start) == Some(&' ') {
                    self.put("\\");
                }
            }
        }
        self.put("\"");
    }
}

/// The escape a character is written as between double quotes, where it needs one.
fn escape_of(c: char, unicode: bool) -> Option<String> {
    let letter = match c {
        '\0' => "0",
        '\x07' => "a",
        '\x08' => "b",
        '\t' => "t",
        '\n' => "n",
        '\x0b' => "v",
        '\x0c' => "f",
        '\r' => "r",
        '\x1b' => "e",
        '"' => "\"",
        '\\' => "\\",
        '\u{85}' => "N",
        '\u{a0}' if !unicode => "_",
        '\u{2028}' => "L",
        '\u{2029}' => "P",
        ' '..='~' => return None,
        '\u{feff}' => return Some("\\uFEFF".to_string()),
        '\u{a0}'..='\u{fffd}' if unicode => return None,
        _ => {
            let mut escape = String::new();
            let _ = match c as u32 {
                code @ ..=0xff => write!(escape, "\\x{code:02X}"),
                code @ ..=0xffff => write!(escape, "\\u{code:04X}"),
                code => write!(escape, "\\U{code:08X}"),
            };
            return Some(escape);
        }
    };
    Some(format!("\\{letter}"))
}

enum Style {
    Plain,
    Single,
    Double,
}

/// How a text is written: as it is where that reads back as the text, else in single
/// quotes, and in double ones where it has a character that needs an escape or a line
/// break, which the comment lines of a header have no other place for.
fn style_of(text: &str, unicode: bool) -> Style {
    let written = |c: char| match c {
        ' '..='~' => true,
        '\u{a0}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10fffe}' => {
            unicode && !matches!(c, '\u{feff}' | '\u{2028}' | '\u{2029}')
        }
        _ => false,
    };
    if !text.chars().all(written) {
        return Style::Double;
    }
    let characters: Vec<char> = text.chars().collect();
    let space_at = |i: usize| characters.get(i).is_none_or(|c| *c == ' ');
    let has_a_meaning = |(i, c): (usize, &char)| match c {
        '#' => i == 0 || characters[i - 1] == ' ',
        ':' => space_at(i + 1),
        '?' | '-' if i == 0 => space_at(1),
        ',' | '[' | ']' | '{' | '}' | '&' | '*' | '!' | '|' | '>' | '\'' | '"' | '%' | '@' | '`' => i == 0,
        _ => false,
    };
    let plain = !text.is_empty()
        && !text.starts_with(' ')
        && !text.ends_with(' ')
        && !text.starts_with("---")
        && !text.starts_with("...")
        && !characters.iter().enumerate().any(has_a_meaning)
        && !super::io::reads_as_a_value_in_yaml_1_1(text);
    if plain { Style::Plain } else { Style::Single }
}
