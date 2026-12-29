//! Prefixes by names the parsers do not take.
//!
//! In functional and in Manchester syntax a prefix may have any name that is a word there,
//! as `_n:` and `a+b:`, and the parsers of both take the names SPARQL has. A document that
//! declares another is parsed with a name of theirs in its place, wherever it has that one
//! as the name of a prefix.

use horned_owl::curie::PrefixMapping;

/// The names of a document that the parsers do not take, each with what stands for it.
pub(super) struct StandIns(Vec<(String, String)>);

impl StandIns {
    /// Those among the names that the document `text` declares, or `None` where the parsers
    /// take them all. `_` is none of them: it is no prefix of anything, since `_:` begins
    /// the name of an anonymous individual.
    ///
    /// A stand-in is as long as the name, so that what a message points at in the text is
    /// where the document has it, and of a character the document has not.
    pub(super) fn of<'n>(text: &str, declared: impl IntoIterator<Item = &'n str>) -> Option<StandIns> {
        // A plane that no character is assigned in.
        let mut unused = ('\u{D0000}'..='\u{DFFFD}').filter(|c| !text.contains(*c));
        let mut names: Vec<(String, String)> = Vec::new();
        for name in declared {
            if name != "_" && !is_taken(name) && !names.iter().any(|(known, _)| known == name) {
                names.push((name.to_string(), unused.next()?.to_string().repeat(name.chars().count())));
            }
        }
        (!names.is_empty()).then_some(StandIns(names))
    }

    /// The length of the name that `word`, an abbreviated IRI or the name of a prefix with
    /// its colon, begins with, and what stands for it. An abbreviated IRI has the name up to
    /// its first colon.
    pub(super) fn of_word(&self, word: &str) -> Option<(usize, &str)> {
        let stand_in = |name: &str| self.0.iter().find(|(known, _)| known == name);
        let (name, stand_in) = word
            .strip_suffix(':')
            .and_then(stand_in)
            .or_else(|| word.split_once(':').and_then(|(name, _)| stand_in(name)))?;
        Some((name.len(), stand_in))
    }

    /// `prefixes` by the names the document declares.
    pub(super) fn declared(&self, prefixes: &PrefixMapping) -> PrefixMapping {
        let mut declared = PrefixMapping::default();
        for (name, iri) in prefixes.mappings() {
            let of = self.0.iter().find(|(_, stand_in)| stand_in == name);
            declared.add_prefix(of.map_or(name, |(name, _)| name), iri).expect("a name of the document but `_`");
        }
        declared
    }

    /// `message` with the document's names in it.
    pub(super) fn said(&self, message: &str) -> String {
        self.0.iter().fold(message.to_string(), |message, (name, stand_in)| message.replace(stand_in, name))
    }
}

/// Whether the parsers take `name` for that of a prefix.
fn is_taken(name: &str) -> bool {
    use horned_owl::io::ofn::reader::lexer::{OwlFunctionalLexer, Rule};
    let word = format!("{name}:");
    let read = OwlFunctionalLexer::lex(Rule::PrefixName, &word);
    read.is_ok_and(|mut read| read.next().is_some_and(|name| name.as_str() == word))
}
