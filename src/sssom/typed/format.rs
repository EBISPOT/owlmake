//! Formatted texts: a text with `%{slot}` in it, which each mapping fills in.
//!
//! A slot's value goes through the functions named behind it, `%{subject_id|short}`. A name
//! that is no slot is an extension's, or its property; nothing stands for one the mapping does
//! not have.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use anyhow::{bail, Result};

use super::rules::{Filter, Ontology};
use super::{hash, Mapping, Namespaces, Of, Prefixes, Value};
use crate::sssom::release::Release;

/// A variable: the values it has, each for the mappings of a filter.
#[derive(Default)]
pub struct Variable<'a> {
    /// The value a filter gives stands ahead of those stated before it, and one that is for
    /// all mappings behind them.
    values: RefCell<Vec<(Option<Rc<Filter<'a>>>, Rc<Format<'a>>)>>,
    /// Whether its value is being filled in, which then names it to no end.
    open: Cell<bool>,
}

impl<'a> Variable<'a> {
    /// Give it a value for the mappings of a filter, or for all.
    pub fn say(&self, filter: Option<Rc<Filter<'a>>>, value: Rc<Format<'a>>) {
        let mut values = self.values.borrow_mut();
        let at = if filter.is_some() { 0 } else { values.len() };
        values.insert(at, (filter, value));
    }

    fn of(&self, mapping: &Mapping) -> Option<String> {
        if self.open.replace(true) {
            return None;
        }
        let values = self.values.borrow();
        let value = values.iter().find(|(filter, _)| filter.as_ref().is_none_or(|filter| filter.takes(mapping)));
        let value = value.map(|(_, value)| value.of(mapping));
        self.open.set(false);
        value
    }
}

/// What the names and the functions of a format stand for.
pub struct Names<'a> {
    pub prefixes: Prefixes,
    pub namespaces: Rc<Namespaces>,
    pub variables: RefCell<HashMap<String, Rc<Variable<'a>>>>,
    /// How many times `%{serial}` has been filled in.
    pub serial: Rc<Cell<usize>>,
    /// The ontology the rules are about, where there is one.
    pub ontology: Option<&'a dyn Ontology>,
}

impl<'a> Names<'a> {
    pub fn new(prefixes: Prefixes, ontology: Option<&'a dyn Ontology>) -> Names<'a> {
        let namespaces = Rc::new(Namespaces::of(&prefixes));
        Names { prefixes, namespaces, variables: RefCell::default(), serial: Rc::default(), ontology }
    }

    /// The variable of this name.
    pub fn variable(&self, name: &str) -> Rc<Variable<'a>> {
        self.variables.borrow_mut().entry(name.to_string()).or_default().clone()
    }

    /// The value a variable is given. In the rules of `sssom:inject` it may have placeholders,
    /// and in those of `sssom transform` it is the text as it stands.
    pub fn value(&self, text: &str) -> Result<Rc<Format<'a>>> {
        Ok(Rc::new(match self.ontology {
            Some(_) => Format::parse(text, self)?,
            None => Format { parts: vec![Part::Text(text.to_string())], namespaces: self.namespaces.clone() },
        }))
    }
}

/// What a name is filled in with.
enum Source<'a> {
    Slot(u8),
    /// The label of a side: the one the set gives it, or else the ontology.
    Label { side: &'static str, ontology: &'a dyn Ontology },
    /// The entity in a slot, by its CURIE.
    Curie(u8),
    /// An extension, by its name or its property.
    Extension(String, String),
    Variable(Rc<Variable<'a>>),
    Serial(Rc<Cell<usize>>),
    /// One of the texts that identify a mapping.
    Hash(fn(&Mapping) -> String),
}

/// A value on its way through the functions of a format.
#[derive(Clone)]
enum Filled {
    Nothing,
    Value(Value),
    Count(usize),
}

impl Filled {
    fn text(&self) -> String {
        match self {
            Filled::Nothing => String::new(),
            Filled::Value(value) => value.spelled(),
            Filled::Count(count) => count.to_string(),
        }
    }
}

enum Part<'a> {
    Text(String),
    Name(Source<'a>, Vec<(String, Vec<String>)>),
}

/// A format, ready to be filled in.
pub struct Format<'a> {
    parts: Vec<Part<'a>>,
    namespaces: Rc<Namespaces>,
}

impl<'a> Format<'a> {
    pub fn parse(text: &str, names: &Names<'a>) -> Result<Format<'a>> {
        Format::read(text, names, None)
    }

    /// A text that names entities by their IRIs, which a name in no braces is given angle
    /// brackets for.
    pub fn parse_entities(text: &str, names: &Names<'a>) -> Result<Format<'a>> {
        Format::read(text, names, Some(("format".to_string(), vec!["<%s>".to_string()])))
    }

    /// Read a format in which `bare` is the function a name in no braces goes through.
    fn read(text: &str, names: &Names<'a>, bare: Option<(String, Vec<String>)>) -> Result<Format<'a>> {
        let mut parts = Vec::new();
        let mut plain = String::new();
        let mut rest = text;
        while let Some(at) = rest.find('%') {
            plain.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            if let Some(after) = rest.strip_prefix('%') {
                plain.push('%');
                rest = after;
            } else if let Some(after) = rest.strip_prefix('{') {
                if !plain.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut plain)));
                }
                let (part, after) = Format::placeholder(after, names)?;
                parts.push(part);
                rest = after;
            } else {
                // `%name`, for a name that is known; any other is text.
                let end = rest.find(|c: char| !(c.is_alphabetic() || c == '_')).unwrap_or(rest.len());
                let name = &rest[..end];
                match Format::source(name, names)? {
                    Source::Extension(..) => {
                        plain.push('%');
                        plain.push_str(name);
                    }
                    source => {
                        if !plain.is_empty() {
                            parts.push(Part::Text(std::mem::take(&mut plain)));
                        }
                        parts.push(Part::Name(source, bare.iter().cloned().collect()));
                    }
                }
                rest = &rest[end..];
            }
        }
        plain.push_str(rest);
        if !plain.is_empty() {
            parts.push(Part::Text(plain));
        }
        Ok(Format { parts, namespaces: names.namespaces.clone() })
    }

    /// The placeholder that begins behind a `%{`, and what follows it.
    fn placeholder<'t>(text: &'t str, names: &Names<'a>) -> Result<(Part<'a>, &'t str)> {
        let unterminated = || anyhow::anyhow!("Unterminated placeholder in format string");
        let end = text.find(['}', '|']).ok_or_else(unterminated)?;
        let source = Format::source(&text[..end], names)?;
        let mut functions = Vec::new();
        let mut rest = &text[end..];
        while let Some(after) = rest.strip_prefix('|') {
            let end = after.find(['}', '|', '(']).ok_or_else(unterminated)?;
            let name = after[..end].to_string();
            let mut arguments = Vec::new();
            rest = &after[end..];
            if let Some(mut within) = rest.strip_prefix('(') {
                loop {
                    within = within.trim_start_matches(|c: char| c == ',' || c.is_whitespace());
                    let first = within.chars().next().ok_or_else(unterminated)?;
                    if first == ')' {
                        within = &within[1..];
                        break;
                    }
                    let (argument, after) = match first {
                        '\'' | '"' => within[1..].split_once(first).ok_or_else(unterminated)?,
                        _ => within.split_at(within.find([',', ')']).ok_or_else(unterminated)?),
                    };
                    arguments.push(argument.to_string());
                    within = after;
                }
                rest = within.trim_start();
                if !rest.starts_with(['}', '|']) {
                    if rest.is_empty() {
                        return Err(unterminated());
                    }
                    bail!("Extra text after modifier call");
                }
            }
            let takes = match name.as_str() {
                "upper" | "lower" | "short" | "prefix" | "suffix" => 0..=0,
                "format" | "list_item" | "default" => 1..=1,
                "replace" => 2..=2,
                "flatten" => 0..=3,
                "uriexpr_slot_value" => bail!("the function {name} of a format is not one owlmake has"),
                _ => bail!("Unknown modifier: {name}"),
            };
            if !takes.contains(&arguments.len()) {
                bail!("Invalid call for function {name}");
            }
            functions.push((name, arguments));
        }
        Ok((Part::Name(source, functions), rest.strip_prefix('}').ok_or_else(unterminated)?))
    }

    fn source(name: &str, names: &Names<'a>) -> Result<Source<'a>> {
        if let Some(variable) = names.variables.borrow().get(name) {
            return Ok(Source::Variable(variable.clone()));
        }
        match (name, Release::current()) {
            ("serial", Release::V1_6_1 | Release::V1_7) => return Ok(Source::Serial(names.serial.clone())),
            ("hash", Release::V1_6_1 | Release::V1_7) => return Ok(Source::Hash(hash::hash)),
            ("legacy_hash", Release::V1_7) => return Ok(Source::Hash(hash::long_hash)),
            ("mapping_sameness_id", Release::V1_7) => return Ok(Source::Hash(hash::sameness)),
            // In ODK 1.6 the rules of `sssom:inject` have a name for the CURIE of a side.
            ("subject_curie" | "object_curie", Release::V1_6_0) if names.ontology.is_some() => {
                let slot = if name == "subject_curie" { "subject_id" } else { "object_id" };
                return Ok(Source::Curie(Of::Mapping.slot(slot).expect("a mapping has the slot").0));
            }
            _ => {}
        }
        let side = [("subject_label", "subject"), ("object_label", "object")].into_iter().find(|(label, _)| *label == name);
        if let (Some((_, side)), Some(ontology)) = (side, names.ontology) {
            return Ok(Source::Label { side, ontology });
        }
        Ok(match Of::Mapping.slot(name) {
            Some((slot, _)) => Source::Slot(slot),
            None => Source::Extension(name.to_string(), names.prefixes.expand(name, &mut BTreeSet::new())),
        })
    }

    /// The text for one mapping.
    pub fn of(&self, mapping: &Mapping) -> String {
        let filled = self.parts.iter().map(|part| match part {
            Part::Text(text) => text.clone(),
            Part::Name(source, functions) => {
                let value = match source {
                    Source::Slot(slot) => mapping.slots.get(*slot).cloned().map_or(Filled::Nothing, Filled::Value),
                    Source::Curie(slot) => match mapping.slots.get(*slot) {
                        Some(Value::Text(iri)) => Filled::Value(Value::Text(self.namespaces.shorten(iri))),
                        _ => Filled::Nothing,
                    },
                    Source::Extension(name, property) => {
                        let extensions = mapping.extensions.as_ref();
                        let extension = extensions.and_then(|extensions| extensions.get(name).or_else(|| extensions.get(property)));
                        match extension {
                            Some(extension) => Filled::Value(Value::Text(extension.text.clone())),
                            // A name no mapping has is left as it stands in ODK 1.6.0.
                            None if Release::current() == Release::V1_6_0 => Filled::Value(Value::Text(format!("%{{{name}}}"))),
                            None => Filled::Nothing,
                        }
                    }
                    Source::Label { side, ontology } => {
                        let stated = mapping.text(&format!("{side}_label"));
                        let label = stated.or_else(|| ontology.label(mapping.text(&format!("{side}_id"))?));
                        Filled::Value(Value::Text(label.map_or_else(|| format!("Unknown {side}"), str::to_string)))
                    }
                    Source::Variable(variable) => variable.of(mapping).map_or(Filled::Nothing, |value| Filled::Value(Value::Text(value))),
                    Source::Serial(serial) => Filled::Count(serial.replace(serial.get() + 1)),
                    Source::Hash(hash) => Filled::Value(Value::Text(hash(mapping))),
                };
                functions.iter().fold(value, |value, (name, arguments)| self.call(name, value, arguments)).text()
            }
        });
        filled.collect()
    }

    fn call(&self, name: &str, value: Filled, arguments: &[String]) -> Filled {
        let list = |value: &Filled| match value {
            Filled::Value(Value::List(items)) => Some(items.clone()),
            _ => None,
        };
        match name {
            "list_item" => {
                let at = arguments[0].parse::<usize>().ok().and_then(|n| n.checked_sub(1));
                let item = list(&value).zip(at).and_then(|(items, at)| items.get(at).cloned());
                item.map_or(value, |item| Filled::Value(Value::Text(item)))
            }
            "flatten" => match list(&value) {
                Some(items) => {
                    let argument = |at: usize, unless: &str| arguments.get(at).cloned().unwrap_or_else(|| unless.to_string());
                    let text = argument(1, "") + &items.join(&argument(0, ", ")) + &argument(2, "");
                    Filled::Value(Value::Text(text))
                }
                None => value,
            },
            "default" => {
                let nothing = match &value {
                    Filled::Nothing => true,
                    Filled::Value(Value::Text(text)) => text.is_empty(),
                    Filled::Value(Value::List(items)) => items.is_empty(),
                    _ => false,
                };
                if nothing {
                    Filled::Value(Value::Text(arguments[0].clone()))
                } else {
                    value
                }
            }
            // The others make a text of a text, and of a list a list.
            _ => match value {
                Filled::Value(Value::List(items)) => {
                    let items = items.into_iter().map(|item| self.one(name, &Filled::Value(Value::Text(item)), arguments));
                    Filled::Value(Value::List(items.collect()))
                }
                value => Filled::Value(Value::Text(self.one(name, &value, arguments))),
            },
        }
    }

    fn one(&self, name: &str, value: &Filled, arguments: &[String]) -> String {
        let text = value.text();
        match name {
            "upper" => text.to_uppercase(),
            "lower" => text.to_lowercase(),
            "short" => self.namespaces.shorten(&text),
            "prefix" => self.namespaces.split(&text).map(|(prefix, _)| prefix.to_string()).unwrap_or_default(),
            "suffix" => self.namespaces.split(&text).map(|(_, local)| local.to_string()).unwrap_or_default(),
            "replace" => text.replace(&arguments[0], &arguments[1]),
            _ => printed(&arguments[0], value),
        }
    }
}

/// `value` as a conversion of `format` prints it: `%s`, `%d`, `%f` and `%x`, with a width, a
/// number of decimals, and `-` or `0` ahead of those.
fn printed(format: &str, value: &Filled) -> String {
    static CONVERSION: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"%(?:1\$)?([-0+]*)([0-9]*)(?:\.([0-9]+))?([a-zA-Z%])").expect("it is a pattern"));
    let mut wrong = None;
    let text = CONVERSION.replace_all(format, |found: &regex::Captures| {
        let (flags, width, decimals) = (&found[1], found[2].parse().unwrap_or(0), found.get(3).and_then(|n| n.as_str().parse::<usize>().ok()));
        let number = match value {
            Filled::Value(Value::Number(number)) => Some(*number),
            _ => None,
        };
        let said = match (&found[4], value, number) {
            ("%", ..) => "%".to_string(),
            ("n", ..) => return "\n".to_string(),
            ("s", ..) => value.text().chars().take(decimals.unwrap_or(usize::MAX)).collect(),
            ("d", Filled::Count(count), _) => count.to_string(),
            ("x", Filled::Count(count), _) => format!("{count:x}"),
            ("f", _, Some(number)) => format!("{number:.*}", decimals.unwrap_or(6)),
            (conversion, ..) => {
                let kind = match value {
                    Filled::Count(_) => "Integer",
                    Filled::Value(Value::Number(_)) => "Double",
                    _ => "String",
                };
                wrong.get_or_insert_with(|| format!("{conversion} != java.lang.{kind}"));
                return String::new();
            }
        };
        let said = if flags.contains('+') && !said.starts_with('-') && &found[4] != "s" { format!("+{said}") } else { said };
        match (flags.contains('-'), flags.contains('0') && &found[4] != "s") {
            (true, _) => format!("{said:<width$}"),
            (_, true) => format!("{said:0>width$}"),
            _ => format!("{said:>width$}"),
        }
    });
    match wrong {
        // In ODK 1.6 a value a conversion cannot print is left as it is.
        Some(_) if Release::current() == Release::V1_6_0 => value.text(),
        Some(wrong) => wrong,
        None => text.into_owned(),
    }
}
