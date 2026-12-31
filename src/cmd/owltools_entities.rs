//! What `om owltools` does to an ontology entity by entity: axioms taken over from an
//! ontology that names the same classes otherwise (`--copy-axioms`), a class replaced by
//! another (`--obsolete-replace`), classes renamed as those they are equivalent to
//! (`--rename-entities-via-equivalent-classes`), and individuals of classes
//! (`--make-default-abox`) or classes of individuals (`--i2c`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Context as _, Result};
use horned_owl::model::{
    AnnotatedComponent, AnnotationAssertion, AnnotationSubject, AnnotationValue, ClassAssertion,
    ClassExpression as CE, Component, DeclareClass, DeclareNamedIndividual, DisjointClasses, EquivalentClasses,
    Individual, Literal, MutableOntology as _, SubClassOf,
};

use crate::cmd::owltools_ops::{entities_of, text_of, HAS_DBXREF, OBO_IN_OWL, OWL_DEPRECATED, RDFS_COMMENT, RDFS_LABEL};
use crate::cmd::owltools_subset::{on_its_own, DEFINITION};
use crate::cmd::reason::ReasonerKind;
use crate::emulation::Behaviour;
use crate::model::{Model, Str};
use crate::sig::kind;

/// How `--copy-axioms` copies.
#[derive(Default)]
pub(crate) struct Copying {
    /// `-d`: what the ontology states already is copied as well.
    pub duplicates: bool,
    /// `-l`: an axiom that may make a class unsatisfiable is not copied.
    pub coherent: bool,
    /// `--no-strict`: only an axiom that makes one so, beside those copied ahead of it.
    pub greedy: bool,
}

/// The components of `model` that are axioms, those its imports lent it among them.
fn axioms(model: &Model) -> impl Iterator<Item = &AnnotatedComponent<Str>> {
    model.ont.iter().filter(|ac| crate::cmd::merge::is_axiom(&ac.component))
}

/// The ontology's own axioms.
fn own(model: &Model) -> impl Iterator<Item = &AnnotatedComponent<Str>> {
    axioms(model).filter(|ac| !model.imported_components.contains(ac))
}

/// `items` as a hash set of them lists them, each beside its hash. Those that share a place
/// in it stand as they are given.
fn in_set_order<T>(items: Vec<(i32, T)>) -> Vec<T> {
    let hashes: Vec<i32> = items.iter().map(|(hash, _)| *hash).collect();
    let mut items: Vec<Option<T>> = items.into_iter().map(|(_, item)| Some(item)).collect();
    crate::owlapi_hash::hashset_order(&hashes).into_iter().filter_map(|at| items[at].take()).collect()
}

/// `axioms` as a hash set of them lists them, those that share a place in it in their
/// natural order.
fn axioms_in_set_order<'a>(
    model: &Model,
    axioms: impl Iterator<Item = &'a AnnotatedComponent<Str>>,
) -> Vec<&'a AnnotatedComponent<Str>> {
    let order = model.natural_order();
    let mut axioms: Vec<&AnnotatedComponent<Str>> = axioms.collect();
    axioms.sort_by(|a, b| order.axiom(a, b));
    in_set_order(axioms.into_iter().map(|ac| (crate::owlapi_hash::any_axiom_hash(ac, order), ac)).collect())
}

/// What `mapping` says each class is in `target`: of the classes one of its axioms makes
/// equivalent, the one that is a subclass there.
fn mapped(mapping: &Model, target: &Model) -> HashMap<String, String> {
    let there: HashSet<&str> = own(target)
        .filter_map(|ac| match &ac.component {
            Component::SubClassOf(SubClassOf { sub: CE::Class(sub), .. }) => Some(&*sub.0),
            _ => None,
        })
        .collect();
    let mut map = HashMap::new();
    for ac in axioms_in_set_order(mapping, axioms(mapping)) {
        let Component::EquivalentClasses(EquivalentClasses(members)) = &ac.component else { continue };
        let classes: Vec<(i32, &str)> =
            members.iter().filter_map(named).map(|class| (crate::owlapi_hash::class_hash(class), class)).collect();
        for class in in_set_order(classes.clone()).into_iter().filter(|class| there.contains(class)) {
            for (_, other) in &classes {
                map.insert(other.to_string(), class.to_string());
            }
        }
    }
    map
}

/// What an annotation says of its subject, whatever its property and its case: another
/// that says the same is none to copy.
fn said(assertion: &AnnotationAssertion<Str>) -> Option<(String, String)> {
    let AnnotationSubject::IRI(subject) = &assertion.subject else { return None };
    let text = match &assertion.ann.av {
        AnnotationValue::Literal(literal) => literal.literal().to_lowercase(),
        AnnotationValue::IRI(iri) => iri.to_lowercase(),
        AnnotationValue::AnonymousIndividual(node) => node.0.to_lowercase(),
    };
    Some((subject.to_string(), text))
}

/// `--copy-axioms`: the subclass axioms between named classes of `source`, and what it says
/// of its classes, as axioms of the classes of `target` that `mapping` makes them. Each is
/// annotated with the class it is said of there: `oboInOwl:source`, or
/// `oboInOwl:hasDbXref` for a synonym.
pub(crate) fn copied(target: &Model, source: &Model, mapping: &Model, how: &Copying) -> Result<BTreeSet<AnnotatedComponent<Str>>> {
    let map = mapped(mapping, target);
    let mut stated: HashSet<&Component<Str>> = HashSet::new();
    let mut texts: HashSet<(String, String)> = HashSet::new();
    for ac in own(target) {
        stated.insert(&ac.component);
        if let Component::AnnotationAssertion(assertion) = &ac.component {
            texts.extend(said(assertion));
        }
    }
    let mut from: Vec<&AnnotatedComponent<Str>> = own(source).collect();
    if how.coherent || how.greedy {
        let suspect = match how.greedy {
            true => incoherent(target, source, mapping)?,
            false => in_the_module_of_the_unsatisfiable(target, source, mapping)?,
        };
        println!("ORIG:{}", from.len());
        println!("INCOHERENCY-CAUSING AXIOMS:{}", suspect.len());
        from.retain(|ac| !suspect.contains(*ac));
        println!("NEW:{}", from.len());
    }
    let build = &target.build;
    let said_there = |class: &str, property: &str| {
        let id = class.rsplit('/').next().unwrap_or(class).replace('_', ":");
        BTreeSet::from([text_of(build, "", property, id).ann])
    };
    let source_of = format!("{OBO_IN_OWL}source");
    let mut out = BTreeSet::new();
    for ac in from {
        match &ac.component {
            Component::SubClassOf(SubClassOf { sub: CE::Class(sub), sup: CE::Class(sup) }) if sub != sup => {
                let (Some(to), Some(above)) = (map.get(&*sub.0), map.get(&*sup.0)) else { continue };
                let class = |iri: &String| CE::Class(build.class(iri.as_str()));
                let component = Component::SubClassOf(SubClassOf { sub: class(to), sup: class(above) });
                if how.duplicates || !stated.contains(&component) {
                    out.insert(AnnotatedComponent { component, ann: said_there(&sub.0, &source_of) });
                }
            }
            Component::AnnotationAssertion(assertion) => {
                let AnnotationSubject::IRI(subject) = &assertion.subject else { continue };
                let Some(to) = map.get(&**subject) else { continue };
                let copy = AnnotationAssertion { subject: build.iri(to.as_str()).into(), ann: assertion.ann.clone() };
                let property = if assertion.ann.ap.0.contains("Synonym") { HAS_DBXREF } else { &source_of };
                let again = said(&copy).is_some_and(|said| texts.contains(&said));
                let component = Component::AnnotationAssertion(copy);
                if how.duplicates || !again && !stated.contains(&component) {
                    out.insert(AnnotatedComponent { component, ann: said_there(subject, property) });
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The ontologies together, each with what it imports.
fn together(models: &[&Model]) -> Model {
    let mut all = Model::new();
    for ac in models.iter().flat_map(|model| axioms(model)) {
        all.ont.insert(ac.clone());
    }
    all
}

/// The axioms of `source` in the ⊥-module of the classes that are unsatisfiable in the three
/// ontologies together.
fn in_the_module_of_the_unsatisfiable(target: &Model, source: &Model, mapping: &Model) -> Result<HashSet<AnnotatedComponent<Str>>> {
    let all = together(&[target, mapping, source]);
    let found = crate::cmd::reason::named_superclasses(&all, ReasonerKind::Elk)?;
    if !found.consistent {
        anyhow::bail!("owltools --copy-axioms: the three ontologies together are inconsistent");
    }
    let seeds: HashSet<String> =
        found.unsatisfiable.into_iter().filter(|class| !crate::cmd::owltools_ops::is_builtin_class(class)).collect();
    let module = crate::extract::extract(&all, &seeds, crate::extract::Method::Bot);
    let module: HashSet<&AnnotatedComponent<Str>> = axioms(&module).collect();
    println!("Axiom in unsat module: {}", module.len());
    println!("Axioms to be filtered: {}", module.len());
    let plain = |ac: &AnnotatedComponent<Str>| AnnotatedComponent { component: ac.component.clone(), ann: Default::default() };
    Ok(axioms(source).filter(|ac| module.contains(*ac) || module.contains(&plain(ac))).cloned().collect())
}

/// The axioms of `source` each of which makes a class unsatisfiable, beside the axioms of
/// `target` and `mapping` and those of `source` ahead of it that do not, in the order of a
/// hash set of them.
fn incoherent(target: &Model, source: &Model, mapping: &Model) -> Result<HashSet<AnnotatedComponent<Str>>> {
    let mut taken = together(&[target, mapping]);
    let waiting = axioms_in_set_order(source, axioms(source));
    let is_coherent = |model: &Model| -> Result<bool> {
        let found = crate::cmd::reason::named_superclasses(model, ReasonerKind::Elk)?;
        Ok(found.consistent && found.unsatisfiable.iter().all(|class| crate::cmd::owltools_ops::is_builtin_class(class)))
    };
    let with = |model: &Model, more: &[&AnnotatedComponent<Str>]| {
        let mut model = model.clone();
        for ac in more {
            model.ont.insert((*ac).clone());
        }
        model
    };
    let mut out = HashSet::new();
    let mut at = 0;
    for ac in &waiting {
        println!("TESTING: {}", crate::io::owlfunc::render_component_simple(ac));
    }
    // An axiom takes no unsatisfiable class away, so the first that makes one is found by
    // halving those that are left.
    while at < waiting.len() && !is_coherent(&with(&taken, &waiting[at..]))? {
        let (mut coherent, mut not) = (at, waiting.len());
        while not - coherent > 1 {
            let middle = coherent + (not - coherent) / 2;
            match is_coherent(&with(&taken, &waiting[at..middle]))? {
                true => coherent = middle,
                false => not = middle,
            }
        }
        taken = with(&taken, &waiting[at..coherent]);
        out.insert(waiting[coherent].clone());
        at = coherent + 1;
    }
    Ok(out)
}

/// `--obsolete-replace OLD NEW`: whatever names the class `old` names `new`, but for the
/// comments and definitions of `old`, which stay, and its labels. `old` is a class still,
/// deprecated and called `obsolete …`, whose replacement is `new`, and what it was called is
/// an exact synonym of `new`. What was stated of the two together would say of `new` that it
/// is below itself, equivalent to itself or apart from itself, and goes. `rename` renames in
/// every ontology that is open.
pub(crate) fn replace_obsolete(model: &mut Model, old: &str, new: &str, rename: impl FnOnce(&mut Model)) -> Result<()> {
    let names = crate::cmd::release_runner::render::Names::of(model);
    let label = names.label(old).with_context(|| format!("owltools --obsolete-replace: <{old}> has no label"))?.to_string();
    let (old_id, new_id) = (names.id(old), names.id(new));
    let texts_go = Behaviour::ReplacedClassesLoseTheirTexts.is_reproduced();
    let mut stays: Vec<AnnotatedComponent<Str>> = on_its_own(model, |model| {
        let gone: Vec<AnnotatedComponent<Str>> = model
            .ont
            .iter()
            .filter(|ac| match &ac.component {
                Component::AnnotationAssertion(AnnotationAssertion { subject: AnnotationSubject::IRI(subject), ann }) => {
                    **subject == *old && [RDFS_LABEL, RDFS_COMMENT, DEFINITION].contains(&&*ann.ap.0)
                }
                _ => false,
            })
            .cloned()
            .collect();
        for ac in &gone {
            model.ont.remove(ac);
        }
        if !Behaviour::ReplacementsAreBelowThemselves.is_reproduced() {
            let of_both: Vec<_> = model.ont.iter().filter(|ac| relates_only(&ac.component, old, new)).cloned().collect();
            for ac in &of_both {
                model.ont.remove(ac);
            }
        }
        gone
    });
    let is_label = |ac: &AnnotatedComponent<Str>| {
        matches!(&ac.component, Component::AnnotationAssertion(aa) if *aa.ann.ap.0 == *RDFS_LABEL)
    };
    stays.retain(|ac| !texts_go && !is_label(ac));
    rename(model);
    on_its_own(model, |model| {
        for ac in stays {
            model.ont.insert(ac);
        }
        let build = &model.build;
        let text = |of: &str, property: &str, text: String| Component::AnnotationAssertion(text_of(build, of, property, text));
        let mut deprecated = text_of(build, old, OWL_DEPRECATED, String::new());
        deprecated.ann.av = AnnotationValue::Literal(Literal::Datatype {
            literal: "true".to_string(),
            datatype_iri: build.iri("http://www.w3.org/2001/XMLSchema#boolean"),
        });
        let mut replaced_by = text_of(build, old, "http://purl.obolibrary.org/obo/IAO_0100001", new_id);
        if !Behaviour::ReplacementsAreTexts.is_reproduced() {
            replaced_by.ann.av = AnnotationValue::IRI(build.iri(new));
        }
        let synonym = AnnotatedComponent {
            component: text(new, &format!("{OBO_IN_OWL}hasExactSynonym"), label.clone()),
            ann: BTreeSet::from([text_of(build, "", HAS_DBXREF, old_id).ann]),
        };
        let stated = [
            Component::DeclareClass(DeclareClass(build.class(old))),
            Component::AnnotationAssertion(deprecated),
            text(old, RDFS_LABEL, format!("obsolete {label}")),
            Component::AnnotationAssertion(replaced_by),
        ];
        for axiom in stated.map(AnnotatedComponent::from).into_iter().chain([synonym]) {
            model.ont.insert(axiom);
        }
    });
    Ok(())
}

/// Whether an axiom says that the class `one` is below the class `other`, or the other way
/// round, or that the two are equivalent or disjoint, and nothing of another expression.
fn relates_only(axiom: &Component<Str>, one: &str, other: &str) -> bool {
    let of_the_two = |ce: &CE<Str>| named(ce).is_some_and(|class| class == one || class == other);
    match axiom {
        Component::SubClassOf(SubClassOf { sub, sup }) => sub != sup && of_the_two(sub) && of_the_two(sup),
        Component::EquivalentClasses(EquivalentClasses(members)) | Component::DisjointClasses(DisjointClasses(members)) => {
            members.iter().all(of_the_two) && members.iter().any(|member| *member != members[0])
        }
        _ => false,
    }
}

/// `--rename-entities-via-equivalent-classes [-p PREFIX] [-q PREFIX]`: the name each class of
/// the ontology, and each entity it annotates, is to have: that of a named class one of
/// `models` states it to be equivalent to. With the prefixes, only an IRI that starts with
/// the one is renamed, and only to one that starts with the other.
pub(crate) fn names_of_equivalents(model: &Model, models: &[&Model], from: Option<&str>, to: Option<&str>) -> HashMap<String, String> {
    let starts = |iri: &str, prefix: Option<&str>| prefix.is_none_or(|prefix| iri.starts_with(prefix));
    let mut renamed: BTreeSet<String> = BTreeSet::new();
    for ac in own(model) {
        renamed.extend(entities_of(&ac.component, kind::CLASS));
        if let Component::AnnotationAssertion(AnnotationAssertion { subject: AnnotationSubject::IRI(subject), .. }) = &ac.component {
            renamed.insert(subject.to_string());
        }
    }
    renamed.retain(|iri| starts(iri, from));
    let mut names = HashMap::new();
    for model in models {
        let mut stated: BTreeMap<&str, Vec<&AnnotatedComponent<Str>>> = BTreeMap::new();
        for ac in own(model) {
            let Component::EquivalentClasses(EquivalentClasses(members)) = &ac.component else { continue };
            for class in members.iter().filter_map(named).filter(|class| renamed.contains(*class)) {
                stated.entry(class).or_default().push(ac);
            }
        }
        for (class, axioms) in stated {
            // The set the names are listed from has a place for each axiom to begin with, and
            // the class itself is in it. Of two in one place, the one that was put there last
            // is last.
            let mut places = axioms.len().next_power_of_two();
            let mut equivalents: Vec<&CE<Str>> = Vec::new();
            for ac in axioms_in_set_order(model, axioms.into_iter()) {
                let Component::EquivalentClasses(EquivalentClasses(members)) = &ac.component else { continue };
                for member in crate::io::natural_order::sorted_set(members, |a, b| model.natural_order().ce(a, b)) {
                    if !equivalents.contains(&member) {
                        equivalents.push(member);
                    }
                }
            }
            while equivalents.len() > places * 3 / 4 {
                places *= 2;
            }
            let place = |class: &str| {
                let hash = crate::owlapi_hash::class_hash(class) as u32;
                (hash ^ (hash >> 16)) as usize & (places - 1)
            };
            let others = equivalents.into_iter().filter_map(named).filter(|other| *other != class && starts(other, to));
            if let Some(last) = others.max_by_key(|other| place(other)) {
                names.insert(class.to_string(), last.to_string());
            }
        }
    }
    names
}

fn named(expression: &CE<Str>) -> Option<&str> {
    match expression {
        CE::Class(class) => Some(&*class.0),
        _ => None,
    }
}

/// `--make-default-abox`: each class, those of the imports too, has an individual of its own
/// IRI.
pub(crate) fn individuals_of_classes(model: &mut Model) {
    let classes: BTreeSet<String> = model.ont.iter().flat_map(|ac| entities_of(&ac.component, kind::CLASS)).collect();
    on_its_own(model, |model| {
        for class in &classes {
            let individual = model.build.named_individual(class.as_str());
            model.ont.insert(Component::DeclareNamedIndividual(DeclareNamedIndividual(individual.clone())));
            let ce = CE::Class(model.build.class(class.as_str()));
            model.ont.insert(Component::ClassAssertion(ClassAssertion { ce, i: Individual::Named(individual) }));
        }
    });
}

/// `--i2c [-s]`: each individual the ontology says is of a class is a subclass of it
/// instead. `alone` leaves nothing else in the ontology.
pub(crate) fn classes_of_individuals(model: &mut Model, alone: bool) {
    on_its_own(model, |model| {
        let mut classes: Vec<Component<Str>> = Vec::new();
        let mut gone: Vec<AnnotatedComponent<Str>> = Vec::new();
        for ac in model.ont.iter() {
            match &ac.component {
                Component::ClassAssertion(ClassAssertion { ce, i: Individual::Named(individual) }) => {
                    let sub = CE::Class(model.build.class(&*individual.0));
                    classes.push(Component::SubClassOf(SubClassOf { sub, sup: ce.clone() }));
                }
                Component::DeclareNamedIndividual(_) => {}
                other if alone && crate::cmd::merge::is_axiom(other) => {}
                _ => continue,
            }
            gone.push(ac.clone());
        }
        for ac in &gone {
            model.ont.remove(ac);
        }
        for class in classes {
            model.ont.insert(class);
        }
    });
}
