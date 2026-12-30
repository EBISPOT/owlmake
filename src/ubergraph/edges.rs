//! The "redundant" graph: the full entailed closure of existential relations
//! and subclass edges, emitted as direct RDF triples
//! (`subjectClass predicateIRI objectClass`) rather than OWL restrictions.
//!
//! Collapsing each entailed existential restriction to a single direct triple
//! is what makes the graph queryable with plain SPARQL — a consumer follows
//! `part_of` as an edge instead of pattern-matching an `owl:Restriction`. The
//! edges are read straight off owlmake's EL
//! [`Reasoner`](crate::reason::Reasoner), which has already computed the
//! closure; `owl:Thing` and `owl:Nothing` are never edge endpoints.
//!
//! Emitted triples:
//! - `C <property> D` for every entailed `C ⊑ (property some D)` (redundant,
//!   i.e. *all* named `D`, not only the most-specific), `C` itself among them.
//! - `C rdfs:subClassOf D` for every entailed subsumption, **including** the
//!   reflexive `C rdfs:subClassOf C` for every named class.
//!   [`crate::ubergraph::prune`] drops those reflexive edges again when it
//!   reduces the graph, and [`crate::ubergraph::ic`] depends on them: every
//!   class references itself, so no reference count is zero and the logarithms
//!   stay defined. Equivalent classes appear as subsumptions in both
//!   directions.

use std::borrow::Cow;
use std::collections::HashSet;

use horned_owl::model::{AnnotatedComponent, Class, ClassExpression, Component, DeclareClass, RcStr};
use horned_owl::visitor::immutable::{Visit, Walk};

use crate::emulation::Behaviour;
use crate::model::Model;
use crate::reason::Reasoner;
use crate::ubergraph::{iri, IriTriple};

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

/// `model` with the axioms a relation graph follows: all of them, but in a build that follows
/// a release whose graph passes over some. An axiom it passes over it passes over whole, and
/// the classes that one names are classes of the ontology all the same.
pub fn followed(mut model: Model) -> Model {
    if !Behaviour::RelationGraphPassesOverLimits.is_reproduced() {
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

/// Classify `model` for its relation graph. The graph follows a union to what each
/// of its members is: where a limb is an arm or a leg, and an arm and a leg are both
/// part of a body, a limb is part of a body. A class stated with the `only` or
/// at-most-one restriction another is defined by is below that other. It takes nothing
/// from an axiom it does not read whole
/// ([`axioms_read`](crate::reason::whelk::axioms_read)). With `denials` it follows a union
/// to what a "not" denies too: a shore that is next to a river or next to a lake, both
/// water bodies, is next to a water body where a desert is "not next to a water body".
pub fn classify(model: &Model, denials: bool) -> Reasoner {
    classify_read(Cow::Borrowed(model), denials)
}

/// [`classify`], where a `model` that is handed over is freed as soon as it is read.
fn classify_read(model: Cow<'_, Model>, denials: bool) -> Reasoner {
    let read = match crate::reason::whelk::axioms_read(&model) {
        Cow::Borrowed(_) => None,
        Cow::Owned(ont) => Some((Model { ont, ..Model::default() }, crate::reason::whelk::restrictions(&model))),
    };
    match read {
        None => Reasoner::classify_graph(model, Vec::new(), denials),
        Some((read, restrictions)) => {
            drop(model);
            Reasoner::classify_graph(Cow::Owned(read), restrictions, denials)
        }
    }
}

/// The entailed links between the named classes of `model` by the properties of `props`, all
/// of them where it is empty, from its classification ([`classify`]). A reflexive property
/// relates each class an axiom names to itself, and not one that is only declared, as an
/// obsolete term is.
pub fn links(model: &Model, reasoner: &Reasoner, props: &HashSet<String>) -> Vec<IriTriple> {
    only_held(reasoner.materialize_all(props), || crate::reason::whelk::held_classes(model))
}

/// [`links`] of a model nothing else is asked of: it is freed before the links are worked
/// out. They follow its denials too ([`classify`]).
pub fn links_of(model: Model, props: &HashSet<String>) -> Vec<IriTriple> {
    let held = crate::reason::whelk::held_classes(&model);
    only_held(classify_read(Cow::Owned(model), true).materialize_all(props), || held)
}

/// `links` without those of a class to itself that `held` does not name.
fn only_held(mut links: Vec<IriTriple>, held: impl FnOnce() -> HashSet<String>) -> Vec<IriTriple> {
    if links.iter().any(|(c, _, d)| c == d) {
        let held = held();
        links.retain(|(c, _, d)| c != d || held.contains(c));
    }
    links
}

/// Build the redundant graph (property edges + subclass closure) of `model` from
/// its classification ([`classify`]). `props` restricts the object properties
/// materialized over; an empty set materializes over all of them.
pub fn redundant_graph(model: &Model, reasoner: &Reasoner, props: &HashSet<String>) -> Vec<IriTriple> {
    let mut out = links(model, reasoner, props);

    // Subclass closure: every entailed strict subsumption (both directions for
    // equivalents, since `all_subsumptions` returns each entailed pair).
    for (sub, sup) in reasoner.all_subsumptions() {
        out.push((sub, iri::RDFS_SUBCLASS_OF.to_string(), sup));
    }

    // Each named class below itself, an unsatisfiable one included.
    for c in reasoner.named_classes() {
        out.push((c.clone(), iri::RDFS_SUBCLASS_OF.to_string(), c));
    }

    out.sort();
    out.dedup();
    out
}
