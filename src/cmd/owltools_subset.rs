//! Cutting an ontology down, as `owltools` does: to the classes of a subset, or to
//! the axioms of some properties, and what is left dangling with it.
//!
//! - [`extract_ontology_subset`] — `--extract-ontology-subset`;
//! - [`make_subset_by_properties`] — `--make-subset-by-properties`;
//! - [`remove_classes`] — `--remove-subset`, `--remove-classes-in-idspace` and
//!   `--remove-external-classes`; [`keep_classes`] — `--extract-subset`;
//! - [`remove_axioms`] — `--remove-axioms`, `--remove-disjoints` and `--remove-abox`,
//!   and [`remove_axioms_about`];
//! - [`remove_annotations`] — `--remove-annotation-assertions`;
//! - [`remove_dangling`] — `--remove-dangling`.
//!
//! Each of them works on the ontology's own axioms. What the ontology imports is
//! read with it — it says what is in a subset, what a property is called and how
//! classes are related — and stays an import.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use horned_owl::model::{
    AnnotatedComponent, AnnotationSubject, AnnotationValue, ClassExpression as CE, Component, MutableOntology as _,
    ObjectPropertyExpression as OPE, SubClassOf,
};

use crate::cmd::owltools_graph::{AssertedGraph, Link, Relations};
use crate::cmd::owltools_ops::{object_properties_in, RDFS_LABEL};
use crate::io::obo::iri_identifier;
use crate::model::{Model, Str};

const IN_SUBSET: &str = "http://www.geneontology.org/formats/oboInOwl#inSubset";

/// Run `change` over the axioms of the ontology itself, with those its imports lent
/// it set aside. What it imports counts again afterwards.
pub(crate) fn on_its_own<T>(model: &mut Model, change: impl FnOnce(&mut Model) -> T) -> T {
    crate::cmd::set_imports_apart(model);
    let changed = change(model);
    crate::cmd::take_imports_back(model);
    changed
}

/// The classes that `models` state to be in the subset `name`: an
/// `oboInOwl:inSubset` with that text, or with an IRI whose identifier it is —
/// `slim` for `…/obo/x#slim`. An IRI with no `#` is its own identifier.
pub(crate) fn classes_in_subset<'a>(models: impl Iterator<Item = &'a Model> + Clone, name: &str) -> HashSet<String> {
    let mut stated: HashSet<String> = HashSet::new();
    for ac in models.clone().flat_map(|model| model.ont.iter()) {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        let (IN_SUBSET, AnnotationSubject::IRI(subject)) = (aa.ann.ap.0.as_ref(), &aa.subject) else { continue };
        let named = match &aa.ann.av {
            AnnotationValue::IRI(iri) => iri_identifier(iri) == name,
            AnnotationValue::Literal(text) => text.literal() == name,
            _ => false,
        };
        if named {
            stated.insert(subject.to_string());
        }
    }
    let mut classes: HashSet<String> = HashSet::new();
    for model in models {
        classes.extend(classes_of(model).into_iter().filter(|class| stated.contains(class)));
    }
    classes
}

/// The classes the axioms of `model` name.
fn classes_of(model: &Model) -> HashSet<String> {
    model.ont.iter().flat_map(|ac| crate::cmd::owltools_ops::entities_of(&ac.component, crate::sig::kind::CLASS)).collect()
}

/// The classes with the identifiers `ids`, those that are declared and are no
/// merged-away id of another. An identifier that is none of them is reported.
fn classes_of_ids<'a>(models: impl Iterator<Item = &'a Model>, ids: &[String]) -> HashSet<String> {
    const REASON: &str = "http://purl.obolibrary.org/obo/IAO_0000231";
    const MERGED: &str = "http://purl.obolibrary.org/obo/IAO_0000227";
    const REPLACED_BY: &str = "http://purl.obolibrary.org/obo/IAO_0100001";
    let mut declared: HashSet<String> = HashSet::new();
    let mut said: HashMap<String, [bool; 3]> = HashMap::new();
    for ac in models.flat_map(|model| model.ont.iter()) {
        match &ac.component {
            Component::DeclareClass(c) => {
                declared.insert(c.0 .0.to_string());
            }
            Component::AnnotationAssertion(aa) => {
                let AnnotationSubject::IRI(subject) = &aa.subject else { continue };
                let which = match (aa.ann.ap.0.as_ref(), &aa.ann.av) {
                    ("http://www.w3.org/2002/07/owl#deprecated", _) => 0,
                    (REASON, AnnotationValue::IRI(iri)) if iri.as_ref() == MERGED => 1,
                    (REPLACED_BY, _) => 2,
                    _ => continue,
                };
                said.entry(subject.to_string()).or_default()[which] = true;
            }
            _ => {}
        }
    }
    let mut classes = HashSet::new();
    for id in ids {
        let iri = crate::io::obo::expand_obo_id(id);
        if declared.contains(&iri) && said.get(&iri) != Some(&[true; 3]) {
            classes.insert(iri);
        } else {
            eprintln!("warning: owltools --extract-ontology-subset: no class has the identifier `{id}`");
        }
    }
    classes
}

/// What becomes of the classes that stand between two classes of a subset.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gaps {
    /// `--fill-gaps`: every class above one of the subset is part of it.
    Filled,
    /// The classes are left out, and what they relate is stated: `x` is a `z`
    /// where `x` is a `y` and `y` is a `z`.
    Spanned,
    /// `--minimal`: they are left out, and so is every relation that goes over one.
    Left,
}

/// The classes `--extract-ontology-subset` starts from, and the ontology it makes.
#[derive(Default)]
pub struct Subset {
    /// `-s|--subset NAME`: the classes stated to be in it.
    pub name: Option<String>,
    /// `-i|--input-file FILE`: the classes with the identifiers it lists.
    pub ids: Vec<String>,
    /// `-u|--uri|--iri IRI`: what the ontology is called; `…/obo/ID-subset` where
    /// it is not given, by the id of the ontology it is taken from.
    pub iri: Option<String>,
}

/// `--extract-ontology-subset [-s NAME] [-i FILE] [--fill-gaps|--minimal] [-u IRI]`:
/// a new ontology of the classes of a subset, that imports nothing.
///
/// It holds the annotations of the classes, the subclass axioms of each, every
/// equivalence that names one, and every axiom of another kind; then whatever names
/// an entity the subset says nothing of goes ([`drop_dangling`]). `gaps` says what
/// becomes of the classes left out in between.
///
/// `support` are the other ontologies the command was given: they too say what is in
/// the subset and how its classes are related.
pub fn extract_ontology_subset(mut model: Model, support: &[&Model], subset: &Subset, gaps: Gaps) -> Model {
    let closure = || std::iter::once(&model).chain(support.iter().copied());
    let mut classes = classes_of_ids(closure(), &subset.ids);
    if let Some(name) = &subset.name {
        classes.extend(classes_in_subset(closure(), name));
    }
    if classes.is_empty() {
        eprintln!("warning: owltools --extract-ontology-subset: the subset is empty");
    }
    let iri = subset.iri.clone().unwrap_or_else(|| {
        let id = crate::build::model_ontology_id(&model).0.map(|iri| crate::io::obo::ontology_name(&iri));
        format!("http://purl.obolibrary.org/obo/{}-subset", id.as_deref().unwrap_or("null"))
    });
    let relations = related(&closure().collect::<Vec<_>>(), &mut classes, gaps);
    crate::cmd::set_imports_apart(&mut model);
    ontology_of(&model, &classes, relations, &iri)
}

/// What the ontologies `models` relate the classes of a subset by, across those that
/// are left out ([`Gaps::Spanned`]); or with [`Gaps::Filled`] nothing, and `classes` is
/// given every class above one of them.
pub(crate) fn related(models: &[&Model], classes: &mut HashSet<String>, gaps: Gaps) -> Vec<Component<Str>> {
    if gaps == Gaps::Left {
        return Vec::new();
    }
    let graph = AssertedGraph::of(models.iter().copied());
    if gaps == Gaps::Filled {
        *classes = graph.ancestors(classes);
        return Vec::new();
    }
    let build = &models[0].build;
    let mut stated = Vec::new();
    for (class, link, other) in Relations::between(&graph, models.iter().copied(), classes).direct() {
        let filler = CE::Class(build.class(other));
        let sup = match link {
            Link::SubClassOf => filler,
            Link::Some(ope) => CE::ObjectSomeValuesFrom { ope, bce: Box::new(filler) },
            Link::Only(ope) => CE::ObjectAllValuesFrom { ope, bce: Box::new(filler) },
            _ => continue,
        };
        stated.push(Component::SubClassOf(SubClassOf { sub: CE::Class(build.class(class)), sup }));
    }
    stated
}

/// The ontology `iri` of the subset `classes` of `model`, whose own axioms are all it
/// holds, with what `relations` state of them ([`extract_ontology_subset`]).
pub(crate) fn ontology_of(model: &Model, classes: &HashSet<String>, relations: Vec<Component<Str>>, iri: &str) -> Model {
    let left_out: HashSet<String> = classes_of(model).into_iter().filter(|class| !classes.contains(class)).collect();
    let mut kept: Vec<AnnotatedComponent<Str>> = model
        .ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) | Component::OntologyAnnotation(_) => false,
            Component::SubClassOf(sc) => matches!(&sc.sub, CE::Class(c) if classes.contains(c.0.as_ref())),
            Component::EquivalentClasses(_) => {
                crate::cmd::owltools_ops::entities_of(&ac.component, crate::sig::kind::CLASS).iter().any(|c| classes.contains(c))
            }
            Component::AnnotationAssertion(aa) => {
                matches!(&aa.subject, AnnotationSubject::IRI(i) if !left_out.contains(i.as_ref()))
            }
            _ => true,
        })
        .cloned()
        .collect();
    kept.extend(relations.into_iter().map(AnnotatedComponent::from));

    let mut ont = crate::model::Onto::new();
    ont.insert(Component::OntologyID(horned_owl::model::OntologyID { iri: Some(model.build.iri(iri)), viri: None }));
    for ac in drop_dangling(kept) {
        ont.insert(ac);
    }
    let mut out = Model::from_parts(ont, Default::default());
    out.plain_literals_typed = model.plain_literals_typed;
    out.new_document_format();
    out
}

/// The properties `--make-subset-by-properties` keeps, and what it does of the
/// entities nothing is said of.
pub struct ByProperties<'a> {
    /// Each by its identifier, its IRI, its label or its shorthand; `ALL-PROPERTIES`
    /// is every one the ontology names, and one that no property has is none.
    pub names: &'a [String],
    pub dangling: Dangling,
}

/// What `--make-subset-by-properties` does of the axioms that name an entity the
/// ontology says nothing of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dangling {
    /// They go, and an ontology that has one before is refused.
    Refused,
    /// `-f`: they go.
    Removed,
    /// `-n`: they stay.
    Kept,
}

/// `--make-subset-by-properties [-f] [-n] PROPERTY…`: remove every axiom that names
/// an object property outside the list. Where the axiom is `SubClassOf(X, p some Y)`
/// with a named `X`, `SubClassOf(X, q some Y)` takes its place for each `q` of the
/// list above `p`.
pub fn make_subset_by_properties(mut model: Model, keep: &ByProperties) -> Result<Model> {
    let named: Vec<String> =
        keep.names.iter().filter_map(|name| crate::cmd::owltools_ops::resolve_property(&model, name)).collect();
    on_its_own(&mut model, |model| {
        let mut filter: HashSet<String> = named.into_iter().collect();
        if keep.names.iter().any(|name| name == "ALL-PROPERTIES") {
            filter.extend(model.ont.iter().flat_map(|ac| object_properties_in(&ac.component)));
        }
        if keep.dangling == Dangling::Refused {
            let lost = dangling_axioms(&model.ont.iter().cloned().collect::<Vec<_>>()).len();
            if lost > 0 {
                anyhow::bail!(
                    "owltools --make-subset-by-properties: {lost} axioms name an entity that has no annotation, and \
                     would be lost: `-f` removes them, `-n` keeps them"
                );
            }
        }
        let supers = super_property_map(model);
        let mut gone: Vec<AnnotatedComponent<Str>> = Vec::new();
        let mut added: Vec<AnnotatedComponent<Str>> = Vec::new();
        for ac in model.ont.iter() {
            if object_properties_in(&ac.component).iter().all(|p| filter.contains(p)) {
                continue;
            }
            gone.push(ac.clone());
            let Component::SubClassOf(sc) = &ac.component else { continue };
            let (CE::Class(_), CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce }) = (&sc.sub, &sc.sup) else {
                continue;
            };
            for wider in super_properties(p.0.as_ref(), &supers).iter().filter(|q| filter.contains(*q)) {
                let ope = OPE::ObjectProperty(model.build.object_property(wider.as_str()));
                let sup = CE::ObjectSomeValuesFrom { ope, bce: bce.clone() };
                added.push(Component::SubClassOf(SubClassOf { sub: sc.sub.clone(), sup }).into());
            }
        }
        for ac in &gone {
            model.ont.remove(ac);
        }
        for ac in added {
            model.ont.insert(ac);
        }
        if keep.dangling != Dangling::Kept {
            remove_all_dangling(model);
        }
        Ok(())
    })?;
    Ok(model)
}

/// Remove `classes` from the ontology: what it says of each, as its annotations, what
/// it is a subclass of, equivalent to and disjoint with. Then whatever names an entity
/// the ontology says nothing of goes, unless they are to stay.
pub(crate) fn remove_classes(model: &mut Model, classes: &HashSet<String>, keep_dangling: bool) {
    on_its_own(model, |model| {
        let named = |ce: &CE<Str>| matches!(ce, CE::Class(c) if classes.contains(c.0.as_ref()));
        let gone: Vec<AnnotatedComponent<Str>> = model
            .ont
            .iter()
            .filter(|ac| match &ac.component {
                Component::AnnotationAssertion(aa) => {
                    matches!(&aa.subject, AnnotationSubject::IRI(iri) if classes.contains(iri.as_ref()))
                }
                Component::SubClassOf(sc) => named(&sc.sub),
                Component::EquivalentClasses(eq) => eq.0.iter().any(named),
                Component::DisjointClasses(disjoint) => disjoint.0.iter().any(named),
                Component::DisjointUnion(union) => classes.contains(union.0 .0.as_ref()),
                _ => false,
            })
            .cloned()
            .collect();
        for ac in &gone {
            model.ont.remove(ac);
        }
        if !keep_dangling {
            remove_all_dangling(model);
        }
    });
}

/// Remove every class of the ontology but `classes` ([`remove_classes`]).
pub(crate) fn keep_classes(model: &mut Model, classes: &HashSet<String>, keep_dangling: bool) {
    let others = on_its_own(model, |model| classes_of(model)).into_iter().filter(|class| !classes.contains(class));
    remove_classes(model, &others.collect(), keep_dangling);
}

/// The classes of `models` whose identifier is of the id space `space`, `X:1` of `X`.
pub(crate) fn classes_in_idspace<'a>(models: impl Iterator<Item = &'a Model>, space: &str) -> HashSet<String> {
    let space = format!("{space}:");
    models.flat_map(classes_of).filter(|class| iri_identifier(class).starts_with(&space)).collect()
}

/// `--remove-external-classes [-k] SPACE`: keep the classes whose identifier is of the id
/// space `space`, in any case of its letters, alone ([`keep_classes`]).
pub(crate) fn keep_idspace(model: &mut Model, space: &str, keep_dangling: bool) {
    let space = format!("{}:", space.to_lowercase());
    let own = on_its_own(model, |model| classes_of(model));
    let kept = own.into_iter().filter(|class| iri_identifier(class).to_lowercase().starts_with(&space));
    keep_classes(model, &kept.collect(), keep_dangling);
}

/// `--remove-axioms-about [-v] SPACE`: remove what the ontology says of each class of
/// the id space `space`, in any case of its letters, or with `others` of every other
/// class, its declaration too. What names the class elsewhere stays.
pub(crate) fn remove_axioms_about(model: &mut Model, space: &str, others: bool) {
    let space = format!("{}:", space.to_lowercase());
    on_its_own(model, |model| {
        let classes: HashSet<String> = classes_of(model)
            .into_iter()
            .filter(|class| iri_identifier(class).to_lowercase().starts_with(&space) != others)
            .collect();
        remove_classes(model, &classes, true);
        for class in classes {
            model.ont.remove(&Component::DeclareClass(horned_owl::model::DeclareClass(model.build.class(class))).into());
        }
    });
}

/// A type of axiom, by the name `-t|--axiom-type` gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct AxiomKind(pub(crate) horned_owl::model::ComponentKind);

impl AxiomKind {
    pub(crate) fn named(name: &str) -> Option<Self> {
        use horned_owl::model::ComponentKind as K;
        Some(AxiomKind(match name {
            "SubClassOf" => K::SubClassOf,
            "EquivalentClasses" => K::EquivalentClasses,
            "DisjointClasses" => K::DisjointClasses,
            "DisjointUnion" => K::DisjointUnion,
            "ClassAssertion" => K::ClassAssertion,
            "SameIndividual" => K::SameIndividual,
            "DifferentIndividuals" => K::DifferentIndividuals,
            "ObjectPropertyAssertion" => K::ObjectPropertyAssertion,
            "NegativeObjectPropertyAssertion" => K::NegativeObjectPropertyAssertion,
            "DataPropertyAssertion" => K::DataPropertyAssertion,
            "NegativeDataPropertyAssertion" => K::NegativeDataPropertyAssertion,
            "ObjectPropertyDomain" => K::ObjectPropertyDomain,
            "ObjectPropertyRange" => K::ObjectPropertyRange,
            "DisjointObjectProperties" => K::DisjointObjectProperties,
            "EquivalentObjectProperties" => K::EquivalentObjectProperties,
            "InverseObjectProperties" => K::InverseObjectProperties,
            "FunctionalObjectProperty" => K::FunctionalObjectProperty,
            "InverseFunctionalObjectProperty" => K::InverseFunctionalObjectProperty,
            "SymmetricObjectProperty" => K::SymmetricObjectProperty,
            "AsymmetricObjectProperty" => K::AsymmetricObjectProperty,
            "TransitiveObjectProperty" => K::TransitiveObjectProperty,
            "ReflexiveObjectProperty" => K::ReflexiveObjectProperty,
            "IrreflexiveObjectProperty" => K::IrreflexiveObjectProperty,
            "DataPropertyDomain" => K::DataPropertyDomain,
            "DataPropertyRange" => K::DataPropertyRange,
            "SubDataPropertyOf" => K::SubDataPropertyOf,
            "EquivalentDataProperties" => K::EquivalentDataProperties,
            "DisjointDataProperties" => K::DisjointDataProperties,
            "FunctionalDataProperty" => K::FunctionalDataProperty,
            "DatatypeDefinition" => K::DatatypeDefinition,
            "HasKey" => K::HasKey,
            "Rule" => K::Rule,
            "AnnotationAssertion" => K::AnnotationAssertion,
            "SubAnnotationPropertyOf" => K::SubAnnotationPropertyOf,
            "AnnotationPropertyRangeOf" => K::AnnotationPropertyRange,
            "AnnotationPropertyDomain" => K::AnnotationPropertyDomain,
            _ => return None,
        }))
    }
}

/// Remove the axioms of the types `kinds` from the ontology, and from what it imports
/// where it is the `whole` closure's that go. A declaration that is annotated stays.
pub(crate) fn remove_axioms(model: &mut Model, kinds: &[AxiomKind], whole: bool) {
    use horned_owl::model::{ComponentKind, Kinded as _};
    let of_kinds = |axioms: &[&AnnotatedComponent<Str>]| -> Vec<AnnotatedComponent<Str>> {
        axioms
            .iter()
            .filter(|ac| kinds.contains(&AxiomKind(ac.kind())))
            .filter(|ac| ac.ann.is_empty() || ac.kind() != ComponentKind::DeclareNamedIndividual)
            .map(|ac| (*ac).clone())
            .collect()
    };
    let (own, imported) = by_document(model);
    let gone = [of_kinds(&own), if whole { of_kinds(&imported) } else { Vec::new() }];
    remove_from_each(model, gone);
}

/// `--remove-tbox`: `model` without its classes and those of what it imports — their
/// declarations, their annotations and the axioms that relate one class expression to
/// another. What a property, an individual or a key says of a class stays. The classes of
/// an ontology are those it names, or an ontology it imports does.
pub(crate) fn remove_tbox(model: &mut Model) -> HashSet<String> {
    let of_classes = |axioms: &[&AnnotatedComponent<Str>], classes: &HashSet<String>| -> Vec<AnnotatedComponent<Str>> {
        axioms
            .iter()
            .filter(|ac| match &ac.component {
                Component::DeclareClass(_)
                | Component::SubClassOf(_)
                | Component::EquivalentClasses(_)
                | Component::DisjointClasses(_)
                | Component::DisjointUnion(_) => true,
                Component::AnnotationAssertion(aa) => {
                    matches!(&aa.subject, AnnotationSubject::IRI(iri) if classes.contains(iri.as_ref()))
                }
                _ => false,
            })
            .map(|ac| (*ac).clone())
            .collect()
    };
    let (own, imported) = by_document(model);
    let named_there =
        imported.iter().flat_map(|ac| crate::cmd::owltools_ops::entities_of(&ac.component, crate::sig::kind::CLASS));
    let gone = [of_classes(&own, &classes_of(model)), of_classes(&imported, &named_there.collect())];
    remove_from_each(model, gone)
}

/// The definition of a term.
pub(crate) const DEFINITION: &str = "http://purl.obolibrary.org/obo/IAO_0000115";

/// The synonyms of a term.
pub(crate) const SYNONYMS: [&str; 4] = [
    "http://www.geneontology.org/formats/oboInOwl#hasExactSynonym",
    "http://www.geneontology.org/formats/oboInOwl#hasRelatedSynonym",
    "http://www.geneontology.org/formats/oboInOwl#hasBroadSynonym",
    "http://www.geneontology.org/formats/oboInOwl#hasNarrowSynonym",
];

/// The annotations `--remove-annotation-assertions` keeps, beside what always stays:
/// that an entity is obsolete and what to use for it.
#[derive(Default)]
pub(crate) struct AnnotationsKept {
    /// `-l`, `-s`, `-d` and `-p IRI`: the properties.
    pub(crate) properties: Vec<String>,
    /// `-r|--preserve-relations`: those of any entity, and not of classes alone.
    pub(crate) of_every_entity: bool,
}

const OBSOLESCENCE: [&str; 3] = [
    "http://www.w3.org/2002/07/owl#deprecated",
    "http://purl.obolibrary.org/obo/IAO_0100001",
    "http://www.geneontology.org/formats/oboInOwl#consider",
];

/// `--remove-annotation-assertions [-l] [-s] [-d] [-r] [-p IRI]…`: remove the
/// annotations of entities, from what the ontology imports too, but for those of the
/// properties `kept`, each with the annotations it carries itself.
///
/// Without `-r` the annotations that stay are those of classes the document declares,
/// and an annotation property that none of them is of loses its declaration. The
/// ontology's own annotations stay.
pub(crate) fn remove_annotations(model: &mut Model, kept: &AnnotationsKept) -> HashSet<String> {
    let (own, imported) = by_document(model);
    let gone = [annotations_to_remove(&own, kept), annotations_to_remove(&imported, kept)];
    remove_from_each(model, gone)
}

/// The axioms `model` states itself, and those of what it imports, which it may state
/// too.
fn by_document(model: &Model) -> (Vec<&AnnotatedComponent<Str>>, Vec<&AnnotatedComponent<Str>>) {
    let (imported, own): (Vec<_>, Vec<_>) = model.ont.iter().partition(|ac| model.imported_components.contains(*ac));
    (own, imported.into_iter().chain(&model.also_imported).collect())
}

/// Remove from `model` axioms it states itself, and axioms of what it imports. The
/// entities that no document it imports gives a label any more are what this gives.
pub(crate) fn remove_from_each(model: &mut Model, [own, imported]: [Vec<AnnotatedComponent<Str>>; 2]) -> HashSet<String> {
    let label_of = |ac: &AnnotatedComponent<Str>| match &ac.component {
        Component::AnnotationAssertion(aa) if &*aa.ann.ap.0 == RDFS_LABEL => match &aa.subject {
            AnnotationSubject::IRI(iri) => Some(iri.to_string()),
            _ => None,
        },
        _ => None,
    };
    let mut unlabelled: HashSet<String> = imported.iter().filter_map(label_of).collect();
    for ac in &imported {
        if model.imported_components.contains(ac) {
            model.ont.remove(ac);
            model.imported_components.remove(ac);
        }
        model.also_imported.remove(ac);
    }
    for ac in &own {
        model.ont.remove(ac);
    }
    // What the ontology does not state any more and an import does is the import's.
    crate::cmd::take_imports_back(model);
    if !imported.is_empty() {
        let mut left = Model::new();
        for ac in by_document(model).1 {
            left.ont.insert(ac.clone());
        }
        if let Some(closure) = &mut model.imports_closure {
            closure.are_left_with(&left);
        }
        for label in left.ont.iter().filter_map(label_of) {
            unlabelled.remove(&label);
        }
        forget_labels(model, &unlabelled);
    }
    unlabelled
}

/// The documents read with `model` give the entities `unlabelled` no label any more.
pub(crate) fn forget_labels(model: &mut Model, unlabelled: &HashSet<String>) {
    let of_closure = model.imports_closure.iter_mut().flat_map(|closure| &mut closure.labels);
    for doc in model.banner_docs.iter_mut().filter(|doc| !doc.root).chain(of_closure) {
        if doc.labels.keys().any(|iri| unlabelled.contains(iri)) {
            let mut labels: HashMap<_, _> = (*doc.labels).clone();
            labels.retain(|iri, _| !unlabelled.contains(iri));
            doc.labels = labels.into();
        }
    }
}

/// The class `axiom` declares.
fn declared_class(axiom: &AnnotatedComponent<Str>) -> Option<&str> {
    match &axiom.component {
        Component::DeclareClass(c) => Some(c.0 .0.as_ref()),
        _ => None,
    }
}

/// Which of the axioms of one document [`remove_annotations`] removes.
fn annotations_to_remove(axioms: &[&AnnotatedComponent<Str>], kept: &AnnotationsKept) -> Vec<AnnotatedComponent<Str>> {
    let axioms = || axioms.iter().copied();
    let declared: HashSet<&str> = axioms().filter_map(declared_class).collect();
    let stays = |ac: &AnnotatedComponent<Str>| {
        let Component::AnnotationAssertion(aa) = &ac.component else { return false };
        let property = aa.ann.ap.0.as_ref();
        (OBSOLESCENCE.contains(&property) || kept.properties.iter().any(|p| p == property))
            && (kept.of_every_entity
                || match &aa.subject {
                    AnnotationSubject::IRI(iri) => declared.contains(iri.as_ref()),
                    AnnotationSubject::AnonymousIndividual(_) => true,
                })
    };
    let used: HashSet<&str> = axioms()
        .filter(|ac| stays(ac))
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) => Some(aa.ann.ap.0.as_ref()),
            _ => None,
        })
        .collect();
    axioms()
        .filter(|ac| match &ac.component {
            Component::AnnotationAssertion(_) => !stays(ac),
            Component::DeclareAnnotationProperty(p) => {
                !kept.of_every_entity && ac.ann.is_empty() && !used.contains(p.0 .0.as_ref())
            }
            _ => false,
        })
        .cloned()
        .collect()
}

/// `--remove-dangling-annotations`: remove what the ontology itself states to be the
/// type of a named individual where that is a class without a label in `labels`.
pub(crate) fn remove_unlabelled_types(model: &mut Model, labels: &HashMap<String, String>) {
    let gone: Vec<AnnotatedComponent<Str>> = model
        .ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::ClassAssertion(ca) => match (&ca.ce, &ca.i) {
                (CE::Class(c), horned_owl::model::Individual::Named(_)) => !labels.contains_key(c.0.as_ref()),
                _ => false,
            },
            _ => false,
        })
        .filter(|ac| !model.imported_components.contains(*ac))
        .cloned()
        .collect();
    for ac in &gone {
        model.ont.remove(ac);
    }
}

/// `--remove-dangling`: remove every axiom of the ontology that names an entity the
/// ontology itself says nothing of ([`drop_dangling`]). What an import says of one
/// does not count.
pub(crate) fn remove_dangling(mut model: Model) -> Model {
    on_its_own(&mut model, remove_all_dangling);
    model
}

fn remove_all_dangling(model: &mut Model) {
    let axioms: Vec<AnnotatedComponent<Str>> = model.ont.iter().cloned().collect();
    for ac in dangling_axioms(&axioms) {
        model.ont.remove(ac);
    }
}

/// `axioms` without the [dangling](dangling_axioms) ones.
fn drop_dangling(axioms: Vec<AnnotatedComponent<Str>>) -> Vec<AnnotatedComponent<Str>> {
    let gone: HashSet<AnnotatedComponent<Str>> = dangling_axioms(&axioms).into_iter().cloned().collect();
    axioms.into_iter().filter(|ac| !gone.contains(ac)).collect()
}

/// The axioms that name a dangling entity, its declaration among them: a class, a
/// named individual or an object property that no annotation assertion of `axioms`
/// is about. Datatypes, data properties and annotation properties are not looked
/// at, and an annotation's value is not an entity it names.
fn dangling_axioms(axioms: &[AnnotatedComponent<Str>]) -> Vec<&AnnotatedComponent<Str>> {
    let annotated = annotated_subjects(axioms);
    let dangling: HashSet<String> = danglable_entities(axioms).difference(&annotated).cloned().collect();
    if dangling.is_empty() {
        return Vec::new();
    }
    axioms.iter().filter(|ac| crate::sig::signature(&ac.component).iter().any(|e| dangling.contains(e))).collect()
}

/// Collect the class / named-individual / object-property IRIs referenced
/// anywhere in `comps` (the entity kinds the dangling check considers).
fn danglable_entities(comps: &[AnnotatedComponent<Str>]) -> HashSet<String> {
    use horned_owl::model::{Class, NamedIndividual, ObjectProperty};
    use horned_owl::visitor::immutable::{Visit, Walk};

    #[derive(Default)]
    struct Collect {
        iris: Vec<String>,
    }
    impl Visit<Str> for Collect {
        fn visit_class(&mut self, c: &Class<Str>) {
            self.iris.push(c.0.as_ref().to_string());
        }
        fn visit_object_property(&mut self, p: &ObjectProperty<Str>) {
            self.iris.push(p.0.as_ref().to_string());
        }
        fn visit_named_individual(&mut self, i: &NamedIndividual<Str>) {
            self.iris.push(i.0.as_ref().to_string());
        }
    }
    let mut walk = Walk::new(Collect::default());
    for ac in comps {
        walk.component(&ac.component);
    }
    walk.into_visit().iris.into_iter().collect()
}

/// The set of entity IRIs that have at least one `AnnotationAssertion`. An
/// entity referenced by an axiom but with no annotation assertion is *dangling*:
/// nothing among the kept axioms says what it is.
fn annotated_subjects(comps: &[AnnotatedComponent<Str>]) -> HashSet<String> {
    let mut out = HashSet::new();
    for ac in comps {
        if let Component::AnnotationAssertion(aa) = &ac.component {
            if let AnnotationSubject::IRI(i) = &aa.subject {
                out.insert(i.as_ref().to_string());
            }
        }
    }
    out
}

/// Map each object property to its asserted direct super-properties
/// (`SubObjectPropertyOf(P, Q)`, named only).
fn super_property_map(model: &Model) -> HashMap<String, HashSet<String>> {
    use horned_owl::model::SubObjectPropertyExpression as SOPE;
    let mut m: HashMap<String, HashSet<String>> = HashMap::new();
    for ac in model.ont.iter() {
        if let Component::SubObjectPropertyOf(sp) = &ac.component {
            if let (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(sub)), OPE::ObjectProperty(sup)) =
                (&sp.sub, &sp.sup)
            {
                m.entry(sub.0.to_string()).or_default().insert(sup.0.to_string());
            }
        }
    }
    m
}

/// The transitive super-properties of `p`, from the asserted
/// `SubObjectPropertyOf` edges alone — no reasoning, and `p` itself is not
/// included unless a cycle leads back to it.
fn super_properties(p: &str, supers: &HashMap<String, HashSet<String>>) -> HashSet<String> {
    let mut acc = HashSet::new();
    let mut stack = vec![p.to_string()];
    while let Some(x) = stack.pop() {
        if let Some(ss) = supers.get(&x) {
            for s in ss {
                if acc.insert(s.clone()) {
                    stack.push(s.clone());
                }
            }
        }
    }
    acc
}
