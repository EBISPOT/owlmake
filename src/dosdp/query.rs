//! A pattern found in an ontology (`dosdp query`): the SPARQL query a pattern
//! is found by, and the table its answers make.
//!
//! The query is asked of the RDF graph of the ontology and its imports. Each
//! logical axiom of the pattern is matched triple by triple, each variable a
//! query variable bound to an IRI. A class is its IRI. An intersection or a
//! union is a node whose list has as many members as the expression has
//! operands, each operand one of them and no two operands the same node. A
//! `some` or `only` restriction is a node naming its property and its filler.
//! An equivalence names first the class a hash set of its classes iterates
//! first, a disjointness its first class in the order classes sort, a subclass
//! axiom its subclass; any other class expression has no query.
//!
//! Each annotation of the pattern is matched against the defined class's value
//! of its property: the text around its variables quoted as a regular
//! expression with a group for each variable, and the text a group matches a
//! value of a readable-identifier property of that variable's filler.
//!
//! Each variable's filler is a subclass of its range by asserted
//! `rdfs:subClassOf`: of the class, of one class of a union, of each class of
//! an intersection; any filler is one of `owl:Thing`. A range of any other
//! shape is a class expression only a reasoner answers: without one the query
//! finds nothing, and with one it is refused.
//!
//! The query selects the defined class and each variable of the logical
//! axioms, each with its label and, when annotations are matched, the property
//! its filler was matched by. The columns come in the order their selections
//! sort, the defined class first, and the rows in the order of the defined
//! class's label.

use anyhow::{anyhow, bail, Result};
use horned_owl::model::{
    AnnotationSubject, AnnotationValue, Build, Class, ClassExpression as CE, Component, ObjectPropertyExpression,
    RcStr,
};

use super::java;
use super::render::{Renderer, DEFINED_CLASS, VARIABLE_NS};
use super::{Pattern, Restrict, TableFormat};

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";
/// The datatype of a class expression written for a reasoner to answer.
const OWLET_SYNTAX: &str = "http://purl.org/phenoscape/owlet/syntax#omn";

/// The query that finds `pattern`'s terms: its logical axioms, its annotations
/// or both (`kinds`), each variable's filler within its range. `reasoner` says
/// whether a reasoner was named, which a range of no simple shape needs.
pub(super) fn sparql(renderer: &Renderer, pattern: &Pattern, kinds: Restrict, reasoner: bool) -> Result<String> {
    let logical = renderer.pattern_logical_axioms()?;
    let variables = logical_variables(logical.iter().map(|ac| &ac.component));
    if variables.is_empty() {
        bail!("the pattern has no logical axiom, so its query names no variable to select");
    }
    let mut b = Builder { next: 0, readable: renderer.readable_properties()?.to_vec() };
    let mut triples: Vec<String> = Vec::new();
    if kinds.allows_annotation() {
        let annotations = renderer.placeholder_annotation_axioms()?;
        // With no annotation and no logical axiom matched, nothing names the
        // defined class: its label would make every labelled term one, with
        // every class of each variable's range.
        if annotations.is_empty() && !kinds.allows_logical() {
            bail!(
                "the pattern has no annotation for a query of its annotations to match, so every labelled term \
                 would be its defined class"
            );
        }
        for ac in annotations {
            triples.extend(b.axiom(&ac.component)?);
        }
    }
    if kinds.allows_logical() {
        for ac in &logical {
            triples.extend(b.axiom(&ac.component)?);
        }
    }
    for name in renderer.variables() {
        let Some(range) = pattern.vars.get(name) else { continue };
        triples.extend(range_triples(name, &renderer.range_expression(range)?, reasoner)?);
    }
    for v in &variables {
        triples.push(format!("OPTIONAL {{ ?{v} rdfs:label ?{v}__label . }}"));
    }
    Ok(format!(
        "\nPREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>\n\
         PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
         PREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
         PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>\n\n\
         SELECT DISTINCT {}\nWHERE {{\n{}\n}}\nORDER BY ?defined_class_label\n",
        selections(&variables, kinds).join(" "),
        triples.join("\n")
    ))
}

/// The variables the logical axioms name, the defined class among them: each
/// class whose IRI is a variable's placeholder.
fn logical_variables<'a>(axioms: impl Iterator<Item = &'a Component<RcStr>>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for c in axioms {
        let mut signature: Vec<String> = crate::sig::signature(c).into_iter().collect();
        signature.sort();
        for iri in signature {
            if let Some(name) = iri.strip_prefix(VARIABLE_NS) {
                if !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
            }
        }
    }
    let named: Vec<String> = names.iter().map(|n| format!("?{n}")).collect();
    super::scala_set_order(named).into_iter().map(|n| n[1..].to_string()).collect()
}

/// What the query selects for `variables`: each variable and its label and,
/// when annotations are matched, the property each variable but the defined
/// class matched by. They sort as their text does once its first `(STR(` is
/// left out and the defined class's name reads `0`.
fn selections(variables: &[String], kinds: Restrict) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in variables {
        out.push(format!("?{v}"));
        out.push(format!("(STR(?{v}__label) AS ?{v}_label)"));
    }
    if kinds.allows_annotation() {
        for v in variables.iter().filter(|v| !v.starts_with(DEFINED_CLASS)) {
            out.push(format!("(STR(?{v}__match_property) AS ?{v}_match_property)"));
        }
    }
    let key = |s: &str| s.replacen("(STR(", "", 1).replacen(DEFINED_CLASS, "0", 1);
    out.sort_by(|a, b| key(a).encode_utf16().cmp(key(b).encode_utf16()));
    out.dedup();
    out
}

/// The triples that keep a variable's filler within its range.
fn range_triples(name: &str, range: &CE<RcStr>, reasoner: bool) -> Result<Vec<String>> {
    let v = name.replace(' ', "_");
    let named = |ce: &CE<RcStr>| matches!(ce, CE::Class(_));
    let sub = |c: &CE<RcStr>| match c {
        CE::Class(c) => format!("?{v} rdfs:subClassOf* <{}> .", c.0),
        _ => unreachable!("only a class is asked about"),
    };
    Ok(match range {
        CE::Class(c) if c.0.as_ref() == OWL_THING => Vec::new(),
        CE::Class(_) => vec![sub(range)],
        CE::ObjectUnionOf(ops) if ops.iter().all(named) => {
            vec![owlapi_set(ops).iter().map(|c| format!("{{ {} }}", sub(c))).collect::<Vec<_>>().join(" UNION ")]
        }
        CE::ObjectIntersectionOf(ops) if ops.iter().all(named) => owlapi_set(ops).iter().map(|c| sub(c)).collect(),
        _ if reasoner => bail!(
            "the range of variable `{name}` is a class expression only a reasoner can answer, and the query is \
             answered without one: a range is answered when it is a class, a union of classes or an intersection \
             of classes"
        ),
        _ => vec![format!("?{v} rdfs:subClassOf \"range\"^^<{OWLET_SYNTAX}> .")],
    })
}

/// `operands` as a set of them iterates: each once, in the order class
/// expressions sort.
fn owlapi_set(operands: &[CE<RcStr>]) -> Vec<&CE<RcStr>> {
    let mut out: Vec<&CE<RcStr>> = Vec::new();
    for ce in operands {
        if !out.contains(&ce) {
            out.push(ce);
        }
    }
    out.sort_by(|a, b| crate::io::owlfunc::cmp_ce(a, b));
    out
}

/// The triple patterns of a query, each anonymous node a fresh variable.
struct Builder {
    next: usize,
    /// The readable-identifier properties a filler is matched by.
    readable: Vec<String>,
}

impl Builder {
    fn node(&mut self) -> String {
        self.next += 1;
        format!("?_{}", self.next)
    }

    /// The triple patterns that state an axiom.
    fn axiom(&mut self, c: &Component<RcStr>) -> Result<Vec<String>> {
        let pair = |b: &mut Builder, first: &CE<RcStr>, predicate: &str, second: &CE<RcStr>| -> Result<Vec<String>> {
            let (a, at) = b.expression(first)?;
            let (o, ot) = b.expression(second)?;
            let mut out = vec![format!("{a} {predicate} {o} .")];
            out.extend(at);
            out.extend(ot);
            Ok(out)
        };
        match c {
            Component::SubClassOf(sc) => pair(self, &sc.sub, "rdfs:subClassOf", &sc.sup),
            Component::EquivalentClasses(eq) => {
                let ops = owlapi_set(&eq.0);
                let named: Vec<&str> = ops
                    .iter()
                    .filter_map(|ce| match ce {
                        CE::Class(c) if c.0.as_ref() != OWL_THING && c.0.as_ref() != OWL_NOTHING => Some(c.0.as_ref()),
                        _ => None,
                    })
                    .collect();
                let Some(first) = hash_set_first(&named) else { return Ok(Vec::new()) };
                let first = CE::Class(Build::new().class(first.to_string()));
                let Some(other) = ops.iter().find(|ce| ***ce != first) else { return Ok(Vec::new()) };
                pair(self, &first, "owl:equivalentClass", other)
            }
            Component::DisjointClasses(dc) => {
                let ops = owlapi_set(&dc.0);
                let Some(first) = ops.iter().find(|ce| matches!(ce, CE::Class(_))) else { return Ok(Vec::new()) };
                let Some(other) = ops.iter().find(|ce| *ce != first) else { return Ok(Vec::new()) };
                pair(self, first, "owl:disjointWith", other)
            }
            Component::AnnotationAssertion(aa) => {
                // One group states the assertion with what its value says of
                // it, and each variable named in its text has a group of its
                // own that finds the filler by that text. Every filter names
                // only variables its own group binds, so the groups join as
                // the patterns would side by side, without the product of
                // each assertion with every triple.
                let AnnotationSubject::IRI(subject) = &aa.subject else {
                    bail!("an annotation of an anonymous individual has no query");
                };
                let (s, st) = self.expression(&CE::Class(Class(subject.clone())))?;
                let (v, vt, fillers) = self.annotation_value(&aa.ann.av)?;
                let mut group = vec![format!("{s} <{}> {v} .", aa.ann.ap.0)];
                group.extend(st);
                group.extend(vt);
                let mut out = vec![format!("{{\n{}\n}}", group.join("\n"))];
                out.extend(fillers);
                Ok(out)
            }
            other => bail!("a pattern's {} axiom has no query", component_kind(other)),
        }
    }

    /// The node a class expression is, and the triple patterns that state it.
    fn expression(&mut self, ce: &CE<RcStr>) -> Result<(String, Vec<String>)> {
        match ce {
            CE::Class(c) => Ok(match c.0.as_ref().strip_prefix(VARIABLE_NS) {
                Some(name) => (format!("?{name}"), vec![format!("FILTER(isIRI(?{name}))")]),
                None => (format!("<{}>", c.0), Vec::new()),
            }),
            CE::ObjectSomeValuesFrom { ope, bce } => self.restriction(ope, bce, "owl:someValuesFrom"),
            CE::ObjectAllValuesFrom { ope, bce } => self.restriction(ope, bce, "owl:allValuesFrom"),
            CE::ObjectIntersectionOf(ops) => self.list("owl:intersectionOf", ops, true),
            CE::ObjectUnionOf(ops) => self.list("owl:unionOf", ops, false),
            other => bail!(
                "a pattern's logical axiom holds {}, which has no query: only classes, `some`, `only`, `and` and `or` \
                 are found",
                expression_kind(other)
            ),
        }
    }

    /// A `some` or `only` restriction (`kind`) on a named property.
    fn restriction(
        &mut self,
        ope: &ObjectPropertyExpression<RcStr>,
        bce: &CE<RcStr>,
        kind: &str,
    ) -> Result<(String, Vec<String>)> {
        let ObjectPropertyExpression::ObjectProperty(p) = ope else {
            bail!("a pattern's logical axiom restricts an inverse property, which has no query");
        };
        let node = self.node();
        let (filler, triples) = self.expression(bce)?;
        let mut out = vec![format!("{node} owl:onProperty <{}> .", p.0), format!("{node} {kind} {filler} .")];
        out.extend(triples);
        Ok((node, out))
    }

    /// An intersection or union (`property`): its list's length, each operand
    /// a member, the operands' own triples, and no two operands one node. An
    /// intersection states its length first, a union after its members.
    fn list(&mut self, property: &str, ops: &[CE<RcStr>], intersection: bool) -> Result<(String, Vec<String>)> {
        let node = self.node();
        let ops = owlapi_set(ops);
        let mut members = Vec::new();
        let mut nodes = Vec::new();
        let mut inner = Vec::new();
        for op in &ops {
            let (n, t) = self.expression(op)?;
            members.push(format!("{node} {property}/rdf:rest*/rdf:first {n} ."));
            nodes.push(n);
            inner.extend(t);
        }
        let length = format!("{node} {property}/{} rdf:nil .", vec!["rdf:rest"; ops.len()].join("/"));
        let mut out = Vec::new();
        if intersection {
            out.push(length);
            out.extend(members);
        } else {
            out.extend(members);
            out.push(length);
        }
        out.extend(inner);
        for (i, a) in nodes.iter().enumerate() {
            for b in &nodes[i + 1..] {
                out.push(format!("FILTER({a} != {b})"));
            }
        }
        Ok((node, out))
    }

    /// The node an annotation value is, the patterns that state it, and a
    /// group for each variable its text names. A variable's placeholder IRI
    /// is the variable; a text is matched by a regular expression with a
    /// group for each variable in it, the text of each group the value of a
    /// readable-identifier property of that variable's filler.
    fn annotation_value(&mut self, av: &AnnotationValue<RcStr>) -> Result<(String, Vec<String>, Vec<String>)> {
        match av {
            AnnotationValue::IRI(iri) => Ok(match iri.as_ref().strip_prefix(VARIABLE_NS) {
                Some(name) => (format!("?{name}"), vec![format!("FILTER(isIRI(?{name}))")], Vec::new()),
                None => (format!("<{iri}>"), Vec::new(), Vec::new()),
            }),
            AnnotationValue::Literal(lit) => {
                let node = self.node();
                let text = lit.literal();
                let placeholder = java::Regex::new(r"\burn:dosdp:(\w+)\b").map_err(|e| anyhow!(e))?;
                let mut pieces: Vec<&str> = Vec::new();
                let mut names: Vec<String> = Vec::new();
                let mut last = 0;
                for m in placeholder.find_all(text).map_err(|e| anyhow!(e))? {
                    pieces.push(&text[last..m.start()]);
                    names.push(m.group(1).unwrap_or_default().to_string());
                    last = m.end();
                }
                pieces.push(&text[last..]);
                let regex = sparql_string(&pieces.iter().map(|p| java_quote(p)).collect::<Vec<_>>().join("(.+)"));
                let properties: Vec<String> = self.readable.iter().map(|p| format!("<{p}>")).collect();
                let mut out = vec![format!("FILTER(REGEX({node}, {regex}))")];
                let mut fillers = Vec::new();
                for (i, name) in names.iter().enumerate() {
                    let text = self.node();
                    out.push(format!("BIND((REPLACE({node}, {regex}, \"${}\")) AS {text})", i + 1));
                    fillers.push(format!(
                        "{{ VALUES ?{name}__match_property {{ {} }}\n?{name} ?{name}__match_property {text} . }}",
                        properties.join(" ")
                    ));
                }
                Ok((node, out, fillers))
            }
            AnnotationValue::AnonymousIndividual(_) => bail!("an annotation valued by an anonymous individual has no query"),
        }
    }
}

/// The first of two or more classes as a hash set grown from one slot
/// iterates them: by slot, each class's hash spread over the table its count
/// grows to, and classes in one slot in the order they were added (`classes`'
/// own order).
fn hash_set_first<'a>(classes: &[&'a str]) -> Option<&'a str> {
    let mut capacity = 1usize;
    for size in 1..=classes.len() {
        while size > capacity * 3 / 4 {
            capacity *= 2;
        }
    }
    let slot = |iri: &str| {
        let ce = CE::Class(Build::new().class(iri.to_string()));
        let h = crate::owlapi_hash::ce_hash(&ce, crate::io::natural_order::NaturalOrder::new(false));
        ((h ^ ((h as u32) >> 16) as i32) as u32 as usize) & (capacity - 1)
    };
    classes.iter().enumerate().min_by(|(i, a), (j, b)| slot(a).cmp(&slot(b)).then(i.cmp(j))).map(|(_, c)| *c)
}

/// `s` quoted for a regular expression: `\Q…\E`, each `\E` in it spelled out.
fn java_quote(s: &str) -> String {
    let mut out = String::from("\\Q");
    let mut rest = s;
    while let Some(at) = rest.find("\\E") {
        out.push_str(&rest[..at]);
        out.push_str("\\E\\\\E\\Q");
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out.push_str("\\E");
    out
}

/// `s` as a SPARQL string literal.
fn sparql_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn component_kind(c: &Component<RcStr>) -> String {
    let debug = format!("{c:?}");
    debug.split(['(', ' ', '{']).next().unwrap_or("such an").to_string()
}

fn expression_kind(ce: &CE<RcStr>) -> &'static str {
    match ce {
        CE::ObjectComplementOf(_) => "a complement (`not`)",
        CE::ObjectOneOf(_) => "an enumeration of individuals",
        CE::ObjectHasValue { .. } => "a `value` restriction",
        CE::ObjectHasSelf(_) => "a `Self` restriction",
        CE::ObjectMinCardinality { .. } | CE::ObjectMaxCardinality { .. } | CE::ObjectExactCardinality { .. } => {
            "a cardinality restriction"
        }
        _ => "a data property restriction",
    }
}

/// A query's answers as a table: the names of its columns, and each row's
/// cells, an IRI as itself and a literal as its text with each `"` escaped by
/// a backslash, its language tag or datatype after it.
pub(super) struct Table {
    pub(super) columns: Vec<String>,
    pub(super) rows: Vec<Vec<String>>,
}

impl Table {
    pub(super) fn from_solutions(solutions: &crate::sparql::Solutions) -> Table {
        let cell = |t: Option<&oxigraph::model::Term>| match t {
            None => String::new(),
            Some(oxigraph::model::Term::NamedNode(n)) => n.as_str().to_string(),
            Some(oxigraph::model::Term::BlankNode(b)) => b.as_str().to_string(),
            Some(oxigraph::model::Term::Literal(l)) => {
                let mut s = l.value().replace('"', "\\\"");
                if let Some(lang) = l.language() {
                    s.push('@');
                    s.push_str(lang);
                } else if l.datatype() != oxigraph::model::vocab::xsd::STRING {
                    s.push_str("^^");
                    s.push_str(l.datatype().as_str());
                }
                s
            }
            #[allow(unreachable_patterns)]
            Some(other) => other.to_string(),
        };
        let rows = solutions.rows().map(|row| row.iter().map(|&number| cell(solutions.terms.get(number))).collect());
        Table { columns: solutions.columns.clone(), rows: rows.collect() }
    }

    /// The table written in `format`, header first, each line ending CRLF. A
    /// TSV cell is written as it is; a CSV cell holding a comma, a quote or a
    /// line break is quoted, each quote in it doubled.
    pub(super) fn write(&self, format: TableFormat) -> String {
        let (delimiter, quote) = match format {
            TableFormat::Tsv => ("\t", false),
            TableFormat::Csv => (",", true),
        };
        let field = |s: &String| -> String {
            if quote && s.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.clone()
            }
        };
        let mut out = String::new();
        for row in std::iter::once(&self.columns).chain(self.rows.iter()) {
            out.push_str(&row.iter().map(field).collect::<Vec<_>>().join(delimiter));
            out.push_str("\r\n");
        }
        out
    }
}
