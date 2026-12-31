//! Reading the annotations of the things a document names.
//!
//! Most of what a large ontology states is annotations: a named thing, an annotation
//! property and a literal or an IRI, and the axiom nodes that annotate such statements.
//! What one is read as is told by its own statements, so the axioms are made of the
//! statements by number, and the translation of a document is given the rest of them. It is
//! given these too where anything else has a part in how they are read.

use std::collections::BTreeSet;

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationProperty, AnnotationSubject, AnnotationValue,
    Build, Literal, RcStr, IRI,
};
use horned_owl::vocab::{is_annotation_builtin, Vocab};
use rustc_hash::FxHashMap;

use super::order::Term;
use super::{Object, Read, Triples, OWL_ANNOTATED_PROPERTY, OWL_AXIOM_PARTS, OWL_IMPORTS, RDF_TYPE, XSD_STRING};

/// What a term is among the statements of a document, a bit for each.
#[derive(Clone, Copy, Default)]
struct Is(u16);

impl Is {
    const BLANK: u16 = 1;
    /// A node an ontology is named by, or one that imports or is imported.
    const ONTOLOGY: u16 = 1 << 1;
    const ANNOTATION_PROPERTY: u16 = 1 << 2;
    /// Typed as something that is neither an annotation property nor an axiom node.
    const TYPED: u16 = 1 << 3;
    /// A blank node that is the object of a statement.
    const OBJECT: u16 = 1 << 4;
    /// The subject of a statement that is no part of an axiom node, and no annotation with a
    /// literal or an IRI for its value.
    const SAYS_MORE: u16 = 1 << 5;
    /// A named thing with an annotation that an axiom node annotates in a way that is not
    /// read here.
    const LEFT: u16 = 1 << 6;
    /// Whether it annotates as the property of a statement about a node, where it was asked.
    const ANNOTATES: u16 = 1 << 7;
    const ANNOTATES_NOT: u16 = 1 << 8;

    fn has(self, bits: u16) -> bool {
        self.0 & bits != 0
    }

    fn add(&mut self, bits: u16) {
        self.0 |= bits;
    }
}

/// An axiom node: the parts of the statement it annotates.
#[derive(Default)]
struct Block {
    source: Option<Term>,
    property: Option<Term>,
    target: Option<Object>,
    typed: bool,
    /// Whether it has two of a part, or a part that is none.
    malformed: bool,
}

/// Where no block of a node is.
const NO_BLOCK: u32 = u32::MAX;

/// A statement by what it says: its subject, its property and its value, whichever way the
/// document spells that.
type Said = (Term, Term, Result<Term, u32>);

impl Read {
    /// Take the annotations of named things out of the statements, with the axiom nodes that
    /// annotate them, and return the axioms they are read as.
    pub(crate) fn take_annotations(&mut self, b: &Build<RcStr>) -> Vec<AnnotatedComponent<RcStr>> {
        let statements = &self.statements;
        let mut is: Vec<Is> =
            statements.names.iter().map(|name| Is(if name.starts_with("_:") { Is::BLANK } else { 0 })).collect();
        let (blocks, block_of) = self.blocks(&mut is);
        let annotates = |is: &[Is], p: Term| {
            is_annotation_builtin(statements.name(p)) && !self.ordinary.0.contains(statements.name(p))
                || is[p as usize].has(Is::ANNOTATION_PROPERTY)
                    && !is[p as usize].has(Is::TYPED | Is::BLANK)
                    && Vocab::lookup(statements.name(p)).is_none()
        };
        // Whether each property is one of an annotation, by its number. Few are asked about.
        let mut known: FxHashMap<Term, bool> = FxHashMap::default();
        let mut annotates = |is: &[Is], p: Term| *known.entry(p).or_insert_with(|| annotates(is, p));

        // The axiom nodes that annotate an annotation of a named thing and say no more than
        // that, by the annotation. Of each, whether the document spells the value of the
        // annotation as an `xsd:string`, and whether it does not.
        let mut read = vec![false; blocks.len()];
        let mut annotated: FxHashMap<Said, u8> = FxHashMap::default();
        let mut left = false;
        for ((node, block), read) in blocks.iter().zip(&mut read) {
            let node = is[*node as usize];
            let whole = !block.malformed && block.typed && !node.has(Is::TYPED | Is::OBJECT | Is::SAYS_MORE);
            let of_an_annotation = block.property.is_none_or(|p| annotates(&is, p));
            *read = whole && of_an_annotation && block.said().is_some_and(|(s, _, o)| statements.is_read_alone(&is, s, o));
            left |= !*read && (block.malformed || of_an_annotation);
        }
        if left {
            let source = statements.word(OWL_AXIOM_PARTS[0]);
            for (s, _, o) in statements.stated().filter(|(_, p, _)| *p == source) {
                let at = block_of[s as usize];
                if at != NO_BLOCK && !read[at as usize] {
                    let block = &blocks[at as usize].1;
                    if block.malformed || block.property.is_none_or(|p| annotates(&is, p)) {
                        o.node().into_iter().for_each(|of| is[of as usize].add(Is::LEFT));
                    }
                }
            }
        }
        for ((_, block), read) in blocks.iter().zip(&mut read).filter(|(_, read)| **read) {
            let Some((s, p, o)) = block.said() else { continue };
            *read = !is[s as usize].has(Is::LEFT);
            if *read {
                *annotated.entry((s, p, o.filed())).or_default() |= statements.spelt(o);
            }
        }

        let mut making = Making { b, statements, iris: vec![None; is.len()] };
        let mut axioms: Vec<AnnotatedComponent<RcStr>> = Vec::new();
        let mut taken = vec![false; statements.statements.len()];
        let mut of_a_block: Vec<usize> = Vec::new();
        for (at, (s, p, o)) in statements.stated().enumerate() {
            if is[s as usize].has(Is::BLANK | Is::LEFT) || !annotates(&is, p) || !statements.is_read_alone(&is, s, o) {
                continue;
            }
            if let Some(spelt) = annotated.get_mut(&(s, p, o.filed())) {
                *spelt |= statements.spelt(o);
                of_a_block.push(at);
            } else {
                taken[at] = true;
                axioms.push(making.axiom((s, p, o), BTreeSet::new()));
            }
        }
        // Which of its spellings an annotation has is told by all of them.
        let one_spelling = |said: &Said| annotated.get(said).is_some_and(|spelt| *spelt != TYPED | UNTYPED);
        for at in of_a_block {
            let (s, p, o) = statements.statements[at];
            taken[at] = one_spelling(&(s, p, o.filed()));
        }
        let mut annotations: Vec<BTreeSet<Annotation<RcStr>>> = Vec::new();
        annotations.resize_with(blocks.len(), BTreeSet::new);
        for ((_, block), read) in blocks.iter().zip(&mut read) {
            *read = *read && block.said().is_some_and(|(s, p, o)| one_spelling(&(s, p, o.filed())));
        }
        for (at, (s, p, o)) in statements.stated().enumerate() {
            let block = block_of[s as usize];
            if block != NO_BLOCK && read[block as usize] {
                taken[at] = true;
                if is[p as usize].has(Is::ANNOTATES) {
                    annotations[block as usize].insert(making.annotation(p, o));
                }
            }
        }
        for (((_, block), read), annotations) in blocks.iter().zip(&read).zip(annotations) {
            if let Some(said) = block.said().filter(|_| *read) {
                axioms.push(making.axiom(said, annotations));
            }
        }
        let is_read = |node: Term| block_of[node as usize] != NO_BLOCK && read[block_of[node as usize] as usize];
        self.order.axiom_nodes.retain(|node| !is_read(*node));
        self.keep(|at, _| !taken[at]);
        axioms
    }

    /// The document's axiom nodes that are blank, each with its node, and where that of each
    /// term is among them. Says in `is` what else the statements tell of each term.
    fn blocks(&self, is: &mut [Is]) -> (Vec<(Term, Block)>, Vec<u32>) {
        const OWL: &str = "http://www.w3.org/2002/07/owl#";
        let statements = &self.statements;
        let [rdf_type, imports, property, source, target] =
            [RDF_TYPE, OWL_IMPORTS, OWL_ANNOTATED_PROPERTY, OWL_AXIOM_PARTS[0], OWL_AXIOM_PARTS[1]]
                .map(|name| statements.word(name));
        let [axiom, annotation_property, ontology] =
            ["Axiom", "AnnotationProperty", "Ontology"].map(|name| statements.word(&format!("{OWL}{name}")));
        let mut blocks: Vec<(Term, Block)> = Vec::new();
        let mut block_of = vec![NO_BLOCK; is.len()];
        for (s, p, o) in statements.stated() {
            let is_blank = is[s as usize].has(Is::BLANK);
            let blank_object = o.node().filter(|o| is[*o as usize].has(Is::BLANK));
            if let Some(o) = blank_object {
                is[o as usize].add(Is::OBJECT);
            }
            let is_axiom = p == rdf_type && o.node() == Some(axiom);
            if p == rdf_type && !is_axiom {
                is[s as usize].add(match o.node() {
                    Some(o) if o == annotation_property => Is::ANNOTATION_PROPERTY,
                    Some(o) if o == ontology => Is::TYPED | Is::ONTOLOGY,
                    _ => Is::TYPED,
                });
            } else if p == imports {
                is[s as usize].add(Is::ONTOLOGY);
                o.node().into_iter().for_each(|o| is[o as usize].add(Is::ONTOLOGY));
            }
            if !is_blank {
                continue;
            }
            if is_axiom || [property, source, target].contains(&p) {
                let at = &mut block_of[s as usize];
                if *at == NO_BLOCK {
                    *at = blocks.len() as u32;
                    blocks.push((s, Block::default()));
                }
                let block = &mut blocks[*at as usize].1;
                let had = if is_axiom {
                    std::mem::replace(&mut block.typed, true)
                } else if p == target {
                    block.target.replace(o).is_some()
                } else {
                    let part = if p == source { &mut block.source } else { &mut block.property };
                    let had = part.is_some();
                    *part = o.node();
                    had || part.is_none()
                };
                block.malformed |= had;
            } else if p != rdf_type {
                let known = is[p as usize];
                if !known.has(Is::ANNOTATES | Is::ANNOTATES_NOT) {
                    let name = statements.name(p);
                    let annotates = !self.ordinary.0.contains(name)
                        && (is_annotation_builtin(name) || Vocab::lookup(name).is_none());
                    is[p as usize].add(if annotates { Is::ANNOTATES } else { Is::ANNOTATES_NOT });
                }
                if !is[p as usize].has(Is::ANNOTATES) || blank_object.is_some() {
                    is[s as usize].add(Is::SAYS_MORE);
                }
            }
        }
        (blocks, block_of)
    }
}

impl Block {
    /// The statement it annotates.
    fn said(&self) -> Option<(Term, Term, Object)> {
        Some((self.source?, self.property?, self.target?))
    }
}

/// How a document spells a literal without a language: as an `xsd:string`, or with no
/// datatype. One of any other datatype has one spelling.
const TYPED: u8 = 1;
const UNTYPED: u8 = 2;

impl Triples {
    /// Whether that `o` is the value of an annotation property for `s` is read by itself, as
    /// it is where `s` has a name and `o` is no blank node. What is said of an ontology is
    /// read by all that is.
    fn is_read_alone(&self, is: &[Is], s: Term, o: Object) -> bool {
        !is[s as usize].has(Is::BLANK | Is::ONTOLOGY) && !o.node().is_some_and(|o| is[o as usize].has(Is::BLANK))
    }

    /// Whether the document states `xsd:string` as the datatype of this object.
    pub(super) fn is_typed_string(&self, o: Object) -> bool {
        let Object::Literal(_, spelling) = o else { return false };
        self.spellings[spelling as usize].datatype.is_some_and(|d| self.name(d) == XSD_STRING)
    }

    /// The number of a word of the vocabulary the reader knows, or one that no term has.
    fn word(&self, name: &str) -> Term {
        self.term(name).unwrap_or(Term::MAX)
    }

    fn spelt(&self, o: Object) -> u8 {
        if self.is_typed_string(o) {
            TYPED
        } else {
            UNTYPED
        }
    }
}

/// The making of axioms, with the IRI of each term they name.
struct Making<'a> {
    b: &'a Build<RcStr>,
    statements: &'a Triples,
    iris: Vec<Option<IRI<RcStr>>>,
}

impl Making<'_> {
    fn iri(&mut self, t: Term) -> IRI<RcStr> {
        let (b, name) = (self.b, self.statements.name(t));
        self.iris[t as usize].get_or_insert_with(|| b.iri(name)).clone()
    }

    fn axiom(&mut self, (s, p, o): (Term, Term, Object), ann: BTreeSet<Annotation<RcStr>>) -> AnnotatedComponent<RcStr> {
        let of = AnnotationAssertion { subject: AnnotationSubject::IRI(self.iri(s)), ann: self.annotation(p, o) };
        AnnotatedComponent { component: of.into(), ann }
    }

    fn annotation(&mut self, p: Term, o: Object) -> Annotation<RcStr> {
        let av = match o {
            Object::Node(o) => AnnotationValue::IRI(self.iri(o)),
            Object::Literal(l, spelling) => {
                let literal = self.statements.texts[l as usize].to_string();
                let spelling = &self.statements.spellings[spelling as usize];
                AnnotationValue::Literal(match (spelling.datatype, &spelling.lang) {
                    (Some(d), _) => Literal::Datatype { literal, datatype_iri: self.iri(d) },
                    (None, Some(lang)) => Literal::Language { literal, lang: lang.clone() },
                    (None, None) => Literal::Simple { literal },
                })
            }
        };
        Annotation { ap: AnnotationProperty(self.iri(p)), av, ann: BTreeSet::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse::Sink;
    use super::super::Statements;
    use super::*;
    use horned_owl::io::ParserConfiguration;
    use std::collections::HashSet;

    const EX: &str = "http://example.org/";

    /// A node or a literal, as the statements of these tests write one: `ex:a`, `owl:Axiom`,
    /// `_:n`, `"x"`, `"x"@en`, `"x"^^xsd:string`.
    fn full(name: &str) -> String {
        let spaces = [
            ("ex:", EX),
            ("rdf:", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
            ("rdfs:", "http://www.w3.org/2000/01/rdf-schema#"),
            ("owl:", "http://www.w3.org/2002/07/owl#"),
            ("xsd:", "http://www.w3.org/2001/XMLSchema#"),
        ];
        let space = spaces.iter().find_map(|(prefix, space)| Some(format!("{space}{}", name.strip_prefix(prefix)?)));
        space.unwrap_or_else(|| name.to_string())
    }

    fn read(statements: &[[&str; 3]]) -> Option<Read> {
        let mut made = Statements::new(1, false);
        for [s, p, o] in statements {
            let (s, p) = (full(s), full(p));
            let stated = match o.strip_prefix('"').and_then(|o| o.split_once('"')) {
                None => made.resource(&s, &p, &full(o)),
                Some((text, end)) => {
                    let datatype = end.strip_prefix("^^").map(full);
                    made.literal(&s, &p, text, end.strip_prefix('@'), datatype.as_deref())
                }
            };
            stated.unwrap();
        }
        made.finish().ok()
    }

    /// What the translation of `read` makes, with the annotations taken out of its
    /// statements first or not, and how many axioms that took.
    fn axioms(mut read: Read, take: bool) -> (Result<HashSet<AnnotatedComponent<RcStr>>, String>, usize) {
        let b = Build::new_rc();
        let taken = if take { read.take_annotations(&b) } else { Vec::new() };
        let mut config = ParserConfiguration::new(&b);
        config.lax = true;
        let order = read.statement_order();
        let ordinary = read.ordinary;
        let statements = read.statements.into_iter().map(|t| ordinary.named(t));
        let made: Result<(horned_owl::io::rdf::reader::ConcreteRcRDFOntology, _), _> =
            horned_owl::io::rdf::reader::read_statements(statements, config, &order);
        let count = taken.len();
        let mut ont: crate::model::Onto = match made {
            Ok((made, _)) => made.into_set_ontology_fast(),
            Err(e) => return (Err(e.to_string()), count),
        };
        ont.extend(taken);
        crate::io::name_iris(&mut ont, crate::io::rdfxml::property_stood_for);
        (Ok(ont.iter().cloned().collect()), count)
    }

    /// How many axioms are made of `statements` without the translation, which makes the
    /// same of them all.
    fn taken(statements: &[[&str; 3]]) -> usize {
        let of = |take| axioms(read(statements).unwrap(), take);
        let ((all, _), (rest, taken)) = (of(false), of(true));
        assert_eq!(all, rest, "{statements:?}");
        taken
    }

    const DECLARED: [[&str; 3]; 2] = [["ex:p", "rdf:type", "owl:AnnotationProperty"], ["ex:a", "rdf:type", "owl:Class"]];

    fn with(more: &[[&'static str; 3]]) -> Vec<[&'static str; 3]> {
        DECLARED.iter().chain(more).copied().collect()
    }

    fn block(node: &'static str, [s, p, o]: [&'static str; 3]) -> [[&'static str; 3]; 4] {
        [
            [node, "rdf:type", "owl:Axiom"],
            [node, "owl:annotatedSource", s],
            [node, "owl:annotatedProperty", p],
            [node, "owl:annotatedTarget", o],
        ]
    }

    #[test]
    fn an_annotation_is_read_by_itself() {
        assert_eq!(taken(&with(&[["ex:a", "ex:p", "\"x\""]])), 1);
        assert_eq!(taken(&with(&[["ex:a", "rdfs:label", "\"x\"@en"], ["ex:a", "rdfs:seeAlso", "ex:b"]])), 2);
        // A text and the `xsd:string` of it are one literal.
        assert_eq!(taken(&with(&[["ex:a", "ex:p", "\"x\""], ["ex:a", "ex:p", "\"x\"^^xsd:string"]])), 1);
        // Nothing declares the property, or something else of it too.
        assert_eq!(taken(&with(&[["ex:a", "ex:q", "\"x\""]])), 0);
        assert_eq!(taken(&with(&[["ex:p", "rdf:type", "owl:ObjectProperty"], ["ex:a", "ex:p", "\"x\""]])), 0);
        // What is said of an ontology, and of a blank node, is read with the rest of it.
        assert_eq!(taken(&with(&[["ex:o", "rdf:type", "owl:Ontology"], ["ex:o", "rdfs:label", "\"x\""]])), 0);
        assert_eq!(taken(&with(&[["_:n", "rdf:type", "ex:a"], ["_:n", "rdfs:label", "\"x\""]])), 0);
        assert_eq!(taken(&with(&[["_:n", "rdf:type", "ex:a"], ["ex:a", "ex:p", "_:n"]])), 0);
    }

    #[test]
    fn an_axiom_node_is_read_with_the_annotation_it_annotates() {
        let annotation = ["ex:a", "ex:p", "\"x\""];
        let annotated = |more: &[[&'static str; 3]]| -> Vec<[&'static str; 3]> {
            let block = block("_:n", annotation);
            DECLARED.iter().chain(&block).chain([&["_:n", "ex:p", "\"y\""]]).chain(more).copied().collect()
        };
        assert_eq!(taken(&annotated(&[annotation])), 1);
        // The document need not state the annotation, and may annotate it twice.
        assert_eq!(taken(&annotated(&[])), 1);
        let mut again = block("_:m", annotation).to_vec();
        again.push(["_:m", "ex:p", "\"z\""]);
        assert_eq!(taken(&annotated(&again)), 2);
        // A node that annotates it with nothing says nothing beside one that annotates it.
        assert_eq!(taken(&annotated(&block("_:m", annotation))), 1);
        // A block that spells the value another way gives the annotation its spelling.
        assert_eq!(taken(&annotated(&[["ex:a", "ex:p", "\"x\"^^xsd:string"]])), 0);
        // Of two sources the reader takes one, and the annotation of the other is another.
        assert_eq!(taken(&annotated(&[["_:n", "owl:annotatedSource", "ex:b"], annotation])), 2);
        // An annotation of the annotation has the node read with the rest, and so has a value
        // that is a blank node, and the annotation with it.
        let mut nested = block("_:m", ["_:n", "ex:p", "\"y\""]);
        nested[0][2] = "owl:Annotation";
        assert_eq!(taken(&annotated(&nested)), 0);
        assert_eq!(taken(&annotated(&[["_:n", "ex:p", "_:m"], annotation])), 0);
        // A property has a name.
        let mut unnamed = block("_:m", ["ex:b", "_:q", "\"x\""]).to_vec();
        unnamed.push(["_:q", "rdf:type", "owl:AnnotationProperty"]);
        assert_eq!(taken(&annotated(&unnamed)), 1);
        // Of the other things the node's thing has, none is read without it.
        assert_eq!(taken(&annotated(&[["_:n", "ex:p", "_:m"], ["ex:a", "rdfs:label", "\"z\""]])), 0);
        assert_eq!(taken(&annotated(&[["_:n", "ex:p", "_:m"], ["ex:b", "rdfs:label", "\"z\""]])), 1);
        // A node that annotates what is no annotation has no part in one.
        let of_a_class = block("_:m", ["ex:a", "rdfs:subClassOf", "ex:b"]);
        assert_eq!(taken(&annotated(&of_a_class)), 1);
    }

    /// Documents of statements picked among those that bear on each other.
    #[test]
    fn what_is_read_by_itself_is_what_the_translation_reads() {
        const SUBJECTS: [&str; 8] = ["ex:a", "ex:a", "ex:b", "ex:o", "ex:p", "_:n", "_:m", "_:l"];
        const PREDICATES: [&str; 12] = [
            "ex:p", "ex:p", "ex:q", "ex:r", "rdfs:label", "rdfs:comment", "owl:deprecated", "owl:versionInfo",
            "rdf:value", "rdfs:subClassOf", "owl:equivalentClass", "rdfs:range",
        ];
        const OBJECTS: [&str; 12] = [
            "\"x\"", "\"x\"", "\"x\"^^xsd:string", "\"x\"@en", "\"x\"@EN", "\"1\"^^xsd:integer", "ex:a", "ex:b", "ex:o",
            "ex:p", "_:n", "_:m",
        ];
        const TYPES: [&str; 8] = [
            "owl:Axiom", "owl:Axiom", "owl:Annotation", "owl:AnnotationProperty", "owl:Class", "owl:ObjectProperty",
            "owl:Ontology", "ex:b",
        ];
        const PARTS: [&str; 3] = ["owl:annotatedSource", "owl:annotatedProperty", "owl:annotatedTarget"];
        let mut state = 1u64;
        let mut pick = |n: usize| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as usize % n
        };
        let (mut took, mut of_nodes) = (0, 0);
        for _ in 0..4_000 {
            let mut statements = vec![["ex:p", "rdf:type", "owl:AnnotationProperty"]];
            for _ in 0..1 + pick(4) {
                statements.push([SUBJECTS[pick(8)], PREDICATES[pick(12)], OBJECTS[pick(12)]]);
            }
            for node in ["_:n", "_:m"] {
                if pick(3) == 0 {
                    continue;
                }
                let said = match pick(3) {
                    0 => [SUBJECTS[pick(8)], PREDICATES[pick(12)], OBJECTS[pick(12)]],
                    _ => statements[pick(statements.len())],
                };
                let mut of_node = block(node, said).to_vec();
                of_node.push([node, PREDICATES[pick(12)], OBJECTS[pick(12)]]);
                match pick(8) {
                    0 => drop(of_node.remove(pick(4))),
                    1 => of_node.push([node, PARTS[pick(3)], OBJECTS[pick(12)]]),
                    2 => of_node[0][2] = TYPES[pick(8)],
                    _ => {}
                }
                statements.extend(of_node);
            }
            if pick(4) == 0 {
                statements.push([SUBJECTS[pick(8)], "rdf:type", TYPES[pick(8)]]);
            }
            // No blank node is told of by way of itself, and none is a class expression.
            let blank = |t: &str| t.starts_with("_:");
            let mut of_blanks: Vec<[&str; 2]> = statements.iter().map(|[s, _, o]| [*s, *o]).collect();
            of_blanks.retain(|[s, o]| blank(s) && blank(o));
            let mut ends = of_blanks.clone();
            for _ in 0..3 {
                ends = ends.iter().flat_map(|[s, o]| of_blanks.iter().filter(move |[of, _]| of == o).map(|to| [*s, to[1]])).collect();
            }
            let circular = !ends.is_empty();
            let of_classes = |t: &str| PREDICATES[9..].contains(&t);
            let expression = statements.iter().any(|[s, p, o]| {
                of_classes(p) && (blank(s) || blank(o)) || *p == PARTS[1] && of_classes(o) && blank(s)
            });
            if circular || expression || statements.iter().any(|[_, p, o]| PARTS[..2].contains(p) && o.starts_with('"')) {
                continue;
            }
            let (Some(whole), Some(parted)) = (read(&statements), read(&statements)) else { continue };
            let (all, _) = axioms(whole, false);
            let (rest, taken) = axioms(parted, true);
            assert_eq!(all, rest, "{statements:?}");
            took += usize::from(taken > 0);
            of_nodes += usize::from(rest.is_ok_and(|axioms| taken > 0 && axioms.iter().any(|ac| !ac.ann.is_empty())));
        }
        assert!(took > 500 && of_nodes > 250, "{took} documents had something taken, {of_nodes} with an axiom node");
    }
}
