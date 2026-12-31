//! Which of the axioms that differ in nothing but the annotations of their annotations
//! the document states first.
//!
//! The order axioms are written in looks at what an axiom says and at its annotations,
//! and not at what those annotations are annotated with:
//! `SubClassOf(Annotation(Annotation(:r "n") :s "a") :A :B)` and
//! `SubClassOf(Annotation(:s "a") :A :B)` are equal in it. A sort leaves such twins as
//! they came, which is as the document states them, and the model keeps its axioms in no
//! such order. So the places of twins are recorded as the document is read.
//!
//! An entry is by all that the axiom says, so a command has nothing to keep in step: an
//! axiom it leaves as it is keeps its place, and one it takes out or rewrites leaves an
//! entry that no axiom answers to.
//!
//! So are the annotations of one axiom, or of one annotation, that differ in nothing but
//! what they are annotated with. Their order is recorded by the axiom and by the set of
//! annotations they are in ([`Annotations`]).
//!
//! In a document of RDF twins are nodes that annotate one statement, and nodes have no
//! order, so none is recorded.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use horned_owl::curie::PrefixMapping;
use horned_owl::io::ofn::writer::AsFunctional;
use horned_owl::model::{
    AnnotatedComponent, Annotation, Component, MutableOntology, Ontology, OntologyAnnotation, RcStr,
};
use rustc_hash::FxHashMap;

use crate::identity::compared;
use crate::model::{Model, Onto};

type Axiom = AnnotatedComponent<RcStr>;

/// What a twin and the ones it is a twin of have in common, and its place among them.
type Place = (u64, u32);

/// The place of each twin, and of each axiom with an annotated annotation, which may come
/// to be one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatedOrder(HashMap<u64, Place>, Annotations);

/// The order a document states the annotations of a set in, for each set that holds two
/// that differ in nothing but what they are annotated with.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Annotations {
    /// By the axiom ([`entry`]) and the set, its members.
    of_axioms: HashMap<(u64, u64), Vec<u64>>,
    /// By the set, its members as the first that has it states them: the order in an axiom
    /// a command has made of another.
    of_sets: HashMap<u64, Vec<u64>>,
}

/// An axiom that is read, as the ontology that takes it holds it.
fn as_taken(ac: Axiom) -> Axiom {
    crate::strings::one_of_each(crate::strings::taken(ac))
}

impl Annotations {
    /// That of `lists`, each the text of the annotations of one thing, as the document
    /// states them. A parse gives a thing the set of its annotations, so `read` is given
    /// every text and reads each as the annotation of a class's declaration. `axioms` are
    /// those that have the lists, each as often and where the document states it.
    pub(crate) fn of(
        lists: &[Vec<&str>],
        read: impl FnOnce(&mut dyn Iterator<Item = &str>) -> Option<InOrder>,
        axioms: impl FnOnce() -> Option<InOrder>,
    ) -> Option<Annotations> {
        let mut order = Annotations::default();
        if lists.is_empty() {
            return Some(order);
        }
        let read = read(&mut lists.iter().flatten().copied())?;
        let mut read = read.0.into_iter().filter(|ac| matches!(ac.component, Component::DeclareClass(_)));
        // Each statement of a set, and each axiom that has it: the first is of the first.
        let mut stated: HashMap<u64, (Vec<Vec<u64>>, Vec<u64>)> = HashMap::new();
        for list in lists {
            let list: Vec<_> =
                read.by_ref().take(list.len()).flat_map(|ac| as_taken(ac).ann).collect();
            if let Some((set, members)) = stated_set(&list) {
                stated.entry(set).or_default().0.push(members);
            }
        }
        for ac in axioms().into_iter().flatten().map(as_taken) {
            for set in twin_sets(&ac) {
                if let Some((_, axioms)) = stated.get_mut(&hashed(set)) {
                    axioms.push(entry(&ac));
                }
            }
        }
        for (set, (orders, axioms)) in stated {
            order.of_sets.insert(set, orders[0].clone());
            if orders.len() == axioms.len() {
                for (axiom, members) in axioms.into_iter().zip(orders) {
                    order.of_axioms.entry((axiom, set)).or_insert(members);
                }
            }
        }
        Some(order)
    }

    /// Take note of `stated`, the annotations of one thing in `axiom` as they are stated.
    fn note(&mut self, axiom: u64, stated: &[Annotation<RcStr>]) {
        if let Some((set, members)) = stated_set(stated) {
            self.of_sets.entry(set).or_insert_with(|| members.clone());
            self.of_axioms.insert((axiom, set), members);
        }
    }

    /// The members of `set`, those that differ in nothing but their annotations as `axiom`
    /// states them.
    fn in_order<'a>(&self, axiom: Option<u64>, set: &[&'a Annotation<RcStr>]) -> Vec<&'a Annotation<RcStr>> {
        let mut out = set.to_vec();
        if self.of_sets.is_empty() || set.len() < 2 {
            return out;
        }
        let set = hashed(set.iter().copied().collect::<BTreeSet<_>>());
        let of_the_axiom = axiom.and_then(|axiom| self.of_axioms.get(&(axiom, set)));
        if let Some(stated) = of_the_axiom.or_else(|| self.of_sets.get(&set)) {
            let at = |a: &Annotation<RcStr>| stated.iter().position(|stated| *stated == hashed(a));
            out.sort_by(|a, b| (&a.ap, &a.av).cmp(&(&b.ap, &b.av)).then_with(|| at(a).cmp(&at(b))));
        }
        out
    }

    /// `text`, that of what has the annotations `set` in functional syntax, with them, and
    /// theirs, as `axiom` states them.
    fn in_text(&self, axiom: u64, text: String, set: &BTreeSet<Annotation<RcStr>>, prefixes: &PrefixMapping) -> String {
        if !any_twins(set) {
            return text;
        }
        let one = |a: &Annotation<RcStr>| a.as_functional_with_prefixes(prefixes).to_string();
        let set: Vec<&Annotation<RcStr>> = set.iter().collect();
        let written: Vec<String> = set.iter().map(|a| one(a)).collect();
        let in_order = self.in_order(Some(axiom), &set).into_iter();
        let stated: Vec<String> = in_order.map(|a| self.in_text(axiom, one(a), &a.ann, prefixes)).collect();
        text.replacen(&written.join(" "), &stated.join(" "), 1)
    }
}

/// Whether `set` holds two annotations that differ in nothing but their annotations.
fn has_twins(set: &BTreeSet<Annotation<RcStr>>) -> bool {
    set.iter().zip(set.iter().skip(1)).any(|(a, b)| (&a.ap, &a.av) == (&b.ap, &b.av))
}

/// Whether `set`, or what one of it is annotated with, does.
fn any_twins(set: &BTreeSet<Annotation<RcStr>>) -> bool {
    has_twins(set) || set.iter().any(|a| any_twins(&a.ann))
}

/// The annotations `ac` has: its own, and those of the annotation an ontology has.
fn annotations_in(ac: &Axiom) -> impl Iterator<Item = &BTreeSet<Annotation<RcStr>>> {
    let of_the_ontology = match &ac.component {
        Component::OntologyAnnotation(annotation) => Some(&annotation.0.ann),
        _ => None,
    };
    std::iter::once(&ac.ann).chain(of_the_ontology)
}

/// Whether `ac` has annotations whose order is recorded.
fn has_an_order(ac: &Axiom) -> bool {
    annotations_in(ac).any(any_twins)
}

/// Each set of annotations in `ac` that holds two that differ in nothing but their
/// annotations.
fn twin_sets(ac: &Axiom) -> Vec<&BTreeSet<Annotation<RcStr>>> {
    fn add<'a>(set: &'a BTreeSet<Annotation<RcStr>>, out: &mut Vec<&'a BTreeSet<Annotation<RcStr>>>) {
        out.extend(has_twins(set).then_some(set));
        set.iter().for_each(|a| add(&a.ann, out));
    }
    let mut out = Vec::new();
    annotations_in(ac).for_each(|set| add(set, &mut out));
    out
}

/// The set `stated` makes and its members as they are stated, if it has an order to record.
fn stated_set(stated: &[Annotation<RcStr>]) -> Option<(u64, Vec<u64>)> {
    let set: BTreeSet<Annotation<RcStr>> = stated.iter().cloned().collect();
    has_twins(&set).then(|| (hashed(&set), stated.iter().map(hashed).collect()))
}

/// What this thread writes: the order the document has its annotations in, and the axiom
/// being written.
#[derive(Default)]
struct Written {
    order: Annotations,
    axiom: Option<u64>,
}

thread_local! {
    static WRITTEN: RefCell<Written> = RefCell::default();
}

/// This thread writes a document of `model` until the value returned is dropped, and
/// [`annotations`] answers for it.
pub(crate) fn writing(model: &Model) -> impl Drop {
    struct Before(Written);
    impl Drop for Before {
        fn drop(&mut self) {
            WRITTEN.with(|c| c.replace(std::mem::take(&mut self.0)));
        }
    }
    Before(WRITTEN.with(|c| c.replace(Written { order: model.stated_order.1.clone(), axiom: None })))
}

/// An axiom whose annotations have an order of their own, to say later what is written of it
/// ([`writing_of`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct Annotated(Option<u64>);

/// `ac`, or none where the document being written has no order for its annotations.
fn annotated(ac: &Axiom) -> Annotated {
    let recorded = WRITTEN.with(|c| !c.borrow().order.of_axioms.is_empty()) && has_an_order(ac);
    Annotated(recorded.then(|| entry(ac)))
}

/// The axiom this thread writes.
pub(crate) fn being_written() -> Annotated {
    Annotated(WRITTEN.with(|c| c.borrow().axiom))
}

/// This thread writes `ac`, of the document of [`writing`], until the value returned is
/// dropped.
pub(crate) fn writing_axiom(ac: &Axiom) -> impl Drop {
    writing_of(annotated(ac))
}

/// [`writing_axiom`] of an ontology's annotation `a`.
pub(crate) fn writing_ontology_annotation(a: &Annotation<RcStr>) -> impl Drop {
    let recorded = !a.ann.is_empty() && WRITTEN.with(|c| !c.borrow().order.of_axioms.is_empty());
    let axiom = || Axiom { component: OntologyAnnotation(a.clone()).into(), ann: BTreeSet::new() };
    writing_of(if recorded { annotated(&axiom()) } else { Annotated::default() })
}

/// [`writing_axiom`] of the axiom `of`.
pub(crate) fn writing_of(of: Annotated) -> impl Drop {
    struct Before(Option<u64>);
    impl Drop for Before {
        fn drop(&mut self) {
            WRITTEN.with(|c| c.borrow_mut().axiom = self.0);
        }
    }
    Before(WRITTEN.with(|c| std::mem::replace(&mut c.borrow_mut().axiom, of.0)))
}

/// A set of annotations of the axiom being written, those that differ in nothing but their
/// annotations as it states them.
pub(crate) fn annotations<'a>(set: impl IntoIterator<Item = &'a Annotation<RcStr>>) -> Vec<&'a Annotation<RcStr>> {
    let set: Vec<&Annotation<RcStr>> = set.into_iter().collect();
    WRITTEN.with(|c| {
        let written = c.borrow();
        written.order.in_order(written.axiom, &set)
    })
}

fn hashed(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// `ac` as an entry.
fn entry(ac: &Axiom) -> u64 {
    hashed(&*compared(ac))
}

/// What `form` and its twins have in common. It is as [`compared`] has it.
fn common(form: &Axiom) -> u64 {
    hashed((&form.component, form.ann.iter().map(|a| (&a.ap, &a.av)).collect::<Vec<_>>()))
}

/// The statements of a document, or of a part of one, in order, each as often as it is
/// made.
#[derive(Default)]
pub(crate) struct InOrder(pub(crate) Vec<Axiom>);

impl IntoIterator for InOrder {
    type Item = Axiom;
    type IntoIter = std::vec::IntoIter<Axiom>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl Ontology<RcStr> for InOrder {
    type ComponentIter<'c> = std::slice::Iter<'c, Axiom>;

    fn iter(&self) -> Self::ComponentIter<'_> {
        self.0.iter()
    }
}

impl MutableOntology<RcStr> for InOrder {
    fn insert<AA: Into<Axiom>>(&mut self, ac: AA) -> bool {
        self.0.push(ac.into());
        true
    }

    /// Nothing is found here: a reader that takes a part looks through all it has taken.
    fn take(&mut self, _: &Axiom) -> Option<Axiom> {
        None
    }
}

/// The twins of a document, as it is read.
#[derive(Default)]
pub(crate) struct Twins(FxHashMap<u64, Vec<u64>>);

impl Twins {
    /// Take note of `ac`, which the document states next, unless it has before, which
    /// `stated` says of an axiom.
    pub(crate) fn note(&mut self, ac: &Axiom, stated: impl Fn(&Axiom) -> bool) {
        let nested = ac.ann.iter().any(|a| !a.ann.is_empty());
        if !nested && (self.0.is_empty() || ac.ann.is_empty()) || stated(ac) {
            return;
        }
        let form = compared(ac);
        let common = common(&form);
        match nested {
            false => {
                if let Some(twins) = self.0.get_mut(&common) {
                    twins.push(hashed(&*form));
                }
            }
            true => self
                .0
                .entry(common)
                .or_insert_with(|| {
                    let annotations: BTreeSet<Annotation<RcStr>> =
                        form.ann.iter().map(|a| Annotation { ann: BTreeSet::new(), ..a.clone() }).collect();
                    let plain = Axiom { component: form.component.clone(), ann: annotations };
                    let before = plain.ann.len() == form.ann.len() && stated(&plain);
                    before.then(|| hashed(&plain)).into_iter().collect()
                })
                .push(hashed(&*form)),
        }
    }

    /// The place of each. One that is alone here may be a twin of an axiom another document
    /// has ([`StatedOrder::then`]).
    pub(crate) fn order(self) -> StatedOrder {
        let places = |(common, twins): (u64, Vec<u64>)| (0..).zip(twins).map(move |(at, ac)| (ac, (common, at)));
        StatedOrder(self.0.into_iter().flat_map(places).collect(), Annotations::default())
    }
}

impl StatedOrder {
    /// Add the twins of `other`, the order `ont` is stated in, which come after these.
    pub(crate) fn then(&mut self, other: &StatedOrder, ont: &Onto) {
        let after = self.0.values().map(|(_, at)| at + 1).max().unwrap_or(0);
        // What annotates no annotation has a place there only beside a twin.
        let known: HashSet<u64> = self.0.values().map(|(common, _)| *common).collect();
        if !known.is_empty() {
            for ac in ont.iter().filter(|ac| !ac.ann.is_empty() && ac.ann.iter().all(|a| a.ann.is_empty())) {
                let common = common(&compared(ac));
                if known.contains(&common) {
                    let ac = entry(ac);
                    let at = other.0.get(&ac).map_or(0, |(_, at)| *at);
                    self.0.entry(ac).or_insert((common, after + at));
                }
            }
        }
        for (ac, (common, at)) in &other.0 {
            self.0.entry(*ac).or_insert((*common, after + at));
        }
        for (set, stated) in &other.1.of_sets {
            self.1.of_sets.entry(*set).or_insert_with(|| stated.clone());
        }
        for (of, stated) in &other.1.of_axioms {
            self.1.of_axioms.entry(*of).or_insert_with(|| stated.clone());
        }
    }

    /// With the order the document of `ont` states annotations in, which `read` gives, where
    /// no other tells some apart.
    pub(crate) fn with_annotations(mut self, ont: &Onto, read: impl FnOnce() -> Option<Annotations>) -> StatedOrder {
        if ont.iter().any(has_an_order) {
            self.1 = read().unwrap_or_default();
        }
        self
    }

    /// What is recorded of `ac`: its place, taken out, and its lists of annotations.
    pub(crate) fn take(&mut self, ac: &Axiom) -> (Option<Place>, Vec<Vec<Annotation<RcStr>>>) {
        let mut stated = Vec::new();
        if !self.1.of_sets.is_empty() && has_an_order(ac) {
            let axiom = Some(entry(ac));
            for set in twin_sets(ac) {
                stated.push(self.1.in_order(axiom, &set.iter().collect::<Vec<_>>()).into_iter().cloned().collect());
            }
        }
        let place = if self.0.is_empty() { None } else { self.0.remove(&entry(ac)) };
        (place, stated)
    }

    /// Record of `ac` what was of the axiom it is made from, `annotations` as they are now.
    pub(crate) fn put(&mut self, ac: &Axiom, place: Option<Place>, annotations: Vec<Vec<Annotation<RcStr>>>) {
        if let Some(at) = place {
            self.0.insert(entry(ac), at);
        }
        if !annotations.is_empty() {
            annotations.iter().for_each(|stated| self.1.note(entry(ac), stated));
        }
    }

    /// The axioms of `ont` that are twins, those of each kind as they are stated.
    fn twins<'a>(&self, ont: &'a Onto) -> Vec<Vec<&'a Axiom>> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let mut twins: HashMap<u64, Vec<(u32, &Axiom)>> = HashMap::new();
        for ac in ont.iter().filter(|ac| !ac.ann.is_empty()) {
            if let Some((common, at)) = self.0.get(&entry(ac)) {
                twins.entry(*common).or_default().push((*at, ac));
            }
        }
        twins
            .into_values()
            .filter(|twins| twins.len() > 1)
            .map(|mut twins| {
                twins.sort_by_key(|(at, _)| *at);
                twins.into_iter().map(|(_, ac)| ac).collect()
            })
            .collect()
    }

    /// The axioms of `model`, twins as they are stated.
    pub(crate) fn axioms(model: &Model) -> impl Iterator<Item = &Axiom> {
        // Each twin in the ontology's order, and the one that stands in its place.
        let mut instead: HashMap<*const Axiom, &Axiom> = HashMap::new();
        let twins = model.stated_order.twins(&model.ont);
        if !twins.is_empty() {
            let at: HashMap<*const Axiom, usize> =
                model.ont.iter().enumerate().map(|(at, ac)| (ac as *const Axiom, at)).collect();
            for twins in twins {
                let mut found = twins.clone();
                found.sort_by_key(|ac| at[&(*ac as *const Axiom)]);
                instead.extend(found.into_iter().map(|ac| ac as *const Axiom).zip(twins));
            }
        }
        model.ont.iter().map(move |ac| instead.get(&(ac as *const Axiom)).copied().unwrap_or(ac))
    }
}

/// The lines of the twins in a document of functional syntax, and of the axioms with
/// annotations that are, which its writer has in an order of its own.
pub(crate) struct Lines(HashMap<String, Vec<(String, String)>>);

impl Lines {
    /// Those of the document of `ont` written with `prefixes`.
    pub(crate) fn of(order: &StatedOrder, ont: &Onto, prefixes: &PrefixMapping) -> Lines {
        let mut lines: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let text = |ac: &Axiom| format!("{}\n", ac.as_functional_with_prefixes(prefixes));
        let in_order = |ac: &Axiom| {
            let sets = annotations_in(ac).filter(|set| any_twins(set));
            sets.fold(text(ac), |text, set| order.1.in_text(entry(ac), text, set, prefixes))
        };
        let mut add = |written: String, stated: String| {
            // A text may hold a line feed.
            let first = written.split('\n').next().unwrap_or_default().to_string();
            lines.entry(first).or_default().push((written, stated));
        };
        for twins in order.twins(ont) {
            let mut written = twins.clone();
            written.sort();
            written.into_iter().zip(twins).for_each(|(written, stated)| add(text(written), in_order(stated)));
        }
        if !order.1.of_sets.is_empty() {
            for ac in ont.iter().filter(|ac| has_an_order(ac)) {
                add(text(ac), in_order(ac));
            }
        }
        Lines(lines)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `document` with each twin where the document read has it.
    pub(crate) fn in_order(&self, document: &str) -> String {
        let mut out = String::with_capacity(document.len());
        let mut rest = document;
        while !rest.is_empty() {
            let line = rest.find('\n').map_or(rest.len(), |end| end + 1);
            let twin = self.0.get(rest[..line].trim_end_matches('\n'));
            match twin.into_iter().flatten().find(|(written, _)| rest.starts_with(written.as_str())) {
                Some((written, stated)) => {
                    out.push_str(stated);
                    rest = &rest[written.len()..];
                }
                None => {
                    out.push_str(&rest[..line]);
                    rest = &rest[line..];
                }
            }
        }
        out
    }
}
