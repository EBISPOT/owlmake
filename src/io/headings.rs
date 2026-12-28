//! The headings of a functional-syntax document.
//!
//! The comment above an entity's axioms names it by a prefix where one applies. An
//! entity whose IRI is all that a prefix stands for, and has no local name of its own, as
//! `http://example.org/`, is `ex:` there, though no axiom can name it so: `ex:` is no name
//! in the syntax, and the axioms have the IRI in full.

use std::collections::HashMap;

use horned_owl::curie::PrefixMapping;
use horned_owl::model::NamedOWLEntityKind;

use super::entities;
use crate::model::Onto;

/// The prefix of each IRI with no local name that is all a prefix of `prefixes` stands
/// for, among those `ont` declares and those of `declared`.
pub(crate) fn bare(
    ont: &Onto,
    declared: &[(NamedOWLEntityKind, String)],
    prefixes: &PrefixMapping,
) -> HashMap<String, String> {
    // Of two prefixes for one namespace the last answers for it.
    let namespaces: HashMap<&str, &str> = prefixes.mappings().map(|(name, ns)| (ns.as_str(), name.as_str())).collect();
    let stated = ont.iter().filter_map(|ac| entities::declaration(&ac.component).map(|(_, iri)| iri));
    stated
        .chain(declared.iter().map(|(_, iri)| iri.as_str()))
        .filter(|iri| crate::owlapi_hash::iri_split(iri).1.is_empty())
        .filter_map(|iri| Some((iri.to_string(), namespaces.get(iri)?.to_string())))
        .collect()
}

/// `document` with the headings of the entities of `bare` naming them by their prefixes.
pub(crate) fn shorten(document: &str, bare: &HashMap<String, String>) -> String {
    let bytes = document.as_bytes();
    let end = |from: usize, of: u8| bytes[from..].iter().position(|b| *b == of).map_or(bytes.len(), |at| from + at);
    let mut out = String::with_capacity(document.len());
    let (mut written, mut at) = (0, 0);
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                at += 1;
                while at < bytes.len() && bytes[at] != b'"' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at += 1;
            }
            b'<' => at = end(at, b'>'),
            b'#' => {
                let line = end(at, b'\n');
                if let Some(heading) = shortened(&document[at..line], bare) {
                    out.push_str(&document[written..at]);
                    out.push_str(&heading);
                    written = line;
                }
                at = line;
            }
            _ => at += 1,
        }
    }
    out.push_str(&document[written..]);
    out
}

/// The comment `line` with the entity it is the heading of named by its prefix, if it is
/// one of `bare`. An entity with no label is named again in place of it.
fn shortened(line: &str, bare: &HashMap<String, String>) -> Option<String> {
    let (kind, rest) = line.split_once(": <")?;
    let (iri, label) = rest.split_once("> (")?;
    let prefix = bare.get(iri)?;
    Some(match label.strip_suffix(">)").and_then(|label| label.strip_prefix('<')) {
        Some(again) if again == iri => format!("{kind}: {prefix}: ({prefix}:)"),
        _ => format!("{kind}: {prefix}: ({label}"),
    })
}
