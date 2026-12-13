//! The facts `extract-strings --facts` writes: what the root document states
//! about each entity besides declaring it, and what it states about itself.
//!
//! The file is JSON Lines, one fact a line:
//! `{"iri", "section", "property", "value", "lang", "kind"}`, and
//! `"qualifiers"` where the axiom the fact comes from is annotated: those
//! annotations, each `{"property", "value", "lang", "kind"}`, sorted (the
//! references of a definition, say, or the source of a cross-reference).
//!
//! * `annotation` — an annotation assertion on the entity: `property` is the
//!   annotation property, and `value` a literal's text (`kind` `literal`, with
//!   its language tag in `lang`) or an IRI (`kind` `iri`).
//! * `subclass` — a superclass of a class that is an expression;
//!   `equivalent` and `disjoint` — each other member of an equivalence or a
//!   disjointness the entity is a member of, of classes, properties or
//!   datatypes; `disjoint_union` — the classes a class is the disjoint union
//!   of, as one union.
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
//! A named superclass, superproperty or type is not a fact here: it is a
//! parent. An expression is Manchester syntax on one line, each entity by its
//! IRI (`kind` `expression`); a lone entity is its IRI (`kind` `iri`). Facts
//! about an anonymous individual and general class axioms are left out, and
//! so is what an import brings.
//! Lines are sorted, by IRI, section, property and value first, each fact
//! once.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use std::collections::BTreeSet;

use anyhow::Result;
use horned_owl::model::{
    Annotation, AnnotationSubject, AnnotationValue, ClassExpression as CE, Component, DataRange as DR,
    Individual, Literal, ObjectPropertyExpression as OPE, RcStr, SubObjectPropertyExpression,
};
use serde::Serialize;

use crate::io::manchester_write::{object_text, Layout, Names, Object};
use crate::io::natural_order::NaturalOrder;
use crate::model::Model;

/// One line of the facts file. The derived order is the order lines are
/// written in.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Fact {
    iri: String,
    section: &'static str,
    property: String,
    value: String,
    lang: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    qualifiers: Vec<Qualifier>,
}

/// An annotation of the axiom a fact comes from.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord, Clone)]
struct Qualifier {
    property: String,
    value: String,
    lang: String,
    kind: &'static str,
}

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
    order: NaturalOrder,
    /// The annotations of the axiom being read, which each of its facts gets.
    qualifiers: Vec<Qualifier>,
    out: Vec<Fact>,
}

impl Facts {
    fn push(&mut self, iri: &str, section: &'static str, property: &str, value: String, lang: &str, kind: &'static str) {
        self.out.push(Fact {
            iri: iri.to_string(),
            section,
            property: property.to_string(),
            value,
            lang: lang.to_string(),
            kind,
            qualifiers: self.qualifiers.clone(),
        });
    }

    /// An object on one line, runs of spaces made one.
    fn text(&self, object: Object<'_>) -> String {
        one_line(&object_text(object, self.order, &Iris, Layout::OneLine)).trim().to_string()
    }

    /// A class expression as a fact's value: its IRI where it is a class.
    fn class(&mut self, iri: &str, section: &'static str, ce: &CE<RcStr>) {
        match ce {
            CE::Class(c) => self.push(iri, section, "", c.0.to_string(), "", "iri"),
            _ => {
                let text = self.text(Object::Ce(ce));
                self.push(iri, section, "", text, "", "expression");
            }
        }
    }

    /// An object property expression as a fact's value.
    fn property(&mut self, iri: &str, section: &'static str, ope: &OPE<RcStr>) {
        match ope {
            OPE::ObjectProperty(p) => self.push(iri, section, "", p.0.to_string(), "", "iri"),
            OPE::InverseObjectProperty(_) => {
                let text = self.text(Object::Ope(ope));
                self.push(iri, section, "", text, "", "expression");
            }
        }
    }

    /// A data range as a fact's value: its IRI where it is a datatype.
    fn range(&mut self, iri: &str, section: &'static str, dr: &DR<RcStr>) {
        match dr {
            DR::Datatype(d) => self.push(iri, section, "", d.0.to_string(), "", "iri"),
            _ => {
                let text = self.text(Object::Dr(dr));
                self.push(iri, section, "", text, "", "expression");
            }
        }
    }

    /// A literal as a fact's value, with its language tag.
    fn literal(&mut self, iri: &str, section: &'static str, property: &str, l: &Literal<RcStr>) {
        let (value, lang) = literal_parts(l);
        self.push(iri, section, property, value, lang, "literal");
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

    /// Each named member of `members` gets every other member.
    fn among<T>(&mut self, members: &[T], named: impl Fn(&T) -> Option<String>, mut value: impl FnMut(&mut Self, &str, &T)) {
        for (i, member) in members.iter().enumerate() {
            let Some(iri) = named(member) else { continue };
            for (j, other) in members.iter().enumerate() {
                if i != j {
                    value(self, &iri, other);
                }
            }
        }
    }
}

/// A literal's text and language tag.
fn literal_parts(l: &Literal<RcStr>) -> (String, &str) {
    match l {
        Literal::Simple { literal } => (literal.clone(), ""),
        Literal::Language { literal, lang } => (literal.clone(), lang.as_str()),
        Literal::Datatype { literal, .. } => (literal.clone(), ""),
    }
}

/// An axiom's annotations whose values are literals or IRIs, sorted.
fn qualifiers(ann: &BTreeSet<Annotation<RcStr>>) -> Vec<Qualifier> {
    let mut out: Vec<Qualifier> = ann
        .iter()
        .filter_map(|a| {
            let (value, lang, kind) = match &a.av {
                AnnotationValue::Literal(l) => {
                    let (value, lang) = literal_parts(l);
                    (value, lang.to_string(), "literal")
                }
                AnnotationValue::IRI(v) => (v.to_string(), String::new(), "iri"),
                AnnotationValue::AnonymousIndividual(_) => return None,
            };
            Some(Qualifier { property: a.ap.0.to_string(), value, lang, kind })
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

/// Write the facts the root document states to `path`; how many lines.
pub(crate) fn write(model: &Model, path: &Path) -> Result<usize> {
    let facts = gather(model);
    let mut w = BufWriter::new(File::create(path)?);
    for fact in &facts {
        serde_json::to_writer(&mut w, fact)?;
        w.write_all(b"\n")?;
    }
    w.flush()?;
    Ok(facts.len())
}

/// The root document's facts, sorted, each once.
fn gather(model: &Model) -> Vec<Fact> {
    let mut f = Facts { order: model.natural_order(), qualifiers: Vec::new(), out: Vec::new() };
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
            Component::SubClassOf(sc) => {
                if let (CE::Class(sub), false) = (&sc.sub, matches!(sc.sup, CE::Class(_))) {
                    f.class(sub.0.as_ref(), "subclass", &sc.sup);
                }
            }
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
                    let links: Vec<String> = chain.iter().map(|o| f.text(Object::Ope(o))).collect();
                    f.push(p.0.as_ref(), "chain", "", links.join(" o "), "", "expression");
                }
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
            Component::DataPropertyDomain(d) => f.class(d.dp.0.as_ref(), "domain", &d.ce),
            Component::DataPropertyRange(r) => f.range(r.dp.0.as_ref(), "range", &r.dr),
            Component::FunctionalDataProperty(c) => {
                f.push(c.0 .0.as_ref(), "characteristic", "", "functional".to_string(), "", "keyword");
            }
            Component::DatatypeDefinition(d) => f.range(d.kind.0.as_ref(), "equivalent", &d.range),
            // Annotation properties
            Component::AnnotationPropertyDomain(d) => {
                f.push(d.ap.0.as_ref(), "domain", "", d.iri.to_string(), "", "iri");
            }
            Component::AnnotationPropertyRange(r) => {
                f.push(r.ap.0.as_ref(), "range", "", r.iri.to_string(), "", "iri");
            }
            // Individuals
            Component::ClassAssertion(ca) => {
                if let (Some(i), false) = (named_individual(&ca.i), matches!(ca.ce, CE::Class(_))) {
                    f.class(&i, "type", &ca.ce);
                }
            }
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
