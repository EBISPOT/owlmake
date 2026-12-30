//! What the clauses of an OBO document cannot say, or say less of than the ontology does,
//! and its `owl-axioms:` line says.
//!
//! Every statement of an ontology is in the document in one of three ways: in a
//! clause that reads back as it; in `owl-axioms:`, where no clause does; or in both, where a
//! clause says it but for a detail, such as the language of a text. The clause is then what
//! a person reads, and the reader takes the statement of `owl-axioms:` in its place
//! ([`replace_with_whole`]).

use horned_owl::model::AnnotatedComponent;

use super::*;
use crate::io::entities::{self, Kind};

type Axiom = AnnotatedComponent<RcStr>;

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// The properties that `format-version:` and the `id:` of a frame are read as.
const OBO_FORMAT_VERSION: &str = "http://www.geneontology.org/formats/oboInOwl#hasOBOFormatVersion";
const OBO_ID: &str = "http://www.geneontology.org/formats/oboInOwl#id";

/// How a clause says the value of an annotation.
enum Value {
    Whole,
    /// As a text alone, without the language or the datatype it has, or for an address.
    Simplified,
    /// As a text where it is an address, or as an address where it is a text.
    OfAnotherKind,
    /// Nowhere.
    Lost,
}

/// The frame an annotation has its clause in.
#[derive(Clone, Copy, PartialEq)]
enum Frame {
    Term,
    /// The [Typedef] of an object property.
    Relation,
    /// The [Typedef] of an annotation property.
    Tag,
}

/// The line of the header that an annotation property is described by.
#[derive(Default)]
struct HeaderLine {
    /// The property whose value is the line's text.
    text: &'static str,
    has_text: bool,
    has_scope: bool,
}

impl HeaderLine {
    /// Whether the line says `aa`, which it does of one text and of one scope.
    fn takes(&mut self, aa: &AnnotationAssertion<RcStr>, axiom: &Axiom) -> bool {
        let has = match (aa.ann.ap.0.as_ref(), &aa.ann.av) {
            (property, AnnotationValue::Literal(l)) if property == self.text && !l.literal().is_empty() => {
                &mut self.has_text
            }
            (property, value) if self.text == RDFS_LABEL && property.strip_prefix(OIO) == Some("hasScope") => {
                if synonym_scope(value).is_none() {
                    return false;
                }
                &mut self.has_scope
            }
            _ => return false,
        };
        axiom.ann.is_empty() && !std::mem::replace(has, true)
    }
}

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
        unsaid.annotations(ctx, model);
        unsaid.unnamed(ctx, model);
        unsaid.lesser(model);
        unsaid.labels_of_tags(model);
        unsaid
    }

    /// Whether a clause is written of `axiom`.
    pub(super) fn has_clause(&self, axiom: &Axiom) -> bool {
        !self.no_clause.contains(&std::ptr::from_ref(axiom))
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

    /// The annotations of the ontology, of its entities and of anything else.
    fn annotations(&mut self, ctx: &Ctx, model: &'a Model) {
        let framed = translated_subjects(model);
        let mut described: HashMap<&str, HeaderLine> = HashMap::new();
        let mut relations: HashSet<&str> = HashSet::new();
        for axiom in model.ont.iter() {
            if let Component::DeclareObjectProperty(relation) = &axiom.component {
                relations.insert(relation.0 .0.as_ref());
            }
            if let Component::SubAnnotationPropertyOf(of) = &axiom.component {
                let line = match of.sup.0.strip_prefix(OIO) {
                    Some("SubsetProperty") => HeaderLine { text: RDFS_COMMENT, ..Default::default() },
                    Some("SynonymTypeProperty") => HeaderLine { text: RDFS_LABEL, ..Default::default() },
                    _ => continue,
                };
                described.entry(of.sub.0.as_ref()).or_insert(line);
            }
        }
        let loses = !Behaviour::OboLosesAnnotations.is_reproduced();
        let simplifies = !Behaviour::OboSimplifiesValues.is_reproduced();
        for axiom in model.ont.iter() {
            match &axiom.component {
                Component::AnnotationAssertion(aa) => {
                    let subject = match &aa.subject {
                        AnnotationSubject::IRI(subject) => Some(subject.as_ref()),
                        AnnotationSubject::AnonymousIndividual(_) => None,
                    };
                    let line = subject.and_then(|subject| described.get_mut(subject));
                    let in_a_frame = subject.is_some_and(|subject| framed.contains(subject));
                    if !in_a_frame && !line.is_some_and(|line| line.takes(aa, axiom)) {
                        // The label is still what a comment names the subject by.
                        if loses {
                            self.stated.push(axiom);
                        }
                        continue;
                    }
                    let subject = subject.unwrap_or_default();
                    let frame = match () {
                        () if ctx.metadata_tags.contains(subject) => Frame::Tag,
                        () if relations.contains(subject) => Frame::Relation,
                        () => Frame::Term,
                    };
                    let value = self::value(ctx, subject, frame, &aa.ann);
                    self.annotation(axiom, value, !has_plain_annotations(axiom.ann.iter()), loses, simplifies);
                }
                Component::OntologyAnnotation(oa) => {
                    let annotations = oa.0.ann.iter().chain(&axiom.ann);
                    self.annotation(axiom, header_value(&oa.0), !has_plain_annotations(annotations), loses, simplifies);
                }
                Component::OntologyID(_) | Component::Import(_) => {}
                _ if simplifies && !has_plain_annotations(axiom.ann.iter()) => self.stated.push(axiom),
                _ => {}
            }
        }
    }

    /// The labels the properties of the tags have of themselves: reading `synonym:` gives
    /// `oboInOwl:hasExactSynonym` the label `has_exact_synonym`, unless the document gives it
    /// one. So a document that uses the tag does not state it.
    fn labels_of_tags(&mut self, model: &Model) {
        if Behaviour::OboLosesAnnotations.is_reproduced() {
            return;
        }
        let of_tags: HashMap<String, &str> = obo_builtin_annotation_properties().into_iter().collect();
        let label = |axiom: &'a Axiom| match &axiom.component {
            Component::AnnotationAssertion(aa) if aa.ann.ap.0.as_ref() == RDFS_LABEL => match &aa.subject {
                AnnotationSubject::IRI(of) => of_tags.get_key_value(of.as_ref()).map(|(of, own)| {
                    let is_own = matches!(&aa.ann.av, AnnotationValue::Literal(l) if is_plain(l) && l.literal() == own);
                    (of.as_str(), is_own && aa.ann.ann.is_empty() && axiom.ann.is_empty())
                }),
                AnnotationSubject::AnonymousIndividual(_) => None,
            },
            _ => None,
        };
        let mut labels: HashMap<&str, usize> = HashMap::new();
        for (of, _) in self.stated.iter().filter_map(|axiom| label(axiom)) {
            *labels.entry(of).or_default() += 1;
        }
        if labels.is_empty() {
            return;
        }
        let framed = translated_subjects(model);
        let stated: HashSet<*const Axiom> = self.stated.iter().map(|axiom| std::ptr::from_ref(*axiom)).collect();
        // Every document has a `format-version:`.
        let mut used: HashSet<&str> = HashSet::from([OBO_FORMAT_VERSION]);
        for axiom in model.ont.iter().filter(|axiom| self.has_clause(axiom)) {
            used.extend(axiom.ann.iter().map(|a| a.ap.0.as_ref()));
            match &axiom.component {
                Component::AnnotationAssertion(aa) => {
                    // One of a subset or a synonym type is in a line of the header.
                    let is_framed =
                        matches!(&aa.subject, AnnotationSubject::IRI(subject) if framed.contains(subject.as_ref()));
                    if is_framed || !stated.contains(&std::ptr::from_ref(axiom)) {
                        used.insert(aa.ann.ap.0.as_ref());
                    }
                }
                Component::OntologyAnnotation(oa) => drop(used.insert(oa.0.ap.0.as_ref())),
                Component::SubAnnotationPropertyOf(of) => drop(used.insert(of.sup.0.as_ref())),
                _ => {}
            }
        }
        self.stated.retain(|axiom| {
            !label(axiom).is_some_and(|(of, is_own)| is_own && labels.get(of) == Some(&1) && used.contains(of))
        });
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

    /// The statements that are the lesser one of another, where the ontology has both, as the
    /// labels `"one"` and `"one"@en`: a reader takes the one of `owl-axioms:` for the clause,
    /// so both are there.
    fn lesser(&mut self, model: &'a Model) {
        if Behaviour::OboSimplifiesValues.is_reproduced() {
            return;
        }
        let lesser: HashSet<Axiom> = self.stated.iter().flat_map(|axiom| lesser(axiom)).map(canonical).collect();
        if lesser.is_empty() {
            return;
        }
        let stated: HashSet<*const Axiom> = self.stated.iter().map(|axiom| std::ptr::from_ref(*axiom)).collect();
        let is_lesser = |axiom: &&'a Axiom| match axiom.component {
            Component::AnnotationAssertion(_) | Component::OntologyAnnotation(_) => lesser.contains(*axiom),
            _ => !axiom.ann.is_empty() && lesser.contains(&canonical((*axiom).clone())),
        };
        self.stated.extend(
            model.ont.iter().filter(|axiom| !stated.contains(&std::ptr::from_ref(*axiom))).filter(is_lesser),
        );
    }

    fn annotation(&mut self, axiom: &'a Axiom, value: Value, less: bool, loses: bool, simplifies: bool) {
        match value {
            Value::Lost if loses => self.only_in_axioms(axiom),
            Value::OfAnotherKind if simplifies => self.only_in_axioms(axiom),
            Value::Simplified if simplifies => self.stated.push(axiom),
            _ if less && simplifies => self.stated.push(axiom),
            _ => {}
        }
    }
}

/// How the clause of a frame says the value `ann` gives `subject`.
fn value(ctx: &Ctx, subject: &str, frame: Frame, ann: &Annotation<RcStr>) -> Value {
    let property = ann.ap.0.as_ref();
    let (text, address) = match &ann.av {
        AnnotationValue::AnonymousIndividual(_) => return Value::Lost,
        AnnotationValue::Literal(l) => (Some(l), None),
        AnnotationValue::IRI(i) => (None, Some(i.as_ref())),
    };
    let is_true = text.is_some_and(|l| l.literal() == "true" || is_boolean_literal(l) && l.literal() == "1");
    let is_false = text.is_some_and(|l| l.literal() == "false" || is_boolean_literal(l) && l.literal() == "0");
    let or_lost = |said: bool| if said { Value::Whole } else { Value::Lost };
    let is_an_id = |l: &Literal<RcStr>| !l.literal().is_empty() && !l.literal().contains(char::is_whitespace);
    match annotation_tag(property) {
        // A line with one of these tags says an axiom, and one with the tag of another property
        // is read as that property's.
        Some(tag) if RELATION_TAGS.contains(&tag) || property_of_tag(tag) != property => Value::Lost,
        None if property.strip_prefix(OIO) == Some("shorthand") => {
            let is_id = text.is_some_and(|l| *l.literal() == ctx.property_id(subject));
            or_lost(is_id || frame == Frame::Term)
        }
        None => match text {
            Some(Literal::Language { .. }) => Value::Simplified,
            _ => Value::Whole,
        },
        Some("is_obsolete") if !is_true => Value::Lost,
        Some("id") => {
            let stated = text.map(|l| l.literal().clone()).or(address.map(|i| ctx.id(i)));
            or_lost(stated.is_some_and(|id| id == ctx.frame_id(subject)))
        }
        Some(tag) if tag == "builtin" || tag.starts_with("is_") => {
            // In a [Typedef] each is a boolean, and these are one in any frame.
            let is_boolean = frame != Frame::Term || matches!(tag, "builtin" | "is_anonymous" | "is_obsolete");
            match text {
                _ if matches!(tag, "is_metadata_tag" | "is_class_level" | "is_transitive") && !(is_true || is_false) => {
                    Value::Lost
                }
                // A characteristic of a relation is an axiom.
                _ if frame == Frame::Relation && is_true && says_an_axiom(tag) => Value::Lost,
                Some(Literal::Language { .. }) => Value::Simplified,
                Some(l) if (is_true || is_false) && is_boolean_literal(l) != is_boolean => Value::Simplified,
                _ => Value::Whole,
            }
        }
        Some("subset") => if address.is_some() { Value::Whole } else { Value::OfAnotherKind },
        // One that says which relation a [Typedef] is of says it of another.
        Some("xref")
            if text.is_some_and(|l| names_relation_of_ro(l.literal())) && ctx.renamed_by_xref.contains(subject) =>
        {
            Value::OfAnotherKind
        }
        Some("xref") if address.is_some() => Value::Simplified,
        // These end with a space.
        Some("namespace" | "creation_date" | "alt_id" | "replaced_by" | "consider" | "disjoint_over")
            if text.is_some_and(|l| !is_an_id(l)) =>
        {
            Value::Lost
        }
        // That of a relation is read as another relation, merged into it.
        Some("alt_id") if frame == Frame::Relation && address.is_none() => Value::Simplified,
        // These are read as an address.
        Some("replaced_by" | "consider") => if address.is_some() { Value::Whole } else { Value::Simplified },
        Some(
            "name" | "def" | "comment" | "EXACT" | "NARROW" | "BROAD" | "RELATED" | "namespace" | "created_by"
            | "creation_date" | "xref" | "alt_id" | "disjoint_over" | "expand_assertion_to" | "expand_expression_to",
        ) => match text {
            Some(l) if is_plain(l) => Value::Whole,
            Some(_) => Value::Simplified,
            None => Value::OfAnotherKind,
        },
        Some(_) => Value::Whole,
    }
}

/// Whether a boolean tag says an axiom of the relation it is true of.
fn says_an_axiom(tag: &str) -> bool {
    matches!(
        tag,
        "is_transitive" | "is_symmetric" | "is_reflexive" | "is_asymmetric" | "is_functional" | "is_inverse_functional"
    )
}

/// How the header says the value of the ontology's annotation `ann`.
fn header_value(ann: &Annotation<RcStr>) -> Value {
    let tagged = annotation_tag(ann.ap.0.as_ref());
    match &ann.av {
        AnnotationValue::AnonymousIndividual(_) => Value::Lost,
        AnnotationValue::Literal(l) if tagged.is_some() && l.literal().trim().is_empty() => Value::Lost,
        AnnotationValue::Literal(Literal::Language { .. }) => Value::Simplified,
        AnnotationValue::Literal(l) if tagged.is_some() && !is_plain(l) => Value::Simplified,
        AnnotationValue::IRI(_) if tagged.is_some() => Value::OfAnotherKind,
        value if tagged.is_none() && unspellable_datatype(value) => Value::Lost,
        _ => Value::Whole,
    }
}

/// Whether a literal is a text and no more, which is what a clause has.
fn is_plain(l: &Literal<RcStr>) -> bool {
    match l {
        Literal::Simple { .. } => true,
        Literal::Language { .. } => false,
        Literal::Datatype { datatype_iri, .. } => datatype_iri.as_ref() == XSD_STRING,
    }
}

/// Whether the qualifiers of a clause say the annotations of a statement: a qualifier is a
/// name and a text.
fn has_plain_annotations<'b>(mut annotations: impl Iterator<Item = &'b Annotation<RcStr>>) -> bool {
    annotations.all(|a| a.ann.is_empty() && !matches!(&a.av, AnnotationValue::Literal(l) if !is_plain(l)))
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

/// `axiom`, with the set of classes it may be about in one order: it is the same axiom in
/// whatever order it has them.
fn canonical(axiom: Axiom) -> Axiom {
    let component = crate::io::canonical_component(&axiom.component).unwrap_or(axiom.component);
    AnnotatedComponent { component, ann: axiom.ann }
}

/// What the clauses of a document may say in the place of `axiom`, as they are read: with the
/// text of its value for a value that has a language or a datatype or is an address, with the
/// address that a text is read as, and with its annotations as texts that nothing annotates.
fn lesser(axiom: &Axiom) -> Vec<Axiom> {
    let b = Build::new();
    let texts = |text: &str| {
        let literal = text.to_string();
        [Literal::Simple { literal: literal.clone() }, Literal::Datatype { literal, datatype_iri: b.iri(XSD_STRING) }]
    };
    let plain = |a: &Annotation<RcStr>, typed: usize| Annotation {
        ann: Default::default(),
        ap: a.ap.clone(),
        av: match &a.av {
            AnnotationValue::Literal(l) => AnnotationValue::Literal(texts(l.literal())[typed].clone()),
            value => value.clone(),
        },
    };
    let (annotation, annotations) = match &axiom.component {
        Component::AnnotationAssertion(aa) => (Some(&aa.ann), &axiom.ann),
        Component::OntologyAnnotation(oa) => (Some(&oa.0), &oa.0.ann),
        _ => (None, &axiom.ann),
    };
    let mut values = vec![annotation.map(|a| a.av.clone())];
    match annotation.map(|a| (annotation_tag(a.ap.0.as_ref()), &a.av)) {
        Some((tag, AnnotationValue::Literal(l))) => {
            values.extend(texts(l.literal()).map(|text| Some(AnnotationValue::Literal(text))));
            if tag.is_some() && matches!(l.literal().as_str(), "true" | "false") {
                let datatype_iri = b.iri("http://www.w3.org/2001/XMLSchema#boolean");
                let literal = Literal::Datatype { literal: l.literal().clone(), datatype_iri };
                values.push(Some(AnnotationValue::Literal(literal)));
            }
            if matches!(tag, Some("replaced_by" | "consider")) && !l.literal().contains(char::is_whitespace) {
                values.push(Some(AnnotationValue::IRI(b.iri(expand_curie(l.literal())))));
            }
        }
        Some((_, AnnotationValue::IRI(i))) => {
            values.extend(texts(i).map(|text| Some(AnnotationValue::Literal(text))));
        }
        _ => {}
    }
    let plain = [0, 1].map(|typed| annotations.iter().map(|a| plain(a, typed)).collect::<BTreeSet<_>>());
    let mut lesser = Vec::new();
    for (value, annotations) in values.iter().flat_map(|value| plain.iter().map(move |anns| (value.clone(), anns))) {
        let mut clause = AnnotatedComponent { component: axiom.component.clone(), ann: annotations.clone() };
        match (&mut clause.component, value) {
            (Component::AnnotationAssertion(aa), Some(value)) => aa.ann.av = value,
            (Component::OntologyAnnotation(oa), Some(value)) => {
                oa.0.av = value;
                oa.0.ann = std::mem::take(&mut clause.ann);
            }
            _ => {}
        }
        if clause != *axiom && !lesser.contains(&clause) {
            lesser.push(clause);
        }
    }
    lesser
}

/// Take the statements `whole` of an `owl-axioms:` line in the place of the clauses that say
/// less of them: `name: one` is no label of its own beside the label `"one"@en`, unless
/// `owl-axioms:` states that one too.
pub(super) fn replace_with_whole(ont: &mut SetOntology<RcStr>, whole: &[Axiom]) {
    let stated: HashSet<&Axiom> = whole.iter().collect();
    let mut logical: Option<HashMap<Axiom, Axiom>> = None;
    for clause in whole.iter().flat_map(lesser).filter(|clause| !stated.contains(clause)) {
        if ont.remove(&clause) || matches!(clause.component, Component::AnnotationAssertion(_)) {
            continue;
        }
        let logical = logical.get_or_insert_with(|| {
            let is_annotated = |axiom: &&Axiom| {
                !matches!(axiom.component, Component::AnnotationAssertion(_)) && !axiom.ann.is_empty()
            };
            ont.iter().filter(is_annotated).map(|axiom| (canonical(axiom.clone()), axiom.clone())).collect()
        });
        if let Some(clause) = logical.get(&canonical(clause)) {
            ont.remove(clause);
        }
    }
}
