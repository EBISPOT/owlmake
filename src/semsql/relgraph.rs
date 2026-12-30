//! The relation graph: every entailed edge between named classes, as a TSV of
//! CURIEs.
//!
//! One row per edge, `subject<TAB>predicate<TAB>object`:
//!
//! * `C P D` for every entailed `C ⊑ (P some D)` — the existential restriction
//!   flattened to a direct edge, which is what makes the graph queryable
//!   without pattern-matching an `owl:Restriction`. The closure is *redundant*:
//!   an edge is recorded under every superproperty of the relation and against
//!   every superclass of the filler, so a query for `part_of some cell` finds a
//!   term related to a *kind* of cell by a *sub*-relation of `part_of`.
//! * `C rdfs:subClassOf D` for every entailed subsumption, equivalence included
//!   (as reciprocal edges) and reflexively, so every class of the ontology is its
//!   own subclass.
//!
//! It is the graph `om ubergraph` makes ([`crate::ubergraph::edges`]), in CURIEs. In a
//! build that follows ODK 1.6, or one before it, it is made from fewer axioms ([`followed`]).
//!
//! Rows are written in sorted order, so the file — and the database built from
//! it — is the same bytes for the same input.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use horned_owl::model::{AnnotatedComponent, Class, ClassExpression, Component, DeclareClass, RcStr};
use horned_owl::visitor::immutable::{Visit, Walk};

use crate::model::Model;
use crate::sssom::release::Release;

/// The OBO namespace, whose terms are written with their own prefix.
const OBO_NS: &str = "http://purl.obolibrary.org/obo/";

/// CURIE-shorten an IRI: the longest matching base in the prefix map wins;
/// failing that, an OBO term is split at its first `_` into prefix and local
/// part; failing that the IRI is written whole, so nothing is silently dropped.
fn curie(ranked: &[(String, String)], iri: &str) -> String {
    for (p, base) in ranked {
        if !base.is_empty() && iri.starts_with(base.as_str()) {
            return format!("{p}:{}", &iri[base.len()..]);
        }
    }
    if let Some(rest) = iri.strip_prefix(OBO_NS) {
        return rest.replacen('_', ":", 1);
    }
    iri.to_string()
}

/// The prefix map the graph is written in: the always-available bindings, then
/// the ontology's own, longest namespace first. `obo` is deliberately left out —
/// an OBO term is written with its own prefix (`CL:0000000`), not as
/// `obo:CL_0000000`.
fn prefix_map(prefixes: &[(String, String)]) -> Vec<(String, String)> {
    let standard: [(&str, &str); 5] = [
        ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
        ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
        ("dc", "http://purl.org/dc/elements/1.1/"),
        ("owl", "http://www.w3.org/2002/07/owl#"),
        ("xsd", "http://www.w3.org/2001/XMLSchema#"),
    ];
    let mut map: Vec<(String, String)> =
        standard.iter().map(|(p, n)| (p.to_string(), n.to_string())).collect();
    for (p, ns) in prefixes.iter().filter(|(p, _)| p != "obo" && p != "prefix") {
        match map.iter_mut().find(|(q, _)| q == p) {
            Some(slot) => slot.1 = ns.clone(),
            None => map.push((p.clone(), ns.clone())),
        }
    }
    map.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    map
}

/// Whether `component` has an `only` or an at-most restriction in it.
fn holds_a_limit(component: &Component<RcStr>) -> bool {
    struct Limits(bool);
    impl Visit<RcStr> for Limits {
        fn visit_class_expression(&mut self, ce: &ClassExpression<RcStr>) {
            self.0 |= matches!(ce, ClassExpression::ObjectAllValuesFrom { .. } | ClassExpression::ObjectMaxCardinality { .. });
        }
    }
    let mut walk = Walk::new(Limits(false));
    walk.component(component);
    walk.into_visit().0
}

/// `model` with the axioms the graph follows in `release`
/// ([`Release::graph_follows_ranges_and_limits`]). An axiom it passes over it passes over
/// whole, and the classes that one names are classes of the ontology all the same.
fn followed(mut model: Model, release: Release) -> Model {
    if release.graph_follows_ranges_and_limits() {
        return model;
    }
    let is_followed = |component: &Component<RcStr>| {
        !matches!(component, Component::ObjectPropertyRange(_)) && !holds_a_limit(component)
    };
    let (mut kept, passed_over): (Vec<_>, Vec<_>) = model.ont.into_iter().partition(|ac| is_followed(&ac.component));
    let named = passed_over.iter().flat_map(|ac| crate::sig::typed_signature(&ac.component));
    let classes = named.filter(|(kind, _)| *kind == crate::sig::kind::CLASS).map(|(_, iri)| iri);
    kept.extend(classes.map(|iri| AnnotatedComponent {
        component: Component::DeclareClass(DeclareClass(Class(model.build.iri(iri)))),
        ann: Default::default(),
    }));
    model.ont = kept.into_iter().collect();
    model
}

/// Write the relation graph of `min_owl` to `out`.
pub fn write_tsv(min_owl: &Path, prefixes: &[(String, String)], out: &Path) -> Result<()> {
    use crate::ubergraph::edges;
    let ranked = prefix_map(prefixes);
    let model = followed(crate::io::load(min_owl)?, Release::current());
    let graph = edges::redundant_graph(&model, &edges::classify(&model, false), &HashSet::new());
    let rows: BTreeSet<String> = graph
        .iter()
        .map(|(s, p, o)| format!("{}\t{}\t{}\n", curie(&ranked, s), curie(&ranked, p), curie(&ranked, o)))
        .collect();
    std::fs::write(out, rows.into_iter().collect::<String>()).with_context(|| format!("writing {}", out.display()))?;
    Ok(())
}
