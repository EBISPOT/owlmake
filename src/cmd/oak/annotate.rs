//! `runoak annotate --matches-whole-text`: the terms each line of a file is a name of.
//!
//! The table has a row for each term whose label is the line, and then one for each term
//! that has the line as its label or a synonym, so a term is there twice by its label. Case
//! makes no difference in the letters of ASCII, and a line that names no term has no row.

use anyhow::{Context, Result};

use super::{holes, Ontology, ALIASES};

/// The columns of the table. What a match of a whole line has nothing to say of holds `None`.
const COLUMNS: [&str; 17] = [
    "predicate_id",
    "object_id",
    "object_label",
    "object_categories",
    "object_source",
    "confidence",
    "match_string",
    "is_longest_match",
    "matches_whole_text",
    "match_type",
    "info",
    "object_aliases",
    "subject_start",
    "subject_end",
    "subject_label",
    "subject_source",
    "subject_text_id",
];

/// The table for the lines of `text`.
pub(crate) fn table(input: &str, text: &str) -> Result<String> {
    let text = std::fs::read_to_string(text).with_context(|| format!("reading {text}"))?;
    let ontology = Ontology::open(input)?;
    let mut out = COLUMNS.join("\t") + "\r\n";
    for line in text.lines().map(str::trim) {
        for names in [&ALIASES[..1], &ALIASES] {
            for id in named(&ontology, names, line)? {
                let label = ontology.label(&id)?;
                let end = line.chars().count().to_string();
                let row = COLUMNS.map(|column| match column {
                    "object_id" => cell(&id),
                    "object_label" => cell(label.as_deref().unwrap_or("None")),
                    "matches_whole_text" => "True".to_string(),
                    "object_categories" | "object_aliases" => String::new(),
                    "subject_start" => "1".to_string(),
                    "subject_end" => end.clone(),
                    "subject_label" => cell(line),
                    _ => "None".to_string(),
                });
                out += &row.join("\t");
                out += "\r\n";
            }
        }
    }
    Ok(out)
}

/// The terms one of `names` gives the name `text`.
fn named(ontology: &Ontology, names: &[&str], text: &str) -> Result<Vec<String>> {
    let sql = format!(
        "SELECT DISTINCT subject FROM statements WHERE predicate IN ({}) AND value LIKE ? ESCAPE '\\'",
        holes(names.len())
    );
    let literal = text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    let values: Vec<&str> = names.iter().copied().chain([literal.as_str()]).collect();
    let mut ids: Vec<String> = ontology.rows(&sql, &values, |row| row.get(0))?;
    ids.retain(|id| !id.starts_with("_:"));
    Ok(ids)
}

/// A cell of the table, in quotes where it holds a tab, a quote or the end of a line.
fn cell(text: &str) -> String {
    if text.contains(['\t', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}
