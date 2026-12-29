//! How a plan file is written as YAML.
//!
//! What fits on a line of [`WIDTH`] columns is written on one, a list in brackets
//! (`needs: [a.owl, b.owl]`) and a map in braces (`- {op: touch, paths: [a]}`), with
//! what each holds. A list of several maps has a line for each of them, and so have a
//! list of several steps, a command line among them, and the entries of the file: a target opens a line of its own, whether it is one line
//! (`- {target: all, needs: [a.owl]}`) or a line for each of its fields.
//!
//! A list of plain values that passes the width is written in brackets across as many
//! lines as it takes. So is a map in braces that is no entry, where that takes fewer
//! than a line for each field, and it breaks after a field or an element of a list.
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
        lay_out(value, At { indent: 0, column: 0, depth: 0, entry: true, element: false, steps: false }, &opens, &mut lines);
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
    /// Whether the value is a list of steps, or one of the lines of a recipe.
    steps: bool,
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
                        let steps = is_steps(key);
                        let within = At { indent, column, depth: at.depth + 1, entry, element: false, steps };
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
                        steps: at.steps && item.is_array(),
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
            let words: Vec<String> = items.iter().map(within_a_line).collect::<Option<_>>()?;
            let line = format!("[{}]", words.join(", "));
            // The maps of a top-level list are the entries of the file.
            let is_entries = at.depth == 1 && !items.iter().all(is_plain);
            if fits(&line) && !is_entries && !opens_lines(items, at.steps) {
                line
            } else if items.iter().all(is_plain) && !at.steps {
                across_lines(&words, "[]", at)
            } else {
                return None;
            }
        }
        Value::Object(map) if !map.is_empty() && at.depth > 0 && !(at.element && map.len() == 1) => {
            let line = format!("{{{}}}", fields(map)?.join(", "));
            if fits(&line) {
                line
            } else if at.entry {
                return None;
            } else {
                // The map ends no line but at a comma of its own or of a list of plain
                // values it holds.
                let filled = across_lines(&words_of_fields(map)?, "{}", at);
                let first = at.column + filled.lines().next()?.chars().count();
                let widest = filled.lines().skip(1).map(|line| line.chars().count()).max()?;
                if first.max(widest) > WIDTH || filled.lines().count() >= map.len() {
                    return None;
                }
                filled
            }
        }
        _ => return None,
    };
    serde_yaml::from_str::<Value>(&written).is_ok_and(|read| read == *value).then_some(written)
}

/// Whether a value is a text, a number, a truth value or nothing.
fn is_plain(value: &Value) -> bool {
    !value.is_array() && !value.is_object()
}

/// Whether the field `key` holds steps.
fn is_steps(key: &str) -> bool {
    super::written::OF_STEPS.contains(&key)
}

/// Whether each element of a list opens a line of its own: one of several maps or lists,
/// and one of several steps.
fn opens_lines(items: &[Value], steps: bool) -> bool {
    items.iter().filter(|item| steps || !is_plain(item)).count() > 1
}

/// `value` as a part of a line, with everything in it, where it may be one.
fn within_a_line(value: &Value) -> Option<String> {
    match value {
        Value::Array(items) if opens_lines(items, false) => None,
        Value::Array(items) => {
            let words: Option<Vec<String>> = items.iter().map(within_a_line).collect();
            Some(format!("[{}]", words?.join(", ")))
        }
        Value::Object(map) => Some(format!("{{{}}}", fields(map)?.join(", "))),
        plain => word(plain),
    }
}

/// The fields of a map as the parts of a line.
fn fields(map: &serde_json::Map<String, Value>) -> Option<Vec<String>> {
    let field = |(key, inner): (&String, &Value)| match inner {
        Value::Array(items) if opens_lines(items, is_steps(key)) => None,
        _ => Some(format!("{}: {}", text(key)?, within_a_line(inner)?)),
    };
    map.iter().map(field).collect()
}

/// The fields of a map as the words of a value written across lines: a list of plain
/// values is a word for each of them, and any other field is one word.
fn words_of_fields(map: &serde_json::Map<String, Value>) -> Option<Vec<String>> {
    let mut words = Vec::new();
    for ((key, inner), field) in map.iter().zip(fields(map)?) {
        match inner {
            Value::Array(items) if items.len() > 1 && items.iter().all(is_plain) => {
                let mut of_list: Vec<String> = items.iter().map(word).collect::<Option<_>>()?;
                of_list[0].insert_str(0, &format!("{}: [", text(key)?));
                of_list.last_mut()?.push(']');
                words.append(&mut of_list);
            }
            _ => words.push(field),
        }
    }
    Some(words)
}

/// `words` between two `brackets`, where they pass the width on one line: as many
/// of them to a line as fit, each line after the first two columns in from where
/// the lines of the value open.
fn across_lines(words: &[String], brackets: &str, at: At) -> String {
    let continues_at = at.indent + 2;
    let mut written = brackets[..1].to_string();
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
        written.push_str(if n + 1 < words.len() { "," } else { &brackets[1..] });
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
    if plain {
        return Some(text.to_string());
    }
    // The quote that leaves more of the text as it is.
    let held = |c: char| text.chars().filter(|held| *held == c).count();
    if held('"') + held('\\') > held('\'') && !text.contains(|c: char| c.is_control()) {
        return Some(format!("'{}'", text.replace('\'', "''")));
    }
    serde_json::to_string(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_fits_on_a_line_is_written_on_one() {
        let plan = json!({
            "id": "x",
            "export_formats": ["owl", "obo"],
            "targets": [
                {
                    "target": "a.owl",
                    "needs": ["b.owl", { "each": "*.tsv", "as": "{each:path}" }],
                    "steps": [
                        { "op": "touch", "paths": ["a.owl"] },
                        { "op": "relax" },
                        { "op": "shell", "command": "grep -hi a b.txt | sort -u > a.tmp" },
                        {
                            "op": "annotate",
                            "annotations": [{ "property": "owl:versionInfo", "value": "{version}" }]
                        }
                    ],
                    "intermediate": true
                },
                { "target": "all", "needs": ["a.owl"] },
                { "target": "a.json", "needs": ["a.owl"], "steps": [{ "op": "convert", "format": "json" }] },
                {
                    "target": "a.txt",
                    "steps": [{ "op": "query", "selects": [
                        { "query": "a.rq", "output": "a.txt" }, { "query": "b.rq", "output": "b.txt" }
                    ] }]
                }
            ]
        });
        let written = to_string(&plan).unwrap();
        assert_eq!(
            written,
            "id: x\n\
             export_formats: [owl, obo]\n\
             targets:\n\
             - target: a.owl\n\
             \x20 needs: [b.owl, {each: \"*.tsv\", as: \"{each:path}\"}]\n\
             \x20 steps:\n\
             \x20 - {op: touch, paths: [a.owl]}\n\
             \x20 - op: relax\n\
             \x20 - {op: shell, command: \"grep -hi a b.txt | sort -u > a.tmp\"}\n\
             \x20 - {op: annotate, annotations: [{property: owl:versionInfo, value: \"{version}\"}]}\n\
             \x20 intermediate: true\n\
             - {target: all, needs: [a.owl]}\n\
             - {target: a.json, needs: [a.owl], steps: [{op: convert, format: json}]}\n\
             - target: a.txt\n\
             \x20 steps:\n\
             \x20 - op: query\n\
             \x20   selects:\n\
             \x20   - {query: a.rq, output: a.txt}\n\
             \x20   - {query: b.rq, output: b.txt}\n"
        );
    }

    #[test]
    fn what_passes_the_width_is_written_across_lines() {
        let long: Vec<String> = (0..9).map(|n| format!("imports/ontology_{n}_import.owl")).collect();
        let iri = "http://purl.obolibrary.org/obo/x/releases/a.owl";
        let plan = json!({
            "phony": long,
            "targets": [{ "target": "all", "needs": long, "steps": [
                { "op": "merge", "inputs": long, "collapse": true },
                { "op": "annotate", "ontology_iri": iri, "version_iri": iri, "interpolate": true },
                { "op": "annotate", "ontology_iri": iri, "version_iri": format!("{iri}/{iri}/{iri}"), "remove": true },
            ] }]
        });
        let written = to_string(&plan).unwrap();
        assert_eq!(
            written,
            "phony: [imports/ontology_0_import.owl, imports/ontology_1_import.owl, imports/ontology_2_import.owl,\n\
             \x20 imports/ontology_3_import.owl, imports/ontology_4_import.owl, imports/ontology_5_import.owl,\n\
             \x20 imports/ontology_6_import.owl, imports/ontology_7_import.owl, imports/ontology_8_import.owl]\n\
             targets:\n\
             - target: all\n\
             \x20 needs: [imports/ontology_0_import.owl, imports/ontology_1_import.owl, imports/ontology_2_import.owl,\n\
             \x20   imports/ontology_3_import.owl, imports/ontology_4_import.owl, imports/ontology_5_import.owl,\n\
             \x20   imports/ontology_6_import.owl, imports/ontology_7_import.owl, imports/ontology_8_import.owl]\n\
             \x20 steps:\n\
             \x20 - op: merge\n\
             \x20   inputs: [imports/ontology_0_import.owl, imports/ontology_1_import.owl, imports/ontology_2_import.owl,\n\
             \x20     imports/ontology_3_import.owl, imports/ontology_4_import.owl, imports/ontology_5_import.owl,\n\
             \x20     imports/ontology_6_import.owl, imports/ontology_7_import.owl, imports/ontology_8_import.owl]\n\
             \x20   collapse: true\n\
             \x20 - {op: annotate, ontology_iri: http://purl.obolibrary.org/obo/x/releases/a.owl,\n\
             \x20     version_iri: http://purl.obolibrary.org/obo/x/releases/a.owl, interpolate: true}\n\
             \x20 - op: annotate\n\
             \x20   ontology_iri: http://purl.obolibrary.org/obo/x/releases/a.owl\n\
             \x20   version_iri: LONG\n\
             \x20   remove: true\n"
                .replace("LONG", &format!("{iri}/{iri}/{iri}"))
        );
    }

    #[test]
    fn a_command_line_has_a_line_of_its_own_among_several_steps() {
        let long = format!("grep -c x {} > n.txt", vec!["mirror/ontology.txt"; 6].join(" "));
        let plan = json!({
            "targets": [
                { "target": "a.txt", "steps": ["sort b.txt > a.txt"] },
                { "target": "b.txt", "steps": ["cut -f1 c.tsv > b.tmp", "sort -u b.tmp > b.txt"] },
                { "target": "c.txt", "steps": [["touch c.txt"], ["echo \"it's\" > d.txt", { "op": "relax" }]] },
                { "target": "n.txt", "steps": [long] },
                { "target": "p.txt", "steps": [{
                    "op": "branch", "if": { "condition": "file_exists", "filename": "a" }, "then": ["ls a", "ls b"]
                }] }
            ]
        });
        let written = to_string(&plan).unwrap();
        assert_eq!(
            written,
            "targets:\n\
             - {target: a.txt, steps: [\"sort b.txt > a.txt\"]}\n\
             - target: b.txt\n\
             \x20 steps:\n\
             \x20 - cut -f1 c.tsv > b.tmp\n\
             \x20 - sort -u b.tmp > b.txt\n\
             - target: c.txt\n\
             \x20 steps:\n\
             \x20 - [\"touch c.txt\"]\n\
             \x20 - - echo \"it's\" > d.txt\n\
             \x20   - op: relax\n\
             - target: n.txt\n\
             \x20 steps:\n\
             \x20 - LONG\n\
             - target: p.txt\n\
             \x20 steps:\n\
             \x20 - op: branch\n\
             \x20   if: {condition: file_exists, filename: a}\n\
             \x20   then:\n\
             \x20   - ls a\n\
             \x20   - ls b\n"
                .replace("LONG", &long)
        );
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
        assert!(written.contains("  - {op: print, text: 'it''s \"quoted\"'}\n"), "{written}");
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
