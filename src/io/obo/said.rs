//! What the lines of an OBO document say of the ontology it is written from.
//!
//! OBO has a line for much of what an ontology states, and none for the rest; and a line
//! may say a statement in part, as `name: one` says a label in English without its
//! language. The document states what is left in the `owl-axioms:` line of its header, a
//! statement that a line says in part once more and in full. The reader takes the one in
//! full ([`stated_in_full`]).
//!
//! What is left is told by the reader and by nothing else: [`left_by`] compares the ontology
//! with what the document's lines are read as. So there is no second account of what a line
//! says for the writer to go by.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationProperty, AnnotationSubject, AnnotationValue, ClassExpression as CE,
    Component, Literal, MutableOntology, OntologyAnnotation, RcStr, SubClassOf,
};
use horned_owl::ontology::set::SetOntology;
use rustc_hash::{FxHashMap, FxHashSet};

use super::{
    annotation_tag, obo_builtin_annotation_properties, subclassof_untranslatable, xref_id_desc,
    IAO_OBSOLESCENCE_REASON, IAO_TERM_REPLACED_BY, OIO, OWL_DEPRECATED, RDFS_LABEL, XSD_BOOLEAN,
};
use crate::identity::compared;
use crate::io::entities::{self, Kind};
use crate::model::Model;
use crate::strings;

pub(super) type Axiom = AnnotatedComponent<RcStr>;

/// What the lines of a document leave of the ontology.
pub(super) struct Left<'a> {
    /// The axioms no line says, or none in full.
    pub(super) unsaid: Vec<&'a Axiom>,
    /// Of those, the ones no line says in part either. One of them has a line that says
    /// something else where `made_up` is not empty.
    pub(super) unsaid_at_all: Vec<&'a Axiom>,
    /// The axioms the header has to state though a line says them: another says more of the
    /// same, and the reader would take them for that one said in part.
    pub(super) said_twice: Vec<&'a Axiom>,
    /// What the lines say and the ontology does not.
    pub(super) made_up: Vec<Axiom>,
    /// How many axioms have a text with a carriage return, which OBO has no way to write.
    pub(super) with_returns: usize,
}

/// Compare `model` with `lines`, what the reader makes of the document without its
/// `owl-axioms:`. `header` is what is to stand there already, and `address` gives the IRI the
/// reader takes a name of the document for.
pub(super) fn left_by<'a>(
    model: &'a Model,
    lines: SetOntology<RcStr>,
    header: &[&'a Axiom],
    address: &dyn Fn(&str) -> Option<String>,
) -> Left<'a> {
    // What an annotation of the ontology names is not declared by it.
    let axioms = lines.iter().chain(header.iter().copied()).filter(|ac| !matches!(ac.component, Component::OntologyAnnotation(_)));
    let named: BTreeSet<(Kind, String)> = entities::signature_of(true, axioms);
    let of_two_kinds = declared_as_two(model);
    let mut said: FxHashMap<Axiom, Option<&'a Axiom>> = FxHashMap::default();
    let mut frames_merged_into: HashSet<String> = HashSet::new();
    for ac in lines {
        if let Some(id) = alternative_id(&ac) {
            frames_merged_into.extend(address(id));
        }
        said.insert(in_form(ac), None);
    }

    let there: HashSet<*const Axiom> = header.iter().map(|ac| *ac as *const Axiom).collect();
    let mut unsaid: Vec<&Axiom> = Vec::new();
    let mut with_returns = 0;
    for ac in model.ont.iter().filter(|ac| !there.contains(&(*ac as *const Axiom))) {
        let is_said = match &ac.component {
            Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) => true,
            // The version of the format is that of the document written.
            Component::OntologyAnnotation(oa) if is_format_version(oa) => true,
            c => match entities::declaration(c) {
                // An entity that an axiom names is declared by it, unless the name is that of two
                // kinds of entity that OWL has under no one name.
                Some((kind, iri)) => {
                    entities::is_builtin(kind, iri)
                        || said.contains_key(ac)
                        || ac.ann.is_empty() && !of_two_kinds.contains(iri) && named.contains(&(kind, iri.to_string()))
                }
                None => {
                    let form = as_written(ac);
                    with_returns += usize::from(strings::has_return(ac));
                    match said.get_mut(&*form) {
                        Some(by) => {
                            *by = Some(ac);
                            true
                        }
                        None => said_in_parts(&form, &mut said, ac),
                    }
                }
            },
        };
        if !is_said {
            unsaid.push(ac);
        }
    }

    // The reader labels a property of the format's own that has no other label.
    let labels = |ac: &Axiom| label_of_the_format(ac).map(|(subject, _)| subject.to_string());
    let otherwise: HashSet<String> = unsaid.iter().filter_map(|ac| labels(ac)).collect();
    let mut said_twice: Vec<&Axiom> = Vec::new();
    said_twice.extend(said.iter().filter(|(ac, _)| labels(ac).is_some_and(|of| otherwise.contains(&of))).filter_map(|(_, by)| *by));

    let more = Fuller::of(header.iter().copied().chain(unsaid.iter().copied()));
    let mut made_up: Vec<Axiom> = Vec::new();
    let mut in_part: FxHashSet<usize> = FxHashSet::default();
    let default_namespace = default_namespace(said.keys());
    for (line, by) in &said {
        let mut fuller = more.saying(line, address).peekable();
        if fuller.peek().is_some() {
            said_twice.extend(by);
            in_part.extend(fuller);
        } else if by.is_none() && !is_the_readers(line, default_namespace.as_deref(), &frames_merged_into) {
            made_up.push(line.clone());
        }
    }
    made_up.sort();
    let unsaid_at_all = unsaid.iter().enumerate().filter(|(i, _)| !in_part.contains(&(header.len() + i))).map(|(_, ac)| *ac);
    let unsaid_at_all = unsaid_at_all.filter(|ac| entities::declaration(&ac.component).is_none()).collect();
    Left { unsaid, unsaid_at_all, said_twice, made_up, with_returns }
}

/// Leave out of `ont` what a line of the document says in part and its `owl-axioms:`, whose
/// axioms are `header`, states in full. `address` gives the IRI a name stands for.
pub(super) fn stated_in_full(ont: &mut SetOntology<RcStr>, header: &[Axiom], address: &dyn Fn(&str) -> Option<String>) {
    let more = Fuller::of(header.iter());
    let forms: FxHashSet<Cow<'_, Axiom>> = header.iter().map(compared).collect();
    let in_part: Vec<Axiom> = ont
        .iter()
        .filter(|ac| {
            let line = compared(ac);
            !forms.contains(&line) && more.saying(&line, address).next().is_some()
        })
        .cloned()
        .collect();
    for ac in in_part {
        ont.remove(&ac);
    }
}

/// The entities the ontology declares as two kinds that go together in no document.
fn declared_as_two(model: &Model) -> HashSet<String> {
    let mut first: FxHashMap<&str, Kind> = FxHashMap::default();
    let mut several: BTreeSet<(Kind, String)> = BTreeSet::new();
    for (kind, iri) in model.ont.iter().filter_map(|ac| entities::declaration(&ac.component)) {
        let known = *first.entry(iri).or_insert(kind);
        if known != kind {
            several.extend([(known, iri.to_string()), (kind, iri.to_string())]);
        }
    }
    entities::illegal_punnings(&several)
}

/// The form an axiom of the ontology is compared in with what a document says: OBO has one
/// kind of line break.
fn as_written(ac: &Axiom) -> Cow<'_, Axiom> {
    match strings::with_line_breaks(ac) {
        Cow::Borrowed(ac) => compared(ac),
        Cow::Owned(ac) => Cow::Owned(compared(&ac).into_owned()),
    }
}

/// The form `ac` is compared in.
fn in_form(ac: Axiom) -> Axiom {
    match compared(&ac) {
        Cow::Owned(form) => form,
        Cow::Borrowed(_) => ac,
    }
}

/// Whether the lines say a subclass axiom of an `and` by an axiom for each of its parts, as
/// they do: `X ⊑ A and B` is `X ⊑ A` and `X ⊑ B`.
fn said_in_parts<'a>(ac: &Axiom, said: &mut FxHashMap<Axiom, Option<&'a Axiom>>, by: &'a Axiom) -> bool {
    let Component::SubClassOf(SubClassOf { sub, sup: CE::ObjectIntersectionOf(parts) }) = &ac.component else {
        return false;
    };
    let of_part = |part: &CE<RcStr>| {
        let component = Component::SubClassOf(SubClassOf { sub: sub.clone(), sup: part.clone() });
        in_form(Axiom { component, ann: ac.ann.clone() })
    };
    let parts: Vec<Axiom> = parts.iter().map(of_part).collect();
    let all = parts.iter().all(|part| said.contains_key(part));
    for part in parts.iter().filter(|_| all) {
        said.insert(part.clone(), Some(by));
    }
    all
}

/// What an axiom is about, for finding the ones a line may say in part.
#[derive(PartialEq, Eq, Hash)]
enum About {
    /// An annotation of this subject, by this property.
    Annotated(AnnotationSubject<RcStr>, AnnotationProperty<RcStr>),
    /// An annotation of the ontology by this property.
    Ontology(AnnotationProperty<RcStr>),
    /// What this class is below.
    Below(CE<RcStr>),
    /// Any other statement, without its annotations.
    Stated(Component<RcStr>),
}

fn about(c: &Component<RcStr>) -> About {
    match c {
        Component::AnnotationAssertion(aa) => About::Annotated(aa.subject.clone(), aa.ann.ap.clone()),
        Component::OntologyAnnotation(oa) => About::Ontology(oa.0.ap.clone()),
        Component::SubClassOf(ax) => About::Below(ax.sub.clone()),
        c => About::Stated(c.clone()),
    }
}

/// Statements in full, by what they are about.
struct Fuller<'a> {
    by: FxHashMap<About, Vec<(usize, Cow<'a, Axiom>)>>,
}

impl<'a> Fuller<'a> {
    fn of(axioms: impl Iterator<Item = &'a Axiom>) -> Self {
        let mut by: FxHashMap<About, Vec<(usize, Cow<'a, Axiom>)>> = FxHashMap::default();
        for (i, ac) in axioms.enumerate() {
            if entities::declaration(&ac.component).is_none() {
                let form = as_written(ac);
                by.entry(about(&form.component)).or_default().push((i, form));
            }
        }
        Fuller { by }
    }

    /// The places of the axioms that `line` says in part.
    fn saying<'s>(
        &'s self,
        line: &'s Axiom,
        address: &'s dyn Fn(&str) -> Option<String>,
    ) -> impl Iterator<Item = usize> + 's {
        let of_the_same = if self.by.is_empty() { None } else { self.by.get(&about(&line.component)) };
        let full = of_the_same.into_iter().flatten();
        full.filter(move |(_, full)| says_in_part(line, full, address)).map(|(i, _)| *i)
    }
}

/// Whether `line` says what `full` does, less something a line has no place for: the
/// language of a text, whether it is a text or an address, its datatype where the line's
/// tag has none, annotations of annotations, and an annotation as a whole.
fn says_in_part(line: &Axiom, full: &Axiom, address: &dyn Fn(&str) -> Option<String>) -> bool {
    let values = |l: &Annotation<RcStr>, f: &Annotation<RcStr>| {
        same_value(&l.av, &f.av, annotation_tag(f.ap.0.as_ref()).is_some(), address)
            && annotations_in_part(&l.ann, &f.ann, address)
    };
    // `"A:1 \"described\""` is the cross-reference `A:1` and its description.
    if let (Component::AnnotationAssertion(l), Component::AnnotationAssertion(f)) = (&line.component, &full.component) {
        let whole = match &f.ann.av {
            AnnotationValue::Literal(whole) if f.ann.ap.0.strip_prefix(OIO) == Some("hasDbXref") => whole.literal().trim(),
            _ => "",
        };
        if let (id, Some(description)) = xref_id_desc(whole) {
            let text = |a: &Annotation<RcStr>, text: &str| matches!(&a.av, AnnotationValue::Literal(l) if l.literal().trim() == text.trim());
            let mut others = line.ann.clone();
            others.retain(|a| !(a.ap.0.as_ref() == RDFS_LABEL && text(a, description)));
            return text(&l.ann, id) && others.len() < line.ann.len() && annotations_in_part(&others, &full.ann, address);
        }
    }
    let stated = match (&line.component, &full.component) {
        (Component::AnnotationAssertion(l), Component::AnnotationAssertion(f)) => values(&l.ann, &f.ann),
        (Component::OntologyAnnotation(l), Component::OntologyAnnotation(f)) => values(&l.0, &f.0),
        (Component::SubClassOf(l), Component::SubClassOf(f)) => {
            l.sup == f.sup
                || matches!(&f.sup, CE::ObjectIntersectionOf(parts) if parts.contains(&l.sup))
                    && !subclassof_untranslatable(&f.sub, &f.sup)
        }
        (l, f) => l == f,
    };
    stated && annotations_in_part(&line.ann, &full.ann, address)
}

/// Whether each of `line` says in part another one of `full`.
fn annotations_in_part(
    line: &BTreeSet<Annotation<RcStr>>,
    full: &BTreeSet<Annotation<RcStr>>,
    address: &dyn Fn(&str) -> Option<String>,
) -> bool {
    if line.len() > full.len() {
        return false;
    }
    let mut taken = vec![false; full.len()];
    line.iter().all(|l| {
        let of = full.iter().enumerate().position(|(i, f)| {
            !taken[i]
                && l.ap == f.ap
                && same_value(&l.av, &f.av, true, address)
                && annotations_in_part(&l.ann, &f.ann, address)
        });
        of.map(|i| taken[i] = true).is_some()
    })
}

/// Whether a line that says `full` is read as `line`. `untyped` says that the line has no
/// place for a datatype: a `property_value:` has one, and says each it can.
fn same_value(
    line: &AnnotationValue<RcStr>,
    full: &AnnotationValue<RcStr>,
    untyped: bool,
    address: &dyn Fn(&str) -> Option<String>,
) -> bool {
    let is_boolean = |l: &Literal<RcStr>| matches!(l, Literal::Datatype { datatype_iri, .. } if datatype_iri.as_ref() == XSD_BOOLEAN);
    let names = |text: &str, iri: &str| text == iri || address(text).is_some_and(|named| named == iri);
    match (line, full) {
        (AnnotationValue::Literal(l), AnnotationValue::Literal(f)) => {
            let (text, whole) = (l.literal().trim(), f.literal().trim());
            let same = text == whole || is_boolean(f) && matches!((text, whole), ("true", "1") | ("false", "0"));
            same && (untyped || is_boolean(f) || !matches!(f, Literal::Datatype { .. }))
        }
        (AnnotationValue::Literal(l), AnnotationValue::IRI(f)) => names(l.literal(), f),
        (AnnotationValue::IRI(l), AnnotationValue::Literal(f)) => names(f.literal(), l),
        (AnnotationValue::IRI(l), AnnotationValue::IRI(f)) => l == f,
        // The node's label is another in each document.
        (AnnotationValue::Literal(l), AnnotationValue::AnonymousIndividual(_)) => l.literal().starts_with("_:"),
        _ => false,
    }
}

/// The property and the label of an `ac` that labels one of the format's own properties.
fn label_of_the_format(ac: &Axiom) -> Option<(&str, &str)> {
    let Component::AnnotationAssertion(aa) = &ac.component else { return None };
    let (AnnotationSubject::IRI(subject), AnnotationValue::Literal(label)) = (&aa.subject, &aa.ann.av) else { return None };
    let of_the_format = || obo_builtin_annotation_properties().iter().any(|(iri, _)| iri.as_str() == subject.as_ref());
    (aa.ann.ap.0.as_ref() == RDFS_LABEL && of_the_format()).then(|| (subject.as_ref(), label.literal().as_str()))
}

fn is_format_version(oa: &OntologyAnnotation<RcStr>) -> bool {
    oa.0.ap.0.strip_prefix(OIO) == Some("hasOBOFormatVersion")
}

fn alternative_id(ac: &Axiom) -> Option<&str> {
    match &ac.component {
        Component::AnnotationAssertion(aa) if aa.ann.ap.0.strip_prefix(OIO) == Some("hasAlternativeId") => match &aa.ann.av {
            AnnotationValue::Literal(l) => Some(l.literal()),
            _ => None,
        },
        _ => None,
    }
}

fn default_namespace<'a>(mut lines: impl Iterator<Item = &'a Axiom>) -> Option<String> {
    lines.find_map(|ac| match &ac.component {
        Component::OntologyAnnotation(oa) if oa.0.ap.0.strip_prefix(OIO) == Some("default-namespace") => match &oa.0.av {
            AnnotationValue::Literal(l) => Some(l.literal().clone()),
            _ => None,
        },
        _ => None,
    })
}

/// Whether the reader states `ac` of its own accord for a document: the id of each frame,
/// the header's namespace for each frame without one, the version of the format, the labels
/// of the format's own properties, and what an `alt_id:` says of the merged term.
fn is_the_readers(ac: &Axiom, default_namespace: Option<&str>, merged: &HashSet<String>) -> bool {
    match &ac.component {
        Component::OntologyAnnotation(oa) => is_format_version(oa),
        Component::AnnotationAssertion(aa) => {
            let AnnotationSubject::IRI(subject) = &aa.subject else { return false };
            let text = match &aa.ann.av {
                AnnotationValue::Literal(l) => Some(l.literal().as_str()),
                _ => None,
            };
            match aa.ann.ap.0.as_ref() {
                RDFS_LABEL => obo_builtin_annotation_properties()
                    .iter()
                    .any(|(iri, label)| iri.as_str() == subject.as_ref() && Some(*label) == text),
                OWL_DEPRECATED | IAO_TERM_REPLACED_BY | IAO_OBSOLESCENCE_REASON => merged.contains(subject.as_ref()),
                prop => match prop.strip_prefix(OIO) {
                    Some("id" | "shorthand" | "hasAlternativeId") => true,
                    Some("hasOBONamespace") => text.is_some() && text == default_namespace,
                    _ => false,
                },
            }
        }
        Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) => true,
        c => entities::declaration(c).is_some(),
    }
}
