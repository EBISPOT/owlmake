//! Axioms about a set of one member, such as `DisjointClasses(:A :A)`, and expressions
//! that hold such a set.
//!
//! The model has the member once. The syntaxes ask for two of most sets, so the ontology a
//! writer is given has the member twice in each axiom the document is to state: a set of one
//! read back is the same set, and the axiom the same axiom. The disjointness of a class with
//! itself says that the class has no members, so a document without it says something else.
//!
//! That a thing is the same as itself says nothing. A document states it where one that was
//! read did, and not where a command made it by giving the members of a set one name
//! ([`Model::made_of_one`]): there the axiom keeps its one member, and a writer has no more
//! for it than the entry of what it names.

use horned_owl::model::{
    self as m, AnnotatedComponent, ClassExpression as CE, Component as C, DataRange as DR, MutableOntology, RcStr,
};
use horned_owl::visitor::{immutable, mutable};
use std::collections::HashSet;

use crate::model::{Model, Onto};

type Axiom = AnnotatedComponent<RcStr>;

/// Whether the members of a set are one, stated once or more.
pub(crate) fn is_of_one<T: PartialEq>(members: &[T]) -> bool {
    !members.is_empty() && members.windows(2).all(|pair| pair[0] == pair[1])
}

/// The member of a set of one, twice, as `axiom` takes it.
fn both<T: Clone + PartialEq, A>(members: &[T], axiom: impl FnOnce(Vec<T>) -> A) -> Option<A> {
    is_of_one(members).then(|| axiom(vec![members[0].clone(), members[0].clone()]))
}

/// The members of a set, which are in order, each once, but for the member of a set of one
/// that is there twice: that one is stated twice.
pub(crate) fn each_once<T: Clone + PartialEq>(members: &mut Vec<T>) {
    let stated = members.len();
    members.dedup();
    if let (true, [lone]) = (stated > 1, members.as_slice()) {
        members.push(lone.clone());
    }
}

/// `axiom` with the member of its set twice; `None` where it is about no set of one.
pub(crate) fn twice(axiom: &C<RcStr>) -> Option<C<RcStr>> {
    alike_twice(axiom).or_else(|| apart_twice(axiom))
}

/// [`twice`], for an axiom that says of a set that its members are the same.
fn alike_twice(axiom: &C<RcStr>) -> Option<C<RcStr>> {
    match axiom {
        C::EquivalentClasses(ax) => both(&ax.0, m::EquivalentClasses).map(C::from),
        C::EquivalentObjectProperties(ax) => both(&ax.0, m::EquivalentObjectProperties).map(C::from),
        C::EquivalentDataProperties(ax) => both(&ax.0, m::EquivalentDataProperties).map(C::from),
        C::SameIndividual(ax) => both(&ax.0, m::SameIndividual).map(C::from),
        _ => None,
    }
}

/// [`twice`], for an axiom that says of a set that its members are apart.
fn apart_twice(axiom: &C<RcStr>) -> Option<C<RcStr>> {
    match axiom {
        C::DisjointClasses(ax) => both(&ax.0, m::DisjointClasses).map(C::from),
        C::DisjointUnion(ax) => both(&ax.1, |members| m::DisjointUnion(ax.0.clone(), members)).map(C::from),
        C::DisjointObjectProperties(ax) => both(&ax.0, m::DisjointObjectProperties).map(C::from),
        C::DisjointDataProperties(ax) => both(&ax.0, m::DisjointDataProperties).map(C::from),
        C::DifferentIndividuals(ax) => both(&ax.0, m::DifferentIndividuals).map(C::from),
        _ => None,
    }
}

/// `ac` with the member of its set once, where it says of one thing that it is the same as
/// itself; `None` for any other.
pub(crate) fn once(ac: &Axiom) -> Option<Axiom> {
    let mut component = alike_twice(&ac.component)?;
    match &mut component {
        C::EquivalentClasses(ax) => ax.0.truncate(1),
        C::EquivalentObjectProperties(ax) => ax.0.truncate(1),
        C::EquivalentDataProperties(ax) => ax.0.truncate(1),
        C::SameIndividual(ax) => ax.0.truncate(1),
        _ => {}
    }
    let component = crate::io::canonical_component(&component).unwrap_or(component);
    Some(AnnotatedComponent { component, ann: ac.ann.clone() })
}

/// `axiom` with its set-valued operands in canonical order: the member of a set of one twice
/// where `axiom` has it so.
pub(crate) fn in_canonical_order(axiom: &C<RcStr>) -> C<RcStr> {
    let ordered = crate::io::canonical_component(axiom).unwrap_or_else(|| axiom.clone());
    let is_twice = twice(axiom).is_some_and(|twice| twice == *axiom);
    twice(&ordered).filter(|_| is_twice).unwrap_or(ordered)
}

/// Keep in `made`, the [`Model::made_of_one`] of a model, what a command makes of `before`,
/// which is `after` now. `is_new` says that the model did not have `after`.
pub(crate) fn note_made(made: &mut HashSet<Axiom>, before: &Axiom, after: &Axiom, is_new: bool) {
    let Some(after) = once(after) else { return };
    let stated = once(before).is_some_and(|before| !made.remove(&before));
    if stated {
        made.remove(&after);
    } else if is_new {
        made.insert(after);
    }
}

/// `ac` as [`Model::made_of_one`] has it, where it says of one thing that it is the same as
/// itself and has it once, as a command makes such an axiom; `None` for any other.
pub(crate) fn made_with_one(ac: &Axiom) -> Option<Axiom> {
    once(ac).filter(|once| once == ac)
}

/// Have `model` hold `ac`, an axiom that a command makes. One [`made_with_one`] is there for
/// the entry of what it names.
pub(crate) fn make(model: &mut Model, ac: Axiom) {
    let made = made_with_one(&ac);
    let stated = made.as_ref().and_then(|made| twice(&made.component));
    let stated = stated.map(|component| AnnotatedComponent { component, ann: ac.ann.clone() });
    if !stated.is_some_and(|stated| model.ont.i().contains(&stated)) && model.ont.insert(ac) {
        model.made_of_one.extend(made);
    }
}

/// `ont` with each axiom that `other` gives another for as that one; `None` where it
/// gives none.
fn with(ont: &Onto, other: impl Fn(&Axiom) -> Option<C<RcStr>>) -> Option<Onto> {
    let others: Vec<_> =
        ont.iter().filter_map(|ac| Some((ac, other(ac).filter(|component| *component != ac.component)?))).collect();
    if others.is_empty() {
        return None;
    }
    let mut out = ont.clone();
    for (ac, component) in others {
        out.remove(ac);
        out.insert(AnnotatedComponent { component, ann: ac.ann.clone() });
    }
    Some(out)
}

/// What a document states for `ac`, an axiom of `model`, that says of one thing that it is
/// the same as itself: it with the member twice, or once where a command made it.
fn alike(model: &Model, ac: &Axiom) -> Option<C<RcStr>> {
    let twice = alike_twice(&ac.component)?;
    let made = once(ac).filter(|once| model.made_of_one.contains(once));
    Some(made.map_or(twice, |once| once.component))
}

/// The ontology of `model` with the member of each set of one that a document is to state an
/// axiom about twice; `None` where there is none.
pub(crate) fn of_axioms(model: &Model) -> Option<Onto> {
    with(&model.ont, |ac| alike(model, ac).or_else(|| apart_twice(&ac.component)))
}

/// [`of_axioms`], for a document of RDF statements. Two that are the same are stated by a
/// statement of the two, `:A owl:equivalentClass :A`. The axioms that say its members are
/// apart have a node that holds the set, whatever its size.
pub(crate) fn of_statements(model: &Model) -> Option<Onto> {
    with(&model.ont, |ac| alike(model, ac))
}

/// `ont` with the member of every set of one twice, whether an axiom is about the set or an
/// expression holds it, for a file one command of a build hands another. It is read as what
/// the ontology was, so it has the axioms that a document has not, which its companion names
/// ([`made`]), and the set of such an expression as a union of one class, for which a document
/// has the member.
pub(crate) fn handed_on(ont: &Onto) -> Option<Onto> {
    fn lone_class(e: &CE<RcStr>) -> bool {
        matches!(e, CE::ObjectIntersectionOf(members) | CE::ObjectUnionOf(members) if members.len() == 1)
    }
    fn lone_range(e: &DR<RcStr>) -> bool {
        matches!(e, DR::DataIntersectionOf(members) | DR::DataUnionOf(members) if members.len() == 1)
    }

    /// Whether a walk came to an expression with a set of one.
    struct Holds(bool);
    impl immutable::Visit<RcStr> for Holds {
        fn visit_class_expression(&mut self, e: &CE<RcStr>) {
            self.0 |= lone_class(e);
        }
        fn visit_data_range(&mut self, e: &DR<RcStr>) {
            self.0 |= lone_range(e);
        }
    }
    struct Twice;
    impl mutable::VisitMut<RcStr> for Twice {
        fn visit_class_expression(&mut self, e: &mut CE<RcStr>) {
            if lone_class(e) {
                if let CE::ObjectIntersectionOf(members) | CE::ObjectUnionOf(members) = e {
                    members.push(members[0].clone());
                }
            }
        }
        fn visit_data_range(&mut self, e: &mut DR<RcStr>) {
            if lone_range(e) {
                if let DR::DataIntersectionOf(members) | DR::DataUnionOf(members) = e {
                    members.push(members[0].clone());
                }
            }
        }
    }

    with(ont, |ac| {
        let mut walk = immutable::Walk::new(Holds(false));
        walk.component(&ac.component);
        let stated = twice(&ac.component);
        if !walk.into_visit().0 {
            return stated;
        }
        let mut stated = stated.unwrap_or_else(|| ac.component.clone());
        mutable::WalkMut::new(Twice).component(&mut stated);
        Some(stated)
    })
}

/// The axioms of `model` that no document stated ([`Model::made_of_one`]), each as a line of
/// functional syntax, in order.
pub(crate) fn made(model: &Model) -> Vec<String> {
    let mut lines: Vec<String> = model.made_of_one.iter().map(crate::io::owlfunc::render_component_line).collect();
    lines.sort_unstable();
    lines
}

/// Those that [`made`] gave `lines` for, among the axioms of `ont`.
pub(crate) fn made_among(ont: &Onto, lines: &[String]) -> HashSet<Axiom> {
    if lines.is_empty() {
        return HashSet::new();
    }
    let is_made = |ac: &Axiom| lines.binary_search(&crate::io::owlfunc::render_component_line(ac)).is_ok();
    ont.iter().filter_map(once).filter(is_made).collect()
}
