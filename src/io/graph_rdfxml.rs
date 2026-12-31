//! A constructed graph as RDF/XML: `om query --format xml`.
//!
//! A node is written once, as an element named by its type or as
//! `rdf:Description`, with a property element for each of its triples. What a
//! triple names is written inside its property element where nothing else names
//! it: a blank node that one triple names, and the members of a list whose cells
//! are such nodes. A typed node of one of [`FIRST`]'s types is announced where it
//! is first named and written in full on its own.
//!
//! The nodes that hold the document together come first: those of [`FIRST`]'s
//! types, then the ones no triple names, then what a cycle of triples leaves over.

use crate::io::jena_ttl::{prefix_map_order, About, JLiteral, JNode, JenaGraph};
use crate::owlapi_hash::{is_ncname_char, is_ncname_start};
use crate::sparql::jena_order::{java_string_hash, map_order, node_hash};
use anyhow::{bail, Result};
use std::collections::{HashMap, HashSet};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_FIRST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#first";
const RDF_REST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#rest";
const RDF_NIL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil";
const XML_LITERAL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#XMLLiteral";

/// The types whose nodes are written first, in this order.
const FIRST: [&str; 11] = [
    "http://www.w3.org/2002/07/owl#Ontology",
    "http://www.w3.org/2000/01/rdf-schema#Datatype",
    "http://www.w3.org/2000/01/rdf-schema#Class",
    "http://www.w3.org/2002/07/owl#Class",
    "http://www.w3.org/2002/07/owl#ObjectProperty",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property",
    "http://www.w3.org/2002/07/owl#DatatypeProperty",
    "http://www.w3.org/2002/07/owl#TransitiveProperty",
    "http://www.w3.org/2002/07/owl#SymmetricProperty",
    "http://www.w3.org/2002/07/owl#FunctionalProperty",
    "http://www.w3.org/2002/07/owl#InverseFunctionalProperty",
];

/// The names of the RDF namespace that stand for the syntax itself, and so for no
/// property and no type.
const SYNTAX: [&str; 12] = [
    "RDF", "Description", "li", "about", "aboutEach", "aboutEachPrefix", "ID", "nodeID", "parseType",
    "datatype", "bagID", "resource",
];

/// The prefix a namespace has where the query gives it none.
const USUAL: [(&str, &str); 7] = [
    ("rdf", RDF),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("rss", "http://purl.org/rss/1.0/"),
    ("daml", "http://www.daml.org/2001/03/daml+oil.daml#"),
    ("vcard", "http://www.w3.org/2001/vcard-rdf/3.0#"),
    ("owl", "http://www.w3.org/2002/07/owl#"),
];

/// The column past which an attribute goes on a line of its own.
const WIDTH: usize = 60;

/// A triple of the graph: a subject's place among the subjects, and the triple's
/// among that subject's.
type Id = (usize, usize);

/// The graph as RDF/XML, with the query's prefixes.
pub(crate) fn write(graph: &JenaGraph, prefixes: &[(String, String)]) -> Result<Vec<u8>> {
    let (nodes, triples): (Vec<u32>, Vec<Vec<About>>) = graph.read_back().unzip();
    let mut named = vec![0; graph.len()];
    for &(_, o) in triples.iter().flatten().filter(|(_, o)| !graph.node(*o).is_literal()) {
        named[o as usize] += 1;
    }
    let mut place = vec![None; graph.len()];
    for (i, &node) in nodes.iter().enumerate() {
        place[node as usize] = Some(i);
    }
    let writer = Writer {
        graph,
        place,
        namespaces: namespaces(graph, &triples, prefixes),
        left: triples.iter().map(Vec::len).collect(),
        written: triples.iter().map(|t| vec![false; t.len()]).collect(),
        nodes,
        triples,
        named,
        open: HashSet::new(),
        labels: HashMap::new(),
        announces: true,
        out: String::new(),
        column: 0,
        depth: 0,
    };
    writer.document()
}

struct Writer<'g> {
    graph: &'g JenaGraph,
    /// The subjects, and where each node of the graph stands among them.
    nodes: Vec<u32>,
    place: Vec<Option<usize>>,
    triples: Vec<Vec<About>>,
    written: Vec<Vec<bool>>,
    /// How many of a subject's triples are still to be written.
    left: Vec<usize>,
    /// How many triples name each node, and one more once it is written on its own.
    named: Vec<usize>,
    /// The nodes whose elements are open.
    open: HashSet<u32>,
    labels: HashMap<u32, usize>,
    /// Whether a node of one of [`FIRST`]'s types is announced where it is named.
    announces: bool,
    /// Each namespace with its prefix, in the order they are declared.
    namespaces: Vec<(String, String)>,
    out: String,
    column: usize,
    depth: usize,
}

impl<'g> Writer<'g> {
    fn document(mut self) -> Result<Vec<u8>> {
        let root = self.rdf_name("RDF");
        self.print(&format!("<{root}"));
        for (namespace, prefix) in std::mem::take(&mut self.namespaces) {
            let colon = if prefix.is_empty() { "" } else { ":" };
            self.print(&format!("\n    xmlns{colon}{prefix}={}", attribute(&namespace)?));
            self.namespaces.push((namespace, prefix));
        }
        self.print(">");
        self.depth += 1;
        self.subjects()?;
        self.depth -= 1;
        self.line();
        self.print(&format!("</{root}>"));
        self.line();
        Ok(self.out.into_bytes())
    }

    /// Every node that is written on its own.
    fn subjects(&mut self) -> Result<()> {
        let hashes: Vec<i32> = self.nodes.iter().map(|&n| self.hash(n)).collect();
        let listed = map_order(&hashes);
        let mut first: [Vec<usize>; FIRST.len()] = Default::default();
        for &i in &listed {
            let Some((_, kind)) = self.kind(self.nodes[i]) else { continue };
            let Some(rank) = FIRST.iter().position(|t| *t == kind) else { continue };
            if !(self.has_one_place(self.nodes[i]) && self.is_named(i)) {
                first[rank].push(i);
            }
        }
        for of_type in first {
            let hashes: Vec<i32> = of_type.iter().map(|&i| hashes[i]).collect();
            for i in map_order(&hashes) {
                self.on_its_own(of_type[i])?;
            }
        }
        self.announces = false;
        for &i in &listed {
            if !self.is_named(i) {
                self.on_its_own(i)?;
            }
        }
        let cyclic = self.cyclic();
        for &i in &cyclic {
            let node = self.nodes[i];
            if !self.graph.node(node).is_blank() && self.named[node as usize] > 1 {
                self.on_its_own(i)?;
            }
        }
        for &i in &cyclic {
            if !self.has_one_place(self.nodes[i]) {
                self.on_its_own(i)?;
            }
        }
        for i in cyclic.into_iter().chain(listed) {
            self.on_its_own(i)?;
        }
        Ok(())
    }

    fn on_its_own(&mut self, i: usize) -> Result<()> {
        if self.left[i] == 0 {
            return Ok(());
        }
        self.named[self.nodes[i] as usize] += 1;
        self.node(self.nodes[i], true)
    }

    /// Whether a triple names the subject at `i`, or it is written on its own.
    fn is_named(&self, i: usize) -> bool {
        self.named[self.nodes[i] as usize] > 0
    }

    fn hash(&self, node: u32) -> i32 {
        node_hash(&self.graph.node(node).name())
    }

    /// The subjects that the triples still to be written lead back to.
    fn cyclic(&self) -> Vec<usize> {
        let mut links: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        let mut met = vec![false; self.graph.len()];
        let mut in_order: Vec<u32> = Vec::new();
        for (s, about) in self.triples.iter().enumerate() {
            for (t, &(_, o)) in about.iter().enumerate() {
                if self.written[s][t] || self.graph.node(o).is_literal() {
                    continue;
                }
                for node in [self.nodes[s], o] {
                    if !std::mem::replace(&mut met[node as usize], true) {
                        in_order.push(node);
                    }
                }
                links[s].extend(self.place[o as usize]);
            }
        }
        let on_cycle = on_a_cycle(&links);
        let hashes: Vec<i32> = in_order.iter().map(|&n| self.hash(n)).collect();
        let kept: Vec<usize> = map_order(&hashes)
            .into_iter()
            .filter_map(|i| self.place[in_order[i] as usize])
            .filter(|&i| on_cycle[i])
            .collect();
        let hashes: Vec<i32> = kept.iter().map(|&i| self.hash(self.nodes[i])).collect();
        map_order(&hashes).into_iter().map(|i| kept[i]).collect()
    }

    /// A node's element, with everything that is still to be written of it.
    fn node(&mut self, node: u32, on_its_own: bool) -> Result<()> {
        self.open.insert(node);
        let name = match self.kind(node) {
            Some((id, kind)) => {
                let name = self.name(kind)?;
                self.done(id);
                if !on_its_own && self.announces && FIRST.contains(&kind) && !self.has_one_place(node) {
                    self.line();
                    self.print(&format!("<{name}"));
                    self.identify(node)?;
                    self.print("/>");
                    self.open.remove(&node);
                    return Ok(());
                }
                name
            }
            None => self.rdf_name("Description"),
        };
        let items = self.items(node);
        self.line();
        self.print(&format!("<{name}"));
        self.depth += 1;
        self.identify(node)?;
        if self.unwritten(node) == 0 {
            self.print("/>");
            self.depth -= 1;
        } else {
            self.print(">");
            for id in &items {
                self.done(*id);
            }
            let item = self.rdf_name("li");
            for id in items {
                self.property(&item, id)?;
            }
            self.properties(node)?;
            self.depth -= 1;
            self.line();
            self.print(&format!("</{name}>"));
        }
        self.open.remove(&node);
        Ok(())
    }

    /// The triples of a node that number its members from one without a gap.
    fn items(&self, node: u32) -> Vec<Id> {
        let Some(s) = self.place[node as usize] else { return Vec::new() };
        let mut numbered: HashMap<usize, Id> = HashMap::new();
        for (t, &(p, _)) in self.triples[s].iter().enumerate() {
            let number = self.graph.predicate(p).strip_prefix(RDF).and_then(|n| n.strip_prefix('_'));
            let number = number.filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok());
            if let Some(number) = number.filter(|_| !self.written[s][t]) {
                numbered.insert(number, (s, t));
            }
        }
        (1..).map_while(|number| numbered.get(&number).copied()).collect()
    }

    fn properties(&mut self, node: u32) -> Result<()> {
        let Some(s) = self.place[node as usize] else { return Ok(()) };
        for t in 0..self.triples[s].len() {
            if !self.written[s][t] {
                let name = self.name(self.graph.predicate(self.triples[s][t].0))?;
                self.property(&name, (s, t))?;
            }
        }
        Ok(())
    }

    /// The property element of a triple.
    fn property(&mut self, name: &str, id: Id) -> Result<()> {
        let object = self.triples[id.0][id.1].1;
        if let JNode::Lit(literal) = self.graph.node(object) {
            let JLiteral { lex, lang, dt } = &**literal;
            self.done(id);
            self.line();
            self.print(&format!("<{name}"));
            self.wrap();
            let text = match dt {
                Some(dt) if dt == XML_LITERAL && is_canonical_xml(lex) => {
                    let parse_type = self.rdf_attribute("parseType");
                    self.print(&format!(" {parse_type}=\"Literal\""));
                    lex.clone()
                }
                Some(dt) if lang.is_none() => {
                    let datatype = self.rdf_attribute("datatype");
                    self.print(&format!(" {datatype}="));
                    self.wrap();
                    self.print(&attribute(dt)?);
                    content(lex)?
                }
                _ => {
                    if let Some(lang) = lang {
                        self.print(&format!(" xml:lang=\"{lang}\""));
                    }
                    content(lex)?
                }
            };
            self.wrap();
            self.print(&format!(">{text}</{name}>"));
            return Ok(());
        }
        let nothing_left = self.unwritten(object) == 0;
        if (nothing_left || self.open.contains(&object)) && !(nothing_left && self.has_one_place(object)) {
            self.done(id);
            self.line();
            self.print(&format!("<{name}"));
            match self.graph.node(object) {
                JNode::Iri(iri) => {
                    let resource = self.rdf_attribute("resource");
                    self.print(&format!(" {resource}={}", attribute(iri)?));
                }
                _ => self.identify(object)?,
            }
            self.print("/>");
            return Ok(());
        }
        let cells = self.list(object);
        let in_place = cells.is_none() && self.has_one_place(object) && self.kind(object).is_none();
        self.done(id);
        self.line();
        self.print(&format!("<{name}"));
        let parse_type = self.rdf_attribute("parseType");
        if let Some(cells) = cells {
            for (first, rest) in &cells {
                self.done(*first);
                self.done(*rest);
            }
            self.print(&format!(" {parse_type}=\"Collection\">"));
            self.depth += 1;
            for ((s, t), _) in cells {
                self.node(self.triples[s][t].1, false)?;
            }
            self.depth -= 1;
        } else if in_place {
            self.print(&format!(" {parse_type}=\"Resource\">"));
            self.depth += 1;
            self.properties(object)?;
            self.depth -= 1;
        } else {
            self.print(">");
            self.line();
            self.depth += 1;
            self.node(object, false)?;
            self.depth -= 1;
        }
        self.line();
        self.print(&format!("</{name}>"));
        Ok(())
    }

    /// The `rdf:first` and `rdf:rest` triples of each cell of the list that starts
    /// at `head`, where each cell is a blank node one triple names, holds those two
    /// triples alone, and has a node for its member.
    fn list(&self, head: u32) -> Option<Vec<(Id, Id)>> {
        let mut cells = Vec::new();
        let mut met: HashSet<u32> = HashSet::new();
        let mut next = head;
        while !matches!(self.graph.node(next), JNode::Iri(iri) if **iri == *RDF_NIL) {
            if !self.has_one_place(next) || !met.insert(next) {
                return None;
            }
            let s = self.place[next as usize]?;
            let (mut first, mut rest) = (None, None);
            for (t, &(p, o)) in self.triples[s].iter().enumerate() {
                let slot = match self.graph.predicate(p) {
                    RDF_FIRST => &mut first,
                    RDF_REST => &mut rest,
                    _ => return None,
                };
                if self.written[s][t] || self.graph.node(o).is_literal() || slot.replace((s, t)).is_some() {
                    return None;
                }
            }
            cells.push((first?, rest?));
            next = self.triples[s][rest?.1].1;
        }
        (!cells.is_empty()).then_some(cells)
    }

    /// The `rdf:about` or `rdf:nodeID` a node's element has. A blank node that is
    /// written where the one triple that names it stands has neither.
    fn identify(&mut self, node: u32) -> Result<()> {
        if self.has_one_place(node) {
            return Ok(());
        }
        let written = match self.graph.node(node) {
            JNode::Iri(iri) => format!(" {}={}", self.rdf_attribute("about"), attribute(iri)?),
            _ => {
                let next = self.labels.len();
                let label = *self.labels.entry(node).or_insert(next);
                format!(" {}=\"A{label}\"", self.rdf_attribute("nodeID"))
            }
        };
        self.print(&written);
        Ok(())
    }

    /// Whether a node is a blank node that no triple names from elsewhere.
    fn has_one_place(&self, node: u32) -> bool {
        self.graph.node(node).is_blank() && self.named[node as usize] <= 1
    }

    /// The type a node's element is named by: that of its first `rdf:type` triple,
    /// where it is an IRI with a local name.
    fn kind(&self, node: u32) -> Option<(Id, &'g str)> {
        let s = self.place[node as usize]?;
        let t = self.triples[s].iter().position(|(p, _)| self.graph.predicate(*p) == RDF_TYPE)?;
        match self.graph.node(self.triples[s][t].1) {
            JNode::Iri(iri) if !matches!(split(iri), 0) && split(iri) < iri.len() => Some(((s, t), iri)),
            _ => None,
        }
    }

    fn unwritten(&self, node: u32) -> usize {
        self.place[node as usize].map_or(0, |s| self.left[s])
    }

    fn done(&mut self, (s, t): Id) {
        if !std::mem::replace(&mut self.written[s][t], true) {
            self.left[s] -= 1;
        }
    }

    /// The name of the element a property or a type is written as.
    fn name(&self, iri: &str) -> Result<String> {
        let (namespace, local) = iri.split_at(split(iri));
        if local.is_empty() {
            bail!("<{iri}> cannot be written in RDF/XML: it does not end in a name an XML element can have");
        }
        if namespace == RDF && SYNTAX.contains(&local) {
            bail!("<{iri}> cannot be written in RDF/XML: rdf:{local} is part of the syntax");
        }
        Ok(self.element(namespace, local))
    }

    fn rdf_name(&self, local: &str) -> String {
        self.element(RDF, local)
    }

    fn element(&self, namespace: &str, local: &str) -> String {
        match self.prefix(namespace) {
            "" => local.to_string(),
            prefix => format!("{prefix}:{local}"),
        }
    }

    /// An attribute of the RDF namespace. One without a prefix is in no namespace,
    /// so where the document's default is RDF's the attribute declares its own.
    fn rdf_attribute(&self, local: &str) -> String {
        match self.prefix(RDF) {
            "" => format!("xmlns:j.cook.up=\"{RDF}\" j.cook.up:{local}"),
            prefix => format!("{prefix}:{local}"),
        }
    }

    fn prefix(&self, namespace: &str) -> &str {
        self.namespaces.iter().find(|(n, _)| n == namespace).map_or("", |(_, prefix)| prefix)
    }

    fn print(&mut self, text: &str) {
        self.out.push_str(text);
        let units = |s: &str| s.encode_utf16().count();
        match text.rfind('\n') {
            Some(i) => self.column = units(&text[i + 1..]),
            None => self.column += units(text),
        }
    }

    /// Go to the column this depth starts at, on a new line where that is behind.
    fn line(&mut self) {
        let mut column = 2 * self.depth;
        if column > WIDTH {
            column = 4 + (column - 4) % WIDTH;
        }
        if column > self.column {
            self.out.push_str(&" ".repeat(column - self.column));
        } else if column > 0 || self.column > 0 {
            self.out.push('\n');
            self.out.push_str(&" ".repeat(column));
        }
        self.column = column;
    }

    /// Go to a new line if this one is long enough.
    fn wrap(&mut self) {
        if self.column > WIDTH {
            self.line();
        }
    }
}

/// The namespaces a document declares, each with its prefix: the query's, RDF's,
/// and those of the graph's properties and types. A namespace with no prefix of
/// its own is `j.0`, `j.1`, ….
fn namespaces(graph: &JenaGraph, triples: &[Vec<About>], prefixes: &[(String, String)]) -> Vec<(String, String)> {
    let mut known: Vec<(String, String)> = USUAL.map(|(p, n)| (p.to_string(), n.to_string())).to_vec();
    let mut needed: Vec<String> = Vec::new();
    let mut need = |namespace: &str| {
        if !needed.iter().any(|n| n == namespace) {
            needed.push(namespace.to_string());
        }
    };
    for (prefix, namespace) in prefix_map_order(prefixes) {
        need(&namespace);
        if is_usable(&prefix) {
            known.retain(|(p, n)| *p != prefix && *n != namespace);
            known.push((prefix, namespace));
        }
    }
    need(RDF);
    let mut met: HashSet<u32> = HashSet::new();
    let mut names = |iri: &'_ str, met: &mut HashSet<String>| {
        let namespace = &iri[..split(iri)];
        if met.insert(namespace.to_string()) {
            need(namespace);
        }
    };
    let mut seen = HashSet::new();
    for &(p, _) in triples.iter().flatten() {
        if met.insert(p) {
            names(graph.predicate(p), &mut seen);
        }
    }
    let mut kinds: HashSet<u32> = HashSet::new();
    for &(p, o) in triples.iter().flatten() {
        if let (RDF_TYPE, JNode::Iri(kind), true) = (graph.predicate(p), graph.node(o), !kinds.contains(&o)) {
            kinds.insert(o);
            names(kind, &mut seen);
        }
    }
    let by_hash = |names: &[String]| map_order(&names.iter().map(|n| java_string_hash(n)).collect::<Vec<_>>());
    let mut given: Vec<(String, String)> = Vec::new();
    let mut unnamed = 0;
    for i in by_hash(&needed) {
        let own = known.iter().find(|(_, n)| *n == needed[i]).map(|(p, _)| p.clone());
        let taken = |prefix: &str| given.iter().any(|(_, p)| p == prefix);
        let prefix = own.filter(|p| !taken(p)).unwrap_or_else(|| loop {
            let prefix = format!("j.{unnamed}");
            unnamed += 1;
            if !taken(&prefix) {
                break prefix;
            }
        });
        given.push((needed[i].clone(), prefix));
    }
    let declared: Vec<String> = given.iter().map(|(n, _)| n.clone()).collect();
    by_hash(&declared).into_iter().map(|i| given[i].clone()).collect()
}

/// Whether a document can declare a prefix as the query spells it. The ones that
/// start with `xml` belong to XML, and `j.1` and its like are the ones a document
/// makes up.
fn is_usable(prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let made_up = prefix.strip_prefix("j.").is_some_and(|n| {
        n == "cook.up" || !n.starts_with('0') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
    });
    !prefix.to_lowercase().starts_with("xml")
        && !made_up
        && prefix.starts_with(is_ncname_start)
        && prefix.chars().all(is_ncname_char)
}

/// Where an IRI divides into a namespace and a name an XML element can have; its
/// length where it ends in no such name. A `%` escape is not divided, and neither
/// is `mailto:` from all that follows it.
pub(crate) fn split(iri: &str) -> usize {
    let chars: Vec<(usize, char)> = iri.char_indices().collect();
    let Some(last) = chars.len().checked_sub(1) else { return 0 };
    let is_name = |c: char| is_ncname_char(c) && c <= '\u{FFFF}';
    let mut i = last;
    while i >= 1 && is_name(chars[i].1) {
        i -= 1;
    }
    let mut j = i + 1;
    if j > last {
        return iri.len();
    }
    if j >= 2 && chars[j - 2].1 == '%' {
        j += 1;
    }
    if chars.get(j - 1).is_some_and(|c| c.1 == '%') {
        j += 2;
    }
    chars
        .iter()
        .skip(j)
        .find(|(at, c)| is_ncname_start(*c) && *c <= '\u{FFFF}' && !(*at == 7 && iri.starts_with("mailto:")))
        .map_or(iri.len(), |(at, _)| *at)
}

/// Text as the content of an element.
fn content(text: &str) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\r' => out.push_str("&#xD;"),
            '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {
                bail!("the character U+{:04X} cannot be written in XML", c as u32)
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

/// Text as the value of an attribute, in its quotes.
fn attribute(text: &str) -> Result<String> {
    let text = content(text)?;
    let text = text.replace('\'', "&apos;").replace('\t', "&#9;").replace('\n', "&#xA;").replace('"', "&quot;");
    Ok(format!("\"{text}\""))
}

/// Which of the nodes a graph's links lead back to themselves.
fn on_a_cycle(links: &[Vec<usize>]) -> Vec<bool> {
    // Each node's number in the order it was reached, and the lowest number that
    // what it leads to gets back to.
    let mut number: Vec<Option<usize>> = vec![None; links.len()];
    let mut lowest = vec![0; links.len()];
    let mut settled = vec![false; links.len()];
    let mut cyclic = vec![false; links.len()];
    let (mut reached, mut waiting) = (0, Vec::new());
    for root in 0..links.len() {
        if number[root].is_some() {
            continue;
        }
        let mut path = vec![(root, 0)];
        while let Some((node, next)) = path.last_mut() {
            let node = *node;
            if *next == 0 {
                number[node] = Some(reached);
                lowest[node] = reached;
                reached += 1;
                waiting.push(node);
            }
            if let Some(&to) = links[node].get(*next) {
                *next += 1;
                match number[to] {
                    None => path.push((to, 0)),
                    Some(n) if !settled[to] => lowest[node] = lowest[node].min(n),
                    Some(_) => {}
                }
                cyclic[node] |= to == node;
                continue;
            }
            path.pop();
            if let Some((from, _)) = path.last() {
                lowest[*from] = lowest[*from].min(lowest[node]);
            }
            if Some(lowest[node]) == number[node] {
                let at = waiting.iter().rposition(|n| *n == node).unwrap_or(0);
                let together = waiting.split_off(at);
                for &member in &together {
                    settled[member] = true;
                    cyclic[member] |= together.len() > 1;
                }
            }
        }
    }
    cyclic
}

/// Whether text is well-formed XML content written the one way canonical XML
/// writes it, so that it can stand in a document as it is.
fn is_canonical_xml(text: &str) -> bool {
    let mut open: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        if !is_canonical_text(&rest[..at], &["&amp;", "&lt;", "&gt;", "&#xD;"], &['>', '\r']) {
            return false;
        }
        let Some(end) = rest[at..].find('>').map(|e| at + e) else { return false };
        let tag = &rest[at + 1..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            if open.pop().is_none_or(|(opened, _)| opened != name) {
                return false;
            }
            continue;
        }
        let Some((name, declared)) = canonical_tag(tag, &open) else { return false };
        open.push((name, declared));
    }
    open.is_empty() && is_canonical_text(rest, &["&amp;", "&lt;", "&gt;", "&#xD;"], &['>', '\r'])
}

fn is_canonical_text(text: &str, entities: &[&str], never: &[char]) -> bool {
    !text.contains(never)
        && content(text).is_ok()
        && text.match_indices('&').all(|(i, _)| entities.iter().any(|e| text[i..].starts_with(e)))
}

/// A start tag's name and the namespaces it declares, where it is written the
/// canonical way: declarations first, then attributes, each in order, and a
/// declaration exactly where a name first needs it.
fn canonical_tag<'t>(
    tag: &'t str,
    open: &[(&'t str, Vec<(&'t str, &'t str)>)],
) -> Option<(&'t str, Vec<(&'t str, &'t str)>)> {
    let prefix_of = |name: &'t str| name.split_once(':').map_or("", |(prefix, _)| prefix);
    let is_name = |name: &str| {
        name.split(':').count() <= 2
            && name.split(':').all(|part| part.starts_with(is_ncname_start) && part.chars().all(is_ncname_char))
    };
    let (name, mut rest) = tag.split_at(tag.find(' ').unwrap_or(tag.len()));
    let (mut declared, mut attributes) = (Vec::new(), Vec::new());
    while !rest.is_empty() {
        let (key, value) = rest.strip_prefix(' ')?.split_once("=\"")?;
        let (value, after) = value.split_once('"')?;
        if !is_canonical_text(value, &["&amp;", "&lt;", "&quot;", "&#x9;", "&#xA;", "&#xD;"], &['<', '\t', '\n', '\r']) {
            return None;
        }
        rest = after;
        match key.strip_prefix("xmlns") {
            Some("") if attributes.is_empty() => declared.push(("", value)),
            Some(prefix) if attributes.is_empty() && prefix.starts_with(':') => declared.push((&prefix[1..], value)),
            _ if is_name(key) => attributes.push(key),
            _ => return None,
        }
    }
    let in_scope = |prefix: &str| {
        open.iter().rev().flat_map(|(_, d)| d).find(|(p, _)| *p == prefix).map(|(_, namespace)| *namespace)
    };
    let namespace = |prefix: &str| {
        declared.iter().find(|(p, _)| *p == prefix).map(|(_, n)| *n).or_else(|| in_scope(prefix))
    };
    let used: Vec<&str> =
        std::iter::once(name).chain(attributes.iter().copied().filter(|a| a.contains(':'))).map(prefix_of).collect();
    let key = |a: &&'t str| {
        let (prefix, local) = a.split_once(':').unwrap_or(("", a));
        (if prefix.is_empty() { Some("") } else { namespace(prefix) }, local.to_string())
    };
    let canonical = is_name(name)
        && declared.windows(2).all(|d| d[0].0 < d[1].0)
        && declared.iter().all(|(p, n)| used.contains(p) && in_scope(p).unwrap_or("") != *n)
        && used.iter().all(|p| p.is_empty() || *p == "xml" || namespace(p).is_some())
        && attributes.windows(2).all(|a| key(&a[0]) < key(&a[1]));
    canonical.then_some((name, declared))
}
