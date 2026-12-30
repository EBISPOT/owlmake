//! What the clauses of an OBO document cannot say and its `owl-axioms:` line says.
//!
//! A statement of an ontology is in a clause that reads back as it, or in `owl-axioms:`,
//! where no clause does.

use horned_owl::model::AnnotatedComponent;

use super::*;
use crate::io::entities::{self, Kind};

type Axiom = AnnotatedComponent<RcStr>;

/// The properties that `format-version:` and the `id:` of a frame are read as.
const OBO_FORMAT_VERSION: &str = "http://www.geneontology.org/formats/oboInOwl#hasOBOFormatVersion";
const OBO_ID: &str = "http://www.geneontology.org/formats/oboInOwl#id";

/// What of an ontology its document's clauses do not say.
#[derive(Default)]
pub(super) struct Unsaid<'a> {
    /// The axioms no clause is written of.
    no_clause: HashSet<*const Axiom>,
    /// The axioms `owl-axioms:` states, besides those [`collect_untranslatable`] finds.
    stated: Vec<&'a Axiom>,
    /// The axioms `owl-axioms:` states in the place of those of `replaced`.
    made: Vec<Axiom>,
    replaced: HashSet<*const Axiom>,
}

impl<'a> Unsaid<'a> {
    pub(super) fn of(ctx: &Ctx, model: &'a Model) -> Unsaid<'a> {
        let mut unsaid = Unsaid::default();
        unsaid.definitions(ctx, model);
        unsaid.relations(model);
        unsaid.unnamed(ctx, model);
        unsaid
    }

    /// Whether a clause is written of `axiom`.
    pub(super) fn has_clause(&self, axiom: &Axiom) -> bool {
        !self.no_clause.contains(&std::ptr::from_ref(axiom))
    }

    /// The axioms of `owl-axioms:`, with those of `untranslatable`.
    pub(super) fn with(&'a self, mut untranslatable: Vec<&'a Axiom>) -> Vec<&'a Axiom> {
        untranslatable.extend(&self.stated);
        untranslatable.retain(|axiom| !self.replaced.contains(&std::ptr::from_ref(*axiom)));
        untranslatable.extend(&self.made);
        untranslatable
    }

    fn only_in_axioms(&mut self, axiom: &'a Axiom) {
        self.no_clause.insert(axiom);
        self.stated.push(axiom);
    }

    /// The definitions of the classes. A frame has the `intersection_of:` lines of one
    /// definition and the `union_of:` lines of one: a reader takes all there are for the
    /// parts of a single one. The first of a class in the natural order that its lines say
    /// whole is that one.
    fn definitions(&mut self, ctx: &Ctx, model: &'a Model) {
        let merges = Behaviour::OboMergesDefinitions.is_reproduced();
        let under_view = !Behaviour::OboViewTakesEveryDefinition.is_reproduced();
        let view = view_relation(model).filter(|_| under_view).and_then(|relation| match relation {
            AnnotationValue::Literal(l) => Some(expand_curie(l.literal())),
            AnnotationValue::IRI(i) => Some(i.to_string()),
            AnnotationValue::AnonymousIndividual(_) => None,
        });
        let mut definitions: Vec<(&str, &CE<RcStr>, &'a Axiom)> = Vec::new();
        for axiom in model.ont.iter() {
            let Component::EquivalentClasses(eq) = &axiom.component else { continue };
            let mut named = eq.0.iter().filter_map(|member| match member {
                CE::Class(class) => Some(class.0.as_ref()),
                _ => None,
            });
            let (Some(class), None) = (named.next(), named.next()) else { continue };
            let other: Vec<&CE<RcStr>> = eq.0.iter().filter(|member| !matches!(member, CE::Class(_))).collect();
            let defined_as = match (&view, other.as_slice()) {
                (None, [definition]) => *definition,
                // Every equivalence of one class a document with a view relation states, a
                // reader takes for one under that relation. One that is not is the two
                // subclass axioms it consists of.
                (Some(relation), [CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce }])
                    if p.0.as_ref() == relation && !matches!(bce.as_ref(), CE::Class(_)) =>
                {
                    bce.as_ref()
                }
                (Some(_), others) => {
                    self.no_clause.insert(axiom);
                    self.replaced.insert(axiom);
                    let Some(class) = eq.0.iter().find(|member| matches!(member, CE::Class(_))) else { continue };
                    for other in others {
                        for (sub, sup) in [(class, *other), (*other, class)] {
                            let component = Component::SubClassOf(SubClassOf { sub: sub.clone(), sup: sup.clone() });
                            self.made.push(AnnotatedComponent { component, ann: axiom.ann.clone() });
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            definitions.push((class, defined_as, axiom));
        }
        if merges {
            return;
        }
        definitions.sort_by(|(a, x, m), (b, y, n)| {
            a.cmp(b).then_with(|| ctx.order.ce(x, y)).then_with(|| m.ann.cmp(&n.ann))
        });
        let (mut has_intersection, mut has_union) = (HashSet::new(), HashSet::new());
        for (class, definition, axiom) in definitions {
            let said = match definition {
                CE::ObjectIntersectionOf(parts) => is_intersection_of(ctx, parts) && has_intersection.insert(class),
                CE::ObjectUnionOf(parts) => is_union_of(parts) && has_union.insert(class),
                _ => false,
            };
            if !said {
                self.only_in_axioms(axiom);
            }
        }
    }

    /// The axioms about relations, and those that relate a class through the inverse of one,
    /// which has no id.
    fn relations(&mut self, model: &'a Model) {
        let inverse_is_refused = Behaviour::OboRefusesInverses.is_reproduced();
        let relations_are_lost = Behaviour::OboLosesRelationAxioms.is_reproduced();
        for axiom in model.ont.iter() {
            let said = match &axiom.component {
                Component::SubClassOf(_) => inverse_is_refused || !relates_through_an_inverse(&axiom.component),
                Component::EquivalentObjectProperties(of) => relations_are_lost || of.0.len() == 2,
                Component::DisjointObjectProperties(of) => relations_are_lost || of.0.len() == 2,
                Component::ObjectPropertyDomain(domain) => relations_are_lost || matches!(domain.ce, CE::Class(_)),
                _ => true,
            };
            if !said {
                self.only_in_axioms(axiom);
            }
        }
    }

    /// The statements about an address that no id is read as, such as `mailto:a@b.org`, which
    /// is read as an id with the prefix `mailto`.
    fn unnamed(&mut self, ctx: &Ctx, model: &'a Model) {
        if !ctx.reads_back {
            return;
        }
        let mut named: HashMap<String, bool> = HashMap::new();
        for axiom in model.ont.iter() {
            if matches!(axiom.component, Component::OntologyID(_) | Component::Import(_)) || !self.has_clause(axiom) {
                continue;
            }
            let mut iris = crate::sig::all_iris(&axiom.component);
            iris.extend(axiom.ann.iter().map(|a| a.ap.0.to_string()));
            let mut is_named = |iri: String| match iri.split_once("://") {
                // The common ones are read as they stand.
                Some(("http" | "https", _)) => true,
                _ => *named.entry(iri).or_insert_with_key(|iri| reads_as(&ctx.id(iri), iri)),
            };
            if !iris.into_iter().all(&mut is_named) {
                self.only_in_axioms(axiom);
            }
        }
    }
}

/// Whether `intersection_of:` lines say the parts of a definition, each by one that reads
/// back as it.
fn is_intersection_of(ctx: &Ctx, parts: &[CE<RcStr>]) -> bool {
    let named = |ce: &CE<RcStr>| match ce {
        CE::Class(class) => Some(class.0.clone()),
        _ => None,
    };
    // The relation and the class of a restriction, which a line has both of.
    let restricted = |ce: &CE<RcStr>| match ce {
        CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce }
        | CE::ObjectAllValuesFrom { ope: OPE::ObjectProperty(p), bce }
        | CE::ObjectMinCardinality { ope: OPE::ObjectProperty(p), bce, .. }
        | CE::ObjectMaxCardinality { ope: OPE::ObjectProperty(p), bce, .. }
        | CE::ObjectExactCardinality { ope: OPE::ObjectProperty(p), bce, .. } => Some((p.0.clone(), named(bce)?)),
        _ => None,
    };
    let said = |part: &CE<RcStr>| match part {
        CE::Class(_) => true,
        CE::ObjectAllValuesFrom { ope: OPE::ObjectProperty(_), bce } => match bce.as_ref() {
            CE::ObjectComplementOf(of) => named(of).is_some(),
            of => named(of).is_some(),
        },
        // One line has a minimum and a maximum of one relation, or an `only` and a `some`.
        CE::ObjectIntersectionOf(both) => {
            let pair = crate::io::natural_order::sorted_set(both, |a, b| ctx.order.ce(a, b));
            matches!(
                pair.as_slice(),
                [CE::ObjectSomeValuesFrom { .. }, CE::ObjectAllValuesFrom { .. }]
                    | [CE::ObjectMinCardinality { .. }, CE::ObjectMaxCardinality { n: 1.., .. }]
            ) && restricted(pair[0]).is_some_and(|first| restricted(pair[1]) == Some(first))
        }
        // None at all is `cardinality="0"`, which reads as `only not`.
        CE::ObjectExactCardinality { n: 0, .. } | CE::ObjectMaxCardinality { n: 0, .. } => false,
        part => restricted(part).is_some(),
    };
    parts.iter().all(said) && parts.iter().collect::<HashSet<_>>().len() > 1
}

/// Whether `union_of:` lines say the parts of a definition: two classes or more.
fn is_union_of(parts: &[CE<RcStr>]) -> bool {
    parts.iter().all(|part| matches!(part, CE::Class(_))) && parts.iter().collect::<HashSet<_>>().len() > 1
}

/// The declarations a document needs beside its other statements. A frame, of one of the
/// subjects `framed`, declares what it is of, a clause that restricts a relation the class it
/// restricts it to, and an annotation its property.
pub(super) fn undeclared<'a>(ctx: &Ctx, model: &'a Model, framed: HashSet<(Kind, &str)>) -> Vec<&'a Axiom> {
    let mut annotates: HashSet<&str> = HashSet::from([OBO_FORMAT_VERSION]);
    if !framed.is_empty() {
        annotates.insert(OBO_ID);
    }
    for axiom in model.ont.iter() {
        let mut annotations: Vec<&Annotation<RcStr>> = axiom.ann.iter().collect();
        match &axiom.component {
            Component::AnnotationAssertion(aa) => annotations.push(&aa.ann),
            Component::OntologyAnnotation(oa) => annotations.push(&oa.0),
            Component::SubAnnotationPropertyOf(of) => annotates.extend([of.sub.0.as_ref(), of.sup.0.as_ref()]),
            _ => {}
        }
        while let Some(annotation) = annotations.pop() {
            annotates.insert(annotation.ap.0.as_ref());
            annotations.extend(&annotation.ann);
        }
    }
    let fillers = ctx.fillers.borrow();
    let is_undeclared = |axiom: &&Axiom| {
        let Some((kind, iri)) = entities::declaration(&axiom.component) else { return false };
        let is_named = match kind {
            Kind::Class => fillers.contains(iri),
            Kind::AnnotationProperty => annotates.contains(iri),
            _ => false,
        };
        !axiom.ann.is_empty() || !(entities::is_builtin(kind, iri) || framed.contains(&(kind, iri)) || is_named)
    };
    model.ont.iter().filter(is_undeclared).collect()
}
