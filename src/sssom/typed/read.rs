//! Reading a set, from a table or from JSON.
//!
//! A table is a header, the lines ahead of it that begin with `#`, and its rows. The header may
//! be a file of its own: one that is named, or one that stands beside a table without any,
//! `<table>.yml` or `<table>-meta.yml`. A value its slot cannot have, a prefix nothing declares
//! and a mapping without what each has to have are errors.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value as Raw;

use super::{Definition, Extension, Extensions, Extra, Kind, Mapping, Of, Prefixes, Set, Slot, Value, ValueType, Version};
use crate::emulation::Behaviour;

/// The forms a set is read and written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Tsv,
    Csv,
    Json,
    Turtle,
    /// A table with a description of it in JSON-LD.
    Csvw,
    /// The functional syntax of OWL.
    Ofn,
}

impl Format {
    /// Each with its name, the name of what it is, and the end of a file's name that says it.
    pub const NAMES: [(Format, &str, &str, &str); 6] = [
        (Format::Tsv, "tsv", "sssom/tsv", ".sssom.tsv"),
        (Format::Csv, "csv", "sssom/csv", ".sssom.csv"),
        (Format::Json, "json", "sssom/json", ".sssom.json"),
        (Format::Turtle, "ttl", "rdf turtle", ".ttl"),
        (Format::Csvw, "csvw", "csv-for-web", ".sssom.csvw"),
        (Format::Ofn, "ofn", "owl functional syntax", ".ofn"),
    ];

    /// The ones the release this writes as has.
    fn known() -> &'static [(Format, &'static str, &'static str, &'static str)] {
        &Format::NAMES[..if Behaviour::SssomJavaOf1_6_1.is_reproduced() { 4 } else { 6 }]
    }

    pub fn named(name: &str) -> Option<Format> {
        let name = name.to_lowercase();
        Format::known().iter().find(|(_, short, long, _)| *short == name || *long == name).map(|(format, ..)| *format)
    }

    /// The form a file's name says, behind the end that says it is compressed.
    pub fn of_file(name: &str) -> Option<Format> {
        let name = if Compression::of_file(name) == Compression::Gzip { &name[..name.len() - 3] } else { name };
        Format::known().iter().find(|(.., end)| name.ends_with(end)).map(|(format, ..)| *format)
    }

    pub fn extension(self) -> &'static str {
        Format::NAMES.iter().find(|(format, ..)| *format == self).map_or("", |(.., end)| end)
    }
}

/// Whether a file is compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    None,
    Gzip,
}

impl Compression {
    pub fn of_file(name: &str) -> Compression {
        if !Behaviour::SssomJavaOf1_6_1.is_reproduced() && name.ends_with(".gz") {
            Compression::Gzip
        } else {
            Compression::None
        }
    }
}

/// How much of a set is checked once it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    Nothing,
    /// What each mapping has to have.
    Mappings,
    All,
}

/// How a set is read.
#[derive(Clone)]
pub struct Options {
    pub format: Option<Format>,
    pub compression: Option<Compression>,
    pub extra: Extra,
    /// Whether a mapping is given what the set says of all of them.
    pub propagate: bool,
    /// The version of a set that states none.
    pub assumed: Version,
    pub checked: Checked,
    /// Prefixes a set need not declare.
    pub known: Prefixes,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            format: None,
            compression: None,
            extra: Extra::None,
            propagate: true,
            assumed: Version::V1_0,
            checked: Checked::All,
            known: Prefixes::default(),
        }
    }
}

/// The text of a file, or of standard input where it is named `-`.
fn text_of(name: &str, compression: Option<Compression>) -> Result<String> {
    let mut bytes = Vec::new();
    if name == "-" {
        std::io::stdin().read_to_end(&mut bytes)?;
    } else {
        bytes = std::fs::read(name)?;
    }
    if compression.unwrap_or(Compression::of_file(name)) == Compression::Gzip {
        let mut text = Vec::new();
        flate2::read::MultiGzDecoder::new(&bytes[..]).read_to_end(&mut text)?;
        bytes = text;
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Read the set in `file`, whose header is in `header` where that is given.
pub fn file(file: &str, header: Option<&str>, options: &Options) -> Result<Set> {
    let cannot_read = |name: &str| format!("Cannot read file {name}");
    if let Some(header) = header {
        if !matches!(options.format, None | Some(Format::Tsv | Format::Csv)) {
            bail!("Cannot read file {file}: Cannot read metadata from a separate file if the format is not TSV or CSV");
        }
        if file == "-" && header == "-" {
            bail!("Cannot read file {file}: Cannot read both TSV section and metadata from standard input");
        }
        let rows = text_of(file, options.compression).with_context(|| cannot_read(file))?;
        let header = text_of(header, options.compression).with_context(|| cannot_read(header))?;
        let format = options.format.or_else(|| Format::of_file(file));
        return table(&rows, Some(&header), separator(format), options).with_context(|| invalid(file));
    }
    let text = text_of(file, options.compression).with_context(|| cannot_read(file))?;
    let format = options.format.or_else(|| Format::of_file(file));
    // A form nothing says is told by the first character.
    let told = || match text.chars().next() {
        Some('#') => Some(Format::Tsv),
        Some('{') => Some(Format::Json),
        Some('@' | '[' | '<') => Some(Format::Turtle),
        Some(c) if c.is_lowercase() => Some(Format::Tsv),
        _ => None,
    };
    match format.or_else(told) {
        Some(Format::Json) => json(&text, options),
        Some(Format::Tsv | Format::Csv) if text.starts_with('{') => json(&text, options),
        Some(Format::Tsv | Format::Csv) => {
            // Up to ODK 1.6.1 only a file whose form nobody named is looked beside.
            let alone = text.starts_with('#') || options.format.is_some() && Behaviour::SssomJavaOf1_6_1.is_reproduced();
            let beside = if alone { None } else { header_beside(file) };
            let header = beside.map(|path| std::fs::read_to_string(&path).with_context(|| cannot_read(&path.to_string_lossy()))).transpose()?;
            table(&text, header.as_deref(), separator(format), options)
        }
        Some(_) => Err(anyhow!("a set in RDF or in OWL cannot be read here")),
        None => Err(anyhow!("Unrecognised SSSOM serialisation format")),
    }
    .with_context(|| invalid(file))
}

/// Read the header of a set alone, a file of YAML.
pub fn header(file: &str, options: &Options) -> Result<Set> {
    let text = std::fs::read_to_string(file).with_context(|| format!("Cannot read file {file}"))?;
    let read = || {
        let mut reader = Reader::new(options);
        let set = reader.set(yaml(&text)?)?;
        reader.finish(set, options)
    };
    read().with_context(|| invalid(file))
}

fn invalid(file: &str) -> String {
    if Behaviour::SssomJavaOf1_6_1.is_reproduced() {
        format!("Invalid SSSOM data in file {file}")
    } else {
        format!("Cannot load SSSOM data in file {file}")
    }
}

fn separator(format: Option<Format>) -> Option<char> {
    match format {
        Some(Format::Csv) => Some(','),
        Some(_) => Some('\t'),
        None => None,
    }
}

/// The file beside a table that has its header.
fn header_beside(table: &str) -> Option<PathBuf> {
    let path = Path::new(table);
    let name = path.file_name()?.to_str()?;
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let shorter = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem);
    [format!("{stem}.yml"), format!("{shorter}-meta.yml")].into_iter().map(|name| path.with_file_name(name)).find(|beside| beside.exists())
}

/// Read a table, whose cells `separator` divides; the first tab or comma of its rows says which
/// one does where that is not given.
fn table(text: &str, header: Option<&str>, separator: Option<char>, options: &Options) -> Result<Set> {
    let mut reader = Reader::new(options);
    let mut rows = text;
    let mut embedded = String::new();
    while let Some(line) = rows.strip_prefix('#') {
        let (line, after) = line.split_once('\n').unwrap_or((line, ""));
        // A spreadsheet writes the header as rows, with an empty cell for each further column.
        embedded.push_str(line.trim_end_matches(['\t', '\r']));
        embedded.push('\n');
        rows = after;
    }
    if !embedded.is_empty() && header.is_some() {
        bail!("the table has a header, and another one is given for it");
    }
    let stated = match (embedded.is_empty(), header) {
        (false, _) => Some(embedded.as_str()),
        (true, header) => header,
    };
    let mut set = match stated {
        Some(stated) => reader.set(yaml(stated)?)?,
        None => Set::default(),
    };
    let separator = separator.unwrap_or_else(|| rows.chars().take(32).find(|c| matches!(c, '\t' | ',')).unwrap_or('\t'));
    let mut rows = crate::sssom::io::rows_of(rows, separator).into_iter();
    let columns: Vec<String> = rows.next().unwrap_or_default().iter().map(|name| name.trim().to_string()).collect();
    for cells in rows {
        if cells.len() > columns.len() {
            bail!("Error when parsing TSV table: {} cells under {} columns, from `{}` on", cells.len(), columns.len(), cells[columns.len()]);
        }
        let given = columns.iter().zip(cells);
        let raw: BTreeMap<String, Raw> =
            given.map(|(name, cell)| (name.clone(), if cell.is_empty() { Raw::Null } else { Raw::String(cell) })).collect();
        set.mappings.push(reader.mapping(raw, set.version)?);
    }
    set.definitions = reader.definitions.clone();
    if options.propagate {
        set.propagate();
    }
    reader.finish(set, options)
}

/// Read a set in JSON.
fn json(text: &str, options: &Options) -> Result<Set> {
    let raw: BTreeMap<String, Raw> = serde_json::from_str(text).context("Invalid JSON data")?;
    let mut reader = Reader::new(options);
    let mut set = reader.set(raw)?;
    if options.propagate {
        set.propagate();
    }
    reader.finish(set, options)
}

/// The slots a header in YAML states.
fn yaml(text: &str) -> Result<BTreeMap<String, Raw>> {
    let stated = crate::sssom::io::yaml_value(text, crate::emulation::Behaviour::KeyStatedTwiceIsLost).context("Invalid YAML metadata")?;
    let serde_yaml::Value::Mapping(stated) = stated else { bail!("Invalid YAML metadata") };
    let slots = stated.into_iter().map(|(name, value)| Ok((yaml_text(&name)?, crate::sssom::io::yaml_to_json(&value))));
    slots.collect()
}

fn yaml_text(value: &serde_yaml::Value) -> Result<String> {
    value.as_str().map(str::to_string).or_else(|| spelled(&crate::sssom::io::yaml_to_json(value))).context("Invalid YAML metadata")
}

/// The text of a value that is no list and no map.
fn spelled(raw: &Raw) -> Option<String> {
    Some(match raw {
        Raw::String(text) => text.clone(),
        Raw::Bool(value) => value.to_string(),
        Raw::Number(number) if number.is_f64() => crate::java_number::double_to_string(number.as_f64()?),
        Raw::Number(number) => number.to_string(),
        _ => return None,
    })
}

/// The items of a list written as one text, with `|` between them. A release from 1.7 on has an
/// item hold one, behind a `\`, and no item that is empty.
pub fn items_of(text: &str) -> Vec<String> {
    if Behaviour::ListSplitsAtEveryBar.is_reproduced() {
        let mut items: Vec<String> = text.split('|').map(str::to_string).collect();
        while items.last().is_some_and(String::is_empty) {
            items.pop();
        }
        return items;
    }
    let mut items = vec![String::new()];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let last = items.last_mut().expect("there is one from the start");
        match c {
            '\\' => last.push(chars.next_if(|next| matches!(next, '\\' | '|')).unwrap_or('\\')),
            '|' => items.push(String::new()),
            _ => last.push(c),
        }
    }
    items.retain(|item| !item.is_empty());
    items
}

fn mistyped(name: &str) -> anyhow::Error {
    anyhow!("Typing error when parsing '{name}'")
}

/// The day a text names, as it is written.
pub fn day(text: &str) -> Option<String> {
    let day = match text.split_once('T') {
        Some((day, time)) => {
            let part = |at: std::ops::Range<usize>| time.get(at).and_then(|two| two.parse::<u8>().ok());
            if !(part(0..2)? < 24 && time.get(2..3)? == ":" && part(3..5)? < 60) {
                return None;
            }
            day
        }
        None => text,
    };
    let [year, month, date] = day.split('-').collect::<Vec<_>>()[..] else { return None };
    let number = |text: &str, digits: usize| (text.len() == digits).then(|| text.parse::<u32>().ok()).flatten();
    let (year, month, date) = (number(year, 4)?, number(month, 2)?, number(date, 2)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (1..=days).contains(&date).then(|| day.to_string())
}

/// Makes a set of what is stated.
struct Reader {
    prefixes: Prefixes,
    undeclared: BTreeSet<String>,
    extra: Extra,
    assumed: Version,
    definitions: Vec<Definition>,
}

impl Reader {
    fn new(options: &Options) -> Reader {
        let mut prefixes = Prefixes::builtin();
        prefixes.extend(&options.known);
        Reader { prefixes, undeclared: BTreeSet::new(), extra: options.extra, assumed: options.assumed, definitions: Vec::new() }
    }

    fn set(&mut self, mut raw: BTreeMap<String, Raw>) -> Result<Set> {
        in_present_slots(&mut raw)?;
        let version = match raw.remove("sssom_version") {
            None | Some(Raw::Null) => self.assumed,
            Some(Raw::String(version)) => Version::of(&version),
            Some(Raw::Number(version)) if version.is_f64() => Version::of(&version.to_string()),
            Some(_) => return Err(mistyped("sssom_version")),
        };
        let mut set = Set { version, ..Set::default() };
        if let Some(prefixes) = raw.remove("curie_map") {
            let Raw::Object(prefixes) = prefixes else { return Err(mistyped("curie_map")) };
            for (name, namespace) in prefixes {
                set.prefixes.set(&name, namespace.as_str().ok_or_else(|| mistyped("curie_map"))?);
            }
        }
        self.prefixes.extend(&set.prefixes);
        self.define(raw.remove("extension_definitions"))?;
        let mappings = raw.remove("mappings");
        let (slots, extensions) = self.slots(Of::Set, raw, version)?;
        (set.slots, set.extensions) = (slots, extensions);
        match mappings {
            None => {}
            Some(Raw::Array(mappings)) => {
                for mapping in mappings {
                    let Raw::Object(mapping) = mapping else { return Err(mistyped("mappings")) };
                    set.mappings.push(self.mapping(mapping.into_iter().collect(), version)?);
                }
            }
            Some(_) => return Err(mistyped("mappings")),
        }
        set.definitions = self.definitions.clone();
        Ok(set)
    }

    fn mapping(&mut self, mut raw: BTreeMap<String, Raw>, version: Version) -> Result<Mapping> {
        in_present_slots(&mut raw)?;
        let (slots, extensions) = self.slots(Of::Mapping, raw, version)?;
        Ok(Mapping { slots, extensions })
    }

    /// The slots of a set or a mapping, and the extensions: whatever the version of the
    /// standard does not have.
    fn slots(&mut self, of: Of, raw: BTreeMap<String, Raw>, version: Version) -> Result<(super::Slots, Option<Extensions>)> {
        let mut slots = super::Slots::default();
        let mut extensions = Extensions::new();
        // ODK 1.6.0 has a mapping without a value for an extension have none of it, and not no
        // extension at all.
        let mut any = false;
        for (name, raw) in raw {
            match of.slot(&name) {
                Some((at, slot)) if slot.since() <= version => {
                    if raw != Raw::Null {
                        slots.set(at, Some(self.value(slot, &raw, version)?));
                    }
                }
                _ => {
                    if let Some((property, extension)) = self.extension(&name, &raw)? {
                        extensions.insert(property, extension);
                    }
                    any |= Behaviour::SssomJavaOf1_6.is_reproduced() && self.definitions.iter().any(|known| known.slot_name == name);
                }
            }
        }
        Ok((slots, (any || !extensions.is_empty()).then_some(extensions)))
    }

    fn value(&mut self, slot: &Slot, raw: &Raw, version: Version) -> Result<Value> {
        let name = slot.name;
        if slot.list {
            let items = match raw {
                Raw::Array(items) => items.iter().map(|item| spelled(item).ok_or_else(|| mistyped(name))).collect::<Result<Vec<_>>>()?,
                other => items_of(&spelled(other).ok_or_else(|| mistyped(name))?),
            };
            return Ok(Value::List(items.into_iter().map(|item| self.text(slot, item, version)).collect::<Result<_>>()?));
        }
        let text = spelled(raw).ok_or_else(|| mistyped(name))?;
        if let Kind::Number(least, most) = slot.kind {
            let number = crate::java_number::parse_double(&text).ok_or_else(|| mistyped(name))?;
            if number < f64::from(least) || number > f64::from(most) {
                bail!("Out-of-range value for '{name}'");
            }
            return Ok(Value::Number(number));
        }
        Ok(Value::Text(self.text(slot, text, version)?))
    }

    fn text(&mut self, slot: &Slot, text: String, version: Version) -> Result<String> {
        let name = slot.name;
        match slot.kind {
            Kind::Text | Kind::Number(..) => Ok(text),
            Kind::Entity => Ok(self.prefixes.expand(&text, &mut self.undeclared)),
            Kind::Uri if Behaviour::SssomJavaOf1_6.is_reproduced() => Ok(text),
            Kind::Uri => {
                if crate::iri_syntax::check(&text).is_err() {
                    bail!("Invalid URI value for slot '{name}'");
                }
                let scheme = text.split_once(':').map(|(scheme, _)| scheme);
                let is_scheme = |scheme: &str| {
                    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                };
                if version != Version::V1_0 && !scheme.is_some_and(is_scheme) {
                    bail!("Invalid relative URI value for slot '{name}'");
                }
                Ok(text)
            }
            Kind::Date => day(&text).ok_or_else(|| anyhow!("Text '{text}' could not be parsed as a date, for '{name}'")),
            Kind::EntityType => super::entity_type(&text).map(str::to_string).ok_or_else(|| mistyped(name)),
            Kind::Modifier => match text.as_str() {
                "Not" | "https://w3id.org/sssom/NegatedPredicate" => Ok("Not".to_string()),
                _ => Err(mistyped(name)),
            },
            Kind::Cardinality => super::CARDINALITIES.contains(&text.as_str()).then_some(text).ok_or_else(|| mistyped(name)),
        }
    }

    /// Take in the extensions the set defines.
    fn define(&mut self, raw: Option<Raw>) -> Result<()> {
        if self.extra == Extra::None || matches!(raw, None | Some(Raw::Null)) {
            return Ok(());
        }
        let Some(Raw::Array(definitions)) = raw else { return Err(mistyped("extension_definitions")) };
        for definition in definitions {
            let Raw::Object(definition) = definition else { return Err(mistyped("extension_definitions")) };
            let text = |name: &str| definition.get(name).and_then(Raw::as_str);
            let (Some(slot_name), Some(property)) = (text("slot_name"), text("property")) else { continue };
            if !Definition::is_name(slot_name) {
                continue;
            }
            let property = self.prefixes.expand(property, &mut self.undeclared);
            let type_hint = match text("type_hint") {
                Some(hint) => self.prefixes.expand(hint, &mut self.undeclared),
                None => ValueType::Text.iri(),
            };
            self.definitions.retain(|known| known.slot_name != slot_name);
            self.definitions.push(Definition { slot_name: slot_name.to_string(), property, type_hint });
        }
        Ok(())
    }

    /// The property and the value of a slot the standard does not have, where it is taken.
    fn extension(&mut self, name: &str, raw: &Raw) -> Result<Option<(String, Extension)>> {
        if self.extra == Extra::None {
            return Ok(None);
        }
        if !self.definitions.iter().any(|known| known.slot_name == name) {
            if self.extra == Extra::Defined || !Definition::is_name(name) {
                return Ok(None);
            }
            let property = format!("{}{name}", super::UNDEFINED);
            self.definitions.push(Definition { slot_name: name.to_string(), property, type_hint: ValueType::Text.iri() });
        }
        let Some(definition) = self.definitions.iter().find(|known| known.slot_name == name).cloned() else { return Ok(None) };
        if *raw == Raw::Null {
            return Ok(None);
        }
        let text = spelled(raw).ok_or_else(|| mistyped(name))?;
        let kind = definition.kind();
        let text = extension_text(kind, &text, |curie| self.prefixes.expand(curie, &mut self.undeclared)).ok_or_else(|| mistyped(name))?;
        Ok(Some((definition.property, Extension { kind, text })))
    }

    /// The set, once it holds up.
    fn finish(self, set: Set, options: &Options) -> Result<Set> {
        if !self.undeclared.is_empty() {
            let undeclared: Vec<&str> = self.undeclared.iter().map(String::as_str).collect();
            bail!("Some prefixes are undeclared: {}", undeclared.join(", "));
        }
        check(&set, options.checked)?;
        Ok(set)
    }
}

/// The value of an extension of a kind, as it is written, where `text` is one.
pub fn extension_text(kind: ValueType, text: &str, expand: impl FnOnce(&str) -> String) -> Option<String> {
    match kind {
        ValueType::Text | ValueType::Other | ValueType::DateTime => Some(text.to_string()),
        ValueType::Uri => crate::iri_syntax::check(text).is_ok().then(|| text.to_string()),
        ValueType::Integer => crate::java_number::parse_int(text).map(|number| number.to_string()),
        ValueType::Double => crate::java_number::parse_double(text).map(super::write::number),
        ValueType::Boolean => matches!(text, "true" | "false").then(|| text.to_string()),
        ValueType::Date => day(text).filter(|day| day == text),
        ValueType::Identifier => Some(expand(text)),
    }
}

/// Have a slot of an earlier draft of the standard, or of JSON-LD, be the present one.
fn in_present_slots(raw: &mut BTreeMap<String, Raw>) -> Result<()> {
    let text = |raw: &BTreeMap<String, Raw>, name: &str| raw.get(name).filter(|value| **value != Raw::Null).cloned();
    if raw.contains_key("match_type") && !raw.contains_key("mapping_justification") {
        let justification = match text(raw, "match_type") {
            None => Raw::Null,
            Some(kind) => Raw::from(match kind.as_str() {
                Some("Lexical") => "semapv:LexicalMatching",
                Some("Logical") if Behaviour::LogicalMatchingJustification.is_reproduced() => "semapv:LogicalMatching",
                Some("Logical") => "semapv:LogicalReasoning",
                Some("HumanCurated") => "semapv:ManualMappingCuration",
                Some("Complex") => "semapv:CompositeMatching",
                Some("Unspecified") => "semapv:UnspecifiedMatching",
                Some("SemanticSimilarity") => "semapv:SemanticSimilarityThresholdMatching",
                _ => return Err(mistyped("match_type")),
            }),
        };
        raw.remove("match_type");
        raw.insert("mapping_justification".to_string(), justification);
    }
    if raw.contains_key("match_term_type") && !raw.contains_key("subject_type") && !raw.contains_key("object_type") {
        let kind = match text(raw, "match_term_type") {
            None => Raw::Null,
            Some(kind) => Raw::from(match kind.as_str() {
                Some("ConceptMatch") => "skos concept",
                Some("ClassMatch") => "owl class",
                Some("ObjectPropertyMatch") => "owl object property",
                Some("IndividualMatch") => "owl named individual",
                Some("DataPropertyMatch") => "owl data property",
                Some("TermMatch") => "rdfs literal",
                _ => return Err(mistyped("match_term_type")),
            }),
        };
        raw.remove("match_term_type");
        raw.insert("subject_type".to_string(), kind.clone());
        raw.insert("object_type".to_string(), kind);
    }
    raw.remove("@type");
    if let Some(context) = raw.remove("@context") {
        if !raw.contains_key("curie_map") && context != Raw::Null {
            let Raw::Object(context) = context else { return Err(mistyped("@context")) };
            raw.insert("curie_map".to_string(), Raw::Object(context.into_iter().filter(|(_, value)| value.is_string()).collect()));
        }
    }
    for what in ["score", "measure"] {
        if let Some(value) = raw.remove(&format!("semantic_similarity_{what}")) {
            raw.entry(format!("similarity_{what}")).or_insert(value);
        }
    }
    if raw.contains_key("literal") && !raw.contains_key("subject_label") {
        let literal = raw.remove("literal").unwrap_or(Raw::Null);
        raw.insert("subject_label".to_string(), literal);
        raw.insert("subject_type".to_string(), Raw::from("rdfs literal"));
        for what in ["source", "source_version", "preprocessing"] {
            if let Some(value) = raw.remove(&format!("literal_{what}")).filter(|value| *value != Raw::Null) {
                raw.insert(format!("subject_{what}"), value);
            }
        }
        raw.remove("literal_datatype");
    }
    Ok(())
}

/// Check that the set has what a set has to have, and then that each of its mappings does.
fn check(set: &Set, checked: Checked) -> Result<()> {
    if checked == Checked::Nothing {
        return Ok(());
    }
    // ODK 1.6.0 asks of the set only that a prefix has the namespace every set has it for.
    let all = checked == Checked::All && !Behaviour::SssomJavaOf1_6.is_reproduced();
    let of_1_7 = !Behaviour::SssomJavaOf1_6_1.is_reproduced();
    let has = |mapping: &Mapping, slot: &str| match mapping.get(slot) {
        Some(Value::Text(text)) => !text.is_empty(),
        Some(Value::List(items)) => !items.is_empty(),
        Some(Value::Number(_)) => true,
        None => false,
    };
    if checked == Checked::All {
        let mut missing = Vec::new();
        if all && set.text("mapping_set_id").is_none_or(str::is_empty) {
            missing.push("Missing set ID");
        }
        if all && set.text("license").is_none_or(str::is_empty) {
            missing.push("Missing license");
        }
        let builtin = Prefixes::builtin();
        if set.prefixes.iter().any(|(name, namespace)| builtin.get(name).is_some_and(|known| known != namespace)) {
            missing.push("Re-defined builtin prefix in the provided curie map");
        }
        if !missing.is_empty() {
            bail!("Invalid mapping set: {}", missing.join(", "));
        }
    }
    let (mut of_set, mut of_mapping) = (Vec::new(), Vec::new());
    let wrong = |of: &mut Vec<&'static str>, what: &'static str, is: bool| {
        if is && !of.contains(&what) {
            of.push(what);
        }
    };
    let with_ids = set.mappings.first().is_some_and(|first| has(first, "record_id"));
    let mut ids = BTreeSet::new();
    for mapping in &set.mappings {
        if all {
            wrong(&mut of_set, "Records with missing ID", has(mapping, "record_id") != with_ids);
            let id = mapping.text("record_id");
            wrong(&mut of_set, "Records with duplicated ID", id.is_some_and(|id| !ids.insert(id)));
        }
        for (side, what) in [("subject", "Missing subject"), ("object", "Missing object")] {
            let literal = mapping.text(&format!("{side}_type")) == Some("rdfs literal");
            wrong(&mut of_mapping, what, !has(mapping, &format!("{side}_{}", if literal { "label" } else { "id" })));
        }
        wrong(&mut of_mapping, "Missing predicate", !has(mapping, "predicate_id"));
        wrong(&mut of_mapping, "Missing justification", !has(mapping, "mapping_justification"));
        let predicate = mapping.text("predicate_type");
        wrong(&mut of_mapping, "Invalid predicate type", matches!(predicate, Some("rdfs literal" | "composed entity expression")));
        if all && of_1_7 {
            let reviewed = has(mapping, "review_date") || has(mapping, "reviewer_agreement");
            wrong(&mut of_mapping, "Missing reviewer ID or label", reviewed && !has(mapping, "reviewer_id") && !has(mapping, "reviewer_label"));
            let version = if set.version == Version::Unknown { Version::LATEST } else { set.version };
            let justification = mapping.text("mapping_justification");
            let known = |iri| super::justification(iri).is_some_and(|since| since <= version);
            wrong(&mut of_mapping, "Invalid justification", justification.is_some_and(|iri| !known(iri)));
        }
    }
    if !of_set.is_empty() {
        bail!("Invalid mapping set: {}", of_set.join(", "));
    }
    if !of_mapping.is_empty() {
        bail!("Invalid mapping: {}", of_mapping.join(", "));
    }
    Ok(())
}
