//! Formatted texts: a text with `%{slot}` in it, which each mapping fills in.
//!
//! A slot's value goes through the functions named behind it, `%{subject_id|short}`. A name
//! that is no slot is an extension's, or its property; nothing stands for one the mapping does
//! not have.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use anyhow::{bail, Result};

use super::rules::Filter;
use super::{Mapping, Namespaces, Of, Prefixes, Value};
use crate::sssom::release::Release;

/// A variable: the value it has for the mappings of a filter, the last one stated first.
pub type Variable = Rc<RefCell<Vec<(Option<Rc<Filter>>, String)>>>;

/// What the names and the functions of a format stand for.
pub struct Names {
    pub prefixes: Prefixes,
    pub namespaces: Rc<Namespaces>,
    pub variables: RefCell<HashMap<String, Variable>>,
    /// How many times `%{serial}` has been filled in.
    pub serial: Rc<Cell<usize>>,
}

impl Names {
    pub fn new(prefixes: Prefixes) -> Names {
        let namespaces = Rc::new(Namespaces::of(&prefixes));
        Names { prefixes, namespaces, variables: RefCell::default(), serial: Rc::default() }
    }
}

/// What a name is filled in with.
enum Source {
    Slot(u8),
    /// An extension, by its name or its property.
    Extension(String, String),
    Variable(Variable),
    Serial(Rc<Cell<usize>>),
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

enum Part {
    Text(String),
    Name(Source, Vec<(String, Vec<String>)>),
}

/// A format, ready to be filled in.
pub struct Format {
    parts: Vec<Part>,
    namespaces: Rc<Namespaces>,
}

impl Format {
    pub fn parse(text: &str, names: &Names) -> Result<Format> {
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
                // `%name`, for a slot; any other is text.
                let end = rest.find(|c: char| !(c.is_alphabetic() || c == '_')).unwrap_or(rest.len());
                let name = &rest[..end];
                match Of::Mapping.slot(name) {
                    Some((slot, _)) if !name.starts_with('_') => {
                        if !plain.is_empty() {
                            parts.push(Part::Text(std::mem::take(&mut plain)));
                        }
                        parts.push(Part::Name(Source::Slot(slot), Vec::new()));
                    }
                    _ => {
                        plain.push('%');
                        plain.push_str(name);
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
    fn placeholder<'a>(text: &'a str, names: &Names) -> Result<(Part, &'a str)> {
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

    fn source(name: &str, names: &Names) -> Result<Source> {
        if let Some(variable) = names.variables.borrow().get(name) {
            return Ok(Source::Variable(variable.clone()));
        }
        if name == "serial" {
            return Ok(Source::Serial(names.serial.clone()));
        }
        if matches!(name, "hash" | "legacy_hash" | "mapping_sameness_id") {
            bail!("the placeholder {name} of a format is not one owlmake has");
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
                    Source::Variable(variable) => {
                        let values = variable.borrow();
                        let value = values.iter().find(|(filter, _)| filter.as_ref().is_none_or(|filter| filter.takes(mapping)));
                        value.map_or(Filled::Nothing, |(_, value)| Filled::Value(Value::Text(value.clone())))
                    }
                    Source::Serial(serial) => Filled::Count(serial.replace(serial.get() + 1)),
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
    wrong.unwrap_or_else(|| text.into_owned())
}
