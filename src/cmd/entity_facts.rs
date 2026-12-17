//! The facts `extract-strings --facts` writes: what the root document states
//! about each entity besides declaring it, and what it states about itself.
//!
//! The file is JSON Lines, one fact a line:
//! `{"iri", "section", "property", "value", "lang", "kind"}`, and
//! `"qualifiers"` where the axiom the fact comes from is annotated: those
//! annotations, each `{"property", "value", "lang", "kind"}`, sorted (the
//! references of a definition, say, or the source of a cross-reference). A
//! literal's datatype is its `"datatype"`, a fact's or a qualifier's, where
//! it has one other than `xsd:string` (which OWL holds a plain literal to
//! have); a fact of an axiom of more than two members has their number in
//! `"members"`.
//!
//! * `annotation` — an annotation assertion on the entity: `property` is the
//!   annotation property, and `value` a literal's text (`kind` `literal`, with
//!   its language tag in `lang`) or an IRI (`kind` `iri`).
//! * `subclass` — a superclass of a class that is an expression;
//!   `equivalent` and `disjoint` — each other member of an equivalence or a
//!   disjointness the entity is a member of, of classes, properties or
//!   datatypes (an `AllDisjointClasses` of three or more has `members`);
//!   `disjoint_union` — the classes a class is the disjoint union of, as one
//!   union.
//! * `domain`, `range` and `inverse` of a property; `characteristic` — one of
//!   `functional`, `inverse functional`, `transitive`, `symmetric`,
//!   `asymmetric`, `reflexive` and `irreflexive` (`kind` `keyword`); `chain` —
//!   the chain of properties a property is implied by (`p o q`);
//!   `subproperty` — a superproperty that is an inverse.
//! * `type` — a type of an individual that is an expression; `same` and
//!   `different` — the individuals it is said to be or not to be; `fact` and
//!   `negative_fact` — what it is related to by an object property (`kind`
//!   `iri`) or a data property (`kind` `literal`), the property in `property`.
//! * `ontology` — an annotation of the ontology itself, whose IRI the line
//!   has; `version` — its version IRI; `import` — what it imports.
//!
//! * `parent` — a named superclass, superproperty or type whose axiom is
//!   annotated, `property` saying which (`rdfs:subClassOf`,
//!   `rdfs:subPropertyOf`, `rdf:type`), with the annotations as its
//!   qualifiers.
//!
//! Any other named superclass, superproperty or type is not a fact here: it
//! is a parent, as the hierarchy has it. An expression is Manchester syntax on one line, each entity by its
//! IRI (`kind` `expression`), or with `--structured-expressions`, its JSON tree.
//! A lone entity is its IRI (`kind` `iri`). Facts
//! about an anonymous individual and general class axioms are left out, and
//! so is what an import brings.
//! Lines are sorted, by IRI, section, property and value first, each fact
//! once.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use std::collections::{BTreeSet, HashSet};

use anyhow::Result;
use horned_owl::model::{
    Annotation, AnnotationSubject, AnnotationValue, ClassExpression as CE, Component, DataRange as DR,
    Individual, Literal, ObjectPropertyExpression as OPE, RcStr, SubObjectPropertyExpression,
};
use serde::Serialize;

use crate::io::manchester_write::{object_text, Layout, Names, Object};
use crate::io::natural_order::NaturalOrder;
use crate::model::Model;

mod expression;

/// String-valued facts retain their lexical form. A structured expression
/// is carried as an object in the same JSON Lines value field.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(untagged)]
enum FactValue {
    Text(String),
    Expression(Box<expression::Node>),
}

impl From<String> for FactValue {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

/// One line of the facts file. The derived order is the order lines are
/// written in.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Fact {
    iri: String,
    section: &'static str,
    property: String,
    value: FactValue,
    lang: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    datatype: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "is_zero")]
    members: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    qualifiers: Vec<Qualifier>,
}

/// An annotation of the axiom a fact comes from.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord, Clone)]
struct Qualifier {
    property: String,
    value: String,
    lang: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    datatype: String,
    kind: &'static str,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS_SUBCLASS_OF: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const RDFS_SUBPROPERTY_OF: &str = "http://www.w3.org/2000/01/rdf-schema#subPropertyOf";

/// Entities named by their IRIs, bare, inside an expression.
struct Iris;

impl Names for Iris {
    fn entity(&self, iri: &str) -> String {
        iri.to_string()
    }

    fn iri(&self, iri: &str) -> String {
        iri.to_string()
    }
}

/// What the facts are gathered into, and how an object is written.
struct Facts {
    structured: bool,
    order: NaturalOrder,
    /// The annotations of the axiom being read, which each of its facts gets.
    qualifiers: Vec<Qualifier>,
    /// How many members the axiom being read has, where it has more than two.
    members: usize,
    out: Vec<Fact>,
}

impl Facts {
    fn push(
        &mut self, iri: &str, section: &'static str, property: &str, value: impl Into<FactValue>, lang: &str, kind: &'static str,
    ) {
        self.push_typed(iri, section, property, value, lang, "", kind);
    }

    /// A fact whose value may be a literal of a datatype.
    #[allow(clippy::too_many_arguments)]
    fn push_typed(
        &mut self,
        iri: &str,
        section: &'static str,
        property: &str,
        value: impl Into<FactValue>,
        lang: &str,
        datatype: &str,
        kind: &'static str,
    ) {
        self.out.push(Fact {
            iri: iri.to_string(),
            section,
            property: property.to_string(),
            value: value.into(),
            lang: lang.to_string(),
            datatype: datatype.to_string(),
            kind,
            members: self.members,
            qualifiers: self.qualifiers.clone(),
        });
    }

    /// A named parent whose axiom is annotated; the others are the
    /// hierarchy's.
    fn parent(&mut self, iri: &str, property: &str, parent: &str) {
        if !self.qualifiers.is_empty() {
            self.push(iri, "parent", property, parent.to_string(), "", "iri");
        }
    }

    /// An object on one line, runs of spaces made one.
    fn text(&self, object: Object<'_>) -> String {
        one_line(&object_text(object, self.order, &Iris, Layout::OneLine)).trim().to_string()
    }

    fn expression(
        &mut self,
        iri: &str,
        section: &'static str,
        text: impl FnOnce(&Self) -> String,
        tree: impl FnOnce(NaturalOrder) -> expression::Node,
    ) {
        let value = if self.structured {
            FactValue::Expression(Box::new(tree(self.order)))
        } else {
            FactValue::Text(text(self))
        };
        self.push(iri, section, "", value, "", "expression");
    }

    /// A class expression as a fact's value: its IRI where it is a class.
    fn class(&mut self, iri: &str, section: &'static str, ce: &CE<RcStr>) {
        match ce {
            CE::Class(c) => self.push(iri, section, "", c.0.to_string(), "", "iri"),
            _ => {
                self.expression(iri, section, |f| f.text(Object::Ce(ce)), |order| expression::class(ce, order));
            }
        }
    }

    /// An object property expression as a fact's value.
    fn property(&mut self, iri: &str, section: &'static str, ope: &OPE<RcStr>) {
        match ope {
            OPE::ObjectProperty(p) => self.push(iri, section, "", p.0.to_string(), "", "iri"),
            OPE::InverseObjectProperty(_) => {
                self.expression(iri, section, |f| f.text(Object::Ope(ope)), |_| expression::property(ope));
            }
        }
    }

    /// A data range as a fact's value: its IRI where it is a datatype.
    fn range(&mut self, iri: &str, section: &'static str, dr: &DR<RcStr>) {
        match dr {
            DR::Datatype(d) => self.push(iri, section, "", d.0.to_string(), "", "iri"),
            _ => {
                self.expression(iri, section, |f| f.text(Object::Dr(dr)), |order| expression::range(dr, order));
            }
        }
    }

    /// A literal as a fact's value, with its language tag or datatype.
    fn literal(&mut self, iri: &str, section: &'static str, property: &str, l: &Literal<RcStr>) {
        let (value, lang, datatype) = literal_parts(l);
        self.push_typed(iri, section, property, value, lang, datatype, "literal");
    }

    /// An annotation's value on `iri`: a literal or an IRI; an anonymous
    /// individual is none.
    fn annotation(&mut self, iri: &str, section: &'static str, property: &str, value: &AnnotationValue<RcStr>) {
        match value {
            AnnotationValue::Literal(l) => self.literal(iri, section, property, l),
            AnnotationValue::IRI(v) => self.push(iri, section, property, v.to_string(), "", "iri"),
            AnnotationValue::AnonymousIndividual(_) => {}
        }
    }

    /// Each named member of `members` gets every other member; of more than
    /// two, with their number.
    fn among<T>(&mut self, members: &[T], named: impl Fn(&T) -> Option<String>, mut value: impl FnMut(&mut Self, &str, &T)) {
        self.members = if members.len() > 2 { members.len() } else { 0 };
        for (i, member) in members.iter().enumerate() {
            let Some(iri) = named(member) else { continue };
            for (j, other) in members.iter().enumerate() {
                if i != j {
                    value(self, &iri, other);
                }
            }
        }
        self.members = 0;
    }
}

/// A literal's text, language tag and datatype: none of a plain literal, as
/// of one of `xsd:string`, which OWL holds to be the same.
fn literal_parts(l: &Literal<RcStr>) -> (String, &str, &str) {
    match l {
        Literal::Simple { literal } => (literal.clone(), "", ""),
        Literal::Language { literal, lang } => (literal.clone(), lang.as_str(), ""),
        Literal::Datatype { literal, datatype_iri } => {
            let datatype: &str = datatype_iri.as_ref();
            (literal.clone(), "", if datatype == XSD_STRING { "" } else { datatype })
        }
    }
}

/// An axiom's annotations whose values are literals or IRIs, sorted.
fn qualifiers(ann: &BTreeSet<Annotation<RcStr>>) -> Vec<Qualifier> {
    let mut out: Vec<Qualifier> = ann
        .iter()
        .filter_map(|a| {
            let (value, lang, datatype, kind) = match &a.av {
                AnnotationValue::Literal(l) => {
                    let (value, lang, datatype) = literal_parts(l);
                    (value, lang.to_string(), datatype.to_string(), "literal")
                }
                AnnotationValue::IRI(v) => (v.to_string(), String::new(), String::new(), "iri"),
                AnnotationValue::AnonymousIndividual(_) => return None,
            };
            Some(Qualifier { property: a.ap.0.to_string(), value, lang, datatype, kind })
        })
        .collect();
    out.sort();
    out
}

/// The IRI of a named object property.
fn named_property(ope: &OPE<RcStr>) -> Option<String> {
    match ope {
        OPE::ObjectProperty(p) => Some(p.0.to_string()),
        OPE::InverseObjectProperty(_) => None,
    }
}

/// The IRI of a named class.
fn named_class(ce: &CE<RcStr>) -> Option<String> {
    match ce {
        CE::Class(c) => Some(c.0.to_string()),
        _ => None,
    }
}

/// The IRI of a named individual.
fn named_individual(i: &Individual<RcStr>) -> Option<String> {
    match i {
        Individual::Named(n) => Some(n.0.to_string()),
        Individual::Anonymous(_) => None,
    }
}

#[derive(Serialize)]
struct Status {
    declared_entities: usize,
    skipped: bool,
    release: Option<String>,
}

impl Status {
    /// Count declared IRIs in the root document. The version IRI identifies
    /// its release, or its first versionInfo value in lexical order.
    fn of(model: &Model, max_entities: Option<usize>) -> Self {
        let mut declared = HashSet::new();
        let mut version_iri = None;
        let mut version_info: Option<&str> = None;
        for ac in model.ont.iter().filter(|ac| !model.imported_components.contains(*ac)) {
            if let Some((_, iri)) = crate::io::entities::declaration(&ac.component) {
                declared.insert(iri);
            }
            match &ac.component {
                Component::OntologyID(id) => version_iri = id.viri.as_ref().map(|v| v.as_ref()),
                Component::OntologyAnnotation(a) if a.0.ap.0.as_ref() == "http://www.w3.org/2002/07/owl#versionInfo" => {
                    let value = match &a.0.av {
                        AnnotationValue::Literal(literal) => literal.literal().as_str(),
                        AnnotationValue::IRI(iri) => iri.as_ref(),
                        AnnotationValue::AnonymousIndividual(_) => continue,
                    };
                    if !value.is_empty() && version_info.is_none_or(|old| value < old) {
                        version_info = Some(value);
                    }
                }
                _ => {}
            }
        }
        let declared_entities = declared.len();
        Self {
            declared_entities,
            skipped: max_entities.is_some_and(|max| declared_entities > max),
            release: version_iri.or(version_info).map(str::to_owned),
        }
    }
}

/// Write the status before collecting facts, so the root's metadata is
/// available even when its facts file could not be written.
pub(crate) fn write(
    model: &Model,
    path: Option<&Path>,
    structured: bool,
    max_entities: Option<usize>,
    status_path: Option<&Path>,
) -> Result<Option<usize>> {
    let status = (max_entities.is_some() || status_path.is_some()).then(|| Status::of(model, max_entities));
    if let (Some(path), Some(status)) = (status_path, &status) {
        serde_json::to_writer(File::create(path)?, status)?;
    }
    let Some(path) = path else { return Ok(None) };
    let facts = if let Some(s) = status.as_ref().filter(|s| s.skipped) {
        status!("extract-strings: skipping facts for {} declared entities", s.declared_entities);
        Vec::new()
    } else {
        gather(model, structured)
    };
    let mut w = BufWriter::new(File::create(path)?);
    for fact in &facts {
        serde_json::to_writer(&mut w, fact)?;
        w.write_all(b"\n")?;
    }
    w.flush()?;
    Ok(Some(facts.len()))
}

/// The root document's facts, sorted, each once.
fn gather(model: &Model, structured: bool) -> Vec<Fact> {
    let mut f = Facts { structured, order: model.natural_order(), qualifiers: Vec::new(), members: 0, out: Vec::new() };
    let root = || model.ont.iter().filter(|ac| !model.imported_components.contains(*ac));
    let ontology = root()
        .find_map(|ac| match &ac.component {
            Component::OntologyID(id) => id.iri.as_ref().map(|i| i.to_string()),
            _ => None,
        })
        .unwrap_or_default();
    for ac in root() {
        f.qualifiers = qualifiers(&ac.ann);
        match &ac.component {
            Component::AnnotationAssertion(aa) => {
                if let AnnotationSubject::IRI(subject) = &aa.subject {
                    f.annotation(subject.as_ref(), "annotation", aa.ann.ap.0.as_ref(), &aa.ann.av);
                }
            }
            Component::OntologyAnnotation(a) if !ontology.is_empty() => {
                f.annotation(&ontology, "ontology", a.0.ap.0.as_ref(), &a.0.av);
            }
            Component::OntologyID(id) => {
                if let (Some(iri), Some(viri)) = (&id.iri, &id.viri) {
                    f.push(iri.as_ref(), "version", "", viri.to_string(), "", "iri");
                }
            }
            Component::Import(i) if !ontology.is_empty() => {
                f.push(&ontology, "import", "", i.0.to_string(), "", "iri");
            }
            // Classes
            Component::SubClassOf(sc) => match (&sc.sub, &sc.sup) {
                (CE::Class(sub), CE::Class(sup)) => f.parent(sub.0.as_ref(), RDFS_SUBCLASS_OF, sup.0.as_ref()),
                (CE::Class(sub), sup) => f.class(sub.0.as_ref(), "subclass", sup),
                _ => {}
            },
            Component::EquivalentClasses(e) => {
                f.among(&e.0, named_class, |f, iri, other| f.class(iri, "equivalent", other));
            }
            Component::DisjointClasses(d) => {
                f.among(&d.0, named_class, |f, iri, other| f.class(iri, "disjoint", other));
            }
            Component::DisjointUnion(du) => {
                let union = CE::ObjectUnionOf(du.1.clone());
                f.class(du.0 .0.as_ref(), "disjoint_union", &union);
            }
            // Object properties
            Component::SubObjectPropertyOf(sp) => match (&sp.sub, &sp.sup) {
                (SubObjectPropertyExpression::ObjectPropertyChain(chain), OPE::ObjectProperty(p)) => {
                    f.expression(
                        p.0.as_ref(), "chain",
                        |f| chain.iter().map(|o| f.text(Object::Ope(o))).collect::<Vec<_>>().join(" o "),
                        |_| expression::chain(chain),
                    );
                }
                (
                    SubObjectPropertyExpression::ObjectPropertyExpression(OPE::ObjectProperty(p)),
                    OPE::ObjectProperty(sup),
                ) => f.parent(p.0.as_ref(), RDFS_SUBPROPERTY_OF, sup.0.as_ref()),
                (
                    SubObjectPropertyExpression::ObjectPropertyExpression(OPE::ObjectProperty(p)),
                    sup @ OPE::InverseObjectProperty(_),
                ) => f.property(p.0.as_ref(), "subproperty", sup),
                _ => {}
            },
            Component::EquivalentObjectProperties(e) => {
                f.among(&e.0, named_property, |f, iri, other| f.property(iri, "equivalent", other));
            }
            Component::DisjointObjectProperties(d) => {
                f.among(&d.0, named_property, |f, iri, other| f.property(iri, "disjoint", other));
            }
            Component::InverseObjectProperties(inv) => {
                let pair = [inv.0.clone(), inv.1.clone()];
                f.among(&pair, named_property, |f, iri, other| f.property(iri, "inverse", other));
            }
            Component::ObjectPropertyDomain(d) => {
                if let Some(p) = named_property(&d.ope) {
                    f.class(&p, "domain", &d.ce);
                }
            }
            Component::ObjectPropertyRange(r) => {
                if let Some(p) = named_property(&r.ope) {
                    f.class(&p, "range", &r.ce);
                }
            }
            Component::FunctionalObjectProperty(c) => characteristic(&mut f, &c.0, "functional"),
            Component::InverseFunctionalObjectProperty(c) => characteristic(&mut f, &c.0, "inverse functional"),
            Component::TransitiveObjectProperty(c) => characteristic(&mut f, &c.0, "transitive"),
            Component::SymmetricObjectProperty(c) => characteristic(&mut f, &c.0, "symmetric"),
            Component::AsymmetricObjectProperty(c) => characteristic(&mut f, &c.0, "asymmetric"),
            Component::ReflexiveObjectProperty(c) => characteristic(&mut f, &c.0, "reflexive"),
            Component::IrreflexiveObjectProperty(c) => characteristic(&mut f, &c.0, "irreflexive"),
            // Data properties
            Component::EquivalentDataProperties(e) => {
                f.among(&e.0, |p| Some(p.0.to_string()), |f, iri, other| {
                    f.push(iri, "equivalent", "", other.0.to_string(), "", "iri")
                });
            }
            Component::DisjointDataProperties(d) => {
                f.among(&d.0, |p| Some(p.0.to_string()), |f, iri, other| {
                    f.push(iri, "disjoint", "", other.0.to_string(), "", "iri")
                });
            }
            Component::SubDataPropertyOf(sp) => f.parent(sp.sub.0.as_ref(), RDFS_SUBPROPERTY_OF, sp.sup.0.as_ref()),
            Component::DataPropertyDomain(d) => f.class(d.dp.0.as_ref(), "domain", &d.ce),
            Component::DataPropertyRange(r) => f.range(r.dp.0.as_ref(), "range", &r.dr),
            Component::FunctionalDataProperty(c) => {
                f.push(c.0 .0.as_ref(), "characteristic", "", "functional".to_string(), "", "keyword");
            }
            Component::DatatypeDefinition(d) => f.range(d.kind.0.as_ref(), "equivalent", &d.range),
            // Annotation properties
            Component::SubAnnotationPropertyOf(sp) => {
                f.parent(sp.sub.0.as_ref(), RDFS_SUBPROPERTY_OF, sp.sup.0.as_ref())
            }
            Component::AnnotationPropertyDomain(d) => {
                f.push(d.ap.0.as_ref(), "domain", "", d.iri.to_string(), "", "iri");
            }
            Component::AnnotationPropertyRange(r) => {
                f.push(r.ap.0.as_ref(), "range", "", r.iri.to_string(), "", "iri");
            }
            // Individuals
            Component::ClassAssertion(ca) => match (named_individual(&ca.i), &ca.ce) {
                (Some(i), CE::Class(c)) => f.parent(&i, RDF_TYPE, c.0.as_ref()),
                (Some(i), ce) => f.class(&i, "type", ce),
                _ => {}
            },
            Component::SameIndividual(s) => {
                f.among(&s.0, named_individual, |f, iri, other| individual(f, iri, "same", "", other));
            }
            Component::DifferentIndividuals(d) => {
                f.among(&d.0, named_individual, |f, iri, other| {
                    individual(f, iri, "different", "", other)
                });
            }
            Component::ObjectPropertyAssertion(a) => object_fact(&mut f, "fact", &a.ope, &a.from, &a.to),
            Component::NegativeObjectPropertyAssertion(a) => {
                object_fact(&mut f, "negative_fact", &a.ope, &a.from, &a.to)
            }
            Component::DataPropertyAssertion(a) => {
                if let Some(from) = named_individual(&a.from) {
                    f.literal(&from, "fact", a.dp.0.as_ref(), &a.to);
                }
            }
            Component::NegativeDataPropertyAssertion(a) => {
                if let Some(from) = named_individual(&a.from) {
                    f.literal(&from, "negative_fact", a.dp.0.as_ref(), &a.to);
                }
            }
            _ => {}
        }
    }
    f.qualifiers.clear();
    if !ontology.is_empty() {
        for import in &model.inlined_imports {
            f.push(&ontology, "import", "", import.clone(), "", "iri");
        }
    }
    let mut out = f.out;
    out.sort();
    out.dedup();
    out
}

/// A characteristic of a named object property.
fn characteristic(f: &mut Facts, ope: &OPE<RcStr>, which: &str) {
    if let Some(p) = named_property(ope) {
        f.push(&p, "characteristic", "", which.to_string(), "", "keyword");
    }
}

/// A named individual as a fact's value.
fn individual(f: &mut Facts, iri: &str, section: &'static str, property: &str, i: &Individual<RcStr>) {
    if let Some(other) = named_individual(i) {
        f.push(iri, section, property, other, "", "iri");
    }
}

/// An object property assertion between named individuals, as a fact of the
/// one the property goes from: of `to` where the assertion is of an inverse.
fn object_fact(f: &mut Facts, section: &'static str, ope: &OPE<RcStr>, from: &Individual<RcStr>, to: &Individual<RcStr>) {
    let (p, from, to) = match ope {
        OPE::ObjectProperty(p) => (p, from, to),
        OPE::InverseObjectProperty(p) => (p, to, from),
    };
    if let Some(from) = named_individual(from) {
        individual(f, &from, section, p.0.as_ref(), to);
    }
}

/// Line breaks removed and runs of spaces made one.
fn one_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        match c {
            '\n' | '\r' => {}
            ' ' => {
                if !space {
                    out.push(' ');
                }
                space = true;
            }
            _ => {
                out.push(c);
                space = false;
            }
        }
    }
    out
}
