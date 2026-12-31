//! OBO Graphs JSON support — the graph serialization used across the OBO
//! ecosystem (geneontology/obographs). An ontology is rendered as a set of
//! nodes (entities with metadata) and edges (subClassOf as `is_a`, and
//! existential relationships as property edges).
//!
//! The writer builds one graph per ontology of the imports closure, each from
//! that ontology's axioms taken in their sorted order (see [`generate_graph`]),
//! so the same ontology always writes the same bytes. The layout is the OBO
//! Graphs one: `" : "` key separators, bracketed arrays and the obographs
//! field order.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Write};

use anyhow::Result;
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationSubject, AnnotationValue, Build, ClassExpression as CE, Component,
    DeclareClass, Individual, Literal, MutableOntology, ObjectPropertyExpression as OPE, RcStr, SubClassOf,
    SubObjectPropertyExpression as SOPE,
};
use horned_owl::ontology::set::SetOntology;
use serde::{Deserialize, Serialize};

use crate::emulation::Behaviour;
use crate::io::natural_order::NaturalOrder;
use crate::io::obo::expand_id;
use crate::model::{default_prefixes, Model, XSD_BOOLEAN};

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const RDFS_COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";
const IAO_DEF: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const OIO: &str = "http://www.geneontology.org/formats/oboInOwl#";
const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";

// ---------------------------------------------------------------------------
// obographs data model (serde field order == emitted field order)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default)]
struct GraphDoc {
    graphs: Vec<Graph>,
}

#[derive(Serialize, Deserialize, Default)]
struct Graph {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Meta>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    nodes: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    edges: Vec<Edge>,
    #[serde(rename = "equivalentNodesSets", default, skip_serializing_if = "Vec::is_empty")]
    equivalent_nodes_sets: Vec<EquivalentNodesSet>,
    #[serde(rename = "logicalDefinitionAxioms", default, skip_serializing_if = "Vec::is_empty")]
    logical_definition_axioms: Vec<LogicalDefinition>,
    #[serde(rename = "domainRangeAxioms", default, skip_serializing_if = "Vec::is_empty")]
    domain_range_axioms: Vec<DomainRangeAxiom>,
    #[serde(rename = "propertyChainAxioms", default, skip_serializing_if = "Vec::is_empty")]
    property_chain_axioms: Vec<PropertyChainAxiom>,
}

#[derive(Serialize, Deserialize, Default)]
struct PropertyChainAxiom {
    #[serde(rename = "predicateId")]
    predicate_id: String,
    #[serde(rename = "chainPredicateIds")]
    chain_predicate_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Meta>,
}

/// One `domainRangeAxioms` entry: a predicate's domains, ranges and the
/// universal restrictions on it, each held once.
#[derive(Serialize, Deserialize, Default)]
struct DomainRangeAxiom {
    #[serde(rename = "predicateId")]
    predicate_id: String,
    #[serde(rename = "domainClassIds", default, skip_serializing_if = "Vec::is_empty")]
    domain_class_ids: Vec<String>,
    #[serde(rename = "rangeClassIds", default, skip_serializing_if = "Vec::is_empty")]
    range_class_ids: Vec<String>,
    #[serde(rename = "allValuesFromEdges", default, skip_serializing_if = "Vec::is_empty")]
    all_values_from_edges: Vec<Edge>,
}

#[derive(Serialize, Deserialize, Default)]
struct Node {
    id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    lbl: String,
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    node_type: String,
    #[serde(rename = "propertyType", default, skip_serializing_if = "String::is_empty")]
    property_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Meta>,
}

/// The metadata of a graph, a node, an edge or a property value.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
struct Meta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    definition: Option<Definition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    comments: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    subsets: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    synonyms: Vec<Synonym>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    xrefs: Vec<Xref>,
    #[serde(rename = "basicPropertyValues", default, skip_serializing_if = "Vec::is_empty")]
    basic_property_values: Vec<Bpv>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    version: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deprecated: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
struct Definition {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    val: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    xrefs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Box<Meta>>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
struct Synonym {
    #[serde(rename = "synonymType", default, skip_serializing_if = "String::is_empty")]
    synonym_type: String,
    pred: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    val: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    xrefs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Box<Meta>>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
struct Xref {
    val: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Box<Meta>>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
struct Bpv {
    pred: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    val: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    xrefs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Box<Meta>>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
struct Edge {
    sub: String,
    pred: String,
    obj: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Meta>,
}

#[derive(Serialize, Deserialize, Default)]
struct EquivalentNodesSet {
    #[serde(rename = "representativeNodeId")]
    representative_node_id: String,
    #[serde(rename = "nodeIds")]
    node_ids: Vec<String>,
    /// The equivalence axiom's annotations, under the nested-`meta` convention
    /// (see [`Behaviour::GraphLosesNestedAnnotations`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Meta>,
}

#[derive(Serialize, Deserialize, Default)]
struct LogicalDefinition {
    #[serde(rename = "definedClassId")]
    defined_class_id: String,
    #[serde(rename = "genusIds", default, skip_serializing_if = "Vec::is_empty")]
    genus_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    restrictions: Vec<Restriction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta: Option<Meta>,
}

#[derive(Serialize, Deserialize, Default)]
struct Restriction {
    #[serde(rename = "propertyId")]
    property_id: String,
    #[serde(rename = "fillerId")]
    filler_id: String,
}

// ---------------------------------------------------------------------------
// Building a graph
// ---------------------------------------------------------------------------

const OIO_ID: &str = "http://www.geneontology.org/formats/oboInOwl#id";
const HAS_DB_XREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";
const IN_SUBSET: &str = "http://www.geneontology.org/formats/oboInOwl#inSubset";
const HAS_SYNONYM_TYPE: &str = "http://www.geneontology.org/formats/oboInOwl#hasSynonymType";
const RDF_PLAIN_LITERAL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral";

/// A node's `type` and `propertyType`.
type NodeType = (&'static str, &'static str);
const CLASS: NodeType = ("CLASS", "");
const INDIVIDUAL: NodeType = ("INDIVIDUAL", "");
const OBJECT_PROPERTY: NodeType = ("PROPERTY", "OBJECT");
const DATA_PROPERTY: NodeType = ("PROPERTY", "DATA");
const ANNOTATION_PROPERTY: NodeType = ("PROPERTY", "ANNOTATION");

/// The synonym-scope predicates, mapped to their obographs short name.
pub(crate) fn synonym_pred(iri: &str) -> Option<&'static str> {
    match iri.strip_prefix(OIO) {
        Some("hasExactSynonym") => Some("hasExactSynonym"),
        Some("hasRelatedSynonym") => Some("hasRelatedSynonym"),
        Some("hasBroadSynonym") => Some("hasBroadSynonym"),
        Some("hasNarrowSynonym") => Some("hasNarrowSynonym"),
        _ => None,
    }
}

/// A label or a definition a node is given, of which it has one.
struct Text {
    val: String,
    preference: Preference,
    xrefs: Vec<String>,
    meta: Option<Box<Meta>>,
}

/// How a node's label or definition is chosen among several: one in no language, one in
/// English, one in an English of some region, and one in another language.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Preference {
    NoLanguage,
    English,
    RegionalEnglish,
    Other,
}

impl Preference {
    fn of(literal: &Literal<RcStr>) -> Preference {
        let Literal::Language { lang, .. } = literal else { return Preference::NoLanguage };
        match lang.to_ascii_lowercase().as_str() {
            "" => Preference::NoLanguage,
            "en" => Preference::English,
            lang if lang.starts_with("en-") => Preference::RegionalEnglish,
            _ => Preference::Other,
        }
    }
}

/// The text of `texts` a node has, the last of the most preferred, and the others, but for
/// one that says nothing the chosen one or another does not.
fn chosen(mut texts: Vec<Text>) -> Option<(Text, Vec<Text>)> {
    if Behaviour::GraphKeepsTheLastLabel.is_reproduced() {
        return texts.pop().map(|last| (last, Vec::new()));
    }
    let best = texts.iter().map(|text| text.preference).min()?;
    let chosen = texts.remove(texts.iter().rposition(|text| text.preference == best)?);
    let says = |of: &Text, text: &Text| {
        let is_bare = text.xrefs.is_empty() && text.meta.is_none();
        of.val == text.val && (is_bare || (of.xrefs == text.xrefs && of.meta == text.meta))
    };
    let mut others: Vec<Text> = Vec::new();
    for text in texts {
        if !says(&chosen, &text) && !others.iter().any(|other| says(other, &text)) {
            others.push(text);
        }
    }
    Some((chosen, others))
}

/// How much of an axiom a graph says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Said {
    Whole,
    Part,
    Nothing,
}

impl Said {
    /// What is said of an axiom of which one part is said as `self` and another as `other`.
    fn and(self, other: Said) -> Said {
        if self == other { self } else { Said::Part }
    }
}

/// What graphs leave out of the ontologies they are made of, which their writer reports.
#[derive(Default)]
struct LeftOut<'m> {
    /// How many axioms of each kind, and the first of all.
    axioms: BTreeMap<String, usize>,
    first: Option<&'m AnnotatedComponent<RcStr>>,
    /// The axioms a part of which is left out, and the first of them.
    in_part: usize,
    first_in_part: Option<&'m AnnotatedComponent<RcStr>>,
    /// The axioms whose annotations, or some of them, are left out, and the first of them.
    annotations: usize,
    first_annotated: Option<&'m AnnotatedComponent<RcStr>>,
    /// The values that are written as their text alone.
    kinds_of_text: usize,
}

impl<'m> LeftOut<'m> {
    fn axiom(&mut self, axiom: &'m AnnotatedComponent<RcStr>) {
        use horned_owl::model::Kinded;
        let kind = format!("{:?}", axiom.component.kind());
        let name = kind.rsplit("::").next().unwrap_or(&kind);
        *self.axioms.entry(name.to_string()).or_default() += 1;
        self.first.get_or_insert(axiom);
    }

    fn part_of(&mut self, axiom: &'m AnnotatedComponent<RcStr>) {
        self.in_part += 1;
        self.first_in_part.get_or_insert(axiom);
    }

    fn annotations_of(&mut self, axiom: &'m AnnotatedComponent<RcStr>) {
        self.annotations += 1;
        self.first_annotated.get_or_insert(axiom);
    }

    /// The language or the datatype of the value of `annotation`, where it has one a reader of
    /// its text alone does not know.
    fn kind_of(&mut self, annotation: &Annotation<RcStr>) {
        let AnnotationValue::Literal(literal) = &annotation.av else { return };
        if is_deprecation(annotation) {
            return;
        }
        self.kinds_of_text += match literal {
            Literal::Simple { .. } => 0,
            Literal::Language { .. } => 1,
            Literal::Datatype { datatype_iri, .. } => {
                usize::from(![XSD_STRING_IRI, RDF_PLAIN_LITERAL].contains(&datatype_iri.as_ref()))
            }
        };
    }

    fn report(&self) {
        let line = |axiom: Option<&AnnotatedComponent<RcStr>>| {
            axiom.map(crate::io::owlfunc::render_component_line).unwrap_or_default()
        };
        let axioms: usize = self.axioms.values().sum();
        if axioms > 0 {
            let mut kinds: Vec<(&String, &usize)> = self.axioms.iter().collect();
            kinds.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
            let kinds: Vec<String> = kinds.iter().map(|(kind, count)| format!("{count} {kind}")).collect();
            status!(
                "WARN: the OBO graph leaves out {axioms} axiom(s): {} (first: {})",
                kinds.join(", "),
                line(self.first)
            );
        }
        if self.in_part > 0 {
            status!(
                "WARN: the OBO graph leaves out a part of {} axiom(s) (first: {})",
                self.in_part,
                line(self.first_in_part)
            );
        }
        if self.annotations > 0 {
            status!(
                "WARN: the OBO graph leaves out annotations of {} axiom(s) (first: {})",
                self.annotations,
                line(self.first_annotated)
            );
        }
        if self.kinds_of_text > 0 {
            status!("WARN: the OBO graph leaves out the language or the datatype of {} value(s)", self.kinds_of_text);
        }
    }
}

/// One graph as it is built. A node takes its place when something first names
/// it and keeps the last type given to it; the edges and every axiom
/// list stand in the order they are added.
#[derive(Default)]
struct GraphBuilder {
    node_ids: Vec<String>,
    named: HashSet<String>,
    node_types: HashMap<String, NodeType>,
    labels: HashMap<String, Vec<Text>>,
    definitions: HashMap<String, Vec<Text>>,
    metas: HashMap<String, Meta>,
    edges: Vec<Edge>,
    /// The edges that a member of an intersection makes, by their place among `edges`.
    of_a_member: Vec<usize>,
    equivalent_nodes_sets: Vec<EquivalentNodesSet>,
    logical_definitions: Vec<LogicalDefinition>,
    domain_range: Vec<DomainRangeAxiom>,
    domain_range_of: HashMap<String, usize>,
    property_chains: Vec<PropertyChainAxiom>,
    /// The order of the document's objects, which says whether it types its
    /// untyped literals `xsd:string` (`Model::plain_literals_typed`).
    order: NaturalOrder,
}

impl GraphBuilder {
    fn add_node(&mut self, id: &str) {
        if self.named.insert(id.to_string()) {
            self.node_ids.push(id.to_string());
        }
    }

    fn set_type(&mut self, id: &str, node_type: NodeType) {
        self.add_node(id);
        self.node_types.insert(id.to_string(), node_type);
    }

    fn add_label(&mut self, id: &str, label: Text) {
        self.add_node(id);
        self.labels.entry(id.to_string()).or_default().push(label);
    }

    fn add_definition(&mut self, id: &str, definition: Text) {
        self.add_node(id);
        self.definitions.entry(id.to_string()).or_default().push(definition);
    }

    /// The metadata of a node, naming the node.
    fn meta(&mut self, id: &str) -> &mut Meta {
        self.add_node(id);
        self.metas.entry(id.to_string()).or_default()
    }

    fn add_edge(&mut self, sub: &str, pred: &str, obj: &str, meta: &Meta) {
        self.edges.push(edge(sub, pred, obj, meta));
    }

    fn domain_range(&mut self, predicate: &str) -> &mut DomainRangeAxiom {
        let at = match self.domain_range_of.get(predicate) {
            Some(&at) => at,
            None => {
                self.domain_range.push(DomainRangeAxiom { predicate_id: predicate.to_string(), ..Default::default() });
                self.domain_range_of.insert(predicate.to_string(), self.domain_range.len() - 1);
                self.domain_range.len() - 1
            }
        };
        &mut self.domain_range[at]
    }

    /// The superclass `sup` of `sub`, as edges: one to a named class, one on the property
    /// of an existential restriction to a named class, an `allValuesFromEdges` entry for a
    /// universal one, and those of each member for an intersection.
    fn superclass(&mut self, sub: &str, sup: &CE<RcStr>, meta: &Meta) -> Said {
        match sup {
            CE::Class(sup) => self.add_edge(sub, "is_a", sup.0.as_ref(), meta),
            CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce } => {
                let CE::Class(filler) = bce.as_ref() else { return Said::Nothing };
                self.add_edge(sub, p.0.as_ref(), filler.0.as_ref(), meta);
            }
            CE::ObjectAllValuesFrom { ope: OPE::ObjectProperty(p), bce } => {
                let CE::Class(filler) = bce.as_ref() else { return Said::Nothing };
                let p = p.0.as_ref();
                let e = edge(sub, p, filler.0.as_ref(), meta);
                let entry = self.domain_range(p);
                if !entry.all_values_from_edges.contains(&e) {
                    entry.all_values_from_edges.push(e);
                }
            }
            CE::ObjectIntersectionOf(members) if !Behaviour::GraphLosesParentsInAnAnd.is_reproduced() => {
                return self.each_member(members, |g, member| g.superclass(sub, member, meta));
            }
            _ => return Said::Nothing,
        }
        Said::Whole
    }

    /// The type `ce` of the individual `i`, as edges, in the way of [`Self::superclass`]: a
    /// universal restriction has no place here.
    fn type_of(&mut self, i: &str, ce: &CE<RcStr>, meta: &Meta) -> Said {
        match ce {
            CE::Class(c) => {
                self.add_edge(i, "type", c.0.as_ref(), meta);
                self.add_node(i);
                self.add_node(c.0.as_ref());
            }
            CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce }
                if !Behaviour::GraphLosesIndividualsRelations.is_reproduced() =>
            {
                let CE::Class(filler) = bce.as_ref() else { return Said::Nothing };
                self.add_edge(i, p.0.as_ref(), filler.0.as_ref(), meta);
                self.add_node(i);
            }
            CE::ObjectIntersectionOf(members) if !Behaviour::GraphLosesParentsInAnAnd.is_reproduced() => {
                return self.each_member(members, |g, member| g.type_of(i, member, meta));
            }
            _ => return Said::Nothing,
        }
        Said::Whole
    }

    /// Have `say` say each member of an intersection, in their order.
    fn each_member(&mut self, members: &[CE<RcStr>], say: impl Fn(&mut Self, &CE<RcStr>) -> Said) -> Said {
        let order = self.order;
        let from = self.edges.len();
        let said = crate::io::natural_order::sorted_set(members, |a, b| order.ce(a, b))
            .into_iter()
            .map(|member| say(self, member))
            .reduce(Said::and);
        self.of_a_member.extend(from..self.edges.len());
        said.unwrap_or(Said::Whole)
    }

    /// Leave each edge of a member of an intersection out that another edge says: one with
    /// the same annotations, or with any where the member's has none.
    fn say_each_edge_once(&mut self) {
        let of_a_member: HashSet<usize> = std::mem::take(&mut self.of_a_member).into_iter().collect();
        if of_a_member.is_empty() {
            return;
        }
        type Ends<'e> = (&'e str, &'e str, &'e str);
        let ends = |e: &'_ Edge| -> (String, String, String) { (e.sub.clone(), e.pred.clone(), e.obj.clone()) };
        let asked: HashSet<Ends<'_>> =
            of_a_member.iter().map(|&at| &self.edges[at]).map(|e| (&*e.sub, &*e.pred, &*e.obj)).collect();
        let mut said: HashMap<(String, String, String), Vec<Option<Meta>>> = HashMap::new();
        for (at, e) in self.edges.iter().enumerate() {
            if !of_a_member.contains(&at) && asked.contains(&(&*e.sub, &*e.pred, &*e.obj)) {
                said.entry(ends(e)).or_default().push(e.meta.clone());
            }
        }
        let mut at = 0;
        self.edges.retain(|e| {
            let is_a_members = of_a_member.contains(&at);
            at += 1;
            if !is_a_members {
                return true;
            }
            let said = said.entry(ends(e)).or_default();
            let again = said.iter().any(|meta| e.meta.is_none() || *meta == e.meta);
            if !again {
                said.push(e.meta.clone());
            }
            !again
        });
    }

    fn build(mut self, id: String, meta: Option<Meta>) -> Graph {
        self.say_each_edge_once();
        let nodes = self
            .node_ids
            .iter()
            .map(|n| {
                let (node_type, property_type) = self.node_types.get(n).copied().unwrap_or(("", ""));
                let mut meta = self.metas.remove(n).unwrap_or_default();
                let mut also = |pred: &str, others: Vec<Text>| {
                    let value = |text: Text| {
                        Bpv { pred: pred.to_string(), val: text.val, xrefs: text.xrefs, meta: text.meta }
                    };
                    meta.basic_property_values.extend(others.into_iter().map(value));
                };
                let label = self.labels.remove(n).and_then(chosen).map(|(label, others)| {
                    also(RDFS_LABEL, others);
                    label.val
                });
                let definition = self.definitions.remove(n).and_then(chosen).map(|(definition, others)| {
                    also(IAO_DEF, others);
                    Definition { val: definition.val, xrefs: definition.xrefs, meta: definition.meta }
                });
                meta.definition = definition;
                Node {
                    id: n.clone(),
                    lbl: label.unwrap_or_default(),
                    node_type: node_type.to_string(),
                    property_type: if node_type == "PROPERTY" { property_type.to_string() } else { String::new() },
                    meta: non_empty(meta),
                }
            })
            .collect();
        Graph {
            id,
            meta,
            nodes,
            edges: self.edges,
            equivalent_nodes_sets: self.equivalent_nodes_sets,
            logical_definition_axioms: self.logical_definitions,
            domain_range_axioms: self.domain_range,
            property_chain_axioms: self.property_chains,
        }
    }
}

fn non_empty(meta: Meta) -> Option<Meta> {
    if meta == Meta::default() {
        None
    } else {
        Some(meta)
    }
}

fn edge(sub: &str, pred: &str, obj: &str, meta: &Meta) -> Edge {
    Edge { sub: sub.to_string(), pred: pred.to_string(), obj: obj.to_string(), meta: non_empty(meta.clone()) }
}

fn push_once(ids: &mut Vec<String>, id: &str) {
    if !ids.iter().any(|i| i == id) {
        ids.push(id.to_string());
    }
}

/// The id an individual's node takes: its IRI, or the node id of an anonymous
/// individual (`_:genid…`).
pub(crate) fn individual_id(i: &Individual<RcStr>) -> String {
    match i {
        Individual::Named(n) => n.0.as_ref().to_string(),
        Individual::Anonymous(a) => anonymous_id(a.0.as_ref()),
    }
}

fn anonymous_id(label: &str) -> String {
    if label.starts_with("_:") {
        label.to_string()
    } else {
        format!("_:{label}")
    }
}

/// An annotation value as a property value's `val`: an IRI, a literal's lexical
/// form, or an anonymous individual's node id.
pub(crate) fn value_text(av: &AnnotationValue<RcStr>) -> String {
    match av {
        AnnotationValue::IRI(i) => i.as_ref().to_string(),
        AnnotationValue::Literal(l) => literal_text(l),
        AnnotationValue::AnonymousIndividual(a) => anonymous_id(a.0.as_ref()),
    }
}

/// An annotation value as a subset or a synonym type names it: an IRI or an
/// anonymous individual's node id as it stands, a literal quoted, with its
/// language or, unless it is a plain literal, its datatype.
/// A node's subset and a synonym's type as they are written: the text of the
/// value as an object. A literal held as an `xsd:string` — one typed so, or an
/// untyped one where the document types its untyped literals (`plain_typed`) —
/// has no rendering of its own, and is its class name and hash:
/// `uk.ac.manchester.cs.owl.owlapi.OWLLiteralImplString@a9dbfce3` for "slim".
/// Any other value is its [`value_rendering`].
pub(crate) fn value_object_text(av: &AnnotationValue<RcStr>, plain_typed: bool) -> String {
    if let AnnotationValue::Literal(l) = av {
        let held_as_string = match l {
            Literal::Datatype { datatype_iri, .. } => datatype_iri.as_ref() == XSD_STRING_IRI,
            Literal::Simple { .. } => plain_typed,
            Literal::Language { .. } => false,
        };
        if held_as_string {
            let hash = crate::owlapi_hash::literal_parts_hash(l.literal(), Some(XSD_STRING_IRI), None);
            return format!("uk.ac.manchester.cs.owl.owlapi.OWLLiteralImplString@{hash:x}");
        }
    }
    value_rendering(av, plain_typed)
}

const XSD_STRING_IRI: &str = "http://www.w3.org/2001/XMLSchema#string";

fn value_rendering(av: &AnnotationValue<RcStr>, plain_typed: bool) -> String {
    let quoted = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let datatype = |iri: &str| -> String {
        for (prefix, ns) in [
            ("owl", "http://www.w3.org/2002/07/owl#"),
            ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
            ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
            ("xml", "http://www.w3.org/XML/1998/namespace"),
            ("xsd", "http://www.w3.org/2001/XMLSchema#"),
        ] {
            if let Some(local) = iri.strip_prefix(ns) {
                return format!("{prefix}:{local}");
            }
        }
        format!("<{iri}>")
    };
    match av {
        AnnotationValue::Literal(Literal::Language { literal, lang }) => format!("{}@{lang}", quoted(literal)),
        AnnotationValue::Literal(Literal::Simple { literal }) => {
            if plain_typed {
                format!("{}^^{}", quoted(literal), datatype(XSD_STRING_IRI))
            } else {
                quoted(literal)
            }
        }
        AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri }) => {
            if datatype_iri.as_ref() == RDF_PLAIN_LITERAL {
                quoted(literal)
            } else {
                format!("{}^^{}", quoted(literal), datatype(datatype_iri.as_ref()))
            }
        }
        _ => value_text(av),
    }
}

/// Whether an annotation marks what it annotates deprecated: `owl:deprecated`
/// with the boolean `true`. Any other value is a property value like any other.
pub(crate) fn is_deprecation(a: &Annotation<RcStr>) -> bool {
    a.ap.0.as_ref() == OWL_DEPRECATED
        && matches!(&a.av, AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri })
            if datatype_iri.as_ref() == XSD_BOOLEAN && literal.eq_ignore_ascii_case("true"))
}

/// Annotations in the document's `order`: by property, then by value.
fn sorted_annotations<'a>(
    order: NaturalOrder,
    anns: impl IntoIterator<Item = &'a Annotation<RcStr>>,
) -> Vec<&'a Annotation<RcStr>> {
    let mut sorted: Vec<&Annotation<RcStr>> = anns.into_iter().collect();
    sorted.sort_by(|a, b| order.annotation(a, b));
    sorted
}

/// What annotations say about the axiom, node or ontology they annotate: an
/// `owl:deprecated true` deprecates it, a `hasDbXref` is an xref, an
/// `inSubset` or `hasSynonymType` a subset, and any other annotation a
/// property value.
fn annotations_meta<'a>(order: NaturalOrder, anns: impl IntoIterator<Item = &'a Annotation<RcStr>>) -> Meta {
    let mut meta = Meta::default();
    for a in sorted_annotations(order, anns) {
        let val = value_text(&a.av);
        let prop = a.ap.0.as_ref();
        if is_deprecation(a) {
            meta.deprecated = true;
        } else if prop == HAS_DB_XREF {
            meta.xrefs.push(Xref { val, meta: None });
        } else if prop == IN_SUBSET || prop == HAS_SYNONYM_TYPE {
            meta.subsets.push(val);
        } else {
            meta.basic_property_values.push(Bpv { pred: prop.to_string(), val, xrefs: Vec::new(), meta: None });
        }
    }
    meta
}

/// The metadata a node's definition, xref, synonym or property value carries
/// from the annotations of its assertion: their property values, unless
/// [`Behaviour::GraphLosesNestedAnnotations`] is reproduced.
fn value_meta(meta: &Meta) -> Option<Box<Meta>> {
    if Behaviour::GraphLosesNestedAnnotations.is_reproduced() || meta.basic_property_values.is_empty() {
        return None;
    }
    Some(Box::new(Meta { basic_property_values: meta.basic_property_values.clone(), ..Default::default() }))
}

/// The definition of a class by the expression it is equivalent to: a named member of the
/// intersection is a genus, and an existential restriction on a named property to a named
/// class a restriction. Any other expression, and an intersection with any other member, is
/// no definition: one without a member says something else.
fn logical_definition(order: NaturalOrder, defined: &str, by: &CE<RcStr>) -> (Option<LogicalDefinition>, Said) {
    let whole = !Behaviour::GraphShortensDefinitions.is_reproduced();
    let mut definition = LogicalDefinition { defined_class_id: defined.to_string(), ..Default::default() };
    let mut said = Said::Whole;
    let mut members = vec![by];
    while let Some(member) = members.pop() {
        match member {
            CE::ObjectIntersectionOf(of) if whole || std::ptr::eq(member, by) => {
                members.extend(crate::io::natural_order::sorted_set(of, |a, b| order.ce(a, b)).into_iter().rev());
            }
            CE::Class(c) => definition.genus_ids.push(c.0.as_ref().to_string()),
            CE::ObjectSomeValuesFrom { ope, bce } if whole || !std::ptr::eq(member, by) => {
                match (ope, bce.as_ref()) {
                    (OPE::ObjectProperty(p), CE::Class(f)) => definition.restrictions.push(Restriction {
                        property_id: p.0.as_ref().to_string(),
                        filler_id: f.0.as_ref().to_string(),
                    }),
                    _ if whole => return (None, Said::Nothing),
                    _ => said = Said::Part,
                }
            }
            _ => return (None, Said::Nothing),
        }
    }
    (Some(definition), said)
}

/// What an annotation assertion on `subject` writes into its node. Whether the node says
/// all of `meta`, what the assertion's own annotations say.
fn annotate(
    g: &mut GraphBuilder,
    subject: &str,
    ann: &Annotation<RcStr>,
    axiom: &AnnotatedComponent<RcStr>,
    meta: &Meta,
) -> bool {
    let prop = ann.ap.0.as_ref();
    let literal = match &ann.av {
        AnnotationValue::Literal(l) => Some(l),
        _ => None,
    };
    let lexical = literal.map(literal_text);
    let xrefs = || meta.xrefs.iter().map(|x| x.val.clone()).collect::<Vec<_>>();
    // What a place holds of the assertion's annotations: cross-references where it has a
    // list of them, and property values where it has a `meta`.
    let nested = value_meta(meta);
    let holds = |has_xrefs: bool, has_meta: bool| {
        (has_xrefs || meta.xrefs.is_empty())
            && (has_meta && nested.is_some() || meta.basic_property_values.is_empty())
            && !meta.deprecated
    };
    let text = |val: String| Text {
        val,
        preference: literal.map_or(Preference::NoLanguage, Preference::of),
        xrefs: xrefs(),
        meta: nested.clone(),
    };
    match (prop, lexical) {
        (RDFS_LABEL, Some(v)) => {
            g.add_label(subject, text(v));
            holds(false, false) && meta.subsets.is_empty()
        }
        (IAO_DEF, Some(v)) => {
            g.add_definition(subject, text(v));
            holds(true, true) && meta.subsets.is_empty()
        }
        (HAS_DB_XREF, Some(v)) => {
            g.meta(subject).xrefs.push(Xref { val: v, meta: nested.clone() });
            holds(false, true) && meta.subsets.is_empty()
        }
        _ if is_deprecation(ann) => {
            g.meta(subject).deprecated = true;
            holds(false, false) && meta.subsets.is_empty()
        }
        (RDFS_COMMENT, Some(v)) => {
            g.meta(subject).comments.push(v);
            holds(false, false) && meta.subsets.is_empty()
        }
        (OIO_ID, _) => holds(false, false) && meta.subsets.is_empty(),
        (IN_SUBSET, _) => {
            let subset = value_object_text(&ann.av, g.order.plain_literals_typed);
            g.meta(subject).subsets.push(subset);
            holds(false, false) && meta.subsets.is_empty()
        }
        (p, Some(v)) if synonym_pred(p).is_some() => {
            // Of several synonym types, the last in annotation order is the one
            // the synonym has.
            let synonym_type = sorted_annotations(g.order, &axiom.ann)
                .into_iter()
                .rfind(|a| a.ap.0.as_ref() == HAS_SYNONYM_TYPE)
                .map(|a| value_object_text(&a.av, g.order.plain_literals_typed))
                .unwrap_or_default();
            let types = usize::from(!synonym_type.is_empty());
            let synonym = Synonym {
                synonym_type,
                pred: synonym_pred(p).unwrap_or_default().to_string(),
                val: v,
                xrefs: xrefs(),
                meta: nested.clone(),
            };
            g.meta(subject).synonyms.push(synonym);
            holds(true, true) && meta.subsets.len() == types
        }
        _ => {
            let has_xrefs = !Behaviour::GraphLosesAxiomAnnotations.is_reproduced();
            let xrefs = if has_xrefs { xrefs() } else { Vec::new() };
            let bpv = Bpv { pred: prop.to_string(), val: value_text(&ann.av), xrefs, meta: nested.clone() };
            g.meta(subject).basic_property_values.push(bpv);
            holds(has_xrefs, true) && meta.subsets.is_empty()
        }
    }
}

/// Why an axiom keeps the ontology from being written as a graph under
/// [`Behaviour::GraphRefusesUnnamedIndividuals`], if it does: an annotation of it whose
/// value is an anonymous individual, or a domain or range given to an inverse property,
/// which names no predicate.
fn unwritable_in_a_graph(ac: &AnnotatedComponent<RcStr>) -> Option<&'static str> {
    match &ac.component {
        Component::OntologyAnnotation(oa) if matches!(oa.0.av, AnnotationValue::AnonymousIndividual(_)) => {
            Some("annotates the ontology with an anonymous individual")
        }
        Component::ObjectPropertyDomain(d)
            if matches!(d.ope, OPE::InverseObjectProperty(_)) && matches!(d.ce, CE::Class(_)) =>
        {
            Some("states the domain of an inverse property")
        }
        Component::ObjectPropertyRange(r)
            if matches!(r.ope, OPE::InverseObjectProperty(_)) && matches!(r.ce, CE::Class(_)) =>
        {
            Some("states the range of an inverse property")
        }
        _ if ac.ann.iter().any(|a| matches!(a.av, AnnotationValue::AnonymousIndividual(_))) => {
            Some("is annotated with an anonymous individual")
        }
        _ => None,
    }
}

/// The graph of one ontology, and in `left_out` what it does not say. The axioms are
/// taken in their sorted order, and each adds what it says to the graph:
///
/// - a declaration types its entity's node;
/// - `SubClassOf` with a named subclass types it a class and is an `is_a` edge
///   to a named superclass, an edge on the property of an existential
///   restriction to a named class, or an `allValuesFromEdges` entry of a
///   universal one, and under an intersection what each of its members is;
/// - a class assertion of a named class is a `type` edge, and names both
///   nodes; an object property assertion is an edge on its property, and names
///   its subject's node;
/// - an equivalence of named classes is an `equivalentNodesSets` entry, and
///   one of a named class and an intersection, or an existential restriction, a
///   logical definition;
/// - a sub-property, inverse pair or chain, domain or range of named
///   properties is an edge or an axiom entry;
/// - an annotation assertion writes into its subject's node.
///
/// Nothing else is written.
fn generate_graph<'m>(model: &'m Model, left_out: &mut LeftOut<'m>) -> Graph {
    let mut graph_id = String::new();
    let mut version = String::new();
    let mut ontology_annotations: Vec<&Annotation<RcStr>> = Vec::new();
    let mut axioms: Vec<&AnnotatedComponent<RcStr>> = Vec::new();
    for ac in model.ont.iter() {
        match &ac.component {
            Component::OntologyID(id) => {
                if let Some(iri) = &id.iri {
                    graph_id = iri.as_ref().to_string();
                }
                if let Some(v) = &id.viri {
                    version = v.as_ref().to_string();
                }
            }
            Component::OntologyAnnotation(oa) => {
                left_out.kind_of(&oa.0);
                if !oa.0.ann.is_empty() {
                    left_out.annotations_of(ac);
                }
                ontology_annotations.push(&oa.0);
            }
            Component::DocIRI(_) | Component::Import(_) => {}
            _ => axioms.push(ac),
        }
    }
    let order = model.natural_order();
    let axioms = crate::io::frame_twins::in_sorted_order(axioms, order);

    let mut g = GraphBuilder { order, ..GraphBuilder::default() };
    for ac in axioms {
        let meta = annotations_meta(order, &ac.ann);
        for a in &ac.ann {
            left_out.kind_of(a);
        }
        let (said, annotations_said) = say(&mut g, ac, &meta);
        match said {
            Said::Whole => {}
            Said::Part => left_out.part_of(ac),
            Said::Nothing => {
                left_out.axiom(ac);
                continue;
            }
        }
        if let Component::AnnotationAssertion(aa) = &ac.component {
            left_out.kind_of(&aa.ann);
        }
        let annotated = !ac.ann.is_empty();
        if annotated && !annotations_said || ac.ann.iter().any(|a| !a.ann.is_empty()) {
            left_out.annotations_of(ac);
        }
    }
    let mut graph_meta = annotations_meta(order, ontology_annotations);
    graph_meta.version = version;
    g.build(graph_id, non_empty(graph_meta))
}

/// Say `ac` in the graph, and how much of it the graph says, and whether all of `meta`,
/// what its annotations say.
fn say(g: &mut GraphBuilder, ac: &AnnotatedComponent<RcStr>, meta: &Meta) -> (Said, bool) {
    let loses_statements = Behaviour::GraphLosesStatements.is_reproduced();
    // The annotations of an axiom that is an entry of a list of its own.
    let of_an_entry =
        if Behaviour::GraphLosesAxiomAnnotations.is_reproduced() { None } else { non_empty(meta.clone()) };
    let entry_says_it = of_an_entry.is_some();
    match &ac.component {
        Component::DeclareClass(d) => g.set_type(d.0 .0.as_ref(), CLASS),
        Component::DeclareObjectProperty(d) => g.set_type(d.0 .0.as_ref(), OBJECT_PROPERTY),
        Component::DeclareDataProperty(d) => g.set_type(d.0 .0.as_ref(), DATA_PROPERTY),
        Component::DeclareAnnotationProperty(d) => g.set_type(d.0 .0.as_ref(), ANNOTATION_PROPERTY),
        Component::DeclareNamedIndividual(d) => g.set_type(d.0 .0.as_ref(), INDIVIDUAL),
        // What the vocabulary itself says is a datatype needs no saying.
        Component::DeclareDatatype(d) if is_of_the_vocabulary(d.0 .0.as_ref()) => {}
        Component::SubClassOf(sc) => {
            let CE::Class(sub) = &sc.sub else { return (Said::Nothing, false) };
            let sub = sub.0.as_ref();
            g.set_type(sub, CLASS);
            return (g.superclass(sub, &sc.sup, meta), true);
        }
        Component::ClassAssertion(ca) => return (g.type_of(&individual_id(&ca.i), &ca.ce, meta), true),
        Component::ObjectPropertyAssertion(opa) => {
            let from = individual_id(&opa.from);
            let OPE::ObjectProperty(p) = &opa.ope else {
                g.add_node(&from);
                return (Said::Nothing, false);
            };
            g.add_edge(&from, p.0.as_ref(), &individual_id(&opa.to), meta);
            g.add_node(&from);
            return (Said::Whole, true);
        }
        Component::EquivalentClasses(eq) => return equivalence(g, &eq.0, meta, of_an_entry),
        Component::SubObjectPropertyOf(sp) => match (&sp.sub, &sp.sup) {
            (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(sub)), OPE::ObjectProperty(sup)) => {
                g.add_edge(sub.0.as_ref(), "subPropertyOf", sup.0.as_ref(), meta);
                return (Said::Whole, true);
            }
            (SOPE::ObjectPropertyChain(chain), OPE::ObjectProperty(sup)) => {
                let ids: Option<Vec<String>> = chain
                    .iter()
                    .map(|p| match p {
                        OPE::ObjectProperty(p) => Some(p.0.as_ref().to_string()),
                        OPE::InverseObjectProperty(_) => None,
                    })
                    .collect();
                let Some(ids) = ids else { return (Said::Nothing, false) };
                g.property_chains.push(PropertyChainAxiom {
                    predicate_id: sup.0.as_ref().to_string(),
                    chain_predicate_ids: ids,
                    meta: of_an_entry,
                });
                return (Said::Whole, entry_says_it);
            }
            _ => return (Said::Nothing, false),
        },
        Component::SubDataPropertyOf(sp) if !loses_statements => {
            g.add_edge(sp.sub.0.as_ref(), "subPropertyOf", sp.sup.0.as_ref(), meta);
            return (Said::Whole, true);
        }
        Component::SubAnnotationPropertyOf(sp) if !loses_statements => {
            g.add_edge(sp.sub.0.as_ref(), "subPropertyOf", sp.sup.0.as_ref(), meta);
            return (Said::Whole, true);
        }
        Component::InverseObjectProperties(iop) => {
            let (OPE::ObjectProperty(p), OPE::ObjectProperty(q)) = (&iop.0, &iop.1) else {
                return (Said::Nothing, false);
            };
            g.add_edge(p.0.as_ref(), "inverseOf", q.0.as_ref(), meta);
            return (Said::Whole, true);
        }
        Component::ObjectPropertyDomain(d) => {
            let (OPE::ObjectProperty(p), CE::Class(c)) = (&d.ope, &d.ce) else { return (Said::Nothing, false) };
            push_once(&mut g.domain_range(p.0.as_ref()).domain_class_ids, c.0.as_ref());
        }
        Component::ObjectPropertyRange(r) => {
            let (OPE::ObjectProperty(p), CE::Class(c)) = (&r.ope, &r.ce) else { return (Said::Nothing, false) };
            push_once(&mut g.domain_range(p.0.as_ref()).range_class_ids, c.0.as_ref());
        }
        Component::DataPropertyDomain(d) if !loses_statements => {
            let CE::Class(c) = &d.ce else { return (Said::Nothing, false) };
            push_once(&mut g.domain_range(d.dp.0.as_ref()).domain_class_ids, c.0.as_ref());
        }
        Component::AnnotationAssertion(aa) => {
            let said = match &aa.subject {
                AnnotationSubject::IRI(subject) => annotate(g, subject.as_ref(), &aa.ann, ac, meta),
                AnnotationSubject::AnonymousIndividual(a) if !loses_statements => {
                    annotate(g, &anonymous_id(a.0.as_ref()), &aa.ann, ac, meta)
                }
                AnnotationSubject::AnonymousIndividual(_) => return (Said::Nothing, false),
            };
            return (Said::Whole, said);
        }
        _ => return (Said::Nothing, false),
    }
    (Said::Whole, false)
}

/// Whether `iri` is a name of RDF, of OWL or of the datatypes of XML Schema.
fn is_of_the_vocabulary(iri: &str) -> bool {
    [
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "http://www.w3.org/2000/01/rdf-schema#",
        "http://www.w3.org/2001/XMLSchema#",
        "http://www.w3.org/2002/07/owl#",
    ]
    .iter()
    .any(|namespace| iri.starts_with(namespace))
}

/// Say that `members` are equivalent, in the way of [`say`]: the named classes are one
/// set, and each expression among them defines each of them.
fn equivalence(g: &mut GraphBuilder, members: &[CE<RcStr>], meta: &Meta, of_an_entry: Option<Meta>) -> (Said, bool) {
    let order = g.order;
    let members = crate::io::natural_order::sorted_set(members, |a, b| order.ce(a, b));
    let (named, expressions): (Vec<_>, Vec<_>) = members.into_iter().partition(|m| matches!(m, CE::Class(_)));
    let named: Vec<&str> = named
        .into_iter()
        .filter_map(|m| match m {
            CE::Class(c) => Some(c.0.as_ref()),
            _ => None,
        })
        .collect();
    let of_a_set =
        if Behaviour::GraphLosesNestedAnnotations.is_reproduced() { None } else { non_empty(meta.clone()) };
    let the_set = |meta: Option<Meta>| EquivalentNodesSet {
        representative_node_id: named.first().map(|first| first.to_string()).unwrap_or_default(),
        node_ids: named.iter().map(|n| n.to_string()).collect(),
        meta,
    };
    if named.is_empty() {
        return (Said::Nothing, false);
    }
    if expressions.is_empty() {
        let annotated = of_a_set.is_some();
        g.equivalent_nodes_sets.push(the_set(of_a_set));
        return (Said::Whole, annotated);
    }
    if Behaviour::GraphLosesStatements.is_reproduced()
        && !matches!((named.as_slice(), expressions.as_slice()), ([_], [CE::ObjectIntersectionOf(_)]))
    {
        return (Said::Nothing, false);
    }
    let annotated = of_an_entry.is_some();
    let mut said = None;
    let mut part = |of: Said| said = Some(said.map_or(of, |said: Said| said.and(of)));
    if named.len() > 1 {
        g.equivalent_nodes_sets.push(the_set(of_a_set));
        part(Said::Whole);
    }
    for expression in expressions {
        for defined in &named {
            let (definition, of) = logical_definition(order, defined, expression);
            g.logical_definitions.extend(definition.map(|d| LogicalDefinition { meta: of_an_entry.clone(), ..d }));
            part(of);
        }
    }
    (said.unwrap_or(Said::Nothing), annotated)
}

/// The order of the graphs of an imports closure: by ontology id, as its text
/// `OntologyID(OntologyIRI(<iri>) VersionIRI(<version>))` sorts, an anonymous
/// ontology first.
pub(crate) fn graph_order_key(model: &Model) -> (bool, Vec<u16>) {
    let id = model.ont.iter().find_map(|ac| match &ac.component {
        Component::OntologyID(id) => id.iri.as_ref().map(|iri| (iri, id.viri.as_ref())),
        _ => None,
    });
    match id {
        Some((iri, version)) => {
            let text = format!(
                "OntologyID(OntologyIRI(<{}>) VersionIRI(<{}>))",
                iri.as_ref(),
                version.map_or("null", |v| v.as_ref())
            );
            (true, text.encode_utf16().collect())
        }
        None => (false, Vec::new()),
    }
}

/// Write an ontology to OBO Graphs JSON: a graph for the ontology and one for
/// each ontology of its imports closure (`imports`), in the order of their
/// ontology ids.
pub fn save<W: Write>(model: &Model, writer: &mut W) -> Result<()> {
    save_closure(model, &[], writer)
}

/// [`save`], with the documents of the ontology's imports closure.
pub fn save_closure<W: Write>(model: &Model, imports: &[Model], writer: &mut W) -> Result<()> {
    let mut ontologies: Vec<&Model> = std::iter::once(model).chain(imports.iter()).collect();
    for ont in ontologies.iter().filter(|_| Behaviour::GraphRefusesUnnamedIndividuals.is_reproduced()) {
        if let Some((ac, why)) = ont.ont.iter().find_map(|ac| unwritable_in_a_graph(ac).map(|why| (ac, why))) {
            anyhow::bail!(
                "the ontology cannot be written as an OBO graph: {} {why}",
                crate::io::owlfunc::render_component_line(ac)
            );
        }
    }
    ontologies.sort_by_cached_key(|m| graph_order_key(m));
    let mut left_out = LeftOut::default();
    let doc = GraphDoc { graphs: ontologies.into_iter().map(|ont| generate_graph(ont, &mut left_out)).collect() };

    // The OBO Graphs pretty-print layout, not serde_json's.
    let mut ser = serde_json::Serializer::with_formatter(&mut *writer, JacksonFormatter::default());
    doc.serialize(&mut ser)?;
    left_out.report();
    Ok(())
}

// ---------------------------------------------------------------------------
// The serde_json formatter for the OBO Graphs pretty-print layout.
//
// Differences from serde_json's PrettyFormatter: object field separator is
// `" : "`; an array adds no newlines of its own, only spaces inside its brackets
// (`[ a, b ]`); only object nesting drives indentation (arrays are transparent).
// In a string, a control character is escaped in upper-case hex (`\u001F`), and
// a character outside the Basic Multilingual Plane as its two UTF-16 surrogates
// (`\uD83D\uDE00`).
// ---------------------------------------------------------------------------
pub(crate) struct JacksonFormatter {
    depth: usize,
    has_value: bool,
}
impl Default for JacksonFormatter {
    fn default() -> Self {
        JacksonFormatter { depth: 0, has_value: false }
    }
}
impl JacksonFormatter {
    fn indent<W: ?Sized + Write>(&self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b"\n")?;
        for _ in 0..self.depth {
            w.write_all(b"  ")?;
        }
        Ok(())
    }
}
impl serde_json::ser::Formatter for JacksonFormatter {
    fn begin_object<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.depth += 1;
        self.has_value = false;
        w.write_all(b"{")
    }
    fn end_object<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.depth -= 1;
        if self.has_value {
            self.indent(w)?;
        } else {
            w.write_all(b" ")?;
        }
        self.has_value = true;
        w.write_all(b"}")
    }
    fn begin_object_key<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
        if !first {
            w.write_all(b",")?;
        }
        self.indent(w)
    }
    fn begin_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b" : ")
    }
    fn end_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.has_value = true;
        Ok(())
    }
    fn begin_array<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.has_value = false;
        w.write_all(b"[")
    }
    fn end_array<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.has_value = true;
        w.write_all(b" ]")
    }
    fn begin_array_value<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
        if first {
            w.write_all(b" ")
        } else {
            w.write_all(b", ")
        }
    }
    fn end_array_value<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        self.has_value = true;
        Ok(())
    }
    fn write_string_fragment<W: ?Sized + Write>(&mut self, w: &mut W, fragment: &str) -> std::io::Result<()> {
        let mut start = 0;
        for (i, c) in fragment.char_indices() {
            if u32::from(c) > 0xFFFF {
                w.write_all(&fragment.as_bytes()[start..i])?;
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    write!(w, "\\u{unit:04X}")?;
                }
                start = i + c.len_utf8();
            }
        }
        w.write_all(&fragment.as_bytes()[start..])
    }
    fn write_char_escape<W: ?Sized + Write>(
        &mut self,
        w: &mut W,
        escape: serde_json::ser::CharEscape,
    ) -> std::io::Result<()> {
        use serde_json::ser::CharEscape;
        match escape {
            CharEscape::Quote => w.write_all(b"\\\""),
            CharEscape::ReverseSolidus => w.write_all(b"\\\\"),
            CharEscape::Solidus => w.write_all(b"\\/"),
            CharEscape::Backspace => w.write_all(b"\\b"),
            CharEscape::FormFeed => w.write_all(b"\\f"),
            CharEscape::LineFeed => w.write_all(b"\\n"),
            CharEscape::CarriageReturn => w.write_all(b"\\r"),
            CharEscape::Tab => w.write_all(b"\\t"),
            CharEscape::AsciiControl(byte) => write!(w, "\\u{byte:04X}"),
        }
    }
}

/// Load an ontology from OBO Graphs JSON.
pub fn load<R: BufRead>(reader: R) -> Result<Model> {
    let doc: GraphDoc = serde_json::from_reader(reader)?;
    let b = Build::new();
    let mut ont: SetOntology<RcStr> = SetOntology::new();

    for graph in &doc.graphs {
        if !graph.id.is_empty() {
            ont.insert(Component::OntologyID(horned_owl::model::OntologyID {
                iri: Some(b.iri(graph.id.clone())),
                viri: None,
            }));
        }
        for node in &graph.nodes {
            let iri = normalize(&node.id);
            if node.node_type == "PROPERTY" {
                ont.insert(Component::DeclareObjectProperty(
                    horned_owl::model::DeclareObjectProperty(b.object_property(iri.clone())),
                ));
            } else {
                ont.insert(Component::DeclareClass(DeclareClass(b.class(iri.clone()))));
            }
            if !node.lbl.is_empty() {
                assert_label(&b, &mut ont, &iri, RDFS_LABEL, &node.lbl);
            }
            if let Some(meta) = &node.meta {
                if let Some(def) = &meta.definition {
                    assert_label(&b, &mut ont, &iri, IAO_DEF, &def.val);
                }
            }
        }
        for edge in &graph.edges {
            let sub = normalize(&edge.sub);
            let obj = normalize(&edge.obj);
            if edge.pred == "is_a" || edge.pred == "rdfs:subClassOf" {
                ont.insert(Component::SubClassOf(SubClassOf {
                    sub: CE::Class(b.class(sub)),
                    sup: CE::Class(b.class(obj)),
                }));
            } else {
                let pred = normalize(&edge.pred);
                ont.insert(Component::SubClassOf(SubClassOf {
                    sub: CE::Class(b.class(sub)),
                    sup: CE::ObjectSomeValuesFrom {
                        ope: OPE::ObjectProperty(b.object_property(pred)),
                        bce: Box::new(CE::Class(b.class(obj))),
                    },
                }));
            }
        }
    }
    Ok(Model::from_parts(ont, default_prefixes()))
}

/// OBO Graphs ids may be full IRIs or OBO CURIEs; normalize to a full IRI.
fn normalize(id: &str) -> String {
    if id.starts_with("http://") || id.starts_with("https://") {
        id.to_string()
    } else {
        expand_id(id)
    }
}

fn assert_label(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, prop: &str, value: &str) {
    ont.insert(Component::AnnotationAssertion(
        horned_owl::model::AnnotationAssertion {
            subject: AnnotationSubject::IRI(b.iri(subj)),
            ann: horned_owl::model::Annotation { ann: Default::default(),
                ap: b.annotation_property(prop),
                av: AnnotationValue::Literal(Literal::Simple {
                    literal: value.to_string(),
                }),
            },
        },
    ));
}

pub(crate) fn literal_text(lit: &Literal<RcStr>) -> String {
    match lit {
        Literal::Simple { literal }
        | Literal::Language { literal, .. }
        | Literal::Datatype { literal, .. } => literal.clone(),
    }
}
