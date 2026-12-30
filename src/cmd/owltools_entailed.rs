//! `om owltools --tag-entailed-axioms`: which subclass axioms of an ontology the rest of it
//! implies.

use std::collections::{BTreeSet, HashMap, HashSet};

use anyhow::Result;
use horned_owl::model::{
    AnnotatedComponent, ClassExpression as CE, Component, EquivalentClasses, MutableOntology as _,
    ObjectPropertyExpression as OPE, SubClassOf, SubObjectPropertyExpression,
};

use crate::cmd::owltools_ops::{text_of, OBO_IN_OWL, OWL_NOTHING, OWL_THING};
use crate::cmd::owltools_reasoned::{own, Hierarchy};
use crate::cmd::reason::ReasonerKind;
use crate::model::{Model, Str};

/// `--tag-entailed-axioms`: a subclass axiom under a named class that the rest of the
/// ontology implies is annotated `oboInOwl:source "direct"`, or `"indirect"` where another
/// class stands between the two, in place of the annotations it had.
pub(crate) fn tag_entailed(model: &mut Model, kind: ReasonerKind) -> Result<()> {
    let axioms: Vec<(AnnotatedComponent<Str>, SubClassOf<Str>)> = own(model)
        .filter_map(|ac| match &ac.component {
            Component::SubClassOf(sc) if matches!(sc.sup, CE::Class(_)) => Some((ac.clone(), sc.clone())),
            _ => None,
        })
        .collect();
    if axioms.is_empty() {
        return Ok(());
    }
    let hierarchy = Hierarchy::of(model, kind, axioms.iter().map(|(_, sc)| sc.sub.clone()))?;
    let mut times: HashMap<&SubClassOf<Str>, usize> = HashMap::new();
    for ac in model.ont.iter() {
        if let Component::SubClassOf(sc) = &ac.component {
            *times.entry(sc).or_default() += 1;
        }
    }
    let is_strict = |at: &usize| {
        let sc = &axioms[*at].1;
        hierarchy.is_above(hierarchy.class(&sc.sup), hierarchy.class(&sc.sub))
    };
    let (mut entailed, mut open): (Vec<usize>, Vec<usize>) =
        (0..axioms.len()).filter(is_strict).partition(|at| times[&axioms[*at].1] > 1);
    let modules = Modules::of(model, kind != ReasonerKind::Elk);
    if kind == ReasonerKind::Elk {
        let (implied, left) = by_stand_ins(model, kind, &hierarchy, &modules, &axioms, open)?;
        entailed.extend(implied);
        open = left;
    }
    for Group { open: group, part, .. } in modules.independent(&axioms, &open) {
        let without: HashSet<&SubClassOf<Str>> = group.iter().map(|at| &axioms[*at].1).collect();
        let mut left = Model::new();
        for axiom in part.into_iter().map(|axiom| modules.axioms[axiom]) {
            if !matches!(axiom, Component::SubClassOf(sc) if without.contains(sc)) {
                left.ont.insert(axiom.clone());
            }
        }
        let left = Hierarchy::of(&left, kind, group.iter().map(|at| axioms[*at].1.sub.clone()))?;
        entailed.extend(group.into_iter().filter(|at| {
            let sc = &axioms[*at].1;
            left.is_above(left.class(&sc.sup), left.class(&sc.sub))
        }));
    }
    let source = format!("{OBO_IN_OWL}source");
    let tags = ["direct", "indirect"].map(|tag| text_of(&model.build, "", &source, tag.to_string()).ann);
    let tagged: Vec<(&AnnotatedComponent<Str>, AnnotatedComponent<Str>)> = entailed
        .into_iter()
        .map(|at| {
            let (ac, sc) = &axioms[at];
            let direct = hierarchy.directly_above(hierarchy.class(&sc.sub)).contains(hierarchy.class(&sc.sup));
            let ann = BTreeSet::from([tags[usize::from(!direct)].clone()]);
            (ac, AnnotatedComponent { component: ac.component.clone(), ann })
        })
        .collect();
    crate::cmd::owltools_subset::on_its_own(model, |model| {
        for (ac, _) in &tagged {
            model.ont.remove(*ac);
        }
        for (_, ac) in tagged {
            model.ont.insert(ac);
        }
    });
    Ok(())
}

/// Of the axioms `open`, those the rest of the ontology implies, and those that this does not
/// tell of.
///
/// Beside each axiom `C SubClassOf D` stands a class that is said to be all that `C` is, but
/// for that axiom. In EL that class is under `D` where the others put `C` there, unless one
/// takes `C` for a part of something it is about; and the axiom has no part in it where it
/// has none in what is said of the classes that stand-in is said to be.
fn by_stand_ins(
    model: &Model,
    kind: ReasonerKind,
    hierarchy: &Hierarchy,
    modules: &Modules,
    axioms: &[(AnnotatedComponent<Str>, SubClassOf<Str>)],
    open: Vec<usize>,
) -> Result<(Vec<usize>, Vec<usize>)> {
    let mut said_of: HashMap<&str, Vec<&CE<Str>>> = HashMap::new();
    let mut parts: HashSet<&str> = HashSet::new();
    for ac in model.ont.iter() {
        match &ac.component {
            Component::SubClassOf(sc) => {
                if let CE::Class(sub) = &sc.sub {
                    said_of.entry(&sub.0).or_default().push(&sc.sup);
                }
                parts.extend(operands(&sc.sub));
            }
            Component::EquivalentClasses(EquivalentClasses(members)) => {
                for (at, member) in members.iter().enumerate() {
                    if let CE::Class(class) = member {
                        let others = members.iter().enumerate().filter(|(other, _)| *other != at).map(|(_, member)| member);
                        said_of.entry(&class.0).or_default().extend(others);
                    }
                    parts.extend(operands(member));
                }
            }
            Component::DisjointUnion(union) => parts.extend(union.1.iter().filter_map(|member| match member {
                CE::Class(class) => Some(&*class.0),
                _ => None,
            })),
            _ => {}
        }
    }
    let mut with_them = model.clone();
    let mut stand_ins: Vec<(usize, String, Vec<&CE<Str>>)> = Vec::new();
    let (mut implied, mut left): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    for at in open {
        let sc = &axioms[at].1;
        if hierarchy.class(&sc.sup) == OWL_THING {
            implied.push(at);
            continue;
        }
        let CE::Class(sub) = &sc.sub else {
            left.push(at);
            continue;
        };
        if parts.contains(&*sub.0) || hierarchy.unsatisfiable.contains(&*sub.0) {
            left.push(at);
            continue;
        }
        let others: Vec<&CE<Str>> = said_of.get(&*sub.0).into_iter().flatten().copied().filter(|said| **said != sc.sup).collect();
        let iri = format!("http://owltools.org/S{at}");
        for said in &others {
            let sub = CE::Class(with_them.build.class(iri.as_str()));
            with_them.ont.insert(Component::SubClassOf(SubClassOf { sub, sup: (*said).clone() }));
        }
        stand_ins.push((at, iri, others));
    }
    let found = Hierarchy::of(&with_them, kind, [])?;
    for (at, iri, others) in stand_ins {
        let sc = &axioms[at].1;
        if others.is_empty() || !found.is_above(found.class(&sc.sup), &iri) {
            continue;
        }
        let of = |ce: &CE<Str>| names_in(&Component::SubClassOf(SubClassOf { sub: ce.clone(), sup: sc.sup.clone() }));
        let part = modules.of_names(others.into_iter().flat_map(of).collect());
        match part.into_iter().any(|axiom| matches!(modules.axioms[axiom], Component::SubClassOf(other) if other == sc)) {
            true => left.push(at),
            false => implied.push(at),
        }
    }
    Ok((implied, left))
}

/// The classes an intersection or a union is of, those of one inside it too.
fn operands(expression: &CE<Str>) -> Vec<&str> {
    match expression {
        CE::ObjectIntersectionOf(members) | CE::ObjectUnionOf(members) => members
            .iter()
            .flat_map(|member| match member {
                CE::Class(class) => vec![&*class.0],
                other => operands(other),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The axioms of an ontology by the classes and properties that make each of them say
/// something.
///
/// Of the axioms that have a part in what the ontology says of some classes, those are left
/// out whose subclass nothing is known to be in, as long as a class or a property it is made
/// of is none of them: what is left holds the ⊥-module for the classes, and says as much of
/// them.
struct Modules<'a> {
    axioms: Vec<&'a Component<Str>>,
    /// The sets of names any one of which is enough for an axiom to say something: the
    /// axiom and how many there are.
    enough: Vec<(usize, usize)>,
    /// The sets each name is in.
    of_name: HashMap<String, Vec<usize>>,
    /// The axioms that say something whatever the names are.
    always: Vec<usize>,
}

impl<'a> Modules<'a> {
    /// `individuals`: whether what is said of individuals has a part in what is said of
    /// classes, which in EL it has not.
    fn of(model: &'a Model, individuals: bool) -> Modules<'a> {
        let mut out = Modules { axioms: Vec::new(), enough: Vec::new(), of_name: HashMap::new(), always: Vec::new() };
        for ac in model.ont.iter() {
            let sets = match &ac.component {
                Component::AnnotationAssertion(_)
                | Component::DeclareClass(_)
                | Component::DeclareObjectProperty(_)
                | Component::DeclareAnnotationProperty(_)
                | Component::DeclareDataProperty(_)
                | Component::DeclareDatatype(_)
                | Component::DeclareNamedIndividual(_)
                | Component::SubAnnotationPropertyOf(_)
                | Component::AnnotationPropertyDomain(_)
                | Component::AnnotationPropertyRange(_)
                | Component::OntologyAnnotation(_)
                | Component::OntologyID(_)
                | Component::DocIRI(_)
                | Component::Import(_) => continue,
                Component::ClassAssertion(_)
                | Component::ObjectPropertyAssertion(_)
                | Component::NegativeObjectPropertyAssertion(_)
                | Component::DataPropertyAssertion(_)
                | Component::NegativeDataPropertyAssertion(_)
                | Component::SameIndividual(_)
                | Component::DifferentIndividuals(_)
                    if !individuals =>
                {
                    continue
                }
                Component::SubClassOf(sc) => members_need(&sc.sub),
                Component::EquivalentClasses(eq) => eq.0.iter().flat_map(members_need).collect(),
                Component::DisjointClasses(disjoint) => disjoint.0.iter().flat_map(members_need).collect(),
                Component::SubObjectPropertyOf(axiom) => match &axiom.sub {
                    SubObjectPropertyExpression::ObjectPropertyExpression(sub) => vec![property(sub)],
                    SubObjectPropertyExpression::ObjectPropertyChain(chain) => vec![chain.iter().flat_map(property).collect()],
                },
                Component::ObjectPropertyDomain(axiom) => vec![property(&axiom.ope)],
                Component::ObjectPropertyRange(axiom) => vec![property(&axiom.ope)],
                Component::TransitiveObjectProperty(axiom) => vec![property(&axiom.0)],
                Component::FunctionalObjectProperty(axiom) => vec![property(&axiom.0)],
                Component::InverseObjectProperties(axiom) => vec![property(&axiom.0), property(&axiom.1)],
                Component::EquivalentObjectProperties(axiom) => axiom.0.iter().map(property).collect(),
                _ => vec![BTreeSet::new()],
            };
            let axiom = out.axioms.len();
            out.axioms.push(&ac.component);
            if sets.iter().any(BTreeSet::is_empty) {
                out.always.push(axiom);
                continue;
            }
            for set in sets {
                out.enough.push((axiom, set.len()));
                for name in set {
                    out.of_name.entry(name).or_default().push(out.enough.len() - 1);
                }
            }
        }
        out
    }

    /// The axioms that have a part in what is said of `names`, by their place.
    fn of_names(&self, names: Vec<String>) -> HashSet<usize> {
        let mut known: HashSet<String> = HashSet::new();
        let mut missing: HashMap<usize, usize> = HashMap::new();
        let mut taken: HashSet<usize> = HashSet::new();
        let mut waiting = names;
        waiting.extend(self.always.iter().flat_map(|axiom| names_in(self.axioms[*axiom])));
        while let Some(name) = waiting.pop() {
            if known.contains(&name) {
                continue;
            }
            for set in self.of_name.get(&name).into_iter().flatten() {
                let (axiom, size) = self.enough[*set];
                let missing = missing.entry(*set).or_insert(size);
                *missing -= 1;
                if *missing == 0 && taken.insert(axiom) {
                    waiting.extend(names_in(self.axioms[axiom]));
                }
            }
            known.insert(name);
        }
        taken.extend(&self.always);
        taken
    }


    /// `open`, places of `axioms`, in groups none of which holds an axiom that has a part in
    /// what the ontology says of the classes of another: with a whole group gone, each of
    /// its axioms follows just where it does with it alone gone.
    fn independent(&self, axioms: &[(AnnotatedComponent<Str>, SubClassOf<Str>)], open: &[usize]) -> Vec<Group> {
        let places: HashMap<&SubClassOf<Str>, usize> = open.iter().map(|at| (&axioms[*at].1, *at)).collect();
        let mut groups: Vec<Group> = Vec::new();
        for at in open {
            let part = self.of_names(names_in(&Component::SubClassOf(axioms[*at].1.clone())));
            let place = |axiom: &usize| match self.axioms[*axiom] {
                Component::SubClassOf(sc) => places.get(sc).copied().filter(|other| other != at),
                _ => None,
            };
            let others: HashSet<usize> = part.iter().filter_map(place).collect();
            let fits = |group: &Group| !group.others.contains(at) && !group.open.iter().any(|other| others.contains(other));
            match groups.iter_mut().find(|group| fits(group)) {
                Some(group) => {
                    group.open.push(*at);
                    group.others.extend(others);
                    group.part.extend(part);
                }
                None => groups.push(Group { open: vec![*at], others, part }),
            }
        }
        groups
    }
}

/// Open axioms that can be asked about at once ([`Modules::independent`]).
struct Group {
    open: Vec<usize>,
    /// The other open axioms that have a part in what is said of the classes of these.
    others: HashSet<usize>,
    /// The axioms that have, by their place in [`Modules::axioms`].
    part: HashSet<usize>,
}

/// The classes and object properties `component` names.
fn names_in(component: &Component<Str>) -> Vec<String> {
    use crate::sig::kind::{CLASS, OBJECT_PROPERTY};
    let entities = crate::sig::typed_signature(component).into_iter();
    entities.filter(|(kind, _)| [CLASS, OBJECT_PROPERTY].contains(kind)).map(|(_, iri)| iri).collect()
}

fn property(expression: &OPE<Str>) -> BTreeSet<String> {
    let (OPE::ObjectProperty(property) | OPE::InverseObjectProperty(property)) = expression;
    BTreeSet::from([property.0.to_string()])
}

/// The sets of classes and properties any of which `expression` needs all of to have a
/// member: one with an empty set may have one without.
fn members_need(expression: &CE<Str>) -> Vec<BTreeSet<String>> {
    match expression {
        CE::Class(class) if *class.0 == *OWL_NOTHING => Vec::new(),
        CE::Class(class) if *class.0 == *OWL_THING => vec![BTreeSet::new()],
        CE::Class(class) => vec![BTreeSet::from([class.0.to_string()])],
        CE::ObjectSomeValuesFrom { ope, bce } => {
            members_need(bce).into_iter().map(|set| &set | &property(ope)).collect()
        }
        CE::ObjectUnionOf(members) => members.iter().flat_map(members_need).collect(),
        CE::ObjectIntersectionOf(members) => {
            let mut sets = vec![BTreeSet::new()];
            for member in members {
                let needed = members_need(member);
                // Fewer names are enough, too, where there are too many ways.
                if sets.len() * needed.len() > 16 {
                    continue;
                }
                sets = sets.iter().flat_map(|set| needed.iter().map(move |other| set | other)).collect();
            }
            sets
        }
        _ => vec![BTreeSet::new()],
    }
}
