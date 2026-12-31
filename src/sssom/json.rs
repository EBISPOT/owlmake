//! A mapping set in the JSON formats it can be written in: its own, the concept map of FHIR
//! and the mappings of OntoPortal.
//!
//! The set's own format is JSON-LD. Its `@context` says which IRI each slot stands for and
//! which namespace each prefix does, and it is the only place that says the second.

use std::io::Write;

use anyhow::{Context, Result};
use serde_json::ser::{Formatter, PrettyFormatter};
use serde_json::{json, Map, Value};

use super::schema::{is_of_a_later_schema, Of};
use super::table::number_cell;
use super::{
    flatten_value, is_multivalued, is_negated, split_multivalued, value_to_cell, Mapping, MappingSet, NUMERIC_SLOTS,
};
use crate::emulation::Behaviour;

/// The slots of a set in the order it states them.
const SET_SLOTS: &[&str] = &[
    "mapping_set_id", "license", "sssom_version", "mappings", "mapping_set_version", "mapping_set_source",
    "mapping_set_title", "mapping_set_description", "mapping_set_confidence", "creator_id", "creator_label",
    "subject_type", "subject_source", "subject_source_version", "object_type", "object_source",
    "object_source_version", "predicate_type", "mapping_provider", "cardinality_scope", "mapping_tool",
    "mapping_tool_id", "mapping_tool_version", "mapping_date", "publication_date", "subject_match_field",
    "object_match_field", "subject_preprocessing", "object_preprocessing", "similarity_measure", "curation_rule",
    "curation_rule_text", "see_also", "issue_tracker", "other", "comment", "extension_definitions",
];

/// The slots of a mapping in the order it states them: the ones it has to have lead.
const MAPPING_SLOTS: &[&str] = &[
    "predicate_id", "mapping_justification", "record_id", "subject_id", "subject_label", "subject_category",
    "predicate_label", "predicate_modifier", "object_id", "object_label", "object_category", "author_id",
    "author_label", "reviewer_id", "reviewer_label", "creator_id", "creator_label", "license", "subject_type",
    "subject_source", "subject_source_version", "object_type", "object_source", "object_source_version",
    "predicate_type", "mapping_provider", "mapping_source", "mapping_cardinality", "cardinality_scope",
    "mapping_tool", "mapping_tool_id", "mapping_tool_version", "mapping_date", "publication_date", "review_date",
    "confidence", "reviewer_agreement", "curation_rule", "curation_rule_text", "subject_match_field",
    "object_match_field", "match_string", "subject_preprocessing", "object_preprocessing", "similarity_score",
    "similarity_measure", "see_also", "issue_tracker_item", "other", "comment",
];

/// The JSON-LD context of the schema, of the release this writes as.
fn context() -> Result<Map<String, Value>> {
    let text = match () {
        () if Behaviour::SetSchemaOf1_6.is_reproduced() => include_str!("contexts/odk-1.6.jsonld"),
        () if Behaviour::SetSchemaOf1_6_1.is_reproduced() => include_str!("contexts/odk-1.6.1.jsonld"),
        () => include_str!("contexts/odk-1.7.jsonld"),
    };
    let mut document: Value = serde_json::from_str(text)?;
    match document["@context"].take() {
        Value::Object(context) => Ok(context),
        _ => anyhow::bail!("the context of the SSSOM schema is no object"),
    }
}

/// The prefixes the `@context` of a set gives a namespace. The ones the schema names its own
/// slots with are among them, whether the set uses them or not: `ours` says of each whether
/// it is one of those.
pub(super) fn prefixes(stated: &Value) -> Result<Vec<(String, String, bool)>> {
    let schema = context()?;
    let stated = stated.as_object().into_iter().flatten();
    let given = stated.filter(|(name, _)| !name.starts_with('@'));
    let given = given.filter_map(|(name, namespace)| Some((name, namespace.as_str()?)));
    Ok(given.map(|(name, namespace)| {
        let ours = schema.get(name).and_then(Value::as_str) == Some(namespace);
        (name.clone(), namespace.to_string(), ours)
    }).collect())
}

/// What `slots` lists of `stated` in its order, and then the rest in the order it is in.
fn in_order<'s, V>(
    slots: &'s [&'s str],
    stated: &'s std::collections::BTreeMap<String, V>,
) -> impl Iterator<Item = (&'s str, &'s V)> {
    let known = slots.iter().filter_map(|slot| Some((*slot, stated.get(*slot)?)));
    known.chain(stated.iter().filter(|(slot, _)| !slots.contains(&slot.as_str())).map(|(slot, v)| (slot.as_str(), v)))
}

/// A cell of a mapping: a number, a list or a text, as its slot has it. A blank one is none.
fn cell(slot: &str, cell: &str) -> Option<Value> {
    if cell.is_empty() {
        return None;
    }
    if NUMERIC_SLOTS.contains(&slot) {
        if let Some(number) = cell.trim().parse::<f64>().ok().and_then(serde_json::Number::from_f64) {
            let left_out = number.as_f64() == Some(0.0) && Behaviour::ZeroIsNoNumber.is_reproduced();
            return (!left_out).then_some(Value::Number(number));
        }
    }
    Some(if is_multivalued(slot) { split_multivalued(cell).into() } else { cell.into() })
}

/// The set in the SSSOM JSON format.
pub fn to_json(set: &MappingSet, condense: bool) -> Result<String> {
    let set = lifted(set, condense);
    let mappings = set.mappings.iter().map(|mapping| {
        let cells = in_order(MAPPING_SLOTS, mapping).filter(|(slot, _)| !is_of_a_later_schema(slot, Of::Mapping));
        Value::Object(cells.filter_map(|(slot, text)| Some((slot.to_string(), cell(slot, text)?))).collect())
    });
    let mut metadata = set.metadata.clone();
    metadata.retain(|slot, _| slot != "mappings" && !is_of_a_later_schema(slot, Of::Set));
    // Where the slots of the set have the mappings among them.
    let ahead = SET_SLOTS.iter().take_while(|slot| **slot != "mappings").filter(|slot| metadata.contains_key(**slot)).count();
    let mut stated = in_order(SET_SLOTS, &metadata).map(|(slot, value)| {
        let value = match value {
            serde_yaml::Value::String(text) if is_multivalued(slot) => split_multivalued(text).into(),
            value => super::io::yaml_to_json(value),
        };
        (slot.to_string(), value)
    });
    let mut document: Map<String, Value> = stated.by_ref().take(ahead).collect();
    document.insert("mappings".into(), mappings.collect());
    document.extend(stated.filter(|(_, value)| !value.is_null()));
    document.insert("@type".into(), "MappingSet".into());
    let mut context = context()?;
    context.extend(set.curie_map.iter().map(|(prefix, namespace)| (prefix.clone(), namespace.as_str().into())));
    document.insert("@context".into(), Value::Object(context));
    written(&Value::Object(document))
}

/// The set with what all its mappings have alike said once, where `condense` asks for it.
fn lifted(set: &MappingSet, condense: bool) -> MappingSet {
    let mut set = set.clone();
    if condense {
        set.condense();
    }
    set
}

/// How FHIR names the relation a predicate states, where it has a name for it.
fn equivalence(predicate: &str) -> Option<&'static str> {
    Some(match predicate {
        "skos:related" | "skos:relatedMatch" => "relatedto",
        "skos:exactMatch" => "equivalent",
        "skos:broader" | "skos:broadMatch" => "wider",
        "rdfs:subClassOf" => "subsumes",
        "skos:narrower" | "skos:narrowMatch" => "narrower",
        "skos:closeMatch" => "inexact",
        "owl:disjointWith" => "disjoint",
        _ => return None,
    })
}

/// The set as a concept map of FHIR R4. A mapping that denies its relation says so in a
/// `modifierExtension`, which a reader that does not know it may not pass over.
pub fn to_fhir_json(set: &MappingSet, condense: bool) -> Result<String> {
    let set = lifted(set, condense);
    let as_the_tool = Behaviour::ConceptMapHoldsAnyText.is_reproduced();
    let term = |mapping: &Mapping, id: &str, label: &str| {
        let label = mapping.get(label).map_or("", String::as_str);
        let mut term = Map::new();
        term.insert("code".into(), mapping.get(id).map_or("", String::as_str).into());
        if !label.is_empty() || as_the_tool {
            term.insert("display".into(), label.into());
        }
        term
    };
    let elements = set.mappings.iter().map(|mapping| {
        let predicate = mapping.get("predicate_id").map_or("", String::as_str);
        let relation = equivalence(predicate).unwrap_or(match predicate {
            _ if as_the_tool => predicate,
            "owl:equivalentClass" => "equivalent",
            _ => "relatedto",
        });
        let mut target = term(mapping, "object_id", "object_label");
        target.insert("equivalence".into(), relation.into());
        if let Some(justification) = mapping.get("mapping_justification").filter(|j| !j.is_empty()) {
            let url = "http://example.org/fhir/StructureDefinition/mapping_justification";
            target.insert("extension".into(), json!([{"url": url, "valueString": justification}]));
        }
        if is_negated(mapping) && !Behaviour::NegationIsLostInJson.is_reproduced() {
            let url = "http://example.org/fhir/StructureDefinition/predicate_modifier";
            target.insert("modifierExtension".into(), json!([{"url": url, "valueString": "Not"}]));
        }
        let mut element = term(mapping, "subject_id", "subject_label");
        element.insert("target".into(), json!([target]));
        Value::Object(element)
    });
    let stated = |slot: &str| set.metadata.get(slot).map(value_to_cell).filter(|text| !text.is_empty());
    let mut group = json!({"element": elements.collect::<Value>()});
    let mut map = json!({"resourceType": "ConceptMap"});
    if let Some(id) = stated("mapping_set_id") {
        let (system, name) = id.rsplit_once('/').unwrap_or(("", &id));
        map["url"] = id.as_str().into();
        map["identifier"] = json!([{"system": format!("{system}/"), "value": id}]);
        if let Some(version) = stated("mapping_set_version") {
            map["version"] = version.into();
        }
        map["name"] = name.replace(".sssom.tsv", "").into();
    } else if let Some(version) = stated("mapping_set_version") {
        map["version"] = version.into();
    }
    map["status"] = "draft".into();
    map["experimental"] = true.into();
    for (key, slot) in [("date", "mapping_date"), ("copyright", "license")] {
        if let Some(text) = stated(slot) {
            map[key] = text.into();
        }
    }
    let sources = [("source", "sourceUri", "subject_source"), ("target", "targetUri", "object_source")];
    for (key, _, slot) in sources {
        if let Some(source) = stated(slot) {
            group[key] = source.into();
        }
    }
    map["group"] = json!([group]);
    if let Some(title) = stated("mapping_set_title") {
        map["title"] = title.into();
    }
    for (_, key, slot) in sources {
        if let Some(source) = stated(slot) {
            map[key] = source.into();
        }
    }
    written(&map)
}

/// The mappings of the set as OntoPortal has them. It has no way to deny a relation, so a set
/// with a mapping that does is refused.
pub fn to_ontoportal_json(set: &MappingSet, condense: bool) -> Result<String> {
    let mut denied = set.mappings.iter().filter(|mapping| is_negated(mapping));
    if let Some(first) = denied.next().filter(|_| !Behaviour::NegationIsLostInJson.is_reproduced()) {
        let part = |slot: &str| first.get(slot).map_or("", String::as_str);
        anyhow::bail!(
            "OntoPortal JSON cannot say that a mapping is denied, as {} {} {} is (`predicate_modifier` is `Not`){}",
            part("subject_id"),
            part("predicate_id"),
            part("object_id"),
            match denied.count() {
                0 => String::new(),
                others => format!(", and {others} more of the set"),
            }
        );
    }
    let as_the_tool = Behaviour::OntoportalTakesTheSetsDate.is_reproduced();
    let loses_sources = Behaviour::OntoportalLosesSharedSources.is_reproduced();
    let set = lifted(set, condense && loses_sources);
    let of_set = |slot: &str| set.metadata.get(slot).map(flatten_value).unwrap_or_default();
    let mappings = set.mappings.iter().map(|mapping| {
        let of_mapping = |slot: &str| mapping.get(slot).filter(|text| !text.is_empty());
        let text = |slot: &str| of_mapping(slot).cloned().unwrap_or_default();
        let either = |slot: &str| of_mapping(slot).cloned().unwrap_or_else(|| of_set(slot).join("|"));
        let creators = match of_mapping("creator_id") {
            Some(creators) if as_the_tool => creators.chars().map(String::from).collect(),
            Some(creators) => split_multivalued(creators),
            None => of_set("creator_id"),
        };
        let date = match of_set("mapping_date").pop() {
            Some(date) if as_the_tool => date,
            _ => either("mapping_date"),
        };
        let source = |slot: &str| if loses_sources { text(slot) } else { either(slot) };
        let values = [
            ("subject_source_id", source("subject_source")),
            ("object_source_id", source("object_source")),
            ("source_name", of_set("mapping_set_id").concat()),
            ("source_contact_info", creators.join(",")),
            ("date", date),
            ("name", of_set("mapping_set_title").concat()),
            ("source", of_mapping("mapping_justification").map(|j| set.expand(j)).unwrap_or_default()),
            ("comment", text("comment")),
        ];
        let mut entry = Map::new();
        entry.insert("classes".into(), json!([set.expand(&text("subject_id")), set.expand(&text("object_id"))]));
        entry.extend(values.into_iter().filter(|(_, v)| !v.is_empty()).map(|(key, v)| (key.to_string(), v.into())));
        entry.insert("relation".into(), json!([set.expand(&text("predicate_id"))]));
        Value::Object(entry)
    });
    written(&mappings.collect())
}

/// `document` with two blanks for each level, in ASCII alone and with numbers as a table
/// has them, and no line end behind it.
fn written(document: &Value) -> Result<String> {
    let mut out = Vec::new();
    let mut to = serde_json::Serializer::with_formatter(&mut out, Ascii(PrettyFormatter::new()));
    serde::Serialize::serialize(document, &mut to)?;
    String::from_utf8(out).context("JSON that is no text")
}

/// See [`written`].
struct Ascii<'a>(PrettyFormatter<'a>);

impl Formatter for Ascii<'_> {
    fn write_f64<W: ?Sized + Write>(&mut self, to: &mut W, number: f64) -> std::io::Result<()> {
        to.write_all(number_cell(number).as_bytes())
    }

    fn write_string_fragment<W: ?Sized + Write>(&mut self, to: &mut W, text: &str) -> std::io::Result<()> {
        for part in text.split_inclusive(|c: char| !c.is_ascii()) {
            let ascii = part.trim_end_matches(|c: char| !c.is_ascii());
            to.write_all(ascii.as_bytes())?;
            for unit in part[ascii.len()..].encode_utf16() {
                write!(to, "\\u{unit:04x}")?;
            }
        }
        Ok(())
    }

    fn begin_array<W: ?Sized + Write>(&mut self, to: &mut W) -> std::io::Result<()> {
        self.0.begin_array(to)
    }

    fn end_array<W: ?Sized + Write>(&mut self, to: &mut W) -> std::io::Result<()> {
        self.0.end_array(to)
    }

    fn begin_array_value<W: ?Sized + Write>(&mut self, to: &mut W, first: bool) -> std::io::Result<()> {
        self.0.begin_array_value(to, first)
    }

    fn end_array_value<W: ?Sized + Write>(&mut self, to: &mut W) -> std::io::Result<()> {
        self.0.end_array_value(to)
    }

    fn begin_object<W: ?Sized + Write>(&mut self, to: &mut W) -> std::io::Result<()> {
        self.0.begin_object(to)
    }

    fn end_object<W: ?Sized + Write>(&mut self, to: &mut W) -> std::io::Result<()> {
        self.0.end_object(to)
    }

    fn begin_object_key<W: ?Sized + Write>(&mut self, to: &mut W, first: bool) -> std::io::Result<()> {
        self.0.begin_object_key(to, first)
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, to: &mut W) -> std::io::Result<()> {
        self.0.begin_object_value(to)
    }

    fn end_object_value<W: ?Sized + Write>(&mut self, to: &mut W) -> std::io::Result<()> {
        self.0.end_object_value(to)
    }
}
