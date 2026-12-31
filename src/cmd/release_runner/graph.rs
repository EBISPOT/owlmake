//! `*.json`: the ontology and all it imports as OBO graphs, in the layout a
//! release run writes.
//!
//! The layout is not the one [`crate::io::obograph`] writes. A graph's nodes and
//! edges come before its id, and a node's metadata before its type and label; an
//! edge has no metadata, a property no kind and a synonym no type; and a list a
//! graph or a property value has is written where it is empty.
//!
//! Every list stands in the order of a hash table: edges and axiom entries in
//! the order of the table of the ontology's axioms, nodes and domain and range
//! entries in the order of a table of their ids. Two entries in one slot of a
//! table have no order of their own, and stand in the natural order of their
//! axioms.

use std::collections::{HashMap, HashSet};
use std::io::Write;

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationSubject, AnnotationValue, ClassExpression as CE, Component,
    ObjectPropertyExpression as OPE, SubObjectPropertyExpression as SOPE,
};
use serde::Serialize;

use crate::io::obograph::{
    graph_order_key, individual_id, is_deprecation, literal_text, synonym_pred, value_object_text, value_text,
    JacksonFormatter,
};
use crate::model::{Model, Str};
use crate::owlapi_hash::{annotation_assertion_hash, axiom_hash, hashset_order, java_string_hash};

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const RDFS_COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";
const IAO_DEF: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";
const OIO_ID: &str = "http://www.geneontology.org/formats/oboInOwl#id";
const HAS_DB_XREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";
const IN_SUBSET: &str = "http://www.geneontology.org/formats/oboInOwl#inSubset";
const HAS_SYNONYM_TYPE: &str = "http://www.geneontology.org/formats/oboInOwl#hasSynonymType";

#[derive(Serialize)]
struct Document {
    graphs: Vec<Graph>,
}

#[derive(Serialize)]
struct Graph {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    meta: Meta,
    #[serde(rename = "equivalentNodesSets")]
    equivalent_nodes_sets: Vec<EquivalentNodes>,
    #[serde(rename = "logicalDefinitionAxioms")]
    logical_definitions: Vec<LogicalDefinition>,
    #[serde(rename = "domainRangeAxioms")]
    domain_ranges: Vec<DomainRange>,
    #[serde(rename = "propertyChainAxioms")]
    property_chains: Vec<PropertyChain>,
}

#[derive(Serialize)]
struct Node {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    meta: Option<Meta>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    node_type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lbl: Option<String>,
}

#[derive(Serialize)]
struct Edge {
    sub: String,
    pred: String,
    obj: String,
}

#[derive(Serialize, Default)]
struct Meta {
    #[serde(skip_serializing_if = "Option::is_none")]
    definition: Option<Definition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    comments: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subsets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    xrefs: Option<Vec<Xref>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    synonyms: Option<Vec<Synonym>>,
    #[serde(rename = "basicPropertyValues", skip_serializing_if = "Option::is_none")]
    property_values: Option<Vec<PropertyValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deprecated: Option<bool>,
}

#[derive(Serialize)]
struct Definition {
    val: String,
    xrefs: Vec<String>,
}

#[derive(Serialize)]
struct Xref {
    val: String,
}

#[derive(Serialize)]
struct Synonym {
    pred: &'static str,
    val: String,
    xrefs: Vec<String>,
}

#[derive(Serialize)]
struct PropertyValue {
    pred: String,
    val: String,
}

#[derive(Serialize)]
struct EquivalentNodes {
    #[serde(rename = "nodeIds")]
    node_ids: Vec<String>,
}

#[derive(Serialize)]
struct LogicalDefinition {
    #[serde(rename = "definedClassId")]
    defined: String,
    #[serde(rename = "genusIds")]
    genus: Vec<String>,
    /// `None` for an existential restriction no property and class name.
    restrictions: Vec<Option<Restriction>>,
}

#[derive(Serialize)]
struct Restriction {
    #[serde(rename = "propertyId")]
    property: String,
    #[serde(rename = "fillerId")]
    filler: String,
}

#[derive(Serialize)]
struct DomainRange {
    #[serde(rename = "predicateId")]
    predicate: String,
    #[serde(rename = "domainClassIds", skip_serializing_if = "Vec::is_empty")]
    domains: Vec<String>,
    #[serde(rename = "rangeClassIds", skip_serializing_if = "Vec::is_empty")]
    ranges: Vec<String>,
    #[serde(rename = "allValuesFromEdges", skip_serializing_if = "Vec::is_empty")]
    all_values_from: Vec<Edge>,
}

#[derive(Serialize)]
struct PropertyChain {
    #[serde(rename = "predicateId")]
    predicate: String,
    #[serde(rename = "chainPredicateIds")]
    chain: Vec<String>,
}

/// `items` in the order of a hash table of the strings `key` gives, which they
/// went into in the order given.
fn in_table_order<T>(items: Vec<T>, key: impl Fn(&T) -> &str) -> Vec<T> {
    let hashes: Vec<i32> = items.iter().map(|i| java_string_hash(key(i))).collect();
    let mut slots: Vec<Option<T>> = items.into_iter().map(Some).collect();
    hashset_order(&hashes).into_iter().filter_map(|i| slots[i].take()).collect()
}

fn push_once(ids: &mut Vec<String>, id: &str) {
    if !ids.iter().any(|i| i == id) {
        ids.push(id.to_string());
    }
}

/// What annotations say, each kind a list: xrefs, subsets with synonym types,
/// and every other as a property value. `None` where one has an anonymous
/// individual for its value, which no entry can hold.
fn annotations_meta<'a>(anns: impl IntoIterator<Item = &'a Annotation<Str>>) -> Option<Meta> {
    let (mut subsets, mut xrefs, mut property_values, mut deprecated) = (Vec::new(), Vec::new(), Vec::new(), None);
    for a in anns {
        if matches!(a.av, AnnotationValue::AnonymousIndividual(_)) {
            return None;
        }
        let val = value_text(&a.av);
        match a.ap.0.as_ref() {
            _ if is_deprecation(a) => deprecated = Some(true),
            HAS_DB_XREF => xrefs.push(Xref { val }),
            IN_SUBSET | HAS_SYNONYM_TYPE => subsets.push(val),
            pred => property_values.push(PropertyValue { pred: pred.to_string(), val }),
        }
    }
    Some(Meta {
        subsets: Some(subsets),
        xrefs: Some(xrefs),
        property_values: Some(property_values),
        deprecated,
        ..Meta::default()
    })
}

/// A graph as it is built.
#[derive(Default)]
struct Builder {
    node_ids: Vec<String>,
    named: HashSet<String>,
    types: HashMap<String, &'static str>,
    labels: HashMap<String, String>,
    metas: HashMap<String, Meta>,
    edges: Vec<Edge>,
    equivalent_nodes_sets: Vec<EquivalentNodes>,
    logical_definitions: Vec<LogicalDefinition>,
    domain_ranges: Vec<DomainRange>,
    property_chains: Vec<PropertyChain>,
}

impl Builder {
    fn name(&mut self, id: &str) {
        if self.named.insert(id.to_string()) {
            self.node_ids.push(id.to_string());
        }
    }

    fn meta(&mut self, id: &str) -> &mut Meta {
        self.metas.entry(id.to_string()).or_default()
    }

    fn edge(&mut self, sub: &str, pred: &str, obj: &str) {
        self.edges.push(Edge { sub: sub.to_string(), pred: pred.to_string(), obj: obj.to_string() });
    }

    fn domain_range(&mut self, predicate: &str) -> &mut DomainRange {
        let at = self.domain_ranges.iter().position(|d| d.predicate == predicate).unwrap_or_else(|| {
            self.domain_ranges.push(DomainRange {
                predicate: predicate.to_string(),
                domains: Vec::new(),
                ranges: Vec::new(),
                all_values_from: Vec::new(),
            });
            self.domain_ranges.len() - 1
        });
        &mut self.domain_ranges[at]
    }
}

/// The graph of one ontology, or `None` where one of its axioms can be no part
/// of a graph.
fn graph(model: &Model) -> Option<Graph> {
    let order = model.natural_order();
    let mut axioms: Vec<&AnnotatedComponent<Str>> = Vec::new();
    let mut annotations: Vec<&Annotation<Str>> = Vec::new();
    for ac in model.ont.iter() {
        match &ac.component {
            Component::OntologyAnnotation(a) => annotations.push(&a.0),
            Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) => {}
            _ => axioms.push(ac),
        }
    }
    axioms.sort_by(|a, b| order.axiom(a, b));
    let hashes: Vec<i32> = axioms
        .iter()
        .map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) => match &aa.subject {
                AnnotationSubject::IRI(s) => {
                    annotation_assertion_hash(s.as_ref(), aa.ann.ap.0.as_ref(), &aa.ann.av, &ac.ann, order)
                }
                AnnotationSubject::AnonymousIndividual(_) => 0,
            },
            c => axiom_hash(c, &ac.ann, order).unwrap_or_default(),
        })
        .collect();

    let mut g = Builder::default();
    for ac in hashset_order(&hashes).into_iter().map(|i| axioms[i]) {
        let mut anns: Vec<&Annotation<Str>> = ac.ann.iter().collect();
        anns.sort_by(|a, b| order.annotation(a, b));
        let meta = annotations_meta(anns)?;
        match &ac.component {
            Component::DeclareClass(d) => {
                g.types.insert(d.0 .0.to_string(), "CLASS");
            }
            Component::DeclareObjectProperty(d) => {
                g.types.insert(d.0 .0.to_string(), "PROPERTY");
            }
            Component::DeclareDataProperty(d) => {
                g.types.insert(d.0 .0.to_string(), "PROPERTY");
            }
            Component::DeclareAnnotationProperty(d) => {
                g.types.insert(d.0 .0.to_string(), "PROPERTY");
            }
            Component::DeclareNamedIndividual(d) => {
                g.types.insert(d.0 .0.to_string(), "INDIVIDUAL");
            }
            Component::SubClassOf(x) => {
                let CE::Class(sub) = &x.sub else { continue };
                let sub = sub.0.as_ref();
                g.types.insert(sub.to_string(), "CLASS");
                match &x.sup {
                    CE::Class(sup) => g.edge(sub, "is_a", sup.0.as_ref()),
                    CE::ObjectSomeValuesFrom { .. } => {
                        if let Some(r) = restriction(&x.sup) {
                            g.edge(sub, &r.property, &r.filler);
                        }
                    }
                    CE::ObjectAllValuesFrom { ope, bce } => {
                        let OPE::ObjectProperty(p) = ope else { return None };
                        let entry = g.domain_range(p.0.as_ref());
                        if let CE::Class(filler) = bce.as_ref() {
                            entry.all_values_from.push(Edge {
                                sub: sub.to_string(),
                                pred: p.0.to_string(),
                                obj: filler.0.to_string(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            Component::ClassAssertion(x) => {
                if let CE::Class(c) = &x.ce {
                    let i = individual_id(&x.i);
                    g.edge(&i, "type", c.0.as_ref());
                    g.name(&i);
                    g.name(c.0.as_ref());
                }
            }
            Component::ObjectPropertyAssertion(x) => {
                let from = individual_id(&x.from);
                if let OPE::ObjectProperty(p) = &x.ope {
                    g.edge(&from, p.0.as_ref(), &individual_id(&x.to));
                }
                g.name(&from);
            }
            Component::EquivalentClasses(x) => {
                let members = crate::io::natural_order::sorted_set(&x.0, |a, b| order.ce(a, b));
                let named: Vec<String> = members
                    .iter()
                    .filter_map(|m| if let CE::Class(c) = m { Some(c.0.to_string()) } else { None })
                    .collect();
                let anonymous: Vec<&CE<Str>> =
                    members.iter().copied().filter(|m| !matches!(m, CE::Class(_))).collect();
                match (named.as_slice(), anonymous.as_slice()) {
                    (_, []) => g
                        .equivalent_nodes_sets
                        .push(EquivalentNodes { node_ids: in_table_order(named, |n| n.as_str()) }),
                    ([defined], [CE::ObjectIntersectionOf(operands)]) => {
                        let operands = crate::io::natural_order::sorted_set(operands, |a, b| order.ce(a, b));
                        if let Some(d) = logical_definition(defined, &operands) {
                            g.logical_definitions.push(d);
                        }
                    }
                    _ => {}
                }
            }
            Component::SubObjectPropertyOf(x) => match (&x.sub, &x.sup) {
                (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(sub)), OPE::ObjectProperty(sup)) => {
                    g.edge(sub.0.as_ref(), "subPropertyOf", sup.0.as_ref());
                }
                (SOPE::ObjectPropertyChain(chain), OPE::ObjectProperty(sup)) => {
                    let ids: Option<Vec<String>> = chain
                        .iter()
                        .map(|p| if let OPE::ObjectProperty(p) = p { Some(p.0.to_string()) } else { None })
                        .collect();
                    if let Some(chain) = ids {
                        g.property_chains.push(PropertyChain { predicate: sup.0.to_string(), chain });
                    }
                }
                _ => {}
            },
            Component::InverseObjectProperties(x) => {
                if let (OPE::ObjectProperty(p), OPE::ObjectProperty(q)) = (&x.0, &x.1) {
                    g.edge(p.0.as_ref(), "inverseOf", q.0.as_ref());
                }
            }
            Component::ObjectPropertyDomain(x) => {
                if let CE::Class(c) = &x.ce {
                    let OPE::ObjectProperty(p) = &x.ope else { return None };
                    push_once(&mut g.domain_range(p.0.as_ref()).domains, c.0.as_ref());
                }
            }
            Component::ObjectPropertyRange(x) => {
                if let CE::Class(c) = &x.ce {
                    let OPE::ObjectProperty(p) = &x.ope else { return None };
                    push_once(&mut g.domain_range(p.0.as_ref()).ranges, c.0.as_ref());
                }
            }
            Component::AnnotationAssertion(aa) => {
                if let AnnotationSubject::IRI(subject) = &aa.subject {
                    annotate(&mut g, subject.as_ref(), &aa.ann, meta, order.plain_literals_typed)?;
                }
            }
            _ => {}
        }
    }

    let mut nodes = Vec::new();
    for id in in_table_order(std::mem::take(&mut g.node_ids), |id| id.as_str()) {
        nodes.push(Node {
            meta: g.metas.remove(&id),
            node_type: g.types.get(&id).copied(),
            lbl: g.labels.remove(&id),
            id,
        });
    }
    let mut domain_ranges = in_table_order(g.domain_ranges, |d| d.predicate.as_str());
    for d in &mut domain_ranges {
        d.domains = in_table_order(std::mem::take(&mut d.domains), |c| c.as_str());
        d.ranges = in_table_order(std::mem::take(&mut d.ranges), |c| c.as_str());
    }
    let (iri, version) = crate::cmd::annotate::ontology_iris(model);
    annotations.sort_by(|a, b| order.annotation(a, b));
    let mut meta = annotations_meta(annotations)?;
    meta.version = version;
    Some(Graph {
        nodes,
        edges: g.edges,
        id: iri,
        meta,
        equivalent_nodes_sets: g.equivalent_nodes_sets,
        logical_definitions: g.logical_definitions,
        domain_ranges,
        property_chains: g.property_chains,
    })
}

/// What an annotation assertion on `subject` writes into its node, `meta` being
/// what the assertion's own annotations say. `None` for a comment that is no
/// literal.
fn annotate(g: &mut Builder, subject: &str, ann: &Annotation<Str>, meta: Meta, plain_typed: bool) -> Option<()> {
    let literal = match &ann.av {
        AnnotationValue::Literal(l) => Some(literal_text(l)),
        _ => None,
    };
    let xrefs = || meta.xrefs.iter().flatten().map(|x| x.val.clone()).collect::<Vec<_>>();
    match (ann.ap.0.as_ref(), literal) {
        (RDFS_LABEL, Some(val)) => {
            g.labels.insert(subject.to_string(), val);
            g.name(subject);
        }
        (IAO_DEF, Some(val)) => {
            g.meta(subject).definition = Some(Definition { val, xrefs: xrefs() });
            g.name(subject);
        }
        (HAS_DB_XREF, Some(val)) => {
            g.meta(subject).xrefs.get_or_insert_default().push(Xref { val });
            g.name(subject);
        }
        (RDFS_LABEL | IAO_DEF | HAS_DB_XREF, None) => {}
        (OWL_DEPRECATED, _) => {
            if is_deprecation(ann) {
                g.meta(subject).deprecated = Some(true);
            }
        }
        (RDFS_COMMENT, literal) => g.meta(subject).comments.get_or_insert_default().push(literal?),
        (OIO_ID, _) => {}
        (IN_SUBSET, _) => {
            g.meta(subject).subsets.get_or_insert_default().push(value_object_text(&ann.av, plain_typed));
            g.name(subject);
        }
        (p, literal) => {
            match synonym_pred(p) {
                Some(pred) => {
                    let Some(val) = literal else { return Some(()) };
                    let synonym = Synonym { pred, val, xrefs: xrefs() };
                    g.meta(subject).synonyms.get_or_insert_default().push(synonym);
                }
                None => {
                    let value = PropertyValue { pred: p.to_string(), val: value_text(&ann.av) };
                    g.meta(subject).property_values.get_or_insert_default().push(value);
                }
            }
            g.name(subject);
        }
    }
    Some(())
}

/// An existential restriction on a named property to a named class.
fn restriction(ce: &CE<Str>) -> Option<Restriction> {
    let CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce } = ce else { return None };
    let CE::Class(filler) = bce.as_ref() else { return None };
    Some(Restriction { property: p.0.to_string(), filler: filler.0.to_string() })
}

/// The definition of a class equivalent to an intersection of `operands`, which
/// are named classes and existential restrictions, or there is none.
fn logical_definition(defined: &str, operands: &[&CE<Str>]) -> Option<LogicalDefinition> {
    let (mut genus, mut restrictions) = (Vec::new(), Vec::new());
    for operand in operands {
        match operand {
            CE::Class(c) => genus.push(c.0.to_string()),
            CE::ObjectSomeValuesFrom { .. } => restrictions.push(restriction(operand)),
            _ => return None,
        }
    }
    Some(LogicalDefinition { defined: defined.to_string(), genus, restrictions })
}

/// Write the graphs of `root` and of each of its `imports`, by ontology id.
/// `false` where one of their axioms can be no part of a graph: nothing is
/// written then.
pub(super) fn write<W: Write>(root: &Model, imports: &[Model], writer: W) -> std::io::Result<bool> {
    let mut ontologies: Vec<&Model> = std::iter::once(root).chain(imports).collect();
    ontologies.sort_by_cached_key(|m| graph_order_key(m));
    let Some(graphs) = ontologies.into_iter().map(graph).collect::<Option<Vec<_>>>() else { return Ok(false) };
    let mut ser = serde_json::Serializer::with_formatter(writer, JacksonFormatter::default());
    Document { graphs }.serialize(&mut ser)?;
    Ok(true)
}
