//! The subsets a release writes: what the ontology says about the classes of
//! one, with the paths between them that lead through other classes closed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::Result;
use horned_owl::model::{
    AnnotatedComponent, AnnotationSubject, AnnotationValue, ClassExpression as CE, Component, MutableOntology,
    ObjectPropertyExpression as OPE, SubClassOf, SubObjectPropertyExpression as SOPE,
};

use super::render::Names;
use super::{axiom_classes, drop_dangling, is_axiom, Release, OIO, OWL_NOTHING, OWL_THING};
use crate::cmd::owltools_subset::{related, Gaps};
use crate::emulation::Behaviour;
use crate::io::entities::Kind;
use crate::model::{Model, Str};

/// How a class is related to another by the [`Paths`] between them: a subclass of it,
/// or of something that an existential or a universal restriction on a property
/// relates to it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Relation {
    SubClass,
    Some(String),
    Only(String),
}

/// The paths of subclass axioms between classes, over the ontology and all it
/// imports, as [`Behaviour::SubsetsStateOtherRelations`] has them. A path has one
/// relation where the relations of its steps combine: a subclass step leaves the other as it is, two steps over one transitive
/// property are one, and two steps over the parts of a property chain are one
/// over the property it implies. Any other path has none, and is not followed.
struct Paths<'a> {
    steps: HashMap<&'a str, Vec<&'a CE<Str>>>,
    transitive: HashSet<&'a str>,
    chains: BTreeMap<(&'a str, &'a str), &'a str>,
    known: HashMap<String, BTreeSet<(Relation, String)>>,
}

impl<'a> Paths<'a> {
    fn of(root: &'a Model, imports: &'a [Model]) -> Paths<'a> {
        let mut paths =
            Paths { steps: HashMap::new(), transitive: HashSet::new(), chains: BTreeMap::new(), known: HashMap::new() };
        for ac in std::iter::once(root).chain(imports).flat_map(|m| m.ont.iter()) {
            match &ac.component {
                Component::SubClassOf(SubClassOf { sub: CE::Class(sub), sup }) => {
                    paths.steps.entry(sub.0.as_ref()).or_default().push(sup);
                }
                Component::TransitiveObjectProperty(p) => {
                    if let OPE::ObjectProperty(p) = &p.0 {
                        paths.transitive.insert(p.0.as_ref());
                    }
                }
                _ => {}
            }
        }
        // A chain counts where the ontology itself states it.
        for ac in root.ont.iter() {
            let Component::SubObjectPropertyOf(x) = &ac.component else { continue };
            let (SOPE::ObjectPropertyChain(chain), OPE::ObjectProperty(sup)) = (&x.sub, &x.sup) else { continue };
            if let [OPE::ObjectProperty(p), OPE::ObjectProperty(q)] = chain.as_slice() {
                paths.chains.entry((p.0.as_ref(), q.0.as_ref())).or_insert(sup.0.as_ref());
            }
        }
        paths
    }

    fn combined(&self, first: &Relation, then: &Relation) -> Option<Relation> {
        match (first, then) {
            (Relation::SubClass, other) | (other, Relation::SubClass) => Some(other.clone()),
            (Relation::Some(p), Relation::Some(q)) => {
                if p == q && self.transitive.contains(p.as_str()) {
                    return Some(first.clone());
                }
                self.chains.get(&(p.as_str(), q.as_str())).map(|r| Relation::Some(r.to_string()))
            }
            _ => None,
        }
    }

    /// Each class a path with one relation leads to from `class`, with the
    /// relation.
    fn from(&mut self, class: &str) -> BTreeSet<(Relation, String)> {
        if let Some(known) = self.known.get(class) {
            return known.clone();
        }
        let mut reached: BTreeSet<(Relation, String)> = BTreeSet::new();
        let mut open: Vec<(Relation, &CE<Str>)> =
            self.steps.get(class).into_iter().flatten().map(|ce| (Relation::SubClass, *ce)).collect();
        while let Some((relation, ce)) = open.pop() {
            let mut follow = |then: Relation, to: &'a CE<Str>, open: &mut Vec<(Relation, &'a CE<Str>)>| {
                if let Some(combined) = self.combined(&relation, &then) {
                    open.push((combined, to));
                }
            };
            match ce {
                CE::Class(c) => {
                    if reached.insert((relation.clone(), c.0.to_string())) {
                        for next in self.steps.get(c.0.as_ref()).into_iter().flatten() {
                            follow(Relation::SubClass, next, &mut open);
                        }
                    }
                }
                CE::ObjectIntersectionOf(parts) => {
                    for part in parts {
                        follow(Relation::SubClass, part, &mut open);
                    }
                }
                CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce } => {
                    follow(Relation::Some(p.0.to_string()), bce, &mut open);
                }
                CE::ObjectMinCardinality { n, ope: OPE::ObjectProperty(p), bce }
                | CE::ObjectMaxCardinality { n, ope: OPE::ObjectProperty(p), bce }
                | CE::ObjectExactCardinality { n, ope: OPE::ObjectProperty(p), bce }
                    if *n > 0 =>
                {
                    follow(Relation::Some(p.0.to_string()), bce, &mut open);
                }
                CE::ObjectAllValuesFrom { ope: OPE::ObjectProperty(p), bce } => {
                    follow(Relation::Only(p.0.to_string()), bce, &mut open);
                }
                _ => {}
            }
        }
        self.known.insert(class.to_string(), reached.clone());
        reached
    }
}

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
    /// about each, and everything it states that is about no class; then what relates
    /// two of the classes across those left out, as `owltools --extract-ontology-subset`
    /// states it.
    pub(super) fn subset(&self, classes: &BTreeSet<String>, iri: &str) -> Result<Model> {
        let left_out: HashSet<String> = crate::io::entities::signature(&self.root)
            .into_iter()
            .filter(|(k, iri)| *k == Kind::Class && !classes.contains(iri))
            .map(|(_, iri)| iri)
            .collect();
        let mut subset =
            Model::from_parts(Default::default(), crate::model::clone_prefixes(&self.root.prefixes));
        subset.plain_literals_typed = self.root.plain_literals_typed;
        for ac in self.root.ont.iter().filter(|ac| is_axiom(&ac.component)) {
            let kept = match &ac.component {
                Component::SubClassOf(x) => matches!(&x.sub, CE::Class(c) if classes.contains(c.0.as_ref())),
                c @ Component::EquivalentClasses(_) => !axiom_classes(c).is_disjoint(classes),
                Component::AnnotationAssertion(aa) => {
                    matches!(&aa.subject, AnnotationSubject::IRI(i) if !left_out.contains(i.as_ref()))
                }
                _ => true,
            };
            if kept {
                subset.ont.insert(ac.clone());
            }
        }
        let relations = if Behaviour::SubsetsStateOtherRelations.is_reproduced() {
            self.related_by_paths(classes)
        } else {
            related(&self.all().collect::<Vec<_>>(), &mut classes.iter().cloned().collect(), Gaps::Spanned)
        };
        for relation in relations {
            subset.ont.insert(AnnotatedComponent::from(relation));
        }
        drop_dangling(&mut subset);
        drop_dangling(&mut subset);
        subset.ont.insert(AnnotatedComponent::from(Component::OntologyID(horned_owl::model::OntologyID {
            iri: Some(subset.build.iri(iri)),
            viri: None,
        })));
        Ok(subset)
    }

    /// The relation of each two of `classes` that a path relates, unless a third of them
    /// lies between ([`Behaviour::SubsetsStateOtherRelations`]).
    fn related_by_paths(&self, classes: &BTreeSet<String>) -> Vec<Component<Str>> {
        let build = &self.root.build;
        let mut paths = Paths::of(&self.root, &self.imports);
        let mut relations = Vec::new();
        for class in classes {
            let reached: Vec<(Relation, String)> =
                paths.from(class).into_iter().filter(|(_, to)| classes.contains(to)).collect();
            for (relation, to) in &reached {
                let through_another = reached.iter().any(|(first, between)| {
                    paths
                        .from(between)
                        .iter()
                        .any(|(then, end)| end == to && paths.combined(first, then).as_ref() == Some(relation))
                });
                if through_another {
                    continue;
                }
                let target = CE::Class(build.class(to.as_str()));
                let sup = match relation {
                    Relation::SubClass => target,
                    Relation::Some(p) | Relation::Only(p) => CE::ObjectSomeValuesFrom {
                        ope: OPE::ObjectProperty(build.object_property(p.as_str())),
                        bce: Box::new(target),
                    },
                };
                let sub = CE::Class(build.class(class.as_str()));
                relations.push(Component::SubClassOf(SubClassOf { sub, sup }));
            }
        }
        relations
    }
}
