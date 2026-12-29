//! Changes as a YAML list of objects, each with an `id`, the `type` of change and what it
//! says.
//!
//! ```yaml
//! - id: CHANGE:001
//!   type: NodeRename
//!   about_node: EX:0000003
//!   old_value: kidney
//!   new_value: nephros
//! ```
//!
//! A node is a CURIE or an IRI. The old and new values of a move, or of a change of
//! predicate, are IRIs, and CURIEs where `old_value_type` and `new_value_type` say so.

use anyhow::{anyhow, bail, Context, Result};
use serde_yaml::{Mapping, Value};

use super::{apply, Change, NodeKind, Prefixes, Text, Way, What};

/// The changes of the language's model that nothing applies.
const NOT_APPLIED: &[&str] = &[
    "ChangeSetSummaryStatistic", "EdgeLogicalInterpretationChange", "EdgeObsoletion", "EdgeRewiring",
    "LogicalAxiomChange", "MappingCreation", "MappingPredicateChange", "MappingReplacement",
    "MetadataAssertionPredicateChange", "MetadataAssertionReplacement", "MultiNodeObsoletion", "NameBecomesSynonym",
    "NewMapping", "NewMetadataAssertion", "NodeAnnotationReplacement", "NodeDirectMerge", "NodeMappingChange",
    "NodeMetadataAssertionChange", "NodeSynonymChange", "RemoveMapping", "RemoveMetadataAssertion",
    "SetLanguageForName", "SynonymPredicateChange", "Transaction",
];

/// What an object may say that changes nothing of what is done.
const PASSED_OVER: &[&str] = &[
    "about", "about_node_representation", "annotation_property_type", "annotation_set", "associated_change_set",
    "change_description", "change_set", "contributor", "creator", "datatype", "has_textual_diff", "has_undo", "id",
    "language", "name", "new_object_type", "node_id", "object_type", "old_object_type", "owl_type", "predicate_type",
    "pull_request", "see_also", "subject_type", "superclass", "target", "term_tracker_issue", "type",
    "was_generated_by",
];

/// The text of a scalar.
pub(crate) fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(on) => Some(on.to_string()),
        _ => None,
    }
}

/// A moment written `2026-01-02`, `2026-01-02T03:04`, or with seconds, parts of one and an
/// offset as well. One without an offset is in UTC.
pub(crate) fn moment(text: &str) -> Option<jiff::Zoned> {
    let text = text.trim();
    if let Ok(moment) = text.parse::<jiff::Timestamp>() {
        return Some(moment.to_zoned(jiff::tz::TimeZone::UTC));
    }
    let civil: jiff::civil::DateTime = text.trim_end_matches('Z').parse().ok()?;
    civil.to_zoned(jiff::tz::TimeZone::UTC).ok()
}

/// The changes of a YAML document.
pub(crate) fn read(text: &str, prefixes: &Prefixes) -> Result<Vec<Change>> {
    let items: Vec<Value> = serde_yaml::from_str(text).context("the changes are no list")?;
    let read = |(at, item): (usize, &Value)| {
        let Value::Mapping(object) = item else { bail!("change {} is no object", at + 1) };
        let id = object.get("id").and_then(scalar).unwrap_or_else(|| (at + 1).to_string());
        Object { object, prefixes }.change().with_context(|| format!("change {id}"))
    };
    items.iter().enumerate().map(read).collect()
}

struct Object<'a> {
    object: &'a Mapping,
    prefixes: &'a Prefixes,
}

impl Object<'_> {
    fn text(&self, name: &str) -> Result<Option<String>> {
        match self.object.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => scalar(value).map(Some).ok_or_else(|| anyhow!("`{name}` is no text")),
        }
    }

    /// The IRI of a node: its CURIE or IRI, or an object with that as its `id`.
    fn iri_of(&self, name: &str, value: &Value) -> Result<String> {
        let id = match value {
            Value::Mapping(node) => node.get("id").and_then(scalar),
            value => scalar(value),
        };
        Ok(self.prefixes.expand(&id.ok_or_else(|| anyhow!("`{name}` names no node"))?))
    }

    fn node_if_any(&self, name: &str) -> Result<Option<String>> {
        match self.object.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => self.iri_of(name, value).map(Some),
        }
    }

    fn node(&self, name: &str) -> Result<String> {
        self.node_if_any(name)?.ok_or_else(|| anyhow!("it says nothing of its `{name}`"))
    }

    fn nodes(&self, name: &str) -> Result<Vec<String>> {
        match self.object.get(name) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Sequence(items)) => items.iter().map(|item| self.iri_of(name, item)).collect(),
            Some(value) => Ok(vec![self.iri_of(name, value)?]),
        }
    }

    /// An old or a new value that is an IRI.
    fn value(&self, name: &str) -> Result<String> {
        let value = self.text(name)?.ok_or_else(|| anyhow!("it says nothing of its `{name}`"))?;
        match self.text(&format!("{name}_type"))?.as_deref() {
            Some("curie") => Ok(self.prefixes.expand(&value)),
            _ => Ok(value),
        }
    }

    fn change(&self) -> Result<Change> {
        let kind = self.text("type")?.ok_or_else(|| anyhow!("it has no `type`"))?;
        // An edge is described apart, or by the change itself.
        let apart = match self.object.get("about_edge") {
            Some(Value::Mapping(edge)) => Some(Object { object: edge, prefixes: self.prefixes }),
            None | Some(Value::Null) => None,
            Some(_) => bail!("`about_edge` is no object"),
        };
        let edge = apart.as_ref().unwrap_or(self);
        let subclass_of = || apply::SUBCLASS_OF.to_string();
        let node = || self.node("about_node");
        let moved = |way| -> Result<What> {
            Ok(What::Move { way, subject: edge.node("subject")?, old: self.value("old_value")?, new: self.value("new_value")? })
        };
        let what = match kind.as_str() {
            "NodeRename" => What::Rename { node: node()? },
            "NewLabel" => What::NewLabel { node: node()? },
            "NewSynonym" => What::NewSynonym { node: node()?, qualifier: self.text("qualifier")? },
            "RemoveSynonym" => What::RemoveSynonym { node: node()? },
            "SynonymReplacement" => What::ChangeSynonym { node: node()? },
            "NewTextDefinition" => What::NewDefinition { node: node()? },
            "RemoveTextDefinition" => What::RemoveDefinition { node: node()? },
            "TextDefinitionReplacement" => What::ChangeDefinition { node: node()? },
            "NodeAnnotationChange" => {
                What::ChangeAnnotation { node: node()?, property: self.node("annotation_property")? }
            }
            "NodeObsoletion" | "NodeObsoletionWithDirectReplacement" | "NodeObsoletionWithNoDirectReplacement" => {
                What::Obsolete {
                    node: node()?,
                    replacement: self.node_if_any("has_direct_replacement")?,
                    alternatives: self.nodes("has_nondirect_replacement")?,
                }
            }
            "NodeUnobsoletion" => What::Unobsolete { node: node()? },
            "NodeDeletion" => What::Delete { node: node()? },
            "ClassCreation" => What::Create { kind: NodeKind::Class, node: node()? },
            "ObjectPropertyCreation" => What::Create { kind: NodeKind::Relation, node: node()? },
            "NodeCreation" => What::Create { kind: self.node_kind()?, node: node()? },
            "AddNodeToSubset" => What::AddToSubset { node: node()?, subset: self.node("in_subset")? },
            "RemoveNodeFromSubset" => What::RemoveFromSubset { node: node()?, subset: self.node("in_subset")? },
            "EdgeCreation" => What::NewEdge {
                subject: edge.node("subject")?,
                predicate: edge.node("predicate")?,
                object: edge.node("object")?,
            },
            "PlaceUnder" => What::NewEdge {
                subject: edge.node("subject")?,
                predicate: edge.node_if_any("predicate")?.unwrap_or_else(subclass_of),
                object: edge.node("object")?,
            },
            "EdgeDeletion" => What::DeleteEdge {
                subject: edge.node("subject")?,
                predicate: edge.node_if_any("predicate")?,
                object: edge.node("object")?,
            },
            "RemoveUnder" => What::DeleteEdge {
                subject: edge.node("subject")?,
                predicate: Some(edge.node_if_any("predicate")?.unwrap_or_else(subclass_of)),
                object: edge.node("object")?,
            },
            "PredicateChange" => What::ChangePredicate {
                subject: edge.node("subject")?,
                object: edge.node("object")?,
                old: self.value("old_value")?,
                new: self.value("new_value")?,
            },
            "NodeMove" => moved(Way::Any)?,
            "NodeDeepening" => moved(Way::Deeper)?,
            "NodeShallowing" => moved(Way::Shallower)?,
            name if NOT_APPLIED.contains(&name) => What::Other { name: name.to_string() },
            name => bail!("there is no type of change `{name}`"),
        };
        self.say_what_is_passed_over();
        let (mut old, mut new) = (Text::default(), Text::default());
        if what.is_of_a_node() {
            let datatype = |name: &str| Ok::<_, anyhow::Error>(self.text(name)?.map(|curie| self.prefixes.expand(&curie)));
            old = Text { value: self.text("old_value")?, lang: self.text("old_language")?, datatype: datatype("old_datatype")? };
            new = Text { value: self.text("new_value")?, lang: self.text("new_language")?, datatype: datatype("new_datatype")? };
        }
        let needs_a_text = matches!(
            what,
            What::Rename { .. }
                | What::NewLabel { .. }
                | What::NewSynonym { .. }
                | What::ChangeSynonym { .. }
                | What::NewDefinition { .. }
                | What::ChangeDefinition { .. }
                | What::ChangeAnnotation { .. }
                | What::Create { .. }
        );
        if needs_a_text && new.value.is_none() {
            bail!("it says nothing of its `new_value`");
        }
        let date = match self.text("change_date")? {
            None => None,
            Some(date) => Some(moment(&date).ok_or_else(|| anyhow!("`change_date` is no date: {date}"))?),
        };
        Ok(Change { what, old, new, date })
    }

    fn node_kind(&self) -> Result<NodeKind> {
        let of_the_node = match self.object.get("about_node") {
            Some(Value::Mapping(node)) => node.get("owl_type").and_then(scalar),
            _ => None,
        };
        let kind = of_the_node.map_or_else(|| self.text("owl_type"), |kind| Ok(Some(kind)))?;
        Ok(match kind.as_deref() {
            Some("CLASS") => NodeKind::Class,
            Some("OBJECT_PROPERTY") => NodeKind::Relation,
            Some("NAMED_INDIVIDUAL") => NodeKind::Instance,
            Some("ANNOTATION_PROPERTY") => NodeKind::AnnotationProperty,
            Some(kind) => bail!("there is no `owl_type` `{kind}`"),
            None => bail!("it says nothing of its `owl_type`"),
        })
    }

    /// Name what the object says that is not of the language: it may be misspelt.
    fn say_what_is_passed_over(&self) {
        const READ: &[&str] = &[
            "about_edge", "about_node", "annotation_property", "change_date", "has_direct_replacement",
            "has_nondirect_replacement", "in_subset", "new_datatype", "new_language", "new_value", "new_value_type",
            "object", "old_datatype", "old_language", "old_value", "old_value_type", "predicate", "qualifier", "subject",
        ];
        for name in self.object.keys().filter_map(scalar) {
            if !READ.contains(&name.as_str()) && !PASSED_OVER.contains(&name.as_str()) {
                crate::status!("kgcl: `{name}` is nothing a change says, and is passed over");
            }
        }
    }
}

/// What an object says under a name.
enum Said {
    One(String),
    Several(Vec<String>),
}

/// The changes of a set as a YAML document, numbered in their order.
pub(crate) fn write(changes: &[Change], prefixes: &Prefixes) -> String {
    let id = |iri: &str| prefixes.shorten_in_yaml(iri).unwrap_or_else(|| iri.to_string());
    let mut out = "---\n".to_string();
    for (at, change) in changes.iter().enumerate() {
        let mut says = vec![("id", Said::One(format!("CHANGE:{:07}", at + 1)))];
        let mut one = |name: &'static str, text: String| says.push((name, Said::One(text)));
        match &change.what {
            What::NewSynonym { node, qualifier } => {
                one("type", "NewSynonym".to_string());
                one("about_node", id(node));
                qualifier.iter().for_each(|qualifier| one("qualifier", qualifier.clone()));
                change.new.value.iter().for_each(|value| one("new_value", value.clone()));
                change.new.lang.iter().for_each(|lang| one("new_language", lang.clone()));
            }
            What::Obsolete { node, replacement, alternatives } => {
                one("type", "NodeObsoletion".to_string());
                one("about_node", id(node));
                replacement.iter().for_each(|node| one("has_direct_replacement", id(node)));
                if !alternatives.is_empty() {
                    says.push(("has_nondirect_replacement", Said::Several(alternatives.iter().map(|node| id(node)).collect())));
                }
            }
            What::NewEdge { subject, predicate, object } => {
                one("type", "EdgeCreation".to_string());
                one("subject", id(subject));
                one("predicate", id(predicate));
                one("object", id(object));
            }
            // Nothing else is kept in an ontology.
            _ => continue,
        }
        let hashes: Vec<i32> = says.iter().map(|(name, _)| crate::owlapi_hash::java_string_hash(name)).collect();
        for (place, which) in crate::owlapi_hash::hashset_order(&hashes).into_iter().enumerate() {
            let (name, said) = &says[which];
            out.push_str(if place == 0 { "- " } else { "  " });
            out.push_str(name);
            out.push(':');
            match said {
                Said::One(text) => out.push_str(&written(text, name.len() + 3)),
                Said::Several(items) => {
                    items.iter().for_each(|item| out.push_str(&format!("\n  -{}", written(item, 3))));
                }
            }
            out.push('\n');
        }
    }
    out
}

/// How far a line goes before it is folded.
const WIDTH: usize = 80;
const INDENT: &str = "\n    ";

/// `text` as a YAML scalar behind a name that ends at `column`, with the space between them.
///
/// It is written bare where that reads as the text, and else in single quotation marks or in
/// double ones, folded where a line gets long. One of several lines is written as a block.
fn written(text: &str, column: usize) -> String {
    const WORDS: [&str; 22] = [
        "false", "False", "FALSE", "n", "N", "no", "No", "NO", "null", "Null", "NULL", "on", "On", "ON", "off", "Off",
        "OFF", "true", "True", "TRUE", "y", "Y",
    ];
    let chars: Vec<char> = text.chars().collect();
    let blank = |at: usize| chars.get(at).is_some_and(|c| matches!(c, ' ' | '\t'));
    let marked = |(at, c): (usize, &char)| match c {
        '[' | ']' | '{' | '}' | ',' => true,
        '#' => at > 0 && blank(at - 1),
        ':' => blank(at + 1),
        _ => false,
    };
    let special = chars.iter().any(|c| c.is_control() && *c != '\n' || matches!(c, '\u{feff}' | '\u{85}' | '\u{2028}' | '\u{2029}'));
    let is_block = text.contains('\n') && !special && !text.contains(" \n") && !text.ends_with(' ');
    if is_block {
        return block(text);
    }
    let is_word = WORDS.contains(&text) || ["yes", "Yes", "YES"].contains(&text);
    if text.is_empty() || special || text.contains('\n') || is_word || chars.iter().enumerate().any(marked) {
        return format!(" {}", double(&chars, column + 1));
    }
    let first = chars[0];
    let begins_something = "#,[]{}&*!|>'\"%@`".contains(first) || "-?:".contains(first) && (chars.len() == 1 || blank(1));
    if begins_something || first == ' ' || blank(chars.len() - 1) || text.ends_with(':') {
        return format!(" {}", single(text, column + 1));
    }
    let reads_back = || serde_yaml::from_str::<Value>(text).ok().and_then(|value| scalar(&value)).as_deref() == Some(text);
    match reads_back() {
        true => format!(" {}", folded(text, column + 1, true)),
        false => format!(" {}", double(&chars, column + 1)),
    }
}

/// The lines of a text as a block, with a sign for how it ends and, where it begins with a
/// space, how far the block is indented.
fn block(text: &str) -> String {
    let indented = if text.starts_with([' ', '\n']) { "2" } else { "" };
    let (lines, end) = match text.strip_suffix('\n') {
        None => (text, "-"),
        Some(rest) if rest.ends_with('\n') || rest.is_empty() => (rest, "+"),
        Some(rest) => (rest, ""),
    };
    let lines: Vec<String> =
        lines.split('\n').map(|line| if line.is_empty() { "\n".to_string() } else { format!("{INDENT}{line}") }).collect();
    format!(" |{indented}{end}{}", lines.concat())
}

/// `text` with a line's end in the place of each space on its own where the line is full. A
/// quoted text has none at its ends.
fn folded(text: &str, mut column: usize, bare: bool) -> String {
    let mut out = String::new();
    let words: Vec<&str> = text.split(' ').collect();
    for (at, word) in words.iter().enumerate() {
        if at > 0 {
            let alone = !word.is_empty() && !words[at - 1].is_empty();
            if alone && column > WIDTH && (bare || at > 0) {
                out.push_str(INDENT);
                column = INDENT.len() - 1;
            } else {
                out.push(' ');
                column += 1;
            }
        }
        out.push_str(word);
        column += word.chars().count();
    }
    out
}

fn single(text: &str, column: usize) -> String {
    format!("'{}'", folded(&text.replace('\'', "''"), column + 1, false))
}

fn double(chars: &[char], column: usize) -> String {
    let mut out = "\"".to_string();
    let mut column = column + 1;
    let mut start = 0;
    for (at, &c) in chars.iter().enumerate() {
        let escaped = match c {
            '"' => Some("\\\"".to_string()),
            '\\' => Some("\\\\".to_string()),
            '\0' => Some("\\0".to_string()),
            '\u{7}' => Some("\\a".to_string()),
            '\u{8}' => Some("\\b".to_string()),
            '\t' => Some("\\t".to_string()),
            '\n' => Some("\\n".to_string()),
            '\u{b}' => Some("\\v".to_string()),
            '\u{c}' => Some("\\f".to_string()),
            '\r' => Some("\\r".to_string()),
            '\u{1b}' => Some("\\e".to_string()),
            '\u{85}' => Some("\\N".to_string()),
            '\u{a0}' => Some("\\_".to_string()),
            '\u{2028}' => Some("\\L".to_string()),
            '\u{2029}' => Some("\\P".to_string()),
            c if c.is_control() => Some(format!("\\x{:02x}", c as u32)),
            '\u{feff}' => Some("\\ufeff".to_string()),
            ' '..='~' => None,
            c => Some(c.to_string()),
        };
        if let Some(escaped) = escaped {
            out.extend(&chars[start..at]);
            out.push_str(&escaped);
            column += at - start + escaped.chars().count();
            start = at + 1;
        }
        let within = at > 0 && at + 1 < chars.len();
        if within && (c == ' ' || start >= at) && column + at.saturating_sub(start) > WIDTH {
            if start < at {
                out.extend(&chars[start..at]);
                start = at;
            }
            out.push('\\');
            out.push_str(INDENT);
            column = INDENT.len() - 1;
            if chars[start] == ' ' {
                out.push('\\');
                column += 1;
            }
        }
    }
    out.extend(&chars[start.min(chars.len())..]);
    out.push('"');
    out
}
