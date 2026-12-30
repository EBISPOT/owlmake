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
//! what they are annotated with. Their order is recorded by the set of annotations they are
//! in ([`Annotations`]).
//!
//! In a document of RDF twins are nodes that annotate one statement, and nodes have no
//! order, so none is recorded.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use horned_owl::curie::PrefixMapping;
use horned_owl::io::ofn::writer::AsFunctional;
use horned_owl::model::{AnnotatedComponent, Annotation, Component, MutableOntology, Ontology, RcStr};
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
/// that differ in nothing but what they are annotated with: by the set, its members.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Annotations(HashMap<u64, Vec<u64>>);

impl Annotations {
    /// That of `lists`, each the text of the annotations of one thing, as the document
    /// states them. A parse gives a thing the set of its annotations, so `read` is given
    /// every text and reads each as the annotation of a class's declaration.
    pub(crate) fn of(
        lists: &[Vec<&str>],
        read: impl FnOnce(&mut dyn Iterator<Item = &str>) -> Option<InOrder>,
    ) -> Option<Annotations> {
        let mut order = Annotations::default();
        if lists.is_empty() {
            return Some(order);
        }
        let read = read(&mut lists.iter().flatten().copied())?;
        let mut read = read.0.into_iter().filter(|ac| matches!(ac.component, Component::DeclareClass(_)));
        for list in lists {
            let stated: Vec<_> =
                read.by_ref().take(list.len()).flat_map(|ac| crate::strings::one_of_each(ac).ann).collect();
            order.note(&stated);
        }
        Some(order)
    }

    /// Take note of `stated`, the annotations of one thing as the document states them.
    fn note(&mut self, stated: &[Annotation<RcStr>]) {
        let set: BTreeSet<Annotation<RcStr>> = stated.iter().cloned().collect();
        if has_twins(&set) {
            self.0.entry(hashed(&set)).or_insert_with(|| stated.iter().map(hashed).collect());
        }
    }

    /// The members of `set`, those that differ in nothing but their annotations as they are
    /// stated.
    fn in_order<'a>(&self, set: &[&'a Annotation<RcStr>]) -> Vec<&'a Annotation<RcStr>> {
        let mut out = set.to_vec();
        if self.0.is_empty() || set.len() < 2 {
            return out;
        }
        if let Some(stated) = self.0.get(&hashed(set.iter().copied().collect::<BTreeSet<_>>())) {
            let at = |a: &Annotation<RcStr>| stated.iter().position(|stated| *stated == hashed(a));
            out.sort_by(|a, b| (&a.ap, &a.av).cmp(&(&b.ap, &b.av)).then_with(|| at(a).cmp(&at(b))));
        }
        out
    }

    /// `text`, that of what has the annotations `set` in functional syntax, with them, and
    /// theirs, as they are stated.
    fn in_text(&self, text: String, set: &BTreeSet<Annotation<RcStr>>, prefixes: &PrefixMapping) -> String {
        if !any_twins(set) {
            return text;
        }
        let one = |a: &Annotation<RcStr>| a.as_functional_with_prefixes(prefixes).to_string();
        let set: Vec<&Annotation<RcStr>> = set.iter().collect();
        let written: Vec<String> = set.iter().map(|a| one(a)).collect();
        let stated: Vec<String> =
            self.in_order(&set).into_iter().map(|a| self.in_text(one(a), &a.ann, prefixes)).collect();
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

thread_local! {
    static OF_THE_DOCUMENT: RefCell<Annotations> = RefCell::default();
}

/// This thread writes a document of `model` until the value returned is dropped, and
/// [`annotations`] answers for it.
pub(crate) fn writing(model: &Model) -> impl Drop {
    struct Before(Annotations);
    impl Drop for Before {
        fn drop(&mut self) {
            OF_THE_DOCUMENT.with(|c| c.replace(std::mem::take(&mut self.0)));
        }
    }
    Before(OF_THE_DOCUMENT.with(|c| c.replace(model.stated_order.1.clone())))
}

/// A set of annotations of the document being written, those that differ in nothing but
/// their annotations as it states them.
pub(crate) fn annotations<'a>(set: impl IntoIterator<Item = &'a Annotation<RcStr>>) -> Vec<&'a Annotation<RcStr>> {
    let set: Vec<&Annotation<RcStr>> = set.into_iter().collect();
    OF_THE_DOCUMENT.with(|c| c.borrow().in_order(&set))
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
        for (set, stated) in &other.1 .0 {
            self.1 .0.entry(*set).or_insert_with(|| stated.clone());
        }
    }

    /// With the order the document of `ont` states annotations in, which `read` gives, where
    /// no other tells some apart.
    pub(crate) fn with_annotations(mut self, ont: &Onto, read: impl FnOnce() -> Option<Annotations>) -> StatedOrder {
        if ont.iter().any(|ac| any_twins(&ac.ann)) {
            self.1 = read().unwrap_or_default();
        }
        self
    }

    /// What is recorded of `ac`: its place, taken out, and its lists of annotations.
    pub(crate) fn take(&mut self, ac: &Axiom) -> (Option<Place>, Vec<Vec<Annotation<RcStr>>>) {
        fn lists(order: &Annotations, set: &BTreeSet<Annotation<RcStr>>, out: &mut Vec<Vec<Annotation<RcStr>>>) {
            if has_twins(set) {
                out.push(order.in_order(&set.iter().collect::<Vec<_>>()).into_iter().cloned().collect());
            }
            set.iter().for_each(|a| lists(order, &a.ann, out));
        }
        let mut stated = Vec::new();
        if !self.1 .0.is_empty() {
            lists(&self.1, &ac.ann, &mut stated);
        }
        let place = if self.0.is_empty() { None } else { self.0.remove(&entry(ac)) };
        (place, stated)
    }

    /// Record of `ac` what was of the axiom it is made from, `annotations` as they are now.
    pub(crate) fn put(&mut self, ac: &Axiom, place: Option<Place>, annotations: Vec<Vec<Annotation<RcStr>>>) {
        if let Some(at) = place {
            self.0.insert(entry(ac), at);
        }
        annotations.iter().for_each(|stated| self.1.note(stated));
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
        let in_order = |ac: &Axiom| order.1.in_text(text(ac), &ac.ann, prefixes);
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
        if !order.1 .0.is_empty() {
            for ac in ont.iter().filter(|ac| any_twins(&ac.ann)) {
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
