//! A mapping set in Turtle: as the graph its schema gives it, or as an ontology whose
//! axioms are the mappings.
//!
//! How a graph is written is [`crate::io::graph_ttl`]'s to say. A name may have a prefix of
//! the set, the schema or Turtle's usual list.
//!
//! What a slot's value is follows the schema of the release the build writes as
//! ([`Release`]). A set of ODK 1.6 has no IRI: its identifier is a property of it, and an
//! address is a literal. In the later releases the identifier is the set's IRI, and an
//! address is one.
//!
//! The mappings, which have no IRI, are in the order the set has them in.

use std::collections::BTreeMap;

use anyhow::{Context, Result};

use crate::io::graph_ttl::{Blanks, Graph, Names, Node, RDF_TYPE};

use super::release::Release;
use super::schema::{entity_type, slot_of, Of, Range, OWL, SCHEMA_PREFIXES, SSSOM};
use super::table::Table;
use super::{flatten_value, split_multivalued, Mapping, MappingSet};

/// The mapping set in Turtle. As an ontology (`owl`) each mapping is an axiom that annotates
/// the statement it makes, the set is the ontology's own annotations, and each property a
/// mapping has is declared.
pub fn to_turtle(set: &MappingSet, owl: bool) -> Result<String> {
    let release = Release::current();
    let turned = if owl { turned(set, release) } else { set.clone() };
    let set = &turned;
    let mut graph = Graph::default();
    let held = Blanks::default();
    let about = add_set(&mut graph, set, release, &held);
    if owl {
        add_ontology(&mut graph, set, release, &about, &held)?;
    } else {
        for mapping in &set.mappings {
            let node = add_mapping(&mut graph, set, mapping, release, &held);
            graph.add(&about, format!("{SSSOM}mappings"), node);
        }
        graph.add(&about, RDF_TYPE.into(), Node::Iri(format!("{SSSOM}MappingSet")));
    }
    Ok(graph.write(names_of(set, release)))
}

/// Add what the set states of itself, and give the node it is.
fn add_set(graph: &mut Graph, set: &MappingSet, release: Release, blanks: &Blanks) -> Node {
    let id = set.metadata.get("mapping_set_id").map(super::value_to_cell);
    let about = match id.filter(|_| release > Release::V1_6_0) {
        Some(id) => Node::Iri(id),
        None => blanks.next(),
    };
    for (slot, stated) in &set.metadata {
        if slot == "extension_definitions" {
            add_extensions(graph, set, stated, &about, blanks);
            continue;
        }
        if slot == "mapping_set_id" && release > Release::V1_6_0 {
            continue;
        }
        let Some((iri, range)) = slot_of(slot, Of::Set, release) else { continue };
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
            add_value(graph, set, &about, &iri, range, &text, release);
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

/// Add what `mapping` states, and give the node it is: its record's where it names one.
fn add_mapping(graph: &mut Graph, set: &MappingSet, mapping: &Mapping, release: Release, blanks: &Blanks) -> Node {
    let record = mapping.get("record_id").filter(|id| !id.is_empty() && release > Release::V1_6_0);
    let node = record.map_or_else(|| blanks.next(), |id| Node::Iri(set.expand(id)));
    graph.add(&node, RDF_TYPE.into(), Node::Iri(format!("{OWL}Axiom")));
    for (slot, cell) in mapping {
        let Some((iri, range)) = slot_of(slot, Of::Mapping, release) else { continue };
        let texts = if super::is_multivalued(slot) { split_multivalued(cell) } else { vec![cell.clone()] };
        for text in texts {
            add_value(graph, set, &node, &iri, range, &text, release);
        }
    }
    // ODK 1.6.1 says of a mapping with no confidence, in a set where another has one, that
    // it is no number.
    if release == Release::V1_6_1 {
        for slot in ["confidence", "similarity_score"] {
            let has = |mapping: &Mapping| mapping.get(slot).is_some_and(|cell| !cell.is_empty());
            if !has(mapping) && set.mappings.iter().any(has) {
                graph.add(&node, format!("{SSSOM}{slot}"), Node::Literal("NaN".into(), Some("double")));
            }
        }
    }
    node
}

/// Add the mappings as the axioms of the ontology the set `about` is.
fn add_ontology(graph: &mut Graph, set: &MappingSet, release: Release, about: &Node, blanks: &Blanks) -> Result<()> {
    graph.add(about, RDF_TYPE.into(), Node::Iri(format!("{OWL}Ontology")));
    for mapping in &set.mappings {
        let node = add_mapping(graph, set, mapping, release, blanks);
        for property in graph.properties_of(&node) {
            if property != RDF_TYPE && !property.starts_with(&format!("{OWL}annotated")) {
                graph.add(&Node::Iri(property), RDF_TYPE.into(), Node::Iri(format!("{OWL}AnnotationProperty")));
            }
        }
        let entity = |slot: &str| {
            let cell = mapping.get(slot).filter(|cell| !cell.is_empty());
            cell.map(|cell| iri_of(set, cell, release)).with_context(|| format!("a mapping has no `{slot}`"))
        };
        let (subject, predicate, object) = (entity("subject_id")?, entity("predicate_id")?, entity("object_id")?);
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
fn iri_of(set: &MappingSet, text: &str, release: Release) -> String {
    let of_the_schema = || {
        let (prefix, local) = text.split_once(':').filter(|_| release == Release::V1_6_0)?;
        let (_, namespace) = SCHEMA_PREFIXES.iter().find(|(p, _)| *p == prefix)?;
        Some(format!("{namespace}{local}"))
    };
    let iri = set.expand(text);
    if iri == text { of_the_schema().unwrap_or(iri) } else { iri }
}

/// The set with the mappings turned round that an ontology of `release` has so: every one
/// `sssom invert` turns, and in the releases before the last those of
/// `sssom:superClassOf`, which then say `rdfs:subClassOf`.
fn turned(set: &MappingSet, release: Release) -> MappingSet {
    let inverse = if release >= Release::V1_7 {
        super::cli::inverse_predicates()
    } else {
        BTreeMap::from([("sssom:superClassOf".to_string(), "rdfs:subClassOf".to_string())])
    };
    let mut turned = set.clone();
    Table::of(&set.columns, &set.mappings).inverted(None, &inverse, false, false).into_set(&mut turned);
    turned
}

/// Add the value `text` is of a slot that holds `range`: none where it is empty.
fn add_value(graph: &mut Graph, set: &MappingSet, subject: &Node, iri: &str, range: Range, text: &str, release: Release) {
    if text.is_empty() {
        return;
    }
    let plain = || Node::Literal(text.to_string(), None);
    let value = match range {
        Range::Entity => Node::Iri(iri_of(set, text, release)),
        Range::Address if release == Release::V1_6_0 => Node::Literal(text.to_string(), Some("anyURI")),
        Range::Address => Node::Iri(set.expand(text)),
        Range::Text => plain(),
        Range::Number if text.trim().parse::<f64>().is_ok() => Node::Literal(text.trim().into(), Some("double")),
        Range::Number => plain(),
        Range::Date => Node::Literal(text.to_string(), Some("date")),
        Range::EntityType => entity_type(text).map_or_else(plain, Node::Iri),
        Range::Modifier if release == Release::V1_6_0 || text != "Not" => plain(),
        Range::Modifier => Node::Iri(format!("{SSSOM}NegatedPredicate")),
        Range::Version => Node::Iri(format!("{SSSOM}version{text}")),
    };
    graph.add(subject, iri.to_string(), value);
}

/// The prefixes the document of `set` may use.
fn names_of(set: &MappingSet, release: Release) -> Names {
    let mut names = Names::usual();
    let schema = SCHEMA_PREFIXES.iter().filter(|_| release == Release::V1_6_0);
    let built_in = super::converter::SSSOM_BUILT_IN.iter();
    let stated = set.curie_map.iter().map(|(prefix, namespace)| (prefix.as_str(), namespace.as_str()));
    for (prefix, namespace) in schema.chain(built_in).copied().chain(stated) {
        names.bind(prefix, namespace);
    }
    names
}
