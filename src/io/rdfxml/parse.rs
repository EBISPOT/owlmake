//! RDF/XML into statements, in the order the document completes them.
//!
//! The parse is a stack of states over the document's elements, and it hands
//! each statement to its [`Sink`] the moment the statement is complete:
//! - a node element states its type when it opens, then its property
//!   attributes;
//! - a property element with `rdf:resource` or `rdf:nodeID` states its triple
//!   when it opens; one with content states it when it closes, after every
//!   statement made inside it;
//! - a collection states each member's opening statements, then the list cell
//!   that holds the member, then the link to that cell.
//!
//! A blank node is named when it is made. `rdf:nodeID="v"` names
//! `_:genid-nodeid-v`, with every `genid` taken out of `v`. Every other blank
//! node takes `_:genid<n>` from the count it shares with the anonymous
//! individuals the reading makes (see [`super::order`]).
//!
//! A property element whose content is text states a literal however many
//! property attributes it has, and those attributes state nothing.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use rustc_hash::FxHashMap;

use super::dtd;

pub(crate) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XML_LITERAL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#XMLLiteral";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// Where the parse sends what it reads.
pub(crate) trait Sink {
    /// Whether a statement is handed over where the document states it: one whose object is
    /// an element inside it before that element's own, and a collection's cell by cell, of
    /// no stated type. Otherwise such an element's own statements come first.
    const AS_STATED: bool = false;
    /// The next value of the count blank nodes and anonymous individuals share.
    fn next_id(&mut self) -> u64;
    /// A statement whose object is a node.
    fn resource(&mut self, s: &str, p: &str, o: &str) -> Result<()>;
    /// A statement whose object is a literal.
    fn literal(&mut self, s: &str, p: &str, value: &str, lang: Option<&str>, datatype: Option<&str>) -> Result<()>;
    /// A prefix the document declares: an entity of its internal subset, or a
    /// namespace declaration (the default namespace's name is empty), in the
    /// order the document makes them.
    fn prefix(&mut self, _name: &str, _namespace: &str) {}
}

/// A [`Sink`] that goes by nodes of its own, so that a name the document gives many
/// statements is looked up once for each time the document writes it. A text it is handed
/// may be a part of the document, `'d`.
pub(crate) trait NodeSink<'d> {
    type Node: Clone;
    /// [`Sink::AS_STATED`].
    const AS_STATED: bool = false;
    /// The node of this name: an IRI, or a blank node's `_:` label. It counts as a node of
    /// the document from the first statement it is in.
    fn named(&mut self, name: &str) -> Self::Node;
    /// A blank node of the document's own, which takes the next value of the count now.
    fn unnamed(&mut self) -> Self::Node;
    fn resource(&mut self, s: &Self::Node, p: &Self::Node, o: &Self::Node) -> Result<()>;
    fn literal(
        &mut self,
        s: &Self::Node,
        p: &Self::Node,
        value: Cow<'d, str>,
        lang: Option<&Arc<str>>,
        datatype: Option<&Self::Node>,
    ) -> Result<()>;
    fn prefix(&mut self, name: &str, namespace: &str);
}

/// A [`Sink`] as one that goes by the names themselves.
pub(crate) struct ByName<'a, S>(pub &'a mut S);

impl<S: Sink> NodeSink<'_> for ByName<'_, S> {
    type Node = Rc<str>;
    const AS_STATED: bool = S::AS_STATED;

    fn named(&mut self, name: &str) -> Rc<str> {
        name.into()
    }

    fn unnamed(&mut self) -> Rc<str> {
        format!("_:genid{}", self.0.next_id()).into()
    }

    fn resource(&mut self, s: &Rc<str>, p: &Rc<str>, o: &Rc<str>) -> Result<()> {
        self.0.resource(s, p, o)
    }

    fn literal(
        &mut self,
        s: &Rc<str>,
        p: &Rc<str>,
        value: Cow<str>,
        lang: Option<&Arc<str>>,
        datatype: Option<&Rc<str>>,
    ) -> Result<()> {
        self.0.literal(s, p, &value, lang.map(|l| &**l), datatype.map(|d| &**d))
    }

    fn prefix(&mut self, name: &str, namespace: &str) {
        self.0.prefix(name, namespace)
    }
}

/// Fail where a document declares a name or a namespace that XML keeps for itself
/// (XML Names §3): `xml` names its own namespace and that one has no other name, and
/// `xmlns` and its namespace are declared by nothing. An ontology may bind them all the
/// same, and one that is written out with such a binding is a file no XML parser reads.
fn may_be_declared(prefix: &str, namespace: &str) -> Result<()> {
    let refused = match prefix {
        "xmlns" => true,
        "xml" => namespace != XML,
        _ => [XML, XMLNS].contains(&namespace),
    };
    if refused {
        let colon = if prefix.is_empty() { "" } else { ":" };
        bail!("RDF/XML: xmlns{colon}{prefix}=\"{namespace}\" is not allowed: XML keeps `xml`, `xmlns` and their namespaces for itself");
    }
    Ok(())
}

/// The node `rdf:nodeID="value"` names.
pub(crate) fn node_id(value: &str) -> String {
    if value.starts_with("_:genid-nodeid-") {
        value.to_string()
    } else {
        format!("_:genid-nodeid-{}", value.replace("genid", ""))
    }
}

/// Whether a node is a blank node: `_:` and `genid` somewhere after it.
pub(crate) fn is_blank(node: &str) -> bool {
    node.starts_with("_:") && node.contains("genid")
}

/// The names the syntax gives a meaning.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Word {
    About,
    AboutEach,
    AboutEachPrefix,
    BagId,
    Datatype,
    Description,
    Id,
    Li,
    NodeId,
    ParseType,
    Rdf,
    Resource,
    Type,
    XmlBase,
    XmlLang,
    /// Any other name in the namespace of XML itself.
    Xml,
}

impl Word {
    fn of(ns: &str, local: &str) -> Option<Word> {
        Some(match (ns, local) {
            (XML, "base") => Word::XmlBase,
            (XML, "lang") => Word::XmlLang,
            (XML, _) => Word::Xml,
            (RDF, "about") => Word::About,
            (RDF, "aboutEach") => Word::AboutEach,
            (RDF, "aboutEachPrefix") => Word::AboutEachPrefix,
            (RDF, "bagID") => Word::BagId,
            (RDF, "datatype") => Word::Datatype,
            (RDF, "Description") => Word::Description,
            (RDF, "ID") => Word::Id,
            (RDF, "li") => Word::Li,
            (RDF, "nodeID") => Word::NodeId,
            (RDF, "parseType") => Word::ParseType,
            (RDF, "RDF") => Word::Rdf,
            (RDF, "resource") => Word::Resource,
            (RDF, "type") => Word::Type,
            _ => return None,
        })
    }
}

/// The name of an element or an attribute, resolved.
struct Name<N> {
    ns: String,
    local: String,
    qname: String,
    word: Option<Word>,
    /// The node its IRI names, once a statement asks for it.
    node: OnceCell<N>,
}

/// An element as the states see it: its name, and its attributes in document
/// order without the namespace declarations.
struct Elem<'e, N> {
    name: Rc<Name<N>>,
    atts: Vec<Att<'e, N>>,
}

struct Att<'e, N> {
    name: Rc<Name<N>>,
    value: Cow<'e, str>,
}

impl<N> Elem<'_, N> {
    fn get(&self, word: Word) -> Option<&str> {
        self.atts.iter().find(|a| a.name.word == Some(word)).map(|a| &*a.value)
    }

    fn is(&self, word: Word) -> bool {
        self.name.word == Some(word)
    }
}

/// An `rdf:bagID` bag: every statement made under it is reified, and the
/// reification is the bag's next member.
struct Bag<N> {
    node: N,
    members: u64,
}

/// A node element, or the node a `parseType="Resource"` property makes.
struct Node<N> {
    subject: N,
    bag: Option<Bag<N>>,
    next_li: u64,
}

enum State<'d, N> {
    /// Before the root element.
    Start,
    /// The node elements the root holds.
    NodeList,
    /// A node element, below the property elements it holds.
    Node,
    /// The property elements of node `.0`.
    Props(usize),
    /// A property element naming its object by `rdf:resource` or `rdf:nodeID`.
    Empty,
    /// A property element holding text, or one node element.
    Value { node: usize, prop: N, reif: Option<N>, datatype: Option<N>, text: Cow<'d, str>, inner: Option<usize> },
    /// A `parseType="Literal"` property element, or one of any unknown parse type.
    XmlLiteral { node: usize, prop: N, reif: Option<N>, depth: usize, content: String, declared: HashSet<String> },
    /// A `parseType="Resource"` property element.
    Resource,
    /// A `parseType="Collection"` property element.
    Collection { node: usize, prop: N, reif: Option<N>, last: Option<N> },
}

/// The nodes of the vocabulary that the syntax itself states.
struct Vocabulary<N> {
    rdf_type: N,
    first: N,
    rest: N,
    nil: N,
    list: N,
    statement: N,
    subject: N,
    predicate: N,
    object: N,
}

/// What an element that states a base or a language stands in: where it is, and those
/// in force around it.
struct Around {
    depth: usize,
    base: Option<Rc<str>>,
    lang: Option<Arc<str>>,
}

/// The namespaces an element declares: a prefix (empty for the default namespace)
/// and what it stands for (empty to undeclare the default).
struct Scope {
    depth: usize,
    declared: Vec<(String, String)>,
}

pub(crate) struct Parser<'d, S: NodeSink<'d>> {
    sink: S,
    words: Vocabulary<S::Node>,
    states: Vec<State<'d, S::Node>>,
    nodes: Vec<Node<S::Node>>,
    base: Option<Rc<str>>,
    lang: Option<Arc<str>>,
    around: Vec<Around>,
    entities: HashMap<String, dtd::Text>,
    /// How many elements are open.
    depth: usize,
    /// The open elements that declare a namespace.
    scopes: Vec<Scope>,
    /// The names of elements and those of attributes as `scopes` resolve them.
    names: [FxHashMap<Box<[u8]>, Rc<Name<S::Node>>>; 2],
}

/// Read `document`, its relative IRIs resolved against `base` where it states no
/// `xml:base`, handing every statement to `sink`.
pub(crate) fn parse(document: &[u8], sink: &mut impl Sink, base: Option<String>) -> Result<()> {
    Parser::new(ByName(sink), base).parse(&text(document)?)
}

/// The text of a document, as [`Parser::parse`] reads it: in UTF-8, its line ends as
/// one newline, as XML requires: CRLF and a lone CR.
pub(crate) fn text(document: &[u8]) -> Result<Cow<'_, [u8]>> {
    let decoded = decode(document)?;
    Ok(if memchr::memchr(b'\r', &decoded).is_some() { Cow::Owned(normalize_line_ends(&decoded)) } else { decoded })
}

/// Whether a text is nothing but what separates elements.
fn is_space(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b' ' | b'\n' | b'\r' | b'\t'))
}

impl<'d, S: NodeSink<'d>> Parser<'d, S> {
    pub(crate) fn new(mut sink: S, base: Option<String>) -> Self {
        let mut word = |local: &str| sink.named(&format!("{RDF}{local}"));
        let words = Vocabulary {
            rdf_type: word("type"),
            first: word("first"),
            rest: word("rest"),
            nil: word("nil"),
            list: word("List"),
            // The type of a reification.
            statement: word(if S::AS_STATED { "Statement" } else { "statement" }),
            subject: word("subject"),
            predicate: word("predicate"),
            object: word("object"),
        };
        Parser {
            sink,
            words,
            states: vec![State::Start],
            nodes: Vec::new(),
            base: base.map(Rc::from),
            lang: None,
            around: Vec::new(),
            entities: HashMap::new(),
            depth: 0,
            scopes: Vec::new(),
            names: Default::default(),
        }
    }

    /// Read a document's [`text`], handing every statement to the sink.
    pub(crate) fn parse(mut self, text: &'d [u8]) -> Result<()> {
        let after = self.doctype(text)?;
        let mut reader = Reader::from_reader(&text[after..]);
        reader.config_mut().expand_empty_elements = true;
        loop {
            let event = reader.read_event().map_err(|e| anyhow!("RDF/XML parse error: {e}"))?;
            match event {
                Event::Start(e) => {
                    self.depth += 1;
                    let elem = self.element(&e)?;
                    self.open(&elem)?;
                }
                Event::End(e) => {
                    self.end(&String::from_utf8_lossy(e.name().as_ref()))?;
                    self.leave();
                }
                Event::Text(t) => match t.into_inner() {
                    Cow::Borrowed(raw) => {
                        let text = self.unescape(std::str::from_utf8(raw)?)?;
                        self.characters(text)?;
                    }
                    Cow::Owned(raw) => {
                        let text = self.unescape(std::str::from_utf8(&raw)?)?.into_owned();
                        self.characters(text.into())?;
                    }
                },
                Event::CData(c) => {
                    let text = match c.into_inner() {
                        Cow::Borrowed(raw) => std::str::from_utf8(raw)?.into(),
                        Cow::Owned(raw) => std::str::from_utf8(&raw)?.to_string().into(),
                    };
                    self.characters(text)?;
                }
                Event::DocType(_) => bail!("RDF/XML: a DOCTYPE stands where none may"),
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(())
    }

    /// Take the entities `document` declares ahead of its root element. Where the
    /// document goes on after its DOCTYPE.
    fn doctype(&mut self, document: &[u8]) -> Result<usize> {
        let Some(doctype) = dtd::doctype(document).map_err(|e| anyhow!("RDF/XML: {e}"))? else { return Ok(0) };
        for (name, text) in &doctype.declared {
            // A parameter entity serves the DOCTYPE alone.
            if !name.starts_with('%') {
                self.sink.prefix(name, text);
            }
        }
        self.entities = doctype.entities();
        Ok(doctype.end)
    }

    fn unescape<'r>(&self, raw: &'r str) -> Result<Cow<'r, str>> {
        use quick_xml::escape::{resolve_xml_entity, unescape_with};
        if memchr::memchr(b'&', raw.as_bytes()).is_none() {
            return Ok(Cow::Borrowed(raw));
        }
        let mut markup = None;
        let text = unescape_with(raw, |name| {
            resolve_xml_entity(name).or_else(|| match self.entities.get(name)? {
                dtd::Text::Characters(text) => Some(text),
                dtd::Text::Markup => {
                    markup = Some(name.to_string());
                    None
                }
            })
        });
        match markup {
            Some(name) => bail!("RDF/XML: the entity {name} stands for markup, which is not read"),
            None => text.map_err(|e| anyhow!("RDF/XML: {e}")),
        }
    }

    /// An attribute's value.
    fn value<'e>(&self, raw: Cow<'e, [u8]>) -> Result<Cow<'e, str>> {
        // It reads its tabs and newlines as spaces; a character reference to one stays
        // what it names.
        let spaced = |raw: &str| raw.replace(['\t', '\n', '\r'], " ");
        match raw {
            Cow::Borrowed(raw) => {
                let raw = std::str::from_utf8(raw)?;
                if memchr::memchr3(b'\t', b'\n', b'\r', raw.as_bytes()).is_none() {
                    return self.unescape(raw);
                }
                Ok(self.unescape(&spaced(raw))?.into_owned().into())
            }
            Cow::Owned(raw) => Ok(self.unescape(&spaced(std::str::from_utf8(&raw)?))?.into_owned().into()),
        }
    }

    /// An element with its names resolved. Its namespace declarations open a
    /// scope that its end closes.
    fn element<'e>(&mut self, e: &'e BytesStart) -> Result<Elem<'e, S::Node>> {
        let qname = e.name().into_inner();
        let mut declared = Vec::new();
        let mut raw_atts = Vec::new();
        for att in e.attributes() {
            let att = att.map_err(|err| {
                anyhow!("RDF/XML attribute of <{}>: {err}", String::from_utf8_lossy(qname))
            })?;
            let value = self.value(att.value)?;
            let key = att.key.into_inner();
            match key.strip_prefix(b"xmlns") {
                Some(b"") => declared.push((String::new(), value.into_owned())),
                Some([b':', rest @ ..]) => {
                    declared.push((String::from_utf8_lossy(rest).into_owned(), value.into_owned()))
                }
                _ => raw_atts.push((key, value)),
            }
        }
        if !declared.is_empty() {
            for (prefix, namespace) in &declared {
                may_be_declared(prefix, namespace)?;
                self.sink.prefix(prefix, namespace);
            }
            self.scopes.push(Scope { depth: self.depth, declared });
            self.names = Default::default();
        }
        let name = self.name(qname, true)?;
        let mut atts = Vec::with_capacity(raw_atts.len());
        for (key, value) in raw_atts {
            atts.push(Att { name: self.name(key, false)?, value });
        }
        Ok(Elem { name, atts })
    }

    /// The name of an element or of an attribute, as the open elements' declarations
    /// resolve it.
    fn name(&mut self, qname: &[u8], element: bool) -> Result<Rc<Name<S::Node>>> {
        if let Some(known) = self.names[usize::from(element)].get(qname) {
            return Ok(known.clone());
        }
        let text = String::from_utf8_lossy(qname).into_owned();
        let (ns, local) = self.resolved(&text, element)?;
        let word = Word::of(&ns, &local);
        let name = Rc::new(Name { ns, local, qname: text, word, node: OnceCell::new() });
        self.names[usize::from(element)].insert(qname.into(), name.clone());
        Ok(name)
    }

    /// A qualified name's namespace and local name. An unprefixed element is in
    /// the default namespace; an unprefixed attribute is in none.
    fn resolved(&self, qname: &str, element: bool) -> Result<(String, String)> {
        let (prefix, local) = match qname.split_once(':') {
            Some((prefix, local)) => (prefix, local),
            None if element => ("", qname),
            None => return Ok((String::new(), qname.to_string())),
        };
        if prefix == "xml" {
            return Ok((XML.to_string(), local.to_string()));
        }
        let bound = self.scopes.iter().rev().flat_map(|scope| scope.declared.iter().rev()).find(|(p, _)| p == prefix);
        match bound {
            Some((_, ns)) => Ok((ns.clone(), local.to_string())),
            None if prefix.is_empty() => Ok((String::new(), local.to_string())),
            None => bail!("RDF/XML: the prefix of <{qname}> ({prefix}) is not declared"),
        }
    }

    /// The node a name's IRI names.
    fn node_of(&mut self, name: &Name<S::Node>) -> S::Node {
        if let Some(node) = name.node.get() {
            return node.clone();
        }
        let node = self.sink.named(&format!("{}{}", name.ns, name.local));
        name.node.get_or_init(|| node).clone()
    }

    // -- base and language ---------------------------------------------------

    fn open(&mut self, e: &Elem<'_, S::Node>) -> Result<()> {
        let (base, lang) = (e.get(Word::XmlBase), e.get(Word::XmlLang));
        if base.is_some() || lang.is_some() {
            self.around.push(Around { depth: self.depth, base: self.base.clone(), lang: self.lang.clone() });
        }
        if let Some(value) = base {
            self.base = Some(self.resolve_against_base(value).into());
        }
        if let Some(value) = lang {
            self.lang = Some(value.into());
        }
        self.start(e)
    }

    /// Leave the innermost open element, with what it declares.
    fn leave(&mut self) {
        if let Some(around) = self.around.pop_if(|around| around.depth == self.depth) {
            (self.base, self.lang) = (around.base, around.lang);
        }
        if self.scopes.pop_if(|scope| scope.depth == self.depth).is_some() {
            self.names = Default::default();
        }
        self.depth = self.depth.saturating_sub(1);
    }

    /// The node an IRI reference names, read against the current base.
    fn resolve(&mut self, iri: &str) -> S::Node {
        if iri.is_empty() {
            // The document itself: the base without its fragment.
            let base = self.base.clone().unwrap_or_default();
            let (ns, _) = crate::owlapi_hash::iri_split(&base);
            let document = match (ns.strip_suffix('#'), base.find('#')) {
                (Some(stripped), _) => stripped,
                (None, Some(at)) => &base[..at],
                (None, None) => &base,
            };
            return self.sink.named(document);
        }
        let resolved = self.resolve_against_base(iri);
        self.sink.named(&resolved)
    }

    fn resolve_against_base<'v>(&self, value: &'v str) -> Cow<'v, str> {
        if is_blank(value) {
            return Cow::Borrowed(value);
        }
        let value = match memchr::memchr(b' ', value.as_bytes()) {
            Some(_) => Cow::Owned(value.replace(' ', "%20")),
            None => Cow::Borrowed(value),
        };
        match &self.base {
            Some(base) if scheme(&value).is_none() => Cow::Owned(uri_resolve(base, &value)),
            _ => value,
        }
    }

    // -- statements -----------------------------------------------------------

    fn resource(&mut self, s: &S::Node, p: &S::Node, o: &S::Node, reif: Option<&S::Node>) -> Result<()> {
        self.sink.resource(s, p, o)?;
        if let Some(r) = reif {
            self.reify(r, s, p)?;
            self.sink.resource(r, &self.words.object, o)?;
        }
        Ok(())
    }

    fn literal(
        &mut self,
        s: &S::Node,
        p: &S::Node,
        value: Cow<'d, str>,
        datatype: Option<&S::Node>,
        reif: Option<&S::Node>,
    ) -> Result<()> {
        let again = reif.map(|r| (r, value.clone()));
        self.sink.literal(s, p, value, self.lang.as_ref(), datatype)?;
        if let Some((r, value)) = again {
            self.reify(r, s, p)?;
            self.sink.literal(r, &self.words.object, value, self.lang.as_ref(), datatype)?;
        }
        Ok(())
    }

    /// State that `r` is the statement of `s` and `p`, whose object is left to state.
    fn reify(&mut self, r: &S::Node, s: &S::Node, p: &S::Node) -> Result<()> {
        self.sink.resource(r, &self.words.rdf_type, &self.words.statement)?;
        self.sink.resource(r, &self.words.subject, s)?;
        self.sink.resource(r, &self.words.predicate, p)
    }

    /// The bag an element's `rdf:bagID` opens, stating its type.
    fn bag(&mut self, e: &Elem<'_, S::Node>) -> Result<Option<Bag<S::Node>>> {
        let Some(id) = e.get(Word::BagId) else { return Ok(None) };
        let node = self.resolve(&format!("#{id}"));
        let class = self.sink.named(&format!("{RDF}Bag"));
        self.sink.resource(&node, &self.words.rdf_type, &class)?;
        Ok(Some(Bag { node, members: 1 }))
    }

    /// The reification of a statement made under `bag`: `id`, or a fresh node
    /// when a bag needs one and `id` is none; stated as the bag's next member.
    fn reification(&mut self, bag: &mut Option<Bag<S::Node>>, id: Option<S::Node>) -> Result<Option<S::Node>> {
        let Some(b) = bag else { return Ok(id) };
        let r = match id {
            Some(id) => id,
            None => self.sink.unnamed(),
        };
        let p = self.sink.named(&format!("{RDF}_{}", b.members));
        b.members += 1;
        self.sink.resource(&b.node, &p, &r)?;
        Ok(Some(r))
    }

    /// A node's reification for a statement a property element makes: the
    /// element's `rdf:ID`, under the node's bag.
    fn node_reification(&mut self, node: usize, e: &Elem<'_, S::Node>) -> Result<Option<S::Node>> {
        let id = e.get(Word::Id).map(|v| self.resolve(&format!("#{v}")));
        let mut bag = self.nodes[node].bag.take();
        let r = self.reification(&mut bag, id);
        self.nodes[node].bag = bag;
        r
    }

    fn property(&mut self, node: usize, e: &Elem<'_, S::Node>) -> S::Node {
        if !e.is(Word::Li) {
            return self.node_of(&e.name);
        }
        let n = &mut self.nodes[node];
        let p = format!("{RDF}_{}", n.next_li);
        n.next_li += 1;
        self.sink.named(&p)
    }

    /// The statements an element's property attributes make about `subject`.
    fn property_attributes(
        &mut self,
        subject: &S::Node,
        e: &Elem<'_, S::Node>,
        bag: &mut Option<Bag<S::Node>>,
    ) -> Result<()> {
        use Word::*;
        for a in &e.atts {
            match a.name.word {
                Some(Type) => {
                    let value = self.resolve(&a.value);
                    let r = self.reification(bag, None)?;
                    let p = self.words.rdf_type.clone();
                    self.resource(subject, &p, &value, r.as_ref())?;
                }
                Some(
                    Xml | XmlBase | XmlLang | Id | NodeId | About | Resource | ParseType | AboutEach
                    | AboutEachPrefix | BagId,
                ) => {}
                Some(Datatype | Description | Li | Rdf) | None => {
                    let r = self.reification(bag, None)?;
                    let p = self.node_of(&a.name);
                    self.literal(subject, &p, a.value.to_string().into(), None, r.as_ref())?;
                }
            }
        }
        Ok(())
    }

    // -- the states -----------------------------------------------------------

    fn top(&mut self) -> &mut State<'d, S::Node> {
        self.states.last_mut().expect("the state stack holds the document state")
    }

    /// The subject of a node element: the node it names, or one of its own.
    fn subject_of(&mut self, e: &Elem<'_, S::Node>) -> Result<S::Node> {
        let (id, about, node) = (e.get(Word::Id), e.get(Word::About), e.get(Word::NodeId));
        if id.is_some() && about.is_some() {
            bail!("RDF/XML: <{}> has both rdf:ID and rdf:about", e.name.qname);
        }
        if node.is_some() && (id.is_some() || about.is_some()) {
            bail!("RDF/XML: <{}> has rdf:nodeID with rdf:ID or rdf:about", e.name.qname);
        }
        Ok(match (id, about, node) {
            (Some(v), ..) => self.resolve(&format!("#{v}")),
            (_, Some(v), _) => self.resolve(v),
            (.., Some(v)) => self.sink.named(&node_id(v)),
            _ => self.sink.unnamed(),
        })
    }

    /// Open a node element: its type and its property attributes, of `subject`.
    fn node_element(&mut self, subject: S::Node, e: &Elem<'_, S::Node>) -> Result<usize> {
        let mut bag = self.bag(e)?;
        if !e.is(Word::Description) {
            let r = self.reification(&mut bag, None)?;
            let (p, class) = (self.words.rdf_type.clone(), self.node_of(&e.name));
            self.resource(&subject, &p, &class, r.as_ref())?;
        }
        if e.get(Word::AboutEach).is_some() || e.get(Word::AboutEachPrefix).is_some() {
            bail!("RDF/XML: rdf:aboutEach and rdf:aboutEachPrefix are not read");
        }
        self.property_attributes(&subject, e, &mut bag)?;
        self.nodes.push(Node { subject, bag, next_li: 1 });
        Ok(self.nodes.len() - 1)
    }

    fn start(&mut self, e: &Elem<'_, S::Node>) -> Result<()> {
        match self.top() {
            State::Start => {
                self.states.push(State::NodeList);
                // A root that is not rdf:RDF is itself the one node element.
                if !e.is(Word::Rdf) {
                    return self.start(e);
                }
                Ok(())
            }
            State::NodeList => {
                self.states.push(State::Node);
                let subject = self.subject_of(e)?;
                let node = self.node_element(subject, e)?;
                self.states.push(State::Props(node));
                Ok(())
            }
            State::Node => unreachable!("a node element's start opens its property list"),
            State::Props(node) => {
                let node = *node;
                self.property_element(node, e)
            }
            State::Empty => bail!("RDF/XML: <{}> inside a property element that names its object", e.name.qname),
            State::Value { text, datatype, node, prop, reif, .. } => {
                if !is_space(text) {
                    bail!("RDF/XML: <{}> after text in a property element", e.name.qname);
                }
                if datatype.is_some() {
                    bail!("RDF/XML: <{}> inside a property element with rdf:datatype", e.name.qname);
                }
                let (holder, prop, reif) = (*node, prop.clone(), reif.clone());
                self.states.push(State::Node);
                let object = self.subject_of(e)?;
                if S::AS_STATED {
                    let subject = self.nodes[holder].subject.clone();
                    self.resource(&subject, &prop, &object, reif.as_ref())?;
                }
                let inner = self.node_element(object, e)?;
                let at = self.states.len() - 2;
                if let State::Value { inner: slot, .. } = &mut self.states[at] {
                    *slot = Some(inner);
                }
                self.states.push(State::Props(inner));
                Ok(())
            }
            State::XmlLiteral { depth, content, declared, .. } => {
                let Name { ns, local, qname, .. } = &*e.name;
                content.push('<');
                content.push_str(qname);
                if local != qname && declared.insert(ns.clone()) {
                    let prefix = qname.split(':').next().unwrap_or("");
                    content.push_str(&format!(" xmlns:{prefix}=\"{ns}\""));
                }
                for a in &e.atts {
                    content.push_str(&format!(" {}=\"{}\"", a.name.qname, a.value));
                }
                content.push('>');
                *depth += 1;
                Ok(())
            }
            State::Resource => unreachable!("a parseType=Resource element's content opens its own property list"),
            State::Collection { .. } => {
                let at = self.states.len() - 1;
                self.states.push(State::Node);
                let value = self.subject_of(e)?;
                if S::AS_STATED {
                    let cell = self.sink.unnamed();
                    self.link_cell(at, &cell)?;
                    self.sink.resource(&cell, &self.words.first, &value)?;
                    let member = self.node_element(value, e)?;
                    self.states.push(State::Props(member));
                    return Ok(());
                }
                let member = self.node_element(value.clone(), e)?;
                self.states.push(State::Props(member));
                let cell = self.sink.unnamed();
                self.sink.resource(&cell, &self.words.first, &value)?;
                self.sink.resource(&cell, &self.words.rdf_type, &self.words.list)?;
                self.link_cell(at, &cell)
            }
        }
    }

    /// State `cell` as the next of the collection that state `at` holds: the rest of the
    /// last one, or the object of the property for the first.
    fn link_cell(&mut self, at: usize, cell: &S::Node) -> Result<()> {
        let State::Collection { node, prop, reif, last } = &mut self.states[at] else {
            unreachable!("a cell is made in a collection")
        };
        let (node, prop, reif, last) = (*node, prop.clone(), reif.clone(), last.replace(cell.clone()));
        match last {
            None => {
                let subject = self.nodes[node].subject.clone();
                self.resource(&subject, &prop, cell, reif.as_ref())
            }
            Some(last) => self.sink.resource(&last, &self.words.rest, cell),
        }
    }

    fn property_element(&mut self, node: usize, e: &Elem<'_, S::Node>) -> Result<()> {
        let parse_type = e.get(Word::ParseType);
        let datatype = e.get(Word::Datatype);
        if parse_type == Some("Literal") || datatype == Some(XML_LITERAL) {
            return self.xml_literal_element(node, e);
        }
        match parse_type {
            Some("Resource") => {
                let prop = self.property(node, e);
                let reif = self.node_reification(node, e)?;
                let subject = self.sink.unnamed();
                let bag = self.bag(e)?;
                let parent = self.nodes[node].subject.clone();
                self.resource(&parent, &prop, &subject, reif.as_ref())?;
                self.nodes.push(Node { subject, bag, next_li: 1 });
                let inner = self.nodes.len() - 1;
                self.states.push(State::Resource);
                self.states.push(State::Props(inner));
                Ok(())
            }
            Some("Collection") => {
                let prop = self.property(node, e);
                let reif = self.node_reification(node, e)?;
                self.states.push(State::Collection { node, prop, reif, last: None });
                Ok(())
            }
            Some(_) => self.xml_literal_element(node, e),
            None => {
                let prop = self.property(node, e);
                let reif = self.node_reification(node, e)?;
                // The object `rdf:resource` or `rdf:nodeID` names.
                let object = match (e.get(Word::Resource), e.get(Word::NodeId)) {
                    (Some(v), _) => self.resolve(v),
                    (None, Some(v)) => self.sink.named(&node_id(v)),
                    (None, None) => {
                        let datatype = datatype.map(|d| self.sink.named(d));
                        let text = Cow::Borrowed("");
                        self.states.push(State::Value { node, prop, reif, datatype, text, inner: None });
                        return Ok(());
                    }
                };
                self.states.push(State::Empty);
                let subject = self.nodes[node].subject.clone();
                self.resource(&subject, &prop, &object, reif.as_ref())?;
                let mut bag = self.bag(e)?;
                self.property_attributes(&object, e, &mut bag)
            }
        }
    }

    fn xml_literal_element(&mut self, node: usize, e: &Elem<'_, S::Node>) -> Result<()> {
        let prop = self.property(node, e);
        let reif = self.node_reification(node, e)?;
        self.states.push(State::XmlLiteral { node, prop, reif, depth: 1, content: String::new(), declared: HashSet::new() });
        Ok(())
    }

    fn end(&mut self, qname: &str) -> Result<()> {
        let Some(state) = self.states.pop() else { return Ok(()) };
        match state {
            State::Start | State::Node | State::Empty | State::Resource => Ok(()),
            // The list closes with the element that holds it.
            State::NodeList | State::Props(_) => self.end(qname),
            State::Value { node, prop, reif, datatype, text, inner } => {
                let subject = self.nodes[node].subject.clone();
                match inner {
                    Some(_) if S::AS_STATED => Ok(()),
                    Some(inner) => {
                        let object = self.nodes[inner].subject.clone();
                        self.resource(&subject, &prop, &object, reif.as_ref())
                    }
                    None => self.literal(&subject, &prop, text, datatype.as_ref(), reif.as_ref()),
                }
            }
            State::XmlLiteral { node, prop, reif, depth, mut content, declared } => {
                if depth == 1 {
                    let subject = self.nodes[node].subject.clone();
                    let datatype = self.sink.named(XML_LITERAL);
                    self.literal(&subject, &prop, content.into(), Some(&datatype), reif.as_ref())
                } else {
                    content.push_str("</");
                    content.push_str(qname);
                    content.push('>');
                    self.states.push(State::XmlLiteral { node, prop, reif, depth: depth - 1, content, declared });
                    Ok(())
                }
            }
            State::Collection { node, prop, reif, last } => match last {
                None => {
                    let (subject, nil) = (self.nodes[node].subject.clone(), self.words.nil.clone());
                    self.resource(&subject, &prop, &nil, reif.as_ref())
                }
                Some(last) => self.sink.resource(&last, &self.words.rest, &self.words.nil),
            },
        }
    }

    fn characters(&mut self, text: Cow<'d, str>) -> Result<()> {
        match self.states.last_mut() {
            None => Ok(()),
            Some(State::Value { inner: None, text: t, .. }) => {
                if t.is_empty() {
                    *t = text;
                } else {
                    t.to_mut().push_str(&text);
                }
                Ok(())
            }
            Some(State::XmlLiteral { content, .. }) => {
                escape_xml(&text, content);
                Ok(())
            }
            Some(State::Empty) => bail!("RDF/XML: text inside a property element that names its object"),
            Some(_) if is_space(&text) => Ok(()),
            Some(_) => bail!("RDF/XML: unexpected text {:?}", text.trim()),
        }
    }
}

/// A document that says it is UTF-8, as it is or with `�` for what is none
/// ([`crate::io::text`]).
fn as_utf8(bytes: &[u8]) -> Cow<'_, [u8]> {
    match std::str::from_utf8(bytes) {
        Ok(_) => Cow::Borrowed(bytes),
        Err(_) => Cow::Owned(crate::io::document_text(bytes.to_vec()).into_bytes()),
    }
}

/// The document as UTF-8. A byte-order mark says UTF-8 or UTF-16; otherwise
/// the XML declaration's `encoding` does, UTF-8 when it names none. ISO-8859-1
/// and US-ASCII are read as well; any other encoding is refused.
fn decode(bytes: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>> {
    use std::borrow::Cow;
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return Ok(as_utf8(rest));
    }
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| -> Result<Cow<'_, [u8]>> {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| unit([c[0], c[1]])).collect();
        let text = String::from_utf16(&units).map_err(|e| anyhow!("RDF/XML: not UTF-16: {e}"))?;
        Ok(Cow::Owned(text.into_bytes()))
    };
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return utf16(rest, u16::from_be_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return utf16(rest, u16::from_le_bytes);
    }
    let declaration = match bytes.strip_prefix(b"<?xml") {
        Some(rest) => {
            let end = rest.windows(2).position(|w| w == b"?>").unwrap_or(0);
            String::from_utf8_lossy(&rest[..end]).into_owned()
        }
        None => String::new(),
    };
    let encoding = declaration.split_once("encoding").and_then(|(_, rest)| {
        let rest = rest.trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        rest[1..].split(quote).next().map(str::to_ascii_lowercase)
    });
    match encoding.as_deref() {
        None | Some("utf-8" | "utf8") => Ok(as_utf8(bytes)),
        Some("iso-8859-1" | "iso8859-1" | "iso_8859-1" | "latin1" | "l1" | "us-ascii" | "ascii") => {
            if bytes.is_ascii() {
                return Ok(Cow::Borrowed(bytes));
            }
            Ok(Cow::Owned(bytes.iter().map(|&b| char::from(b)).collect::<String>().into_bytes()))
        }
        Some(other) => bail!("RDF/XML: the document's encoding, {other}, is not one this reader reads"),
    }
}

fn normalize_line_ends(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            out.push(b'\n');
            if bytes.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    out
}

/// Text of an XML literal: `<`, `>`, `"`, `&` and `'` as named references.
fn escape_xml(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
}

/// The parts of a hierarchical URI reference.
#[derive(Clone, Default)]
struct UriParts {
    scheme: Option<String>,
    authority: Option<String>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
    opaque: bool,
}

/// The scheme of a URI reference, which [`uri_resolve`] leaves as it is where it has one.
fn scheme(reference: &str) -> Option<&str> {
    let scheme = &reference[..memchr::memchr2(b':', b'#', reference.as_bytes())?];
    let valid = reference.as_bytes()[scheme.len()] == b':'
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    valid.then_some(scheme)
}

fn uri_parts(s: &str) -> UriParts {
    let mut p = UriParts::default();
    let mut rest = s;
    if let Some(i) = rest.find('#') {
        p.fragment = Some(rest[i + 1..].to_string());
        rest = &rest[..i];
    }
    if let Some(scheme) = scheme(s) {
        p.scheme = Some(scheme.to_string());
        rest = &rest[scheme.len() + 1..];
        if !rest.starts_with('/') {
            p.opaque = true;
            p.path = rest.to_string();
            return p;
        }
    }
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?']).unwrap_or(after.len());
        p.authority = Some(after[..end].to_string());
        rest = &after[end..];
    }
    if let Some(i) = rest.find('?') {
        p.query = Some(rest[i + 1..].to_string());
        rest = &rest[..i];
    }
    p.path = rest.to_string();
    p
}

fn uri_string(p: &UriParts) -> String {
    let mut s = String::new();
    if let Some(scheme) = &p.scheme {
        s.push_str(scheme);
        s.push(':');
    }
    if let Some(a) = &p.authority {
        s.push_str("//");
        s.push_str(a);
    }
    s.push_str(&p.path);
    if let Some(q) = &p.query {
        s.push('?');
        s.push_str(q);
    }
    if let Some(f) = &p.fragment {
        s.push('#');
        s.push_str(f);
    }
    s
}

/// `reference` read against `base`, by the rules of RFC 2396 section 5.2:
/// an opaque reference or base gives the reference; a lone fragment replaces
/// the base's; a reference with a scheme stands; otherwise the base's scheme
/// and authority with the reference's path merged into the base's.
pub(crate) fn uri_resolve(base: &str, reference: &str) -> String {
    let b = uri_parts(base);
    let c = uri_parts(reference);
    if c.opaque || b.opaque {
        return reference.to_string();
    }
    if c.scheme.is_none() && c.authority.is_none() && c.path.is_empty() && c.fragment.is_some() && c.query.is_none() {
        if b.fragment.is_some() && b.fragment == c.fragment {
            return base.to_string();
        }
        let mut r = b.clone();
        r.fragment = c.fragment;
        return uri_string(&r);
    }
    if c.scheme.is_some() {
        return reference.to_string();
    }
    let mut r = UriParts { scheme: b.scheme.clone(), query: c.query.clone(), fragment: c.fragment.clone(), ..Default::default() };
    if c.authority.is_none() {
        r.authority = b.authority.clone();
        if c.path.starts_with('/') {
            r.path = c.path.clone();
        } else {
            r.path = resolve_path(&b.path, &c.path, b.scheme.is_some());
        }
    } else {
        r.authority = c.authority.clone();
        r.path = c.path.clone();
    }
    uri_string(&r)
}

fn resolve_path(base: &str, child: &str, absolute: bool) -> String {
    let i = base.rfind('/');
    let path = if child.is_empty() {
        match i {
            Some(i) => base[..=i].to_string(),
            None => String::new(),
        }
    } else {
        match i {
            Some(i) => format!("{}{child}", &base[..=i]),
            None if !absolute => child.to_string(),
            None => format!("/{child}"),
        }
    };
    normalize_path(&path)
}

/// A path with its `.` segments removed and each `..` taking the segment
/// before it, when there is one that is not itself `..`.
fn normalize_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let body = if absolute { &path[1..] } else { path };
    let segments: Vec<&str> = body.split('/').collect();
    let mut out: Vec<&str> = Vec::new();
    let last = segments.len().saturating_sub(1);
    let mut trailing_slash = false;
    for (k, seg) in segments.iter().enumerate() {
        match *seg {
            "." => {
                if k == last {
                    trailing_slash = true;
                }
            }
            ".." => {
                if out.last().is_some_and(|s| *s != "..") {
                    out.pop();
                    if k == last {
                        trailing_slash = true;
                    }
                } else {
                    out.push("..");
                }
            }
            s => out.push(s),
        }
    }
    let mut s = if absolute { String::from("/") } else { String::new() };
    s.push_str(&out.join("/"));
    if trailing_slash && !s.ends_with('/') {
        s.push('/');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Record {
        next: u64,
        lines: Vec<String>,
    }

    impl Sink for Record {
        fn next_id(&mut self) -> u64 {
            self.next += 1;
            2_147_483_647 + self.next
        }
        fn resource(&mut self, s: &str, p: &str, o: &str) -> Result<()> {
            self.lines.push(format!("{s} {p} {o}"));
            Ok(())
        }
        fn literal(&mut self, s: &str, p: &str, v: &str, lang: Option<&str>, dt: Option<&str>) -> Result<()> {
            self.lines.push(format!("{s} {p} {v:?} {lang:?} {dt:?}"));
            Ok(())
        }
    }

    fn read(doc: &str) -> Vec<String> {
        read_bytes(doc.as_bytes())
    }

    fn read_bytes(doc: &[u8]) -> Vec<String> {
        let mut r = Record::default();
        parse(doc, &mut r, Some("http://example.org/doc".into())).unwrap();
        r.lines
    }

    const HEAD: &str = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:x="http://x/">"#;

    #[test]
    fn a_nested_node_is_linked_after_its_own_statements() {
        let doc = format!(r#"{HEAD}<x:A rdf:about="http://x/a"><x:p><x:B><x:q>v</x:q></x:B></x:p></x:A></rdf:RDF>"#);
        assert_eq!(
            read(&doc),
            [
                "http://x/a http://www.w3.org/1999/02/22-rdf-syntax-ns#type http://x/A",
                "_:genid2147483648 http://www.w3.org/1999/02/22-rdf-syntax-ns#type http://x/B",
                "_:genid2147483648 http://x/q \"v\" None None",
                "http://x/a http://x/p _:genid2147483648",
            ]
        );
    }

    #[test]
    fn a_collection_member_comes_before_its_cell() {
        let doc = format!(
            r#"{HEAD}<rdf:Description rdf:about="http://x/a"><x:l rdf:parseType="Collection"><rdf:Description/><rdf:Description rdf:nodeID="genid7"/></x:l></rdf:Description></rdf:RDF>"#
        );
        assert_eq!(
            read(&doc),
            [
                "_:genid2147483649 http://www.w3.org/1999/02/22-rdf-syntax-ns#first _:genid2147483648",
                "_:genid2147483649 http://www.w3.org/1999/02/22-rdf-syntax-ns#type http://www.w3.org/1999/02/22-rdf-syntax-ns#List",
                "http://x/a http://x/l _:genid2147483649",
                "_:genid2147483650 http://www.w3.org/1999/02/22-rdf-syntax-ns#first _:genid-nodeid-7",
                "_:genid2147483650 http://www.w3.org/1999/02/22-rdf-syntax-ns#type http://www.w3.org/1999/02/22-rdf-syntax-ns#List",
                "_:genid2147483649 http://www.w3.org/1999/02/22-rdf-syntax-ns#rest _:genid2147483650",
                "_:genid2147483650 http://www.w3.org/1999/02/22-rdf-syntax-ns#rest http://www.w3.org/1999/02/22-rdf-syntax-ns#nil",
            ]
        );
    }

    #[test]
    fn rdf_id_resolves_against_the_base_and_reifies() {
        let doc = format!(r##"{HEAD}<rdf:Description rdf:ID="a"><x:p rdf:ID="s" rdf:resource="#b"/></rdf:Description></rdf:RDF>"##);
        assert_eq!(
            read(&doc),
            [
                "http://example.org/doc#a http://x/p http://example.org/doc#b",
                "http://example.org/doc#s http://www.w3.org/1999/02/22-rdf-syntax-ns#type http://www.w3.org/1999/02/22-rdf-syntax-ns#statement",
                "http://example.org/doc#s http://www.w3.org/1999/02/22-rdf-syntax-ns#subject http://example.org/doc#a",
                "http://example.org/doc#s http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate http://x/p",
                "http://example.org/doc#s http://www.w3.org/1999/02/22-rdf-syntax-ns#object http://example.org/doc#b",
            ]
        );
    }

    #[test]
    fn entities_language_and_line_ends() {
        let doc = format!(
            "<?xml version=\"1.0\"?>\r\n<!DOCTYPE rdf:RDF [<!ENTITY x 'http://x/'>]>\r\n{HEAD}<rdf:Description rdf:about=\"&x;a\" xml:lang=\"en\"><x:p>one\r\ntwo</x:p><x:q rdf:datatype=\"&x;t\">3</x:q></rdf:Description></rdf:RDF>"
        );
        assert_eq!(
            read(&doc),
            ["http://x/a http://x/p \"one\\ntwo\" Some(\"en\") None", "http://x/a http://x/q \"3\" Some(\"en\") Some(\"http://x/t\")"]
        );
    }

    /// A namespace declaration reads its entity references as any attribute
    /// does, and an element's own declarations are in scope for its name and
    /// its content only.
    #[test]
    fn namespaces_declared_through_entities_and_on_inner_elements() {
        let doc = r#"<!DOCTYPE rdf:RDF [<!ENTITY food "http://example.org/food#">]>
<rdf:RDF xmlns="&food;" xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <Fish rdf:about="&food;cod" xmlns:t="http://example.org/taste#"><t:is rdf:resource="&food;bland"/></Fish>
  <Fish xmlns="http://example.org/other#" rdf:about="&food;hake"/>
  <Fish rdf:about="&food;ling"/>
</rdf:RDF>"#;
        assert_eq!(
            read(doc),
            [
                "http://example.org/food#cod http://www.w3.org/1999/02/22-rdf-syntax-ns#type http://example.org/food#Fish",
                "http://example.org/food#cod http://example.org/taste#is http://example.org/food#bland",
                "http://example.org/food#hake http://www.w3.org/1999/02/22-rdf-syntax-ns#type http://example.org/other#Fish",
                "http://example.org/food#ling http://www.w3.org/1999/02/22-rdf-syntax-ns#type http://example.org/food#Fish",
            ]
        );
    }

    #[test]
    fn a_document_in_latin_1_or_utf_16() {
        let latin1 = b"<?xml version='1.0' encoding='ISO-8859-1'?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:x=\"http://x/\"><rdf:Description rdf:about=\"http://x/a\"><x:p>caf\xE9</x:p></rdf:Description></rdf:RDF>";
        let mut r = Record::default();
        parse(latin1, &mut r, None).unwrap();
        assert_eq!(r.lines, ["http://x/a http://x/p \"caf\u{e9}\" None None"]);

        let text = format!("{HEAD}<rdf:Description rdf:about=\"http://x/a\"><x:p>caf\u{e9}</x:p></rdf:Description></rdf:RDF>");
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(read_bytes(&utf16), r.lines);

        let other = b"<?xml version='1.0' encoding='Shift_JIS'?><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/>";
        assert!(parse(other, &mut Record::default(), None).is_err());
    }

    #[test]
    fn property_attributes_on_an_element_with_content_state_nothing() {
        let doc = format!(r#"{HEAD}<rdf:Description rdf:about="http://x/a"><x:p x:q="1"/></rdf:Description></rdf:RDF>"#);
        assert_eq!(read(&doc), ["http://x/a http://x/p \"\" None None"]);
    }

    #[test]
    fn relative_references() {
        assert_eq!(uri_resolve("http://a/b/c/d;p?q", "g"), "http://a/b/c/g");
        assert_eq!(uri_resolve("http://a/b/c/d;p?q", "../g"), "http://a/b/g");
        assert_eq!(uri_resolve("http://a/b/c/d;p?q", "#s"), "http://a/b/c/d;p?q#s");
        assert_eq!(uri_resolve("http://a/b/c/d;p?q", "/g"), "http://a/g");
        assert_eq!(uri_resolve("http://a/b/c/d;p?q", "http://x/y"), "http://x/y");
        assert_eq!(uri_resolve("http://a/b/c/d;p?q", "./"), "http://a/b/c/");
        assert_eq!(uri_resolve("urn:x:y", "#s"), "#s");
    }
}
