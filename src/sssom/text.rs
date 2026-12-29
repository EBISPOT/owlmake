//! Text with placeholders, which a mapping fills: `%{slot}`, `%{slot|short}`,
//! `%{slot|default('none')|upper}` and `%slot`.

use anyhow::{bail, Result};

use super::prefixes::PrefixMap;

/// What a placeholder stands for: a slot of one value, or one of several.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    One(String),
    Many(Vec<String>),
}

impl Value {
    fn text(&self) -> String {
        match self {
            Value::One(text) => text.clone(),
            Value::Many(items) => format!("[{}]", items.join(", ")),
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Value::One(text) => text.is_empty(),
            Value::Many(items) => items.is_empty(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Text(Vec<Part>);

#[derive(Debug, Clone)]
enum Part {
    Literal(String),
    Placeholder { name: String, modifiers: Vec<Modifier>, in_braces: bool },
}

/// What an argument of a function stands for: text, or the IRI of an entity.
#[derive(Debug, Clone)]
pub enum Argument {
    Text(Text),
    Iri(String),
}

impl Argument {
    /// One in quotes is text, and so is one that opens with a placeholder; any other
    /// names an entity.
    pub fn parse(written: &str, prefixes: &PrefixMap) -> Result<Argument> {
        let written = written.trim();
        match written.chars().next() {
            Some('"' | '\'') => Ok(Argument::Text(Text::parse(&super::owl::unquote(written))?)),
            Some('%') => Ok(Argument::Text(Text::parse(written)?)),
            _ => Ok(Argument::Iri(prefixes.entity(written)?)),
        }
    }

    /// What it stands for where that is the same for every mapping.
    pub fn constant(&self) -> Option<String> {
        match self {
            Argument::Iri(iri) => Some(iri.clone()),
            Argument::Text(Text(parts)) => parts
                .iter()
                .map(|part| match part {
                    Part::Literal(text) => Some(text.as_str()),
                    Part::Placeholder { .. } => None,
                })
                .collect(),
        }
    }
}

/// What a placeholder does to its value, written after a `|`.
#[derive(Debug, Clone)]
enum Modifier {
    /// The CURIE of an IRI, its prefix alone, and its local name alone.
    Short,
    Prefix,
    Suffix,
    Upper,
    Lower,
    /// A text in place of an empty value.
    Default(String),
    Replace(String, String),
    /// The items of a list between a separator, a text before them and one after.
    Flatten { separator: String, before: String, after: String },
    /// One item of a list, counted from 1.
    Item(usize),
}

/// Names a placeholder may have whose values owlmake does not compute.
const NOT_COMPUTED: [&str; 4] = ["serial", "hash", "legacy_hash", "mapping_sameness_id"];

impl Text {
    pub fn parse(source: &str) -> Result<Text> {
        let mut parts = Vec::new();
        let mut rest = source;
        while let Some(at) = rest.find('%') {
            let (before, after) = rest.split_at(at);
            let after = &after[1..];
            if !before.is_empty() {
                parts.push(Part::Literal(before.to_string()));
            }
            let (inside, in_braces, length) = if let Some(inside) = after.strip_prefix('{') {
                let Some(end) = end_of_placeholder(inside) else { bail!("`{source}`: a `%{{` that no `}}` closes") };
                (&inside[..end], true, end + 2)
            } else {
                let end = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(after.len());
                (&after[..end], false, end)
            };
            if after.starts_with('%') {
                parts.push(Part::Literal("%".to_string()));
                rest = &after[1..];
                continue;
            }
            if inside.is_empty() {
                parts.push(Part::Literal(format!("%{}", &after[..length])));
            } else {
                let mut written = split_outside_quotes(inside, '|').into_iter();
                let name = written.next().unwrap_or_default().trim().to_string();
                if NOT_COMPUTED.contains(&name.as_str()) {
                    bail!("`{source}`: owlmake does not compute `{name}`");
                }
                let modifiers = written.map(|m| Modifier::parse(m.trim())).collect::<Result<_>>()?;
                parts.push(Part::Placeholder { name, modifiers, in_braces });
            }
            rest = &after[length..];
        }
        if !rest.is_empty() {
            parts.push(Part::Literal(rest.to_string()));
        }
        Ok(Text(parts))
    }

    /// The text with each placeholder's value in its place. A name `value_of` does not
    /// know is empty in braces, and in none it is text. `bracketed` puts the value of an
    /// unbraced placeholder in angle brackets, as an axiom writes an IRI.
    pub fn fill(&self, value_of: impl Fn(&str) -> Option<Value>, prefixes: &PrefixMap, bracketed: bool) -> String {
        let mut out = String::new();
        for part in &self.0 {
            match part {
                Part::Literal(text) => out.push_str(text),
                Part::Placeholder { name, modifiers, in_braces } => match (value_of(name), in_braces) {
                    (None, false) => out.push_str(&format!("%{name}")),
                    (value, _) => {
                        let value = value.unwrap_or_else(|| Value::One(String::new()));
                        let value = modifiers.iter().fold(value, |value, m| m.apply(value, prefixes)).text();
                        match bracketed && !in_braces {
                            true => out.push_str(&format!("<{value}>")),
                            false => out.push_str(&value),
                        }
                    }
                },
            }
        }
        out
    }
}

impl Modifier {
    fn parse(source: &str) -> Result<Modifier> {
        let (name, arguments) = match source.split_once('(') {
            None => (source, Vec::new()),
            Some((name, rest)) => {
                let Some(inside) = rest.strip_suffix(')') else { bail!("`{source}`: a `(` that no `)` closes") };
                (name.trim(), split_outside_quotes(inside, ',').into_iter().map(argument).collect())
            }
        };
        let argument = |at: usize| arguments.get(at).cloned();
        Ok(match (name, arguments.len()) {
            ("short", 0) => Modifier::Short,
            ("prefix", 0) => Modifier::Prefix,
            ("suffix", 0) => Modifier::Suffix,
            ("upper", 0) => Modifier::Upper,
            ("lower", 0) => Modifier::Lower,
            ("default", 1) => Modifier::Default(arguments[0].clone()),
            ("replace", 2) => Modifier::Replace(arguments[0].clone(), arguments[1].clone()),
            ("flatten", 0..=3) => Modifier::Flatten {
                separator: argument(0).unwrap_or_else(|| ", ".to_string()),
                before: argument(1).unwrap_or_default(),
                after: argument(2).unwrap_or_default(),
            },
            ("list_item", 1) => match arguments[0].parse() {
                Ok(item) => Modifier::Item(item),
                Err(_) => bail!("`{source}`: `{}` is not the number of an item", arguments[0]),
            },
            _ => bail!("owlmake has no modifier `{source}` for a placeholder"),
        })
    }

    fn apply(&self, value: Value, prefixes: &PrefixMap) -> Value {
        match (self, value) {
            (Modifier::Default(text), value) if value.is_empty() => Value::One(text.clone()),
            (Modifier::Default(_), value) => value,
            (Modifier::Flatten { separator, before, after }, Value::Many(items)) => {
                Value::One(format!("{before}{}{after}", items.join(separator)))
            }
            (Modifier::Item(item), Value::Many(items)) => match item.checked_sub(1).and_then(|at| items.get(at)) {
                Some(item) => Value::One(item.clone()),
                None => Value::Many(items),
            },
            (Modifier::Flatten { .. } | Modifier::Item(_), one) => one,
            (_, Value::One(text)) if text.is_empty() => Value::One(text),
            (_, Value::One(text)) => Value::One(self.of_text(&text, prefixes)),
            (_, Value::Many(items)) => Value::Many(items.iter().map(|text| self.of_text(text, prefixes)).collect()),
        }
    }

    /// What the modifier makes of one text.
    fn of_text(&self, text: &str, prefixes: &PrefixMap) -> String {
        match self {
            Modifier::Short => prefixes.shorten(text),
            Modifier::Prefix => prefixes.split(text).map(|(prefix, _)| prefix.to_string()).unwrap_or_default(),
            Modifier::Suffix => prefixes.split(text).map(|(_, local)| local.to_string()).unwrap_or_default(),
            Modifier::Upper => text.to_uppercase(),
            Modifier::Lower => text.to_lowercase(),
            Modifier::Replace(from, to) => text.replace(from.as_str(), to),
            Modifier::Default(_) | Modifier::Flatten { .. } | Modifier::Item(_) => text.to_string(),
        }
    }
}

/// Where the `}` is that closes a placeholder, among the text after its `{`.
fn end_of_placeholder(inside: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in inside.char_indices() {
        match (quote, c) {
            (None, '}') => return Some(at),
            (None, '\'' | '"') => quote = Some(c),
            (Some(open), c) if c == open => quote = None,
            _ => {}
        }
    }
    None
}

/// `text` cut at each `at` that stands in no quotes.
fn split_outside_quotes(text: &str, at: char) -> Vec<&str> {
    let mut quote = None;
    text.split(|c: char| {
        match (quote, c) {
            (None, '\'' | '"') => quote = Some(c),
            (Some(open), c) if c == open => quote = None,
            _ => {}
        }
        quote.is_none() && c == at
    })
    .collect()
}

/// A modifier's argument: what is in its quotes, or the word in none.
fn argument(written: &str) -> String {
    let word = written.trim();
    let quoted = |quote: char| word.strip_prefix(quote).and_then(|w| w.strip_suffix(quote));
    quoted('\'').or_else(|| quoted('"')).unwrap_or(word).to_string()
}
