//! A mapping set by what its slots are: a slot has a kind, an entity is an IRI, a number a
//! number and a list a list.
//!
//! `sssom transform` and the `sssom:` commands work on this form. Reading a set ([`read`])
//! checks each value against the kind of its slot and expands every CURIE; writing one
//! ([`write`]) shortens the IRIs again, with the prefixes the set then has. What happens in
//! between compares IRIs, so two sets that shorten one namespace differently hold the same
//! entities.

pub mod format;
mod hash;
pub mod read;
pub mod rules;
pub mod write;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

use crate::emulation::Behaviour;

/// A version of the SSSOM standard, as a set states it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    V1_0,
    V1_1,
    /// One this is not written for. It is read as the latest.
    Unknown,
}

impl Version {
    pub const LATEST: Version = Version::V1_1;

    pub fn of(text: &str) -> Version {
        match text {
            "1.0" | "https://w3id.org/sssom/version1.0" => Version::V1_0,
            "1.1" | "https://w3id.org/sssom/version1.1" => Version::V1_1,
            _ => Version::Unknown,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Version::V1_0 => "1.0",
            Version::V1_1 => "1.1",
            Version::Unknown => "0.0",
        }
    }
}

/// What a slot holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// An IRI, given and written as a CURIE.
    Entity,
    /// A URI, which is never shortened.
    Uri,
    Date,
    /// A number between two others.
    Number(i8, i8),
    EntityType,
    Modifier,
    Cardinality,
}

/// A slot of a mapping, or of a set.
#[derive(Debug)]
pub struct Slot {
    pub name: &'static str,
    pub kind: Kind,
    pub list: bool,
    since: Version,
    /// Whether ODK 1.6.0 takes it for a slot of the first version all the same.
    of_1_0_to_1_6: bool,
    /// Whether a set states it for all of its mappings.
    pub propagated: bool,
    /// The releases that do not have it yet.
    unknown_to: Option<Behaviour>,
}

const fn slot(name: &'static str, kind: Kind) -> Slot {
    Slot { name, kind, list: false, since: Version::V1_0, of_1_0_to_1_6: false, propagated: false, unknown_to: None }
}

impl Slot {
    const fn list(mut self) -> Slot {
        self.list = true;
        self
    }
    const fn of_1_1(mut self) -> Slot {
        self.since = Version::V1_1;
        self
    }
    const fn of_1_0_to_1_6(mut self) -> Slot {
        self.of_1_0_to_1_6 = true;
        self
    }
    const fn propagated(mut self) -> Slot {
        self.propagated = true;
        self
    }
    const fn unknown_to(mut self, releases: Behaviour) -> Slot {
        self.unknown_to = Some(releases);
        self
    }

    /// Whether the release this writes as has the slot.
    fn is_known(&self) -> bool {
        !self.unknown_to.is_some_and(Behaviour::is_reproduced)
    }

    /// The version of the standard that has the slot first.
    pub fn since(&self) -> Version {
        if self.of_1_0_to_1_6 && Behaviour::SssomJavaOf1_6.is_reproduced() {
            Version::V1_0
        } else {
            self.since
        }
    }
}

use Kind::*;

/// The slots of a mapping, in the order its columns are written.
static MAPPING_SLOTS: [Slot; 51] = [
    slot("record_id", Entity).of_1_1().unknown_to(Behaviour::SssomJavaOf1_6),
    slot("subject_id", Entity),
    slot("subject_label", Text),
    slot("subject_category", Text),
    slot("predicate_id", Entity),
    slot("predicate_label", Text),
    slot("predicate_modifier", Modifier),
    slot("object_id", Entity),
    slot("object_label", Text),
    slot("object_category", Text),
    slot("mapping_justification", Entity),
    slot("author_id", Entity).list(),
    slot("author_label", Text).list(),
    slot("reviewer_id", Entity).list(),
    slot("reviewer_label", Text).list(),
    slot("creator_id", Entity).list(),
    slot("creator_label", Text).list(),
    slot("license", Uri),
    slot("subject_type", EntityType),
    slot("subject_source", Entity),
    slot("subject_source_version", Text),
    slot("object_type", EntityType),
    slot("object_source", Entity),
    slot("object_source_version", Text),
    slot("predicate_type", EntityType).of_1_1(),
    slot("mapping_provider", Uri),
    slot("mapping_source", Entity),
    slot("mapping_cardinality", Cardinality),
    slot("cardinality_scope", Text).list().of_1_1().unknown_to(Behaviour::SssomJavaOf1_6),
    slot("mapping_tool", Text),
    slot("mapping_tool_id", Entity).of_1_1().unknown_to(Behaviour::SssomJavaOf1_6),
    slot("mapping_tool_version", Text),
    slot("mapping_date", Date),
    slot("publication_date", Date),
    slot("review_date", Date).of_1_1().unknown_to(Behaviour::SssomJavaOf1_6_1),
    slot("confidence", Number(0, 1)),
    slot("reviewer_agreement", Number(-1, 1)).of_1_1().unknown_to(Behaviour::SssomJavaOf1_6_1),
    slot("curation_rule", Entity).list(),
    slot("curation_rule_text", Text).list(),
    slot("subject_match_field", Entity).list(),
    slot("object_match_field", Entity).list(),
    slot("match_string", Text).list(),
    slot("subject_preprocessing", Entity).list(),
    slot("object_preprocessing", Entity).list(),
    slot("similarity_score", Number(0, 1)),
    slot("similarity_measure", Text),
    slot("see_also", Uri).list(),
    slot("issue_tracker_item", Entity),
    slot("derived_from", Entity).list().of_1_1().unknown_to(Behaviour::SssomJavaOf1_6_1),
    slot("other", Text),
    slot("comment", Text),
];

/// The slots of a set, in the order its header has them, behind its version and its prefixes
/// and ahead of its extensions.
static SET_SLOTS: [Slot; 35] = [
    slot("mapping_set_id", Uri),
    slot("mapping_set_version", Text),
    slot("mapping_set_source", Uri).list(),
    slot("mapping_set_title", Text),
    slot("mapping_set_description", Text),
    slot("mapping_set_confidence", Number(0, 1)).of_1_1().unknown_to(Behaviour::SssomJavaOf1_6),
    slot("creator_id", Entity).list(),
    slot("creator_label", Text).list(),
    slot("license", Uri),
    slot("subject_type", EntityType).propagated(),
    slot("subject_source", Entity).propagated(),
    slot("subject_source_version", Text).propagated(),
    slot("object_type", EntityType).propagated(),
    slot("object_source", Entity).propagated(),
    slot("object_source_version", Text).propagated(),
    slot("predicate_type", EntityType).propagated().of_1_1(),
    slot("mapping_provider", Uri).propagated(),
    slot("cardinality_scope", Text).list().propagated().of_1_1().unknown_to(Behaviour::SssomJavaOf1_6),
    slot("mapping_tool", Text).propagated(),
    slot("mapping_tool_id", Entity).propagated().of_1_1().unknown_to(Behaviour::SssomJavaOf1_6),
    slot("mapping_tool_version", Text).propagated(),
    slot("mapping_date", Date).propagated(),
    slot("publication_date", Date),
    slot("subject_match_field", Entity).list().propagated(),
    slot("object_match_field", Entity).list().propagated(),
    slot("subject_preprocessing", Entity).list().propagated(),
    slot("object_preprocessing", Entity).list().propagated(),
    slot("similarity_measure", Text).propagated().of_1_1().of_1_0_to_1_6(),
    slot("curation_rule", Entity).list().propagated().of_1_1().unknown_to(Behaviour::SssomJavaOf1_6),
    slot("curation_rule_text", Text).list().propagated().of_1_1().unknown_to(Behaviour::SssomJavaOf1_6),
    slot("see_also", Uri).list(),
    slot("issue_tracker", Uri),
    slot("other", Text),
    slot("comment", Text),
    // A place no name finds, so that a slot's number fits both tables.
    slot("", Text),
];

/// Which of the two tables a slot is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Set,
    Mapping,
}

impl Of {
    /// Its slots, with their numbers, that the release this writes as has.
    pub fn slots(self) -> impl Iterator<Item = (u8, &'static Slot)> {
        let table: &'static [Slot] = match self {
            Of::Set => &SET_SLOTS[..SET_SLOTS.len() - 1],
            Of::Mapping => &MAPPING_SLOTS,
        };
        (0u8..).zip(table).filter(|(_, slot)| slot.is_known())
    }

    /// The slot of a name.
    pub fn slot(self, name: &str) -> Option<(u8, &'static Slot)> {
        type Names = HashMap<&'static str, u8>;
        static NAMES: LazyLock<[Names; 2]> = LazyLock::new(|| {
            let names = |table: &'static [Slot]| table.iter().zip(0u8..).map(|(slot, at)| (slot.name, at)).collect();
            [names(&SET_SLOTS[..SET_SLOTS.len() - 1]), names(&MAPPING_SLOTS)]
        });
        let at = *NAMES[(self == Of::Mapping) as usize].get(name)?;
        let slot = self.at(at);
        slot.is_known().then_some((at, slot))
    }

    /// The slot of a number.
    pub fn at(self, at: u8) -> &'static Slot {
        match self {
            Of::Set => &SET_SLOTS[at as usize],
            Of::Mapping => &MAPPING_SLOTS[at as usize],
        }
    }
}

/// What a slot holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    List(Vec<String>),
}

impl Value {
    /// The text of a value that is one.
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The value as a text a mapping is ordered by, and a formatted text has.
    pub fn spelled(&self) -> String {
        match self {
            Value::Text(text) => text.clone(),
            Value::Number(number) => crate::java_number::double_to_string(*number),
            Value::List(items) => format!("[{}]", items.join(", ")),
        }
    }
}

/// The slots of one mapping, or of a set, that have a value, by their numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slots(Vec<(u8, Value)>);

impl Slots {
    pub fn get(&self, at: u8) -> Option<&Value> {
        self.0.binary_search_by_key(&at, |(n, _)| *n).ok().map(|i| &self.0[i].1)
    }

    pub fn get_mut(&mut self, at: u8) -> Option<&mut Value> {
        self.0.binary_search_by_key(&at, |(n, _)| *n).ok().map(|i| &mut self.0[i].1)
    }

    pub fn set(&mut self, at: u8, value: Option<Value>) {
        match (self.0.binary_search_by_key(&at, |(n, _)| *n), value) {
            (Ok(i), Some(value)) => self.0[i].1 = value,
            (Ok(i), None) => {
                self.0.remove(i);
            }
            (Err(i), Some(value)) => self.0.insert(i, (at, value)),
            (Err(_), None) => {}
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (u8, &Value)> {
        self.0.iter().map(|(at, value)| (*at, value))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (u8, &mut Value)> {
        self.0.iter_mut().map(|(at, value)| (*at, value))
    }
}

/// The kind of an extension's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ValueType {
    Text,
    Integer,
    Double,
    Boolean,
    Date,
    DateTime,
    Identifier,
    Uri,
    Other,
}

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

impl ValueType {
    pub fn of(iri: &str) -> ValueType {
        if matches!(iri, "https://w3id.org/linkml/Uriorcurie" | "https://w3id.org/linkml/uriOrCurie") {
            return ValueType::Identifier;
        }
        match iri.strip_prefix(XSD) {
            Some("string" | "normalizedString" | "token") => ValueType::Text,
            Some("integer" | "int" | "long" | "short" | "byte") => ValueType::Integer,
            Some("double" | "float") => ValueType::Double,
            Some("boolean") => ValueType::Boolean,
            Some("date") => ValueType::Date,
            Some("datetime") => ValueType::DateTime,
            Some("dateTime") if !Behaviour::DatetimeOfNoDatatype.is_reproduced() => ValueType::DateTime,
            Some("anyURI") => ValueType::Uri,
            _ => ValueType::Other,
        }
    }

    /// The IRI of the kind. A value of no kind of its own is written as a text.
    pub fn iri(self) -> String {
        let name = match self {
            ValueType::Identifier => return "https://w3id.org/linkml/Uriorcurie".to_string(),
            ValueType::Text | ValueType::Other => "string",
            ValueType::Integer => "integer",
            ValueType::Double => "double",
            ValueType::Boolean => "boolean",
            ValueType::Date => "date",
            ValueType::DateTime if Behaviour::DatetimeOfNoDatatype.is_reproduced() => "datetime",
            ValueType::DateTime => "dateTime",
            ValueType::Uri => "anyURI",
        };
        format!("{XSD}{name}")
    }
}

/// The value of an extension, a slot the standard does not have.
#[derive(Clone, Debug, PartialEq)]
pub struct Extension {
    pub kind: ValueType,
    /// The value as it is written; the IRI of an identifier.
    pub text: String,
}

/// Extensions by their properties.
pub type Extensions = BTreeMap<String, Extension>;

/// What a set says of an extension: the name of its slot, its property and what it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    pub slot_name: String,
    pub property: String,
    pub type_hint: String,
}

impl Definition {
    pub fn kind(&self) -> ValueType {
        ValueType::of(&self.type_hint)
    }

    /// Whether `name` can be an extension's.
    pub fn is_name(name: &str) -> bool {
        name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    }
}

/// The namespace of an extension nothing defines.
pub const UNDEFINED: &str = "http://sssom.invalid/";

/// Which slots of its own a set is read or written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    None,
    /// Those it defines.
    Defined,
    Undefined,
}

/// One mapping.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mapping {
    pub slots: Slots,
    pub extensions: Option<Extensions>,
}

/// An entity that stands for having found none.
const NO_TERM_FOUND: &str = "https://w3id.org/sssom/NoTermFound";

impl Mapping {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.slots.get(Of::Mapping.slot(name)?.0)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.get(name).and_then(Value::text)
    }

    pub fn set(&mut self, name: &str, value: Option<Value>) {
        if let Some((at, _)) = Of::Mapping.slot(name) {
            self.slots.set(at, value);
        }
    }

    pub fn set_text(&mut self, name: &str, text: &str) {
        self.set(name, Some(Value::Text(text.to_string())));
    }

    /// What one side of the mapping is, told apart from everything another side can be: a
    /// literal is its label.
    pub fn side(&self, side: &str) -> String {
        let literal = self.text(&format!("{side}_type")) == Some("rdfs literal");
        let (tag, slot) = if literal { ('L', "label") } else { ('E', "id") };
        format!("{tag}\0{}", self.text(&format!("{side}_{slot}")).unwrap_or("(none)"))
    }

    /// The mapping the other way round, by `predicate`.
    pub fn inverted(&self, predicate: &str) -> Mapping {
        let mut inverted = self.clone();
        inverted.set_text("predicate_id", predicate);
        for what in ["id", "label", "category", "type", "source", "source_version", "match_field", "preprocessing"] {
            let (subject, object) = (format!("subject_{what}"), format!("object_{what}"));
            inverted.set(&subject, self.get(&object).cloned());
            inverted.set(&object, self.get(&subject).cloned());
        }
        if let Some(cardinality) = self.text("mapping_cardinality") {
            let of_the_other = match cardinality {
                "1:n" => "n:1",
                "n:1" => "1:n",
                "1:0" => "0:1",
                "0:1" => "1:0",
                same => same,
            };
            inverted.set_text("mapping_cardinality", of_the_other);
        }
        inverted
    }

    /// The predicate that says the same of the mapping the other way round, where one does.
    pub fn inverse_predicate(&self) -> Option<&'static str> {
        /// The predicates that are their own inverse.
        const SAME: [&str; 3] = [
            "http://www.w3.org/2004/02/skos/core#exactMatch",
            "http://www.w3.org/2002/07/owl#equivalentClass",
            "https://w3id.org/semapv/vocab/crossSpeciesExactMatch",
        ];
        /// Those ODK 1.7 takes for one as well.
        const SAME_SINCE_1_7: [&str; 7] = [
            "http://www.w3.org/2004/02/skos/core#relatedMatch",
            "http://www.w3.org/2004/02/skos/core#closeMatch",
            "http://www.w3.org/2002/07/owl#sameAs",
            "http://www.w3.org/2002/07/owl#equivalentProperty",
            "http://www.w3.org/2000/01/rdf-schema#seeAlso",
            "http://www.geneontology.org/formats/oboInOwl#hasDbXref",
            "https://w3id.org/semapv/vocab/crossSpeciesCloseMatch",
        ];
        const PAIRS: [[&str; 2]; 2] = [
            ["http://www.w3.org/2004/02/skos/core#narrowMatch", "http://www.w3.org/2004/02/skos/core#broadMatch"],
            ["https://w3id.org/semapv/vocab/crossSpeciesNarrowMatch", "https://w3id.org/semapv/vocab/crossSpeciesBroadMatch"],
        ];
        let predicate = self.text("predicate_id")?;
        let of_1_7: &[&str] = if Behaviour::SssomJavaOf1_6_1.is_reproduced() { &[] } else { &SAME_SINCE_1_7 };
        SAME.iter().chain(of_1_7).find(|same| **same == predicate).copied().or_else(|| {
            PAIRS.iter().find_map(|[one, other]| match predicate {
                p if p == *one => Some(*other),
                p if p == *other => Some(*one),
                _ => None,
            })
        })
    }

    /// How the mapping stands to another in the order a set is written in: by its slots, one
    /// after the other, as one text of all of them.
    pub fn order(&self, other: &Mapping) -> std::cmp::Ordering {
        let mut slots = Of::Mapping.slots().map(|(at, _)| at);
        while let Some(at) = slots.next() {
            if self.slots.get(at) == other.slots.get(at) {
                continue;
            }
            let (mut mine, mut its) = (self.piece(at), other.piece(at));
            if mine == its {
                continue;
            }
            // Where one goes on behind the end of the other, what follows it there decides.
            if mine.starts_with(&its) || its.starts_with(&mine) {
                for at in slots {
                    mine.push_str(&self.piece(at));
                    its.push_str(&other.piece(at));
                }
                mine.push_str(&self.last_piece());
                its.push_str(&other.last_piece());
            }
            return by_utf16(&mine, &its);
        }
        by_utf16(&self.last_piece(), &other.last_piece())
    }

    /// What a slot is in the text a mapping is ordered by.
    fn piece(&self, at: u8) -> String {
        let name = Of::Mapping.at(at).name;
        let value = self.slots.get(at).map(Value::spelled);
        match () {
            () if Behaviour::SssomJavaOf1_6.is_reproduced() => value.unwrap_or_default() + ",",
            () if Behaviour::SssomJavaOf1_6_1.is_reproduced() => format!("{}={}, ", in_camel_case(name), value.as_deref().unwrap_or("null")),
            () => value.map(|value| format!("{name}={value},")).unwrap_or_default(),
        }
    }

    /// What the extensions are in it.
    fn last_piece(&self) -> String {
        let said = |each: fn(&str, &str) -> String| {
            let extensions = self.extensions.as_ref()?;
            let properties: Vec<&String> = extensions.keys().collect();
            let hashes: Vec<i32> = properties.iter().map(|p| crate::owlapi_hash::java_string_hash(p)).collect();
            let ordered = crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|i| properties[i]);
            Some(ordered.map(|property| each(property, &extensions[property].text)).collect::<Vec<_>>())
        };
        let pair = |property: &str, value: &str| format!("{property}={value}");
        match () {
            () if Behaviour::SssomJavaOf1_6.is_reproduced() => said(pair).map(|all| format!("{{{}}}", all.join(", "))).unwrap_or_default(),
            () if Behaviour::SssomJavaOf1_6_1.is_reproduced() => match said(pair) {
                Some(all) => format!("extensions={{{}}})", all.join(", ")),
                None => "extensions=null)".to_string(),
            },
            () => match said(|property, value| format!("{property}={value},")) {
                Some(all) if !all.is_empty() => format!("extensions={{{}}})", all.concat()),
                _ => ")".to_string(),
            },
        }
    }
}

fn in_camel_case(name: &str) -> String {
    let mut words = name.split('_');
    let first = words.next().unwrap_or("").to_string();
    words.fold(first, |mut all, word| {
        all.push_str(&word[..1].to_uppercase());
        all.push_str(&word[1..]);
        all
    })
}

/// Two texts by their UTF-16 code units.
fn by_utf16(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        a.cmp(b)
    } else {
        a.encode_utf16().cmp(b.encode_utf16())
    }
}

/// Prefixes and their namespaces, in the order they were given.
#[derive(Clone, Debug, Default)]
pub struct Prefixes {
    names: Vec<String>,
    namespaces: HashMap<String, String>,
}

impl Prefixes {
    /// The ones no set has to declare.
    pub fn builtin() -> Prefixes {
        super::BUILTIN_PREFIXES.iter().map(|(name, namespace)| (name.to_string(), namespace.to_string())).collect()
    }

    pub fn set(&mut self, name: &str, namespace: &str) {
        if self.namespaces.insert(name.to_string(), namespace.to_string()).is_none() {
            self.names.push(name.to_string());
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.namespaces.get(name).map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.names.iter().map(|name| (name.as_str(), self.namespaces[name].as_str()))
    }

    /// The names in the order a table of them is gone through.
    pub fn hashed(&self) -> Vec<&str> {
        let hashes: Vec<i32> = self.names.iter().map(|name| crate::owlapi_hash::java_string_hash(name)).collect();
        crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|i| self.names[i].as_str()).collect()
    }

    pub fn extend(&mut self, other: &Prefixes) {
        for (name, namespace) in other.iter() {
            self.set(name, namespace);
        }
    }

    /// The IRI a CURIE stands for. One whose prefix has no namespace is as it was given, and
    /// the prefix is one of `undeclared`; so is a text that is no CURIE, or an IRI already.
    pub fn expand(&self, curie: &str, undeclared: &mut BTreeSet<String>) -> String {
        if curie.starts_with("http") {
            return curie.to_string();
        }
        let Some((prefix, local)) = curie.split_once(':') else { return curie.to_string() };
        match self.get(prefix) {
            Some(namespace) => format!("{namespace}{local}"),
            None => {
                undeclared.insert(prefix.to_string());
                curie.to_string()
            }
        }
    }
}

impl FromIterator<(String, String)> for Prefixes {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(given: I) -> Prefixes {
        let mut prefixes = Prefixes::default();
        for (name, namespace) in given {
            prefixes.set(&name, &namespace);
        }
        prefixes
    }
}

/// Finds the namespace an IRI is in: the longest, and of two prefixes for that the one a table
/// of them has first.
pub struct Namespaces {
    names: HashMap<String, String>,
    /// How long the namespaces are, from the longest.
    lengths: Vec<usize>,
    /// The IRIs that were to be shortened and are in none.
    unshortened: RefCell<BTreeSet<String>>,
}

impl Namespaces {
    pub fn of(prefixes: &Prefixes) -> Namespaces {
        let mut names: HashMap<String, String> = HashMap::new();
        for name in prefixes.hashed() {
            names.entry(prefixes.namespaces[name].clone()).or_insert_with(|| name.to_string());
        }
        let lengths: BTreeSet<usize> = names.keys().map(String::len).filter(|length| *length > 0).collect();
        Namespaces { names, lengths: lengths.into_iter().rev().collect(), unshortened: RefCell::default() }
    }

    /// The prefix of an IRI, and what follows its namespace.
    pub fn split<'a>(&self, iri: &'a str) -> Option<(&str, &'a str)> {
        let found = self.lengths.iter().find_map(|&length| {
            let namespace = iri.get(..length)?;
            Some((self.names.get(namespace)?.as_str(), &iri[length..]))
        });
        if found.is_none() && !self.unshortened.borrow().contains(iri) {
            self.unshortened.borrow_mut().insert(iri.to_string());
        }
        found
    }

    /// Each IRI that was to be shortened and could not be.
    pub fn unshortened(&self) -> Vec<String> {
        self.unshortened.borrow().iter().cloned().collect()
    }

    /// The IRI as a CURIE, or as it is.
    pub fn shorten(&self, iri: &str) -> String {
        match self.split(iri) {
            Some((prefix, local)) => format!("{prefix}:{local}"),
            None => iri.to_string(),
        }
    }
}

/// A mapping set.
#[derive(Clone, Debug)]
pub struct Set {
    pub version: Version,
    pub prefixes: Prefixes,
    pub slots: Slots,
    pub definitions: Vec<Definition>,
    pub extensions: Option<Extensions>,
    pub mappings: Vec<Mapping>,
}

impl Default for Set {
    fn default() -> Set {
        Set {
            version: Version::V1_0,
            prefixes: Prefixes::default(),
            slots: Slots::default(),
            definitions: Vec::new(),
            extensions: None,
            mappings: Vec::new(),
        }
    }
}

impl Set {
    pub fn text(&self, name: &str) -> Option<&str> {
        self.slots.get(Of::Set.slot(name)?.0).and_then(Value::text)
    }

    pub fn set_text(&mut self, name: &str, text: &str) {
        if let Some((at, _)) = Of::Set.slot(name) {
            self.slots.set(at, Some(Value::Text(text.to_string())));
        }
    }

    /// The slots a set states for its mappings that `version` has, by their numbers in a set
    /// and in a mapping.
    fn propagated(version: Version) -> impl Iterator<Item = (u8, u8)> {
        Of::Set
            .slots()
            .filter(move |(_, slot)| slot.propagated && slot.since() <= version)
            .filter_map(|(at, slot)| Some((at, Of::Mapping.slot(slot.name)?.0)))
    }

    /// Have each mapping say what the set says of all of them, and the set no longer, but for
    /// a slot some mapping has of its own.
    pub fn propagate(&mut self) {
        let version = if Behaviour::SssomJavaOf1_6_1.is_reproduced() { Version::LATEST } else { self.version };
        for (of_set, of_mapping) in Set::propagated(version) {
            let Some(value) = self.slots.get(of_set).cloned() else { continue };
            if self.mappings.iter().any(|mapping| mapping.slots.get(of_mapping).is_some()) {
                continue;
            }
            for mapping in &mut self.mappings {
                mapping.slots.set(of_mapping, Some(value.clone()));
            }
            self.slots.set(of_set, None);
        }
    }

    /// Have the set say what each of its mappings says alike, where the set does not say
    /// something else. Gives the slots, by their numbers in a mapping, that a mapping then
    /// does not have to be written with.
    pub fn condense(&mut self, version: Version) -> BTreeSet<u8> {
        let mut condensed = BTreeSet::new();
        for (of_set, of_mapping) in Set::propagated(version) {
            let mut values = self.mappings.iter().map(|mapping| mapping.slots.get(of_mapping));
            let Some(Some(value)) = values.next() else { continue };
            if !values.all(|other| other == Some(value)) {
                continue;
            }
            match self.slots.get(of_set) {
                Some(stated) if stated != value => continue,
                Some(_) => {}
                None => {
                    let value = value.clone();
                    self.slots.set(of_set, Some(value));
                }
            }
            condensed.insert(of_mapping);
        }
        condensed
    }

    /// Say of each mapping how many subjects and objects of the set it is one of.
    pub fn fill_cardinality(mappings: &mut [Mapping], of: &[usize], scope: &[&'static str]) {
        let scoped = |mapping: &Mapping, side: &str| {
            let of_scope = scope.iter().map(|slot| format!("\0{}", mapping.get(slot).map_or("(null)".to_string(), Value::spelled)));
            of_scope.fold(mapping.side(side), |all, part| all + &part)
        };
        let unmapped = |mapping: &Mapping, side: &str| mapping.text(side) == Some(NO_TERM_FOUND);
        let sides: Vec<Option<(String, String)>> = of
            .iter()
            .map(|&i| &mappings[i])
            .map(|m| (!unmapped(m, "subject_id") && !unmapped(m, "object_id")).then(|| (scoped(m, "subject"), scoped(m, "object"))))
            .collect();
        let mut subjects: HashMap<&str, BTreeSet<&str>> = HashMap::new();
        let mut objects: HashMap<&str, BTreeSet<&str>> = HashMap::new();
        for (subject, object) in sides.iter().flatten() {
            subjects.entry(object).or_default().insert(subject);
            objects.entry(subject).or_default().insert(object);
        }
        for (&i, sides) in of.iter().zip(&sides) {
            let mapping = &mut mappings[i];
            let cardinality = match sides {
                Some((subject, object)) => match (subjects[object.as_str()].len(), objects[subject.as_str()].len()) {
                    (1, 1) => "1:1",
                    (1, _) => "1:n",
                    (_, 1) => "n:1",
                    _ => "n:n",
                },
                None => match (unmapped(mapping, "subject_id"), unmapped(mapping, "object_id")) {
                    (true, true) => "0:0",
                    (true, false) => "0:1",
                    _ => "1:0",
                },
            };
            mapping.set_text("mapping_cardinality", cardinality);
            let scope = scope.iter().map(|slot| slot.to_string()).collect::<Vec<_>>();
            mapping.set("cardinality_scope", (!scope.is_empty()).then_some(Value::List(scope)));
        }
    }

    /// The lowest version of the standard that has all the set says.
    pub fn compliant_version(&self) -> Version {
        let of = |of: Of, slots: &Slots| slots.iter().any(|(at, value)| needs_1_1(of.at(at), value));
        if of(Of::Set, &self.slots) || self.mappings.iter().any(|mapping| of(Of::Mapping, &mapping.slots)) {
            Version::V1_1
        } else {
            Version::V1_0
        }
    }

    /// Leave out all that `version` of the standard does not have.
    pub fn restrict_to(&mut self, version: Version) {
        if version >= Version::LATEST {
            return;
        }
        let restrict = |of: Of, slots: &mut Slots| {
            let unspecified = "https://w3id.org/semapv/vocab/UnspecifiedMatching";
            slots.0.retain_mut(|(at, value)| {
                let slot = of.at(*at);
                if slot.name == "mapping_justification" && needs_1_1(slot, value) {
                    *value = Value::Text(unspecified.to_string());
                    return true;
                }
                !needs_1_1(slot, value)
            });
        };
        restrict(Of::Set, &mut self.slots);
        for mapping in &mut self.mappings {
            restrict(Of::Mapping, &mut mapping.slots);
        }
    }

    /// Take `other` into the set: its mappings, its prefixes, which win, and unless `lists` is
    /// off its lists and its extensions. What else it says of itself is its own.
    pub fn merge(&mut self, other: Set, lists: bool) {
        self.mappings.extend(other.mappings);
        self.prefixes.extend(&other.prefixes);
        if lists {
            for (at, value) in other.slots.iter() {
                let Value::List(items) = value else { continue };
                match self.slots.get_mut(at) {
                    Some(Value::List(mine)) => {
                        for item in items {
                            if !mine.contains(item) {
                                mine.push(item.clone());
                            }
                        }
                    }
                    _ => self.slots.set(at, Some(value.clone())),
                }
            }
            if let Some(extensions) = other.extensions {
                self.extensions.get_or_insert_default().extend(extensions);
            }
        }
        for definition in other.definitions {
            if let Some(mine) = self.definitions.iter_mut().find(|mine| mine.property == definition.property) {
                mine.slot_name = definition.slot_name;
                if mine.type_hint != definition.type_hint {
                    mine.type_hint = ValueType::Text.iri();
                }
                continue;
            }
            let taken = |name: &str| self.definitions.iter().any(|mine| mine.slot_name == name);
            let mut slot_name = definition.slot_name.clone();
            if taken(&slot_name) {
                slot_name = (2..).map(|n| format!("{}_{n}", definition.slot_name)).find(|name| !taken(name)).unwrap_or_default();
            }
            self.definitions.push(Definition { slot_name, ..definition });
        }
    }

    /// Give each entity the IRI an extended prefix map has for it, and the set the prefixes of
    /// that map.
    pub fn canonicalise(&mut self, map: &ExtendedMap) {
        let one = |slot: &Slot, value: &mut Value| match value {
            Value::Text(iri) if slot.kind == Kind::Entity => *iri = map.canonical(iri),
            Value::List(iris) if slot.kind == Kind::Entity => iris.iter_mut().for_each(|iri| *iri = map.canonical(iri)),
            _ => {}
        };
        let extensions = |extensions: &mut Option<Extensions>| {
            for extension in extensions.iter_mut().flat_map(|e| e.values_mut()).filter(|e| e.kind == ValueType::Identifier) {
                extension.text = map.canonical(&extension.text);
            }
        };
        self.slots.iter_mut().for_each(|(at, value)| one(Of::Set.at(at), value));
        extensions(&mut self.extensions);
        for definition in &mut self.definitions {
            definition.property = map.canonical(&definition.property);
            definition.type_hint = map.canonical(&definition.type_hint);
        }
        self.prefixes.extend(&map.prefixes);
        for mapping in &mut self.mappings {
            mapping.slots.iter_mut().for_each(|(at, value)| one(Of::Mapping.at(at), value));
            extensions(&mut mapping.extensions);
        }
    }
}

/// Whether a slot, or this value of it, is in no version of the standard before 1.1.
fn needs_1_1(slot: &Slot, value: &Value) -> bool {
    slot.since() == Version::V1_1
        || match (slot.kind, value.text()) {
            (Kind::EntityType, Some(kind)) => kind == "composed entity expression",
            (Kind::Cardinality, Some(cardinality)) => cardinality == "0:0",
            (Kind::Entity, Some(iri)) if slot.name == "mapping_justification" => {
                !Behaviour::SssomJavaOf1_6_1.is_reproduced() && justification(iri) == Some(Version::V1_1)
            }
            _ => false,
        }
}

/// The version of the standard that has a justification first, of the ones it has.
pub fn justification(iri: &str) -> Option<Version> {
    match iri.strip_prefix("https://w3id.org/semapv/vocab/")? {
        "LexicalMatching" | "LogicalReasoning" | "CompositeMatching" | "UnspecifiedMatching"
        | "SemanticSimilarityThresholdMatching" | "LexicalSimilarityThresholdMatching" | "MappingChaining"
        | "MappingReview" | "ManualMappingCuration" | "MappingInversion" | "StructuralMatching"
        | "InstanceBasedMatching" | "BackgroundKnowledgeBasedMatching" => Some(Version::V1_0),
        "MachineLearningBasedMatching" | "EmbeddingBasedMatching" | "TransformerBasedMatching"
        | "GraphRepresentationLearningBasedMatching" | "LLMBasedMatching" | "AgentBasedMatching"
        | "BoundedPathMatching" => Some(Version::V1_1),
        _ => None,
    }
}

/// The kinds of entity a slot can name, with their IRIs and the CURIEs of those.
const ENTITY_TYPES: [(&str, &str, &str); 12] = [
    ("owl class", "http://www.w3.org/2002/07/owl#Class", "owl:Class"),
    ("owl object property", "http://www.w3.org/2002/07/owl#ObjectProperty", "owl:ObjectProperty"),
    ("owl data property", "http://www.w3.org/2002/07/owl#DatatypeProperty", "owl:DatatypeProperty"),
    ("owl annotation property", "http://www.w3.org/2002/07/owl#AnnotationProperty", "owl:AnnotationProperty"),
    ("owl named individual", "http://www.w3.org/2002/07/owl#NamedIndividual", "owl:NamedIndividual"),
    ("skos concept", "http://www.w3.org/2004/02/skos/core#Concept", "skos:Concept"),
    ("rdfs resource", "http://www.w3.org/2000/01/rdf-schema#Resource", "rdfs:Resource"),
    ("rdfs class", "http://www.w3.org/2000/01/rdf-schema#Class", "rdfs:Class"),
    ("rdfs literal", "http://www.w3.org/2000/01/rdf-schema#Literal", "rdfs:Literal"),
    ("rdfs datatype", "http://www.w3.org/2000/01/rdf-schema#Datatype", "rdfs:Datatype"),
    ("rdf property", "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property", "rdf:Property"),
    ("composed entity expression", "https://w3id.org/sssom/ComposedEntityExpression", ""),
];

/// The name of a kind of entity, given by its name, its IRI or the CURIE of that.
pub fn entity_type(text: &str) -> Option<&'static str> {
    // ODK 1.6 names a data property by `owl:DataProperty`, which OWL does not have.
    if Behaviour::SssomJavaOf1_6_1.is_reproduced() && matches!(text, "owl:DataProperty" | "http://www.w3.org/2002/07/owl#DataProperty") {
        return Some("owl data property");
    }
    ENTITY_TYPES.iter().find(|(name, iri, curie)| !text.is_empty() && [*name, *iri, *curie].contains(&text)).map(|(name, ..)| *name)
}

/// The IRI of a kind of entity, by its name.
pub fn entity_type_iri(name: &str) -> Option<&'static str> {
    ENTITY_TYPES.iter().find(|(named, ..)| *named == name).map(|(_, iri, _)| *iri)
}

pub const CARDINALITIES: [&str; 7] = ["1:1", "1:n", "n:1", "1:0", "0:1", "n:n", "0:0"];

/// A prefix map that has, for a namespace, the other ones in use for it.
pub struct ExtendedMap {
    /// Its prefixes.
    pub prefixes: Prefixes,
    /// Its prefixes and the other names they have.
    pub every_name: Prefixes,
    /// A namespace, or another one in use for it, and the one it has.
    namespaces: HashMap<String, String>,
    /// How long those are, from the longest.
    lengths: Vec<usize>,
}

impl ExtendedMap {
    /// The map of the OBO library, which `obo` names.
    pub fn obo() -> &'static str {
        include_str!("../prefix_maps/obo.json")
    }

    pub fn read(text: &str) -> anyhow::Result<ExtendedMap> {
        #[derive(serde::Deserialize)]
        struct Entry {
            prefix: String,
            uri_prefix: String,
            #[serde(default)]
            prefix_synonyms: Option<Vec<String>>,
            #[serde(default)]
            uri_prefix_synonyms: Option<Vec<String>>,
        }
        let entries: Vec<Entry> = serde_json::from_str(text)?;
        let (mut prefixes, mut every_name, mut namespaces) = (Prefixes::default(), Prefixes::default(), HashMap::new());
        for entry in entries {
            prefixes.set(&entry.prefix, &entry.uri_prefix);
            every_name.set(&entry.prefix, &entry.uri_prefix);
            for name in entry.prefix_synonyms.iter().flatten() {
                every_name.set(name, &entry.uri_prefix);
            }
            namespaces.insert(entry.uri_prefix.clone(), entry.uri_prefix.clone());
            for namespace in entry.uri_prefix_synonyms.into_iter().flatten() {
                namespaces.insert(namespace, entry.uri_prefix.clone());
            }
        }
        // A prefix that another entry names too has the namespace it was given last.
        prefixes = prefixes.iter().map(|(name, ns)| (name.to_string(), every_name.get(name).unwrap_or(ns).to_string())).collect();
        let lengths: BTreeSet<usize> = namespaces.keys().map(String::len).filter(|length| *length > 0).collect();
        Ok(ExtendedMap { prefixes, every_name, namespaces, lengths: lengths.into_iter().rev().collect() })
    }

    /// The IRI in the namespace the map has for it.
    pub fn canonical(&self, iri: &str) -> String {
        let found = self.lengths.iter().find_map(|&length| Some((self.namespaces.get(iri.get(..length)?)?, &iri[length..])));
        found.map_or_else(|| iri.to_string(), |(namespace, local)| format!("{namespace}{local}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cardinalities of mappings, each its subject, its predicate and its object, counted
    /// among those alike in the slots of `scope`.
    fn cardinalities(mappings: &[[&str; 3]], scope: &[&'static str]) -> Vec<String> {
        let mapping = |[subject, predicate, object]: &[&str; 3]| {
            let mut mapping = Mapping::default();
            mapping.set_text("subject_id", subject);
            mapping.set_text("predicate_id", predicate);
            mapping.set_text("object_id", object);
            mapping
        };
        let mut mappings: Vec<Mapping> = mappings.iter().map(mapping).collect();
        let all: Vec<usize> = (0..mappings.len()).collect();
        Set::fill_cardinality(&mut mappings, &all, scope);
        mappings.iter().map(|mapping| mapping.text("mapping_cardinality").unwrap().to_string()).collect()
    }

    /// The subjects that share a mapping's object, and the objects its subject has.
    #[test]
    fn a_cardinality_counts_both_sides() {
        assert_eq!(cardinalities(&[["A", "p", "X"], ["A", "p", "Y"], ["B", "p", "X"]], &[]), ["n:n", "1:n", "n:1"]);
        let two = [["A", "exact", "X"], ["A", "broad", "Y"]];
        assert_eq!(cardinalities(&two, &[]), ["1:n", "1:n"]);
        assert_eq!(cardinalities(&two, &["predicate_id"]), ["1:1", "1:1"]);
        let one_side = [["C", "p", NO_TERM_FOUND], [NO_TERM_FOUND, "p", "D"], [NO_TERM_FOUND, "p", NO_TERM_FOUND]];
        assert_eq!(cardinalities(&one_side, &[]), ["1:0", "0:1", "0:0"]);
    }
}
