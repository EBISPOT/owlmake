//! Writing a set, as a table or as JSON.

use std::collections::{BTreeMap, BTreeSet};

use super::{Definition, Extension, Extensions, Extra, Kind, Mapping, Namespaces, Of, Prefixes, Set, Slots, Value, ValueType, Version};
use crate::emulation::Behaviour;

/// How a set is written.
#[derive(Clone)]
pub struct Options {
    /// The version of the standard the set is to keep to.
    pub version: Version,
    pub extra: Extra,
    /// Whether what every mapping says alike is said by the set.
    pub condense: bool,
    pub sort: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { version: Version::LATEST, extra: Extra::Defined, condense: true, sort: true }
    }
}

/// How the values of a header, and the cells of a table, are quoted.
#[derive(Clone, Copy, Default)]
pub struct Table {
    /// Whether a comma divides the cells.
    pub commas: bool,
    /// Whether each value of the header is in quotation marks.
    pub quote_all: bool,
}

/// How a set in JSON has its IRIs.
#[derive(Clone, Copy, Default)]
pub struct Json {
    pub shorten: bool,
    /// Whether the prefixes are a JSON-LD context.
    pub context: bool,
}

/// The licence of a set that states none.
const ALL_RIGHTS_RESERVED: &str = "https://w3id.org/sssom/license/all-rights-reserved";

/// The identifier of a set that has none.
const UNNAMED: &str = "http://sssom.invalid/owlmake";

/// A number as it is written: with three decimals at most, the half rounded away from zero.
pub fn number(number: f64) -> String {
    // The numbers half-way between two of three decimals are the odd sixteenths.
    let halfway = (number * 16.0).fract() == 0.0 && (number * 8.0).fract() != 0.0;
    let text = format!("{:.3}", if halfway { number + number.signum() * 0.0001 } else { number });
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A set that is ready to be written.
struct Ready {
    set: Set,
    shortened: Namespaces,
    prefixes: Prefixes,
    used: BTreeSet<String>,
    /// The definitions of the extensions that are written, by their properties.
    definitions: Vec<Definition>,
    /// Those of them a mapping has.
    of_mappings: Vec<Definition>,
    /// The slots of a mapping the set speaks for.
    condensed: BTreeSet<u8>,
    extra: Extra,
}

fn ready(mut set: Set, options: &Options) -> Ready {
    let mut prefixes = Prefixes::builtin();
    prefixes.extend(&set.prefixes);
    if set.text("license").is_none_or(str::is_empty) {
        set.set_text("license", ALL_RIGHTS_RESERVED);
    }
    if set.text("mapping_set_id").is_none_or(str::is_empty) {
        set.set_text("mapping_set_id", UNNAMED);
    }
    let shortened = Namespaces::of(&prefixes);
    let mut used = BTreeSet::new();
    let (definitions, of_mappings) = definitions(&set, options.extra, &shortened, &mut used);
    set.definitions = definitions.clone();
    set.restrict_to(options.version);
    if options.sort {
        set.mappings.sort_by(Mapping::order);
    }
    entities(Of::Set, &set.slots, &shortened, &mut used);
    for mapping in &set.mappings {
        entities(Of::Mapping, &mapping.slots, &shortened, &mut used);
    }
    let builtin = Prefixes::builtin();
    used.retain(|name| builtin.get(name).is_none());
    let condensed = if options.condense { set.condense(options.version) } else { BTreeSet::new() };
    set.version = set.compliant_version();
    Ready { set, shortened, prefixes, used, definitions, of_mappings, condensed, extra: options.extra }
}

/// Take in the prefixes the entities of these slots are shortened with.
fn entities(of: Of, slots: &Slots, shortened: &Namespaces, used: &mut BTreeSet<String>) {
    for (at, value) in slots.iter().filter(|(at, _)| of.at(*at).kind == Kind::Entity) {
        let _ = at;
        let iris: &[String] = match value {
            Value::Text(iri) => std::slice::from_ref(iri),
            Value::List(iris) => iris,
            Value::Number(_) => &[],
        };
        for (prefix, _) in iris.iter().filter_map(|iri| shortened.split(iri)) {
            if !used.contains(prefix) {
                used.insert(prefix.to_string());
            }
        }
    }
}

/// The definitions of all the extensions a set has, by their properties, and those of its
/// mappings. A property of values of several kinds holds texts.
fn definitions(set: &Set, extra: Extra, shortened: &Namespaces, used: &mut BTreeSet<String>) -> (Vec<Definition>, Vec<Definition>) {
    if extra == Extra::None {
        return (Vec::new(), Vec::new());
    }
    let mut kinds: BTreeMap<&str, (BTreeSet<ValueType>, bool)> = BTreeMap::new();
    let of_mappings = set.mappings.iter().filter_map(|mapping| mapping.extensions.as_ref()).map(|extensions| (extensions, true));
    let mut order: Vec<&str> = Vec::new();
    for (extensions, of_mapping) in set.extensions.iter().map(|extensions| (extensions, false)).chain(of_mappings) {
        for (property, extension) in extensions {
            if extension.kind == ValueType::Identifier {
                used.extend(shortened.split(&extension.text).map(|(prefix, _)| prefix.to_string()));
            }
            let (kinds, in_a_mapping) = kinds.entry(property).or_insert_with(|| {
                order.push(property);
                Default::default()
            });
            kinds.insert(extension.kind);
            *in_a_mapping |= of_mapping;
        }
    }
    // An extension of no name of its own is numbered as a table of them is gone through.
    let hashes: Vec<i32> = order.iter().map(|property| crate::owlapi_hash::java_string_hash(property)).collect();
    let mut unnamed = 0;
    let (mut all, mut of_mappings) = (Vec::new(), Vec::new());
    for property in crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|i| order[i]) {
        let (kinds, in_a_mapping) = &kinds[property];
        let kind = if kinds.len() == 1 { *kinds.first().unwrap_or(&ValueType::Text) } else { ValueType::Text };
        let definition = match set.definitions.iter().find(|definition| definition.property == property) {
            Some(definition) if definition.kind() == kind => definition.clone(),
            Some(definition) => Definition { type_hint: ValueType::Text.iri(), ..definition.clone() },
            None => {
                let slot_name = property.strip_prefix(super::UNDEFINED).map(str::to_string).unwrap_or_else(|| {
                    unnamed += 1;
                    format!("extra{unnamed}")
                });
                Definition { slot_name, property: property.to_string(), type_hint: kind.iri() }
            }
        };
        if !Definition::is_name(&definition.slot_name) {
            continue;
        }
        if extra == Extra::Defined {
            used.extend(shortened.split(property).map(|(prefix, _)| prefix.to_string()));
        }
        if *in_a_mapping {
            of_mappings.push(definition.clone());
        }
        all.push(definition);
    }
    all.sort_by(|a, b| a.property.cmp(&b.property));
    of_mappings.sort_by(|a, b| a.property.cmp(&b.property));
    (all, of_mappings)
}

impl Ready {
    fn shorten(&self, kind: Kind, text: &str) -> String {
        if kind == Kind::Entity {
            self.shortened.shorten(text)
        } else {
            text.to_string()
        }
    }

    fn extension(&self, extension: &Extension) -> String {
        if extension.kind == ValueType::Identifier {
            self.shortened.shorten(&extension.text)
        } else {
            extension.text.clone()
        }
    }

    fn extensions<'a>(&'a self, of: &'a Option<Extensions>) -> impl Iterator<Item = (&'a Definition, &'a Extension)> {
        self.definitions.iter().filter_map(move |definition| Some((definition, of.as_ref()?.get(&definition.property)?)))
    }

    fn defines(&self) -> &[Definition] {
        if self.extra == Extra::Defined {
            &self.definitions
        } else {
            &[]
        }
    }

    /// The header of a table, each line behind `mark`.
    fn header(&self, mark: &str, table: Table) -> String {
        let mut out = String::new();
        let mut line = |parts: &[&str]| {
            out.push_str(mark);
            parts.iter().for_each(|part| out.push_str(part));
            out.push('\n');
        };
        let quoted = |text: &str| quoted(text, table.quote_all);
        if self.set.version == Version::V1_1 {
            // It is a text, and up to ODK 1.6.1 it is written as one.
            let quote = table.quote_all || Behaviour::SssomJavaOf1_6_1.is_reproduced();
            line(&["sssom_version: ", &self::quoted(self.set.version.text(), quote)]);
        }
        if !self.used.is_empty() {
            line(&["curie_map:"]);
            for name in &self.used {
                line(&["  ", name, ": ", &quoted(self.prefixes.get(name).unwrap_or(""))]);
            }
        }
        for (at, value) in self.set.slots.iter() {
            let slot = Of::Set.at(at);
            match value {
                Value::Text(text) => line(&[slot.name, ": ", &quoted(&self.shorten(slot.kind, text))]),
                Value::Number(value) if table.quote_all => line(&[slot.name, ": ", &quoted(&number(*value))]),
                Value::Number(value) => line(&[slot.name, ": ", &number(*value)]),
                Value::List(items) if items.is_empty() => {}
                Value::List(items) => {
                    line(&[slot.name, ":"]);
                    for item in items {
                        line(&["  - ", &quoted(&self.shorten(slot.kind, item))]);
                    }
                }
            }
        }
        if !self.defines().is_empty() {
            line(&["extension_definitions:"]);
            for definition in self.defines() {
                line(&["  - slot_name: ", &quoted(&definition.slot_name)]);
                line(&["    property: ", &quoted(&self.shortened.shorten(&definition.property))]);
                if definition.kind() != ValueType::Text {
                    line(&["    type_hint: ", &quoted(&self.shortened.shorten(&definition.type_hint))]);
                }
            }
        }
        for (definition, extension) in self.extensions(&self.set.extensions) {
            line(&[&definition.slot_name, ": ", &quoted(&self.extension(extension))]);
        }
        out
    }

    fn rows(&self, table: Table) -> String {
        let separator = if table.commas { "," } else { "\t" };
        let used: BTreeSet<u8> = self.set.mappings.iter().flat_map(|mapping| mapping.slots.iter().map(|(at, _)| at)).collect();
        let used: Vec<u8> = used.difference(&self.condensed).copied().collect();
        let mut columns: Vec<&str> = used.iter().map(|at| Of::Mapping.at(*at).name).collect();
        let extended = self.set.mappings.iter().any(|mapping| mapping.extensions.is_some());
        columns.extend(self.of_mappings.iter().map(|definition| definition.slot_name.as_str()));
        // A set without a mapping has the columns each mapping has to have.
        if columns.is_empty() {
            columns = vec!["subject_id", "predicate_id", "object_id", "mapping_justification"];
        }
        let mut out = columns.join(separator);
        out.push('\n');
        for mapping in &self.set.mappings {
            let mut cells: Vec<String> = Vec::with_capacity(columns.len());
            for &at in &used {
                let kind = Of::Mapping.at(at).kind;
                cells.push(match mapping.slots.get(at) {
                    None => String::new(),
                    Some(Value::Text(text)) => cell(&self.shorten(kind, text), table.commas),
                    Some(Value::Number(value)) => number(*value),
                    Some(Value::List(items)) => {
                        let items: Vec<String> = items.iter().map(|item| self.shorten(kind, item)).collect();
                        list_cell(&items, table.commas)
                    }
                });
            }
            // A mapping without any extension ends ahead of their columns.
            if let Some(extensions) = mapping.extensions.as_ref().filter(|_| extended) {
                for definition in &self.of_mappings {
                    let extension = extensions.get(&definition.property);
                    cells.push(extension.map(|extension| cell(&self.extension(extension), table.commas)).unwrap_or_default());
                }
            }
            out.push_str(&cells.join(separator));
            out.push('\n');
        }
        out
    }
}

/// The set as a table, with its header.
pub fn table(set: Set, options: &Options, table: Table) -> String {
    let ready = ready(set, options);
    ready.header("#", table) + &ready.rows(table)
}

/// The set as a header, and as the rows of a table without one.
pub fn header_and_rows(set: Set, options: &Options, table: Table) -> (String, String) {
    let ready = ready(set, options);
    (ready.header("", table), ready.rows(table))
}

/// A cell of a table: in quotation marks where it holds what would end it, or one of them.
fn cell(text: &str, commas: bool) -> String {
    if text.contains([if commas { ',' } else { '\t' }, '\n', '\r', '"']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// A list in a cell, with `|` between its items. From ODK 1.7 on a `|` in one of them is
/// behind a `\`, and so is a `\` that would otherwise be taken for the one ahead of a `|`.
fn list_cell(items: &[String], commas: bool) -> String {
    if Behaviour::ListSplitsAtEveryBar.is_reproduced() {
        return cell(&items.join("|"), commas);
    }
    let mut out = String::new();
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push('|');
        }
        let mut chars = item.chars().peekable();
        while let Some(c) = chars.next() {
            let doubled = match (c, chars.peek()) {
                ('\\', Some(next)) => matches!(next, '\\' | '|'),
                ('\\', None) => i + 1 < items.len(),
                ('|', _) => true,
                _ => false,
            };
            if doubled {
                out.push('\\');
            }
            out.push(c);
        }
    }
    cell(&out, commas)
}

/// A text as a value of a header: plain where a reader has the same text of that, and in
/// quotation marks where it has not.
pub fn quoted(text: &str, always: bool) -> String {
    let mut chars = text.chars();
    let blank = |c: Option<char>| matches!(c, None | Some('\u{feff}' | '\n' | '\r' | ' ' | '\t'));
    let mut quote = always
        || match chars.next() {
            None | Some(',' | '[' | ']' | '{' | '}' | '#' | '&' | '*' | '!' | '|' | '>' | '\'' | '"' | '%' | '@' | '`' | ' ') => true,
            Some(':' | '?' | '-') => blank(chars.next()),
            _ => false,
        };
    let mut out = String::with_capacity(text.len() + 2);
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
            _ => "",
        };
        if !escape.is_empty() {
            out.push_str(escape);
            quote = true;
        } else if c <= '\u{1f}' || ('\u{7f}'..='\u{9f}').contains(&c) {
            out.push_str(&format!("\\x{:02x}", c as u32));
            quote = true;
        } else if matches!(c, '\u{fffe}' | '\u{ffff}') {
            out.push_str(&format!("\\u{:04x}", c as u32));
            quote = true;
        } else {
            match (c, chars.peek()) {
                (':', None | Some(' ')) | (' ', None | Some('#')) => quote = true,
                _ => {}
            }
            out.push(c);
        }
    }
    if !quote && !reads_as_another(text) {
        return out;
    }
    format!("\"{}\"", out.replace('"', "\\\""))
}

/// Whether a reader takes the text, written plain, for a value that is another text: `1.10` for
/// the number 1.1, `0012` for 10, `null` for nothing.
fn reads_as_another(text: &str) -> bool {
    if !crate::sssom::io::reads_as_a_value_in_yaml_1_1(text) {
        return false;
    }
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let whole = text.strip_prefix('-').unwrap_or(text);
    let is_itself = matches!(text, "true" | "false" | "0")
        || digits(whole) && !whole.starts_with('0')
        || (whole.contains('.') && digits(&whole.replacen('.', "", 1)))
            && text.parse().is_ok_and(|number| crate::java_number::double_to_string(number) == text)
        // A day, and a time of one, is a text to it.
        || text.get(..4).is_some_and(digits) && text.get(4..5) == Some("-");
    !is_itself
}

/// The set in JSON.
pub fn json(set: Set, options: &Options, json: Json) -> String {
    let ready = ready(set, &Options { version: options.version, ..options.clone() });
    let mut out = Writer::default();
    let iri = |text: &str| if json.shorten { ready.shortened.shorten(text) } else { text.to_string() };
    let slots = |out: &mut Writer, of: Of, slots: &Slots, but: &BTreeSet<u8>| {
        for (at, value) in slots.iter().filter(|(at, _)| !but.contains(at)) {
            let slot = of.at(at);
            let said = |text: &str| if slot.kind == Kind::Entity { iri(text) } else { text.to_string() };
            match value {
                Value::Text(text) => out.key(slot.name).text(&said(text)),
                // ODK 1.6.0 writes all the decimals a number has.
                Value::Number(value) if Behaviour::SssomJavaOf1_6.is_reproduced() => {
                    out.key(slot.name).plain(&crate::java_number::double_to_string(*value));
                }
                Value::Number(value) => out.key(slot.name).plain(&number(*value)),
                Value::List(items) if items.is_empty() => {}
                Value::List(items) => {
                    out.key(slot.name).open('[');
                    items.iter().for_each(|item| out.item().text(&said(item)));
                    out.close(']');
                }
            }
        }
    };
    let extensions = |out: &mut Writer, of: &Option<Extensions>| {
        for (definition, extension) in ready.extensions(of) {
            let out = out.key(&definition.slot_name);
            match extension.kind {
                ValueType::Boolean | ValueType::Double | ValueType::Integer => out.plain(&extension.text),
                ValueType::Identifier => out.text(&iri(&extension.text)),
                _ => out.text(&extension.text),
            }
        }
    };
    out.open('{');
    if json.shorten && !ready.used.is_empty() {
        out.key(if json.context { "@context" } else { "curie_map" }).open('{');
        for name in &ready.used {
            out.key(name).text(ready.prefixes.get(name).unwrap_or(""));
        }
        out.close('}');
    }
    if ready.set.version == Version::V1_1 {
        out.key("sssom_version").text(ready.set.version.text());
    }
    slots(&mut out, Of::Set, &ready.set.slots, &BTreeSet::new());
    if !ready.defines().is_empty() {
        out.key("extension_definitions").open('[');
        for definition in ready.defines() {
            out.item().open('{');
            out.key("slot_name").text(&definition.slot_name);
            out.key("property").text(&iri(&definition.property));
            if definition.kind() != ValueType::Text {
                out.key("type_hint").text(&iri(&definition.type_hint));
            }
            out.close('}');
        }
        out.close(']');
    }
    extensions(&mut out, &ready.set.extensions);
    out.key("mappings").open('[');
    for mapping in &ready.set.mappings {
        out.item().open('{');
        slots(&mut out, Of::Mapping, &mapping.slots, &ready.condensed);
        extensions(&mut out, &mapping.extensions);
        out.close('}');
    }
    out.close(']');
    out.close('}');
    out.text.push('\n');
    out.text
}

/// Writes JSON, one member and one item to a line.
#[derive(Default)]
struct Writer {
    text: String,
    depth: usize,
    /// Whether what is open has nothing in it yet.
    empty: bool,
}

impl Writer {
    fn open(&mut self, bracket: char) {
        self.text.push(bracket);
        self.depth += 1;
        self.empty = true;
    }

    fn close(&mut self, bracket: char) {
        self.depth -= 1;
        if Behaviour::SssomJavaOf1_6_1.is_reproduced() {
            self.empty = false;
        }
        // From ODK 1.7 on a list with nothing in it is `[]`, and what it ends goes on behind it.
        if !self.empty {
            self.line();
        }
        self.text.push(bracket);
    }

    fn line(&mut self) {
        self.text.push('\n');
        self.text.push_str(&"  ".repeat(self.depth));
    }

    fn item(&mut self) -> &mut Writer {
        if !self.empty {
            self.text.push(',');
        }
        self.line();
        self.empty = false;
        self
    }

    fn key(&mut self, name: &str) -> &mut Writer {
        self.item().text(name);
        self.text.push_str(": ");
        self
    }

    fn plain(&mut self, text: &str) {
        self.text.push_str(text);
    }

    fn text(&mut self, text: &str) {
        self.text.push('"');
        for c in text.chars() {
            match c {
                '"' | '\\' => self.text.extend(['\\', c]),
                '\u{8}' => self.text.push_str("\\b"),
                '\t' => self.text.push_str("\\t"),
                '\n' => self.text.push_str("\\n"),
                '\u{c}' => self.text.push_str("\\f"),
                '\r' => self.text.push_str("\\r"),
                c if c <= '\u{1f}' => self.text.push_str(&format!("\\u{:04x}", c as u32)),
                c => self.text.push(c),
            }
        }
        self.text.push('"');
    }
}
