//! What `om owltools` does to an ontology with what a reasoner finds of it: the relations its
//! general class axioms give named classes (`--materialize-gcis`), the relations a more
//! specific one implies (`--remove-redundant-svfs`, `--remove-redundant-inferred-svfs`), and
//! the classes above and below an expression (`--reasoner-query`,
//! `--make-ontology-from-results`).
//!
//! The reasoner is the one `--reasoner NAME` named last ahead of the operation, over the
//! ontology and what it imports.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Context as _, Result};
use horned_owl::model::{
    AnnotatedComponent, AnnotationAssertion, AnnotationSubject, ClassExpression as CE, Component, DeclareClass,
    EquivalentClasses, MutableOntology as _, ObjectPropertyExpression as OPE, SubClassOf, SubObjectPropertyExpression,
};

use crate::cmd::owltools_ops::{described_property, entities_of, Over, OWL_NOTHING, OWL_THING};
use crate::cmd::reason::ReasonerKind;
use crate::cmd::release_runner::render::Names;
use crate::model::{Model, Str};

/// The class hierarchy of an ontology, in which class expressions have a place as well.
pub(super) struct Hierarchy {
    /// The named classes strictly above each class, and strictly below it, without
    /// `owl:Thing` and `owl:Nothing`.
    above: HashMap<String, BTreeSet<String>>,
    below: HashMap<String, BTreeSet<String>>,
    /// The named classes equivalent to each, without itself.
    pub(super) same: HashMap<String, BTreeSet<String>>,
    pub(super) unsatisfiable: BTreeSet<String>,
    /// The named classes everything is in.
    top: BTreeSet<String>,
    /// Every named class that is satisfiable, and of which not everything is one.
    classes: BTreeSet<String>,
    /// What stands for each expression ([`Hierarchy::of`]), and what stands for one.
    stand_in: HashMap<CE<Str>, String>,
    stood_for: HashSet<String>,
}

impl Hierarchy {
    /// What `kind` finds of `model` and of `expressions`. Each expression that is no named
    /// class is one for as long as the reasoner looks, and is in no answer.
    pub(super) fn of(model: &Model, kind: ReasonerKind, expressions: impl IntoIterator<Item = CE<Str>>) -> Result<Hierarchy> {
        let mut stand_in: HashMap<CE<Str>, String> = HashMap::new();
        let mut with_them = model.clone();
        for expression in expressions {
            if matches!(expression, CE::Class(_)) || stand_in.contains_key(&expression) {
                continue;
            }
            let iri = format!("http://owltools.org/Q{}", stand_in.len());
            let named = CE::Class(with_them.build.class(iri.as_str()));
            with_them.ont.insert(Component::EquivalentClasses(EquivalentClasses(vec![named, expression.clone()])));
            stand_in.insert(expression, iri);
        }
        let found = crate::cmd::reason::named_superclasses(&with_them, kind)?;
        if !found.consistent {
            anyhow::bail!("owltools: the ontology is inconsistent, so nothing can be inferred from it");
        }
        let stood_for: HashSet<String> = stand_in.values().cloned().collect();
        let pairs: HashSet<(&str, &str)> = found.pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let mut top: BTreeSet<String> = found.top.iter().cloned().collect();
        top.insert(OWL_THING.to_string());
        let mut classes: BTreeSet<String> =
            model.ont.iter().flat_map(|ac| entities_of(&ac.component, crate::sig::kind::CLASS)).collect();
        classes.retain(|class| !top.contains(class) && !found.unsatisfiable.contains(class) && class != OWL_NOTHING);
        let mut out = Hierarchy {
            top,
            classes,
            above: HashMap::new(),
            below: HashMap::new(),
            same: HashMap::new(),
            unsatisfiable: found.unsatisfiable.iter().cloned().collect(),
            stand_in,
            stood_for: HashSet::new(),
        };
        for (sub, sup) in &found.pairs {
            let both = pairs.contains(&(sup.as_str(), sub.as_str()));
            if !stood_for.contains(sup) {
                let to = if both { &mut out.same } else { &mut out.above };
                to.entry(sub.clone()).or_default().insert(sup.clone());
            }
            if !both && !stood_for.contains(sub) {
                out.below.entry(sup.clone()).or_default().insert(sub.clone());
            }
        }
        out.stood_for = stood_for;
        Ok(out)
    }

    /// The class `expression` is, or the one that stands for it.
    pub(super) fn class<'a>(&'a self, expression: &'a CE<Str>) -> &'a str {
        match expression {
            CE::Class(class) => &class.0,
            other => self.stand_in.get(other).map_or(OWL_NOTHING, String::as_str),
        }
    }

    fn is_named(&self, class: &str) -> bool {
        !self.stood_for.contains(class)
    }

    /// The named classes `class` is equivalent to, itself among them where it is one.
    fn equivalents(&self, class: &str) -> BTreeSet<String> {
        let node = if self.unsatisfiable.contains(class) || class == OWL_NOTHING {
            let mut bottom = self.unsatisfiable.clone();
            bottom.insert(OWL_NOTHING.to_string());
            bottom
        } else if self.top.contains(class) {
            self.top.clone()
        } else {
            let mut node = self.same.get(class).cloned().unwrap_or_default();
            node.insert(class.to_string());
            node
        };
        node.into_iter().filter(|class| self.is_named(class)).collect()
    }

    /// The named classes strictly above `class`.
    pub(super) fn above(&self, class: &str) -> BTreeSet<String> {
        if self.top.contains(class) {
            return BTreeSet::new();
        }
        let mut above: BTreeSet<String> = match self.unsatisfiable.contains(class) || class == OWL_NOTHING {
            true => self.classes.clone(),
            false => self.above.get(class).cloned().unwrap_or_default(),
        };
        above.extend(self.top.iter().cloned());
        above.retain(|class| self.is_named(class));
        above
    }

    /// Whether `sup` is strictly above `sub`.
    pub(super) fn is_above(&self, sup: &str, sub: &str) -> bool {
        let is_bottom = |class: &str| self.unsatisfiable.contains(class) || class == OWL_NOTHING;
        if is_bottom(sub) || is_bottom(sup) {
            return is_bottom(sub) && !is_bottom(sup);
        }
        self.top.contains(sup) && !self.top.contains(sub) || self.above.get(sub).is_some_and(|above| above.contains(sup))
    }

    /// The named classes directly above `class`.
    pub(super) fn directly_above(&self, class: &str) -> BTreeSet<String> {
        let above = self.above(class);
        above.iter().filter(|sup| !above.iter().any(|between| self.is_above(sup, between))).cloned().collect()
    }

    /// The named classes strictly below `class`.
    fn below(&self, class: &str) -> BTreeSet<String> {
        if self.unsatisfiable.contains(class) || class == OWL_NOTHING {
            return BTreeSet::new();
        }
        let mut below = match self.top.contains(class) {
            true => self.classes.clone(),
            false => self.below.get(class).cloned().unwrap_or_default(),
        };
        below.extend(self.unsatisfiable.iter().cloned());
        below.insert(OWL_NOTHING.to_string());
        below.retain(|class| self.is_named(class));
        below
    }

    /// The named classes directly below `class`.
    fn directly_below(&self, class: &str) -> BTreeSet<String> {
        let below = self.below(class);
        below.iter().filter(|sub| !below.iter().any(|between| self.is_above(between, sub))).cloned().collect()
    }
}

/// The ontology's own axioms, without those its imports lent it.
pub(super) fn own(model: &Model) -> impl Iterator<Item = &AnnotatedComponent<Str>> {
    model.ont.iter().filter(|ac| !model.imported_components.contains(ac))
}

/// The classes and object properties of `model` below those of `of`, as `kind` finds of the
/// classes and the ontology states of the properties.
pub(crate) fn below(model: &Model, of: &HashSet<String>, kind: ReasonerKind) -> Result<BTreeSet<String>> {
    let hierarchy = Hierarchy::of(model, kind, [])?;
    let known = |class: &str| hierarchy.classes.contains(class) || hierarchy.top.contains(class);
    let mut out: BTreeSet<String> = of.iter().filter(|class| known(class)).flat_map(|class| hierarchy.below(class)).collect();
    let mut stated: HashMap<String, Vec<String>> = HashMap::new();
    for ac in model.ont.iter() {
        let Component::SubObjectPropertyOf(axiom) = &ac.component else { continue };
        let (OPE::ObjectProperty(sup), SubObjectPropertyExpression::ObjectPropertyExpression(OPE::ObjectProperty(sub))) =
            (&axiom.sup, &axiom.sub)
        else {
            continue;
        };
        stated.entry(sup.0.to_string()).or_default().push(sub.0.to_string());
    }
    let mut waiting: Vec<&String> = of.iter().filter_map(|property| stated.get(property)).flatten().collect();
    while let Some(property) = waiting.pop() {
        if out.insert(property.clone()) {
            waiting.extend(stated.get(property).into_iter().flatten());
        }
    }
    Ok(out)
}

/// An existential, `p some FILLER`.
fn existential(expression: &CE<Str>) -> Option<(&OPE<Str>, &CE<Str>)> {
    match expression {
        CE::ObjectSomeValuesFrom { ope, bce } => Some((ope, bce)),
        _ => None,
    }
}

/// `--materialize-gcis [-m]`: what the axioms `X SubClassOf p some Y` of the ontology, one of
/// `X` and `Y` being an expression, say of named classes: `C SubClassOf p some D` for each
/// class `C` that is `X`, or else directly below it, and each `D` that is `Y`, or else
/// directly above it. None is made of a `D` that is above `C` or `owl:Thing`. The reasoner
/// is asked of `over`.
pub(crate) fn from_general_axioms(model: &Model, over: &Model, kind: ReasonerKind) -> Result<Vec<Component<Str>>> {
    let general: Vec<(&CE<Str>, &OPE<Str>, &CE<Str>)> = own(model)
        .filter_map(|ac| match &ac.component {
            Component::SubClassOf(sc) => existential(&sc.sup).map(|(p, filler)| (&sc.sub, p, filler)),
            _ => None,
        })
        .filter(|(sub, _, filler)| !matches!((sub, filler), (CE::Class(_), CE::Class(_))))
        .collect();
    // Where nothing is asked, it is nothing that the ontology is inconsistent.
    if general.is_empty() {
        return Ok(Vec::new());
    }
    let expressions = general.iter().flat_map(|(sub, _, filler)| [(*sub).clone(), (*filler).clone()]);
    let hierarchy = Hierarchy::of(over, kind, expressions)?;
    let is = |expression: &CE<Str>, builtin: &str| matches!(expression, CE::Class(class) if *class.0 == *builtin);
    let mut out: BTreeSet<Component<Str>> = BTreeSet::new();
    for (sub, p, filler) in general {
        if is(sub, OWL_NOTHING) || is(filler, OWL_THING) {
            continue;
        }
        let either = |expression: &CE<Str>, or_else: &dyn Fn(&str) -> BTreeSet<String>| {
            let class = hierarchy.class(expression);
            let same = hierarchy.equivalents(class);
            if same.is_empty() { or_else(class) } else { same }
        };
        let children = either(sub, &|class| hierarchy.directly_below(class));
        let parents = either(filler, &|class| hierarchy.directly_above(class));
        for child in children.iter().filter(|class| *class != OWL_NOTHING) {
            let same = hierarchy.equivalents(child);
            for parent in parents.iter().filter(|class| *class != OWL_THING) {
                if hierarchy.is_above(parent, child) || same.contains(parent) {
                    continue;
                }
                let class = |iri: &String| CE::Class(model.build.class(iri.as_str()));
                out.insert(Component::SubClassOf(SubClassOf {
                    sub: class(child),
                    sup: CE::ObjectSomeValuesFrom { ope: p.clone(), bce: Box::new(class(parent)) },
                }));
            }
        }
    }
    Ok(out.into_iter().collect())
}

/// The ontology's own axioms `C SubClassOf p some Y` of a named class `C`, by the class.
fn relations(model: &Model) -> BTreeMap<&str, Vec<(&AnnotatedComponent<Str>, &OPE<Str>, &CE<Str>)>> {
    let mut out: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for ac in own(model) {
        let Component::SubClassOf(SubClassOf { sub: CE::Class(sub), sup }) = &ac.component else { continue };
        if let Some((p, filler)) = existential(sup) {
            out.entry(sub.0.as_ref()).or_default().push((ac, p, filler));
        }
    }
    out
}

/// Take the axioms `gone` out of the ontology.
pub(crate) fn remove(model: &mut Model, gone: &[AnnotatedComponent<Str>]) {
    crate::cmd::owltools_subset::on_its_own(model, |model| {
        for ac in gone {
            model.ont.remove(ac);
        }
    });
}

/// `--remove-redundant-svfs`: the subclass axioms `C SubClassOf p some D` beside which the
/// ontology states another `C SubClassOf p some E` with `E` below `D`, as the reasoner finds
/// of `over`.
pub(crate) fn redundant_relations(model: &Model, over: &Model, kind: ReasonerKind) -> Result<Vec<AnnotatedComponent<Str>>> {
    let relations = relations(model);
    if !relations.values().flatten().any(|(_, _, filler)| matches!(filler, CE::Class(_))) {
        return Ok(Vec::new());
    }
    let hierarchy = Hierarchy::of(over, kind, relations.values().flatten().map(|(_, _, filler)| (*filler).clone()))?;
    let mut gone = Vec::new();
    for of_class in relations.values() {
        for (ac, p, filler) in of_class {
            let CE::Class(filler) = filler else { continue };
            if of_class.iter().any(|(_, q, other)| p == q && hierarchy.is_above(&filler.0, hierarchy.class(other))) {
                gone.push((*ac).clone());
            }
        }
    }
    Ok(gone)
}

/// `--remove-redundant-inferred-svfs`: the subclass axioms `C SubClassOf p some D` between
/// named classes where the ontology entails one of a class more specific than `D`.
pub(crate) fn redundant_inferred_relations(model: &Model) -> Result<Vec<AnnotatedComponent<Str>>> {
    let relations = relations(model);
    let named = |p: &OPE<Str>| match p {
        OPE::ObjectProperty(p) => Some(p.0.to_string()),
        OPE::InverseObjectProperty(_) => None,
    };
    let properties: BTreeSet<String> = relations.values().flatten().filter_map(|(_, p, _)| named(p)).collect();
    let mut gone = Vec::new();
    for property in &properties {
        let related = Over::of(model, std::slice::from_ref(property));
        if !related.consistent {
            anyhow::bail!("owltools: the ontology is inconsistent, so nothing can be inferred from it");
        }
        for (class, of_class) in &relations {
            let of_property: Vec<_> = of_class.iter().filter(|(_, p, _)| named(p).as_ref() == Some(property)).collect();
            if of_property.is_empty() {
                continue;
            }
            let direct = related.direct(class, 0);
            for (ac, _, filler) in of_property {
                if matches!(filler, CE::Class(filler) if !direct.contains(&&*filler.0)) {
                    gone.push((*ac).clone());
                }
            }
        }
    }
    Ok(gone)
}

/// What `--reasoner-query` asks of a class expression.
pub(crate) struct Query {
    pub expression: String,
    /// The expression is the label, the IRI or the identifier of one class (`-l`).
    pub label: bool,
    /// Whether the classes below it, and those above it, are among the answers (`-a`, `-d`,
    /// `-e`).
    pub below: bool,
    pub above: bool,
    /// The expression is given a name in the ontology, and that is asked about (`-m`, and
    /// with `-r elk`).
    pub named: bool,
    /// The answers are not printed (`--cache`).
    pub quiet: bool,
}

/// The name a query gives its expression in the ontology.
const QUERY: &str = "http://owltools.org/Q";

/// The entities of the ontologies by the names a line may give them: the label, the
/// identifier, the last part of the IRI, and the IRI.
fn names_of_entities(models: &[&Model]) -> HashMap<String, String> {
    let mut called: HashMap<String, String> = HashMap::new();
    for model in models {
        let names = Names::of(model);
        let entities: BTreeSet<String> = model
            .ont
            .iter()
            .flat_map(|ac| crate::sig::typed_signature(&ac.component))
            .filter(|(kind, _)| ![crate::sig::kind::DATATYPE, crate::sig::kind::ANNOTATION_PROPERTY].contains(kind))
            .map(|(_, iri)| iri)
            .collect();
        for iri in entities {
            let label = names.label(&iri).map(str::to_string);
            let short = crate::owlapi_hash::iri_short_form(&iri);
            for name in label.into_iter().chain([names.id(&iri), short, iri.clone()]) {
                called.entry(name).or_insert_with(|| iri.clone());
            }
        }
    }
    called
}

impl Query {
    /// The class expression the line gives, its names those of the entities of the
    /// ontologies.
    pub fn read(&self, model: &Model, others: &[&Model]) -> Result<CE<Str>> {
        let models: Vec<&Model> = std::iter::once(model).chain(others.iter().copied()).collect();
        let called = names_of_entities(&models);
        let find = |name: &str| called.get(name).cloned();
        let asked = &self.expression;
        if self.label {
            let iri = find(asked).with_context(|| format!("owltools --reasoner-query: nothing is called `{asked}`"))?;
            return Ok(CE::Class(model.build.class(iri)));
        }
        println!("# PARSING: {asked}");
        crate::io::manchester_parse::parse_class_expression(&model.build, asked, &find)
            .map_err(|why| anyhow::anyhow!("owltools --reasoner-query: `{asked}`: {why}"))
    }

    /// Give `expression` a name in the ontology, where it has none, in place of what a query
    /// ahead of this one gave that name to: the name, and whether it is a new one.
    pub fn name(&self, model: &mut Model, expression: &CE<Str>) -> (CE<Str>, bool) {
        if matches!(expression, CE::Class(_)) {
            return (expression.clone(), false);
        }
        let name = CE::Class(model.build.class(QUERY));
        crate::cmd::owltools_subset::on_its_own(model, |model| {
            let of_the_name = |ac: &AnnotatedComponent<Str>| {
                matches!(&ac.component, Component::EquivalentClasses(EquivalentClasses(members)) if members.contains(&name))
            };
            let before: Vec<_> = model.ont.iter().filter(|ac| of_the_name(ac)).cloned().collect();
            for ac in &before {
                model.ont.remove(ac);
            }
            model.ont.insert(Component::EquivalentClasses(EquivalentClasses(vec![expression.clone(), name.clone()])));
        });
        (name.clone(), true)
    }

    /// Print what `kind` finds of `over` of the classes equivalent to `expression`, below it
    /// and above it, and return them, with the class it is where it is a named one.
    pub fn answer(
        &self,
        model: &Model,
        others: &[&Model],
        over: &Model,
        expression: &CE<Str>,
        kind: ReasonerKind,
    ) -> Result<BTreeSet<String>> {
        let mut closure = model.clone();
        for other in others {
            crate::cmd::merge::merge_into(&mut closure, other, &Default::default());
        }
        let names = Names::of(&closure);
        let of_the_name = over.ont.iter().find_map(|ac| match &ac.component {
            Component::EquivalentClasses(EquivalentClasses(members)) if members.contains(expression) => {
                members.iter().find(|member| *member != expression)
            }
            _ => None,
        });
        let asked = match expression {
            CE::Class(class) if *class.0 == *QUERY => of_the_name.unwrap_or(expression),
            other => other,
        };
        println!("# QUERY: {}", names.expression(asked));
        let hierarchy = Hierarchy::of(over, kind, [expression.clone()])?;
        let class = hierarchy.class(expression);
        let mut answers: BTreeSet<String> = BTreeSet::new();
        if let CE::Class(class) = asked {
            answers.insert(class.0.to_string());
        }
        let mut found = vec![("E: ", hierarchy.equivalents(class))];
        if self.below {
            found.push(("D: ", hierarchy.below(class)));
        }
        if self.above {
            found.push(("A:", hierarchy.above(class)));
        }
        for (letter, classes) in found {
            let listed: Vec<&String> = classes.iter().collect();
            let hashes: Vec<i32> = listed.iter().map(|iri| crate::owlapi_hash::class_hash(iri)).collect();
            for at in crate::owlapi_hash::hashset_order(&hashes) {
                if !self.quiet {
                    println!("{letter}{}", names.entity(listed[at]));
                }
            }
            answers.extend(classes);
        }
        Ok(answers)
    }
}

/// `--make-ontology-from-results IRI`: an ontology of the classes `answers`: the axioms
/// about each that name none but them, what is said of each, and every axiom about an
/// object property that one of those names.
pub(crate) fn of_answers(models: &[&Model], answers: &BTreeSet<String>, iri: &str) -> Model {
    let mut out = Model::new();
    let about = |ac: &AnnotatedComponent<Str>| {
        crate::sig::described(&ac.component).into_iter().flatten().any(|(kind, iri)| kind == crate::sig::kind::CLASS && answers.contains(&iri))
    };
    let said_of = |ac: &AnnotatedComponent<Str>, of: &BTreeSet<String>| {
        matches!(&ac.component, Component::AnnotationAssertion(AnnotationAssertion { subject: AnnotationSubject::IRI(iri), .. }) if of.contains(&**iri))
    };
    let mut properties: BTreeSet<String> = BTreeSet::new();
    for ac in models.iter().flat_map(|model| model.ont.iter()) {
        let within = || entities_of(&ac.component, crate::sig::kind::CLASS).iter().all(|class| answers.contains(class));
        if said_of(ac, answers) || about(ac) && within() {
            properties.extend(entities_of(&ac.component, crate::sig::kind::OBJECT_PROPERTY));
            out.ont.insert(ac.clone());
        }
    }
    for ac in models.iter().flat_map(|model| model.ont.iter()) {
        if said_of(ac, &properties) || described_property(&ac.component).iter().any(|p| properties.contains(p)) {
            out.ont.insert(ac.clone());
        }
    }
    for class in answers {
        out.ont.insert(Component::DeclareClass(DeclareClass(out.build.class(class.as_str()))));
    }
    out.ont.insert(Component::OntologyID(horned_owl::model::OntologyID { iri: Some(out.build.iri(iri)), viri: None }));
    out.new_document_format();
    out
}
