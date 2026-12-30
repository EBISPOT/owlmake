//! The subsets a release writes: what the ontology says about the classes of
//! one, with the paths between them that lead through other classes closed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use horned_owl::model::{AnnotationSubject, AnnotationValue, Component};

use super::render::Names;
use super::{Release, OIO, OWL_NOTHING, OWL_THING};
use crate::cmd::owltools_subset::{ontology_of, related, Gaps};
use crate::io::entities::Kind;
use crate::model::Model;

impl Release<'_> {
    /// Every subset something in the ontology or its imports is annotated to be
    /// in, by name, with the classes in it. A subset given by a literal is named
    /// by its text and one given by an IRI by its id.
    pub(super) fn subsets(&self) -> BTreeMap<String, BTreeSet<String>> {
        let names = Names::of(&self.closure());
        let in_subset = format!("{OIO}inSubset");
        // An IRI is what it is used as, and one used as nothing is in no subset.
        let mut kinds: HashMap<String, BTreeSet<Kind>> = HashMap::new();
        for (kind, iri) in self.all().flat_map(crate::io::entities::signature) {
            if iri != OWL_THING && iri != OWL_NOTHING {
                kinds.entry(iri).or_default().insert(kind);
            }
        }
        let mut subsets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for ac in self.all().flat_map(|m| m.ont.iter()) {
            let Component::AnnotationAssertion(aa) = &ac.component else { continue };
            let AnnotationSubject::IRI(subject) = &aa.subject else { continue };
            let Some(kinds) = kinds.get(subject.as_ref()).filter(|_| aa.ann.ap.0.as_ref() == in_subset) else {
                continue;
            };
            if ![Kind::Class, Kind::ObjectProperty, Kind::NamedIndividual].iter().any(|k| kinds.contains(k)) {
                continue;
            }
            let name = match &aa.ann.av {
                AnnotationValue::Literal(l) => l.literal().clone(),
                AnnotationValue::IRI(i) => names.id(i.as_ref()),
                AnnotationValue::AnonymousIndividual(_) => continue,
            };
            let classes = subsets.entry(name).or_default();
            if kinds.contains(&Kind::Class) {
                classes.insert(subject.to_string());
            }
        }
        subsets
    }

    /// The ontology `iri` of the subset `classes`: what the ontology states
    /// about each, and everything it states that is about no class; then, for
    /// two classes of the subset a path relates, that relation, unless a third
    /// of them lies between.
    pub(super) fn subset(&self, classes: &BTreeSet<String>, iri: &str) -> Model {
        let models: Vec<&Model> = self.all().collect();
        let mut classes: HashSet<String> = classes.iter().cloned().collect();
        let relations = related(&models, &mut classes, Gaps::Spanned);
        let made = ontology_of(&self.root, &classes, relations, iri);
        let mut subset = Model::from_parts(made.ont, crate::model::clone_prefixes(&self.root.prefixes));
        subset.plain_literals_typed = self.root.plain_literals_typed;
        subset
    }
}
