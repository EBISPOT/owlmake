//! The schema of a mapping set, as each release of the ODK has it.
//!
//! ODK 1.6 has the first version of the schema, and the releases after it the second, which
//! has more slots and gives a few of the first another IRI or another kind of value. A
//! command that reads a set takes from it the slots its release has.

use crate::emulation::Behaviour;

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
/// [`SSSOM`], what it holds, what has it, and the releases whose schema does not have it there.
const SLOTS: &[(&str, &str, Range, Of, Option<Behaviour>)] = {
    use Of::*;
    use Range::*;
    const NOT_IN_1_6: Option<Behaviour> = Some(Behaviour::SetSchemaOf1_6);
    const NOT_BEFORE_1_7: Option<Behaviour> = Some(Behaviour::SetSchemaOf1_6_1);
    &[
        ("author_id", "pav:authoredBy", Entity, Mapping, None),
        ("author_label", "", Text, Mapping, None),
        ("cardinality_scope", "", Text, Either, NOT_IN_1_6),
        ("comment", "rdfs:comment", Text, Either, None),
        ("confidence", "", Number, Mapping, None),
        ("creator_id", "dcterms:creator", Entity, Either, None),
        ("creator_label", "", Text, Either, None),
        ("curation_rule", "", Entity, Mapping, None),
        ("curation_rule", "", Entity, Set, NOT_IN_1_6),
        ("curation_rule_text", "", Text, Mapping, None),
        ("curation_rule_text", "", Text, Set, NOT_IN_1_6),
        ("issue_tracker", "", Address, Set, None),
        ("issue_tracker_item", "", Entity, Mapping, None),
        ("license", "dcterms:license", Address, Either, None),
        ("mapping_cardinality", "", Text, Mapping, None),
        ("mapping_date", "dcterms:created", Date, Either, None),
        ("mapping_justification", "", Entity, Mapping, None),
        ("mapping_provider", "", Address, Either, None),
        ("mapping_set_confidence", "", Number, Set, NOT_IN_1_6),
        ("mapping_set_description", "dcterms:description", Text, Set, None),
        ("mapping_set_id", "", Address, Set, None),
        ("mapping_set_source", "prov:wasDerivedFrom", Address, Set, None),
        ("mapping_set_title", "dcterms:title", Text, Set, None),
        ("mapping_set_version", "owl:versionInfo", Text, Set, None),
        ("mapping_source", "", Entity, Mapping, None),
        ("mapping_tool", "", Text, Either, None),
        ("mapping_tool_id", "", Entity, Either, NOT_IN_1_6),
        ("mapping_tool_version", "", Text, Either, None),
        ("match_string", "", Text, Mapping, None),
        ("object_category", "", Text, Mapping, None),
        ("object_id", "owl:annotatedTarget", Entity, Mapping, None),
        ("object_label", "", Text, Mapping, None),
        ("object_match_field", "", Entity, Either, None),
        ("object_preprocessing", "", Entity, Either, None),
        ("object_source", "", Entity, Either, None),
        ("object_source_version", "", Text, Either, None),
        ("object_type", "", EntityType, Either, None),
        ("other", "", Text, Either, None),
        ("predicate_id", "owl:annotatedProperty", Entity, Mapping, None),
        ("predicate_label", "", Text, Mapping, None),
        ("predicate_modifier", "", Modifier, Mapping, None),
        ("predicate_type", "", EntityType, Either, NOT_IN_1_6),
        ("publication_date", "dcterms:issued", Date, Either, None),
        ("record_id", "", Entity, Mapping, NOT_IN_1_6),
        ("review_date", "", Date, Mapping, NOT_BEFORE_1_7),
        ("reviewer_agreement", "", Number, Mapping, NOT_BEFORE_1_7),
        ("reviewer_id", "", Entity, Mapping, None),
        ("reviewer_label", "", Text, Mapping, None),
        ("see_also", "rdfs:seeAlso", Address, Either, None),
        ("similarity_measure", "", Text, Mapping, None),
        ("similarity_measure", "", Text, Set, NOT_IN_1_6),
        ("similarity_score", "", Number, Mapping, None),
        ("sssom_version", "", Version, Set, NOT_IN_1_6),
        ("subject_category", "", Text, Mapping, None),
        ("subject_id", "owl:annotatedSource", Entity, Mapping, None),
        ("subject_label", "", Text, Mapping, None),
        ("subject_match_field", "", Entity, Either, None),
        ("subject_preprocessing", "", Entity, Either, None),
        ("subject_source", "", Entity, Either, None),
        ("subject_source_version", "", Text, Either, None),
        ("subject_type", "", EntityType, Either, None),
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

/// The IRI of `slot` and what it holds, where the schema of the release this writes as gives `of` the slot.
pub(super) fn slot_of(slot: &str, of: Of) -> Option<(String, Range)> {
    let mut named = SLOTS.iter().filter(|(name, _, _, has, unknown_to)| {
        *name == slot && (*has == of || *has == Of::Either) && !unknown_to.is_some_and(Behaviour::is_reproduced)
    });
    let (_, iri, range, _, _) = named.next()?;
    let (iri, range) = match (slot, Behaviour::SetSchemaOf1_6.is_reproduced()) {
        ("mapping_date", true) => ("pav:authoredOn", *range),
        ("publication_date", true) => ("dcterms:created", *range),
        ("see_also", true) => (*iri, Range::Text),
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

/// Whether the schema of the release this writes as gives `of` the slot.
pub(super) fn has_slot(slot: &str, of: Of) -> bool {
    slot_of(slot, of).is_some() || of == Of::Set && slot == "extension_definitions"
}

/// Whether `of` has the slot in a later schema than that of the release this writes as.
pub(super) fn is_of_a_later_schema(slot: &str, of: Of) -> bool {
    let later = |(name, _, _, _, unknown_to): &(&str, &str, Range, Of, Option<Behaviour>)| {
        *name == slot && unknown_to.is_some_and(Behaviour::is_reproduced)
    };
    SLOTS.iter().any(later) && slot_of(slot, of).is_none()
}
