//! The two typings of a string.
//!
//! A string a document gives no datatype is an `rdf:PlainLiteral` or an
//! `xsd:string`, as the format it was read from says for the whole document
//! ([`Model::plain_literals_typed`]). Both are written bare and are one literal, so two
//! axioms that differ in nothing else are one axiom. The order of literals tells them
//! apart: that of the datatypes comes before that of the texts. The members of a set,
//! such as an axiom's annotations, are compared in their order, so where the typing of
//! a string moves one of them ([`reorders`]) there are two axioms.
//!
//! An ontology that holds strings of both states the `xsd:string` ones, and its untyped
//! ones are the others.

use std::borrow::Cow;

use horned_owl::model::{
    AnnotatedComponent, Annotation, Atom, Build, ClassExpression, DataRange, Literal, MutableOntology, RcStr, IRI,
};
use horned_owl::visitor::immutable::{Visit, Walk};
use horned_owl::visitor::mutable::{VisitMut, WalkMut};

use crate::io::natural_order::NaturalOrder;
use crate::model::Model;

type Axiom = AnnotatedComponent<RcStr>;

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

fn states_string(l: &Literal<RcStr>) -> bool {
    matches!(l, Literal::Datatype { datatype_iri, .. } if datatype_iri.as_ref() as &str == XSD_STRING)
}

/// Whether a literal is a string with no language: an untyped one, or one that states
/// its datatype.
pub(crate) fn is_string(l: &Literal<RcStr>) -> bool {
    matches!(l, Literal::Simple { .. }) || states_string(l)
}

/// Whether a walk came to a literal that `0` holds of.
struct Any(fn(&Literal<RcStr>) -> bool, bool);

impl Visit<RcStr> for Any {
    fn visit_literal(&mut self, l: &Literal<RcStr>) {
        self.1 |= self.0(l);
    }
}

fn any(ac: &Axiom, holds: fn(&Literal<RcStr>) -> bool) -> bool {
    let mut walk = Walk::new(Any(holds, false));
    walk.annotated_component(ac);
    walk.into_visit().1
}

struct Untype;

impl VisitMut<RcStr> for Untype {
    fn visit_literal(&mut self, l: &mut Literal<RcStr>) {
        let string = states_string(l);
        if let (true, Literal::Datatype { literal, .. }) = (string, &mut *l) {
            *l = Literal::Simple { literal: std::mem::take(literal) };
        }
    }
}

struct Type(IRI<RcStr>);

impl VisitMut<RcStr> for Type {
    fn visit_literal(&mut self, l: &mut Literal<RcStr>) {
        if let Literal::Simple { literal } = l {
            *l = Literal::Datatype { literal: std::mem::take(literal), datatype_iri: self.0.clone() };
        }
    }
}

/// Whether a walk came to a set whose members come in another order where the untyped
/// strings are `xsd:string` than where they are not.
struct Reordered(bool);

impl Reordered {
    fn look<'a, T: 'a>(
        &mut self,
        members: impl IntoIterator<Item = &'a T>,
        cmp: fn(&NaturalOrder, &T, &T) -> std::cmp::Ordering,
    ) {
        let mut members: Vec<&T> = members.into_iter().collect();
        members.sort_by(|a, b| cmp(&NaturalOrder::new(false), a, b));
        self.0 |= members.windows(2).any(|pair| cmp(&NaturalOrder::new(true), pair[0], pair[1]).is_gt());
    }
}

impl Visit<RcStr> for Reordered {
    fn visit_annotation_set(&mut self, set: &std::collections::BTreeSet<Annotation<RcStr>>) {
        self.look(set, NaturalOrder::annotation);
    }
    fn visit_annotation(&mut self, a: &Annotation<RcStr>) {
        self.look(&a.ann, NaturalOrder::annotation);
    }
    fn visit_class_expression_vec(&mut self, members: &Vec<ClassExpression<RcStr>>) {
        self.look(members, NaturalOrder::ce);
    }
    fn visit_data_range_vec(&mut self, members: &Vec<DataRange<RcStr>>) {
        self.look(members, NaturalOrder::dr);
    }
    fn visit_literal_vec(&mut self, members: &Vec<Literal<RcStr>>) {
        self.look(members, NaturalOrder::literal);
    }
    fn visit_atom_vec(&mut self, members: &Vec<Atom<RcStr>>) {
        self.look(members, NaturalOrder::atom);
    }
}

/// Whether the typing of its strings puts the members of a set of `ac` in another
/// order, so that `ac` is one axiom under one typing and another under the other.
fn reorders(ac: &Axiom) -> bool {
    let mut walk = Walk::new(Reordered(false));
    walk.annotated_component(&untyped(ac));
    walk.into_visit().0
}

/// The form in which `ac` is compared with an axiom whose strings may be typed
/// otherwise.
pub(crate) fn compared(ac: &Axiom) -> Cow<'_, Axiom> {
    match untyped(ac) {
        Cow::Owned(_) if reorders(ac) => Cow::Borrowed(ac),
        form => form,
    }
}

/// `ac` with each string that states its datatype untyped.
pub(crate) fn untyped(ac: &Axiom) -> Cow<'_, Axiom> {
    if !any(ac, states_string) {
        return Cow::Borrowed(ac);
    }
    let mut ac = ac.clone();
    WalkMut::new(Untype).annotated_component(&mut ac);
    Cow::Owned(ac)
}

/// `ac` with each untyped string stated to be an `xsd:string`.
pub(crate) fn typed(ac: &Axiom) -> Cow<'_, Axiom> {
    if !any(ac, |l| matches!(l, Literal::Simple { .. })) {
        return Cow::Borrowed(ac);
    }
    let mut ac = ac.clone();
    WalkMut::new(Type(Build::new().iri(XSD_STRING))).annotated_component(&mut ac);
    Cow::Owned(ac)
}

/// The form in which `ac` is one of the axioms `held` says there are, under either
/// typing of its strings; none where it is not among them.
pub(crate) fn as_held(ac: &Axiom, held: impl Fn(&Axiom) -> bool) -> Option<Cow<'_, Axiom>> {
    if held(ac) {
        return Some(Cow::Borrowed(ac));
    }
    [untyped(ac), typed(ac)].into_iter().find(|form| matches!(form, Cow::Owned(other) if held(other) && !reorders(ac)))
}

/// State the datatype of the strings `model` leaves untyped, where that is
/// `xsd:string`. It is the same ontology after.
pub(crate) fn state(model: &mut Model) {
    if !std::mem::take(&mut model.plain_literals_typed) {
        return;
    }
    for ac in std::mem::take(&mut model.ont) {
        model.ont.insert(typed(&ac).into_owned());
    }
    let apart = model.imports_apart.as_mut().map(|apart| &mut apart.components);
    for lent in [&mut model.imported_components, &mut model.also_imported].into_iter().chain(apart) {
        *lent = lent.drain().map(|ac| typed(&ac).into_owned()).collect();
    }
}

/// Make `model` ready to be given the axioms of `other`, and return how one of those
/// is to be stated in it: where the strings one of the two leaves untyped are
/// `xsd:string` and the other's are not, those are stated.
pub(crate) fn agree(model: &mut Model, other: &Model) -> fn(&Axiom) -> Cow<'_, Axiom> {
    if model.plain_literals_typed != other.plain_literals_typed {
        state(model);
        if other.plain_literals_typed {
            return typed;
        }
    }
    |ac| Cow::Borrowed(ac)
}

/// [`state`] the strings of each of `documents`, where they are not all of one typing.
pub(crate) fn agree_all(documents: Vec<&mut Model>) {
    let typed = documents.iter().filter(|d| d.plain_literals_typed).count();
    if typed > 0 && typed < documents.len() {
        documents.into_iter().for_each(state);
    }
}
