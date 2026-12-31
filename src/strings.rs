//! The two typings of a string.
//!
//! A string a document gives no datatype is an `rdf:PlainLiteral` or an
//! `xsd:string`, as the format it was read from says for the whole document
//! ([`Model::plain_literals_typed`]). Both are written bare and are one literal, so two
//! axioms that differ in nothing else are one axiom. The order of literals tells them
//! apart: that of the datatypes comes before that of the texts. The members of a set,
//! such as an axiom's annotations, are compared in that order, so where the typing of
//! a string moves one of them ([`placed`]) there are two axioms. When two axioms are
//! one is for [`crate::identity`] to say.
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
use crate::model::{Model, Onto};

type Axiom = AnnotatedComponent<RcStr>;

pub(crate) const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
pub(crate) const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// The datatype of an `xsd:string` literal where functional syntax is to tell it from an
/// untyped one: in a file one command of a build hands another, since the syntax writes
/// both bare, and in a document that is parsed, since the parser takes both for one. It
/// sorts where `xsd:string` does. An axiom that is read has it no more ([`taken`]).
pub(crate) const STATED: &str = "http://www.w3.org/2001/XMLSchema#string.stated";

/// The literal a command makes of a text alone: it states that it is an `xsd:string`.
pub(crate) fn stated(build: &Build<RcStr>, text: &str) -> Literal<RcStr> {
    Literal::Datatype { literal: text.to_string(), datatype_iri: build.iri(XSD_STRING) }
}

/// Have `ont` hold `ac`, unless it does already, with its strings stated or untyped.
/// Returns whether it was added.
pub(crate) fn insert(ont: &mut Onto, ac: Axiom) -> bool {
    match untyped(&ac) {
        Cow::Owned(form) if ont.i().contains(&form) => false,
        _ => ont.insert(ac),
    }
}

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

/// Puts a line feed in the place of each carriage return, alone or with a line feed after it.
struct LineBreaks;

impl VisitMut<RcStr> for LineBreaks {
    fn visit_literal(&mut self, l: &mut Literal<RcStr>) {
        match l {
            Literal::Simple { literal } | Literal::Language { literal, .. } | Literal::Datatype { literal, .. } => {
                *literal = line_breaks(literal).into_owned();
            }
        }
    }
}

/// `text` with one kind of line break: a line feed for each carriage return, alone or with a
/// line feed after it.
pub(crate) fn line_breaks(text: &str) -> Cow<'_, str> {
    match text.contains('\r') {
        true => Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n")),
        false => Cow::Borrowed(text),
    }
}

/// Whether a text of `ac` is in a language whose tag is none: one is letters, and then letters
/// and digits behind each `-`.
pub(crate) fn has_no_such_language(ac: &Axiom) -> bool {
    any(ac, |l| match l {
        Literal::Language { lang, .. } => {
            let (first, others) = lang.split_once('-').map_or((lang.as_str(), None), |(first, rest)| (first, Some(rest)));
            let is_first = !first.is_empty() && first.bytes().all(|b| b.is_ascii_alphabetic());
            let is_other = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric());
            !(is_first && others.is_none_or(|others| others.split('-').all(is_other)))
        }
        _ => false,
    })
}

/// Whether a text of `ac` has a carriage return.
pub(crate) fn has_return(ac: &Axiom) -> bool {
    any(ac, |l| l.literal().contains('\r'))
}

/// `ac` with the [`line_breaks`] of its texts.
pub(crate) fn with_line_breaks(ac: &Axiom) -> Cow<'_, Axiom> {
    if !has_return(ac) {
        return Cow::Borrowed(ac);
    }
    let mut ac = ac.clone();
    WalkMut::new(LineBreaks).annotated_component(&mut ac);
    Cow::Owned(ac)
}

/// Puts the second datatype in the place of the first.
struct Retype(&'static str, IRI<RcStr>);

impl VisitMut<RcStr> for Retype {
    fn visit_literal(&mut self, l: &mut Literal<RcStr>) {
        match l {
            Literal::Datatype { datatype_iri, .. } if &**datatype_iri == self.0 => *datatype_iri = self.1.clone(),
            _ => {}
        }
    }
}

/// `ont` as a file one command of a build hands another states it; `None` where it is
/// stated there as it is.
pub(crate) fn handed_on(ont: &Onto) -> Option<Onto> {
    let mut stated = ont.iter().filter(|ac| any(ac, states_string)).peekable();
    stated.peek()?;
    let mut out = ont.clone();
    for ac in stated {
        let mut other = ac.clone();
        WalkMut::new(Retype(XSD_STRING, Build::new().iri(STATED))).annotated_component(&mut other);
        out.remove(ac);
        out.insert(other);
    }
    Some(out)
}

/// `text`, a document in functional or Manchester syntax, with every string that states its
/// datatype to be `xsd:string` stated to be of [`STATED`]. `names` are the prefixes it has
/// for the XSD namespace, each with its colon.
///
/// The parsers take a string with that datatype and one with none for the same, and leave
/// out all but the first of the axioms that differ in nothing else. Two of those may be two
/// axioms, which is for [`crate::identity::Taken`] to say.
pub(crate) fn marked<'t>(text: &'t str, names: &[&str]) -> Cow<'t, str> {
    let in_full = format!("<{XSD_STRING}>");
    // How much of what follows `^^` names the datatype, where it is `xsd:string`.
    let of_string = |datatype: &str| -> Option<usize> {
        if datatype.starts_with(&in_full) {
            return Some(in_full.len());
        }
        let name = names.iter().find(|name| datatype.strip_prefix(**name).is_some_and(|of| of.starts_with("string")))?;
        let end = name.len() + "string".len();
        let goes_on = |c: char| c.is_alphanumeric() || "_-.:%#/~".contains(c);
        (!datatype[end..].starts_with(goes_on)).then_some(end)
    };
    // A quotation mark with a backslash ahead of it does not end a string.
    let ends = |at: usize| text[..at].bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 0;
    let mut marked = String::new();
    let mut copied = 0;
    for (at, quote) in text.match_indices("\"^^").filter(|(at, _)| ends(*at)) {
        let from = at + quote.len();
        if let Some(end) = of_string(&text[from..]) {
            marked.push_str(&text[copied..from]);
            marked.push_str(&format!("<{STATED}>"));
            copied = from + end;
        }
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    marked.push_str(&text[copied..]);
    Cow::Owned(marked)
}

/// `ac` with the strings of [`STATED`] it was read with stated to be `xsd:string`.
pub(crate) fn taken(mut ac: Axiom) -> Axiom {
    if any(&ac, is_marked) {
        WalkMut::new(Retype(STATED, Build::new().iri(XSD_STRING))).annotated_component(&mut ac);
    }
    ac
}

/// [`taken`], of the annotations of an ontology.
pub(crate) fn taken_annotations(mut annotations: Vec<Annotation<RcStr>>) -> Vec<Annotation<RcStr>> {
    let mut walk = WalkMut::new(Retype(STATED, Build::new().iri(XSD_STRING)));
    annotations.iter_mut().for_each(|a| walk.annotation(a));
    annotations
}

fn is_marked(l: &Literal<RcStr>) -> bool {
    matches!(l, Literal::Datatype { datatype_iri, .. } if &**datatype_iri == STATED)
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

/// Puts [`PLACED`] for the datatype of the strings of each member of a set that would stand
/// in another place of it untyped.
struct Place;

/// The datatype of a string whose typing says where a member of a set stands. It sorts
/// where `xsd:string` does.
const PLACED: &str = "http://www.w3.org/2001/XMLSchema#string.placed";

impl Place {
    fn mark<T: Clone>(
        members: &mut [T],
        cmp: fn(&NaturalOrder, &T, &T) -> std::cmp::Ordering,
        untype: fn(&mut WalkMut<RcStr, Untype>, &mut T),
        retype: fn(&mut WalkMut<RcStr, Retype>, &mut T),
    ) {
        if members.len() < 2 {
            return;
        }
        let order = |members: &[T]| {
            let mut order: Vec<usize> = (0..members.len()).collect();
            order.sort_by(|&a, &b| cmp(&NaturalOrder::new(false), &members[a], &members[b]));
            order
        };
        let stated = order(members);
        let mut untyped = members.to_vec();
        untyped.iter_mut().for_each(|member| untype(&mut WalkMut::new(Untype), member));
        let from_the_first = order(&untyped);
        if from_the_first == stated {
            return;
        }
        // One after the other, from the first untyped: of the strings of one property the
        // typed ones stand last, so those that have none untyped behind them stay in place.
        let mut form = members.to_vec();
        for at in from_the_first {
            let typed = std::mem::replace(&mut form[at], untyped[at].clone());
            if order(&form) != stated {
                form[at] = typed;
                retype(&mut WalkMut::new(Retype(XSD_STRING, Build::new().iri(PLACED))), &mut members[at]);
            }
        }
    }
}

impl VisitMut<RcStr> for Place {
    fn visit_annotation_vec(&mut self, members: &mut Vec<Annotation<RcStr>>) {
        Place::mark(members, NaturalOrder::annotation, WalkMut::annotation, WalkMut::annotation);
    }
    fn visit_annotation(&mut self, a: &mut Annotation<RcStr>) {
        let mut nested: Vec<_> = std::mem::take(&mut a.ann).into_iter().collect();
        Place::mark(&mut nested, NaturalOrder::annotation, WalkMut::annotation, WalkMut::annotation);
        a.ann = nested.into_iter().collect();
    }
    fn visit_class_expression_vec(&mut self, members: &mut Vec<ClassExpression<RcStr>>) {
        Place::mark(members, NaturalOrder::ce, WalkMut::class_expression, WalkMut::class_expression);
    }
    fn visit_data_range_vec(&mut self, members: &mut Vec<DataRange<RcStr>>) {
        Place::mark(members, NaturalOrder::dr, WalkMut::data_range, WalkMut::data_range);
    }
    fn visit_literal_vec(&mut self, members: &mut Vec<Literal<RcStr>>) {
        Place::mark(members, NaturalOrder::literal, WalkMut::literal, WalkMut::literal);
    }
}

/// The form `ac` is compared in as far as the typing of its strings goes: each is untyped
/// but where its typing puts a member of a set in another place. The atoms of a rule are
/// compared in no order.
pub(crate) fn placed(ac: &Axiom) -> Cow<'_, Axiom> {
    if !any(ac, states_string) {
        return Cow::Borrowed(ac);
    }
    let mut form = ac.clone();
    WalkMut::new(Place).annotated_component(&mut form);
    WalkMut::new(Untype).annotated_component(&mut form);
    WalkMut::new(Retype(PLACED, Build::new().iri(XSD_STRING))).annotated_component(&mut form);
    match form == *ac {
        true => Cow::Borrowed(ac),
        false => Cow::Owned(form),
    }
}

/// Puts a member of a set in the form it is compared in: the members of its own sets
/// in the order their typing gives them, and then every string untyped.
struct Form(NaturalOrder);

impl VisitMut<RcStr> for Form {
    fn visit_class_expression_vec(&mut self, members: &mut Vec<ClassExpression<RcStr>>) {
        members.sort_by(|a, b| self.0.ce(a, b));
    }
    fn visit_data_range_vec(&mut self, members: &mut Vec<DataRange<RcStr>>) {
        members.sort_by(|a, b| self.0.dr(a, b));
    }
    fn visit_literal_vec(&mut self, members: &mut Vec<Literal<RcStr>>) {
        members.sort_by(|a, b| self.0.literal(a, b));
    }
    fn visit_literal(&mut self, l: &mut Literal<RcStr>) {
        Untype.visit_literal(l);
    }
}

/// Leaves the first of the members of each set that are one but for the typing of
/// their strings.
struct OneOfEach;

impl OneOfEach {
    fn keep<T: Clone + PartialEq>(members: &mut Vec<T>, walk: fn(&mut WalkMut<RcStr, Form>, &mut T)) {
        if members.len() < 2 {
            return;
        }
        let mut kept: Vec<T> = Vec::with_capacity(members.len());
        members.retain(|member| {
            let mut form = member.clone();
            walk(&mut WalkMut::new(Form(NaturalOrder::new(false))), &mut form);
            let new = !kept.contains(&form);
            if new {
                kept.push(form);
            }
            new
        });
    }
}

impl VisitMut<RcStr> for OneOfEach {
    fn visit_annotation_vec(&mut self, members: &mut Vec<Annotation<RcStr>>) {
        OneOfEach::keep(members, WalkMut::annotation);
    }
    fn visit_annotation(&mut self, a: &mut Annotation<RcStr>) {
        let mut nested = std::mem::take(&mut a.ann).into_iter().collect();
        OneOfEach::keep(&mut nested, WalkMut::annotation);
        a.ann = nested.into_iter().collect();
    }
    fn visit_class_expression_vec(&mut self, members: &mut Vec<ClassExpression<RcStr>>) {
        OneOfEach::keep(members, WalkMut::class_expression);
    }
    fn visit_data_range(&mut self, range: &mut DataRange<RcStr>) {
        if let DataRange::DatatypeRestriction(_, facets) = range {
            OneOfEach::keep(facets, WalkMut::facet_restriction);
        }
    }
    fn visit_data_range_vec(&mut self, members: &mut Vec<DataRange<RcStr>>) {
        OneOfEach::keep(members, WalkMut::data_range);
    }
    fn visit_literal_vec(&mut self, members: &mut Vec<Literal<RcStr>>) {
        OneOfEach::keep(members, WalkMut::literal);
    }
    fn visit_atom_vec(&mut self, members: &mut Vec<Atom<RcStr>>) {
        OneOfEach::keep(members, WalkMut::atom);
    }
}

/// `ac` as an ontology holds it where a document states it: a set of it that a string
/// is stated in both typed and untyped has it once. It is typed as the first of the
/// two is, and is untyped in a set of annotations.
pub(crate) fn one_of_each(mut ac: Axiom) -> Axiom {
    if has_untyped(&ac) && any(&ac, states_string) {
        WalkMut::new(OneOfEach).annotated_component(&mut ac);
    }
    ac
}

/// Whether `ac` has a string that does not state its datatype.
pub(crate) fn has_untyped(ac: &Axiom) -> bool {
    any(ac, |l| matches!(l, Literal::Simple { .. }))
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
    if !has_untyped(ac) {
        return Cow::Borrowed(ac);
    }
    let mut ac = ac.clone();
    WalkMut::new(Type(Build::new().iri(XSD_STRING))).annotated_component(&mut ac);
    Cow::Owned(ac)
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
    model.imported_components.restate(|ac| typed(ac).into_owned());
    let apart = model.imports_apart.as_mut().map(|apart| &mut apart.components);
    for lent in [&mut model.also_imported, &mut model.made_of_one].into_iter().chain(apart) {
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
