//! `arq` — the SPARQL CLI, evaluating a query over RDF files on oxigraph.
//!
//! MONDO's `mirror-ncbigene` recipe is the reason this exists:
//!
//! ```text
//! arq --data=mirror/ncbi_gene.nt --query=../sparql/construct/construct-ncbigene.sparql > tmp/mirror-ncbigene.owl
//! ```
//!
//! Refreshing an import that is built this way means evaluating a CONSTRUCT over
//! a downloaded N-Triples mirror, so `om make` has to do it itself.
//!
//! Scope is what those recipes use: `--data` (repeatable), `--query`, `--results`, and
//! the CONSTRUCT/SELECT/ASK result forms. A graph is written as Turtle whatever
//! `--results` names; a recipe that redirects it into a `.owl` mirror still loads,
//! because the ontology loader sniffs a `.owl` file's leading bytes rather than
//! trusting the extension.
//!
//! The same query over the same files gives the same bytes: a blank node is numbered
//! by where the data first has it, and written under a number of its own, `_:b0`,
//! `_:b1`, …, in the order the answer mentions them.

use std::io::Write;

use anyhow::{anyhow, bail, Result};
use oxigraph::io::{RdfFormat, RdfParser, RdfSerializer};
use oxigraph::model::{BlankNode, Literal, NamedOrBlankNode, Quad, Term, Triple};
use oxigraph::sparql::QueryResults;
use oxigraph::store::Store;

use crate::sparql::QueryTable;

/// Entry point for `owlmake arq …`. Like the other bundled CLIs it takes the
/// arguments after the command word and returns a process exit code: 0 on
/// success, 1 with a diagnostic on stderr.
pub fn main(args: &[String]) -> i32 {
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("arq: {e}");
            1
        }
    }
}

/// Guess the RDF syntax from a file extension, for a `--data` given without an
/// explicit `--syntax`.
fn format_for(path: &str) -> Result<RdfFormat> {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    Ok(match ext.as_str() {
        "nt" => RdfFormat::NTriples,
        "ttl" | "turtle" => RdfFormat::Turtle,
        "nq" => RdfFormat::NQuads,
        "trig" => RdfFormat::TriG,
        "n3" => RdfFormat::N3,
        "rdf" | "owl" | "xml" | "rdfxml" => RdfFormat::RdfXml,
        other => bail!("cannot infer RDF syntax from extension {other:?} ({path})"),
    })
}

fn run(args: &[String]) -> Result<()> {
    let mut data: Vec<String> = Vec::new();
    let mut query_file: Option<String> = None;
    let mut query_text: Option<String> = None;
    let mut results_format: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        let take_next = |i: &mut usize| -> Result<String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| anyhow!("{a} expects a value"))
        };
        match a {
            _ if a.starts_with("--data=") => data.push(a["--data=".len()..].to_string()),
            _ if a.starts_with("--query=") => query_file = Some(a["--query=".len()..].to_string()),
            // Separated-value spellings: `--graph` also names data, and the query
            // file is spelled `--query`, `-q` or `--file`.
            "--data" | "--graph" => data.push(take_next(&mut i)?),
            "--query" | "-q" | "--file" => query_file = Some(take_next(&mut i)?),
            "-e" | "--exec" => query_text = Some(take_next(&mut i)?),
            "--version" => {
                println!("owlmake arq (Apache Jena arq-compatible)");
                return Ok(());
            }
            _ if a.starts_with("--results=") => results_format = Some(a["--results=".len()..].to_string()),
            "--results" | "--out" => results_format = Some(take_next(&mut i)?),
            "--syntax" => {
                take_next(&mut i)?;
            }
            _ if a.starts_with('-') => {}
            // A bare argument is the query file when none was named.
            _ if query_file.is_none() && query_text.is_none() => {
                query_file = Some(a.to_string())
            }
            _ => {}
        }
        i += 1;
    }

    let sparql = match (&query_file, &query_text) {
        (Some(f), _) => std::fs::read_to_string(f)
            .map_err(|e| anyhow!("reading query {f}: {e}"))?,
        (None, Some(t)) => t.clone(),
        (None, None) => bail!("no query given (--query FILE or -e TEXT)"),
    };

    let results = Results::named(results_format.as_deref().unwrap_or("text"))?;
    let store = load(&data)?;

    let out = std::io::stdout();
    let mut w = out.lock();
    if let Some(pretty) = jena_construct(&store, &sparql)? {
        w.write_all(&pretty)?;
        w.flush()?;
        return Ok(());
    }
    let (query, order) = prepared(&sparql)?;
    let answer = query.evaluate(&store, |answer| match answer {
        QueryResults::Graph(triples) => {
            graph(triples.map(|triple| triple.map_err(|e| anyhow!("constructed triple: {e}"))))
        }
        QueryResults::Boolean(holds) => results.ask(holds).map(String::into_bytes),
        QueryResults::Solutions(solutions) => {
            let columns: Vec<String> = solutions.variables().iter().map(|v| v.as_str().to_string()).collect();
            let mut rows = Vec::new();
            for solution in solutions {
                let row = solution.map_err(|e| anyhow!("solution: {e}"))?;
                rows.push(row.values().iter().map(|term| term.clone().map(with_usual_tag)).collect());
            }
            let (columns, rows) = order.apply(columns, rows);
            let mut table = crate::sparql::table_of(columns, rows);
            crate::cmd::query::renumber_blank_nodes(&mut table);
            results.table(&table, &crate::sparql::query_prefixes(&sparql)).map(String::into_bytes)
        }
    })?;
    w.write_all(&answer)?;
    w.flush()?;
    Ok(())
}

fn prepared(sparql: &str) -> Result<(crate::sparql::PreparedQuery, crate::sparql::RowOrder)> {
    crate::sparql::PreparedQuery::parse_for_arq(sparql, usual_tag)
}

/// The store the files are read into. A blank node is named by its number among all
/// the files have, in the order they have them.
fn load(files: &[String]) -> Result<Store> {
    let store = Store::new().map_err(|e| anyhow!("store init: {e}"))?;
    let mut numbered = 0u64;
    for file in files {
        let format = format_for(file)?;
        let reader = std::fs::File::open(file).map_err(|e| anyhow!("opening --data {file}: {e}"))?;
        let mut parser = RdfParser::from_format(format).for_reader(std::io::BufReader::new(reader));
        let mut names: std::collections::HashMap<BlankNode, BlankNode> = Default::default();
        let mut name = |node: BlankNode| {
            let known = names.entry(node).or_insert_with(|| {
                numbered += 1;
                BlankNode::new_unchecked(format!("genid{numbered}"))
            });
            known.clone()
        };
        let mut wrong = None;
        let quads = std::iter::from_fn(|| match parser.next()? {
            Ok(quad) => Some(Quad {
                subject: match quad.subject {
                    NamedOrBlankNode::BlankNode(b) => name(b).into(),
                    named => named,
                },
                object: match quad.object {
                    Term::BlankNode(b) => name(b).into(),
                    other => with_usual_tag(other),
                },
                ..quad
            }),
            Err(e) => {
                wrong = Some(e);
                None
            }
        });
        store.extend(quads).map_err(|e| anyhow!("loading {file}: {e}"))?;
        if let Some(e) = wrong {
            bail!("loading {file}: {e}");
        }
    }
    Ok(store)
}

/// `term` with its language tag, where it has one, as it is usually written.
fn with_usual_tag(term: Term) -> Term {
    match &term {
        Term::Literal(l) => match l.language() {
            Some(tag) => Literal::new_language_tagged_literal_unchecked(l.value(), usual_tag(tag)).into(),
            None => term,
        },
        _ => term,
    }
}

/// A language tag as it is usually written: a region in capitals, a script with its
/// first letter in one, and all else, and all that follows a subtag of one letter, in
/// lower case. A text that is no tag stays as it is.
fn usual_tag(tag: &str) -> String {
    let is_subtag = |s: &str| (1..=8).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric());
    if !tag.split('-').all(is_subtag) {
        return tag.to_string();
    }
    let mut plain = true;
    let subtags = tag.split('-').enumerate().map(|(at, subtag)| {
        let mut written = subtag.to_ascii_lowercase();
        match written.len() {
            2 if at > 0 && plain => written.make_ascii_uppercase(),
            4 if at > 0 && plain => written[..1].make_ascii_uppercase(),
            1 => plain = false,
            _ => {}
        }
        written
    });
    subtags.collect::<Vec<_>>().join("-")
}

/// A graph as Turtle, its triples in the order they are made, each once.
fn graph(triples: impl Iterator<Item = Result<Triple>>) -> Result<Vec<u8>> {
    let mut names: std::collections::HashMap<BlankNode, BlankNode> = Default::default();
    let mut name = |node: BlankNode| {
        let next = names.len();
        names.entry(node).or_insert_with(|| BlankNode::new_unchecked(format!("b{next}"))).clone()
    };
    let mut made: std::collections::HashSet<Triple> = Default::default();
    let mut written = RdfSerializer::from_format(RdfFormat::Turtle).for_writer(Vec::new());
    for triple in triples {
        let mut triple = triple?;
        if let NamedOrBlankNode::BlankNode(b) = triple.subject {
            triple.subject = name(b).into();
        }
        triple.object = match triple.object {
            Term::BlankNode(b) => name(b).into(),
            other => with_usual_tag(other),
        };
        if made.insert(triple.clone()) {
            written.serialize_triple(&triple).map_err(|e| anyhow!("serialising Turtle: {e}"))?;
        }
    }
    written.finish().map_err(|e| anyhow!("serialising Turtle: {e}"))
}

/// What `--results` names: how a table of solutions, or an `ASK`'s answer, is written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Results {
    Text,
    Csv,
    Tsv,
    Json,
    Xml,
    /// How many solutions there are.
    Count,
    /// Nothing.
    None,
    /// A graph or a stream that holds the table, which owlmake does not write.
    Unwritten(&'static str),
}

impl Results {
    fn named(name: &str) -> Result<Results> {
        const UNWRITTEN: [&str; 14] = [
            "rdf", "ttl", "turtle", "nt", "ntriples", "n-triples", "rdfxml", "jsonld", "json-ld", "srt", "srp", "sse",
            "tuples", "thrift",
        ];
        let lower = name.to_ascii_lowercase();
        Ok(match lower.as_str() {
            "text" => Results::Text,
            "csv" => Results::Csv,
            "tsv" => Results::Tsv,
            "json" | "srj" => Results::Json,
            "xml" | "srx" => Results::Xml,
            "count" => Results::Count,
            "none" => Results::None,
            _ => match UNWRITTEN.into_iter().find(|known| *known == lower) {
                Some(known) => Results::Unwritten(known),
                None => bail!("Unrecognized output format: {name}"),
            },
        })
    }

    fn table(self, table: &QueryTable, prefixes: &[(String, String)]) -> Result<String> {
        Ok(match self {
            Results::Text => text_table(table, prefixes),
            Results::Csv => table.render(true),
            Results::Tsv => table.render(false),
            Results::Json => json_table(table),
            Results::Xml => crate::cmd::query::render_results_xml(table, |c| (c < ' ').then(|| format!("&#x{:04X};", c as u32))),
            Results::Count => format!("{}\n", table.rows.len()),
            Results::None => String::new(),
            Results::Unwritten(name) => bail!(
                "--results {name}: a table of solutions is written as text, csv, tsv, json or xml, and not as {name}"
            ),
        })
    }

    fn ask(self, holds: bool) -> Result<String> {
        Ok(match self {
            Results::Text => if holds { "yes\n" } else { "no\n" }.to_string(),
            Results::Csv => format!("_askResult\r\n{holds}\r\n"),
            Results::Tsv => format!("?_askResult\n{holds}\n"),
            Results::Json => format!("{{ \n  \"head\" : {{ }} ,\n  \"boolean\" : {holds}\n}}\n"),
            Results::Xml => format!(
                "<?xml version=\"1.0\"?>\n<sparql xmlns=\"http://www.w3.org/2005/sparql-results#\">\n  <head>\n  \
                 </head>\n  <boolean>{holds}</boolean>\n</sparql>\n"
            ),
            Results::None => String::new(),
            Results::Count => bail!("--results count: an ASK has no solutions to count"),
            Results::Unwritten(name) => {
                bail!("--results {name}: an ASK's answer is written as text, csv, tsv, json or xml, and not as {name}")
            }
        })
    }
}

/// A table drawn with a column for each variable, as wide as its widest value. An IRI
/// is written with a prefix of the query's where one fits.
fn text_table(table: &QueryTable, prefixes: &[(String, String)]) -> String {
    let short = |iri: &str| short_name(iri, prefixes).unwrap_or_else(|| format!("<{iri}>"));
    let cell = |cell: &String| {
        if let Some(iri) = cell.strip_prefix('<').and_then(|c| c.strip_suffix('>')) {
            return short(iri);
        }
        // A quotation mark in the text of a literal has a backslash ahead of it.
        match cell.rfind("\"^^<").filter(|_| cell.starts_with('"') && cell.ends_with('>')) {
            Some(at) => format!("{}^^{}", &cell[..=at], short(&cell[at + 4..cell.len() - 1])),
            None => cell.clone(),
        }
    };
    let width = |s: &String| s.encode_utf16().count();
    let rows: Vec<Vec<String>> = table.tsv_rows.iter().map(|row| row.iter().map(cell).collect()).collect();
    let widths: Vec<usize> = (0..table.columns.len())
        .map(|at| rows.iter().map(|row| width(&row[at])).chain([width(&table.columns[at])]).max().unwrap_or(0))
        .collect();
    let line = |row: &[String]| {
        let cells = row.iter().zip(&widths).map(|(cell, wide)| format!("{cell}{}", " ".repeat(wide - width(cell))));
        format!("| {} |\n", cells.collect::<Vec<_>>().join(" | "))
    };
    let wide = widths.iter().sum::<usize>() + 3 * widths.len().saturating_sub(1) + 4;
    let rule = |mark: &str| format!("{}\n", mark.repeat(wide));
    let mut out = String::new();
    if table.columns.is_empty() {
        out.push_str("==== No variables ====\n");
    }
    out.push_str(&(rule("-") + &line(&table.columns) + &rule("=")));
    rows.iter().for_each(|row| out.push_str(&line(row)));
    out + &rule("-")
}

/// `iri` with a prefix for its beginning: the first that fits, in the order a map of
/// them has, or else the one of the namespace an XML name would leave. `None` where
/// neither leaves a name that can stand after a prefix.
fn short_name(iri: &str, prefixes: &[(String, String)]) -> Option<String> {
    use crate::io::jena_ttl::{is_pn_chars, is_pn_chars_u};
    use crate::sparql::jena_order as jo;
    let can_stand = |name: &str| {
        let last = name.chars().count().saturating_sub(1);
        name.chars().enumerate().all(|(at, c)| match at {
            0 => is_pn_chars_u(c) || c.is_ascii_digit() || c == '%',
            _ => is_pn_chars(c) || matches!(c, ':' | '%') || c == '.' && at < last,
        })
    };
    let named = |prefix: &str, name: &str| {
        (!prefix.starts_with('_') && can_stand(prefix) && can_stand(name)).then(|| format!("{prefix}:{name}"))
    };
    let hashes: Vec<i32> = prefixes.iter().map(|(prefix, _)| jo::java_string_hash(prefix)).collect();
    let mut in_order = jo::shared_map_order(&hashes).into_iter().map(|at| &prefixes[at]);
    let first = in_order.find_map(|(prefix, namespace)| Some((prefix, iri.strip_prefix(namespace.as_str())?)));
    first.and_then(|(prefix, name)| named(prefix, name)).or_else(|| {
        let (namespace, name) = iri.split_at(crate::io::graph_rdfxml::split(iri));
        let (prefix, _) = prefixes.iter().rfind(|(_, own)| !name.is_empty() && own == namespace)?;
        named(prefix, name)
    })
}

/// A table as SPARQL Query Results JSON.
fn json_table(table: &QueryTable) -> String {
    let quoted = |s: &str| {
        let mut out = String::from("\"");
        for c in s.chars() {
            match c {
                // `</` would end a script the JSON is put in.
                '/' if out.ends_with('<') => out.push_str("\\/"),
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                '\0'..=' ' | '\u{7f}'..='\u{9f}' | '\u{2000}'..='\u{20ff}' if c != ' ' => {
                    out.push_str(&format!("\\u{:04X}", c as u32));
                }
                c => out.push(c),
            }
        }
        out + "\""
    };
    let value = |cell: &str| {
        if let Some(iri) = cell.strip_prefix('<').and_then(|c| c.strip_suffix('>')) {
            return format!("\"type\": \"uri\" , \"value\": {}", quoted(iri));
        }
        if let Some(label) = cell.strip_prefix("_:") {
            return format!("\"type\": \"bnode\" , \"value\": {}", quoted(label));
        }
        let (text, language, datatype) = crate::cmd::query::literal_parts(cell);
        let kind = match language {
            Some(language) => format!("\"xml:lang\": {} , ", quoted(&language)),
            None if datatype == "http://www.w3.org/2001/XMLSchema#string" => String::new(),
            None => format!("\"datatype\": {} , ", quoted(&datatype)),
        };
        format!("\"type\": \"literal\" , {kind}\"value\": {}", quoted(&text))
    };
    let variables: Vec<String> = table.columns.iter().map(|c| quoted(c)).collect();
    let rows = table.tsv_rows.iter().map(|row| {
        let bound = table.columns.iter().zip(row).filter(|(_, cell)| !cell.is_empty());
        let bindings: Vec<String> =
            bound.map(|(c, cell)| format!("\n        {}: {{ {} }}", quoted(c), value(cell))).collect();
        format!("{{ {}\n      }}", bindings.join(" ,"))
    });
    format!(
        "{{ \"head\": {{\n    \"vars\": [ {} ]\n  }} ,\n  \"results\": {{\n    \"bindings\": [\n      {}\n    ]\n  }}\n}}\n",
        variables.join(" , "),
        rows.collect::<Vec<_>>().join(" ,\n      ")
    )
}


/// A term of a CONSTRUCT template: a variable, a fixed IRI, or one of the
/// template's own blank nodes (a fresh node is minted for it per solution).
#[derive(Debug, Clone)]
enum TTerm {
    Var(String),
    Iri(String),
    Bnode(usize),
}

/// Parse a CONSTRUCT template into triples, in the order they are stated. A
/// bracketed blank-node block emits its own triples first, then the triple
/// that references it. One level of nesting is enough for every recipe this
/// serves; `None` for anything else (a literal, a collection, deeper nesting).
fn parse_template(block: &str, prefixes: &[(String, String)]) -> Option<Vec<(TTerm, TTerm, TTerm)>> {
    const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    let expand = |t: &str| -> Option<TTerm> {
        if let Some(v) = t.strip_prefix('?').or_else(|| t.strip_prefix('$')) {
            return Some(TTerm::Var(v.to_string()));
        }
        if let Some(i) = t.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            return Some(TTerm::Iri(i.to_string()));
        }
        if t == "a" {
            return Some(TTerm::Iri(RDF_TYPE.to_string()));
        }
        let (name, local) = t.split_once(':')?;
        let (_, ns) = prefixes.iter().find(|(n, _)| n == name)?;
        Some(TTerm::Iri(format!("{ns}{local}")))
    };
    // Tokenize: leading `[`s and trailing `]`/`;`/`,`/`.` runs split off each
    // whitespace token, in order.
    let mut tokens: Vec<String> = Vec::new();
    for raw in block.split_whitespace() {
        let mut t = raw;
        while let Some(rest) = t.strip_prefix('[') {
            tokens.push("[".into());
            t = rest;
        }
        let mut ends: Vec<char> = Vec::new();
        while t.len() > 1 || (t.len() == 1 && matches!(t.chars().next(), Some('.' | ';' | ',' | ']'))) {
            let c = t.chars().last().unwrap();
            if matches!(c, '.' | ';' | ',' | ']') && t.len() > 1 {
                ends.push(c);
                t = &t[..t.len() - 1];
            } else if t.len() == 1 && matches!(c, '.' | ';' | ',' | ']') {
                ends.push(c);
                t = "";
                break;
            } else {
                break;
            }
        }
        if !t.is_empty() {
            if t.starts_with('"') {
                return None;
            }
            tokens.push(t.to_string());
        }
        for c in ends.into_iter().rev() {
            tokens.push(c.to_string());
        }
    }

    let mut out: Vec<(TTerm, TTerm, TTerm)> = Vec::new();
    let mut bnodes = 0usize;
    let mut i = 0usize;
    // subject predicateObjectList '.' …, with `[ … ]` as an object only.
    while i < tokens.len() {
        let subject = expand(&tokens[i])?;
        i += 1;
        loop {
            let predicate = expand(tokens.get(i)?)?;
            i += 1;
            loop {
                let tok = tokens.get(i)?;
                let object = if tok == "[" {
                    let b = bnodes;
                    bnodes += 1;
                    i += 1;
                    // The block's own predicate-object list, emitted before the
                    // enclosing triple.
                    loop {
                        let p = expand(tokens.get(i)?)?;
                        i += 1;
                        let o = {
                            let t = tokens.get(i)?;
                            if t == "[" {
                                return None;
                            }
                            expand(t)?
                        };
                        i += 1;
                        out.push((TTerm::Bnode(b), p, o));
                        match tokens.get(i).map(String::as_str) {
                            Some(";") => {
                                i += 1;
                                if tokens.get(i).map(String::as_str) == Some("]") {
                                    i += 1;
                                    break;
                                }
                            }
                            Some("]") => {
                                i += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                    TTerm::Bnode(b)
                } else {
                    let o = expand(tok)?;
                    i += 1;
                    o
                };
                out.push((subject.clone(), predicate.clone(), object));
                if tokens.get(i).map(String::as_str) == Some(",") {
                    i += 1;
                    continue;
                }
                break;
            }
            match tokens.get(i).map(String::as_str) {
                Some(";") => {
                    i += 1;
                    // A trailing `;` before `.` is legal.
                    if tokens.get(i).map(String::as_str) == Some(".") {
                        i += 1;
                        break;
                    }
                }
                Some(".") => {
                    i += 1;
                    break;
                }
                None => break,
                _ => return None,
            }
        }
    }
    Some(out)
}

/// The list a `VALUES ?v { <iri> … }` block states, with its variable, in
/// order. `None` when the query has no such block or it holds anything but
/// IRIs.
fn values_list(sparql: &str) -> Option<(String, Vec<String>)> {
    let upper = sparql.to_ascii_uppercase();
    // The keyword stands alone: a name that merely contains the letters (an
    // `owl:someValuesFrom` in the template) is not it.
    let mut at = None;
    let mut from = 0usize;
    while let Some(rel) = upper[from..].find("VALUES") {
        let i = from + rel;
        from = i + 6;
        let before_ok = i == 0
            || !upper.as_bytes()[i - 1].is_ascii_alphanumeric()
                && upper.as_bytes()[i - 1] != b'_';
        let after_ok = upper
            .as_bytes()
            .get(i + 6)
            .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_');
        if before_ok && after_ok {
            at = Some(i);
            break;
        }
    }
    let rest = &sparql[at? + 6..];
    let var = rest.split_whitespace().next()?;
    let var = var.strip_prefix('?').or_else(|| var.strip_prefix('$'))?.to_string();
    let open = rest.find('{')?;
    let close = rest[open..].find('}')? + open;
    let mut list = Vec::new();
    for t in rest[open + 1..close].split_whitespace() {
        let iri = t.strip_prefix('<')?.strip_suffix('>')?;
        list.push(iri.to_string());
    }
    Some((var, list))
}

/// Evaluate a CONSTRUCT whose WHERE is driven by a `VALUES` list and write the
/// graph in the pretty Turtle layout: solutions in the list's order, one fresh
/// blank node per bracketed template block per solution, subjects read back in
/// the graph's slot order. `None` when the query is not this shape, and the
/// caller keeps the plain serializer.
fn jena_construct(store: &Store, sparql: &str) -> Result<Option<Vec<u8>>> {
    use crate::io::jena_ttl::{write_pretty, Dialect, JNode, JenaGraph};
    const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
    let upper = sparql.to_ascii_uppercase();
    let Some(kw) = upper.find("CONSTRUCT") else { return Ok(None) };
    // The template block, brace-matched.
    let Some(open) = sparql[kw..].find('{').map(|o| o + kw) else { return Ok(None) };
    let mut depth = 0usize;
    let mut close = open;
    for (k, c) in sparql[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close = open + k;
                    break;
                }
            }
            _ => {}
        }
    }
    if close <= open {
        return Ok(None);
    }
    let dbg = std::env::var_os("OM_SCAN_DEBUG").is_some();
    let prefixes = crate::sparql::query_prefixes(sparql);
    let Some(template) = parse_template(&sparql[open + 1..close], &prefixes) else {
        if dbg { eprintln!("[arq-ttl] template parse failed"); }
        return Ok(None);
    };
    if dbg { eprintln!("[arq-ttl] template={template:?}"); }
    let Some((dvar, values)) = values_list(sparql) else {
        if dbg { eprintln!("[arq-ttl] no VALUES"); }
        return Ok(None) };
    if dbg { eprintln!("[arq-ttl] values var={dvar} n={}", values.len()); }
    let mut rank: std::collections::HashMap<&str, usize> = Default::default();
    for (k, v) in values.iter().enumerate() {
        rank.entry(v.as_str()).or_insert(k);
    }
    // The same solutions, as a SELECT.
    let select = format!("{}SELECT *{}", &sparql[..kw], &sparql[close + 1..]);
    let (query, order) = prepared(&select)?;
    let solved = query.evaluate(store, |results| {
        let QueryResults::Solutions(solutions) = results else { return Ok(None) };
        let vars: Vec<String> =
            solutions.variables().iter().map(|v| v.as_str().to_string()).collect();
        let mut rows: Vec<Vec<Option<Term>>> = Vec::new();
        for sol in solutions {
            let sol = sol.map_err(|e| anyhow!("solution: {e}"))?;
            rows.push((0..vars.len()).map(|i| sol.get(i).cloned()).collect());
        }
        Ok(Some(order.apply(vars, rows)))
    })?;
    let Some((vars, rows)) = solved else { return Ok(None) };
    let Some(dcol) = vars.iter().position(|v| *v == dvar) else { return Ok(None) };
    // Group rows under the driving value, groups in the list's order.
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut group_of: std::collections::HashMap<String, usize> = Default::default();
    for (r, row) in rows.iter().enumerate() {
        let Some(Some(Term::NamedNode(n))) = row.get(dcol) else { return Ok(None) };
        let key = n.as_str();
        let g = match group_of.get(key) {
            Some(&g) => g,
            None => {
                let Some(&k) = rank.get(key) else { return Ok(None) };
                groups.push((k, Vec::new()));
                group_of.insert(key.to_string(), groups.len() - 1);
                groups.len() - 1
            }
        };
        groups[g].1.push(r);
    }
    groups.sort_by_key(|(k, _)| *k);

    let mut graph = JenaGraph::default();
    let mut minted = 0usize;
    for (_, group) in &groups {
        for &r in group {
            let row = &rows[r];
            // The blank nodes this solution mints, by template block.
            let mut fresh: std::collections::HashMap<usize, String> = Default::default();
            let mut node_of = |t: &TTerm| -> Option<Option<JNode>> {
                match t {
                    TTerm::Iri(u) => Some(Some(JNode::Iri(u.clone()))),
                    TTerm::Bnode(b) => {
                        let label = fresh.entry(*b).or_insert_with(|| {
                            let l = format!("b{minted}");
                            minted += 1;
                            l
                        });
                        Some(Some(JNode::Bnode(label.clone())))
                    }
                    TTerm::Var(v) => {
                        let col = vars.iter().position(|c| c == v)?;
                        Some(match &row[col] {
                            Some(Term::NamedNode(n)) => {
                                Some(JNode::Iri(n.as_str().to_string()))
                            }
                            Some(Term::Literal(l)) => Some(JNode::Lit {
                                lex: l.value().to_string(),
                                lang: l.language().map(|s| s.to_string()),
                                dt: (l.language().is_none()
                                    && l.datatype().as_str() != XSD_STRING)
                                    .then(|| l.datatype().as_str().to_string()),
                            }),
                            None => None,
                            _ => return None,
                        })
                    }
                }
            };
            for (ts, tp, to) in &template {
                let (Some(s), Some(p), Some(o)) = (match node_of(ts) {
                    Some(x) => x,
                    None => return Ok(None),
                }, match node_of(tp) {
                    Some(x) => x,
                    None => return Ok(None),
                }, match node_of(to) {
                    Some(x) => x,
                    None => return Ok(None),
                }) else {
                    continue;
                };
                let JNode::Iri(p) = p else { continue };
                if matches!(s, JNode::Lit { .. }) {
                    continue;
                }
                graph.add(s, &p, o);
            }
        }
    }
    if graph.is_empty() {
        if dbg { eprintln!("[arq-ttl] empty graph"); }
        return Ok(None);
    }
    let w = write_pretty(&graph, &prefixes, Dialect::Arq);
    if dbg && w.is_none() { eprintln!("[arq-ttl] writer refused the graph"); }
    Ok(w)
}
