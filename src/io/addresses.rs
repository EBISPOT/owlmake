//! Addresses with a character that a document's syntax has no place for in one.
//!
//! An ontology may name anything: `http://example.org/a b` is an address to it. A document
//! holds such a character percent-encoded, as `http://example.org/a%20b`, which is also what
//! an RDF/XML document with the character in an address is read as.

use std::borrow::Cow;
use std::collections::HashMap;

use horned_owl::model::{AnnotatedComponent, Build, MutableOntology, RcStr, IRI};
use horned_owl::visitor::{immutable, mutable};

use super::turtle::iri::Iri;
use super::Format;
use crate::emulation::Behaviour;
use crate::model::Onto;

/// `address` as a document in `format` holds it.
///
/// Turtle and Manchester syntax have none of the characters no IRI has. OWL/XML and N-Triples
/// take a whole IRI alone, which has brackets nowhere but in the host, and one `#`.
fn held(address: &str, format: Format) -> Cow<'_, str> {
    if address.starts_with("_:") {
        return address.into();
    }
    let in_whole = matches!(format, Format::OwlXml | Format::NTriples);
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/:._-~#?=&;,+!*'()$@".contains(&b) || (!in_whole && b"%[]".contains(&b));
    if address.bytes().all(plain) && !(in_whole && address.bytes().filter(|b| *b == b'#').count() > 1) {
        return address.into();
    }
    if in_whole {
        if let Ok(iri) = Iri::lenient(address) {
            return if iri.as_str() == address { address.into() } else { iri.as_str().to_string().into() };
        }
    }
    let foreign = |c: char| c <= ' ' || "<>\"{}|\\^`".contains(c);
    if !address.contains(foreign) {
        return address.into();
    }
    let encoded = |c: char| if foreign(c) { format!("%{:02X}", u32::from(c)) } else { c.to_string() };
    address.chars().map(encoded).collect::<String>().into()
}

/// The ontology of `ont` as a document in `format` holds it, with a message that names the
/// first address written otherwise than it is. `None` where the document holds each.
pub(super) fn in_a_document(ont: &Onto, format: Format) -> Option<(Onto, String)> {
    let is_one = matches!(format, Format::Turtle | Format::NTriples | Format::OwlXml | Format::Manchester);
    if !is_one || Behaviour::AddressesHoldAnyCharacter.is_reproduced() {
        return None;
    }
    struct Read {
        format: Format,
        written: HashMap<String, String>,
        first: Option<String>,
    }
    impl immutable::Visit<RcStr> for Read {
        fn visit_iri(&mut self, iri: &IRI<RcStr>) {
            let address: &str = iri.as_ref();
            if let Cow::Owned(written) = held(address, self.format) {
                self.first.get_or_insert_with(|| address.to_string());
                self.written.insert(address.to_string(), written);
            }
        }
    }
    struct Written(Build<RcStr>, HashMap<String, String>);
    impl mutable::VisitMut<RcStr> for Written {
        fn visit_iri(&mut self, iri: &mut IRI<RcStr>) {
            if let Some(written) = self.1.get(iri.as_ref() as &str) {
                *iri = self.0.iri(written.as_str());
            }
        }
    }

    let mut walk = immutable::Walk::new(Read { format, written: HashMap::new(), first: None });
    ont.iter().for_each(|ac| walk.annotated_component(ac));
    let Read { written, first, .. } = walk.into_visit();
    let first = first?;
    let others = match written.len() - 1 {
        0 => String::new(),
        n => format!(", and {n} other(s) likewise"),
    };
    let message = format!("{format} files cannot hold the address <{first}>; it is written as <{}>{others}", written[&first]);
    let mut walk = mutable::WalkMut::new(Written(Build::new_rc(), written));
    let mut as_written = ont.clone();
    for ac in ont.iter() {
        let mut named: AnnotatedComponent<RcStr> = ac.clone();
        walk.annotated_component(&mut named);
        if named != *ac {
            as_written.remove(ac);
            as_written.insert(named);
        }
    }
    Some((as_written, message))
}

/// The prefixes of a document in `format`, each for an address it holds.
pub(super) fn of_prefixes(prefixes: Vec<(String, String)>, format: Format) -> Vec<(String, String)> {
    if Behaviour::AddressesHoldAnyCharacter.is_reproduced() {
        return prefixes;
    }
    prefixes.into_iter().map(|(name, ns)| (name, held(&ns, format).into_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_no_iri_has_is_encoded_and_every_other_stays() {
        for format in [Format::Turtle, Format::Manchester, Format::OwlXml, Format::NTriples] {
            assert_eq!(held("http://z.org/a b\t{c}|\"d\"", format), "http://z.org/a%20b%09%7Bc%7D%7C%22d%22", "{format}");
            for same in ["http://z.org/a%20b?c=d&e#f", "http://z.org/é", "urn:swrl#x", "_:genid1", "mailto:a@b.org"] {
                assert_eq!(held(same, format), same, "{format}");
            }
        }
    }

    #[test]
    fn a_whole_iri_has_one_fragment_and_no_bracket_in_its_path() {
        assert_eq!(held("http://z.org/a[1]#b#c", Format::OwlXml), "http://z.org/a%5B1%5D#b%23c");
        assert_eq!(held("http://z.org/a[1]#b#c", Format::Turtle), "http://z.org/a[1]#b#c");
    }
}
