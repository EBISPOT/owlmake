//! How a plan file is written as YAML.
//!
//! A file is written one field to a line, except where a value is plain. A
//! list of plain values is written in brackets (`needs: [a.owl, b.owl]`), on
//! one line where that stays within [`WIDTH`] columns and across as many as
//! it takes where it does not. A map of plain values and such lists is
//! written in braces (`- {op: touch, paths: [a]}`) where it fits on one line.
//! The entries of the file — a top-level key's value and the elements of its
//! list — are never written in braces, so every target opens a line of its
//! own.
//!
//! A value is written this way only where the text reads back as the value,
//! so what is written is the document whatever its texts hold.

use anyhow::{bail, Context, Result};
use serde_json::Value;

/// The column a line with a value written on it may reach.
pub const WIDTH: usize = 120;

/// `value` as a YAML document.
pub fn to_string(value: &Value) -> Result<String> {
    // Each value written on one line is held aside, and a mark the document
    // does not hold stands for it while the rest is laid out.
    let held = serde_json::to_string(value)?;
    let mut opens = String::from("__one_line_");
    while held.contains(&opens) {
        opens.push('_');
    }
    let mut lines = Vec::new();
    let laid_out =
        lay_out(value, At { indent: 0, column: 0, depth: 0, entry: true, element: false }, &opens, &mut lines);
    let block = serde_yaml::to_string(&laid_out)?;
    let mut text = String::with_capacity(block.len());
    let mut rest = block.as_str();
    while let Some(at) = rest.find(&opens) {
        text.push_str(&rest[..at]);
        let number = &rest[at + opens.len()..];
        let digits = number.len() - number.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let line = number[..digits].parse::<usize>().ok().and_then(|n| lines.get(n));
        let (Some(line), true) = (line, number[digits..].starts_with(CLOSES)) else {
            bail!("internal: a value written on one line was not found where the plan file holds it");
        };
        text.push_str(line);
        rest = &number[digits + CLOSES.len()..];
    }
    text.push_str(rest);
    let read: Value = serde_yaml::from_str(&text).context("internal: the plan file as written is not YAML")?;
    if read != *value {
        bail!("internal: the plan file as written does not read back as the plan");
    }
    Ok(text)
}

/// What closes the mark that stands for a value written on one line.
const CLOSES: &str = "__";

/// Where a value stands in the document.
#[derive(Clone, Copy)]
struct At {
    /// The column the lines of the value open at, where it takes several.
    indent: usize,
    /// The column the value opens at, where it is written on one line.
    column: usize,
    /// How many lists and maps the value is within.
    depth: usize,
    /// Whether the value is an entry of the file: a map that is one opens a
    /// line with each of its fields.
    entry: bool,
    /// Whether the value is an element of a list: a map of one field that is
    /// one takes a line either way, and is written as the rest are.
    element: bool,
}

/// `value` with a mark for every value written on one line, which `lines`
/// then holds at the mark's number.
fn lay_out(value: &Value, at: At, opens: &str, lines: &mut Vec<String>) -> Value {
    if let Some(line) = on_one_line(value, at) {
        lines.push(line);
        return Value::String(format!("{opens}{}{CLOSES}", lines.len() - 1));
    }
    match value {
        Value::Object(map) => {
            // What an element of a top-level list is made as, for each file
            // of a pattern or each of several names, is an entry as the
            // element is.
            let states_an_entry = at.entry && at.depth == 2 && map.contains_key("each");
            Value::Object(
                map.iter()
                    .map(|(key, inner)| {
                        let column = at.indent + key.chars().count() + 2;
                        let indent = if inner.is_array() { at.indent } else { at.indent + 2 };
                        let entry = at.depth == 0 || (states_an_entry && key == "as");
                        let within = At { indent, column, depth: at.depth + 1, entry, element: false };
                        (key.clone(), lay_out(inner, within, opens, lines))
                    })
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| {
                    let within = At {
                        indent: at.indent + 2,
                        column: at.indent + 2,
                        depth: at.depth + 1,
                        entry: at.depth == 1,
                        element: true,
                    };
                    lay_out(item, within, opens, lines)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `value` in brackets or braces, where it is written that way.
fn on_one_line(value: &Value, at: At) -> Option<String> {
    let fits = |line: &str| at.column + line.chars().count() <= WIDTH;
    let written = match value {
        Value::Array(items) if !items.is_empty() => {
            let words: Vec<String> = items.iter().map(word).collect::<Option<_>>()?;
            let line = format!("[{}]", words.join(", "));
            if fits(&line) { line } else { across_lines(&words, at) }
        }
        Value::Object(map) if !map.is_empty() && !at.entry && !(at.element && map.len() == 1) => {
            let fields: Option<Vec<String>> = map
                .iter()
                .map(|(key, inner)| {
                    let inner = match inner {
                        Value::Array(items) => list(items)?,
                        Value::Object(map) if map.is_empty() => "{}".to_string(),
                        Value::Object(_) => return None,
                        plain => word(plain)?,
                    };
                    Some(format!("{}: {inner}", text(key)?))
                })
                .collect();
            let line = format!("{{{}}}", fields?.join(", "));
            if !fits(&line) {
                return None;
            }
            line
        }
        _ => return None,
    };
    serde_yaml::from_str::<Value>(&written).is_ok_and(|read| read == *value).then_some(written)
}

/// A list of plain values on one line.
fn list(items: &[Value]) -> Option<String> {
    let words: Option<Vec<String>> = items.iter().map(word).collect();
    Some(format!("[{}]", words?.join(", ")))
}

/// A list of `words` that passes the width on one line: as many of them to a
/// line as fit, each line after the first two columns in from where the
/// lines of the value open.
fn across_lines(words: &[String], at: At) -> String {
    let continues_at = at.indent + 2;
    let mut written = String::from("[");
    let mut column = at.column + 1;
    for (n, word) in words.iter().enumerate() {
        let width = word.chars().count();
        if n > 0 {
            // The word, the space before it and the comma or bracket after.
            if column + width + 2 > WIDTH {
                written.push('\n');
                written.push_str(&" ".repeat(continues_at));
                column = continues_at;
            } else {
                written.push(' ');
                column += 1;
            }
        }
        written.push_str(word);
        written.push(if n + 1 < words.len() { ',' } else { ']' });
        column += width + 1;
    }
    written
}

/// A plain value as one word of a line.
fn word(value: &Value) -> Option<String> {
    match value {
        Value::Null => Some("null".to_string()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => text(s),
        Value::Array(_) | Value::Object(_) => None,
    }
}

/// A text as one word of a line: as it is where it is a name, a path or an
/// option that every reader of YAML takes for a text, and quoted otherwise.
/// A text of several lines is not written on one.
fn text(text: &str) -> Option<String> {
    if text.contains('\n') {
        return None;
    }
    // A word that opens with a digit may be read as a number, a date or a
    // time, and these words as a truth value or as nothing.
    const READ_AS_A_VALUE: [&str; 9] = ["y", "n", "yes", "no", "on", "off", "true", "false", "null"];
    let opens_as_a_word = text
        .trim_start_matches(['-', '.', '/'])
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_');
    let plain = opens_as_a_word
        && text.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | ':' | '@' | '%' | '+' | '=' | '-'))
        && text
            .char_indices()
            .filter(|(_, c)| *c == ':')
            .all(|(at, _)| text[at + 1..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '/'))
        && !READ_AS_A_VALUE.contains(&text.to_lowercase().as_str())
        && serde_yaml::from_str::<Value>(text).is_ok_and(|read| read == Value::String(text.to_string()));
    Some(if plain { text.to_string() } else { serde_json::to_string(text).ok()? })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn short_lists_and_plain_steps_are_written_on_one_line() {
        let plan = json!({
            "id": "x",
            "export_formats": ["owl", "obo"],
            "targets": [
                {
                    "target": "src/ontology/a.owl",
                    "needs": ["src/ontology/b.owl"],
                    "steps": [
                        { "op": "touch", "paths": ["src/ontology/a.owl"] },
                        { "op": "relax" },
                        { "op": "shell", "command": "grep -hi a b.txt | sort -u > a.tmp" },
                        {
                            "op": "annotate",
                            "version_iri": "http://purl.obolibrary.org/obo/x/releases/{version}/a.owl",
                            "annotations": [{ "property": "owl:versionInfo", "value": "{version}" }]
                        }
                    ],
                    "intermediate": true
                },
                { "target": "all", "needs": ["src/ontology/a.owl"] }
            ]
        });
        let written = to_string(&plan).unwrap();
        assert_eq!(
            written,
            "id: x\n\
             export_formats: [owl, obo]\n\
             targets:\n\
             - target: src/ontology/a.owl\n\
             \x20 needs: [src/ontology/b.owl]\n\
             \x20 steps:\n\
             \x20 - {op: touch, paths: [src/ontology/a.owl]}\n\
             \x20 - op: relax\n\
             \x20 - {op: shell, command: \"grep -hi a b.txt | sort -u > a.tmp\"}\n\
             \x20 - op: annotate\n\
             \x20   version_iri: http://purl.obolibrary.org/obo/x/releases/{version}/a.owl\n\
             \x20   annotations:\n\
             \x20   - {property: owl:versionInfo, value: \"{version}\"}\n\
             \x20 intermediate: true\n\
             - target: all\n\
             \x20 needs: [src/ontology/a.owl]\n"
        );
    }

    #[test]
    fn a_list_that_would_pass_the_width_is_written_across_lines() {
        let long: Vec<String> = (0..9).map(|n| format!("src/ontology/imports/import_{n}.owl")).collect();
        let plan = json!({
            "phony": long,
            "targets": [{ "target": "all", "needs": long, "steps": [{ "op": "merge", "inputs": long, "collapse": true }] }]
        });
        let written = to_string(&plan).unwrap();
        assert_eq!(
            written,
            "phony: [src/ontology/imports/import_0.owl, src/ontology/imports/import_1.owl, src/ontology/imports/import_2.owl,\n\
             \x20 src/ontology/imports/import_3.owl, src/ontology/imports/import_4.owl, src/ontology/imports/import_5.owl,\n\
             \x20 src/ontology/imports/import_6.owl, src/ontology/imports/import_7.owl, src/ontology/imports/import_8.owl]\n\
             targets:\n\
             - target: all\n\
             \x20 needs: [src/ontology/imports/import_0.owl, src/ontology/imports/import_1.owl, src/ontology/imports/import_2.owl,\n\
             \x20   src/ontology/imports/import_3.owl, src/ontology/imports/import_4.owl, src/ontology/imports/import_5.owl,\n\
             \x20   src/ontology/imports/import_6.owl, src/ontology/imports/import_7.owl, src/ontology/imports/import_8.owl]\n\
             \x20 steps:\n\
             \x20 - op: merge\n\
             \x20   inputs: [src/ontology/imports/import_0.owl, src/ontology/imports/import_1.owl, src/ontology/imports/import_2.owl,\n\
             \x20     src/ontology/imports/import_3.owl, src/ontology/imports/import_4.owl, src/ontology/imports/import_5.owl,\n\
             \x20     src/ontology/imports/import_6.owl, src/ontology/imports/import_7.owl, src/ontology/imports/import_8.owl]\n\
             \x20   collapse: true\n"
        );
        assert!(written.lines().all(|line| line.chars().count() <= WIDTH), "{written}");
    }

    #[test]
    fn a_text_that_would_read_as_something_else_is_quoted() {
        let plan = json!({
            "targets": [{
                "target": "t",
                "needs": ["2024", "true", "null", "a b", "a,b", "~", "x: y", "#c", "{each:name}", "", "-", "-1"],
                "order_only": ["--select", "-x", "a=b", "owl:Thing", "http://example.org/a#b", "../a/b.owl"],
                "when": ["0000467", "2019-06-29", "1.6.0", "Yes", "off", ".inf", "12:30"],
                "steps": [{ "op": "print", "text": "two\nlines" }, { "op": "print", "text": "it's \"quoted\"" }]
            }]
        });
        let written = to_string(&plan).unwrap();
        assert!(
            written.contains(
                "needs: [\"2024\", \"true\", \"null\", \"a b\", \"a,b\", \"~\", \"x: y\", \"#c\", \"{each:name}\", \"\", \"-\", \"-1\"]"
            ),
            "{written}"
        );
        assert!(
            written.contains("order_only: [--select, -x, a=b, owl:Thing, \"http://example.org/a#b\", ../a/b.owl]"),
            "{written}"
        );
        // What a reader may take for a number, a date, a time or a truth value.
        assert!(
            written.contains("when: [\"0000467\", \"2019-06-29\", \"1.6.0\", \"Yes\", \"off\", \".inf\", \"12:30\"]"),
            "{written}"
        );
        assert!(written.contains("  - {op: print, text: \"it's \\\"quoted\\\"\"}\n"), "{written}");
        // A text of two lines keeps the step one field to a line.
        assert!(written.contains("  - op: print\n    text: |-\n      two\n      lines\n"), "{written}");
    }

    #[test]
    fn a_document_that_holds_the_mark_is_written_whole() {
        let plan = json!({ "id": "__one_line_0__", "export_formats": ["__one_line_", "owl"] });
        let written = to_string(&plan).unwrap();
        assert_eq!(written, "id: __one_line_0__\nexport_formats: [__one_line_, owl]\n");
    }
}
