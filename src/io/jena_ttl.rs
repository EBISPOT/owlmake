//! The pretty Turtle layout a CONSTRUCT's graph is written in.
//!
//! Two commands write constructed graphs as Turtle and each has its own layout,
//! kept here as a [`Dialect`]:
//!
//! * [`Dialect::Query`] — `om query --format ttl` (MONDO's `mirror-hgnc`):
//!   prefixes in the writer's sixteen-bucket map order, aligned to column 15,
//!   ` ;` between predicates;
//! * [`Dialect::Arq`] — `om arq` writing its default CONSTRUCT output (MONDO's
//!   `mirror-ncbigene`): prefixes declared by `PREFIX`, sorted and aligned past the
//!   longest name, `;` flush against the object;
//! * [`Dialect::EarlyArq`] — `om arq` in a build that follows an ODK before 1.7: as
//!   [`Dialect::Arq`], with its prefixes declared by `@prefix`.
//!
//! All cluster a subject's triples with the predicates column-aligned,
//! `rdf:type` first as `a`, RDF/RDFS predicates next, the rest in IRI order.
//! They read the subjects back in the order their graph does: the first by its slots (see
//! [`crate::sparql::jena_order`]), the second from the last one stated to the first, and the
//! third by its slots from the last to the first.

use crate::sparql::jena_order as jo;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_NS: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS_NS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const RDF_FIRST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#first";
const RDF_REST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#rest";
const RDF_NIL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil";
const LONG_SUBJECT: isize = 20;
const LONG_PREDICATE: isize = 30;
const INDENT_PREDICATE: isize = 8;
const INDENT_OBJECT: isize = 8;
const MIN_PREDICATE: isize = 6;
const GAP_P_O: usize = 2;
const GAP_S_P: usize = 2;
const PREFIX_IRI: isize = 15;

/// Which command's layout to write. See the module doc.
#[derive(Clone, Copy, PartialEq)]
pub enum Dialect {
    Query,
    Arq,
    EarlyArq,
}

/// A node in a constructed graph: an IRI, a blank node by label, or a literal
/// reduced to lexical form, language and datatype (`dt: None` for a plain
/// string — an explicit `xsd:string` is the same literal and is folded to it on
/// construction).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum JNode {
    Iri(String),
    Bnode(String),
    Lit { lex: String, lang: Option<String>, dt: Option<String> },
}

/// A constructed graph replayed the way the writer lays it out: subjects in the
/// order they gained their first triple, each subject's triples in insertion
/// order, duplicates dropped on arrival.
#[derive(Default)]
pub struct JenaGraph {
    subjects: Vec<JNode>,
    clusters: std::collections::HashMap<JNode, Vec<(String, JNode)>>,
    seen: std::collections::HashSet<(JNode, String, JNode)>,
}

impl JenaGraph {
    pub fn add(&mut self, s: JNode, p: &str, o: JNode) {
        if self.seen.insert((s.clone(), p.to_string(), o.clone())) {
            self.add_new(s, p, o);
        }
    }

    /// [`Self::add`] of a triple the graph is known not to have.
    pub fn add_new(&mut self, s: JNode, p: &str, o: JNode) {
        match self.clusters.entry(s.clone()) {
            std::collections::hash_map::Entry::Vacant(e) => {
                self.subjects.push(s);
                e.insert(vec![(p.to_string(), o)]);
            }
            std::collections::hash_map::Entry::Occupied(mut e) => {
                e.get_mut().push((p.to_string(), o));
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.subjects.is_empty()
    }

    /// Each subject with its triples, in the order a query's graph is read back in.
    pub(crate) fn read_back(&self) -> Vec<(&JNode, Vec<&(String, JNode)>)> {
        subject_order(self, Dialect::Query)
            .into_iter()
            .map(|subject| (subject, bunch_iter(self, subject, Dialect::Query)))
            .collect()
    }
}

/// The prefix declarations in the order the writer's own prefix map yields them. They
/// come to it by way of the query's map and the graph's ([`jo::shared_map_order`]), and
/// it hands them back in the order of [`jo::map_order`].
pub(crate) fn prefix_map_order(pairs: &[(String, String)]) -> Vec<(String, String)> {
    use jo::java_string_hash;
    // Re-declaring a prefix keeps its position and takes the last namespace.
    let mut keys: Vec<String> = Vec::new();
    let mut vals: std::collections::HashMap<String, String> = Default::default();
    for (k, v) in pairs {
        if vals.insert(k.clone(), v.clone()).is_none() {
            keys.push(k.clone());
        }
    }
    for order in [jo::shared_map_order, jo::shared_map_order, jo::map_order] {
        let hashes: Vec<i32> = keys.iter().map(|k| java_string_hash(k)).collect();
        keys = order(&hashes).into_iter().map(|i| std::mem::take(&mut keys[i])).collect();
    }
    keys.into_iter().map(|k| (k.clone(), vals[&k].clone())).collect()
}

/// Character classes of a prefixed name.
fn is_pn_chars_base(c: char) -> bool {
    matches!(c,
        'A'..='Z' | 'a'..='z'
        | '\u{00C0}'..='\u{00D6}' | '\u{00D8}'..='\u{00F6}' | '\u{00F8}'..='\u{02FF}'
        | '\u{0370}'..='\u{037D}' | '\u{037F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
        | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
        | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
}
pub(crate) fn is_pn_chars_u(c: char) -> bool {
    is_pn_chars_base(c) || c == '_'
}
pub(crate) fn is_pn_chars(c: char) -> bool {
    is_pn_chars_u(c)
        || c == '-'
        || c.is_ascii_digit()
        || c == '\u{00B7}'
        || ('\u{0300}'..='\u{036F}').contains(&c)
        || ('\u{203F}'..='\u{2040}').contains(&c)
}

/// The characters of a name between its first and its last. A name of one or two
/// characters has none.
fn between_ends(chars: &[char]) -> &[char] {
    chars.get(1..chars.len().saturating_sub(1)).unwrap_or_default()
}

/// Whether a local name can follow `prefix:` in this layout.
fn safe_local(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return true;
    }
    let first = chars[0];
    if !(is_pn_chars_u(first) || first.is_ascii_digit() || first == ':') {
        return false;
    }
    let last = chars[chars.len() - 1];
    if chars.len() > 1 && !(is_pn_chars(last) || last == ':') {
        return false;
    }
    between_ends(&chars).iter().all(|&c| is_pn_chars(c) || c == '.' || c == ':')
}

/// Whether a prefix name is usable in this layout.
fn safe_prefix(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return true;
    }
    if !is_pn_chars_base(chars[0]) {
        return false;
    }
    let last = chars[chars.len() - 1];
    if chars.len() > 1 && !is_pn_chars(last) {
        return false;
    }
    between_ends(&chars).iter().all(|&c| is_pn_chars(c) || c == '.')
}

/// An IRI as this layout prints it: `prefix:local` where a declared namespace
/// shortens it and both halves are legal, `<iri>` otherwise.
///
/// The namespace up to the last `#`, or the last `/` where there is none, is
/// looked for first. Where it is not declared, the first of `prefixes` whose
/// namespace the IRI starts with is taken, however short: a namespace need not
/// end at `#` or `/`, so `MONDO_1011580` under `MONDO: …/MONDO_` prints as
/// `MONDO:1011580`.
fn pretty_iri(uri: &str, prefixes: &[(String, String)]) -> String {
    let splits = |namespace: &str| {
        uri.strip_prefix(namespace).filter(|local| !local.contains(['/', '#']))
    };
    let own = uri.rfind('#').or_else(|| uri.rfind('/')).map(|at| &uri[..=at]);
    let chosen = prefixes
        .iter()
        .rfind(|(_, namespace)| Some(namespace.as_str()) == own)
        .or_else(|| prefixes.iter().find(|(_, namespace)| splits(namespace).is_some()));
    if let Some((prefix, local)) = chosen.and_then(|(p, namespace)| Some((p, splits(namespace)?))) {
        if safe_prefix(prefix) && safe_local(local) {
            return format!("{prefix}:{local}");
        }
    }
    format!("<{uri}>")
}

/// The text of a literal between its quotes.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{000C}' => out.push_str("\\f"),
            _ => out.push(c),
        }
    }
    out
}

/// A literal as this layout prints it.
fn pretty_literal(
    lex: &str,
    lang: &Option<String>,
    dt: &Option<String>,
    prefixes: &[(String, String)],
) -> String {
    if let Some(l) = lang {
        return format!("\"{}\"@{l}", esc(lex));
    }
    let Some(dt) = dt else { return format!("\"{}\"", esc(lex)) };
    let bare = match dt.as_str() {
        "http://www.w3.org/2001/XMLSchema#integer" => valid_integer(lex),
        "http://www.w3.org/2001/XMLSchema#decimal" => valid_decimal(lex),
        "http://www.w3.org/2001/XMLSchema#double" => valid_double(lex),
        "http://www.w3.org/2001/XMLSchema#boolean" => lex == "true" || lex == "false",
        _ => false,
    };
    if bare {
        return lex.to_string();
    }
    format!("\"{}\"^^{}", esc(lex), pretty_iri(dt, prefixes))
}

fn valid_integer(lex: &str) -> bool {
    let d = lex.strip_prefix(['+', '-']).unwrap_or(lex);
    !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())
}
fn valid_decimal(lex: &str) -> bool {
    let d = lex.strip_prefix(['+', '-']).unwrap_or(lex);
    let Some((a, b)) = d.split_once('.') else { return false };
    a.bytes().all(|c| c.is_ascii_digit())
        && !b.is_empty()
        && b.bytes().all(|c| c.is_ascii_digit())
}
fn valid_double(lex: &str) -> bool {
    let d = lex.strip_prefix(['+', '-']).unwrap_or(lex);
    let (mantissa, exp) = match d.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (d, None),
    };
    let Some(e) = exp else { return false };
    let e = e.strip_prefix(['+', '-']).unwrap_or(e);
    if e.is_empty() || !e.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let (a, b) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    (!a.is_empty() || !b.is_empty())
        && a.bytes().all(|c| c.is_ascii_digit())
        && b.bytes().all(|c| c.is_ascii_digit())
}

/// A predicate's sort class: `rdf:type` first, the RDF and RDFS namespaces
/// next, everything else last; ties break on the IRI's UTF-16 code units.
fn predicate_order(a: &str, b: &str) -> std::cmp::Ordering {
    let class = |p: &str| -> u8 {
        if p == RDF_TYPE {
            0
        } else if p.starts_with(RDF_NS) || p.starts_with(RDFS_NS) {
            1
        } else {
            2
        }
    };
    class(a).cmp(&class(b)).then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}

/// The writer's running line state: everything appends through it so the
/// column arithmetic (alignment, indents) lives in one place.
struct Out {
    buf: String,
    col: isize,
    indent: isize,
}

impl Out {
    fn new() -> Out {
        Out { buf: String::new(), col: 0, indent: 0 }
    }
    /// Text goes at the indent or after it: a line that has not got that far is
    /// padded up to it.
    fn print(&mut self, s: &str) {
        self.pad_to(0);
        self.buf.push_str(s);
        self.col += s.chars().count() as isize;
    }
    fn println(&mut self) {
        self.buf.push('\n');
        self.col = 0;
    }
    /// Pad with spaces to column `indent + col` (no-op when already past it).
    fn pad_to(&mut self, col: isize) {
        while self.col < self.indent + col {
            self.buf.push(' ');
            self.col += 1;
        }
    }
    fn gap(&mut self, n: usize) {
        for _ in 0..n {
            self.print(" ");
        }
    }
}

/// A node's name, by which the graph finds its place.
fn node_name(n: &JNode) -> &str {
    match n {
        JNode::Iri(name) | JNode::Bnode(name) => name,
        JNode::Lit { .. } => unreachable!("a literal is never a subject"),
    }
}

/// The subjects of a graph in the order they are read back in: by slot in the query layout,
/// from the last slot in the early arq layout, and the last one in first in the arq layout.
fn subject_order(graph: &JenaGraph, dialect: Dialect) -> Vec<&JNode> {
    if dialect == Dialect::Arq {
        return graph.subjects.iter().rev().collect();
    }
    let hashes: Vec<Option<i32>> = graph.subjects.iter().map(|s| Some(jo::node_hash(node_name(s)))).collect();
    let mut order = jo::bunch_map_order(&hashes);
    if dialect == Dialect::EarlyArq {
        order.reverse();
    }
    order.into_iter().map(|i| &graph.subjects[i]).collect()
}

/// One subject's triples in the order its bunch reads back: reversed while it is small, and
/// then by slot in the query layout, and from the last slot in the early arq layout. In the
/// arq layout a bunch that outgrows its array is put in another as it reads back, so that its
/// first triples come last and in their order.
fn bunch_iter<'g>(graph: &'g JenaGraph, subject: &JNode, dialect: Dialect) -> Vec<&'g (String, JNode)> {
    /// The most triples the array of the arq layout holds.
    const ARRAY: usize = 16;
    let Some(cluster) = graph.clusters.get(subject) else { return Vec::new() };
    if dialect == Dialect::Arq && cluster.len() > ARRAY {
        return cluster[ARRAY..].iter().rev().chain(&cluster[..ARRAY]).collect();
    }
    if dialect == Dialect::Arq || cluster.len() < 10 {
        return cluster.iter().rev().collect();
    }
    let sh = jo::node_hash(node_name(subject));
    let th: Vec<Option<i32>> = cluster
        .iter()
        .map(|(p, o)| {
            let oh = match o {
                JNode::Iri(_) | JNode::Bnode(_) => Some(jo::node_hash(node_name(o))),
                JNode::Lit { lex, lang, dt } => crate::sparql::literal_value_hash(
                    lex,
                    dt.as_deref().unwrap_or("http://www.w3.org/2001/XMLSchema#string"),
                    lang.is_some(),
                ),
            };
            oh.map(|oh| jo::triple_hash(sh, jo::node_hash(p), oh))
        })
        .collect();
    let mut order = jo::bunch_order(&th);
    if dialect == Dialect::EarlyArq {
        order.reverse();
    }
    // A value that has no hash has no slot, and comes after those that have one.
    order.extend((0..th.len()).filter(|&i| th[i].is_none()));
    order.into_iter().map(|i| &cluster[i]).collect()
}

/// A graph as N-Triples, in the order it is read back in. A blank node keeps its
/// name.
pub fn write_ntriples(graph: &JenaGraph) -> Vec<u8> {
    let node = |n: &JNode| match n {
        JNode::Iri(iri) => format!("<{iri}>"),
        JNode::Bnode(name) => format!("_:{name}"),
        JNode::Lit { lex, lang: Some(lang), .. } => format!("\"{}\"@{lang}", esc(lex)),
        JNode::Lit { lex, dt: Some(dt), .. } => format!("\"{}\"^^<{dt}>", esc(lex)),
        JNode::Lit { lex, .. } => format!("\"{}\"", esc(lex)),
    };
    let mut out = String::new();
    for subject in subject_order(graph, Dialect::Query) {
        for (p, o) in bunch_iter(graph, subject, Dialect::Query) {
            out.push_str(&format!("{} <{p}> {} .\n", node(subject), node(o)));
        }
    }
    out.into_bytes()
}

/// How a graph's blank nodes are written.
///
/// A list is one whose cells each hold a `rdf:first`, a `rdf:rest` and nothing
/// else, read up from `rdf:nil`. One that a single triple names is written `( … )`
/// there; one that several name keeps a label for its first cell, and one that
/// none names is written after the subjects. Any other blank node is written
/// `[ … ]`: in the one triple that names it, or as a subject where none does. A
/// blank node that several triples name is labelled.
#[derive(Default)]
struct Shapes<'g> {
    nested: std::collections::HashSet<&'g JNode>,
    free: std::collections::HashSet<&'g JNode>,
    lists: std::collections::HashMap<&'g JNode, Vec<&'g JNode>>,
    free_lists: Vec<(&'g JNode, Vec<&'g JNode>)>,
    shared_lists: Vec<(&'g JNode, Vec<&'g JNode>)>,
    cells: std::collections::HashSet<&'g JNode>,
}

impl<'g> Shapes<'g> {
    fn of(graph: &'g JenaGraph) -> Shapes<'g> {
        // The triples that name each node, by subject and predicate.
        let mut incoming: std::collections::HashMap<&JNode, Vec<(&'g JNode, &'g str)>> = Default::default();
        for subject in &graph.subjects {
            for (p, o) in &graph.clusters[subject] {
                incoming.entry(o).or_default().push((subject, p.as_str()));
            }
        }
        let links = |n: &JNode| incoming.get(n).map(Vec::as_slice).unwrap_or_default();
        let mut shapes = Shapes::default();

        // The element of a well-formed cell.
        let element = |cell: &JNode| -> Option<&'g JNode> {
            let [a, b] = graph.clusters.get(cell)?.as_slice() else { return None };
            match (a.0.as_str(), b.0.as_str()) {
                (RDF_FIRST, RDF_REST) => Some(&a.1),
                (RDF_REST, RDF_FIRST) => Some(&b.1),
                _ => None,
            }
        };
        let nil = JNode::Iri(RDF_NIL.to_string());
        for &(last, p) in links(&nil) {
            if p != RDF_REST {
                continue;
            }
            let (mut head, mut cells, mut elements) = (None, Vec::new(), Vec::new());
            let mut cell = last;
            while let Some(held) = element(cell) {
                if cells.contains(&cell) {
                    break;
                }
                elements.push(held);
                cells.push(cell);
                head = Some(cell);
                // Up to the cell this one follows, where nothing else names it.
                match links(cell) {
                    [(before, RDF_REST)] => cell = before,
                    _ => break,
                }
            }
            let Some(head) = head else { continue };
            elements.reverse();
            match links(head).len() {
                0 => shapes.free_lists.push((head, elements)),
                1 => {
                    shapes.lists.insert(head, elements);
                }
                _ => shapes.shared_lists.push((head, elements)),
            }
            shapes.cells.extend(cells);
        }

        for subject in &graph.subjects {
            if matches!(subject, JNode::Bnode(_)) && links(subject).is_empty() {
                shapes.free.insert(subject);
            }
            for (_, o) in &graph.clusters[subject] {
                if matches!(o, JNode::Bnode(_)) && links(o).len() == 1 && !shapes.cells.contains(o) {
                    shapes.nested.insert(o);
                }
            }
        }
        shapes
    }
}

/// The writer of one graph.
struct Writer<'g> {
    graph: &'g JenaGraph,
    dialect: Dialect,
    prefixes: Vec<(String, String)>,
    /// Whether `rdf:type` is written `a`. The query layout always writes `a`;
    /// the arq layout writes it only while no declared prefix names the RDF
    /// namespace.
    type_is_a: bool,
    shapes: Shapes<'g>,
    /// The nested blank nodes written so far.
    written: std::collections::HashSet<&'g JNode>,
    /// The labels of the blank nodes that need one, numbered as they are written.
    labels: std::collections::HashMap<&'g JNode, usize>,
    /// Whether blank nodes and lists are written in place. They are not for the
    /// subjects of a cycle of blank nodes, which no other subject leads to.
    in_place: bool,
    out: Out,
}

impl<'g> Writer<'g> {
    fn node(&mut self, n: &'g JNode) -> String {
        match n {
            JNode::Iri(u) => pretty_iri(u, &self.prefixes),
            JNode::Lit { lex, lang, dt } => pretty_literal(lex, lang, dt, &self.prefixes),
            JNode::Bnode(_) => {
                let next = self.labels.len();
                format!("_:b{}", self.labels.entry(n).or_insert(next))
            }
        }
    }

    fn predicate(&self, p: &str) -> String {
        if p == RDF_TYPE && self.type_is_a {
            "a".to_string()
        } else {
            pretty_iri(p, &self.prefixes)
        }
    }

    fn is_pretty(&self, n: &JNode) -> bool {
        self.in_place && (self.shapes.lists.contains_key(n) || self.shapes.nested.contains(n))
            || matches!(n, JNode::Iri(iri) if iri == RDF_NIL)
    }

    /// Whether one predicate covers the whole cluster with only plain objects —
    /// written `[ p o1, o2 ]` on one line.
    fn is_compact(&self, cluster: &[(String, JNode)]) -> bool {
        cluster.iter().all(|(p, o)| *p == cluster[0].0 && !self.is_pretty(o))
    }

    /// Write one predicate, aligned; returns after the P→O gap (or the newline a
    /// long predicate takes instead).
    fn write_predicate(&mut self, p: &str, width: isize, first: bool) {
        if !first {
            self.out.print(match self.dialect {
                Dialect::Query => " ;",
                Dialect::Arq | Dialect::EarlyArq => ";",
            });
            self.out.println();
        }
        let start = self.out.indent;
        let ps = self.predicate(p);
        self.out.print(&ps);
        if self.out.col - start > LONG_PREDICATE {
            self.out.println();
        } else {
            self.out.pad_to(width);
            self.out.gap(GAP_P_O);
        }
    }

    /// The predicate-object list of one subject, at the current indent: the
    /// predicates sorted, and of each its literals, its other plain objects, and
    /// then each object written in place.
    fn write_predicates(&mut self, subject: &JNode) {
        let mut groups: std::collections::HashMap<&'g str, Vec<&'g JNode>> = Default::default();
        for (p, o) in bunch_iter(self.graph, subject, self.dialect) {
            groups.entry(p).or_default().push(o);
        }
        let mut predicates: Vec<&str> = groups.keys().copied().collect();
        predicates.sort_by(|a, b| predicate_order(a, b));
        let width = predicates
            .iter()
            .map(|p| self.predicate(p).chars().count() as isize)
            .filter(|&w| w <= LONG_PREDICATE)
            .max()
            .unwrap_or(0)
            .max(MIN_PREDICATE);
        let mut first = true;
        for p in predicates {
            let (literals, others): (Vec<&JNode>, Vec<&JNode>) =
                groups[p].iter().partition(|o| matches!(o, JNode::Lit { .. }));
            let (complex, simple): (Vec<&JNode>, Vec<&JNode>) = others.into_iter().partition(|o| self.is_pretty(o));
            for list in [literals, simple] {
                if list.is_empty() {
                    continue;
                }
                self.write_predicate(p, width, first);
                first = false;
                self.out.indent += INDENT_OBJECT;
                for (i, o) in list.into_iter().enumerate() {
                    if i > 0 {
                        self.out.print(" , ");
                    }
                    let o = self.node(o);
                    self.out.print(&o);
                }
                self.out.indent -= INDENT_OBJECT;
            }
            for o in complex {
                self.write_predicate(p, width, first);
                first = false;
                self.out.indent += INDENT_OBJECT;
                self.write_in_place(o);
                self.out.indent -= INDENT_OBJECT;
            }
        }
    }

    /// Write a node where it stands: a list, a nested blank node, or its name.
    fn write_in_place(&mut self, n: &'g JNode) {
        if let Some(elements) = self.shapes.lists.get(n).cloned() {
            self.write_list(&elements);
        } else if self.shapes.nested.contains(n) {
            self.write_nested(n);
            self.written.insert(n);
        } else if self.is_pretty(n) {
            self.out.print("()");
        } else {
            let name = self.node(n);
            self.out.print(&name);
        }
    }

    /// Write the `[ … ]` block of a blank node's own triples.
    fn write_nested(&mut self, b: &JNode) {
        let Some(cluster) = self.graph.clusters.get(b) else {
            self.out.print("[] ");
            return;
        };
        if self.is_compact(cluster) {
            self.out.print("[ ");
            self.out.indent += 2;
            self.write_predicates(b);
            self.out.indent -= 2;
            self.out.print(" ]");
            return;
        }
        let indent0 = self.out.indent;
        self.out.pad_to(0);
        self.out.indent = self.out.col;
        self.out.print("[ ");
        self.out.indent += 2;
        self.write_predicates(b);
        self.out.indent -= 2;
        self.out.println();
        self.out.print("]");
        self.out.indent = indent0;
    }

    /// Write a list's elements in parentheses. A blank node starts a line of its
    /// own and ends it; a list in the list goes on from where the element before
    /// it ended.
    fn write_list(&mut self, elements: &[&'g JNode]) {
        if elements.is_empty() {
            self.out.print("()");
            return;
        }
        let indent0 = self.out.indent;
        self.out.pad_to(0);
        let start = self.out.col;
        self.out.indent = start;
        self.out.print("(");
        self.out.indent += 2;
        let (mut last_fresh, mut any_fresh) = (false, false);
        for (i, &n) in elements.iter().enumerate() {
            let fresh = if self.shapes.lists.contains_key(n) { last_fresh } else { matches!(n, JNode::Bnode(_)) };
            if i > 0 {
                if last_fresh || fresh {
                    self.out.println();
                } else {
                    self.out.print(" ");
                }
            }
            self.write_in_place(n);
            last_fresh = fresh;
            any_fresh |= fresh;
        }
        if any_fresh {
            self.out.println();
        } else {
            self.out.print(" ");
        }
        self.out.indent = start;
        self.out.print(")");
        self.out.indent = indent0;
    }

    /// Write a subject and its triples.
    fn write_subject(&mut self, subject: &'g JNode) {
        let name = self.node(subject);
        self.out.print(&name);
        self.write_subject_gap();
        self.out.indent += INDENT_PREDICATE;
        self.out.pad_to(0);
        self.write_predicates(subject);
        self.out.indent -= INDENT_PREDICATE;
        self.out.print(" .");
        self.out.println();
    }

    fn write_subject_gap(&mut self) {
        if self.out.col > LONG_SUBJECT {
            self.out.println();
        } else {
            self.out.gap(GAP_S_P);
        }
    }

    /// The blank line between two subjects.
    fn separate(&mut self, written: &mut bool) {
        if std::mem::replace(written, true) {
            self.out.println();
        }
    }

    fn write(mut self) -> Vec<u8> {
        let column = match self.dialect {
            Dialect::Query => PREFIX_IRI,
            Dialect::Arq | Dialect::EarlyArq => {
                let longest = self.prefixes.iter().map(|(p, _)| p.chars().count() as isize).max().unwrap_or(0);
                longest + if self.dialect == Dialect::Arq { 9 } else { 10 }
            }
        };
        for (p, iri) in &self.prefixes {
            let (opens, ends) = if self.dialect == Dialect::Arq { ("PREFIX", "") } else { ("@prefix", " .") };
            self.out.print(&format!("{opens} {p}: "));
            self.out.pad_to(column);
            self.out.print(&format!("<{iri}>{ends}"));
            self.out.println();
        }
        if !self.prefixes.is_empty() && !self.graph.is_empty() {
            self.out.println();
        }

        let mut written = false;
        for subject in subject_order(self.graph, self.dialect) {
            if self.shapes.nested.contains(subject) || self.shapes.cells.contains(subject) {
                continue;
            }
            self.separate(&mut written);
            if self.shapes.free.contains(subject) {
                self.write_nested(subject);
                self.out.print(" .");
                self.out.println();
            } else {
                self.write_subject(subject);
            }
        }
        // A list several triples name: its first cell under the label they name
        // it by, and the rest of it in parentheses. What follows one starts eight
        // columns further left.
        for (head, elements) in std::mem::take(&mut self.shapes.shared_lists) {
            self.separate(&mut written);
            let (name, first) = (self.node(head), self.node(elements[0]));
            self.out.print(&name);
            self.write_subject_gap();
            self.out.pad_to(0);
            let (rdf_first, rdf_rest) = (self.predicate(RDF_FIRST), self.predicate(RDF_REST));
            let ends = if self.dialect == Dialect::Query { " ;" } else { ";" };
            self.out.print(&format!("{rdf_first} {first}{ends}"));
            self.out.println();
            self.out.print(&format!("{rdf_rest}  "));
            self.write_list(&elements[1..]);
            self.out.print(" .");
            self.out.indent -= INDENT_PREDICATE;
            self.out.println();
        }
        for (head, elements) in std::mem::take(&mut self.shapes.free_lists) {
            self.separate(&mut written);
            let label = (self.dialect == Dialect::Arq).then(|| self.node(head));
            let first = self.node(elements[0]);
            let (rdf_first, rdf_rest) = (self.predicate(RDF_FIRST), self.predicate(RDF_REST));
            let (opens, ends) = match label {
                Some(label) => (format!("{label} {rdf_first} {first}; {rdf_rest} "), " ."),
                None => (format!("[ {rdf_first} {first} ; {rdf_rest} "), " ] ."),
            };
            self.out.print(&opens);
            self.write_list(&elements[1..]);
            self.out.print(ends);
            self.out.println();
        }
        // What is left is a cycle of blank nodes: each that names one of them is
        // written as a subject.
        self.in_place = false;
        for subject in &self.graph.subjects {
            for (_, o) in &self.graph.clusters[subject] {
                if self.shapes.nested.contains(o) && !self.written.contains(o) {
                    self.separate(&mut written);
                    self.write_subject(subject);
                }
            }
        }
        self.out.buf.into_bytes()
    }
}

/// Serialize a replayed graph.
pub fn write_pretty(
    graph: &JenaGraph,
    prefixes: &[(String, String)],
    dialect: Dialect,
) -> Vec<u8> {
    let mut prefixes = prefix_map_order(prefixes);
    if dialect != Dialect::Query {
        prefixes.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
    }
    let type_is_a = dialect == Dialect::Query || !prefixes.iter().any(|(_, ns)| ns == RDF_NS);
    let writer = Writer {
        graph,
        dialect,
        prefixes,
        type_is_a,
        shapes: Shapes::of(graph),
        written: Default::default(),
        labels: Default::default(),
        in_place: true,
        out: Out::new(),
    };
    writer.write()
}
