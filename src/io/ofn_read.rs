//! Functional syntax, read a run of axioms at a time.
//!
//! A parse holds what it makes of its text until it has come to the end, and that is many
//! times what the axioms take: a document parsed whole needs three times the memory of the
//! ontology it states. The axioms of a document stand side by side, though, and none has a
//! say in how another is read. So the document is parsed in parts, each a document of its
//! own with the same prefixes: its head, with the ontology's IRIs, imports and annotations,
//! and then its axioms, so many at a time. What each states is taken in the order the
//! document states it, as from one parse.
//!
//! A document whose parts cannot be told for certain is parsed whole, and so is one with a
//! part that does not parse: what is wrong is then said of the whole document.

use std::borrow::Cow;

use anyhow::Result;
use horned_owl::curie::PrefixMapping;
use horned_owl::io::ParserConfiguration;
use horned_owl::model::{AnnotatedComponent, Build, Component, MutableOntology, Ontology, RcStr};

use super::prefix_names::StandIns;
use super::stated_order::{Annotations, InOrder, StatedOrder};
use crate::identity::Taken;
use crate::model::Onto;
use crate::strings;

type Axiom = AnnotatedComponent<RcStr>;

/// How much of a document a run of axioms is, in bytes.
const RUN: usize = 1 << 20;

/// [`RUN`], or more of a document whose declarations of prefixes, which each run is read
/// with again, are `prefixes` bytes.
fn run_beside(prefixes: usize) -> usize {
    RUN.max(8 * prefixes)
}

/// The ontology of a document, the order it states some of its axioms in, and the prefixes
/// it declares.
type Document = (Onto, StatedOrder, PrefixMapping);

/// The ontology the document `text` states and the prefixes it declares, those of
/// `prelude`, declarations of prefixes too, ahead of its own.
pub(super) fn read(prelude: &str, text: &str) -> Result<Document> {
    let Some((text, names)) = renamed(text) else { return read_named(prelude, text) };
    match read_named(prelude, &text) {
        Ok((ont, order, prefixes)) => Ok((ont, order, names.declared(&prefixes))),
        Err(e) => Err(anyhow::anyhow!(names.said(&e.to_string()))),
    }
}

/// [`read`], of a document whose prefixes have names the parser takes.
fn read_named(prelude: &str, text: &str) -> Result<Document> {
    let apart = strings::marked(text, &names_of_xsd(prelude, text));
    let read = |text: &str| match (text.len() > RUN).then(|| Parts::of(text.trim(), run_beside)).flatten() {
        Some(parts) => in_parts(prelude, &parts).map_or_else(|| whole(prelude, text), Ok),
        None => whole(prelude, text),
    };
    // What is wrong with a document is said of it as it stands.
    let (ont, order, prefixes) = match read(&apart) {
        Err(_) if matches!(apart, Cow::Owned(_)) => read(text)?,
        read => read?,
    };
    let order = order.with_annotations(&ont, || annotations_of(prelude, text));
    Ok((ont, order, prefixes))
}

/// The ontology of a document parsed at once.
fn whole(prelude: &str, text: &str) -> Result<Document> {
    let (read, prefixes): (InOrder, PrefixMapping) = parse(&Build::new(), &[prelude, text])?;
    let mut taken = Taken::default();
    read.0.into_iter().for_each(|ac| taken.take(ac));
    let (ont, order) = taken.stated.into_parts();
    Ok((ont, order, prefixes))
}

/// The names the document `text`, read with the declarations of `prelude`, has for the XSD
/// namespace, each with its colon.
fn names_of_xsd<'t>(prelude: &'t str, text: &'t str) -> Vec<&'t str> {
    let mut names: Vec<&str> = Vec::new();
    for declared in [prelude, text] {
        let mut scan = Scan { text: declared, at: 0 };
        while scan.word() == Some("Prefix") {
            let from = scan.at;
            if scan.prefix().is_none() {
                break;
            }
            let part = |marks: [char; 2]| declared[from..scan.at].split(marks).nth(1).map(str::trim);
            let Some((name, iri)) = part(['(', '=']).zip(part(['<', '>'])) else { break };
            names.retain(|known| *known != name);
            names.extend((iri == strings::XSD).then_some(name));
        }
    }
    names
}

/// The order the document `text` states annotations in.
fn annotations_of(prelude: &str, text: &str) -> Option<Annotations> {
    /// A parenthesis: where the word ahead of it begins, whether that is `Annotation`, and
    /// the annotations it holds.
    type Within<'t> = (usize, bool, Vec<&'t str>);
    let mut scan = Scan { text, at: 0 };
    while scan.word()? == "Prefix" {
        scan.prefix()?;
    }
    let prefixes = &text[..scan.at - "Ontology".len()];
    let mut open: Vec<Within> = Vec::new();
    let mut before = (scan.at, false);
    let mut lists = Vec::new();
    // The statements that hold them, and the lists there were when the last began.
    let (mut statements, mut before_it) = (Vec::new(), 0);
    while let Some(token) = scan.next() {
        match token {
            Token::Open => open.push((before.0, before.1, Vec::new())),
            Token::Close => {
                let (from, is_one, held) = open.pop()?;
                // The first parenthesis is the ontology's, whose annotations are its axioms.
                if held.len() > 1 && !open.is_empty() && held.iter().any(|a| a.matches("Annotation(").count() > 1) {
                    lists.push(held);
                }
                if open.len() == 1 {
                    statements.extend((lists.len() > before_it).then(|| &text[from..scan.at]));
                    before_it = lists.len();
                }
                if let (true, Some(around)) = (is_one, open.last_mut()) {
                    around.2.push(&text[from..scan.at]);
                }
            }
            Token::Word(word) => before = (scan.at - word.len(), word == "Annotation"),
            _ => before = (scan.at, false),
        }
    }
    // Without a choice of the ontology's annotations, which would put them after its axioms.
    let read = |axioms: &str| -> Option<InOrder> {
        let document = [prelude, prefixes, "Ontology(", axioms, ")"].concat();
        let read: (InOrder, PrefixMapping) =
            horned_owl::io::ofn::reader::read(&mut document.as_bytes(), ParserConfiguration::default()).ok()?;
        Some(read.0)
    };
    Annotations::of(
        &lists,
        |stated| read(&stated.map(|a| format!("Declaration({a} Class(<urn:a>))\n")).collect::<String>()),
        || read(&statements.join("\n")),
    )
}

/// Parse the document that `pieces` make up.
fn parse<O>(build: &Build<RcStr>, pieces: &[&str]) -> Result<(O, PrefixMapping)>
where
    O: MutableOntology<RcStr> + Ontology<RcStr> + Default,
{
    let mut config = ParserConfiguration::new(build);
    config.hold_ontology_annotations = Some(crate::owlapi_annotations::hold_marked);
    horned_owl::io::ofn::reader::read(&mut pieces.concat().as_bytes(), config)
        .map_err(|e| anyhow::anyhow!("Functional Syntax parse error: {e}"))
}

/// The ontology of a document parsed in `parts`, or `None` where one of them does not
/// parse.
fn in_parts(prelude: &str, parts: &Parts) -> Option<Document> {
    // One table of IRIs, so that an IRI many axioms name is held once.
    let build = Build::new();
    let mut taken = Taken::default();
    let (head, prefixes): (InOrder, PrefixMapping) =
        parse(&build, &[prelude, parts.prefixes, parts.opening, ")"]).ok()?;
    // The ontology takes its own annotations after its axioms.
    let (annotations, head): (Vec<Axiom>, Vec<Axiom>) =
        head.0.into_iter().partition(|ac| matches!(ac.component, Component::OntologyAnnotation(_)));
    head.into_iter().for_each(|ac| taken.take(ac));
    for run in &parts.runs {
        let (axioms, _): (InOrder, _) = parse(&build, &[prelude, parts.prefixes, "Ontology(", run, ")"]).ok()?;
        // The document of a run names no ontology.
        let axioms = axioms.0.into_iter().filter(|ac| !matches!(ac.component, Component::OntologyID(_)));
        axioms.for_each(|ac| taken.take(ac));
    }
    annotations.into_iter().for_each(|ac| taken.take(ac));
    let (ont, order) = taken.stated.into_parts();
    Some((ont, order, prefixes))
}

/// `text` with what stands for each name it declares a prefix by that the parser does not
/// take, or `None` where it takes them all.
fn renamed(text: &str) -> Option<(String, StandIns)> {
    let mut scan = Scan { text, at: 0 };
    let mut names = Vec::new();
    while scan.word() == Some("Prefix") && scan.next() == Some(Token::Open) {
        let Some(name) = scan.run().strip_suffix(':') else { break };
        // A word that begins with a digit is a number.
        if !name.starts_with(|c: char| c.is_ascii_digit()) {
            names.push(name);
        }
        scan.at += name.len() + 1;
        if !(scan.next() == Some(Token::Other) && scan.next() == Some(Token::Iri) && scan.next() == Some(Token::Close)) {
            break;
        }
    }
    let names = StandIns::of(text, names)?;
    let mut scan = Scan { text, at: 0 };
    let mut renamed = String::with_capacity(text.len());
    let mut copied = 0;
    loop {
        let word = scan.run();
        let from = scan.at;
        if from >= text.len() {
            break;
        }
        match names.of_word(word) {
            Some((len, stand_in)) => {
                renamed.push_str(&text[copied..from]);
                renamed.push_str(stand_in);
                copied = from + len;
                scan.at += word.len();
            }
            None => drop(scan.next()),
        }
    }
    renamed.push_str(&text[copied..]);
    Some((renamed, names))
}

/// A document, taken apart.
#[derive(Debug, PartialEq)]
struct Parts<'t> {
    /// Its declarations of prefixes.
    prefixes: &'t str,
    /// `Ontology(` and what stands ahead of the first axiom.
    opening: &'t str,
    /// Its axioms, so many at a time.
    runs: Vec<&'t str>,
}

impl<'t> Parts<'t> {
    /// The parts of `text`, with runs of the length `run` gives for that of the prefixes, or
    /// as much longer as the axiom takes that passes it. `None` where the text is not made
    /// up as a document is, or where a parse could see other parts than are seen here.
    fn of(text: &'t str, run: fn(usize) -> usize) -> Option<Self> {
        let mut scan = Scan { text, at: 0 };
        loop {
            match scan.word()? {
                "Prefix" => scan.prefix()?,
                "Ontology" => break,
                _ => return None,
            }
        }
        let prefixes = scan.at - "Ontology".len();
        let run = run(prefixes);
        if scan.next()? != Token::Open {
            return None;
        }
        // The head: up to two IRIs, and then statements the ontology makes of itself.
        let mut names = 0;
        let mut runs = Vec::new();
        let mut opening = scan.at;
        let mut start = None;
        loop {
            match scan.next()? {
                Token::Close => break,
                Token::Iri if names < 2 && start.is_none() => names += 1,
                Token::Word(name) if names < 2 && start.is_none() && name.contains(':') => names += 1,
                Token::Word("Import" | "Annotation") => {
                    if start.is_some() {
                        return None;
                    }
                    names = 2;
                    scan.parentheses()?;
                    opening = scan.at;
                    continue;
                }
                Token::Word(_) => {
                    let from = *start.get_or_insert(opening);
                    scan.parentheses()?;
                    if scan.at - from >= run {
                        runs.push(&text[from..scan.at]);
                        start = Some(scan.at);
                    }
                    continue;
                }
                _ => return None,
            }
            opening = scan.at;
        }
        let end = scan.at - 1;
        if let Some(from) = start.filter(|from| *from < end) {
            runs.push(&text[from..end]);
        }
        scan.blank();
        (scan.at == text.len()).then(|| Parts {
            prefixes: &text[..prefixes],
            opening: &text[prefixes..opening],
            runs,
        })
    }
}

/// What a document is made of, as far as its parts go.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Token<'t> {
    Open,
    Close,
    Iri,
    /// A run of characters none of which ends a name.
    Word(&'t str),
    Other,
}

struct Scan<'t> {
    text: &'t str,
    at: usize,
}

impl<'t> Scan<'t> {
    /// Pass white space, and comments: a `#` where a token could begin, and the rest of its
    /// line.
    fn blank(&mut self) {
        let bytes = self.text.as_bytes();
        while let Some(byte) = bytes.get(self.at) {
            match byte {
                b' ' | b'\t' | b'\n' | b'\r' => self.at += 1,
                b'#' => {
                    let line = bytes[self.at..].iter().position(|b| matches!(b, b'\n' | b'\r'));
                    self.at = line.map_or(bytes.len(), |line| self.at + line);
                }
                _ => break,
            }
        }
    }

    /// The next token. `None` at the end of the text, and where a token does not end or
    /// could end in more than one place.
    fn next(&mut self) -> Option<Token<'t>> {
        self.blank();
        let bytes = self.text.as_bytes();
        let from = self.at;
        let first = *bytes.get(from)?;
        self.at += 1;
        Some(match first {
            b'(' => Token::Open,
            b')' => Token::Close,
            b'<' => {
                self.at += bytes[self.at..].iter().position(|b| *b == b'>')? + 1;
                Token::Iri
            }
            b'"' => {
                loop {
                    match bytes.get(self.at)? {
                        b'"' => break,
                        b'\\' if matches!(bytes.get(self.at + 1), Some(b'\\' | b'"')) => self.at += 2,
                        _ => self.at += 1,
                    }
                }
                self.at += 1;
                Token::Other
            }
            b'=' | b'>' | b'@' | b'^' => Token::Other,
            _ => {
                self.at = from;
                let word = self.run();
                // Within an abbreviated IRI a `#` is one of its characters. After any other
                // word it begins a comment.
                let abbreviated = |hash: usize| word[..hash].contains(':') && !word.starts_with("_:");
                if let Some(hash) = word.find('#').filter(|hash| !abbreviated(*hash)) {
                    self.at += hash;
                    return None;
                }
                self.at += word.len();
                Token::Word(word)
            }
        })
    }

    /// The characters from here on none of which ends a word, with any white space and
    /// comments ahead of them passed.
    fn run(&mut self) -> &'t str {
        self.blank();
        let bytes = self.text.as_bytes();
        let ends = |b: &u8| b"=\"()<>@^ \t\n\r".contains(b);
        let end = bytes[self.at..].iter().position(ends).map_or(bytes.len(), |end| self.at + end);
        &self.text[self.at..end]
    }

    fn word(&mut self) -> Option<&'t str> {
        match self.next()? {
            Token::Word(word) => Some(word),
            _ => None,
        }
    }

    /// Pass what a declaration of a prefix has after its keyword. A `#` after the colon of
    /// the name begins a comment there, and no name of a prefix has one.
    fn prefix(&mut self) -> Option<()> {
        let opens = self.next()? == Token::Open;
        let name = self.word()?;
        let named = name.ends_with(':') && !name.contains('#');
        (opens && named && self.next()? == Token::Other && self.next()? == Token::Iri && self.next()? == Token::Close)
            .then_some(())
    }

    /// Pass a parenthesis and what it holds, to the end of the one that closes it.
    fn parentheses(&mut self) -> Option<()> {
        if self.next()? != Token::Open {
            return None;
        }
        let mut open = 1usize;
        while open > 0 {
            match self.next()? {
                Token::Open => open += 1,
                Token::Close => open -= 1,
                _ => {}
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The axioms of the ontology, in an order, the order of its twins, and the prefixes.
    fn listed((ont, twins, prefixes): Document) -> (Vec<String>, StatedOrder, Vec<(String, String)>) {
        let mut axioms: Vec<String> = ont.iter().map(|ac| format!("{ac:?}")).collect();
        axioms.sort();
        (axioms, twins, prefixes.mappings().map(|(name, ns)| (name.clone(), ns.clone())).collect())
    }

    fn whole(text: &str) -> Result<Document> {
        super::whole("", text)
    }

    /// Every document of the fixtures, read an axiom at a time, states what it states read
    /// at once, and none that parses goes unread in parts.
    #[test]
    fn a_document_read_in_parts_states_what_it_states_read_at_once() {
        fn documents(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                match path.is_dir() {
                    true => documents(&path, out),
                    false if path.extension().is_some_and(|e| e == "ofn") => out.push(path),
                    false => {}
                }
            }
        }
        let mut paths = Vec::new();
        documents(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"), &mut paths);
        let mut compared = 0;
        for path in paths {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let text = &*strings::marked(text.trim(), &names_of_xsd("", &text));
            let Ok(at_once) = whole(text) else { continue };
            let parts = Parts::of(text, |_| 1).unwrap_or_else(|| panic!("{}: no parts", path.display()));
            let read = in_parts("", &parts).unwrap_or_else(|| panic!("{}: a part does not parse", path.display()));
            assert!(listed(read) == listed(at_once), "{}", path.display());
            compared += 1;
        }
        assert!(compared > 100, "{compared} documents compared");
    }

    /// The runs of a document of `axioms`, an axiom to each.
    fn runs(axioms: &str) -> Option<Vec<String>> {
        let text = format!("Prefix(ex:=<http://example.org/>)\nOntology(<http://example.org/o>\n{axioms}\n)");
        let runs = Parts::of(&text, |_| 1)?.runs;
        Some(runs.into_iter().map(|run| run.trim().to_string()).collect())
    }

    /// A parenthesis within a string, an IRI or a comment closes nothing, and a `#` is a
    /// character of the IRI it stands in.
    #[test]
    fn an_axiom_ends_where_its_parentheses_do() {
        assert!(runs("").unwrap().is_empty());
        let axioms = [
            r##"AnnotationAssertion(ex:p ex:A "a ) # ( \" ) \\")"##,
            r##"AnnotationAssertion(ex:p ex:A "\\" )"##,
            "SubClassOf(ex:A <http://example.org/B)#(>)",
            "# a comment ) of ( them\nSubClassOf(ex:A ex:B)",
            "SubClassOf(ex:A#B ex:C)",
            "SubClassOf( # of a class )\nex:A ex:C )",
        ];
        for axiom in axioms {
            assert_eq!(runs(axiom).unwrap(), [axiom, ""], "{axiom}");
        }
        let all = runs(&axioms.join("\n")).unwrap();
        assert_eq!(all[..axioms.len()], axioms);
        // An abbreviated IRI ends at a parenthesis, and that one is closed by the axiom's.
        assert_eq!(runs("SubClassOf(ex:A#( ex:B)"), None);
    }

    /// Where a comment follows a word at once the parser may see it begin or not, so the
    /// document has no parts here.
    #[test]
    fn a_document_that_could_be_taken_apart_two_ways_is_not() {
        for text in [
            "Ontology(SubClassOf#(\n(<A> <B>))",
            "Ontology(ClassAssertion(<A> _:x#)\n))",
            "Prefix(ex:#(\n=<http://example.org/>)Ontology()",
            "Ontology(<http://example.org/o> SubClassOf(<A> <B>) Import(<http://example.org/i>))",
            "Ontology(<http://example.org/o> SubClassOf(<A> <B>) Annotation(<p> \"v\"))",
            "Ontology(<http://example.org/o> \"unended)",
            "Ontology(<http://example.org/o>) and more",
        ] {
            assert_eq!(Parts::of(text, |_| 1), None, "{text}");
        }
    }

    /// Two axioms that differ only in typing a string are one, the first, though they stand
    /// in different runs; the ontology's annotations are those one parse holds.
    #[test]
    fn one_axiom_is_taken_of_those_that_type_a_string_otherwise() {
        let label = |value: &str| format!("AnnotationAssertion(rdfs:label <http://example.org/A> {value})\n");
        let (plain, typed) = (label("\"x\""), label("\"x\"^^xsd:string"));
        for axioms in [[&plain, &typed, &plain], [&typed, &plain, &typed]] {
            let text = format!(
                "Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
                 Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://example.org/o>\n\
                 Annotation(rdfs:comment \"c\")\nAnnotation(rdfs:comment \"c\"^^xsd:string)\n{}{}{})",
                axioms[0], axioms[1], axioms[2]
            );
            let parts = Parts::of(&text, |_| 1).unwrap();
            assert_eq!(parts.runs.iter().filter(|run| run.contains("rdfs:label")).count(), 3);
            let read = listed(in_parts("", &parts).unwrap());
            assert_eq!(read, listed(whole(&text).unwrap()));
        }
    }
}
