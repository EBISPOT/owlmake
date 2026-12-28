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

use crate::model::Model;
use crate::reason::Reasoner;
use crate::ubergraph::{iri, IriTriple};

/// Classify `model` for its relation graph. The graph follows a union to what each
/// of its members is: where a limb is an arm or a leg, and an arm and a leg are both
/// part of a body, a limb is part of a body. A class stated with the `only` or
/// at-most-one restriction another is defined by is below that other. It takes nothing
/// from an axiom it does not read whole
/// ([`axioms_read`](crate::reason::whelk::axioms_read)). With `denials` it follows a union
/// to what a "not" denies too: a shore that is next to a river or next to a lake, both
/// water bodies, is next to a water body where a desert is "not next to a water body".
pub fn classify(model: &Model, denials: bool) -> Reasoner {
    match crate::reason::whelk::axioms_read(model) {
        Cow::Borrowed(_) => Reasoner::classify_graph(model, Vec::new(), denials),
        Cow::Owned(ont) => {
            let restrictions = crate::reason::whelk::restrictions(model);
            Reasoner::classify_graph(&Model { ont, ..Model::default() }, restrictions, denials)
        }
    }
}

/// Build the redundant graph (property edges + subclass closure) of `model` from
/// its classification ([`classify`]). `props` restricts the object properties
/// materialized over; an empty set materializes over all of them.
pub fn redundant_graph(model: &Model, reasoner: &Reasoner, props: &HashSet<String>) -> Vec<IriTriple> {
    let mut out: Vec<IriTriple> = Vec::new();

    // Existential relation edges (full closure). A reflexive property relates each
    // class an axiom names to itself, and not one that is only declared, as an
    // obsolete term is.
    let mut links = reasoner.materialize_all(props);
    if links.iter().any(|(c, _, d)| c == d) {
        let held = crate::reason::whelk::held_classes(model);
        links.retain(|(c, _, d)| c != d || held.contains(c));
    }
    out.extend(links);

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
