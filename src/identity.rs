//! When two axioms are one.
//!
//! The model keeps an axiom as its document states it. Two axioms are one where they
//! differ in nothing but
//!
//! * the order the members of a set are stated in, or how often one is stated: the
//!   operands of an expression, the members of an axiom about several things at once,
//!   the two properties of an inverse-properties axiom, a key's properties, the atoms
//!   of a rule's body and those of its head;
//! * the typing of a string ([`crate::strings`]).
//!
//! An ontology holds one of them, the first it is given ([`Held`]). Which one that is
//! shows in a rule: the order its atoms are written in goes by the order it states
//! them in.

use std::borrow::Cow;
use std::mem::discriminant;

use horned_owl::model::{
    AnnotatedComponent, Atom, ClassExpression, Component, DataProperty, DataRange, FacetRestriction, Individual,
    Literal, MutableOntology, ObjectPropertyExpression, Ontology, RcStr,
};
use horned_owl::visitor::immutable::{Visit, Walk};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::io::stated_order::{StatedOrder, Twins};
use crate::model::Onto;
use crate::strings;

type Axiom = AnnotatedComponent<RcStr>;

/// Whether a walk came to a set of more than one member.
struct Several(bool);

impl Visit<RcStr> for Several {
    fn visit_class_expression_vec(&mut self, v: &Vec<ClassExpression<RcStr>>) {
        self.0 |= v.len() > 1;
    }
    fn visit_object_property_expression_vec(&mut self, v: &Vec<ObjectPropertyExpression<RcStr>>) {
        self.0 |= v.len() > 1;
    }
    fn visit_data_property_vec(&mut self, v: &Vec<DataProperty<RcStr>>) {
        self.0 |= v.len() > 1;
    }
    fn visit_data_range_vec(&mut self, v: &Vec<DataRange<RcStr>>) {
        self.0 |= v.len() > 1;
    }
    fn visit_individual_vec(&mut self, v: &Vec<Individual<RcStr>>) {
        self.0 |= v.len() > 1;
    }
    fn visit_literal_vec(&mut self, v: &Vec<Literal<RcStr>>) {
        self.0 |= v.len() > 1;
    }
    fn visit_facet_restriction_vec(&mut self, v: &Vec<FacetRestriction<RcStr>>) {
        self.0 |= v.len() > 1;
    }
    fn visit_atom_vec(&mut self, v: &Vec<Atom<RcStr>>) {
        self.0 |= v.len() > 1;
    }
}

/// Whether `c` has a set whose members could be stated in another order.
pub(crate) fn has_a_set(c: &Component<RcStr>) -> bool {
    match c {
        Component::InverseObjectProperties(_) => true,
        Component::HasKey(key) if key.vpe.len() > 1 => true,
        _ => {
            let mut walk = Walk::new(Several(false));
            walk.component(c);
            walk.into_visit().0
        }
    }
}

/// `c` with the members of its sets in one order, each once, where it has them
/// otherwise.
fn in_one_order(c: &Component<RcStr>) -> Option<Component<RcStr>> {
    if !has_a_set(c) {
        return None;
    }
    let mut ordered = crate::io::canonical_component(c)?;
    if let Component::Rule(rule) = &mut ordered {
        rule.head.sort();
        rule.body.sort();
    }
    (ordered != *c).then_some(ordered)
}

/// The form in which `ac` is compared: two axioms are one where this is the same.
pub(crate) fn compared(ac: &Axiom) -> Cow<'_, Axiom> {
    let form = match strings::untyped(ac) {
        Cow::Owned(_) if strings::reorders(ac) => Cow::Borrowed(ac),
        form => form,
    };
    match in_one_order(&form.component) {
        Some(component) => Cow::Owned(Axiom { component, ann: form.ann.clone() }),
        None => form,
    }
}

/// Which axiom of an ontology, or of a set of axioms, another is one with.
///
/// It is made of the axioms there are, and told of each that comes or goes.
#[derive(Default)]
pub(crate) struct Held {
    /// Each axiom that does not have the form it is compared in, by that form.
    by_form: FxHashMap<Axiom, Axiom>,
}

impl Held {
    pub(crate) fn of<'a>(axioms: impl IntoIterator<Item = &'a Axiom>) -> Self {
        let mut held = Held::default();
        for ac in axioms {
            if let Cow::Owned(form) = compared(ac) {
                held.by_form.insert(form, ac.clone());
            }
        }
        held
    }

    /// Of the axioms of `ont`, those that one of `others` could be one with and state
    /// otherwise: the ones of its kind, where it has a set, or a string that `ont` may
    /// type. Where none of `others` has either, `ont` is not gone through.
    pub(crate) fn beside(ont: &Onto, others: &[Axiom]) -> Self {
        let otherwise = |ac: &&Axiom| has_a_set(&ac.component) || strings::has_untyped(ac);
        let kinds: FxHashSet<_> = others.iter().filter(otherwise).map(|ac| discriminant(&ac.component)).collect();
        match kinds.is_empty() {
            true => Held::default(),
            false => Held::of(ont.iter().filter(|ac| kinds.contains(&discriminant(&ac.component)))),
        }
    }

    /// The axiom `ac` is one with, of those `there` says there are.
    pub(crate) fn find<'a>(&'a self, ac: &'a Axiom, there: impl Fn(&Axiom) -> bool) -> Option<Cow<'a, Axiom>> {
        if there(ac) {
            return Some(Cow::Borrowed(ac));
        }
        let form = compared(ac);
        if let Some(held) = self.by_form.get(&*form) {
            return Some(Cow::Borrowed(held));
        }
        match form {
            Cow::Owned(form) if there(&form) => Some(Cow::Owned(form)),
            _ => None,
        }
    }

    /// Add `ac` to `ont`, whose axioms these are, unless it holds it. Returns whether
    /// it was added.
    pub(crate) fn insert(&mut self, ont: &mut Onto, ac: Axiom) -> bool {
        match compared(&ac) {
            Cow::Borrowed(_) if self.by_form.contains_key(&ac) => return false,
            Cow::Borrowed(_) => {}
            Cow::Owned(form) if ont.i().contains(&form) || self.by_form.contains_key(&form) => return false,
            Cow::Owned(form) => {
                self.by_form.insert(form, ac.clone());
            }
        }
        ont.insert(ac)
    }

    /// Take the axiom `ac` is one with out of `ont`, whose axioms these are. Returns
    /// whether there was one.
    pub(crate) fn remove(&mut self, ont: &mut Onto, ac: &Axiom) -> bool {
        let Some(held) = self.find(ac, |ac| ont.i().contains(ac)).map(Cow::into_owned) else { return false };
        self.by_form.remove(&*compared(&held));
        ont.remove(&held)
    }
}

/// The axioms a document states, taken in the order it states them.
#[derive(Default)]
pub(crate) struct Stated {
    ont: Onto,
    held: Held,
    twins: Twins,
}

impl Stated {
    /// The ontology, and the order of its axioms that no other has.
    pub(crate) fn into_parts(self) -> (Onto, StatedOrder) {
        (self.ont, self.twins.order())
    }
}

impl IntoIterator for Stated {
    type Item = Axiom;
    type IntoIter = <Onto as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        self.ont.into_iter()
    }
}

impl Ontology<RcStr> for Stated {
    type ComponentIter<'c> = <Onto as Ontology<RcStr>>::ComponentIter<'c>;

    fn iter(&self) -> Self::ComponentIter<'_> {
        self.ont.iter()
    }
}

impl MutableOntology<RcStr> for Stated {
    fn insert<AA: Into<Axiom>>(&mut self, ac: AA) -> bool {
        let ac = strings::one_of_each(ac.into());
        let Stated { ont, held, twins } = self;
        twins.note(&ac, |ac| held.find(ac, |ac| ont.i().contains(ac)).is_some());
        held.insert(ont, ac)
    }

    fn take(&mut self, ac: &Axiom) -> Option<Axiom> {
        let held = self.held.find(ac, |ac| self.ont.i().contains(ac))?.into_owned();
        self.held.remove(&mut self.ont, &held);
        Some(held)
    }
}

/// The statements of a document, taken as it makes them.
#[derive(Default)]
pub(crate) struct Taken {
    pub(crate) stated: Stated,
    /// The untyped form of every one taken that types a string.
    typed: FxHashSet<Axiom>,
}

impl Taken {
    /// Take `ac`, unless one taken before is the same but for the typing of its strings.
    pub(crate) fn take(&mut self, ac: Axiom) {
        let untyped = match strings::untyped(&ac) {
            Cow::Borrowed(_) => None,
            Cow::Owned(untyped) => Some(untyped),
        };
        if !self.typed.is_empty() && self.typed.contains(untyped.as_ref().unwrap_or(&ac)) {
            return;
        }
        if let Some(untyped) = untyped {
            if let Some(stated) = self.stated.take(&untyped) {
                self.stated.insert(stated);
                return;
            }
            self.typed.insert(untyped);
        }
        self.stated.insert(ac);
    }
}

/// Leave one of each axiom `ont` holds.
pub(crate) fn one_of_each(ont: &mut Onto) {
    let mut held = Held::default();
    let mut again: Vec<Axiom> = Vec::new();
    for ac in ont.iter() {
        if let Cow::Owned(form) = compared(ac) {
            if ont.i().contains(&form) || held.by_form.insert(form, ac.clone()).is_some() {
                again.push(ac.clone());
            }
        }
    }
    for ac in again {
        ont.remove(&ac);
    }
}

#[cfg(test)]
mod tests {
    use horned_owl::model::HigherKinded;

    use super::*;

    /// The axioms of a functional-syntax document of `axioms`, one to a line, in the
    /// order it states them.
    fn axioms(axioms: &str) -> Vec<Axiom> {
        axioms
            .lines()
            .map(|axiom| {
                let document = format!(
                    "Prefix(:=<http://example.org/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
                     Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\nOntology(<http://example.org/o>\n{}\n)",
                    axiom.trim()
                );
                let model = crate::io::load_from(document.as_bytes(), crate::io::Format::Functional).unwrap();
                let mut stated = model.ont.iter().filter(|ac| !ac.is_meta());
                let one = stated.next().unwrap().clone();
                assert!(stated.next().is_none(), "{axiom}");
                one
            })
            .collect()
    }

    const PAIRS: &str = "EquivalentClasses(:A :B ObjectUnionOf(:C :D))
        EquivalentClasses(ObjectUnionOf(:D :C) :B :A)
        DisjointUnion(:A :B :C)
        DisjointUnion(:A :C :B)
        HasKey(:A (:p :q) (:d :e))
        HasKey(:A (:q :p) (:e :d))
        SameIndividual(:i :j)
        SameIndividual(:j :i)
        InverseObjectProperties(:p :q)
        InverseObjectProperties(:q :p)
        SubClassOf(:A ObjectOneOf(:i :j))
        SubClassOf(:A ObjectOneOf(:j :i :j))
        DataPropertyRange(:d DataOneOf(\"a\" \"b\"))
        DataPropertyRange(:d DataOneOf(\"b\" \"a\"))
        DLSafeRule(Body(ClassAtom(:A Variable(:x)) ClassAtom(:B Variable(:x))) Head(ClassAtom(ObjectUnionOf(:C :D) Variable(:x))))
        DLSafeRule(Body(ClassAtom(:B Variable(:x)) ClassAtom(:A Variable(:x))) Head(ClassAtom(ObjectUnionOf(:D :C) Variable(:x))))
        SubClassOf(Annotation(rdfs:comment \"a\") :A :B)
        SubClassOf(Annotation(rdfs:comment \"a\"^^xsd:string) :A :B)";

    #[test]
    fn an_ontology_holds_the_first_copy_it_is_given_and_loses_it_by_the_other() {
        for pair in axioms(PAIRS).chunks(2) {
            for (first, second) in [(&pair[0], &pair[1]), (&pair[1], &pair[0])] {
                assert_ne!(first, second);
                let (mut ont, mut held) = (Onto::new(), Held::default());
                assert!(held.insert(&mut ont, first.clone()));
                assert!(!held.insert(&mut ont, second.clone()), "{second:?}");
                assert_eq!(ont.iter().collect::<Vec<_>>(), [first]);

                let beside = Held::beside(&ont, std::slice::from_ref(second));
                assert!(beside.find(second, |ac| ont.i().contains(ac)).is_some(), "{second:?}");
                let mut held = Held::of(ont.iter());
                assert!(!held.insert(&mut ont, second.clone()), "{second:?}");
                assert!(held.remove(&mut ont, second), "{second:?}");
                assert_eq!(ont.iter().count(), 0);
                assert!(held.insert(&mut ont, second.clone()));
                assert_eq!(ont.iter().collect::<Vec<_>>(), [second]);

                ont.insert(first.clone());
                one_of_each(&mut ont);
                assert_eq!(ont.iter().count(), 1);
            }
        }
    }

    #[test]
    fn what_has_an_order_or_other_annotations_is_told_apart() {
        let others = axioms(
            "SubObjectPropertyOf(ObjectPropertyChain(:p :q) :r)
            SubObjectPropertyOf(ObjectPropertyChain(:q :p) :r)
            SubClassOf(:A :B)
            SubClassOf(:B :A)
            SameIndividual(:i :j)
            SameIndividual(Annotation(rdfs:comment \"a\") :j :i)
            DLSafeRule(Body(SameIndividualAtom(Variable(:x) Variable(:y))) Head(ClassAtom(:A Variable(:x))))
            DLSafeRule(Body(SameIndividualAtom(Variable(:y) Variable(:x))) Head(ClassAtom(:A Variable(:x))))",
        );
        let (mut ont, mut held) = (Onto::new(), Held::default());
        for ac in &others {
            assert!(held.insert(&mut ont, ac.clone()), "{ac:?}");
        }
        assert_eq!(ont.iter().count(), others.len());
    }
}
