//! Semantic comparison of ontologies by their annotated-component sets.
//!
//! Used both by the `diff` command and by the round-trip test harness. Two
//! ontologies are considered equal when they contain the same set of
//! logical/annotation components, ignoring ordering and ignoring purely
//! locational metadata (the ontology IRI/version and document IRI) which
//! legitimately varies by serialization source.

use std::collections::BTreeMap;

use horned_owl::model::{AnnotatedComponent, Component, RcStr};

use crate::model::Model;

/// Returns true for components that are document/location metadata rather than
/// ontology content, and therefore should not affect semantic comparison.
fn is_locational(c: &Component<RcStr>) -> bool {
    matches!(c, Component::DocIRI(_) | Component::OntologyID(_))
}

/// The difference between two ontologies: components only in `left` and only in
/// `right`.
pub struct Diff {
    pub only_left: Vec<AnnotatedComponent<RcStr>>,
    pub only_right: Vec<AnnotatedComponent<RcStr>>,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.only_left.is_empty() && self.only_right.is_empty()
    }
}

/// Compute the component-level diff between two models. A component is in both where
/// the two state one axiom ([`crate::identity`]), and is reported as its side states
/// it ([`stated_components`]).
pub fn diff(left: &Model, right: &Model) -> Diff {
    let l = stated_components(left);
    let r = stated_components(right);
    let only = |a: &BTreeMap<_, AnnotatedComponent<RcStr>>, b: &BTreeMap<_, _>| {
        a.iter().filter(|(key, _)| !b.contains_key(*key)).map(|(_, stated)| stated.clone()).collect()
    };
    Diff { only_left: only(&l, &r), only_right: only(&r, &l) }
}

/// The comparable components of a model, each keyed by the form it compares in, to the
/// form the model states it in: every untyped literal typed `xsd:string` where the
/// model's untyped literals are ([`Model::plain_literals_typed`]), and the members of
/// its sets in the order a set is written in.
fn stated_components(model: &Model) -> BTreeMap<AnnotatedComponent<RcStr>, AnnotatedComponent<RcStr>> {
    model
        .ont
        .iter()
        .filter(|ac| !is_locational(&ac.component))
        .map(|ac| {
            let mut stated = match model.plain_literals_typed {
                true => crate::strings::typed(ac).into_owned(),
                false => ac.clone(),
            };
            let key = crate::identity::compared(&stated).into_owned();
            if crate::identity::has_a_set(&stated.component) {
                if let Some(component) = crate::io::canonical_component(&stated.component) {
                    stated.component = component;
                }
            }
            (key, stated)
        })
        .collect()
}

/// The ontology IRI and version IRI of a model, read from its `OntologyID`
/// component (if any). They stay out of [`stated_components`] (so a comparison of
/// ontology content ignores version stamps); the `diff` command reports them
/// separately via [`ontology_id_change`].
pub fn ontology_id(model: &Model) -> (Option<String>, Option<String>) {
    for ac in model.ont.iter() {
        if let Component::OntologyID(id) = &ac.component {
            let iri = id.iri.as_ref().map(|i| i.as_ref().to_string());
            let ver = id.viri.as_ref().map(|i| i.as_ref().to_string());
            return (iri, ver);
        }
    }
    (None, None)
}

/// A human-readable description of ontology IRI / version IRI differences between
/// two models, or `None` if they match. An ontology ID change is a real
/// difference: it re-identifies the ontology the file claims to be.
pub fn ontology_id_change(left: &Model, right: &Model) -> Option<String> {
    let (li, lv) = ontology_id(left);
    let (ri, rv) = ontology_id(right);
    if li == ri && lv == rv {
        return None;
    }
    let mut s = String::new();
    if li != ri {
        s.push_str(&format!(
            "Ontology IRI changed: {} -> {}\n",
            li.as_deref().unwrap_or("(none)"),
            ri.as_deref().unwrap_or("(none)")
        ));
    }
    if lv != rv {
        s.push_str(&format!(
            "Version IRI changed: {} -> {}\n",
            lv.as_deref().unwrap_or("(none)"),
            rv.as_deref().unwrap_or("(none)")
        ));
    }
    Some(s)
}

/// One component as a plain diff report names it, and as the Markdown report
/// orders it: in the functional writer's
/// [`Simple`](horned_owl::io::ofn::writer::Style::Simple) style, every IRI
/// written in full inside angle brackets except the five built-in prefixes,
/// which are written as CURIEs, and the axiom's annotations inside it.
pub fn describe(ac: &AnnotatedComponent<RcStr>) -> String {
    crate::io::owlfunc::render_component_simple(ac)
}

