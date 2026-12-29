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
//! In a document of RDF twins are nodes that annotate one statement, and nodes have no
//! order, so none is recorded.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use horned_owl::curie::PrefixMapping;
use horned_owl::io::ofn::writer::AsFunctional;
use horned_owl::model::{AnnotatedComponent, Annotation, RcStr};
use rustc_hash::FxHashMap;

use crate::identity::compared;
use crate::model::{Model, Onto};

type Axiom = AnnotatedComponent<RcStr>;

/// What a twin and the ones it is a twin of have in common, and its place among them.
type Place = (u64, u32);

/// The place of each twin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatedOrder(HashMap<u64, Place>);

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

    pub(crate) fn order(self) -> StatedOrder {
        let several = self.0.into_iter().filter(|(_, twins)| twins.len() > 1);
        StatedOrder(several.flat_map(|(common, twins)| (0..).zip(twins).map(move |(at, ac)| (ac, (common, at)))).collect())
    }
}

impl StatedOrder {
    /// Add the twins of `other`, which come after these.
    pub(crate) fn then(&mut self, other: &StatedOrder) {
        let after = self.0.values().map(|(_, at)| at + 1).max().unwrap_or(0);
        for (ac, (common, at)) in &other.0 {
            self.0.entry(*ac).or_insert((*common, after + at));
        }
    }

    /// The entry of `ac`, taken out, where it is a twin.
    pub(crate) fn take(&mut self, ac: &Axiom) -> Option<Place> {
        if self.0.is_empty() {
            return None;
        }
        self.0.remove(&entry(ac))
    }

    /// Put `ac`, which an axiom that had the place `at` is now, there.
    pub(crate) fn put(&mut self, ac: &Axiom, at: Place) {
        self.0.insert(entry(ac), at);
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

/// The lines of the twins in a document of functional syntax, which its writer has in an
/// order of its own.
pub(crate) struct Lines(HashMap<String, Vec<(String, String)>>);

impl Lines {
    /// Those of the document of `ont` written with `prefixes`.
    pub(crate) fn of(order: &StatedOrder, ont: &Onto, prefixes: &PrefixMapping) -> Lines {
        let mut lines: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for twins in order.twins(ont) {
            let mut written = twins.clone();
            written.sort();
            for (written, stated) in written.into_iter().zip(twins) {
                let [written, stated] =
                    [written, stated].map(|ac| format!("{}\n", ac.as_functional_with_prefixes(prefixes)));
                // A text may hold a line feed.
                let first = written.split('\n').next().unwrap_or_default().to_string();
                lines.entry(first).or_default().push((written, stated));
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
