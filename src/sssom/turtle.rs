//! A mapping set in Turtle: as the graph its schema gives it, or as an ontology whose
//! axioms are the mappings.
//!
//! How a graph is written is [`crate::io::graph_ttl`]'s to say. A name may have a prefix of
//! the set, the schema or Turtle's usual list.
//!
//! What a slot's value is follows the schema of the release the build writes as
//! ([`crate::emulation`]). A set of ODK 1.6 has no IRI: its identifier is a property of it, and an
//! address is a literal. In the later releases the identifier is the set's IRI, and an
//! address is one.
//!
//! The mappings, which have no IRI, are in the order the set has them in.

use std::collections::BTreeMap;

use anyhow::{Context, Result};

use crate::emulation::Behaviour;
use crate::io::graph_ttl::{Blanks, Graph, Names, Node, RDF_TYPE};

use super::schema::{entity_type, slot_of, Of, Range, OWL, SCHEMA_PREFIXES, SSSOM};
use super::table::Table;
use super::{flatten_value, is_negated, split_multivalued, Mapping, MappingSet};

/// The mapping set in Turtle. As an ontology (`owl`) each mapping is an axiom that annotates
/// the statement it makes, the set is the ontology's own annotations, and each property a
/// mapping has is declared. A mapping that denies its statement is an annotation of the
/// ontology.
pub fn to_turtle(set: &MappingSet, owl: bool) -> Result<String> {
    let turned = if owl { turned(set) } else { set.clone() };
    let set = &turned;
    let mut graph = Graph::default();
    let held = Blanks::default();
    let about = add_set(&mut graph, set, &held);
    if owl {
        add_ontology(&mut graph, set, &about, &held)?;
    } else {
        for mapping in &set.mappings {
            let node = add_mapping(&mut graph, set, mapping, true, &held);
            graph.add(&about, format!("{SSSOM}mappings"), node);
        }
        graph.add(&about, RDF_TYPE.into(), Node::Iri(format!("{SSSOM}MappingSet")));
    }
    Ok(graph.write(names_of(set)))
}

/// Add what the set states of itself, and give the node it is.
fn add_set(graph: &mut Graph, set: &MappingSet, blanks: &Blanks) -> Node {
    let id = set.metadata.get("mapping_set_id").map(super::value_to_cell);
    let about = match id.filter(|_| !Behaviour::SetSchemaOf1_6.is_reproduced()) {
        Some(id) => Node::Iri(id),
        None => blanks.next(),
    };
    for (slot, stated) in &set.metadata {
        if slot == "extension_definitions" {
            add_extensions(graph, set, stated, &about, blanks);
            continue;
        }
        if slot == "mapping_set_id" && !Behaviour::SetSchemaOf1_6.is_reproduced() {
            continue;
        }
        let Some((iri, range)) = slot_of(slot, Of::Set) else { continue };
        // A text that stands in the header as a number is one.
        if let (Range::Text, serde_yaml::Value::Number(n)) = (range, stated) {
            let datatype = if n.is_f64() { "double" } else { "integer" };
            graph.add(&about, iri, Node::Literal(n.to_string(), Some(datatype)));
            continue;
        }
        let texts: Vec<String> = match stated {
            serde_yaml::Value::String(text) if super::is_multivalued(slot) => split_multivalued(text),
            stated => flatten_value(stated),
        };
        for text in texts {
            add_value(graph, set, &about, &iri, range, &text);
        }
    }
    about
}

/// The definitions of a set's extensions, each a node of its own.
fn add_extensions(graph: &mut Graph, set: &MappingSet, stated: &serde_yaml::Value, about: &Node, blanks: &Blanks) {
    for definition in stated.as_sequence().into_iter().flatten() {
        let node = blanks.next();
        graph.add(about, format!("{SSSOM}extension_definitions"), node.clone());
        graph.add(&node, RDF_TYPE.into(), Node::Iri(format!("{SSSOM}ExtensionDefinition")));
        for (slot, is_an_entity) in [("slot_name", false), ("property", true), ("type_hint", true)] {
            let Some(text) = definition.get(slot).and_then(serde_yaml::Value::as_str) else { continue };
            let value =
                if is_an_entity { Node::Iri(set.expand(text)) } else { Node::Literal(text.to_string(), None) };
            graph.add(&node, format!("{SSSOM}{slot}"), value);
        }
    }
}

/// Add what `mapping` states, and give the node it is: its record's where it names one. The
/// node is an axiom of OWL about the terms where `as_axiom`, and else has a property for each
/// slot.
fn add_mapping(graph: &mut Graph, set: &MappingSet, mapping: &Mapping, as_axiom: bool, blanks: &Blanks) -> Node {
    let record = mapping.get("record_id").filter(|id| !id.is_empty() && !Behaviour::SetSchemaOf1_6.is_reproduced());
    let node = record.map_or_else(|| blanks.next(), |id| Node::Iri(set.expand(id)));
    if as_axiom {
        graph.add(&node, RDF_TYPE.into(), Node::Iri(format!("{OWL}Axiom")));
    }
    for (slot, cell) in mapping {
        let Some((iri, range)) = slot_of(slot, Of::Mapping) else { continue };
        let iri = if as_axiom || !iri.starts_with(OWL) { iri } else { format!("{SSSOM}{slot}") };
        let texts = if super::is_multivalued(slot) { split_multivalued(cell) } else { vec![cell.clone()] };
        for text in texts {
            add_value(graph, set, &node, &iri, range, &text);
        }
    }
    if Behaviour::TurtleSaysNaN.is_reproduced() {
        for slot in ["confidence", "similarity_score"] {
            let has = |mapping: &Mapping| mapping.get(slot).is_some_and(|cell| !cell.is_empty());
            if !has(mapping) && set.mappings.iter().any(has) {
                graph.add(&node, format!("{SSSOM}{slot}"), Node::Literal("NaN".into(), Some("double")));
            }
        }
    }
    node
}

/// Add the mappings as the axioms of the ontology the set `about` is, and the ones that deny
/// what they relate as its annotations: a reader takes the axiom an `owl:Axiom` describes for
/// one the ontology states.
fn add_ontology(graph: &mut Graph, set: &MappingSet, about: &Node, blanks: &Blanks) -> Result<()> {
    graph.add(about, RDF_TYPE.into(), Node::Iri(format!("{OWL}Ontology")));
    for mapping in &set.mappings {
        let denied = is_negated(mapping) && !Behaviour::NegatedMappingIsAnAxiom.is_reproduced();
        let node = add_mapping(graph, set, mapping, !denied, blanks);
        if denied {
            graph.add(about, format!("{SSSOM}mappings"), node.clone());
            graph.add(&Node::Iri(format!("{SSSOM}mappings")), RDF_TYPE.into(), Node::Iri(format!("{OWL}AnnotationProperty")));
        }
        for property in graph.properties_of(&node) {
            if property != RDF_TYPE && !property.starts_with(&format!("{OWL}annotated")) {
                graph.add(&Node::Iri(property), RDF_TYPE.into(), Node::Iri(format!("{OWL}AnnotationProperty")));
            }
        }
        let entity = |slot: &str| {
            let cell = mapping.get(slot).filter(|cell| !cell.is_empty());
            cell.map(|cell| iri_of(set, cell)).with_context(|| format!("a mapping has no `{slot}`"))
        };
        let (subject, predicate, object) = (entity("subject_id")?, entity("predicate_id")?, entity("object_id")?);
        if denied {
            continue;
        }
        let kind = match predicate.strip_prefix(OWL) {
            Some("equivalentClass") => Some("Class"),
            Some("equivalentProperty") => Some("ObjectProperty"),
            _ => None,
        };
        let (subject, object) = (Node::Iri(subject), Node::Iri(object));
        for (kind, entity) in kind.into_iter().flat_map(|kind| [(kind, &subject), (kind, &object)]) {
            graph.add(entity, RDF_TYPE.into(), Node::Iri(format!("{OWL}{kind}")));
        }
        graph.add(&subject, predicate, object);
    }
    Ok(())
}

/// The IRI `text` is: a CURIE by the prefixes of the set, and in ODK 1.6 by those of the
/// schema where the set has none for it.
fn iri_of(set: &MappingSet, text: &str) -> String {
    let of_the_schema = || {
        let (prefix, local) = text.split_once(':').filter(|_| Behaviour::SetSchemaOf1_6.is_reproduced())?;
        let (_, namespace) = SCHEMA_PREFIXES.iter().find(|(p, _)| *p == prefix)?;
        Some(format!("{namespace}{local}"))
    };
    let iri = set.expand(text);
    if iri == text { of_the_schema().unwrap_or(iri) } else { iri }
}

/// The set with the mappings turned round that an ontology has so.
fn turned(set: &MappingSet) -> MappingSet {
    let inverse = if Behaviour::OnlySuperclassesAreTurned.is_reproduced() {
        BTreeMap::from([("sssom:superClassOf".to_string(), "rdfs:subClassOf".to_string())])
    } else {
        super::cli::inverse_predicates()
    };
    let mut turned = set.clone();
    Table::of(&set.columns, &set.mappings).inverted(None, &inverse, false, false).into_set(&mut turned);
    turned
}

/// Add the value `text` is of a slot that holds `range`: none where it is empty.
fn add_value(graph: &mut Graph, set: &MappingSet, subject: &Node, iri: &str, range: Range, text: &str) {
    if text.is_empty() {
        return;
    }
    let plain = || Node::Literal(text.to_string(), None);
    let value = match range {
        Range::Entity => Node::Iri(iri_of(set, text)),
        Range::Address if Behaviour::SetSchemaOf1_6.is_reproduced() => Node::Literal(text.to_string(), Some("anyURI")),
        Range::Address => Node::Iri(set.expand(text)),
        Range::Text => plain(),
        Range::Number if text.trim().parse::<f64>().is_ok() => Node::Literal(text.trim().into(), Some("double")),
        Range::Number => plain(),
        Range::Date => Node::Literal(text.to_string(), Some("date")),
        Range::EntityType => entity_type(text).map_or_else(plain, Node::Iri),
        Range::Modifier if Behaviour::SetSchemaOf1_6.is_reproduced() || text != "Not" => plain(),
        Range::Modifier => Node::Iri(format!("{SSSOM}NegatedPredicate")),
        Range::Version => Node::Iri(format!("{SSSOM}version{text}")),
    };
    graph.add(subject, iri.to_string(), value);
}

/// The prefixes the document of `set` may use.
fn names_of(set: &MappingSet) -> Names {
    let mut names = Names::usual();
    let schema = SCHEMA_PREFIXES.iter().filter(|_| Behaviour::SetSchemaOf1_6.is_reproduced());
    let built_in = super::converter::SSSOM_BUILT_IN.iter();
    let stated = set.curie_map.iter().map(|(prefix, namespace)| (prefix.as_str(), namespace.as_str()));
    for (prefix, namespace) in schema.chain(built_in).copied().chain(stated) {
        names.bind(prefix, namespace);
    }
    names
}
