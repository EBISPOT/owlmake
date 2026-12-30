//! Functional syntax as the OWL API 4.5.6 profile writes it
//! ([`crate::model::Model::owlapi_456`]): how a literal is spelled, and where it
//! sorts.
//!
//! An `xsd:string` literal is written with its datatype and a plain one without,
//! and the order of literals goes by their text first: `"1"^^xsd:integer` comes
//! before `"a"`. The two literals of one text, the plain one and the `xsd:string`
//! one, are equal: they sort alike, and of two axioms that differ in nothing else
//! the document has one.
//!
//! The writer orders literals by datatype, so it is given an ontology whose
//! literals are all of one: each is the text of [`stand_in`], which sorts as the
//! literal it stands for does here. [`Spelling::spell`] then writes the literals
//! of its document.

use std::collections::{HashMap, HashSet};

use horned_owl::io::ofn::writer::AsFunctional;
use horned_owl::model::{AnnotatedComponent, Build, Component, Literal, MutableOntology, RcStr};
use horned_owl::ontology::set::SetOntology;
use horned_owl::curie::PrefixMapping;
use horned_owl::visitor::mutable::{VisitMut, WalkMut};

use crate::io::owlrdf::iri_key;
use crate::model::Onto;

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const RDF_PLAIN_LITERAL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral";
/// The datatype of every stand-in: one no literal states, since a literal with a
/// language is written with the language.
const STAND_IN: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString";
/// What parts the fields of a stand-in: lower than any character of a text, so that
/// a text sorts before the ones it begins.
const FIELD: char = '\u{1}';
/// The datatype field of a stand-in whose text is stated both plain and as an
/// `xsd:string` among the assertions it is ordered with ([`compared_among`]).
const EITHER: &str = "?";

/// How the literals of a document are to be spelled.
pub(crate) struct Spelling {
    /// The datatypes of the ontology's literals, as the document writes them.
    datatypes: Vec<String>,
    /// Each line that holds a literal whose datatype field is [`EITHER`], as the
    /// writer writes it, with the line that says which each is.
    either: HashMap<String, String>,
}

/// The text of a plain literal or of an `xsd:string` one, and whether it is the
/// second.
fn string(l: &Literal<RcStr>) -> Option<(&str, bool)> {
    match l {
        Literal::Simple { literal } => Some((literal, false)),
        Literal::Datatype { literal, datatype_iri } if &**datatype_iri == XSD_STRING => Some((literal, true)),
        _ => None,
    }
}

/// The assertions an annotation is ordered among by its literals: those that state
/// the same property of the same subject. None for an axiom of another kind.
fn compared_among(c: &Component<RcStr>) -> Option<String> {
    match c {
        Component::AnnotationAssertion(a) => Some(format!("{:?}{FIELD}{}", a.subject, a.ann.ap.0)),
        Component::OntologyAnnotation(a) => Some(a.0.ap.0.to_string()),
        _ => None,
    }
}

/// Each literal of a walk, given to `0`, which may put another in its place.
struct Each<F: FnMut(&mut Literal<RcStr>)>(F);

impl<F: FnMut(&mut Literal<RcStr>)> VisitMut<RcStr> for Each<F> {
    fn visit_literal(&mut self, l: &mut Literal<RcStr>) {
        (self.0)(l)
    }
}

/// `document`, that of `ont`, without the section of the datatypes that nothing but the
/// ontology's own annotations names, which are none of its signature here. A section with
/// no frame is one empty line, before the first section after it that has frames.
pub(crate) fn without_header_datatypes(ont: &Onto, mut document: String) -> String {
    use crate::io::entities::{signature_of, Kind};
    let named = |in_header: bool| {
        let of = ont.iter().filter(|ac| matches!(ac.component, Component::OntologyAnnotation(_)) == in_header);
        signature_of(false, of).iter().any(|(kind, _)| *kind == Kind::Datatype)
    };
    if !named(true) || named(false) {
        return document;
    }
    let frames = |section: &str| document.rfind(&format!("\n\n############################\n#   {section}\n"));
    let line = frames("Classes").or_else(|| frames("Named Individuals")).or_else(|| document.rfind("\n\n"));
    if let Some(at) = line {
        document.remove(at);
    }
    document
}

/// The ontology `of` with a stand-in for every literal, and how to spell the document
/// written of it with `prefixes`.
pub(crate) fn stand_in(of: &Onto, prefixes: &PrefixMapping) -> (Onto, Spelling) {
    let build = Build::new();
    let mut held: HashMap<(String, String), (bool, bool)> = HashMap::new();
    for ac in of.iter() {
        let Some(compared) = compared_among(&ac.component) else { continue };
        let mut look = WalkMut::new(Each(|l| {
            if let Some((text, typed)) = string(l) {
                let ways = held.entry((compared.clone(), text.to_string())).or_default();
                if typed { ways.1 = true } else { ways.0 = true }
            }
        }));
        look.annotated_component(&mut ac.clone());
    }
    let both: HashSet<(String, String)> =
        held.into_iter().filter(|(_, ways)| *ways == (true, true)).map(|(text, _)| text).collect();

    let mut datatypes: Vec<String> = Vec::new();
    let mut numbered: HashMap<String, usize> = HashMap::new();
    let mut either = HashMap::new();
    let mut ont: Onto = SetOntology::new();
    // The plain one of two axioms that are the same but for a string's datatype
    // comes first, and is the one that stays.
    let mut components: Vec<&AnnotatedComponent<RcStr>> = of.iter().collect();
    if !both.is_empty() {
        components.sort();
    }
    for ac in components {
        let compared = compared_among(&ac.component).unwrap_or_default();
        let mut found = false;
        let mut stand_ins = |which: bool| {
            let mut made = ac.clone();
            let mut put = WalkMut::new(Each(|l: &mut Literal<RcStr>| {
                let is_both = !both.is_empty()
                    && string(l).is_some_and(|(text, _)| both.contains(&(compared.clone(), text.to_string())));
                found |= is_both;
                let (datatype, lang, stated) = match &*l {
                    Literal::Language { lang, .. } => (RDF_PLAIN_LITERAL, lang.as_str(), false),
                    Literal::Simple { .. } => (RDF_PLAIN_LITERAL, "", false),
                    Literal::Datatype { datatype_iri, .. } => (&**datatype_iri, "", true),
                };
                let number = match stated {
                    false => String::new(),
                    true => {
                        let next = datatypes.len();
                        let number = *numbered.entry(datatype.to_string()).or_insert(next);
                        if number == next {
                            datatypes.push(build.datatype(datatype).as_functional_with_prefixes(prefixes).to_string());
                        }
                        number.to_string()
                    }
                };
                let sorts_as = iri_key(if is_both { RDF_PLAIN_LITERAL } else { datatype });
                let number = if is_both && !which { EITHER } else { &number };
                let fields = [l.literal(), sorts_as.0, sorts_as.1, lang, number];
                *l = Literal::Datatype { literal: fields.join(FIELD.encode_utf8(&mut [0; 4])), datatype_iri: build.iri(STAND_IN) };
            }));
            put.annotated_component(&mut made);
            // The operands of a set are in the order of the literals they hold.
            if let Some(component) = crate::io::canonical_component(&made.component) {
                made.component = component;
            }
            made
        };
        let made = stand_ins(false);
        let saying_which = stand_ins(true);
        if found {
            let line = |ac: &AnnotatedComponent<RcStr>| ac.as_functional_with_prefixes(prefixes).to_string();
            either.entry(line(&made)).or_insert_with(|| line(&saying_which));
        }
        ont.insert(made);
    }
    (ont, Spelling { datatypes, either })
}

impl Spelling {
    /// `document`, written of the ontology of [`stand_in`], with each literal in the
    /// place of the one that stands for it.
    pub(crate) fn spell(&self, document: &str) -> String {
        let mut out = String::with_capacity(document.len());
        for line in document.split_inclusive('\n') {
            if !line.contains(FIELD) {
                out.push_str(line);
                continue;
            }
            let text = line.trim_end_matches('\n');
            self.spell_line(self.either.get(text).map_or(text, String::as_str), &mut out);
            out.push_str(&line[text.len()..]);
        }
        out
    }

    fn spell_line(&self, line: &str, out: &mut String) {
        let mut rest = line;
        while let Some(field) = rest.find(FIELD) {
            // The text of the literal, its quote before it, is written already.
            out.push_str(&rest[..field]);
            let close = rest[field..].find('"').map_or(rest.len(), |quote| field + quote);
            let mut fields = rest[field..close].split(FIELD).skip(3);
            let (lang, number) = (fields.next().unwrap_or(""), fields.next().unwrap_or(""));
            out.push('"');
            if !lang.is_empty() {
                out.push('@');
                out.push_str(lang);
            } else if let Some(datatype) = number.parse().ok().and_then(|n: usize| self.datatypes.get(n)) {
                out.push_str("^^");
                out.push_str(datatype);
            }
            // Past the datatype every stand-in has.
            let after = rest[close..].find([' ', ')']).map_or(rest.len(), |end| close + end);
            rest = &rest[after..];
        }
        out.push_str(rest);
    }
}
