//! OWL 2 Manchester Syntax (`.omn`) reading, and the class-expression parser
//! the DOSDP engine and `explain` use.
//!
//! A document is parsed whole: prefixes, the ontology header, every frame and
//! section, axiom annotations, rules. A frame's list states one axiom per item —
//! `DisjointWith: B, C` under `A` is `DisjointClasses(A B)` and
//! `DisjointClasses(A C)` — and the members of an n-ary axiom are a set, so the
//! same relation stated from both of its frames is one axiom. The writer is
//! [`crate::io::manchester_write`].

use std::io::BufRead;

use anyhow::Result;
use horned_owl::io::ParserConfiguration;
use horned_owl::model::{
    AnnotatedComponent, Build, ClassExpression as CE, Component, DataProperty, DataRange, DifferentIndividuals,
    DisjointClasses, DisjointDataProperties, DisjointObjectProperties, EquivalentClasses,
    EquivalentDataProperties, EquivalentObjectProperties, Individual, InverseObjectProperties,
    MutableOntology, ObjectPropertyExpression as OPE, RcStr, SameIndividual,
};
use horned_owl::ontology::set::SetOntology;

use crate::io::entities::Kind;
use crate::io::natural_order::{iri_cmp, NaturalOrder};
use crate::io::prefix_names::StandIns;
use crate::io::stated_order::{Annotations, InOrder};
use crate::model::{Model, Onto};

// === Reader ==============================================================

/// Load an ontology from Manchester Syntax.
///
/// Node ids are local to the document: every `_:label` is re-minted, in order of
/// first mention, from the blank-node counter, exactly as a functional-syntax
/// read does.
pub fn load<R: BufRead>(mut reader: R, cfg: ParserConfiguration<RcStr>) -> Result<Model> {
    let mut text = String::new();
    reader.read_to_string(&mut text)?;
    let text = with_every_prefix_first(&text);
    let Some((text, names)) = renamed(&text) else { return load_named(&text, cfg) };
    let mut model = load_named(&text, cfg).map_err(|e| anyhow::anyhow!(names.said(&e.to_string())))?;
    model.prefixes = names.declared(&model.prefixes);
    model.rdf_prefixes = declared(&model.prefixes);
    Ok(model)
}

/// The prefixes of a document, in the order it declares them.
fn declared(prefixes: &horned_owl::curie::PrefixMapping) -> Vec<(String, String)> {
    prefixes.mappings().map(|(p, ns)| (p.clone(), ns.clone())).collect()
}

/// `text` with what stands for each name it declares a prefix by that the parser does not
/// take, or `None` where it takes them all.
fn renamed(text: &str) -> Option<(String, StandIns)> {
    let tokens = tokens(text);
    let words = || tokens.iter().filter(|(token, ..)| *token == Token::Word).map(|&(_, from, to)| (from, &text[from..to]));
    let of_prefixes = words().zip(words().skip(1)).filter(|((_, word), _)| word.eq_ignore_ascii_case("Prefix:"));
    let names = StandIns::of(text, of_prefixes.filter_map(|(_, (_, name))| name.strip_suffix(':')))?;
    let mut renamed = String::with_capacity(text.len());
    let mut copied = 0;
    for (from, word) in words() {
        if let Some((len, stand_in)) = names.of_word(word) {
            renamed.push_str(&text[copied..from]);
            renamed.push_str(stand_in);
            copied = from + len;
        }
    }
    renamed.push_str(&text[copied..]);
    Some((renamed, names))
}

/// Load the document `text`, every prefix of which is declared at its start by a name the
/// parser takes.
fn load_named(text: &str, cfg: ParserConfiguration<RcStr>) -> Result<Model> {
    let text = with_typed_facets(&in_words_of_the_parser(text));
    // The imports stand ahead of every node id, so what they hold is numbered
    // first. The header's imports are a set, read in the order a hash set of
    // their IRIs holds them.
    let mut named = imports(&text);
    let mut seen = std::collections::HashSet::new();
    named.retain(|iri| seen.insert(iri.clone()));
    let hashes: Vec<i32> = named.iter().map(|iri| crate::owlapi_hash::iri_hash(iri)).collect();
    let order = crate::owlapi_hash::hashset_order(&hashes);
    let imported = super::imports::named_first(order.into_iter().map(|at| named[at].clone()));
    let text = remint_node_ids(&text);
    let (turned, framed) = with_statements_of_the_other_side(&text);
    let marked = crate::strings::marked(&turned, &names_of_xsd(&turned));
    // What is wrong with a document is said of it as it stands.
    let as_it_stands = |e| axioms_of(&turned, ParserConfiguration::default()).err().unwrap_or(e);
    let (axioms, prefixes) =
        axioms_of(&marked, cfg).map_err(as_it_stands).map_err(|e| anyhow::anyhow!("Manchester syntax parse error: {e}"))?;
    let mut taken = crate::identity::Taken::default();
    axioms.into_iter().for_each(|ac| taken.take(ac));
    let (ont, stated_order) = taken.stated.into_parts();
    let mut ont = give_bare_classes(ont, &prefixes)?;
    undeclare(&mut ont, &framed, &text, &prefixes);
    let stated_order = stated_order.with_annotations(&ont, || annotations_of(&turned));
    let mut model = Model::from_parts(normalise(ont), prefixes);
    model.stated_order = stated_order;
    // The document's `Prefix:` declarations are its format prefixes, which a
    // write in another format carries over.
    model.rdf_prefixes = declared(&model.prefixes);
    refuse_undeclared(&model, &text, &imported)?;
    Ok(model)
}

/// The prefixes a document has for the XSD namespace, each with its colon.
fn names_of_xsd(text: &str) -> Vec<&str> {
    let tokens = tokens(text);
    let word = |i: usize| tokens.get(i).map_or("", |&(_, s, e)| &text[s..e]);
    let declares = |i: &usize| word(*i).eq_ignore_ascii_case("Prefix:");
    let of_xsd = |i: usize| word(i + 2).trim_matches(['<', '>']) == crate::strings::XSD;
    (0..tokens.len()).filter(declares).filter(|i| of_xsd(*i)).map(|i| word(i + 1)).collect()
}

/// The axioms the document `text` states, in its order, and the prefixes it declares.
fn axioms_of(
    text: &str,
    cfg: ParserConfiguration<RcStr>,
) -> std::result::Result<(InOrder, horned_owl::curie::PrefixMapping), horned_owl::error::HornedError> {
    let (text, inverses) = with_inverses_apart(text);
    let (text, declared) = with_annotated_declarations_apart(&text);
    let (read, prefixes): (InOrder, _) = horned_owl::io::omn::read(with_bare_classes_apart(&text).as_bytes(), cfg)?;
    let read = InOrder(as_declared(read, &declared, &prefixes));
    Ok((InOrder(of_inverses(read, &inverses, &prefixes)), prefixes))
}

/// Refuse a document that uses a name nothing says is of the kind it is used as.
/// Every class, property, individual and datatype has a frame of its kind, anywhere
/// in the document, or is declared by an ontology of its imports closure (`imported`,
/// what naming each import told): what a name stands for decides how an expression reads (`p some x` is over a class or over a
/// datatype), and a name with no frame is a slip of the pen. The entities of the
/// vocabularies the syntax is written in need none ([`needs_no_frame`]).
///
/// An import that was not read to be numbered may declare anything, and then nothing
/// is refused.
fn refuse_undeclared(model: &Model, text: &str, imported: &[super::imports::Named]) -> Result<()> {
    use crate::io::entities::{declared, signature};
    let of_the_document = declared(model);
    let mut undeclared: Vec<(Kind, String)> = signature(model)
        .into_iter()
        .filter(|entity| !of_the_document.contains(entity) && !needs_no_frame(entity.0, &entity.1))
        .collect();
    let imports = model.ont.iter().filter(|ac| matches!(ac.component, Component::Import(_))).count();
    if imported.len() < imports || imported.iter().any(|import| import.kinds.is_empty()) {
        return Ok(());
    }
    let known: Vec<_> = imported.iter().flat_map(|import| &import.kinds).collect();
    undeclared.retain(|(kind, iri)| !known.iter().any(|o| o.get(iri).is_some_and(|kinds| kinds.declares(*kind))));
    if undeclared.is_empty() {
        return Ok(());
    }
    // Each where the document first names it, but for the frame it has as another
    // kind.
    const FRAMES: [&str; 6] = ["Class:", "ObjectProperty:", "DataProperty:", "Individual:", "AnnotationProperty:", "Datatype:"];
    let mut first: std::collections::HashMap<String, (usize, &str)> = std::collections::HashMap::new();
    let (mut line, mut counted) = (1usize, 0usize);
    let mut before = "";
    for (token, start, end) in tokens(text) {
        let name = &text[start..end];
        line += text[counted..start].matches('\n').count();
        counted = start;
        if matches!(token, Token::Word | Token::FullIri) && !FRAMES.iter().any(|frame| before.eq_ignore_ascii_case(frame)) {
            first.entry(resolve_name(&model.prefixes, name)).or_insert((line, name));
        }
        before = name;
    }
    let mut named: Vec<(usize, String)> = undeclared
        .iter()
        .map(|(kind, iri)| {
            let (line, name) = first.get(iri).copied().unwrap_or((0, iri));
            let (kind, frame) = match kind {
                Kind::Class => ("a class", "Class:"),
                Kind::ObjectProperty => ("an object property", "ObjectProperty:"),
                Kind::DataProperty => ("a data property", "DataProperty:"),
                Kind::NamedIndividual => ("an individual", "Individual:"),
                Kind::AnnotationProperty => ("an annotation property", "AnnotationProperty:"),
                Kind::Datatype => ("a datatype", "Datatype:"),
            };
            (line, format!("line {line}: `{name}` is used as {kind}, and has no `{frame}` frame"))
        })
        .collect();
    named.sort();
    const SHOWN: usize = 10;
    let more = named.len().saturating_sub(SHOWN);
    let mut said: Vec<String> = named.into_iter().take(SHOWN).map(|(_, said)| said).collect();
    if more > 0 {
        said.push(format!("and {more} more"));
    }
    anyhow::bail!("Manchester syntax: a name is not declared\n  {}", said.join("\n  "))
}

/// Whether an entity is one of the vocabularies Manchester syntax is written in: a
/// built-in class, property or datatype of OWL, an annotation property of OWL and
/// RDFS, or a datatype of XML Schema.
fn needs_no_frame(kind: Kind, iri: &str) -> bool {
    let of = |ns: &str, names: &[&str]| iri.strip_prefix(ns).is_some_and(|name| names.contains(&name));
    const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
    match kind {
        Kind::Class => of(OWL, &["Thing", "Nothing"]),
        Kind::ObjectProperty => of(OWL, &["topObjectProperty", "bottomObjectProperty"]),
        Kind::DataProperty => of(OWL, &["topDataProperty", "bottomDataProperty"]),
        Kind::NamedIndividual => false,
        Kind::AnnotationProperty => {
            of(RDFS, &["label", "comment", "seeAlso", "isDefinedBy"])
                || of(OWL, &["versionInfo", "backwardCompatibleWith", "priorVersion", "incompatibleWith", "deprecated"])
        }
        Kind::Datatype => is_datatype_of_the_syntax(iri),
    }
}

/// Whether an IRI is a datatype Manchester syntax knows without being told: one of
/// OWL, RDF, RDFS or XML Schema.
pub(crate) fn is_datatype_of_the_syntax(iri: &str) -> bool {
    const OF_XSD: [&str; 17] = [
        "anyType", "anySimpleType", "QName", "NOTATION", "ID", "IDREF", "IDREFS", "ENTITY", "ENTITIES", "duration",
        "time", "date", "gYearMonth", "gYear", "gMonthDay", "gDay", "gMonth",
    ];
    crate::io::owlrdf::is_builtin_datatype(iri)
        || iri == "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString"
        || iri.strip_prefix("http://www.w3.org/2001/XMLSchema#").is_some_and(|name| OF_XSD.contains(&name))
}

/// The IRIs a Manchester document's `Import:` statements name, in document order, by
/// the prefixes it declares anywhere.
pub(crate) fn imports_named_in(text: &str) -> Vec<String> {
    imports(&with_every_prefix_first(text))
}

/// The IRIs a Manchester document's `Import:` statements name, in document
/// order. Its prefixes and the ontology's IRI and version IRI stand ahead of
/// them, and the first thing there that is none of these ends them.
fn imports(text: &str) -> Vec<String> {
    let mut words = text.lines().flat_map(|line| line.split_whitespace().take_while(|word| !word.starts_with('#')));
    let mut prefixes: Vec<(&str, &str)> = Vec::new();
    let mut imports = Vec::new();
    while let Some(word) = words.next() {
        match word {
            "Prefix:" => {
                let (Some(name), Some(iri)) = (words.next(), words.next()) else { break };
                prefixes.push((name.trim_end_matches(':'), iri.trim_start_matches('<').trim_end_matches('>')));
            }
            "Import:" => {
                let Some(name) = words.next() else { break };
                imports.extend(match name.strip_prefix('<') {
                    Some(iri) => Some(iri.trim_end_matches('>').to_string()),
                    None => {
                        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
                        prefixes.iter().find(|(p, _)| *p == prefix).map(|(_, ns)| format!("{ns}{local}"))
                    }
                });
            }
            "Ontology:" => {}
            _ if word.starts_with('<') || (word.contains(':') && !word.ends_with(':')) => {}
            _ => break,
        }
    }
    imports
}

/// A piece of a Manchester document that is neither white space nor a comment.
#[derive(Clone, Copy, PartialEq)]
enum Token {
    /// `"…"`, its escapes and all.
    Quoted,
    /// `<…>` with no white space in it. A `<` that opens anything else is a
    /// facet's.
    FullIri,
    /// A name, a keyword or a number: the characters up to the next that no
    /// name holds.
    Word,
    /// One character of punctuation.
    Mark,
}

/// The tokens of a Manchester document and the bytes each spans, in document
/// order. A `#` where a token would start opens a comment, to the line's end.
fn tokens(text: &str) -> Vec<(Token, usize, usize)> {
    const MARKS: &str = "\"<>=,()[]{}^@";
    let mut out = Vec::new();
    let mut at = 0usize;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let (token, len) = match c {
            _ if c.is_whitespace() => (None, c.len_utf8()),
            '#' => (None, rest.find('\n').unwrap_or(rest.len())),
            '"' => {
                let mut escaped = true;
                let end = rest.find(|c| {
                    let closes = c == '"' && !escaped;
                    escaped = c == '\\' && !escaped;
                    closes
                });
                (Some(Token::Quoted), end.map_or(rest.len(), |e| e + 1))
            }
            '<' => match rest.find(|c: char| c == '>' || c.is_whitespace()) {
                Some(end) if rest[end..].starts_with('>') => (Some(Token::FullIri), end + 1),
                _ => (Some(Token::Mark), 1),
            },
            _ if MARKS.contains(c) => (Some(Token::Mark), 1),
            _ => {
                let end = rest.find(|c: char| c.is_whitespace() || MARKS.contains(c));
                (Some(Token::Word), end.unwrap_or(rest.len()))
            }
        };
        if let Some(token) = token {
            out.push((token, at, at + len));
        }
        at += len;
    }
    out
}

/// The namespaces a Manchester document names without declaring them.
const PREDECLARED: [(&str, &str); 5] = [
    ("owl:", "http://www.w3.org/2002/07/owl#"),
    ("rdf:", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ("rdfs:", "http://www.w3.org/2000/01/rdf-schema#"),
    ("xsd:", "http://www.w3.org/2001/XMLSchema#"),
    ("xml:", "http://www.w3.org/XML/1998/namespace"),
];

/// `text` with every prefix it uses declared at its start, spelled as the
/// grammar has it: `Prefix: name: <IRI>`. A document may write an `=` before the
/// IRI (`Prefix: name:=<IRI>`, `Prefix: name=<IRI>`), declare a prefix between
/// its frames, and use [`PREDECLARED`] without declaring them. The
/// declarations go on the first line, so every line keeps its number.
fn with_every_prefix_first(text: &str) -> String {
    let tokens = tokens(text);
    let mut declared: Vec<(String, &str)> = Vec::new();
    let mut body = String::with_capacity(text.len());
    let mut last = 0usize;
    for (i, &(token, start, end)) in tokens.iter().enumerate() {
        if token != Token::Word || !text[start..end].eq_ignore_ascii_case("Prefix:") {
            continue;
        }
        let Some(&(Token::Word, name, name_end)) = tokens.get(i + 1) else { continue };
        let equals = tokens.get(i + 2).is_some_and(|&(_, s, e)| &text[s..e] == "=");
        let Some(&(Token::FullIri, iri, iri_end)) = tokens.get(i + 2 + usize::from(equals)) else { continue };
        let name = &text[name..name_end];
        let colon = if name.ends_with(':') { "" } else { ":" };
        declared.push((format!("{name}{colon}"), &text[iri..iri_end]));
        body.push_str(&text[last..start]);
        body.extend(text[start..iri_end].chars().filter(|&c| c == '\n'));
        last = iri_end;
    }
    body.push_str(&text[last..]);
    let mut out = String::with_capacity(text.len() + 256);
    for (name, iri) in PREDECLARED {
        if !declared.iter().any(|(declared, _)| declared == name) {
            out.push_str(&format!("Prefix: {name} <{iri}> "));
        }
    }
    for (name, iri) in declared {
        out.push_str(&format!("Prefix: {name} {iri} "));
    }
    out + &body
}

/// `text` with each literal that bounds a datatype without quotes written as one of
/// that datatype: `xsd:long[>= 5, < 10]` as
/// `xsd:long[>= "5"^^xsd:long, < "10"^^xsd:long]`. The datatype says what it is,
/// and it may be any word (`xsd:date[>= 2000-01-01]`, `xsd:string[pattern abc]`).
fn with_typed_facets(text: &str) -> String {
    let tokens = tokens(text);
    let is = |i: usize, mark: &str| tokens.get(i).is_some_and(|&(_, s, e)| &text[s..e] == mark);
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    let mut of: Option<&str> = None;
    for (i, &(token, start, end)) in tokens.iter().enumerate() {
        if is(i, "[") {
            of = tokens[..i].last().filter(|(t, ..)| matches!(t, Token::Word | Token::FullIri)).map(|&(_, s, e)| &text[s..e]);
        } else if is(i, "]") {
            of = None;
        }
        // A literal ends its facet and comes after the name or the symbol of one.
        let (Some(of), Token::Word) = (of, token) else { continue };
        if i < 2 || is(i - 1, "[") || is(i - 1, ",") || is(i - 1, "^") || is(i - 1, "@") || !(is(i + 1, ",") || is(i + 1, "]")) {
            continue;
        }
        out.push_str(&text[last..start]);
        out.push('"');
        // A backslash stands for the character after it.
        let mut chars = text[start..end].chars();
        while let Some(c) = chars.next() {
            out.push(if c == '\\' { chars.next().unwrap_or(c) } else { c });
        }
        out.push_str("\"^^");
        out.push_str(of);
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

/// The words of a class expression that name nothing.
const OPERATORS: [&str; 13] = [
    "and", "or", "not", "that", "some", "only", "min", "max", "exactly", "value", "onlysome", "Self", "inverse",
];

/// `text` with each class expression written in the words the parser has. `p some Self`
/// is `p Self`: both say that something has `p` to itself. `B that p some C` is
/// `(B) and p some C`, and `p onlysome [B, C]` is
/// `(p some (B) and p some (C) and p only ((B) or (C)))`: a `p` to each of the classes,
/// and none to anything else. With no list, `onlysome` is over all that follows it up to
/// the end of the expression, an `or` included.
///
/// Every line keeps its number.
fn in_words_of_the_parser(text: &str) -> String {
    let tokens = tokens(text);
    match (tokens.first(), tokens.last()) {
        (Some(&(_, start, _)), Some(&(_, _, end))) => {
            format!("{}{}{}", &text[..start], expressions_in_words_of_the_parser(text, &tokens), &text[end..])
        }
        _ => text.to_string(),
    }
}

/// [`in_words_of_the_parser`] of the piece of `text` that `tokens` spans.
fn expressions_in_words_of_the_parser(text: &str, tokens: &[(Token, usize, usize)]) -> String {
    let word = |i: usize| tokens.get(i).map_or("", |&(_, s, e)| &text[s..e]);
    let is = |i: usize, keyword: &str| {
        tokens.get(i).is_some_and(|&(token, ..)| token == Token::Word) && word(i).eq_ignore_ascii_case(keyword)
    };
    let opens = |i: usize| matches!(word(i), "(" | "[" | "{");
    let closes = |i: usize| matches!(word(i), ")" | "]" | "}");
    let operator = |i: usize| OPERATORS.iter().any(|o| is(i, o));
    let keyword = |i: usize| word(i).ends_with(':') && KEYWORDS.iter().any(|k| is(i, k));
    // Where the property begins that ends before `i`: `p`, `inverse p`, `inverse (p)`.
    let property = |i: usize| match i {
        4.. if is(i - 4, "inverse") && word(i - 3) == "(" && word(i - 1) == ")" => Some(i - 4),
        2.. if is(i - 2, "inverse") => Some(i - 2),
        1.. if matches!(tokens[i - 1].0, Token::Word | Token::FullIri) && !operator(i - 1) && !keyword(i - 1) => Some(i - 1),
        _ => None,
    };
    // The end of what begins at `i`: the comma, the bracket or the keyword it stands before.
    let end_of = |i: usize| {
        let mut depth = 0u32;
        let mut at = i;
        while at < tokens.len() && !(depth == 0 && (word(at) == "," || closes(at))) && !keyword(at) {
            depth = (depth + u32::from(opens(at))).saturating_sub(u32::from(closes(at)));
            at += 1;
        }
        at
    };
    // The classes `onlysome` at `i` is over, and the end of them.
    let over = |i: usize| -> Option<(Vec<(usize, usize)>, usize)> {
        if word(i + 1) != "[" {
            let end = end_of(i + 1);
            return (end > i + 1).then(|| (vec![(i + 1, end)], end));
        }
        let mut classes = Vec::new();
        let mut at = i + 1;
        while at == i + 1 || word(at) == "," {
            let end = end_of(at + 1);
            if end == at + 1 {
                return None;
            }
            classes.push((at + 1, end));
            at = end;
        }
        (word(at) == "]").then_some((classes, at + 1))
    };
    // Where the restriction begins whose filler ends before `i`.
    let restriction = |i: usize| {
        let mut depth = 0u32;
        for at in (0..i).rev() {
            depth += u32::from(closes(at));
            if depth == 0 {
                if opens(at) || word(at) == "," || keyword(at) || ["and", "or", "not"].iter().any(|o| is(at, o)) {
                    return None;
                }
                if ["some", "only", "value", "min", "max", "exactly"].iter().any(|k| is(at, k)) {
                    return property(at);
                }
            }
            depth = depth.saturating_sub(u32::from(opens(at)));
        }
        None
    };
    // What the tokens of a span say, on one line.
    let on_one_line = |from: usize, to: usize| {
        let mut out = String::new();
        for i in from..to {
            if i > from && tokens[i].1 > tokens[i - 1].2 {
                out.push(' ');
            }
            out.push_str(word(i));
        }
        out
    };
    let mut out = String::new();
    let mut last = tokens.first().map_or(0, |t| t.1);
    let mut i = 0usize;
    while i < tokens.len() {
        let (_, start, end) = tokens[i];
        if is(i, "some") && is(i + 1, "Self") {
            out.push_str(&text[last..start]);
            last = end;
        } else if is(i, "that")
            && i > 0
            && !(keyword(i - 1) || operator(i - 1) && !is(i - 1, "Self") || opens(i - 1) || word(i - 1) == ",")
            && (matches!(tokens.get(i + 1), Some((Token::FullIri, ..))) || matches!(word(i + 1), "(" | "{") || {
                let names = matches!(tokens.get(i + 1), Some((Token::Word, ..))) && !operator(i + 1) && !keyword(i + 1);
                names || is(i + 1, "not") || is(i + 1, "inverse")
            })
        {
            // A data range takes an `and` for its own, so a restriction that ends here is
            // put in brackets.
            match restriction(i).map(|at| tokens[at].1).filter(|&at| at >= last) {
                Some(at) => out.push_str(&format!("{}({}) and", &text[last..at], &text[at..start])),
                None => out.push_str(&format!("{}and", &text[last..start])),
            }
            last = end;
        } else if let (true, Some(p)) = (is(i, "onlysome"), property(i)) {
            let Some((classes, end)) = over(i).filter(|_| tokens[p].1 >= last) else {
                i += 1;
                continue;
            };
            let property = on_one_line(p, i);
            let classes: Vec<String> = classes
                .into_iter()
                .map(|(from, to)| {
                    let class = on_one_line(from, to);
                    format!("({})", in_words_of_the_parser(&class))
                })
                .collect();
            out.push_str(&text[last..tokens[p].1]);
            out.push('(');
            for class in &classes {
                out.push_str(&format!("{property} some {class} and "));
            }
            out.push_str(&format!("{property} only ({}))", classes.join(" or ")));
            last = tokens[end - 1].2;
            out.extend(text[tokens[p].1..last].chars().filter(|&c| c == '\n'));
            i = end;
            continue;
        }
        i += 1;
    }
    out.push_str(&text[last..tokens.last().map_or(0, |t| t.2)]);
    out
}

/// The word that opens each frame, section and axiom of a Manchester document.
const KEYWORDS: [&str; 35] = [
    "DifferentIndividuals:", "EquivalentProperties:", "AnnotationProperty:", "DisjointProperties:",
    "EquivalentClasses:", "SubPropertyChain:", "Characteristics:", "DisjointClasses:", "DisjointUnionOf:",
    "ObjectProperty:", "SameIndividual:", "DifferentFrom:", "SubPropertyOf:", "DataProperty:", "DisjointWith:",
    "EquivalentTo:", "Annotations:", "Individual:", "SubClassOf:", "InverseOf:", "Datatype:", "Ontology:",
    "Domain:", "HasKey:", "Import:", "Prefix:", "SameAs:", "Class:", "Facts:", "Range:", "Types:", "Rule:",
    "Individuals:", "SuperClassOf:", "SuperPropertyOf:",
];

/// The end of the list of annotations that an `Annotations:` at `i` opens, or `i` where none
/// is there. `word` gives each word of the document, and `list` takes where each annotation
/// of a list begins and ends: of this one, and before it of those within.
fn end_of_annotations<'t>(i: usize, word: &dyn Fn(usize) -> &'t str, list: &mut dyn FnMut(Vec<(usize, usize)>)) -> usize {
    if !word(i).eq_ignore_ascii_case("Annotations:") {
        return i;
    }
    let mut held = Vec::new();
    let mut at = i + 1;
    loop {
        let from = at;
        at = end_of_annotations(at, word, list) + 1;
        at += match (word(at).starts_with('"'), word(at + 1)) {
            (true, "@") => 3,
            (true, "^") => 4,
            _ => 1,
        };
        held.push((from, at));
        if word(at) != "," {
            list(held);
            return at;
        }
        at += 1;
    }
}

/// The order the document `text`, whose sections are of the frame they are in, states
/// annotations in.
fn annotations_of(text: &str) -> Option<Annotations> {
    let tokens = tokens(text);
    let word = |i: usize| tokens.get(i).map_or("", |&(_, s, e)| &text[s..e]);
    let mut lists: Vec<Vec<&str>> = Vec::new();
    let mut take = |held: Vec<(usize, usize)>| {
        let annotated = held.iter().any(|(from, _)| word(*from).eq_ignore_ascii_case("Annotations:"));
        if held.len() > 1 && annotated && held.iter().all(|(_, to)| *to <= tokens.len()) {
            lists.push(held.iter().map(|(from, to)| &text[tokens[*from].1..tokens[to - 1].2]).collect());
        }
    };
    let mut i = 0;
    while i < tokens.len() {
        i = end_of_annotations(i, &word, &mut take).max(i + 1);
    }
    let opens = tokens.iter().position(|&(_, s, e)| text[s..e].eq_ignore_ascii_case("Ontology:"))?;
    let prefixes = &text[..tokens[opens].1];
    let read = |document: &str| Some(axioms_of(document, ParserConfiguration::default()).ok()?.0);
    Annotations::of(
        &lists,
        |stated| {
            let axioms: String = stated.map(|a| format!("\nClass: Annotations: {a} <urn:a>\n")).collect();
            read(&format!("{prefixes}Ontology:\n{axioms}"))
        },
        || read(text),
    )
}

/// A frame's section that states axioms of its items, which are about the subject of
/// the frame: the frame's keyword, the section's, and the frame and the section that
/// state the same of one item.
const OF_THE_OTHER_SIDE: [[&str; 4]; 3] = [
    ["Class:", "Individuals:", "Individual:", "Types:"],
    ["Class:", "SuperClassOf:", "Class:", "SubClassOf:"],
    ["ObjectProperty:", "SuperPropertyOf:", "ObjectProperty:", "SubPropertyOf:"],
];

/// `text` with each item of a section that states what the item is to the subject of its
/// frame ([`OF_THE_OTHER_SIDE`]) stated in a frame of the item's own, after the rest of
/// the document: `Class: C Individuals: Annotations: q "1" x, y` as `Individual: x Types:
/// Annotations: q "1" (C) Individual: y Types: (C)`. With it come the keyword and the
/// name of each frame made so.
///
/// Every line keeps its number, and a section that is not a list of items stays as it
/// is, for the parser to report.
fn with_statements_of_the_other_side(text: &str) -> (String, Vec<(&'static str, String)>) {
    let tokens = tokens(text);
    let word = |i: usize| tokens.get(i).map_or("", |&(_, s, e)| &text[s..e]);
    let is = |i: usize, keyword: &str| word(i).eq_ignore_ascii_case(keyword);
    let keyword = |i: usize| {
        matches!(tokens.get(i), None | Some((Token::Word, ..))) && (i >= tokens.len() || KEYWORDS.iter().any(|k| is(i, k)))
    };
    let annotations = |i: usize| end_of_annotations(i, &word, &mut |_| {});
    // The end of the expression at `i`: the next comma, or the next keyword.
    let expression = |i: usize| {
        let mut depth = 0i32;
        let mut at = i;
        while !(depth == 0 && word(at) == ",") && !keyword(at) {
            match word(at) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth -= 1,
                _ => {}
            }
            at += 1;
        }
        at
    };
    let span = |from: usize, to: usize| &text[tokens[from].1..tokens[to - 1].2];
    let mut body = String::with_capacity(text.len());
    let mut last = 0usize;
    let mut turned = String::new();
    let mut framed = Vec::new();
    // The frame's keyword and the span of its subject.
    let mut frame: Option<(usize, usize, usize)> = None;
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i].0 == Token::Word && (is(i, "Class:") || is(i, "ObjectProperty:")) {
            let subject = annotations(i + 1);
            let end = expression(subject);
            frame = (end > subject && end <= tokens.len()).then_some((i, subject, end));
            i = end.max(i + 1);
            continue;
        }
        let section = frame.and_then(|(opens, from, to)| {
            let of = OF_THE_OTHER_SIDE.iter().find(|[f, section, ..]| is(opens, f) && is(i, section))?;
            Some((of, span(from, to)))
        });
        let Some((&[.., item_frame, item_section], subject)) = section else {
            i += 1;
            continue;
        };
        // Each item: its annotations and itself.
        let mut items = Vec::new();
        let mut at = i + 1;
        let end = loop {
            let item = annotations(at);
            let end = expression(item);
            if end <= item || end > tokens.len() || item_frame == "Individual:" && end > item + 1 {
                break None;
            }
            items.push((if item > at { span(at, item) } else { "" }, span(item, end)));
            if word(end) != "," {
                break Some(end);
            }
            at = end + 1;
        };
        let Some(end) = end else {
            i += 1;
            continue;
        };
        for (annotations, item) in items {
            // A subject of an expression is one class; a property is no expression in brackets.
            let subject = if item_frame == "ObjectProperty:" { subject.to_string() } else { format!("({subject})") };
            turned.push_str(&format!("\n{item_frame} {item}\n{item_section} {annotations} {subject}\n"));
            framed.push((item_frame, item.to_string()));
        }
        body.push_str(&text[last..tokens[i].1]);
        body.extend(span(i, end).chars().filter(|&c| c == '\n'));
        last = tokens[end - 1].2;
        i = end;
    }
    body.push_str(&text[last..]);
    (body + &turned, framed)
}

/// Take out of `ont` the declaration that each frame of `framed`, its keyword and its
/// name, makes of an entity the document `text` has no such frame for
/// ([`with_statements_of_the_other_side`]).
fn undeclare(
    ont: &mut Onto,
    framed: &[(&str, String)],
    text: &str,
    prefixes: &horned_owl::curie::PrefixMapping,
) {
    if framed.is_empty() {
        return;
    }
    let tokens = tokens(text);
    let own: std::collections::HashSet<(String, String)> = tokens
        .windows(2)
        .filter(|pair| pair[0].0 == Token::Word)
        .map(|pair| (&text[pair[0].1..pair[0].2], &text[pair[1].1..pair[1].2]))
        .filter(|(opens, _)| framed.iter().any(|(frame, _)| frame.eq_ignore_ascii_case(opens)))
        .map(|(opens, name)| (opens.to_ascii_lowercase(), resolve_name(prefixes, name)))
        .collect();
    let build = Build::new_rc();
    for (frame, name) in framed {
        let iri = resolve_name(prefixes, name);
        if own.contains(&(frame.to_ascii_lowercase(), iri.clone())) {
            continue;
        }
        ont.remove(&AnnotatedComponent { component: declaration(frame, build.iri(iri)), ann: Default::default() });
    }
}

/// The declaration a frame that opens with `keyword` makes of `iri`.
fn declaration(keyword: &str, iri: horned_owl::model::IRI<RcStr>) -> Component<RcStr> {
    use horned_owl::model as m;
    match keyword {
        "Class:" => Component::DeclareClass(m::DeclareClass(m::Class(iri))),
        "ObjectProperty:" => Component::DeclareObjectProperty(m::DeclareObjectProperty(m::ObjectProperty(iri))),
        "DataProperty:" => Component::DeclareDataProperty(m::DeclareDataProperty(m::DataProperty(iri))),
        "AnnotationProperty:" => {
            Component::DeclareAnnotationProperty(m::DeclareAnnotationProperty(m::AnnotationProperty(iri)))
        }
        "Datatype:" => Component::DeclareDatatype(m::DeclareDatatype(m::Datatype(iri))),
        _ => Component::DeclareNamedIndividual(m::DeclareNamedIndividual(m::NamedIndividual(iri))),
    }
}

/// The namespace of the properties that stand for the inverse of one.
const INVERSE: &str = "urn:owlmake:inverse#";

/// `text` with a property of its own ([`INVERSE`]) for each `inverse (p)` that an
/// `InverseOf:` section names, or whose frame has one, where the parser takes a name alone:
/// `ObjectProperty: inverse (p) InverseOf: q` is `ObjectProperty: inverse (p)
/// ObjectProperty: <urn:owlmake:inverse#0> InverseOf: q ObjectProperty: inverse (p)`. With
/// it come the names of the properties whose inverses they stand for, by their numbers.
///
/// Every line keeps its number.
fn with_inverses_apart(text: &str) -> (String, Vec<String>) {
    // What ends a frame: another one, or an axiom that stands in none.
    const OPENS: [&str; 13] = [
        "Class:", "ObjectProperty:", "DataProperty:", "AnnotationProperty:", "Datatype:", "Individual:", "Rule:",
        "EquivalentClasses:", "DisjointClasses:", "EquivalentProperties:", "DisjointProperties:", "SameIndividual:",
        "DifferentIndividuals:",
    ];
    let tokens = tokens(text);
    let word = |i: usize| tokens.get(i).map_or("", |&(_, s, e)| &text[s..e]);
    let is = |i: usize, keyword: &str| {
        matches!(tokens.get(i), Some((Token::Word, ..))) && word(i).eq_ignore_ascii_case(keyword)
    };
    // The name in the `inverse (p)`, or the `inverse p`, at `i`, and where what is written ends.
    let inverse = |i: usize| match (is(i, "inverse"), word(i + 1), word(i + 3)) {
        (true, "(", ")") => Some((word(i + 2), i + 4)),
        (true, name, _) if !name.is_empty() && name != "(" => Some((name, i + 2)),
        _ => None,
    };
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    let mut names: Vec<String> = Vec::new();
    // What the frame is of, where that is an inverse: its name, and how it is written.
    let mut subject: Option<(&str, &str)> = None;
    let mut i = 0usize;
    while i < tokens.len() {
        if OPENS.iter().any(|keyword| is(i, keyword)) {
            let of = inverse(i + 1).filter(|_| is(i, "ObjectProperty:"));
            subject = of.map(|(name, end)| (name, &text[tokens[i + 1].1..tokens[end - 1].2]));
        }
        if !is(i, "InverseOf:") {
            i += 1;
            continue;
        }
        if let Some((name, _)) = subject {
            out.push_str(&text[last..tokens[i].1]);
            out.push_str(&format!("ObjectProperty: <{INVERSE}{}> ", names.len()));
            last = tokens[i].1;
            names.push(name.to_string());
        }
        let mut at = i + 1;
        loop {
            let item = end_of_annotations(at, &word, &mut |_| {});
            let end = match inverse(item) {
                Some((name, end)) => {
                    out.push_str(&text[last..tokens[item].1]);
                    out.push_str(&format!("<{INVERSE}{}>", names.len()));
                    out.extend(text[tokens[item].1..tokens[end - 1].2].chars().filter(|&c| c == '\n'));
                    last = tokens[end - 1].2;
                    names.push(name.to_string());
                    end
                }
                None => item + 1,
            };
            at = end + 1;
            if word(end) != "," {
                i = end;
                break;
            }
        }
        if let Some((_, written)) = subject {
            let end = tokens.get(i).map_or(text.len(), |token| token.1);
            out.push_str(&text[last..end]);
            out.push_str(&format!(" ObjectProperty: {} ", written.replace('\n', " ")));
            last = end;
        }
    }
    out.push_str(&text[last..]);
    (out, names)
}

/// The axioms `read` from a document of [`with_inverses_apart`], with the inverse of each of
/// `names` for the property that stands for it, which has no declaration.
fn of_inverses(
    read: InOrder,
    names: &[String],
    prefixes: &horned_owl::curie::PrefixMapping,
) -> Vec<AnnotatedComponent<RcStr>> {
    if names.is_empty() {
        return read.0;
    }
    let build = Build::new_rc();
    let named = |iri: &str| iri.strip_prefix(INVERSE).and_then(|at| at.parse::<usize>().ok()).and_then(|at| names.get(at));
    let of = |ope: OPE<RcStr>| match &ope {
        OPE::ObjectProperty(p) => named(p.0.as_ref())
            .map(|name| OPE::InverseObjectProperty(build.object_property(resolve_name(prefixes, name))))
            .unwrap_or(ope),
        OPE::InverseObjectProperty(_) => ope,
    };
    let stands_for_one = |ac: &AnnotatedComponent<RcStr>| {
        matches!(&ac.component, Component::DeclareObjectProperty(p) if named(p.0 .0.as_ref()).is_some())
    };
    read.into_iter()
        .filter(|ac| !stands_for_one(ac))
        .map(|ac| match ac.component {
            Component::InverseObjectProperties(InverseObjectProperties(p, q)) => AnnotatedComponent {
                component: Component::InverseObjectProperties(InverseObjectProperties(of(p), of(q))),
                ann: ac.ann,
            },
            _ => ac,
        })
        .collect()
}

/// The namespace of the classes that stand for an entity whose declaration is annotated.
const DECLARED: &str = "urn:owlmake:declared#";

/// `text` with the annotations that a frame has ahead of its name, which are those of the
/// entity's declaration, in a `Class:` frame of their own, the one kind the parser takes them
/// in: `Individual: Annotations: q "1" x` as `Class: Annotations: q "1"
/// <urn:owlmake:declared#0> Individual: x`. With it come the keyword and the name of each
/// frame written so, by the number of its class.
///
/// Every line keeps its number.
fn with_annotated_declarations_apart(text: &str) -> (String, Vec<(&'static str, String)>) {
    const FRAMES: [&str; 5] = ["ObjectProperty:", "DataProperty:", "AnnotationProperty:", "Datatype:", "Individual:"];
    let tokens = tokens(text);
    let word = |i: usize| tokens.get(i).map_or("", |&(_, s, e)| &text[s..e]);
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    let mut declared = Vec::new();
    for (i, &(token, start, end)) in tokens.iter().enumerate() {
        let frame = FRAMES.iter().find(|frame| token == Token::Word && word(i).eq_ignore_ascii_case(frame));
        let Some(frame) = frame else { continue };
        let name = end_of_annotations(i + 1, &word, &mut |_| {});
        // The inverse of a property has no declaration to annotate.
        if name == i + 1 || name >= tokens.len() || word(name).eq_ignore_ascii_case("inverse") {
            continue;
        }
        let annotations = &text[end..tokens[name - 1].2];
        out.push_str(&text[last..start]);
        out.push_str(&format!("Class:{annotations} <{DECLARED}{}> {frame}", declared.len()));
        last = tokens[name - 1].2;
        declared.push((*frame, with_bare_classes_apart(word(name))));
    }
    out.push_str(&text[last..]);
    (out, declared)
}

/// The axioms `read` from a document of [`with_annotated_declarations_apart`], each
/// declaration that is annotated in the place of the one its frame makes. An anonymous
/// individual has none.
fn as_declared(
    read: InOrder,
    declared: &[(&str, String)],
    prefixes: &horned_owl::curie::PrefixMapping,
) -> Vec<AnnotatedComponent<RcStr>> {
    if declared.is_empty() {
        return read.0;
    }
    let build = Build::new_rc();
    let mut out = Vec::with_capacity(read.0.len());
    let mut bare = None;
    for ac in read {
        let stands_for = match &ac.component {
            Component::DeclareClass(class) => class.0 .0.strip_prefix(DECLARED).and_then(|at| at.parse::<usize>().ok()),
            _ => None,
        };
        if let Some((frame, name)) = stands_for.and_then(|at| declared.get(at)) {
            bare = (!name.starts_with("_:")).then(|| declaration(frame, build.iri(resolve_name(prefixes, name))));
            out.extend(bare.clone().map(|component| AnnotatedComponent { component, ann: ac.ann }));
        } else if bare.take().as_ref() != Some(&ac.component) {
            out.push(ac);
        }
    }
    out
}

const OWL: &str = "http://www.w3.org/2002/07/owl#";

/// The namespace `Thing` and `Nothing` standing alone are parsed in.
const BARE: &str = "urn:owlmake:bare#";

/// `text` with each `Thing` and `Nothing` that stands alone written as a name of
/// [`BARE`], or as the class of OWL where it heads a `Class:` frame. Such a name is
/// OWL's class where a class stands and a name of the default prefix anywhere else,
/// which the parsed document tells ([`give_bare_classes`]).
fn with_bare_classes_apart(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    let mut before = "";
    for (token, start, end) in tokens(text) {
        let name = &text[start..end];
        if token == Token::Word && matches!(name, "Thing" | "Nothing") {
            let namespace = if before.eq_ignore_ascii_case("Class:") { OWL } else { BARE };
            out.push_str(&text[last..start]);
            out.push_str(&format!("<{namespace}{name}>"));
            last = end;
        }
        before = name;
    }
    out.push_str(&text[last..]);
    out
}

/// `ont` with each name of [`BARE`] given the IRI it stands for: a class is OWL's, and
/// anything else is of the default prefix, which `prefixes` must then declare.
fn give_bare_classes(ont: Onto, prefixes: &horned_owl::curie::PrefixMapping) -> Result<Onto> {
    use horned_owl::model::{Class, IRI};
    use horned_owl::visitor::mutable::{VisitMut, WalkMut};
    struct Give<'a> {
        build: Build<RcStr>,
        prefixes: &'a horned_owl::curie::PrefixMapping,
        without_a_prefix: Option<String>,
    }
    impl VisitMut<RcStr> for Give<'_> {
        fn visit_class(&mut self, class: &mut Class<RcStr>) {
            if let Some(name) = class.0.strip_prefix(BARE) {
                class.0 = self.build.iri(format!("{OWL}{name}"));
            }
        }
        fn visit_iri(&mut self, iri: &mut IRI<RcStr>) {
            let Some(name) = iri.strip_prefix(BARE) else { return };
            match self.prefixes.expand_curie_string(&format!(":{name}")) {
                Ok(named) => *iri = self.build.iri(named),
                Err(_) => self.without_a_prefix = Some(name.to_string()),
            }
        }
    }
    let mut give = WalkMut::new(Give { build: Build::new_rc(), prefixes, without_a_prefix: None });
    let mut out: Onto = SetOntology::new();
    for mut ac in ont {
        give.annotated_component(&mut ac);
        out.insert(ac);
    }
    if let Some(name) = give.into_visit().without_a_prefix {
        anyhow::bail!("Manchester syntax: `{name}` names no class here, and the document declares no default prefix it could be a name of");
    }
    Ok(out)
}

/// The line of the first `Datatype:` frame of each datatype `text` has one for,
/// by IRI. `prefixes` are the document's.
pub(crate) fn datatype_lines(
    text: &str,
    prefixes: &horned_owl::curie::PrefixMapping,
) -> std::collections::HashMap<String, usize> {
    let tokens = tokens(text);
    let mut lines = std::collections::HashMap::new();
    let (mut line, mut counted) = (1usize, 0usize);
    let word = |i: usize| tokens.get(i).map_or("", |&(_, s, e)| &text[s..e]);
    for (i, &(token, start, _)) in tokens.iter().enumerate() {
        if token != Token::Word || !word(i).eq_ignore_ascii_case("Datatype:") {
            continue;
        }
        let name = word(end_of_annotations(i + 1, &word, &mut |_| {}));
        line += text[counted..start].matches('\n').count();
        counted = start;
        lines.entry(resolve_name(prefixes, name)).or_insert(line);
    }
    lines
}

/// The byte spans of the `_:label` node ids a Manchester document states, in
/// document order.
fn node_id_spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (token, start, end) in tokens(text) {
        if token != Token::Word || !text[start..end].starts_with("_:") {
            continue;
        }
        let label = &text[start + 2..end];
        let stop = label.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')));
        let label = label[..stop.unwrap_or(label.len())].trim_end_matches('.');
        if !label.is_empty() {
            out.push((start, start + 2 + label.len()));
        }
    }
    out
}

/// Re-mint a Manchester document's node ids, in first-mention order.
fn remint_node_ids(text: &str) -> String {
    let spans = node_id_spans(text);
    let mut index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for &(s, e) in &spans {
        let n = index.len();
        index.entry(&text[s + 2..e]).or_insert(n);
    }
    let base = super::mint_anon_ids(index.len());
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for &(s, e) in &spans {
        out.push_str(&text[last..s]);
        out.push_str(&format!("_:genid{}", base + index[&text[s + 2..e]] as u64));
        last = e;
    }
    out.push_str(&text[last..]);
    out
}

/// `ce` with what each `and` and `or` in it is over read as the set it is: `B and B` is
/// `B`.
fn over_sets(ce: &mut CE<RcStr>) {
    match ce {
        CE::ObjectIntersectionOf(of) | CE::ObjectUnionOf(of) => of.iter_mut().for_each(over_sets),
        CE::ObjectComplementOf(of)
        | CE::ObjectSomeValuesFrom { bce: of, .. }
        | CE::ObjectAllValuesFrom { bce: of, .. }
        | CE::ObjectMinCardinality { bce: of, .. }
        | CE::ObjectMaxCardinality { bce: of, .. }
        | CE::ObjectExactCardinality { bce: of, .. } => over_sets(of),
        CE::DataSomeValuesFrom { dr, .. }
        | CE::DataAllValuesFrom { dr, .. }
        | CE::DataMinCardinality { dr, .. }
        | CE::DataMaxCardinality { dr, .. }
        | CE::DataExactCardinality { dr, .. } => ranges_over_sets(dr),
        _ => {}
    }
    match ce {
        CE::ObjectIntersectionOf(of) => *ce = super::of_the_set(std::mem::take(of), CE::ObjectIntersectionOf),
        CE::ObjectUnionOf(of) => *ce = super::of_the_set(std::mem::take(of), CE::ObjectUnionOf),
        _ => {}
    }
}

/// [`over_sets`], of a data range.
fn ranges_over_sets(dr: &mut DataRange<RcStr>) {
    match dr {
        DataRange::DataIntersectionOf(of) | DataRange::DataUnionOf(of) => of.iter_mut().for_each(ranges_over_sets),
        DataRange::DataComplementOf(of) => ranges_over_sets(of),
        _ => {}
    }
    match dr {
        DataRange::DataIntersectionOf(of) => {
            *dr = super::of_the_ranges(std::mem::take(of), DataRange::DataIntersectionOf)
        }
        DataRange::DataUnionOf(of) => *dr = super::of_the_ranges(std::mem::take(of), DataRange::DataUnionOf),
        _ => {}
    }
}

/// `ont` with the members of every n-ary axiom in natural order, each once, and what each
/// `and` and `or` is over as a set ([`over_sets`]).
fn normalise(ont: Onto) -> Onto {
    use horned_owl::visitor::mutable::{VisitMut, WalkMut};
    use Component as C;
    let order = NaturalOrder::default();
    fn members<T: Clone>(v: &[T], cmp: impl Fn(&T, &T) -> std::cmp::Ordering) -> Vec<T> {
        crate::io::natural_order::sorted_set(v, cmp).into_iter().cloned().collect()
    }
    struct Sets;
    impl VisitMut<RcStr> for Sets {
        fn visit_class_expression(&mut self, ce: &mut CE<RcStr>) {
            over_sets(ce);
        }
        fn visit_data_range(&mut self, dr: &mut DataRange<RcStr>) {
            ranges_over_sets(dr);
        }
    }
    let mut sets = WalkMut::new(Sets);
    let mut out: Onto = SetOntology::new();
    for mut ac in ont {
        sets.annotated_component(&mut ac);
        let AnnotatedComponent { component, ann } = ac;
        let component = match component {
            C::EquivalentClasses(x) => C::EquivalentClasses(EquivalentClasses(members(&x.0, |a, b| order.ce(a, b)))),
            C::DisjointClasses(x) => C::DisjointClasses(DisjointClasses(members(&x.0, |a, b| order.ce(a, b)))),
            C::EquivalentObjectProperties(x) => {
                C::EquivalentObjectProperties(EquivalentObjectProperties(members(&x.0, |a, b| order.ope(a, b))))
            }
            C::DisjointObjectProperties(x) => {
                C::DisjointObjectProperties(DisjointObjectProperties(members(&x.0, |a, b| order.ope(a, b))))
            }
            C::EquivalentDataProperties(x) => C::EquivalentDataProperties(EquivalentDataProperties(members(
                &x.0,
                |a: &DataProperty<RcStr>, b| iri_cmp(a.0.as_ref(), b.0.as_ref()),
            ))),
            C::DisjointDataProperties(x) => C::DisjointDataProperties(DisjointDataProperties(members(
                &x.0,
                |a: &DataProperty<RcStr>, b| iri_cmp(a.0.as_ref(), b.0.as_ref()),
            ))),
            C::SameIndividual(x) => C::SameIndividual(SameIndividual(members(&x.0, |a, b| order.individual(a, b)))),
            C::DifferentIndividuals(x) => {
                C::DifferentIndividuals(DifferentIndividuals(members(&x.0, |a, b| order.individual(a, b))))
            }
            C::InverseObjectProperties(InverseObjectProperties(p, q)) => {
                if order.ope(&p, &q) == std::cmp::Ordering::Greater {
                    C::InverseObjectProperties(InverseObjectProperties(q, p))
                } else {
                    C::InverseObjectProperties(InverseObjectProperties(p, q))
                }
            }
            other => other,
        };
        out.insert(AnnotatedComponent { component, ann });
    }
    out
}

// --- Class-expression parser (recursive descent) ------------------------

fn parse_ce(b: &Build<RcStr>, prefixes: &horned_owl::curie::PrefixMapping, s: &str) -> Option<CE<RcStr>> {
    let toks = tokenize(s);
    let mut p = Parser { toks, pos: 0, b, prefixes };
    let ce = p.parse_or()?;
    Some(ce)
}

/// Parse a Manchester class expression from a string (public entry point,
/// reused by the DOSDP pattern engine).
pub fn parse_class_expression(
    b: &Build<RcStr>,
    prefixes: &horned_owl::curie::PrefixMapping,
    s: &str,
) -> Option<CE<RcStr>> {
    parse_ce(b, prefixes, s)
}

/// Parse a Manchester class expression whose names are all resolved: each an
/// `<IRI>`, an IRI beginning `http`, or a CURIE. It reads `and`, `or`, `not`,
/// parentheses, `some`, `only` and `value`. A name of any other form, any other
/// word, or text after the expression is an error naming it.
pub fn parse_resolved_class_expression(
    b: &Build<RcStr>,
    prefixes: &horned_owl::curie::PrefixMapping,
    s: &str,
) -> std::result::Result<CE<RcStr>, String> {
    if let Some(name) = quoted_name(s) {
        return Err(format!("{name} names no entity"));
    }
    let toks = tokenize(s);
    for t in &toks {
        if matches!(t.as_str(), "(" | ")" | "and" | "or" | "not" | "some" | "only" | "value")
            || t.starts_with('<')
            || (t.starts_with("http") && t.len() > 4)
            || t.contains(':')
        {
            continue;
        }
        return Err(
            if matches!(t.as_str(), "min" | "max" | "exactly" | "that" | "inverse" | "Self")
                || t.starts_with(|c: char| c.is_ascii_digit() || c == '"')
            {
                format!("`{t}` is not read here: a class expression here is made of names, parentheses, and, or, not, some, only and value")
            } else {
                format!("`{t}` names no entity")
            },
        );
    }
    let mut p = Parser { toks, pos: 0, b, prefixes };
    let ce = p.parse_or().ok_or_else(|| "the class expression is incomplete".to_string())?;
    if p.pos < p.toks.len() {
        return Err(format!("`{}` follows the class expression", p.toks[p.pos..].join(" ")));
    }
    Ok(ce)
}

/// The first name in single quotes outside an `<IRI>`, quotes included.
fn quoted_name(s: &str) -> Option<&str> {
    let mut in_iri = false;
    for (i, c) in s.char_indices() {
        match c {
            '<' => in_iri = true,
            '>' => in_iri = false,
            '\'' if !in_iri => {
                let end = s[i + 1..].find('\'').map_or(s.len(), |j| i + j + 2);
                return Some(&s[i..end]);
            }
            _ => {}
        }
    }
    None
}

struct Parser<'a> {
    toks: Vec<String>,
    pos: usize,
    b: &'a Build<RcStr>,
    prefixes: &'a horned_owl::curie::PrefixMapping,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&str> {
        self.toks.get(self.pos).map(|s| s.as_str())
    }
    fn next(&mut self) -> Option<String> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn parse_or(&mut self) -> Option<CE<RcStr>> {
        let mut parts = vec![self.parse_and()?];
        while self.peek() == Some("or") {
            self.next();
            parts.push(self.parse_and()?);
        }
        if parts.len() == 1 {
            Some(parts.pop().unwrap())
        } else {
            Some(CE::ObjectUnionOf(parts))
        }
    }
    fn parse_and(&mut self) -> Option<CE<RcStr>> {
        let mut parts = vec![self.parse_primary()?];
        while self.peek() == Some("and") {
            self.next();
            parts.push(self.parse_primary()?);
        }
        if parts.len() == 1 {
            Some(parts.pop().unwrap())
        } else {
            Some(CE::ObjectIntersectionOf(parts))
        }
    }
    fn parse_primary(&mut self) -> Option<CE<RcStr>> {
        let t = self.next()?;
        match t.as_str() {
            "(" => {
                let inner = self.parse_or()?;
                if self.peek() == Some(")") {
                    self.next();
                }
                Some(inner)
            }
            "not" => Some(CE::ObjectComplementOf(Box::new(self.parse_primary()?))),
            _ => {
                // `t` is a property or class name. Look ahead for some/only/value.
                match self.peek() {
                    Some("some") => {
                        self.next();
                        let filler = self.parse_primary()?;
                        Some(CE::ObjectSomeValuesFrom {
                            ope: OPE::ObjectProperty(self.b.object_property(resolve(self.prefixes, &t))),
                            bce: Box::new(filler),
                        })
                    }
                    Some("only") => {
                        self.next();
                        let filler = self.parse_primary()?;
                        Some(CE::ObjectAllValuesFrom {
                            ope: OPE::ObjectProperty(self.b.object_property(resolve(self.prefixes, &t))),
                            bce: Box::new(filler),
                        })
                    }
                    Some("value") => {
                        self.next();
                        let ind = self.next()?;
                        Some(CE::ObjectHasValue {
                            ope: OPE::ObjectProperty(self.b.object_property(resolve(self.prefixes, &t))),
                            i: Individual::Named(
                                self.b.named_individual(resolve(self.prefixes, &ind)),
                            ),
                        })
                    }
                    _ => Some(CE::Class(self.b.class(resolve(self.prefixes, &t)))),
                }
            }
        }
    }
}

/// Tokenize a Manchester class expression: parentheses, `<iri>`, and words.
fn tokenize(s: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            ' ' | '\t' | '\n' => {
                chars.next();
            }
            '(' | ')' => {
                toks.push(c.to_string());
                chars.next();
            }
            '<' => {
                let mut iri = String::from("<");
                chars.next();
                for d in chars.by_ref() {
                    iri.push(d);
                    if d == '>' {
                        break;
                    }
                }
                toks.push(iri);
            }
            _ => {
                let mut word = String::new();
                while let Some(&d) = chars.peek() {
                    if d.is_whitespace() || d == '(' || d == ')' {
                        break;
                    }
                    word.push(d);
                    chars.next();
                }
                toks.push(word);
            }
        }
    }
    toks
}

/// Resolve a Manchester token (`<iri>` or `prefix:local`) to a full IRI.
fn resolve(prefixes: &horned_owl::curie::PrefixMapping, tok: &str) -> String {
    let tok = tok.trim();
    if let Some(inner) = tok.strip_prefix('<').and_then(|t| t.strip_suffix('>')) {
        return inner.to_string();
    }
    if let Ok(expanded) = prefixes.expand_curie_string(tok) {
        return expanded;
    }
    crate::io::obo::expand_id(tok)
}

/// The IRI a document's `name` names: one with no colon is of the default prefix.
fn resolve_name(prefixes: &horned_owl::curie::PrefixMapping, name: &str) -> String {
    if name.contains(':') || name.starts_with('<') {
        return resolve(prefixes, name);
    }
    prefixes.expand_curie_string(&format!(":{name}")).unwrap_or_else(|_| resolve(prefixes, name))
}

#[cfg(test)]
mod prefix_tests {
    use super::*;

    fn axioms(text: &str) -> Result<Vec<String>> {
        let model = load(text.as_bytes(), ParserConfiguration::new(Build::new_rc()))?;
        let mut out: Vec<String> = model.ont.iter().map(|ac| format!("{ac:?}")).collect();
        out.sort();
        Ok(out)
    }

    const BODY: &str = "Ontology: <http://e.org/o>\n\
        AnnotationProperty: rdfs:label\n\
        Class: ex:A\n    Annotations: rdfs:label \"a\"\n";

    /// A prefix is declared by its name and its IRI, with an `=` between them or
    /// not and the name's colon or not, at the start or between two frames.
    #[test]
    fn a_prefix_is_declared_in_each_spelling() {
        let rdfs = "Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n";
        let plain = axioms(&format!("{rdfs}Prefix: ex: <http://e.org/>\n{BODY}")).unwrap();
        for prefix in ["ex:=<http://e.org/>", "ex=<http://e.org/>", "ex: = <http://e.org/>", "ex <http://e.org/>"] {
            assert_eq!(axioms(&format!("{rdfs}Prefix: {prefix}\n{BODY}")).unwrap(), plain, "{prefix}");
        }
        let late = "Prefix: late: <http://l.org/>\nClass: late:B\n";
        let read = axioms(&format!("Prefix: ex: <http://e.org/>\n{BODY}{late}")).unwrap();
        assert!(read.iter().any(|a| a.contains("http://l.org/B")), "{read:?}");
        // A string and a comment hold no declaration.
        let quoted = "# Prefix: ex:=<x> \"\nPrefix: ex: <http://e.org/>\n";
        let body = BODY.replace("\"a\"", "\"Prefix: ex:=<z>\"");
        let read = axioms(&format!("{quoted}{body}")).unwrap();
        assert!(read.iter().any(|a| a.contains("Prefix: ex:=<z>")), "{read:?}");
    }

    /// OWL's own namespaces have their names in a document that declares none,
    /// and no other namespace has.
    #[test]
    fn owls_own_prefixes_need_no_declaration() {
        for name in ["owl", "rdf", "rdfs", "xsd", "xml"] {
            axioms(&format!("Ontology: <http://e.org/o>\nClass: {name}:Zed\n")).unwrap();
        }
        assert!(axioms("Ontology: <http://e.org/o>\nClass: skos:Zed\n").is_err());
    }

    /// A name of the default prefix that nothing declares is refused by the name and the
    /// line it stands on.
    #[test]
    fn a_name_of_the_default_prefix_is_refused_where_it_stands() {
        for name in ["B", "Thing"] {
            let text = format!("Prefix: : <http://e.org/>\nOntology: <http://e.org/o>\nClass: A\nDataProperty: d\nClass: A\n  SubClassOf: d some {name}\n");
            let said = axioms(&text).unwrap_err().to_string();
            assert!(said.contains(&format!("line 6: `{name}` is used as a datatype")), "{said}");
        }
    }
}
