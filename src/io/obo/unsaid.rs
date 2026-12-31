//! The statements of an ontology that no clause of its OBO document is written of.
//!
//! They are the ones a clause would say something else of: a second definition of a class, a
//! relation's three equals, a label that is an address. Its `owl-axioms:` line states them
//! ([`said`](super::said) tells what else that has to state).

use super::*;
use crate::io::entities::{self, Kind};

/// The tags whose value is an id, and so one word.
const ID_TAGS: &[&str] = &[
    "replaced_by", "consider", "alt_id", "subset", "namespace", "creation_date", "disjoint_over", "is_a", "union_of",
    "equivalent_to", "disjoint_from", "domain", "range", "inverse_of", "transitive_over",
];

/// The tags whose value is a text, which a reader takes for no address.
const TEXT_TAGS: &[&str] = &[
    "name", "def", "comment", "EXACT", "NARROW", "BROAD", "RELATED", "namespace", "created_by", "creation_date",
    "alt_id", "disjoint_over", "expand_assertion_to", "expand_expression_to",
];

#[derive(Default)]
pub(super) struct Unsaid<'a> {
    no_clause: HashSet<*const Axiom>,
    /// The statements no clause is written of.
    pub(super) axioms: Vec<&'a Axiom>,
    /// Those of them that `owl-axioms:` states as two ([`in_two_axioms`]).
    in_two: HashSet<*const Axiom>,
}

impl<'a> Unsaid<'a> {
    pub(super) fn of(ctx: &Ctx, model: &'a Model) -> Unsaid<'a> {
        let mut unsaid = Unsaid::default();
        unsaid.definitions(ctx, model);
        unsaid.relations(model);
        unsaid.values(ctx, model);
        unsaid.unnamed(ctx, model);
        unsaid
    }

    fn has_clause(&self, axiom: &Axiom) -> bool {
        !self.no_clause.contains(&std::ptr::from_ref(axiom))
    }

    /// Whether `axiom` is one that `owl-axioms:` states as two.
    pub(super) fn is_in_two(&self, axiom: &Axiom) -> bool {
        self.in_two.contains(&std::ptr::from_ref(axiom))
    }

    fn only_in_axioms(&mut self, axiom: &'a Axiom) {
        if self.no_clause.insert(axiom) {
            self.axioms.push(axiom);
        }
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
                (Some(_), _) => {
                    self.only_in_axioms(axiom);
                    self.in_two.insert(axiom);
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

    /// The annotations whose clause would have another value: a text where the value is an
    /// address, an address where it is a text, or the first word of several. So is an
    /// `xref:` by which a reader takes a relation for another one, and the one
    /// `intersection_of:` or `union_of:` of a relation, of which the format asks for two.
    fn values(&mut self, ctx: &Ctx, model: &'a Model) {
        let of_a_kind = Behaviour::OboSimplifiesValues.is_reproduced();
        let any_words = Behaviour::OboLinesBreak.is_reproduced();
        fn part(axiom: &Axiom) -> Option<(&AnnotationSubject<RcStr>, &str)> {
            let Component::AnnotationAssertion(aa) = &axiom.component else { return None };
            let tag = aa.ann.ap.0.strip_prefix(OIO).filter(|tag| matches!(*tag, "intersection_of" | "union_of"))?;
            Some((&aa.subject, tag))
        }
        let mut parts: HashMap<(&AnnotationSubject<RcStr>, &str), usize> = HashMap::new();
        for of in model.ont.iter().filter_map(part).filter(|_| !Behaviour::OboLosesAnnotations.is_reproduced()) {
            *parts.entry(of).or_default() += 1;
        }
        for axiom in model.ont.iter().filter(|axiom| part(axiom).is_some_and(|of| parts.get(&of) == Some(&1))) {
            self.only_in_axioms(axiom);
        }
        for axiom in model.ont.iter() {
            let said = match &axiom.component {
                Component::AnnotationAssertion(aa) => {
                    let subject = match &aa.subject {
                        AnnotationSubject::IRI(subject) => subject.as_ref(),
                        AnnotationSubject::AnonymousIndividual(_) => continue,
                    };
                    match (frame_tag(ctx, aa.ann.ap.0.as_ref()), &aa.ann.av) {
                        (Some(tag), AnnotationValue::IRI(_)) => of_a_kind || !TEXT_TAGS.contains(&tag),
                        (Some(tag), AnnotationValue::Literal(l)) => {
                            let text = l.literal().trim();
                            (of_a_kind || tag != "subset")
                                && (any_words || !ID_TAGS.contains(&tag) || !text.contains(char::is_whitespace))
                                && !(tag == "xref" && names_relation_of_ro(xref_id_desc(text).0) && ctx.renamed_by_xref.contains(subject))
                        }
                        _ => true,
                    }
                }
                Component::OntologyAnnotation(oa) => {
                    let is_address = matches!(&oa.0.av, AnnotationValue::IRI(_));
                    of_a_kind || !is_address || annotation_tag(oa.0.ap.0.as_ref()).is_none()
                }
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
            let mut is_named = |iri: String| *named.entry(iri).or_insert_with_key(|iri| has_id(ctx, iri));
            if !iris.into_iter().all(&mut is_named) {
                self.only_in_axioms(axiom);
            }
        }
    }

    /// The classes with a definition or a parent that no clause is written of. Each has a
    /// frame, as one with a clause has.
    pub(super) fn classes(&self, ctx: &Ctx, model: &'a Model) -> Vec<&'a str> {
        let class = |ce: &'a CE<RcStr>| match ce {
            CE::Class(class) => Some(class.0.as_ref()),
            _ => None,
        };
        let without_clause = model.ont.iter().filter(|axiom| !self.has_clause(axiom));
        let classes = without_clause.filter_map(|axiom| match &axiom.component {
            Component::SubClassOf(of) => class(&of.sub),
            Component::EquivalentClasses(eq) => eq.0.iter().find_map(class),
            _ => None,
        });
        classes.filter(|class| !entities::is_builtin(Kind::Class, class) && has_id(ctx, class)).collect()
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

/// Whether an id is read as `iri`.
fn has_id(ctx: &Ctx, iri: &str) -> bool {
    // The common ones are read as they stand.
    matches!(iri.split_once("://"), Some(("http" | "https", _))) || reads_as(&ctx.id(iri), iri)
}

/// Whether `union_of:` lines say the parts of a definition: two classes or more.
fn is_union_of(parts: &[CE<RcStr>]) -> bool {
    parts.iter().all(|part| matches!(part, CE::Class(_))) && parts.iter().collect::<HashSet<_>>().len() > 1
}
