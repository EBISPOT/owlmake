//! What reasoning changes in the main variant, and the report of it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{bail, Result};
use horned_owl::model::{
    AnnotatedComponent, ClassExpression as CE, Component, EquivalentClasses, MutableOntology,
    ObjectPropertyExpression as OPE, SubClassOf,
};

use super::render::Names;
use super::{named_members, Axiom, Release, OWL_NOTHING, OWL_THING};
use crate::cmd::reason::ReasonerKind;
use crate::io::entities::Kind;
use crate::io::natural_order::{sorted_set, NaturalOrder};
use crate::model::{Model, Str};

/// The named classes above each named class, and those equivalent to it.
pub(crate) struct Hierarchy {
    above: HashMap<String, BTreeSet<String>>,
    pub(crate) equivalent: HashMap<String, BTreeSet<String>>,
}

impl Hierarchy {
    /// From every pair of a class and a superclass of it, and the classes
    /// equivalent to `owl:Thing`, which are above every class.
    pub(crate) fn of(pairs: Vec<(String, String)>, top: &[String], classes: &BTreeSet<String>) -> Hierarchy {
        let mut supers: HashMap<String, BTreeSet<String>> = HashMap::new();
        for (sub, sup) in pairs {
            supers.entry(sub).or_default().insert(sup);
        }
        if !top.is_empty() {
            let named: Vec<String> = supers.keys().chain(classes).cloned().collect();
            for class in named {
                let supers = supers.entry(class.clone()).or_default();
                supers.extend(top.iter().filter(|t| **t != class).cloned());
            }
        }
        let (mut above, mut equivalent) = (HashMap::new(), HashMap::new());
        for (class, all) in &supers {
            let (same, strict): (BTreeSet<String>, BTreeSet<String>) =
                all.iter().cloned().partition(|c| supers.get(c).is_some_and(|s| s.contains(class)));
            above.insert(class.clone(), strict);
            equivalent.insert(class.clone(), same);
        }
        for class in top {
            equivalent.entry(class.clone()).or_default().insert(OWL_THING.to_string());
        }
        Hierarchy { above, equivalent }
    }

    fn above(&self, class: &str) -> impl Iterator<Item = &str> {
        self.above.get(class).into_iter().flatten().map(String::as_str)
    }

    /// The classes directly above `class`: those above it that are above no
    /// other class above it.
    fn directly_above(&self, class: &str) -> BTreeSet<&str> {
        self.above(class).filter(|c| !self.above(class).any(|d| self.above.get(d).is_some_and(|a| a.contains(*c)))).collect()
    }
}

/// A restriction: what `SubClassOf` can state of a class beside a named
/// superclass and a boolean combination.
fn is_restriction(ce: &CE<Str>) -> bool {
    matches!(
        ce,
        CE::ObjectSomeValuesFrom { .. }
            | CE::ObjectAllValuesFrom { .. }
            | CE::ObjectHasValue { .. }
            | CE::ObjectHasSelf(_)
            | CE::ObjectMinCardinality { .. }
            | CE::ObjectMaxCardinality { .. }
            | CE::ObjectExactCardinality { .. }
            | CE::DataSomeValuesFrom { .. }
            | CE::DataAllValuesFrom { .. }
            | CE::DataHasValue { .. }
            | CE::DataMinCardinality { .. }
            | CE::DataMaxCardinality { .. }
            | CE::DataExactCardinality { .. }
    )
}

/// The superclasses `axioms` state of each named class, in subclass axioms.
fn stated_superclasses<'a>(axioms: impl Iterator<Item = &'a Axiom>) -> HashMap<&'a str, Vec<&'a CE<Str>>> {
    let mut stated: HashMap<&str, Vec<&CE<Str>>> = HashMap::new();
    for ac in axioms {
        if let Component::SubClassOf(SubClassOf { sub: CE::Class(sub), sup }) = &ac.component {
            stated.entry(sub.0.as_ref()).or_default().push(sup);
        }
    }
    stated
}

/// Whether `a` and `b` are one class expression, whatever order the members of
/// its sets are listed in.
fn same(order: NaturalOrder, a: &CE<Str>, b: &CE<Str>) -> bool {
    order.ce(a, b) == std::cmp::Ordering::Equal
}

/// The axioms reasoning adds to an ontology that states `own`, and with what it imports
/// `all`: each restriction of an intersection a class is defined by, as a superclass of
/// it; each class directly above it that no subclass axiom states, here or in an
/// import; and each class equivalent to it that comes before it by IRI.
///
/// Where it is not `always` that a definition is stated in subclass axioms too, the
/// restrictions are left out, and so is a class above it that is an operand of the
/// intersection. `model` is the ontology, for its order and its builder.
pub(crate) fn inferred(
    model: &Model,
    own: &[&Axiom],
    all: &[&Axiom],
    classes: &BTreeSet<String>,
    hierarchy: &Hierarchy,
    always: bool,
) -> Vec<Axiom> {
    let order = model.natural_order();
    let stated_here = stated_superclasses(own.iter().copied());
    let stated = stated_superclasses(all.iter().copied());
    let b = &model.build;
    let subclass = |sub: &str, sup: CE<Str>| {
        AnnotatedComponent::from(Component::SubClassOf(SubClassOf { sub: CE::Class(b.class(sub)), sup }))
    };
    let mut defined_by: BTreeMap<&str, Vec<&CE<Str>>> = BTreeMap::new();
    for ac in own {
        if let Component::EquivalentClasses(eq) = &ac.component {
            for class in named_members(&eq.0) {
                let of = defined_by.entry(class).or_default();
                of.extend(eq.0.iter().filter(|ce| matches!(ce, CE::ObjectIntersectionOf(_))));
            }
        }
    }
    let mut added = Vec::new();
    // The classes a definition says each class is one of.
    let mut genera: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (class, definitions) in defined_by {
        for definition in sorted_set(definitions, |a, b| order.ce(a, b)) {
            let CE::ObjectIntersectionOf(operands) = definition else { continue };
            for part in sorted_set(operands, |a, b| order.ce(a, b)) {
                if let CE::Class(genus) = part {
                    genera.entry(class).or_default().insert(genus.0.as_ref());
                }
                let stated = stated_here.get(class).is_some_and(|s| s.iter().any(|sup| same(order, sup, part)));
                if always && is_restriction(part) && !stated {
                    added.push(subclass(class, part.clone()));
                }
            }
        }
    }
    for class in classes.iter().filter(|c| *c != OWL_THING && *c != OWL_NOTHING) {
        for other in hierarchy.equivalent.get(class).into_iter().flatten() {
            if class.encode_utf16().gt(other.encode_utf16()) {
                added.push(equivalence(model, class, other));
            }
        }
        for sup in hierarchy.directly_above(class) {
            let is_stated = stated
                .get(class.as_str())
                .is_some_and(|s| s.iter().any(|c| matches!(c, CE::Class(c) if c.0.as_ref() == sup)));
            let is_genus = genera.get(class.as_str()).is_some_and(|genera| genera.contains(sup));
            if !is_stated && (always || !is_genus) {
                added.push(subclass(class, CE::Class(b.class(sup))));
            }
        }
    }
    added
}

/// Those of `own`, the subclass axioms between named classes, that another superclass
/// of the subclass implies, each with its two classes.
pub(crate) fn redundant(own: &[&Axiom], hierarchy: &Hierarchy) -> Vec<(String, String, Axiom)> {
    let mut direct: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    let mut redundant = Vec::new();
    for ac in own {
        let Component::SubClassOf(SubClassOf { sub: CE::Class(sub), sup: CE::Class(sup) }) = &ac.component else {
            continue;
        };
        let (sub, sup) = (sub.0.as_ref(), sup.0.as_ref());
        if hierarchy.above.get(sub).is_some_and(|a| a.contains(sup))
            && !direct.entry(sub).or_insert_with(|| hierarchy.directly_above(sub)).contains(sup)
        {
            redundant.push((sub.to_string(), sup.to_string(), (*ac).clone()));
        }
    }
    redundant
}

impl Release<'_> {
    /// Assert what `reasoner` infers and take out what that makes redundant, and
    /// write what was found to `<id>-reasoner-report.txt`, a finding a line.
    ///
    /// An unsatisfiable class stops the release, and so do two equivalent named
    /// classes unless `--allow-equivalent-pairs` is given or the pair is one to
    /// ignore. The report of the run that stopped is written first.
    pub(super) fn reason(&mut self, reasoner: ReasonerKind) -> Result<()> {
        let closure = self.closure();
        let names = Names::of(&closure);
        let order = self.root.natural_order();
        let found = crate::cmd::reason::named_superclasses(&closure, reasoner)?;
        let mut report: Vec<String> = Vec::new();
        if !found.consistent {
            bail!("the ontology {} is inconsistent", self.id);
        }
        let unsatisfiable: BTreeSet<&str> =
            found.unsatisfiable.iter().map(String::as_str).filter(|c| *c != OWL_NOTHING).collect();
        if !unsatisfiable.is_empty() {
            for class in &unsatisfiable {
                let label = names.label(class).map(|l| format!(" '{l}'")).unwrap_or_default();
                report.push(format!("PROBLEM\tUnsatisfiable: {}{label}", names.id(class)));
            }
            let seed = unsatisfiable.iter().map(|c| c.to_string()).collect();
            self.save_module(&closure, "unsatisfiable", &seed)?;
            let finding = report.iter().map(|l| l.replace('\t', " ")).collect::<Vec<_>>().join("\n");
            self.save_report(report)?;
            if self.options.force {
                bail!("owlmake does not implement --force for an ontology with unsatisfiable classes\n{finding}");
            }
            bail!("the ontology {} has unsatisfiable classes\n{finding}", self.id);
        }

        let classes: BTreeSet<String> = crate::io::entities::signature(&self.root)
            .into_iter()
            .filter(|(k, _)| *k == Kind::Class)
            .map(|(_, iri)| iri)
            .collect();
        let hierarchy = Hierarchy::of(found.pairs, &found.top, &classes);
        let own: Vec<&Axiom> = self.root.ont.iter().collect();
        let all: Vec<&Axiom> = self.all().flat_map(|model| model.ont.iter()).collect();
        let inferred = inferred(&self.root, &own, &all, &classes, &hierarchy, true);
        let redundant = redundant(&own, &hierarchy);
        for ac in inferred {
            let how = match &ac.component {
                Component::SubClassOf(x) if !matches!(x.sup, CE::Class(_)) => "TRANSLATED",
                _ => "INFERRED",
            };
            report.push(format!("NEW, {how}\t{}", names.axiom(&ac)));
            self.root.ont.insert(ac);
        }

        let mut pairs: Vec<(&str, &str)> = Vec::new();
        for class in classes.iter().filter(|c| *c != OWL_THING && *c != OWL_NOTHING) {
            let ignored = |c: &str| self.options.ignored_equivalents.contains(&names.id(c));
            for other in hierarchy.equivalent.get(class).into_iter().flatten() {
                if !ignored(class) && !ignored(other) {
                    pairs.push((class, other));
                }
            }
        }
        if !pairs.is_empty() {
            let stated: Vec<String> =
                pairs.iter().map(|(a, b)| names.axiom(&equivalence(&self.root, a, b))).collect();
            report.extend(stated.iter().map(|s| format!("EQUIVALENT_CLASS_PAIR\t{s}")));
            let seed = pairs.iter().flat_map(|(a, b)| [a.to_string(), b.to_string()]).collect();
            self.save_module(&self.closure(), "equivalent-classes", &seed)?;
            if !self.options.allow_equivalent_pairs && !self.options.force {
                self.save_report(report)?;
                let named: BTreeSet<&str> = stated.iter().map(String::as_str).collect();
                bail!(
                    "the ontology {} has equivalent named classes\n{}",
                    self.id,
                    named.into_iter().collect::<Vec<_>>().join("\n")
                );
            }
        }

        for (sub, sup, stated) in &redundant {
            report.push(format!("REDUNDANT\t{}", names.axiom(stated)));
            let gone: Vec<Axiom> = self
                .root
                .ont
                .iter()
                .filter(|ac| match &ac.component {
                    Component::SubClassOf(SubClassOf { sub: CE::Class(c), sup: CE::Class(d) }) => {
                        c.0.as_ref() == sub.as_str() && d.0.as_ref() == sup.as_str()
                    }
                    _ => false,
                })
                .cloned()
                .collect();
            for ac in &gone {
                self.root.ont.remove(ac);
            }
        }

        self.report_doubled(&names, order, &mut report)?;
        self.save_report(report)
    }

    /// Report each class that is stated both a subclass of another and a
    /// subclass of something related to that other: one of the two is likely to
    /// be a mistake.
    fn report_doubled(&self, names: &Names, order: NaturalOrder, report: &mut Vec<String>) -> Result<()> {
        // An axiom two ontologies of the closure state is one here.
        let mut stated: BTreeMap<&str, Vec<&Axiom>> = BTreeMap::new();
        for ac in self.all().flat_map(|m| m.ont.iter()) {
            if let Component::SubClassOf(SubClassOf { sub: CE::Class(sub), .. }) = &ac.component {
                stated.entry(sub.0.as_ref()).or_default().push(ac);
            }
        }
        let mut seed: HashSet<String> = HashSet::new();
        for (class, axioms) in stated {
            let axioms = sorted_set(axioms, |a, b| order.axiom(a, b));
            for main in &axioms {
                let Component::SubClassOf(SubClassOf { sup: CE::Class(sup), .. }) = &main.component else { continue };
                for other in &axioms {
                    let Component::SubClassOf(SubClassOf { sup: CE::ObjectSomeValuesFrom { ope, bce }, .. }) =
                        &other.component
                    else {
                        continue;
                    };
                    if !matches!(bce.as_ref(), CE::Class(filler) if filler == sup) {
                        continue;
                    }
                    let OPE::ObjectProperty(property) = ope else {
                        bail!("a class and one the inverse of a property relates it to are both stated: {}", names.axiom(other));
                    };
                    report.push(format!(
                        "POTENTIAL_REDUNDANT\t{} {} {} is also a simple SubClassOf.",
                        names.entity(class),
                        names.entity(property.0.as_ref()),
                        names.entity(sup.0.as_ref())
                    ));
                    for ac in [main, other] {
                        seed.extend(crate::sig::typed_signature(&ac.component).into_iter().map(|(_, iri)| iri));
                        seed.extend(ac.ann.iter().map(|a| a.ap.0.to_string()));
                    }
                }
            }
        }
        if seed.is_empty() {
            return Ok(());
        }
        self.save_module(&self.closure(), "potential-redundant", &seed)
    }

    /// Write the axioms of `closure` that bear on the entities `seed` names, as
    /// `<id>-<what>-module.owl`.
    fn save_module(&self, closure: &Model, what: &str, seed: &HashSet<String>) -> Result<()> {
        let mut module = crate::extract::extract(closure, seed, crate::extract::Method::Bot);
        let header: Vec<Axiom> =
            module.ont.iter().filter(|ac| !super::is_axiom(&ac.component)).cloned().collect();
        for ac in &header {
            module.ont.remove(ac);
        }
        module.ont.insert(AnnotatedComponent::from(Component::OntologyID(horned_owl::model::OntologyID {
            iri: Some(module.build.iri("owlapi:ontology1")),
            viri: None,
        })));
        module.detach_import_closure();
        module.new_document_format();
        module.owlapi_456 = true;
        let path = self.out.staged(&format!("{}-{what}-module.owl", self.id))?;
        crate::io::save_as(&mut module, &path, crate::io::Format::RdfXml)
    }

    fn save_report(&self, mut lines: Vec<String>) -> Result<()> {
        lines.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        self.out.report(&format!("{}-reasoner-report.txt", self.id), &text)
    }
}

/// `EquivalentClasses(a b)`.
fn equivalence(model: &Model, a: &str, b: &str) -> Axiom {
    let class = |iri: &str| CE::Class(model.build.class(iri));
    AnnotatedComponent {
        component: Component::EquivalentClasses(EquivalentClasses(vec![class(a), class(b)])),
        ann: Default::default(),
    }
}
