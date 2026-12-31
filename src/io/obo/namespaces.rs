//! The `idspace:` lines an OBO document has for the short ids of its own terms.
//!
//! A reader takes `EFO:0000094` for `http://purl.obolibrary.org/obo/EFO_0000094`, and a name
//! with no prefix for one of the document's own id space. A term of another address has a
//! short id where the header says which namespace its prefix is:
//!
//! ```text
//! idspace: EFO http://www.ebi.ac.uk/efo/EFO_
//! id: EFO:0000094
//! ```
//!
//! The header says so of a namespace the ontology has terms in, or names a term of by its
//! number, and of no other: a page an annotation names,
//! `http://en.wikipedia.org/wiki/Renal_vein`, is an address and not the term `Renal:vein`. A
//! prefix has one meaning. The one it has under the OBO base stays in a
//! document with an id of it, a prefix the source declares is the source's, and of two
//! namespaces that would have the same one the ontology names oftener has it. An address
//! without a short id stands in full.
//!
//! So does each address a line of the header names, a subset's among them, in a document whose
//! header has more kinds of lines than a reader is sure to take in their order
//! ([`KINDS_READ_IN_ORDER`]).

use std::cell::Cell;
use std::collections::BTreeMap;

use horned_owl::model::{
    Annotation, AnnotationProperty, AnnotationValue, Class, NamedIndividual, ObjectProperty, OntologyAnnotation,
    RcStr, SubAnnotationPropertyOf, IRI,
};
use horned_owl::visitor::immutable::{Visit, Walk};
use rustc_hash::{FxHashMap, FxHashSet};

use super::{canonical_prefixed_id, reads_as, url_encode_local, Ctx, OBO_BASE, OIO, VOCABULARIES};
use crate::model::Model;

/// The prefixes with a meaning of their own to a reader of the document, or of what is made
/// from it, beside those of the [`VOCABULARIES`].
const TAKEN: &[&str] = &["xml", "xmlns", "http", "https", "ftp", "urn", "obo", "_"];

/// How many tags a header may have for every reader to know the prefixes ahead of the other
/// lines. One that keeps the header by tag, in a hash table of sixteen places, comes to
/// `idspace:` first; the thirteenth tag doubles the table, and `subsetdef:`, `synonymtypedef:`
/// and `property_value:` are then ahead of it. An id in one of those is taken for one under the
/// OBO base, there and in the terms that name it again.
pub(super) const KINDS_READ_IN_ORDER: usize = 12;

/// The namespaces known by another prefix than their last part.
const KNOWN: &[(&str, &str)] = &[("http://www.w3.org/2004/02/skos/core#", "skos")];

/// An address as a prefix, the namespace it stands for and the rest.
struct Parts<'a> {
    prefix: &'a str,
    namespace: &'a str,
    local: &'a str,
}

impl<'a> Parts<'a> {
    /// The parts of an address with a name behind a `#`, or a number behind a `_`:
    /// `…/obo/uberon/core#uberon_slim` is `core` and `uberon_slim`, and `…/efo/EFO_0000094` is
    /// `EFO` and `0000094`.
    fn of_an_id(iri: &'a str) -> Option<Parts<'a>> {
        let id = &iri[iri.rfind('/')? + 1..];
        let (prefix, local) = match id.split_once("#_").or_else(|| id.split_once('#')) {
            Some(parts) => parts,
            None => canonical_prefixed_id(id)?,
        };
        Parts::with(iri, prefix, local)
    }

    /// The parts of an address with a name behind its last `/`: `…/obo/chebi/3_STAR` is `chebi`
    /// and `3_STAR`.
    fn of_a_name(iri: &'a str) -> Option<Parts<'a>> {
        let (folder, name) = iri.rsplit_once('/')?;
        let (above, folder) = folder.rsplit_once('/')?;
        Parts::with(iri, folder, name).filter(|_| !above.ends_with('/'))
    }

    /// `None` where a part is one a reader would refuse or read as another.
    fn with(iri: &'a str, prefix: &'a str, local: &'a str) -> Option<Parts<'a>> {
        let namespace = &iri[..iri.len() - local.len()];
        let known = KNOWN.iter().find(|(of, _)| *of == namespace).map(|(_, prefix)| *prefix);
        let prefix = known.unwrap_or_else(|| prefix.strip_suffix(".owl").unwrap_or(prefix));
        let is_name = prefix.starts_with(|c: char| c.is_ascii_alphabetic())
            && prefix.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
        let is_id = !local.is_empty() && url_encode_local(local) == local;
        let one_word = !namespace.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\\' | '{' | '}' | '!'));
        let is_taken = TAKEN.contains(&prefix) || VOCABULARIES.iter().any(|(of, ns)| *of == prefix || *ns == namespace);
        (is_name && is_id && one_word && !is_taken).then_some(Parts { prefix, namespace, local })
    }

    /// Whether the address alone says that it is a term's, by capitals and a number:
    /// `…/mbao/MBA_378`.
    fn has_the_form_of_a_term(&self) -> bool {
        self.prefix.len() > 1
            && self.prefix.bytes().all(|b| b.is_ascii_uppercase())
            && self.namespace.ends_with('_')
            && self.local.bytes().all(|b| b.is_ascii_digit())
    }
}

/// Whether what is behind a `_` is the number of a term, such as `0000094` or `C1234`, and not
/// a word or the name of a file.
fn is_number(local: &str) -> bool {
    local.bytes().all(|b| b.is_ascii_alphanumeric()) && local.bytes().any(|b| b.is_ascii_digit())
}

/// How the ontology uses an address.
#[derive(Default, Clone, Copy)]
struct Use {
    times: usize,
    is_term: bool,
    /// It is a subset or a synonym type, which has a name where a term has a number.
    is_kind: bool,
    /// A line of the header names it.
    is_in_header: bool,
}

#[derive(Default)]
struct Uses {
    of: FxHashMap<IRI<RcStr>, Use>,
}

impl Uses {
    fn note(&mut self, iri: &IRI<RcStr>, how: impl FnOnce(&mut Use)) {
        match self.of.get_mut(iri) {
            Some(of_it) => how(of_it),
            None => how(self.of.entry(iri.clone()).or_default()),
        }
    }
}

impl Visit<RcStr> for Uses {
    fn visit_iri(&mut self, iri: &IRI<RcStr>) {
        self.note(iri, |of_it| of_it.times += 1);
    }
    fn visit_class(&mut self, class: &Class<RcStr>) {
        self.note(&class.0, |of_it| of_it.is_term = true);
    }
    fn visit_object_property(&mut self, property: &ObjectProperty<RcStr>) {
        self.note(&property.0, |of_it| of_it.is_term = true);
    }
    fn visit_annotation_property(&mut self, property: &AnnotationProperty<RcStr>) {
        self.note(&property.0, |of_it| of_it.is_term = true);
    }
    fn visit_named_individual(&mut self, individual: &NamedIndividual<RcStr>) {
        self.note(&individual.0, |of_it| of_it.is_term = true);
    }
    fn visit_annotation(&mut self, annotation: &Annotation<RcStr>) {
        if let (Some("inSubset" | "hasSynonymType"), AnnotationValue::IRI(kind)) =
            (annotation.ap.0.strip_prefix(OIO), &annotation.av)
        {
            self.note(kind, |of_it| of_it.is_kind = true);
        }
    }
    fn visit_sub_annotation_property_of(&mut self, below: &SubAnnotationPropertyOf<RcStr>) {
        if let Some("SubsetProperty" | "SynonymTypeProperty") = below.sup.0.strip_prefix(OIO) {
            self.note(&below.sub.0, |of_it| (of_it.is_kind, of_it.is_in_header) = (true, true));
        }
    }
    fn visit_ontology_annotation(&mut self, OntologyAnnotation(annotation): &OntologyAnnotation<RcStr>) {
        self.note(&annotation.ap.0, |of_it| of_it.is_in_header = true);
        if let AnnotationValue::IRI(value) = &annotation.av {
            self.note(value, |of_it| of_it.is_in_header = true);
        }
    }
}

/// The `idspace:` lines the document has beside the ones for the prefixes of its source.
#[derive(Default)]
pub(super) struct Namespaces {
    /// The namespace of each prefix.
    of_prefix: BTreeMap<String, String>,
    /// The prefix of each namespace.
    prefix_of: FxHashMap<String, String>,
    /// The prefixes the source has a line for, which the document has whether or not an id
    /// uses them.
    kept: Vec<String>,
    /// The addresses lines of the header name, and whether they stand in full.
    in_header: FxHashSet<String>,
    header_in_full: Cell<bool>,
}

impl Namespaces {
    /// The lines of an OBO source for namespaces under the OBO base, which
    /// [`Ctx::idspaces`] has not.
    pub(super) fn of_the_source(model: &Model) -> Namespaces {
        let mut namespaces = Namespaces::default();
        let under_the_base = |(_, namespace): &&(String, String)| model.obo_source && namespace.starts_with(OBO_BASE);
        let mut lines: Vec<&(String, String)> = model.explicit_prefixes.iter().filter(under_the_base).collect();
        lines.sort();
        for (prefix, namespace) in lines {
            namespaces.kept.push(prefix.clone());
            namespaces.declare(prefix, namespace);
        }
        namespaces
    }

    /// Declare a prefix for each other namespace that the ontology has terms in and whose
    /// short ids name something else without it. [`DOCUMENT`](super::DOCUMENT) says what the
    /// header has so far.
    pub(super) fn declare_those_of(&mut self, ctx: &Ctx, model: &Model) {
        let mut uses = Walk::new(Uses::default());
        for axiom in model.ont.iter() {
            uses.annotated_component(axiom);
        }
        // Each prefix's namespaces, how often the ontology names an address of each, and
        // whether one is a term's.
        let mut wanted: BTreeMap<&str, BTreeMap<&str, (usize, bool)>> = BTreeMap::new();
        let uses = uses.into_visit().of;
        // An id that is only asked for uses none of the prefixes.
        let used = ctx.used.take();
        for (iri, of_it) in &uses {
            let by_name = of_it.is_kind && !iri.contains('#');
            let parts = if by_name { Parts::of_a_name(iri) } else { Parts::of_an_id(iri) };
            let Some(parts) = parts else { continue };
            let is_id = iri.contains('#') || is_number(parts.local);
            let is_term = of_it.is_kind || of_it.is_term && is_id || parts.has_the_form_of_a_term();
            let is_ours = parts.namespace.strip_prefix(OBO_BASE).and_then(|rest| rest.strip_suffix('_')) == Some(parts.prefix);
            if !is_ours && reads_as(&ctx.short_id(iri), iri) {
                continue;
            }
            let (times, has_term) = wanted.entry(parts.prefix).or_default().entry(parts.namespace).or_default();
            *times += of_it.times;
            *has_term |= is_term;
        }
        ctx.used.replace(used);
        self.in_header = uses.iter().filter(|(_, of_it)| of_it.is_in_header).map(|(iri, _)| iri.to_string()).collect();
        for (prefix, namespaces) in wanted {
            let of_the_base = format!("{OBO_BASE}{prefix}_");
            let is_taken = self.of_prefix.contains_key(prefix)
                || ctx.idspaces.iter().any(|(declared, _)| declared == prefix)
                || namespaces.contains_key(of_the_base.as_str());
            let of_terms = namespaces.into_iter().filter(|(_, (_, has_term))| *has_term && !is_taken);
            // The first by address of those named equally often.
            if let Some((namespace, _)) = of_terms.rev().max_by_key(|(_, (times, _))| *times) {
                if !self.prefix_of.contains_key(namespace) {
                    self.declare(prefix, namespace);
                }
            }
        }
    }

    fn declare(&mut self, prefix: &str, namespace: &str) {
        self.of_prefix.insert(prefix.to_string(), namespace.to_string());
        self.prefix_of.entry(namespace.to_string()).or_insert_with(|| prefix.to_string());
    }

    /// Each prefix and its namespace.
    pub(super) fn lines(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.of_prefix.iter().map(|(prefix, namespace)| (prefix.clone(), namespace.clone()))
    }

    /// The prefixes the document has for ids of its own, and only where one uses them.
    pub(super) fn of_terms(&self) -> impl Iterator<Item = &str> + '_ {
        self.of_prefix.keys().filter(|prefix| !self.kept.contains(prefix)).map(String::as_str)
    }

    /// Have the addresses in the header stand in full, here and in the frames. `false` where
    /// they do, or none has a prefix of these.
    pub(super) fn write_header_in_full(&self) -> bool {
        !self.header_in_full.get() && self.in_header.iter().any(|iri| self.id(iri).is_some()) && {
            self.header_in_full.set(true);
            true
        }
    }

    /// The prefix of `id` where it is one of these.
    pub(super) fn prefix_in<'a>(&self, id: &'a str) -> Option<&'a str> {
        let (prefix, _) = id.split_once(':').filter(|_| !self.of_prefix.is_empty())?;
        self.of_prefix.contains_key(prefix).then_some(prefix)
    }

    /// The short id of an address in one of these.
    pub(super) fn id(&self, iri: &str) -> Option<String> {
        if self.prefix_of.is_empty() || self.header_in_full.get() && self.in_header.contains(iri) {
            return None;
        }
        let id = |parts: Parts| Some(format!("{}:{}", self.prefix_of.get(parts.namespace)?, parts.local));
        Parts::of_an_id(iri).and_then(id).or_else(|| Parts::of_a_name(iri).and_then(id))
    }
}
