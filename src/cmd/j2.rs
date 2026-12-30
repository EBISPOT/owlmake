//! `j2 TEMPLATE DATA`: a text made of a Jinja template and the values of a YAML file.
//!
//! A template may print a value (`{{ … }}`), give one a name (`{% set NAME = … %}`) and
//! repeat a part for each item of a list or of a mapping's `.items()` (`{% for … in … %}`).
//! A value is a name, a text in quotes, or an entry of a mapping (`metrics.axiom_count`),
//! and may go through the filters `replace`, `upper` and `default`. A `-` at the edge of a
//! tag takes away the white space beside it. Whatever else Jinja has is refused by its name
//! and the line it stands on, and so is a name that has no value.

use std::collections::HashMap;

use anyhow::{anyhow, bail, Context, Result};
use serde_yaml::Value;

pub fn main(args: &[String]) -> i32 {
    match run(args) {
        Ok(text) => {
            use std::io::Write;
            match std::io::stdout().write_all(text.as_bytes()) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("j2: {e}");
                    1
                }
            }
        }
        Err(e) => {
            eprintln!("j2: {e:#}");
            1
        }
    }
}

fn run(args: &[String]) -> Result<String> {
    if let Some(option) = args.iter().find(|arg| arg.starts_with('-')) {
        bail!("unsupported option `{option}`");
    }
    let [template, data] = args else { bail!("a template and a file of data are needed (j2 TEMPLATE DATA.yml)") };
    if !data.ends_with(".yml") && !data.ends_with(".yaml") {
        bail!("unsupported format of `{data}` (.yml, .yaml)");
    }
    let read = |path: &str| std::fs::read_to_string(path).with_context(|| format!("reading {path}"));
    let documents = crate::dosdp::yaml_documents(&read(data)?).with_context(|| format!("reading {data}"))?;
    let values = match &documents[..] {
        [Value::Mapping(values)] => values,
        _ => bail!("{data} is not one mapping"),
    };
    let values = values.iter().filter_map(|(name, value)| Some((name.as_str()?.to_string(), value.clone())));
    let text = read(template)?.replace("\r\n", "\n");
    render(&text, values.collect()).with_context(|| template.to_string())
}

/// A part of a template, with the line it opens on.
enum Part<'t> {
    Text(&'t str),
    Print(&'t str, usize),
    Tag(&'t str, usize),
}

/// The parts of `template`, without the white space a `-` takes away.
fn parts(template: &str) -> Result<Vec<Part<'_>>> {
    let mut out = Vec::new();
    let mut rest = template;
    let mut trims = false;
    loop {
        let open = ["{{", "{%", "{#"].iter().filter_map(|mark| rest.find(mark)).min();
        let text = &rest[..open.unwrap_or(rest.len())];
        let text = if trims { text.trim_start() } else { text };
        let Some(open) = open else {
            out.push(Part::Text(text));
            return Ok(out);
        };
        let line = 1 + template[..template.len() - rest.len() + open].matches('\n').count();
        let (mark, inside) = rest[open..].split_at(2);
        let close = match mark {
            "{{" => "}}",
            "{%" => "%}",
            _ => bail!("line {line}: a comment is unsupported"),
        };
        let end = end_of(inside, close).ok_or_else(|| anyhow!("line {line}: `{mark}` has no `{close}`"))?;
        rest = &inside[end + 2..];
        let inside = &inside[..end];
        if inside.starts_with('+') || inside.ends_with('+') {
            bail!("line {line}: a `+` at the edge of a tag is unsupported");
        }
        out.push(Part::Text(if inside.starts_with('-') { text.trim_end() } else { text }));
        trims = inside.ends_with('-');
        let inside = inside.strip_prefix('-').unwrap_or(inside);
        let inside = inside.strip_suffix('-').unwrap_or(inside).trim();
        out.push(if mark == "{{" { Part::Print(inside, line) } else { Part::Tag(inside, line) });
    }
}

/// Where `close` stands in `text`, outside of a text in quotes.
fn end_of(text: &str, close: &str) -> Option<usize> {
    let mut quote = None;
    let mut characters = text.char_indices();
    while let Some((at, c)) = characters.next() {
        match quote {
            Some(_) if c == '\\' => drop(characters.next()),
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if text[at..].starts_with(close) => return Some(at),
            None => {}
        }
    }
    None
}

/// The values of the names, those of a `for` in a scope of its own.
struct Scopes(Vec<HashMap<String, Value>>);

impl Scopes {
    fn get(&self, name: &str) -> Option<&Value> {
        self.0.iter().rev().find_map(|scope| scope.get(name))
    }

    fn set(&mut self, name: &str, value: Value) {
        self.0.last_mut().expect("a scope").insert(name.to_string(), value);
    }
}

fn render(template: &str, values: HashMap<String, Value>) -> Result<String> {
    let mut out = String::new();
    let parts = parts(template)?;
    let end = write(&parts, 0, &mut Scopes(vec![values, HashMap::new()]), &mut Some(&mut out))?;
    if let Some(Part::Tag(tag, line)) = parts.get(end) {
        bail!("line {line}: `{tag}` ends nothing");
    }
    Ok(out)
}

/// Writes `parts` from `at` to the `endfor` that ends them, or to the last one, and gives
/// where that is. Without `out` the parts are only read.
fn write(parts: &[Part], mut at: usize, scopes: &mut Scopes, out: &mut Option<&mut String>) -> Result<usize> {
    while let Some(part) = parts.get(at) {
        match part {
            Part::Text(text) => {
                if let Some(out) = out {
                    out.push_str(text);
                }
            }
            Part::Print(expression, line) => {
                let expression = Expression::read(expression).with_context(|| format!("line {line}"))?;
                if let Some(out) = out {
                    out.push_str(&expression.value(scopes).and_then(|value| text_of(&value)).with_context(|| format!("line {line}"))?);
                }
            }
            Part::Tag("endfor", _) => return Ok(at),
            Part::Tag(tag, line) => {
                let (word, rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
                let of_line = || format!("line {line}");
                match word {
                    "set" => {
                        let (name, value) = rest
                            .split_once('=')
                            .filter(|(name, _)| is_name(name.trim()))
                            .ok_or_else(|| anyhow!("line {line}: unsupported `{tag}`"))?;
                        let value = Expression::read(value).with_context(of_line)?;
                        if out.is_some() {
                            let value = value.value(scopes).with_context(of_line)?;
                            scopes.set(name.trim(), value);
                        }
                    }
                    "for" => {
                        let (names, items) =
                            rest.split_once(" in ").ok_or_else(|| anyhow!("line {line}: unsupported `{tag}`"))?;
                        let names: Vec<&str> = names.split(',').map(str::trim).collect();
                        if names.len() > 2 || !names.iter().all(|name| is_name(name)) {
                            bail!("line {line}: unsupported `{tag}`");
                        }
                        let items = Expression::read(items).with_context(of_line)?;
                        let body = at + 1;
                        let end = write(parts, body, scopes, &mut None)?;
                        if end == parts.len() {
                            bail!("line {line}: `{tag}` has no `endfor`");
                        }
                        if out.is_some() {
                            for item in items.items(scopes, names.len()).with_context(of_line)? {
                                scopes.0.push(names.iter().map(|name| name.to_string()).zip(item).collect());
                                let written = write(parts, body, scopes, out);
                                scopes.0.pop();
                                written?;
                            }
                        }
                        at = end;
                    }
                    _ => bail!("line {line}: `{word}` is unsupported"),
                }
            }
        }
        at += 1;
    }
    Ok(at)
}

fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A value of the template, and the filters it goes through.
struct Expression {
    from: Operand,
    filters: Vec<Filter>,
}

enum Operand {
    Text(String),
    /// A name and the keys that lead on from it.
    Path(String, Vec<String>),
    /// The entries of the mapping a path leads to.
    Items(String, Vec<String>),
}

enum Filter {
    Upper,
    Replace(Operand, Operand),
    Default(Operand),
}

impl Expression {
    fn read(text: &str) -> Result<Expression> {
        let mut rest = text.trim();
        let from = operand(&mut rest)?;
        let mut filters = Vec::new();
        while !rest.is_empty() {
            rest = match rest.strip_prefix('|') {
                Some(rest) => rest.trim_start(),
                None => bail!("unsupported `{rest}` in `{}`", text.trim()),
            };
            let name = word(&mut rest).to_string();
            let mut arguments = Vec::new();
            if let Some(inside) = rest.strip_prefix('(') {
                rest = inside.trim_start();
                while !rest.starts_with(')') {
                    arguments.push(operand(&mut rest)?);
                    match rest.strip_prefix(',') {
                        Some(next) => rest = next.trim_start(),
                        None if rest.starts_with(')') => {}
                        None => bail!("unsupported `{rest}` in `{}`", text.trim()),
                    }
                }
                rest = rest[1..].trim_start();
            }
            let count = arguments.len();
            let mut arguments = arguments.into_iter();
            filters.push(match (name.as_str(), arguments.next(), arguments.next()) {
                ("upper", None, None) => Filter::Upper,
                ("default", Some(value), None) => Filter::Default(value),
                ("replace", Some(old), Some(new)) if count == 2 => Filter::Replace(old, new),
                _ => bail!("the filter `{name}` with {count} arguments is unsupported"),
            });
        }
        Ok(Expression { from, filters })
    }

    fn value(&self, scopes: &Scopes) -> Result<Value> {
        let mut value = self.from.value(scopes);
        for filter in &self.filters {
            value = match filter {
                Filter::Default(other) => match value {
                    Err(Missing::Entry(_)) => other.value(scopes),
                    value => value,
                },
                Filter::Upper => Ok(text_of(&value?)?.to_uppercase().into()),
                Filter::Replace(old, new) => {
                    let text = text_of(&value?)?;
                    Ok(text.replace(&text_of(&old.value(scopes)?)?, &text_of(&new.value(scopes)?)?).into())
                }
            };
        }
        Ok(value?)
    }

    /// What a `for` goes over, each item as the `count` values it gives.
    fn items(&self, scopes: &Scopes, count: usize) -> Result<Vec<Vec<Value>>> {
        if let Expression { from: Operand::Items(name, keys), filters } = self {
            return match (path(name, keys, scopes)?, count) {
                (Value::Mapping(entries), 2) if filters.is_empty() => {
                    Ok(entries.into_iter().map(|(key, value)| vec![key, value]).collect())
                }
                _ => bail!("unsupported use of `.items()`"),
            };
        }
        match (self.value(scopes)?, count) {
            (Value::Sequence(items), 1) => Ok(items.into_iter().map(|item| vec![item]).collect()),
            _ => bail!("a `for` over this value is unsupported (a list, or the `.items()` of a mapping)"),
        }
    }
}

/// Why there is no value.
enum Missing {
    /// A name or an entry that is not there, which `default` answers for.
    Entry(String),
    Other(anyhow::Error),
}

impl From<Missing> for anyhow::Error {
    fn from(missing: Missing) -> anyhow::Error {
        match missing {
            Missing::Entry(name) => anyhow!("`{name}` is undefined"),
            Missing::Other(error) => error,
        }
    }
}

impl From<anyhow::Error> for Missing {
    fn from(error: anyhow::Error) -> Missing {
        Missing::Other(error)
    }
}

impl Operand {
    fn value(&self, scopes: &Scopes) -> std::result::Result<Value, Missing> {
        match self {
            Operand::Text(text) => Ok(text.as_str().into()),
            Operand::Path(name, keys) => path(name, keys, scopes),
            Operand::Items(..) => Err(Missing::Other(anyhow!("`.items()` is unsupported outside of a `for`"))),
        }
    }
}

/// The value `keys` lead to from `name`. Only the last of them may be missing.
fn path(name: &str, keys: &[String], scopes: &Scopes) -> std::result::Result<Value, Missing> {
    let mut value = scopes.get(name).ok_or_else(|| Missing::Entry(name.to_string()));
    let mut so_far = name.to_string();
    for key in keys {
        let Value::Mapping(entries) = value.map_err(|missing| Missing::Other(missing.into()))? else {
            return Err(Missing::Other(anyhow!("`{so_far}` is no mapping, so `{so_far}.{key}` is unsupported")));
        };
        so_far = format!("{so_far}.{key}");
        value = entries.get(key.as_str()).ok_or_else(|| Missing::Entry(so_far.clone()));
    }
    value.cloned()
}

/// The word `rest` opens with, which goes from it with the blanks after it.
fn word<'t>(rest: &mut &'t str) -> &'t str {
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
    let (word, after) = rest.split_at(end);
    *rest = after.trim_start();
    word
}

fn operand(rest: &mut &str) -> Result<Operand> {
    let text = *rest;
    if let Some(quote) = text.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let inside = &text[1..];
        let end = inside.find(quote).ok_or_else(|| anyhow!("`{text}` has no closing quote"))?;
        if inside[..end].contains('\\') {
            bail!("a `\\` in a text is unsupported: `{text}`");
        }
        *rest = inside[end + 1..].trim_start();
        return Ok(Operand::Text(inside[..end].to_string()));
    }
    let name = word(rest);
    if !is_name(name) {
        bail!("unsupported `{text}`");
    }
    const OF_JINJA: [&str; 14] = [
        "True", "False", "None", "true", "false", "none", "not", "loop", "range", "dict", "lipsum", "cycler", "joiner",
        "namespace",
    ];
    if OF_JINJA.contains(&name) {
        bail!("`{name}` is unsupported");
    }
    let mut keys = Vec::new();
    while let Some(after) = rest.strip_prefix('.') {
        *rest = after.trim_start();
        let key = word(rest);
        if !is_name(key) {
            bail!("unsupported `{text}`");
        }
        if let Some(after) = rest.strip_prefix('(') {
            let Some(after) = after.trim_start().strip_prefix(')').filter(|_| key == "items") else {
                bail!("the call of `{key}` is unsupported");
            };
            *rest = after.trim_start();
            return Ok(Operand::Items(name.to_string(), keys));
        }
        keys.push(key.to_string());
    }
    Ok(Operand::Path(name.to_string(), keys))
}

/// A value as a template prints it.
fn text_of(value: &Value) -> Result<String> {
    Ok(match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Null => "None".to_string(),
        Value::Number(number) if !number.is_f64() => number.to_string(),
        // Between these a number has the digits that tell it from any other, without an exponent.
        Value::Number(number) => match number.as_f64().unwrap_or(f64::NAN) {
            n if n == 0.0 || (1e-4..1e16).contains(&n.abs()) => format!("{n:?}"),
            _ => bail!("the number {number} is unsupported"),
        },
        _ => bail!("a list or a mapping is unsupported as text"),
    })
}
