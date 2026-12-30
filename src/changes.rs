//! Changes to the axioms an ontology itself states.
//!
//! A command that edits an ontology works out what to add and what to take away while it
//! reads the ontology as it was, and makes the changes afterwards, in the order it gives
//! them. What the ontology's imports state is theirs: taking such an axiom away does
//! nothing, and adding one makes the ontology state it as well.

use horned_owl::model::{
    AnnotatedComponent, AnnotationProperty, AnnotationValue, Build, Class, ClassExpression, Component, DataProperty,
    Individual, NamedIndividual, ObjectProperty, ObjectPropertyExpression, RcStr, SubObjectPropertyExpression, IRI,
};
use horned_owl::visitor::mutable::{VisitMut, WalkMut};

use crate::identity::Held;
use crate::io::entities::label_subject;
use crate::model::{DocLabel, Model};
use crate::sig::kind;

type Axiom = AnnotatedComponent<RcStr>;

#[derive(Clone, Debug)]
pub(crate) enum Change {
    Add(Axiom),
    Remove(Axiom),
    /// Add `is`, which is what `was` becomes with one entity in the place of another
    /// ([`in_place_of`], [`annotated_in_place_of`]).
    Become { was: Axiom, is: Axiom },
}

impl Change {
    fn axiom(&self) -> &Axiom {
        match self {
            Change::Add(ac) | Change::Remove(ac) | Change::Become { is: ac, .. } => ac,
        }
    }
}

/// Make `changes` to the axioms `model` itself states, in their order.
pub(crate) fn make(model: &mut Model, changes: Vec<Change>) {
    let axioms: Vec<Axiom> = changes.iter().map(|change| change.axiom().clone()).collect();
    let mut held = Held::beside(&model.ont, &axioms);
    let mut came = Vec::new();
    for change in changes {
        let there = held.find(change.axiom(), |ac| model.ont.i().contains(ac)).map(std::borrow::Cow::into_owned);
        let (was, ac) = match change {
            Change::Remove(ac) => {
                if there.is_some_and(|there| !model.imported_components.contains(&there)) {
                    held.remove(&mut model.ont, &ac);
                }
                continue;
            }
            Change::Add(ac) => (None, ac),
            Change::Become { was, is } => (Some(was), is),
        };
        let is_new = match there {
            Some(there) => {
                let imported = model.imported_components.remove(&there);
                if imported {
                    model.also_imported.insert(there);
                }
                imported
            }
            None => {
                held.insert(&mut model.ont, ac.clone());
                came.push(ac.clone());
                true
            }
        };
        if let Some(was) = was {
            crate::io::lone_members::note_made(&mut model.made_of_one, &was, &ac, is_new);
        }
    }
    model.is_given_axioms(None);
    model.has_come_to_have(came.iter());
    relabel(model, &axioms);
}

/// Have the comments of a document name each entity that `axioms` gave a label, or took one
/// from, by the label the ontology gives it now. The labels a model holds for them
/// ([`Model::banner_labels`]) were taken before.
fn relabel(model: &mut Model, axioms: &[Axiom]) {
    if model.banner_labels.is_empty() {
        return;
    }
    let mut changed: std::collections::BTreeMap<&str, Vec<DocLabel>> = Default::default();
    for ac in axioms {
        if let (Some(subject), Component::AnnotationAssertion(ax)) = (label_subject(ac), &ac.component) {
            changed.entry(subject).or_default().extend(match &ax.ann.av {
                AnnotationValue::Literal(label) => Some(DocLabel::Literal(label.literal().to_string())),
                AnnotationValue::IRI(iri) => Some(DocLabel::Iri(iri.to_string())),
                AnnotationValue::AnonymousIndividual(_) => None,
            });
        }
    }
    let own = crate::cmd::doc_labels(model);
    for (subject, labels) in changed {
        // One that another document gives stays.
        if model.banner_labels.get(subject).is_none_or(|held| labels.contains(held)) {
            match own.get(subject) {
                Some(label) => model.banner_labels.insert(subject.to_string(), label.clone()),
                None => model.banner_labels.remove(subject),
            };
        }
    }
}

/// `ac` with the entity `to` in the place of `from`, as another axiom: of the kind
/// ([`crate::sig::kind`]) both are, and nowhere else its IRI stands. A member a set then has
/// twice it has once.
pub(crate) fn in_place_of(ac: &Axiom, kind: u8, from: &str, to: &str, build: &Build<RcStr>) -> Axiom {
    let mut ac = ac.clone();
    let mut walk = WalkMut::new(Replace { kind, from, to: build.iri(to) });
    walk.component(&mut ac.component);
    let mut walk = WalkMut::new(Once::default());
    walk.component(&mut ac.component);
    ac
}

/// `ac` with the annotation property `to` wherever it has `from`, in what it states and in
/// what annotates it; `None` where it does not have it.
pub(crate) fn annotated_in_place_of(ac: &Axiom, from: &str, to: &str, build: &Build<RcStr>) -> Option<Axiom> {
    struct Property<'a>(&'a str, IRI<RcStr>);
    impl VisitMut<RcStr> for Property<'_> {
        fn visit_annotation_property(&mut self, e: &mut AnnotationProperty<RcStr>) {
            if e.0.as_ref() == self.0 {
                e.0 = self.1.clone();
            }
        }
    }
    let mut changed = ac.clone();
    let mut walk = WalkMut::new(Property(from, build.iri(to)));
    walk.component(&mut changed.component);
    let renamed = |mut annotation| {
        walk.annotation(&mut annotation);
        annotation
    };
    changed.ann = ac.ann.iter().cloned().map(renamed).collect();
    (changed != *ac).then_some(changed)
}

struct Replace<'a> {
    kind: u8,
    from: &'a str,
    to: IRI<RcStr>,
}

impl Replace<'_> {
    fn replace(&self, kind: u8, iri: &mut IRI<RcStr>) {
        if self.kind == kind && iri.as_ref() == self.from {
            *iri = self.to.clone();
        }
    }
}

impl VisitMut<RcStr> for Replace<'_> {
    fn visit_class(&mut self, e: &mut Class<RcStr>) {
        self.replace(kind::CLASS, &mut e.0);
    }
    fn visit_object_property(&mut self, e: &mut ObjectProperty<RcStr>) {
        self.replace(kind::OBJECT_PROPERTY, &mut e.0);
    }
    fn visit_data_property(&mut self, e: &mut DataProperty<RcStr>) {
        self.replace(kind::DATA_PROPERTY, &mut e.0);
    }
    fn visit_named_individual(&mut self, e: &mut NamedIndividual<RcStr>) {
        self.replace(kind::NAMED_INDIVIDUAL, &mut e.0);
    }
}

/// Leaves each member of a set in it once.
#[derive(Default)]
struct Once {
    /// The properties next come to are a chain, which is no set.
    chain: bool,
}

fn once<T: PartialEq>(members: &mut Vec<T>) {
    let mut kept: Vec<T> = Vec::with_capacity(members.len());
    for member in members.drain(..) {
        if !kept.contains(&member) {
            kept.push(member);
        }
    }
    *members = kept;
}

impl VisitMut<RcStr> for Once {
    fn visit_class_expression_vec(&mut self, members: &mut Vec<ClassExpression<RcStr>>) {
        once(members);
    }
    fn visit_sub_object_property_expression(&mut self, e: &mut SubObjectPropertyExpression<RcStr>) {
        self.chain = matches!(e, SubObjectPropertyExpression::ObjectPropertyChain(_));
    }
    fn visit_object_property_expression_vec(&mut self, members: &mut Vec<ObjectPropertyExpression<RcStr>>) {
        if !std::mem::take(&mut self.chain) {
            once(members);
        }
    }
    fn visit_data_property_vec(&mut self, members: &mut Vec<DataProperty<RcStr>>) {
        once(members);
    }
    fn visit_individual_vec(&mut self, members: &mut Vec<Individual<RcStr>>) {
        once(members);
    }
}
