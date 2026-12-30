//! The schema of a mapping set, as each release of the ODK has it.
//!
//! ODK 1.6 has the first version of the schema, and the releases after it the second, which
//! has more slots and gives a few of the first another IRI or another kind of value. A
//! command that reads a set takes from it the slots its release has.

use super::release::Release;

pub(super) const OWL: &str = "http://www.w3.org/2002/07/owl#";
pub(super) const SSSOM: &str = "https://w3id.org/sssom/";
pub(super) const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// What the schema has a slot hold.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Range {
    Entity,
    /// The address of something, which no prefix shortens.
    Address,
    Text,
    Number,
    Date,
    EntityType,
    Modifier,
    Version,
}

/// Which things have a slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Of {
    Set,
    Mapping,
    Either,
}

/// The slots of the schema: the IRI of each where it is not the slot's name in
/// [`SSSOM`], what it holds, what has it, and the first release whose schema has it there.
const SLOTS: &[(&str, &str, Range, Of, Release)] = {
    use Of::*;
    use Range::*;
    use Release::*;
    &[
        ("author_id", "pav:authoredBy", Entity, Mapping, V1_6_0),
        ("author_label", "", Text, Mapping, V1_6_0),
        ("cardinality_scope", "", Text, Either, V1_6_1),
        ("comment", "rdfs:comment", Text, Either, V1_6_0),
        ("confidence", "", Number, Mapping, V1_6_0),
        ("creator_id", "dcterms:creator", Entity, Either, V1_6_0),
        ("creator_label", "", Text, Either, V1_6_0),
        ("curation_rule", "", Entity, Mapping, V1_6_0),
        ("curation_rule", "", Entity, Set, V1_6_1),
        ("curation_rule_text", "", Text, Mapping, V1_6_0),
        ("curation_rule_text", "", Text, Set, V1_6_1),
        ("issue_tracker", "", Address, Set, V1_6_0),
        ("issue_tracker_item", "", Entity, Mapping, V1_6_0),
        ("license", "dcterms:license", Address, Either, V1_6_0),
        ("mapping_cardinality", "", Text, Mapping, V1_6_0),
        ("mapping_date", "dcterms:created", Date, Either, V1_6_0),
        ("mapping_justification", "", Entity, Mapping, V1_6_0),
        ("mapping_provider", "", Address, Either, V1_6_0),
        ("mapping_set_confidence", "", Number, Set, V1_6_1),
        ("mapping_set_description", "dcterms:description", Text, Set, V1_6_0),
        ("mapping_set_id", "", Address, Set, V1_6_0),
        ("mapping_set_source", "prov:wasDerivedFrom", Address, Set, V1_6_0),
        ("mapping_set_title", "dcterms:title", Text, Set, V1_6_0),
        ("mapping_set_version", "owl:versionInfo", Text, Set, V1_6_0),
        ("mapping_source", "", Entity, Mapping, V1_6_0),
        ("mapping_tool", "", Text, Either, V1_6_0),
        ("mapping_tool_id", "", Entity, Either, V1_6_1),
        ("mapping_tool_version", "", Text, Either, V1_6_0),
        ("match_string", "", Text, Mapping, V1_6_0),
        ("object_category", "", Text, Mapping, V1_6_0),
        ("object_id", "owl:annotatedTarget", Entity, Mapping, V1_6_0),
        ("object_label", "", Text, Mapping, V1_6_0),
        ("object_match_field", "", Entity, Either, V1_6_0),
        ("object_preprocessing", "", Entity, Either, V1_6_0),
        ("object_source", "", Entity, Either, V1_6_0),
        ("object_source_version", "", Text, Either, V1_6_0),
        ("object_type", "", EntityType, Either, V1_6_0),
        ("other", "", Text, Either, V1_6_0),
        ("predicate_id", "owl:annotatedProperty", Entity, Mapping, V1_6_0),
        ("predicate_label", "", Text, Mapping, V1_6_0),
        ("predicate_modifier", "", Modifier, Mapping, V1_6_0),
        ("predicate_type", "", EntityType, Either, V1_6_1),
        ("publication_date", "dcterms:issued", Date, Either, V1_6_0),
        ("record_id", "", Entity, Mapping, V1_6_1),
        ("review_date", "", Date, Mapping, V1_7),
        ("reviewer_agreement", "", Number, Mapping, V1_7),
        ("reviewer_id", "", Entity, Mapping, V1_6_0),
        ("reviewer_label", "", Text, Mapping, V1_6_0),
        ("see_also", "rdfs:seeAlso", Address, Either, V1_6_0),
        ("similarity_measure", "", Text, Mapping, V1_6_0),
        ("similarity_measure", "", Text, Set, V1_6_1),
        ("similarity_score", "", Number, Mapping, V1_6_0),
        ("sssom_version", "", Version, Set, V1_6_1),
        ("subject_category", "", Text, Mapping, V1_6_0),
        ("subject_id", "owl:annotatedSource", Entity, Mapping, V1_6_0),
        ("subject_label", "", Text, Mapping, V1_6_0),
        ("subject_match_field", "", Entity, Either, V1_6_0),
        ("subject_preprocessing", "", Entity, Either, V1_6_0),
        ("subject_source", "", Entity, Either, V1_6_0),
        ("subject_source_version", "", Text, Either, V1_6_0),
        ("subject_type", "", EntityType, Either, V1_6_0),
    ]
};

/// The prefixes the schema names its slots with.
pub(super) const SCHEMA_PREFIXES: &[(&str, &str)] = &[
    ("dcterms", "http://purl.org/dc/terms/"),
    ("linkml", "https://w3id.org/linkml/"),
    ("sssom", SSSOM),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
    ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ("oboInOwl", "http://www.geneontology.org/formats/oboInOwl#"),
    ("owl", OWL),
    ("pav", "http://purl.org/pav/"),
    ("prov", "http://www.w3.org/ns/prov#"),
    ("skos", "http://www.w3.org/2004/02/skos/core#"),
    ("xsd", XSD),
    ("semapv", "https://w3id.org/semapv/vocab/"),
];

/// The IRI of `slot` and what it holds, where the schema of `release` gives `of` the slot.
pub(super) fn slot_of(slot: &str, of: Of, release: Release) -> Option<(String, Range)> {
    let mut named = SLOTS.iter().filter(|(name, _, _, has, since)| {
        *name == slot && (*has == of || *has == Of::Either) && release >= *since
    });
    let (_, iri, range, _, _) = named.next()?;
    let (iri, range) = match (slot, release) {
        ("mapping_date", Release::V1_6_0) => ("pav:authoredOn", *range),
        ("publication_date", Release::V1_6_0) => ("dcterms:created", *range),
        ("see_also", Release::V1_6_0) => (*iri, Range::Text),
        _ => (*iri, *range),
    };
    let iri = match iri.split_once(':') {
        None => format!("{SSSOM}{slot}"),
        Some((prefix, local)) => {
            let (_, namespace) = SCHEMA_PREFIXES.iter().find(|(p, _)| *p == prefix).expect("a prefix of the schema");
            format!("{namespace}{local}")
        }
    };
    Some((iri, range))
}

/// The entity a type of entity is.
pub(super) fn entity_type(text: &str) -> Option<String> {
    let (vocabulary, name) = text.split_once(' ')?;
    let mut local = String::new();
    for word in name.split(' ') {
        let (first, rest) = word.split_at_checked(1)?;
        local += &first.to_uppercase();
        local += rest;
    }
    let is_one = match vocabulary {
        "owl" => ["Class", "ObjectProperty", "DataProperty", "AnnotationProperty", "NamedIndividual"].as_slice(),
        "skos" => &["Concept"],
        "rdfs" => &["Resource", "Class", "Literal", "Datatype"],
        "rdf" => &["Property"],
        "composed" => return (text == "composed entity expression").then(|| format!("{SSSOM}ComposedEntityExpression")),
        _ => return None,
    };
    let (_, namespace) = SCHEMA_PREFIXES.iter().find(|(prefix, _)| *prefix == vocabulary)?;
    is_one.contains(&local.as_str()).then(|| format!("{namespace}{local}"))
}

/// Whether the schema of `release` gives `of` the slot.
pub(super) fn has_slot(slot: &str, of: Of, release: Release) -> bool {
    slot_of(slot, of, release).is_some() || of == Of::Set && slot == "extension_definitions"
}
