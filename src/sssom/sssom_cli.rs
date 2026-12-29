//! `sssom-cli`, which reads mapping sets, applies rules to them and writes one.
//!
//! The sets are merged: their mappings, their prefixes and the lists they state of themselves;
//! what else the header says is the first one's. Then the rules are applied (`-r`, `-R`, `-I`,
//! `-E`, `-A`; see [`rules`](super::typed::rules)), and with one there is, only the mappings
//! that a rule includes are left, or with `--include-all` all that no rule has stopped. Then
//! the set takes what ontologies say of its entities, and is written.
//!
//! An option that is not one of these, or a value it cannot have, is an error.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write as _;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};

use super::release::Release;
use super::typed::format::{Format as Formatted, Names};
use super::typed::read::{self, Checked, Compression, Format};
use super::typed::rules::Rules;
use super::typed::write::{self, Json, Table};
use super::typed::{ExtendedMap, Extension, Extensions, Extra, Kind, Of, Prefixes, Set, Value, ValueType, Version, UNDEFINED};

/// Run the command. Gives its exit code: 2 for a command line it cannot read, 1 for any other
/// failure.
pub fn main(args: &[String]) -> i32 {
    let failed = |code: i32| {
        move |e: anyhow::Error| {
            eprintln!("sssom-cli: {e:#}");
            code
        }
    };
    let given = match Given::read(args) {
        Ok(given) => given,
        Err(e) => return failed(2)(e),
    };
    let run = || {
        let plan = Run::of(&given).map_err(|e| (2, e))?;
        plan.run().map_err(|e| (1, e))
    };
    match run() {
        Ok(()) => 0,
        Err((code, e)) => failed(code)(e),
    }
}

/// What follows the name of an option.
#[derive(Clone, Copy, PartialEq)]
enum Takes {
    Nothing,
    One,
    /// Nothing, and `--no-` ahead of its name turns it off.
    Switch,
}

use Takes::*;

/// The options, by their long names and their letters.
const OPTIONS: &[(&str, Option<char>, Takes)] = &[
    ("input", Some('i'), One),
    ("epm", None, One),
    ("mangle-iris", None, One),
    ("epm-mode", None, One),
    ("no-metadata-merge", None, Nothing),
    ("accept-extra-metadata", None, One),
    ("extensions-from-other", None, Nothing),
    ("propagation", None, Switch),
    ("assume-version", None, One),
    ("lax", None, Nothing),
    ("input-format", None, One),
    ("output", Some('o'), One),
    ("metadata-output", Some('O'), One),
    ("split", None, One),
    ("split-with-predicates", None, Nothing),
    ("split-by", None, One),
    ("force-cardinality", Some('c'), Nothing),
    ("cardinality", Some('C'), One),
    ("output-prefix-map", None, One),
    ("output-metadata", Some('m'), One),
    ("write-extra-metadata", None, One),
    ("extensions-to-other", None, Nothing),
    ("condensation", None, Switch),
    ("output-format", Some('f'), One),
    ("json-output", Some('j'), Nothing),
    ("json-short-iris", None, Nothing),
    ("json-write-ld-context", None, Nothing),
    ("json-sssompy", None, Nothing),
    ("sssompy-json", None, Nothing),
    ("sorting", None, Switch),
    ("no-stdout", None, Nothing),
    ("force-version", None, One),
    ("ruleset", Some('r'), One),
    ("rule", Some('R'), One),
    ("include", Some('I'), One),
    ("exclude", Some('E'), One),
    ("blanket-rule", Some('A'), One),
    ("prefix", None, One),
    ("prefix-map", None, One),
    ("prefix-map-from-input", Some('p'), Nothing),
    ("include-all", Some('a'), Nothing),
    ("update-from-ontology", None, One),
    ("catalog", None, One),
];

/// Those there are from ODK 1.7 on.
const OPTIONS_OF_1_7: &[(&str, Option<char>, Takes)] = &[
    ("input-compression", None, One),
    ("output-compression", None, One),
    ("annotate", None, One),
    ("tsv-always-quote-yaml", None, Nothing),
];

/// The command line: each option with its value, in the order they are given.
struct Given {
    options: Vec<(&'static str, String)>,
    sets: Vec<String>,
}

impl Given {
    fn read(args: &[String]) -> Result<Given> {
        let recent: &[_] = if Release::current() >= Release::V1_7 { OPTIONS_OF_1_7 } else { &[] };
        let known = || OPTIONS.iter().chain(recent);
        let mut given = Given { options: Vec::new(), sets: Vec::new() };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = |name: &str, attached: Option<&str>| match attached {
                Some(attached) => Ok(attached.to_string()),
                None => args.next().cloned().ok_or_else(|| anyhow!("Missing required parameter for option '{name}'")),
            };
            if arg == "--" {
                given.sets.extend(args.cloned());
                break;
            } else if let Some(long) = arg.strip_prefix("--") {
                let (name, attached) = long.split_once('=').map_or((long, None), |(name, value)| (name, Some(value)));
                if let Some(&(name, _, takes)) = known().find(|(known, ..)| *known == name) {
                    let said = match takes {
                        One => value(arg, attached)?,
                        Nothing | Switch => truth(arg, attached)?.to_string(),
                    };
                    given.option(name, said);
                } else if let Some(&(name, ..)) = name.strip_prefix("no-").and_then(|name| known().find(|(known, _, takes)| *known == name && *takes == Switch)) {
                    given.option(name, (!truth(arg, attached)?).to_string());
                } else {
                    bail!("Unknown option: '{arg}'");
                }
            } else if arg.starts_with('-') && arg != "-" {
                let mut letters = arg[1..].chars();
                while let Some(letter) = letters.next() {
                    let Some(&(name, _, takes)) = known().find(|(_, known, _)| *known == Some(letter)) else { bail!("Unknown option: '-{letter}'") };
                    if matches!(takes, Nothing | Switch) {
                        given.option(name, "true".to_string());
                        continue;
                    }
                    let attached = letters.as_str();
                    let attached = attached.strip_prefix('=').unwrap_or(attached);
                    given.option(name, value(arg, (!letters.as_str().is_empty()).then_some(attached))?);
                    break;
                }
            } else {
                given.sets.push(arg.clone());
            }
        }
        Ok(given)
    }

    fn option(&mut self, name: &'static str, value: String) {
        // `--input` names a set as an operand does.
        if name == "input" {
            self.sets.push(value);
        } else {
            self.options.push((name, value));
        }
    }

    /// The value of an option that has one, the last where it is given several times.
    fn one(&self, name: &str) -> Option<&str> {
        self.options.iter().rfind(|(given, _)| *given == name).map(|(_, value)| value.as_str())
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.options.iter().filter(move |(given, _)| *given == name).map(|(_, value)| value.as_str())
    }

    fn is(&self, name: &str) -> bool {
        self.one(name) == Some("true")
    }

    /// The value of an option that has one of a few.
    fn choice<T: Copy>(&self, name: &str, choices: &[(&str, T)]) -> Result<Option<T>> {
        let Some(value) = self.one(name) else { return Ok(None) };
        let chosen = choices.iter().find(|(choice, _)| choice.eq_ignore_ascii_case(value)).map(|(_, chosen)| *chosen);
        let known = || choices.iter().map(|(choice, _)| *choice).collect::<Vec<_>>().join(", ");
        chosen.map(Some).ok_or_else(|| anyhow!("Invalid value for option '--{name}': '{value}' is none of {}", known()))
    }
}

fn truth(option: &str, attached: Option<&str>) -> Result<bool> {
    match attached {
        None => Ok(true),
        Some(value) if value.eq_ignore_ascii_case("true") => Ok(true),
        Some(value) if value.eq_ignore_ascii_case("false") => Ok(false),
        Some(value) => bail!("Invalid value for option '{option}': '{value}' is not a boolean"),
    }
}

/// What is done with the cardinality of a mapping.
#[derive(Clone, Copy, PartialEq)]
enum Cardinalities {
    Remove,
    Keep,
    Force,
}

/// Which prefixes a set is written with.
#[derive(Clone, Copy, PartialEq)]
enum PrefixesOf {
    Input,
    Rules,
    Both,
}

/// When an extended prefix map is used.
#[derive(Clone, Copy, PartialEq)]
enum Used {
    /// While the sets are read.
    Before,
    /// Once they are, on their IRIs.
    After,
    Both,
}

/// What is taken from an ontology for the entities of one side of a mapping, or of both.
struct Update {
    ontology: String,
    sides: Vec<&'static str>,
    label: bool,
    source: bool,
    kind: bool,
    /// Whether a mapping of an entity the ontology does not have, or has retired, is dropped.
    existence: bool,
}

impl Update {
    fn of(given: &str) -> Update {
        let (ontology, flags) = given.split_once(':').map_or((given, None), |(ontology, flags)| (ontology, Some(flags)));
        let flags: Vec<&str> = flags.map(|flags| flags.split(',').collect()).unwrap_or_default();
        let has = |flag: &str| flags.contains(&flag);
        // Which side it is says nothing of what is taken.
        let kind = has("type") && Release::current() >= Release::V1_7;
        let said = has("label") || has("source") || has("existence") || kind;
        let sides = match (has("subject"), has("object")) {
            (true, false) => vec!["subject"],
            (false, true) => vec!["object"],
            _ => vec!["subject", "object"],
        };
        Update {
            ontology: ontology.to_string(),
            sides,
            label: !said || has("label"),
            source: !said || has("source"),
            kind,
            existence: has("existence"),
        }
    }

    fn apply(&self, set: &mut Set, catalog: Option<&Path>) -> Result<()> {
        use horned_owl::model::{AnnotationSubject, AnnotationValue, Component};
        let path = Path::new(&self.ontology);
        let mut model = crate::cmd::load_before_imports(catalog, Some(path), || crate::io::load(path))
            .with_context(|| format!("cannot read ontology {}", self.ontology))?;
        let iri = model.ont.iter().find_map(|ac| match &ac.component {
            Component::OntologyID(id) => id.iri.as_ref().map(|iri| iri.as_ref().to_string()),
            _ => None,
        });
        // What an ontology says of a term it may say in what it imports.
        crate::cmd::resolve_imports_auto(&mut model, catalog, Some(path))
            .with_context(|| format!("cannot read ontology {}", self.ontology))?;
        let mut kinds: HashMap<String, u8> = HashMap::new();
        // A label without a language stands ahead of one that has one.
        let mut labels: HashMap<String, (bool, String)> = HashMap::new();
        let mut retired: BTreeSet<String> = BTreeSet::new();
        for ac in model.ont.iter() {
            for (kind, entity) in crate::sig::typed_signature(&ac.component) {
                *kinds.entry(entity).or_default() |= kind;
            }
            let Component::AnnotationAssertion(assertion) = &ac.component else { continue };
            let AnnotationSubject::IRI(entity) = &assertion.subject else { continue };
            match assertion.ann.ap.0.as_ref() {
                "http://www.w3.org/2000/01/rdf-schema#label" => {
                    let AnnotationValue::Literal(label) = &assertion.ann.av else { continue };
                    let plain = !matches!(label, horned_owl::model::Literal::Language { .. });
                    if plain || labels.get(entity.as_ref()).is_none_or(|(plain, _)| !plain) {
                        labels.insert(entity.as_ref().to_string(), (plain, label.literal().to_string()));
                    }
                }
                crate::model::OWL_DEPRECATED if crate::model::asserts_deprecated(&assertion.ann.av) => {
                    retired.insert(entity.as_ref().to_string());
                }
                _ => {}
            }
        }
        set.mappings.retain_mut(|mapping| {
            let mut keep = true;
            for side in &self.sides {
                let entity = mapping.text(&format!("{side}_id")).unwrap_or("").to_string();
                let Some(&kind) = kinds.get(&entity) else {
                    keep &= !self.existence;
                    continue;
                };
                keep &= !(self.existence && retired.contains(&entity));
                if let Some((_, label)) = labels.get(&entity).filter(|_| self.label) {
                    mapping.set_text(&format!("{side}_label"), label);
                }
                if let Some(iri) = iri.as_ref().filter(|_| self.source) {
                    mapping.set_text(&format!("{side}_source"), iri);
                }
                if self.kind {
                    use crate::sig::kind::*;
                    let kinds = [
                        (CLASS, "owl class"),
                        (OBJECT_PROPERTY, "owl object property"),
                        (ANNOTATION_PROPERTY, "owl annotation property"),
                        (DATA_PROPERTY, "owl data property"),
                        (NAMED_INDIVIDUAL, "owl named individual"),
                    ];
                    if let Some((_, name)) = kinds.into_iter().find(|(is, _)| kind & is != 0) {
                        mapping.set_text(&format!("{side}_type"), name);
                    }
                }
            }
            keep
        });
        Ok(())
    }
}

/// What a command line asks for.
struct Run<'a> {
    given: &'a Given,
    read: read::Options,
    write: write::Options,
    /// How a set is written, where the command line or the name of the output says so.
    format: Option<Format>,
    compression: Option<Compression>,
    cardinalities: Cardinalities,
    prefixes_of: PrefixesOf,
    map: Option<(&'a str, Used)>,
    /// The prefixes given for the rules.
    prefixes: Prefixes,
    updates: Vec<Update>,
    annotations: Vec<(u8, Option<&'a str>, bool)>,
}

const VERSIONS: [(&str, Version); 3] = [("1.0", Version::V1_0), ("1.1", Version::V1_1), ("latest", Version::LATEST)];
const EXTRA: [(&str, Extra); 3] = [("NONE", Extra::None), ("DEFINED", Extra::Defined), ("UNDEFINED", Extra::Undefined)];
const COMPRESSIONS: [(&str, Compression); 2] = [("NONE", Compression::None), ("GZIP", Compression::Gzip)];

impl<'a> Run<'a> {
    fn of(given: &'a Given) -> Result<Run<'a>> {
        let format = |option: &str| -> Result<Option<Format>> {
            let Some(name) = given.one(option) else { return Ok(None) };
            Format::named(name).map(Some).ok_or_else(|| anyhow!("Invalid value for option '--{option}': Unknown serialisation format: {name}"))
        };
        let mut read = read::Options {
            format: format("input-format")?,
            compression: given.choice("input-compression", &COMPRESSIONS)?,
            extra: given.choice("accept-extra-metadata", &EXTRA)?.unwrap_or(Extra::None),
            propagate: given.one("propagation") != Some("false"),
            assumed: given.choice("assume-version", &VERSIONS)?.unwrap_or(Version::V1_0),
            checked: if given.is("lax") { Checked::Mappings } else { Checked::All },
            ..read::Options::default()
        };
        if matches!(read.format, Some(Format::Csvw | Format::Ofn)) {
            bail!("Invalid value for option '--input-format': Unsupported input serialisation format");
        }
        let sssompy = given.is("json-sssompy") || given.is("sssompy-json");
        let wanted = if sssompy || given.is("json-output") { Some(Format::Json) } else { format("output-format")? };
        let write = write::Options {
            version: given.choice("force-version", &VERSIONS)?.unwrap_or(Version::LATEST),
            extra: given.choice("write-extra-metadata", &EXTRA)?.unwrap_or(Extra::Defined),
            condense: given.one("condensation") != Some("false"),
            sort: given.one("sorting") != Some("false"),
        };
        let used = given.choice("epm-mode", &[("PRE", Used::Before), ("POST", Used::After), ("BOTH", Used::Both)])?.unwrap_or(Used::Both);
        let map = match (given.one("mangle-iris"), given.one("epm")) {
            (Some(map), _) => Some((map, Used::After)),
            (None, map) => map.map(|map| (map, used)),
        };
        if let Some((map, Used::Before | Used::Both)) = map {
            read.known = extended_map(map)?.every_name;
        }
        let cardinalities = [("REMOVE", Cardinalities::Remove), ("KEEP", Cardinalities::Keep), ("FORCE", Cardinalities::Force)];
        let cardinalities = given.choice("cardinality", &cardinalities)?;
        let forced = given.is("force-cardinality").then_some(Cardinalities::Force);
        let prefixes_of = [("INPUT", PrefixesOf::Input), ("SSSOMT", PrefixesOf::Rules), ("BOTH", PrefixesOf::Both)];
        let prefixes = given.all("prefix").map(|prefix| {
            let (name, namespace) = prefix.split_once('=').ok_or_else(|| anyhow!("Value for option '--prefix' should be in KEY=VALUE format but was {prefix}"))?;
            Ok((name.to_string(), namespace.to_string()))
        });
        let annotations = given.all("annotate").map(|annotation| {
            let (slot, value) = annotation.split_once('=').ok_or_else(|| anyhow!("Missing separator in '{annotation}'"))?;
            let (slot, append) = slot.strip_suffix('+').map_or((slot, false), |slot| (slot, true));
            if append && value.is_empty() {
                bail!("Invalid append flag (+) with empty value");
            }
            let (at, _) = Of::Set.slot(slot).ok_or_else(|| anyhow!("Invalid slot name '{slot}'"))?;
            Ok((at, (!value.is_empty()).then_some(value), append))
        });
        Ok(Run {
            given,
            read,
            write,
            format: wanted,
            compression: given.choice("output-compression", &COMPRESSIONS)?,
            cardinalities: cardinalities.or(forced).unwrap_or(Cardinalities::Remove),
            prefixes_of: given.choice("output-prefix-map", &prefixes_of)?.unwrap_or(PrefixesOf::Both),
            map,
            prefixes: prefixes.collect::<Result<_>>()?,
            updates: given.all("update-from-ontology").map(Update::of).collect(),
            annotations: annotations.collect::<Result<_>>()?,
        })
    }

    fn run(mut self) -> Result<()> {
        let mut set = self.sets()?;
        self.transform(&mut set)?;
        self.finish(&mut set)?;
        self.write(set)
    }

    /// The sets, as one.
    fn sets(&self) -> Result<Set> {
        let standard_input = ["-".to_string()];
        let files = if self.given.sets.is_empty() { &standard_input[..] } else { &self.given.sets };
        let lists = !self.given.is("no-metadata-merge");
        let mut all: Option<Set> = None;
        for file in files {
            let (rows, header) = file.split_once(':').map_or((file.as_str(), None), |(rows, header)| (rows, Some(header)));
            let set = read::file(rows, header, &self.read)?;
            match &mut all {
                None => all = Some(set),
                Some(all) => all.merge(set, lists),
            }
        }
        let mut set = all.unwrap_or_default();
        if let Some((map, Used::After | Used::Both)) = self.map {
            set.canonicalise(&extended_map(map)?);
        }
        if let Some(header) = self.given.one("output-metadata") {
            let mut stated = read::header(header, &read::Options::default())?;
            stated.merge(set, lists);
            set = stated;
        }
        if self.given.is("extensions-from-other") {
            extensions_from_other(&mut set);
        }
        Ok(set)
    }

    fn transform(&mut self, set: &mut Set) -> Result<()> {
        // A prefix of the command line stands ahead of one of a file, and that ahead of one of
        // the sets.
        let mut prefixes = if self.given.is("prefix-map-from-input") { set.prefixes.clone() } else { Prefixes::default() };
        if let Some(header) = self.given.one("prefix-map") {
            prefixes.extend(&read::header(header, &read::Options { checked: Checked::Nothing, ..read::Options::default() })?.prefixes);
        }
        prefixes.extend(&self.prefixes);
        self.prefixes = prefixes;
        let mut rules = Rules::new(&self.prefixes);
        let invalid = "Invalid SSSOM/T ruleset";
        let mut any = false;
        if let Some(file) = self.given.one("ruleset") {
            let text = std::fs::read_to_string(file).with_context(|| format!("Cannot read ruleset from file {file}"))?;
            rules.read(&text).context(invalid)?;
            any = true;
        }
        for (option, value) in &self.given.options {
            let rule = match *option {
                "rule" => value.clone(),
                "include" => format!("{value} -> include()"),
                "exclude" => format!("{value} -> stop()"),
                "blanket-rule" => format!("predicate==* -> {value}"),
                _ => continue,
            };
            let ends = if rule.trim_end().ends_with([';', '}']) { "\n" } else { ";\n" };
            rules.read(&(rule + ends)).context(invalid)?;
            any = true;
        }
        if any {
            self.prefixes.extend(rules.prefixes());
        }
        if !rules.is_empty() {
            set.mappings = rules.apply(std::mem::take(&mut set.mappings), self.given.is("include-all"))?;
        }
        Ok(())
    }

    fn finish(&self, set: &mut Set) -> Result<()> {
        match self.cardinalities {
            Cardinalities::Keep => {}
            Cardinalities::Remove => {
                for mapping in &mut set.mappings {
                    mapping.set("mapping_cardinality", None);
                    mapping.set("cardinality_scope", None);
                }
            }
            Cardinalities::Force => {
                let all: Vec<usize> = (0..set.mappings.len()).collect();
                Set::fill_cardinality(&mut set.mappings, &all, &[]);
            }
        }
        let catalog = self.given.one("catalog").map(Path::new);
        if let Some(missing) = catalog.filter(|catalog| !catalog.exists()) {
            bail!("Specified catalog {} not found", missing.display());
        }
        let catalog = catalog.or_else(|| Some(Path::new("catalog-v001.xml")).filter(|catalog| catalog.exists()));
        for update in &self.updates {
            update.apply(set, catalog)?;
        }
        for &(at, value, append) in &self.annotations {
            let slot = Of::Set.at(at);
            let wrong = || anyhow!("Invalid value for {}: {}", slot.name, value.unwrap_or_default());
            let stated = match (value, slot.kind) {
                (None, _) => None,
                (Some(value), _) if slot.list => {
                    let mut items = match set.slots.get(at) {
                        Some(Value::List(items)) if append => items.clone(),
                        _ => Vec::new(),
                    };
                    items.push(value.to_string());
                    Some(Value::List(items))
                }
                (Some(value), Kind::Number(..)) => Some(Value::Number(value.parse().map_err(|_| wrong())?)),
                (Some(value), Kind::EntityType) => Some(Value::Text(super::typed::entity_type(value).ok_or_else(wrong)?.to_string())),
                (Some(value), Kind::Date) => Some(Value::Text(read::day(value).ok_or_else(wrong)?)),
                (Some(value), _) => Some(Value::Text(value.to_string())),
            };
            set.slots.set(at, stated);
        }
        Ok(())
    }

    fn write(&self, mut set: Set) -> Result<()> {
        match self.prefixes_of {
            PrefixesOf::Input => {}
            PrefixesOf::Rules => set.prefixes = self.prefixes.clone(),
            PrefixesOf::Both => set.prefixes.extend(&self.prefixes),
        }
        if self.given.is("extensions-to-other") {
            extensions_to_other(&mut set);
        }
        if let Some(directory) = self.given.one("split") {
            return self.write_split(set, directory);
        }
        let output = self.given.one("output").unwrap_or("-");
        if output == "-" && self.given.is("no-stdout") {
            return Ok(());
        }
        let format = self.format.or_else(|| Format::of_file(output)).unwrap_or(Format::Tsv);
        self.write_as(set, format, output, self.given.one("metadata-output"))
    }

    /// Write a set for each text a format makes of the mappings, named by it.
    fn write_split(&self, set: Set, directory: &str) -> Result<()> {
        let by = self.given.one("split-by").unwrap_or(if self.given.is("split-with-predicates") {
            "%{subject_id|prefix}-%{predicate_id|short|replace(':', '_')}-%{object_id|prefix}"
        } else {
            "%{subject_id|prefix}-to-%{object_id|prefix}"
        });
        let mut prefixes = Prefixes::builtin();
        prefixes.extend(&set.prefixes);
        let by = Formatted::parse(by, &Names::new(prefixes))?;
        std::fs::create_dir_all(directory).with_context(|| format!("cannot create directory {directory}"))?;
        let mut parts: BTreeMap<String, Vec<_>> = BTreeMap::new();
        let mut set = set;
        for mapping in std::mem::take(&mut set.mappings) {
            parts.entry(by.of(&mapping)).or_default().push(mapping);
        }
        let format = self.format.unwrap_or(Format::Tsv);
        for (name, mappings) in parts {
            let file = Path::new(directory).join(format!("{name}{}", format.extension()));
            self.write_as(Set { mappings, ..set.clone() }, format, &file.to_string_lossy(), None)?;
        }
        Ok(())
    }

    fn write_as(&self, set: Set, format: Format, output: &str, header: Option<&str>) -> Result<()> {
        let write_to = |output: &str, text: &str| -> Result<()> {
            let mut bytes = text.as_bytes().to_vec();
            if self.compression.unwrap_or(Compression::of_file(output)) == Compression::Gzip {
                let mut compressed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                compressed.write_all(&bytes)?;
                bytes = compressed.finish()?;
            }
            let written = if output == "-" { std::io::stdout().write_all(&bytes) } else { std::fs::write(output, &bytes) };
            written.with_context(|| format!("cannot write to file {output}"))
        };
        match format {
            Format::Json => {
                let sssompy = self.given.is("json-sssompy") || self.given.is("sssompy-json");
                let json = Json {
                    shorten: sssompy || self.given.is("json-short-iris"),
                    context: sssompy || self.given.is("json-write-ld-context"),
                };
                write_to(output, &write::json(set, &self.write, json))
            }
            Format::Tsv | Format::Csv => {
                let table = Table { commas: format == Format::Csv, quote_all: self.given.is("tsv-always-quote-yaml") };
                match header {
                    Some(header) => {
                        let (stated, rows) = write::header_and_rows(set, &self.write, table);
                        write_to(header, &stated)?;
                        write_to(output, &rows)
                    }
                    None => write_to(output, &write::table(set, &self.write, table)),
                }
            }
            Format::Turtle => bail!("cannot write to file {output}: a set in RDF is not one owlmake writes here"),
            Format::Csvw => bail!("cannot write to file {output}: a table described in JSON-LD is not one owlmake writes here"),
            Format::Ofn => bail!("cannot write to file {output}: a set in OWL is not one owlmake writes here"),
        }
    }
}

/// The extended prefix map in a file, or the one `obo` names.
fn extended_map(name: &str) -> Result<ExtendedMap> {
    let read = || match name {
        "obo" => ExtendedMap::read(ExtendedMap::obo()),
        file => ExtendedMap::read(&std::fs::read_to_string(file)?),
    };
    read().with_context(|| format!("Cannot read extended prefix map: {name}"))
}

/// Have the `name=value` items of `other` be extensions, of the set and of each mapping.
fn extensions_from_other(set: &mut Set) {
    let mut prefixes = Prefixes::builtin();
    prefixes.extend(&set.prefixes);
    let mut definitions = std::mem::take(&mut set.definitions);
    let mut extensions = |other: &str, into: &mut Option<Extensions>| {
        for (name, value) in other.split('|').filter_map(|item| item.split_once('=')) {
            if !definitions.iter().any(|definition| definition.slot_name == name) {
                if !super::typed::Definition::is_name(name) {
                    continue;
                }
                let property = format!("{UNDEFINED}{name}");
                definitions.push(super::typed::Definition { slot_name: name.to_string(), property, type_hint: ValueType::Text.iri() });
            }
            let Some(definition) = definitions.iter().find(|definition| definition.slot_name == name) else { continue };
            let kind = definition.kind();
            if let Some(text) = read::extension_text(kind, value, |curie| prefixes.expand(curie, &mut BTreeSet::new())) {
                into.get_or_insert_default().insert(definition.property.clone(), Extension { kind, text });
            }
        }
    };
    if let Some(other) = set.text("other").map(str::to_string) {
        extensions(&other, &mut set.extensions);
        set.slots.set(Of::Set.slot("other").map_or(0, |(at, _)| at), None);
    }
    for mapping in &mut set.mappings {
        if let Some(other) = mapping.text("other").map(str::to_string) {
            extensions(&other, &mut mapping.extensions);
            mapping.set("other", None);
        }
    }
    set.definitions = definitions;
}

/// Have `other` say the extensions, as `name=value` items, of the set and of each mapping.
fn extensions_to_other(set: &mut Set) {
    let mut prefixes = Prefixes::builtin();
    prefixes.extend(&set.prefixes);
    let shortened = super::typed::Namespaces::of(&prefixes);
    let definitions = set.definitions.clone();
    let other = |extensions: &Option<Extensions>| {
        let mut items: Vec<String> = extensions
            .iter()
            .flatten()
            .filter_map(|(property, extension)| {
                let definition = definitions.iter().find(|definition| definition.property == *property)?;
                let text = if extension.kind == ValueType::Identifier { shortened.shorten(&extension.text) } else { extension.text.clone() };
                Some(format!("{}={text}", definition.slot_name))
            })
            .collect();
        items.sort_by_key(|item| (item.to_lowercase(), item.clone()));
        (!items.is_empty()).then(|| items.join("|"))
    };
    if let Some(text) = other(&set.extensions) {
        set.set_text("other", &text);
    }
    for mapping in &mut set.mappings {
        if let Some(text) = other(&mapping.extensions) {
            mapping.set_text("other", &text);
        }
    }
}
