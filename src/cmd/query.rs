//! `query` — run a SPARQL SELECT/ASK/CONSTRUCT over the ontology.
//!
//! Supports repeatable `--query <FILE> <OUTPUT>`, `--queries <FILE>...`, single
//! `--query`/`--query-string`, multiple `--update <FILE>` (SPARQL UPDATE applied
//! to the model), result `--format` (tsv/csv/json), and `--output-dir`.
//! Evaluation is always in memory; `--tdb` and its companions additionally
//! materialize an on-disk dataset, and `--tdb true` also orders a solution table
//! with no `ORDER BY` by each term's first appearance in the `--input` file.

use std::path::PathBuf;

use anyhow::{anyhow, bail, Context};
use clap::Args as ClapArgs;
use oxigraph::io::{RdfFormat, RdfParser};
use oxigraph::model::GraphNameRef;
use oxigraph::store::Store;

use crate::cmd::Switch;
use crate::io::Format;
use crate::sparql::{query_prefixes, QueryOutput, QueryTable, Queryable};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether `--update`'s round trip keeps the document format's prefixes.
///
/// An update rebuilds the document from its triples, so a prefix no triple uses
/// survives only if the document format's prefix map is carried across. Which
/// way a repo wants it is resolved at INGEST and recorded as
/// `Plan::emulate_robot_version` — execution sets this once, from the plan
/// (`build::set_robot_behaviours`). There is deliberately no environment
/// override: it decides artefact bytes.
static UPDATE_KEEPS_PREFIXES: AtomicBool = AtomicBool::new(true);

/// Set whether `--update` keeps the document's prefixes — see the static above.
pub fn set_update_keeps_prefixes(on: bool) {
    UPDATE_KEEPS_PREFIXES.store(on, Ordering::Relaxed);
}

fn update_keeps_prefixes() -> bool {
    UPDATE_KEEPS_PREFIXES.load(Ordering::Relaxed)
}

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// Run a SPARQL query. The two-value form takes a query `<FILE>` and an
    /// `<OUTPUT>` file (repeatable); a lone `--query <FILE>` writes the
    /// result to --output / stdout instead.
    #[arg(short = 'q', long, value_names = ["FILE", "OUTPUT"], num_args = 1..=2, conflicts_with = "query_string")]
    pub query: Vec<PathBuf>,
    /// Inline SPARQL query string.
    #[arg(long)]
    pub query_string: Option<String>,
    /// Run a SPARQL CONSTRUCT query (REPEATABLE), writing each constructed RDF
    /// graph to its OUTPUT (or, with a lone trailing FILE, to --output /
    /// stdout). The serialization format follows --format when it names an RDF
    /// syntax (ttl/turtle, nt/ntriples, rdfxml/owl, jsonld), else the OUTPUT
    /// extension, else Turtle.
    #[arg(short = 'c', long = "construct", value_names = ["FILE", "OUTPUT"], num_args = 1..=2)]
    pub construct: Vec<PathBuf>,
    /// Run a SPARQL SELECT query (REPEATABLE), writing each result table to its
    /// OUTPUT (or, with a lone trailing FILE, to --output / stdout). Equivalent
    /// to --query for a SELECT. EFO's `all_reports` and CL's `custom_reports`
    /// pass seven and five pairs.
    #[arg(short = 's', long = "select", value_names = ["FILE", "OUTPUT"], num_args = 1..=2)]
    pub select: Vec<PathBuf>,
    /// Run one or more SPARQL queries `<FILE> <OUTPUT>` (repeatable). Each pair
    /// runs the query in FILE and writes its result table to OUTPUT in the
    /// chosen --format.
    #[arg(long = "query-pair", value_names = ["FILE", "OUTPUT"], num_args = 2)]
    pub query_pairs: Vec<PathBuf>,
    /// Verify/run one or more SPARQL query files (repeatable). Results go to
    /// --output-dir (one file per query) or stdout.
    #[arg(short = 'Q', long = "queries", num_args = 1..)]
    pub queries: Vec<PathBuf>,
    /// Apply one or more SPARQL UPDATE files to the model before output
    /// (repeatable). The updated model is what gets passed along the chain and
    /// saved by --output.
    #[arg(short = 'u', long = "update", num_args = 1..)]
    pub update: Vec<PathBuf>,
    /// Output file for a single query (defaults to stdout).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Directory for query outputs. Used by --queries.
    #[arg(short = 'O', long = "output-dir")]
    pub output_dir: Option<PathBuf>,
    /// Result format: csv, tsv, json, txt, or an RDF syntax for CONSTRUCT. The
    /// default is EMPTY, meaning "not given": an absent `--format` means "derive
    /// it", from the OUTPUT file's extension and then from the query form (see
    /// [`resolve_result_format`]). A hard `tsv` default would silently write TSV
    /// into every `.csv` output. `allow_hyphen_values`, because the next token is
    /// taken whatever it looks like, and OBA's build writes `--format --csv` — a
    /// typo whose `tmp/pre_seed.txt` is expected to come out as CSV.
    #[arg(short, long, default_value = "", allow_hyphen_values = true)]
    pub format: String,
    /// Load imports as named graphs and set the DEFAULT graph to the union of
    /// them all, so the query sees the root ontology plus its whole import
    /// closure; without the flag it sees only the root's own axioms. CL, UBERON
    /// and OBA all use `query -f tsv --use-graphs true` for their SPARQL exports.
    #[arg(short = 'g', long = "use-graphs", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub use_graphs: Option<Switch>,
    /// Load RDF onto disk via TDB. Accepted for compatibility; owlmake
    /// always evaluates in memory.
    #[arg(short = 't', long = "tdb", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub tdb: Option<Switch>,
    /// Keep the TDB directory. No-op (no TDB).
    #[arg(short = 'k', long = "keep-tdb-mappings", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub keep_tdb_mappings: Option<Switch>,
    /// TDB directory. No-op (no TDB).
    #[arg(short = 'd', long = "tdb-directory")]
    pub tdb_directory: Option<PathBuf>,
    /// Create a TDB directory without querying. Accepted for compatibility;
    /// owlmake always evaluates in memory and never creates a TDB store, so
    /// this is a no-op.
    #[arg(short = 'C', long = "create-tdb", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub create_tdb: Option<Switch>,
    /// Store intermediate --update results in a temporary file to reduce heap
    /// usage. TDB-only; accepted for compatibility and a no-op in the in-
    /// memory engine.
    #[arg(short = 'y', long = "temporary-file", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub temporary_file: Option<Switch>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

/// How to serialize a SPARQL result table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ResultFormat {
    Tsv,
    Csv,
    Json,
    /// The ASK default: a bare `true`/`false` line — no header, no quoting.
    Txt,
}

/// The marker prefixed to a literal's datatype IRI while it sits in the store.
const LITERAL_MASK: &str = "urn:owlmake:lexical:";

/// The datatypes oxigraph's storage layer encodes as a parsed VALUE rather than
/// as a lexical form (`EncodedTerm::{Float,Double,Integer,Decimal,DateTime,…}`),
/// so that `"0.0"^^xsd:float` comes back out of the store as `"0"^^xsd:float` and
/// `"0"^^xsd:short` as `"0"^^xsd:integer`.
fn value_encoded_datatype(dt: &str) -> bool {
    matches!(
        dt.strip_prefix("http://www.w3.org/2001/XMLSchema#"),
        Some(
            "float"
                | "double"
                | "integer"
                | "byte"
                | "short"
                | "int"
                | "long"
                | "unsignedByte"
                | "unsignedShort"
                | "unsignedInt"
                | "unsignedLong"
                | "positiveInteger"
                | "negativeInteger"
                | "nonPositiveInteger"
                | "nonNegativeInteger"
                | "decimal"
                | "dateTime"
                | "dateTimeStamp"
                | "time"
                | "date"
                | "gYearMonth"
                | "gYear"
                | "gMonthDay"
                | "gDay"
                | "gMonth"
                | "duration"
                | "yearMonthDuration"
                | "dayTimeDuration"
        )
    )
}

/// Load `rdf` into `store` with every literal's exact lexical form and datatype
/// intact: a SPARQL UPDATE that never mentions a literal must leave its spelling
/// alone.
///
/// oxigraph stores the datatypes above as parsed values, so the lexical form is
/// whatever its writer chooses to print — `"0.0"^^xsd:float` becomes `"0"`, and
/// `"0"^^xsd:short` loses `short` for `integer`. A literal whose spelling the
/// store would not give back is therefore stored under a MARKED datatype the
/// encoder has no native form for, so it is kept as a lexical form; the marker
/// comes back off the dumped bytes in [`unmask_literals`]. Literals the store
/// does reproduce exactly are left as they are, so SPARQL keeps its numeric and
/// date semantics for every value that is written canonically.
fn load_preserving_literals(store: &Store, rdf: &[u8]) -> anyhow::Result<()> {
    use oxigraph::model::{Literal, NamedNode, Quad, Term};
    use std::collections::HashMap;

    let probe = Store::new().map_err(|e| anyhow!("store init: {e}"))?;
    let subj = NamedNode::new_unchecked(format!("{LITERAL_MASK}probe"));
    let pred = NamedNode::new_unchecked(format!("{LITERAL_MASK}probe"));
    // (datatype, lexical form) -> does the store give the same spelling back?
    let mut preserved: HashMap<(String, String), bool> = HashMap::new();
    let mut roundtrips = |lex: &str, dt: &str| -> anyhow::Result<bool> {
        let k = (dt.to_string(), lex.to_string());
        if let Some(&hit) = preserved.get(&k) {
            return Ok(hit);
        }
        let lit = Literal::new_typed_literal(lex, NamedNode::new_unchecked(dt));
        let q = Quad::new(subj.clone(), pred.clone(), lit, GraphNameRef::DefaultGraph);
        probe.insert(&q).map_err(|e| anyhow!("literal probe: {e}"))?;
        let back = probe
            .iter()
            .next()
            .transpose()
            .map_err(|e| anyhow!("literal probe: {e}"))?;
        let same = match back.as_ref().map(|q| &q.object) {
            Some(Term::Literal(l)) => l.value() == lex && l.datatype().as_str() == dt,
            _ => false,
        };
        probe.clear().map_err(|e| anyhow!("literal probe: {e}"))?;
        preserved.insert(k, same);
        Ok(same)
    };

    for quad in RdfParser::from_format(RdfFormat::RdfXml).for_slice(rdf) {
        let mut quad = quad.map_err(|e| anyhow!("loading ontology triples: {e}"))?;
        if let Term::Literal(l) = &quad.object {
            let dt = l.datatype().as_str().to_string();
            if value_encoded_datatype(&dt) && !roundtrips(l.value(), &dt)? {
                quad.object = Literal::new_typed_literal(
                    l.value(),
                    NamedNode::new_unchecked(format!("{LITERAL_MASK}{dt}")),
                )
                .into();
            }
        }
        store.insert(&quad).map_err(|e| anyhow!("loading ontology triples: {e}"))?;
    }
    Ok(())
}

/// Strip the datatype marker [`load_preserving_literals`] applied, restoring each
/// masked literal's original datatype IRI in the dumped RDF/XML. Only the
/// `rdf:datatype` attribute is rewritten, so a literal whose own text happens to
/// contain the marker is left alone.
fn unmask_literals(dumped: Vec<u8>) -> Vec<u8> {
    let marked = format!("rdf:datatype=\"{LITERAL_MASK}");
    if !dumped.windows(marked.len()).any(|w| w == marked.as_bytes()) {
        return dumped;
    }
    String::from_utf8_lossy(&dumped)
        .replace(marked.as_str(), "rdf:datatype=\"")
        .into_bytes()
}

/// A `GROUP_CONCAT` column: which output column it is, the separator, and the
/// predicate whose objects it concatenates.
struct ConcatCol {
    col: usize,
    sep: String,
    predicate: String,
}

/// Find each `(GROUP_CONCAT(DISTINCT ?v;SEPARATOR="X") AS ?col)` in the query and
/// the predicate that binds `?v` in the WHERE clause, so the concatenated values
/// can be put into the per-subject hash-bucket order released report files carry
/// (computed by `sparql::jena_order`); a different order would rewrite every such
/// cell in every release diff. Only the simple shape MONDO uses is recognised;
/// anything else is left alone.
fn concat_columns(sparql: &str, columns: &[String]) -> Vec<ConcatCol> {
    let mut out = Vec::new();
    let prefixes = query_prefixes(sparql);
    let mut rest = sparql;
    while let Some(i) = rest.to_ascii_uppercase().find("GROUP_CONCAT") {
        let after = &rest[i + "GROUP_CONCAT".len()..];
        let Some(close) = after.find(')') else { break };
        let inner = &after[..close];
        let tail = &after[close..];
        // the aggregated variable
        let var = inner
            .split(|c: char| c == '(' || c == ';' || c.is_whitespace())
            .find(|t| t.starts_with('?'))
            .map(|t| t.trim_start_matches('?').to_string());
        let sep = inner
            .split_once("SEPARATOR")
            .and_then(|(_, r)| r.split_once('"'))
            .and_then(|(_, r)| r.split_once('"'))
            .map(|(v, _)| v.to_string())
            .unwrap_or_else(|| " ".to_string());
        // `AS ?col`
        let col_name = tail
            .split_once(" AS ")
            .or_else(|| tail.split_once(" as "))
            .and_then(|(_, r)| r.split(|c: char| c == ')' || c.is_whitespace()).find(|t| t.starts_with('?')))
            .map(|t| t.trim_start_matches('?').to_string());
        if let (Some(var), Some(col_name)) = (var, col_name) {
            if let Some(col) = columns.iter().position(|c| *c == col_name) {
                if let Some(p) = predicate_binding(sparql, &var, &prefixes) {
                    out.push(ConcatCol { col, sep: sep.clone(), predicate: p });
                }
            }
        }
        rest = &rest[i + "GROUP_CONCAT".len()..];
    }
    out
}

/// The predicate of the first `?s <pred> ?var` pattern binding `var`.
///
/// The pattern is found by TOKEN, not by line shape: `?cls oio:hasDbXref ?xref`
/// binds `?xref` whether it stands alone, is closed by a `.`/`;`, or sits inside
/// an `OPTIONAL { … }` on one line. Punctuation and grouping braces are stripped
/// from each token before it is compared, and the predicate is the nearest
/// preceding token that is neither.
fn predicate_binding(sparql: &str, var: &str, prefixes: &[(String, String)]) -> Option<String> {
    let needle = format!("?{var}");
    // Only the WHERE clause binds; the projection mentions the variable too.
    let body = match sparql.to_ascii_uppercase().find("WHERE") {
        Some(i) => &sparql[i..],
        None => sparql,
    };
    fn clean(t: &str) -> &str {
        t.trim_matches(|c: char| matches!(c, '.' | ';' | ',' | '{' | '}' | '(' | ')'))
    }
    let toks: Vec<&str> = body.split_whitespace().map(clean).filter(|t| !t.is_empty()).collect();
    for (i, t) in toks.iter().enumerate() {
        if *t != needle || i == 0 {
            continue;
        }
        let p = toks[i - 1];
        if let Some(iri) = p.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            return Some(iri.to_string());
        }
        if let Some((name, local)) = p.split_once(':') {
            if let Some((_, ns)) = prefixes.iter().find(|(n, _)| n == name) {
                return Some(format!("{ns}{local}"));
            }
        }
    }
    None
}

/// Re-order every `GROUP_CONCAT` cell into the per-subject hash-bucket order.
fn apply_jena_concat_order(table: &mut QueryTable, q: &Queryable, cols: &[ConcatCol]) {
    use crate::sparql::jena_order as jo;
    // The renderer reads `tsv_rows` for TSV and `rows` for CSV, so both need it.
    let n = table.rows.len();
    for r in 0..n {
        let Some(subj) = table.rows[r].first().cloned() else { continue };
        let subj = subj.trim_start_matches('<').trim_end_matches('>').to_string();
        let s = jo::node_hash(&subj);
        // The slot a triple takes depends on the WHOLE bunch: every triple with
        // that subject competes for the same slots, so a concatenated value
        // displaced by an `rdfs:label` that hashed to its slot comes out later than
        // its own hash says. Where the subject cannot be read as a bunch at all,
        // only the concatenated values are placed, which reproduces the order just
        // when nothing else collides with them.
        let bunch_slots: Option<(Vec<(String, String, Option<i32>)>, Vec<usize>)> =
            q.subject_bunch(&subj).map(|b| {
                let hashes: Vec<Option<i32>> = b
                    .iter()
                    .map(|(pred, _, oh)| {
                        oh.map(|oh| jo::triple_hash(s, jo::node_hash(pred), oh))
                    })
                    .collect();
                let order = jo::bunch_order(&hashes);
                let mut rank = vec![usize::MAX; b.len()];
                for (k, &i) in order.iter().enumerate() {
                    rank[i] = k;
                }
                (b, rank)
            });
        let size = q.subject_triple_count(&subj);
        let fallback_cap = jo::capacity_for(size);
        if bunch_slots.is_none() && fallback_cap.is_none() {
            continue;
        }
        for c in cols {
            let p = jo::node_hash(&c.predicate);
            // Derive the permutation from the plain `rows` cell (bare lexical
            // forms), then apply it to both representations.
            let Some(cell) = table.rows[r].get(c.col).cloned() else { continue };
            let parts: Vec<String> =
                cell.split(c.sep.as_str()).map(|x| x.to_string()).collect();
            if parts.len() < 2 {
                continue;
            }
            // The bunch names the concatenated VALUES, so a value that contains
            // the separator — an xref carrying a quoted note — is still one value.
            // Take the order straight from the bunch whenever it accounts for the
            // whole cell; splitting the cell on the separator would cut such a
            // value in half and leave both halves unplaceable.
            let ordered = bunch_slots.as_ref().and_then(|(b, slot_of)| {
                let mut order: Vec<(usize, &str)> = Vec::new();
                for (i, (pred, lex, _)) in b.iter().enumerate() {
                    if *pred != c.predicate {
                        continue;
                    }
                    if slot_of[i] == usize::MAX {
                        return None;
                    }
                    order.push((slot_of[i], lex.as_str()));
                }
                if order.len() < 2 {
                    return None;
                }
                order.sort();
                let joined =
                    order.iter().map(|(_, l)| *l).collect::<Vec<_>>().join(&c.sep);
                same_fragments(&joined, &cell, &c.sep).then_some(joined)
            });
            if let Some(joined) = ordered {
                rewrite_cell(table, r, c.col, &cell, joined);
                continue;
            }
            // Insert with DOWNWARD linear probing, then read the slots out
            // ascending. On a collision the later insert takes the lower slot
            // and so comes FIRST — MONDO:0015812's 6739 and 6749 both hash to
            // 72 at capacity 79, and 6739 has to come out before 6749.
            let mut idx: Vec<usize> = (0..parts.len()).collect();
            if let Some((b, slot_of)) = &bunch_slots {
                let mut order: Vec<(usize, &str)> = b
                    .iter()
                    .enumerate()
                    .filter(|(i, (pred, _, _))| {
                        *pred == c.predicate && slot_of[*i] != usize::MAX
                    })
                    .map(|(i, (_, lex, _))| (slot_of[i], lex.as_str()))
                    .collect();
                order.sort();
                let mut rank: std::collections::HashMap<&str, usize> = Default::default();
                for (k, (_, lex)) in order.iter().enumerate() {
                    rank.entry(lex).or_insert(k);
                }
                idx.sort_by_key(|&i| {
                    (rank.get(parts[i].as_str()).copied().unwrap_or(usize::MAX), i)
                });
            } else {
                let Some(cap) = fallback_cap else { continue };
                let mut taken: std::collections::HashMap<i32, usize> = Default::default();
                let mut assigned: Vec<i32> = vec![0; parts.len()];
                for (i, part) in parts.iter().enumerate() {
                    let mut slot = jo::slot(s, p, jo::node_hash(part), cap);
                    while taken.contains_key(&slot) {
                        slot -= 1;
                        if slot < 0 {
                            slot += cap;
                        }
                    }
                    taken.insert(slot, i);
                    assigned[i] = slot;
                }
                idx.sort_by_key(|&i| (assigned[i], i));
            }
            let joined =
                idx.iter().map(|&i| parts[i].as_str()).collect::<Vec<_>>().join(&c.sep);
            rewrite_cell(table, r, c.col, &cell, joined);
        }
    }
}

/// Put the rows of a plain `SELECT` into the order the graph answers its pattern
/// in.
///
/// A pattern with a bound predicate AND object is answered from the object index:
/// every triple with that object sits in one bunch, and the bunch is read out in
/// slot order. That is the OUTER loop. Each solution it produces binds the
/// pattern's subject, so every remaining pattern on that subject is answered from
/// the subject index — the subject's own bunch, again in slot order. That is the
/// INNER loop, and the two together are the row order.
///
/// Only `?v a <T>` is driven from here: it is the shape whose bunch the document
/// order is recorded for.
fn apply_jena_scan_order(table: &mut QueryTable, q: &Queryable, sparql: &str) -> bool {
    use crate::sparql::jena_order as jo;
    const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    let dbg = std::env::var_os("OM_SCAN_DEBUG").is_some();
    let prefixes = query_prefixes(sparql);
    let expand = |t: &str| -> Option<String> {
        if let Some(i) = t.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            return Some(i.to_string());
        }
        if t == "a" {
            return Some(RDF_TYPE.to_string());
        }
        let (name, local) = t.split_once(':')?;
        let (_, ns) = prefixes.iter().find(|(n, _)| n == name)?;
        Some(format!("{ns}{local}"))
    };
    let is_var = |t: &str| t.starts_with('?') || t.starts_with('$');
    let col_of = |t: &str| -> Option<usize> {
        let v = t.strip_prefix('?').or_else(|| t.strip_prefix('$'))?;
        table.columns.iter().position(|c| c == v)
    };
    let patterns = main_patterns(sparql);
    // The pattern with the most bound terms drives the loop, and `?v a <T>` is the
    // shape whose bunch the document order is recorded for.
    // A pattern that binds a variable against a BOUND object fixes the order the
    // graph answers in, and so drives the rows. `?v a <T>` does that directly and is
    // preferred wherever it appears; an arbitrary-length path `?v <p>* <T>` does it
    // by walking back from the object, and drives the order when there is no type
    // pattern to prefer.
    let typed = patterns.iter().enumerate().find_map(|(i, (s, p, o))| {
        let v = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        (expand(p).as_deref() == Some(RDF_TYPE) && !is_var(o))
            .then(|| (i, v.to_string(), expand(o)))
            .and_then(|(i, v, o)| o.map(|o| (i, v, o)))
    });
    let path = patterns.iter().enumerate().find_map(|(i, (s, p, o))| {
        let v = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        let pred = p.strip_suffix('*')?;
        if is_var(o) {
            return None;
        }
        Some((i, v.to_string(), expand(o)?, expand(pred)?))
    });
    // `?v <p> <O>` with both terms bound is answered from the object index too:
    // the object's whole bunch in slot order, filtered to the pattern's
    // predicate — `object_subjects` is that order. Preferred only when neither
    // shape above appears.
    let fixed = patterns.iter().enumerate().find_map(|(i, (s, p, o))| {
        let v = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        if is_var(p) || is_var(o) || p.ends_with('*') {
            return None;
        }
        let pe = expand(p)?;
        if pe == RDF_TYPE {
            return None;
        }
        Some((i, v.to_string(), expand(o)?, pe))
    });
    // The patterns are answered in the order they are written, a path apart from
    // the triples around it: a path that opens the block is answered first and
    // binds its variable before any other pattern is asked, whatever they fix.
    let path_leads = path.as_ref().is_some_and(|(i, ..)| *i == 0);
    let (i, var, obj, path_pred, fixed_pred) = match (typed, path, fixed) {
        (_, Some((i, v, o, pred)), _) if path_leads => (i, v, o, Some(pred), None),
        (Some((i, v, o)), _, _) => (i, v, o, None, None),
        (None, Some((i, v, o, pred)), _) => (i, v, o, Some(pred), None),
        (None, None, Some((i, v, o, pred))) => (i, v, o, None, Some(pred)),
        (None, None, None) => {
            if dbg {
                eprintln!("[scan] no `?v a <T>`, `?v <p>* <T>` or `?v <p> <O>` pattern to drive");
            }
            return false;
        }
    };
    let Some(col) = table.columns.iter().position(|c| *c == var) else {
        if dbg {
            eprintln!("[scan] {var} is not a column");
        }
        return false;
    };
    // The OPTIONAL groups' patterns rank a subject's rows exactly as a second
    // main pattern would — and when the main block holds nothing but the
    // driving pattern itself, they are all that does.
    let optionals = optional_patterns(sparql);
    let inner: Vec<InnerPattern> = patterns
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .map(|(_, t)| t)
        .chain(optionals.iter())
        .filter(|(s, _, _)| {
            s.strip_prefix('?').or_else(|| s.strip_prefix('$')) == Some(var.as_str())
        })
        .filter_map(|(_, p, o)| {
            Some(InnerPattern {
                predicate: expand(p),
                predicate_col: col_of(p),
                object_col: Some(col_of(o)?),
            })
        })
        .collect();
    // With no second pattern at all, the driving pattern still fixes the order
    // of the subjects; a subject's own rows then keep the order they arrived in.
    // The order the driving pattern binds `var` in: for a type pattern, the bunch
    // of that type's triples; for a path, the walk back from its object.
    let outer: std::collections::HashMap<String, usize> = if let Some(pred) = &fixed_pred {
        let Some(seq) = q.object_subjects(&obj, pred) else {
            if dbg {
                eprintln!("[scan] no object bunch for {obj}");
            }
            return false;
        };
        if seq.len() <= 1 {
            if dbg {
                eprintln!("[scan] object bunch for {obj} holds nothing to order");
            }
            return false;
        }
        let mut m: std::collections::HashMap<String, usize> = Default::default();
        for (k, s) in seq.into_iter().enumerate() {
            m.entry(s).or_insert(k);
        }
        m
    } else { match &path_pred {
        None => {
            let Some(seq) = q.typed_in_order(&obj) else {
                if dbg {
                    eprintln!("[scan] no document order for {obj}");
                }
                return false;
            };
            let p = jo::node_hash(RDF_TYPE);
            let o = jo::node_hash(&obj);
            let hashes: Vec<Option<i32>> = seq
                .iter()
                .map(|s| s.as_ref().map(|s| jo::triple_hash(jo::node_hash(s), p, o)))
                .collect();
            let mut m: std::collections::HashMap<String, usize> = Default::default();
            for (k, &i) in jo::bunch_order(&hashes).iter().enumerate() {
                if let Some(s) = &seq[i] {
                    m.entry(s.clone()).or_insert(k);
                }
            }
            m
        }
        Some(pred) => {
            let seq = q.path_order(&obj, pred);
            if seq.len() <= 1 {
                if dbg {
                    eprintln!("[scan] path {pred}* from {obj} reaches nothing");
                }
                return false;
            }
            seq.into_iter().enumerate().map(|(k, s)| (s, k)).collect()
        }
    }};
    if dbg {
        eprintln!("[scan] var={var} obj={obj} outer={} inner={}", outer.len(), inner.len());
    }
    // The inner rank of every row of one subject, worked out once per subject.
    let mut ranks: Vec<usize> = vec![usize::MAX; table.rows.len()];
    let mut by_subject: std::collections::HashMap<&str, Vec<usize>> = Default::default();
    for (r, row) in table.rows.iter().enumerate() {
        let Some(s) = row.get(col) else { continue };
        by_subject.entry(s.as_str()).or_default().push(r);
    }
    for (subj, rows) in &by_subject {
        let Some(bunch) = q.subject_bunch(subj) else { continue };
        let s = jo::node_hash(subj);
        let hashes: Vec<Option<i32>> = bunch
            .iter()
            .map(|(pred, _, oh)| oh.map(|oh| jo::triple_hash(s, jo::node_hash(pred), oh)))
            .collect();
        let slot_of = {
            let order = jo::bunch_order(&hashes);
            let mut v = vec![usize::MAX; bunch.len()];
            for (k, &i) in order.iter().enumerate() {
                v[i] = k;
            }
            v
        };
        for &r in rows {
            ranks[r] = inner
                .iter()
                .filter_map(|pat| {
                    let want_p = pat.predicate(&table.rows[r]);
                    let want_o = pat.object(&table.rows[r])?;
                    bunch
                        .iter()
                        .enumerate()
                        .find(|(_, (bp, bl, _))| {
                            want_p.is_none_or(|w| w == bp.as_str()) && bl == want_o
                        })
                        .map(|(i, _)| slot_of[i])
                })
                .min()
                .unwrap_or(usize::MAX);
        }
    }
    let alt = filter_disjunction(sparql, &table.columns);
    let alt_rank = |row: &[String]| -> usize {
        let Some((c, terms)) = alt.as_ref() else { return 0 };
        row.get(*c)
            .and_then(|v| terms.iter().position(|t| t == v))
            .unwrap_or(usize::MAX)
    };
    let mut idx: Vec<usize> = (0..table.rows.len()).collect();
    idx.sort_by_key(|&i| {
        let subj = table.rows[i].get(col).map(String::as_str).unwrap_or("");
        (
            alt_rank(&table.rows[i]),
            outer.get(subj).copied().unwrap_or(usize::MAX),
            ranks[i],
            i,
        )
    });
    reorder_rows(table, &idx);
    true
}

/// `?v IN (…)` as the variable and the raw parenthesised list.
///
/// `?v NOT IN (…)` is not this: it excludes rather than enumerates, so it names no
/// alternatives to answer one after another and is left to the filter.
fn in_list(body: &str) -> Option<(&str, &str)> {
    let open = body.find('(')?;
    let (head, rest) = body.split_at(open);
    let mut head = head.split_whitespace();
    let v = head.next()?;
    if !(v.starts_with('?') || v.starts_with('$')) {
        return None;
    }
    if !head.next()?.eq_ignore_ascii_case("IN") || head.next().is_some() {
        return None;
    }
    let list = rest.trim_end().strip_prefix('(')?.strip_suffix(')')?;
    Some((v, list))
}

/// A `FILTER (?v = <A> || ?v = <B> || …)` over one variable, as the column it
/// binds and the terms in the order the disjunction lists them.
///
/// Such a filter is not evaluated as a filter: each disjunct is folded into the
/// pattern as its own alternative, and the alternatives are answered one after
/// another. So the rows come out grouped by disjunct, in this order, whatever
/// order the underlying triples are in.
fn filter_disjunction(sparql: &str, columns: &[String]) -> Option<(usize, Vec<String>)> {
    let prefixes = query_prefixes(sparql);
    let expand = |t: &str| -> Option<String> {
        if let Some(i) = t.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            return Some(i.to_string());
        }
        let (name, local) = t.split_once(':')?;
        let (_, ns) = prefixes.iter().find(|(n, _)| n == name)?;
        Some(format!("{ns}{local}"))
    };
    let upper = sparql.to_ascii_uppercase();
    let mut from = 0usize;
    while let Some(rel) = upper[from..].find("FILTER") {
        let at = from + rel;
        from = at + 6;
        let Some(open) = sparql[at..].find('(').map(|o| o + at) else { continue };
        let mut depth = 0usize;
        let mut close = open;
        for (k, c) in sparql[open..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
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
            continue;
        }
        let body = &sparql[open + 1..close];
        let mut var: Option<&str> = None;
        let mut terms = Vec::new();
        let mut ok = true;
        // `?v IN (<A>, <B>, …)` and `?v = <A> || ?v = <B> || …` state the same
        // disjunction and are answered the same way — one alternative after
        // another — so both spellings fold into the pattern here.
        if let Some((v, list)) = in_list(body) {
            var = Some(v);
            for t in list.split(',') {
                match expand(t.trim()) {
                    Some(iri) => terms.push(iri),
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
        } else if !body.contains("||") || !body.contains('=') {
            continue;
        } else {
        for alt in body.split("||") {
            let Some((l, r)) = alt.split_once('=') else {
                ok = false;
                break;
            };
            let (l, r) = (l.trim(), r.trim());
            let (v, t) = match (l.starts_with('?') || l.starts_with('$'), r.starts_with('?')) {
                (true, false) => (l, r),
                (false, true) => (r, l),
                _ => {
                    ok = false;
                    break;
                }
            };
            if *var.get_or_insert(v) != v {
                ok = false;
                break;
            }
            match expand(t) {
                Some(iri) => terms.push(iri),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        }
        if !ok || terms.len() < 2 {
            continue;
        }
        let name = var?.trim_start_matches(['?', '$']);
        let col = columns.iter().position(|c| c == name)?;
        return Some((col, terms));
    }
    None
}

/// The triple patterns of the query's main pattern block, in the order written,
/// with `;` and `,` continuations expanded.
///
/// Reading stops at the first `OPTIONAL`/`FILTER`/`UNION`/`BIND`/`[`: those add
/// or remove solutions but do not change the loop the rows come out of, and a
/// pattern block that opens one is not one this reproduces.
fn main_patterns(sparql: &str) -> Vec<(String, String, String)> {
    let Some(block) = where_block(sparql) else { return Vec::new() };
    patterns_in(&block)
}

/// The triple patterns an `OPTIONAL { … }` group states, in the order written.
///
/// They are no part of the main block, but they still bind the driving variable's
/// rows against each other, so they rank a subject's rows the same way a second
/// main pattern would. A group naming a blank node is skipped: it binds nothing
/// this can rank by.
fn optional_patterns(sparql: &str) -> Vec<(String, String, String)> {
    let upper = sparql.to_ascii_uppercase();
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = upper[from..].find("OPTIONAL") {
        let at = from + rel;
        from = at + 8;
        let Some(open) = sparql[at..].find('{').map(|o| o + at) else { continue };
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
            continue;
        }
        let body = &sparql[open + 1..close];
        if body.contains('[') {
            continue;
        }
        out.extend(patterns_in(&format!("{body} .")));
        from = close;
    }
    out
}

/// The triple pattern `terms` completes, the subject and the predicate carried
/// over a `;` or a `,` from the pattern before it.
fn completed_pattern(subject: &str, predicate: &str, terms: &[String]) -> Option<(String, String, String)> {
    let (s, p, o) = match terms {
        [s, p, o] => (s.as_str(), p.as_str(), o),
        [p, o] => (subject, p.as_str(), o),
        [o] => (subject, predicate, o),
        _ => return None,
    };
    Some((s.to_string(), p.to_string(), o.clone()))
}

/// The triple patterns of one group, in the order written.
fn patterns_in(block: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut terms: Vec<String> = Vec::new();
    let mut subject = String::new();
    let mut predicate = String::new();
    for raw in block.split_whitespace() {
        let up = raw.to_ascii_uppercase();
        if up.starts_with("OPTIONAL")
            || up.starts_with("FILTER")
            || up.starts_with("UNION")
            || up.starts_with("BIND")
            || raw.starts_with('[')
        {
            // A clause ends the pattern before it, with a `.` between them or
            // without; a `[` is part of one.
            if !raw.starts_with('[') {
                out.extend(completed_pattern(&subject, &predicate, &terms));
            }
            break;
        }
        let mut tok = raw;
        while let Some(rest) = tok.strip_prefix('{') {
            tok = rest;
            terms.clear();
        }
        let mut ends: Vec<char> = Vec::new();
        while tok.len() > 1 {
            let c = tok.chars().last().unwrap();
            if matches!(c, '.' | ';' | ',' | '}') {
                ends.push(c);
                tok = &tok[..tok.len() - 1];
            } else {
                break;
            }
        }
        ends.reverse();
        match tok.chars().next() {
            Some(c) if tok.len() == 1 && matches!(c, '.' | ';' | ',' | '}') => ends.insert(0, c),
            Some(_) => terms.push(tok.to_string()),
            None => {}
        }
        for sep in ends {
            if let Some(pattern) = completed_pattern(&subject, &predicate, &terms) {
                (subject, predicate) = (pattern.0.clone(), pattern.1.clone());
                out.push(pattern);
            }
            terms.clear();
            if sep == '.' || sep == '}' {
                subject.clear();
                predicate.clear();
            }
        }
    }
    out
}

/// A triple pattern on the driving subject, with its predicate and object each
/// either a fixed IRI or the column a variable binds.
struct InnerPattern {
    predicate: Option<String>,
    predicate_col: Option<usize>,
    object_col: Option<usize>,
}

impl InnerPattern {
    fn predicate<'a>(&'a self, row: &'a [String]) -> Option<&'a str> {
        match (&self.predicate, self.predicate_col) {
            (Some(p), _) => Some(p.as_str()),
            (None, Some(c)) => row.get(c).map(String::as_str),
            _ => None,
        }
    }
    fn object<'a>(&self, row: &'a [String]) -> Option<&'a str> {
        row.get(self.object_col?).map(String::as_str)
    }
}

/// Reorder both representations of a table by a row permutation.
fn reorder_rows(table: &mut QueryTable, idx: &[usize]) {
    table.rows = idx.iter().map(|&i| table.rows[i].clone()).collect();
    if table.tsv_rows.len() == idx.len() {
        table.tsv_rows = idx.iter().map(|&i| table.tsv_rows[i].clone()).collect();
    }
}

/// Do two strings hold the same separated fragments, in some order? The check
/// that a reordering only moved values around.
fn same_fragments(a: &str, b: &str, sep: &str) -> bool {
    let mut x: Vec<&str> = a.split(sep).collect();
    let mut y: Vec<&str> = b.split(sep).collect();
    x.sort_unstable();
    y.sort_unstable();
    x == y
}

/// Put `new_plain` in a cell that currently holds `old_plain`, in both the plain
/// and the quoted representation. Quoting escapes character by character, so the
/// quoted body is the escape of the plain cell wherever it sits in the field.
fn rewrite_cell(
    table: &mut QueryTable,
    r: usize,
    col: usize,
    old_plain: &str,
    new_plain: String,
) {
    if let Some(trow) = table.tsv_rows.get_mut(r) {
        if let Some(tcell) = trow.get(col) {
            let old_body = crate::sparql::tsv_escape(old_plain);
            if let Some(at) = tcell.find(&old_body) {
                let pre = tcell[..at].to_string();
                let post = tcell[at + old_body.len()..].to_string();
                let body = crate::sparql::tsv_escape(&new_plain);
                trow[col] = format!("{pre}{body}{post}");
            }
        }
    }
    table.rows[r][col] = new_plain;
}

/// Order of first appearance of every absolute IRI in `path`, which is the order
/// `--tdb true` puts an unordered solution table into. One pass over the raw
/// bytes — no parse, so the order is the document's own text order; a file it
/// cannot read yields `None`, and the caller then leaves the solution order
/// alone.
fn first_appearance_order(path: &std::path::Path) -> Option<std::collections::HashMap<String, usize>> {
    let bytes = std::fs::read(path).ok()?;
    let mut out: std::collections::HashMap<String, usize> = Default::default();
    let mut n = 0usize;
    let mut i = 0usize;
    while i + 7 < bytes.len() {
        if bytes[i] == b'h' && (bytes[i..].starts_with(b"http://") || bytes[i..].starts_with(b"https://")) {
            let mut j = i;
            while j < bytes.len() {
                let c = bytes[j];
                if c == b'"' || c == b'<' || c == b'>' || c.is_ascii_whitespace() {
                    break;
                }
                j += 1;
            }
            if let Ok(iri) = std::str::from_utf8(&bytes[i..j]) {
                if !out.contains_key(iri) {
                    out.insert(iri.to_string(), n);
                    n += 1;
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    Some(out)
}

/// Re-order a solution table into the `--tdb` load order: by the first column's
/// term, using its first appearance in the source document. Stable, and a term
/// the scan never saw sorts last.
fn apply_tdb_order(table: &mut QueryTable, order: &std::collections::HashMap<String, usize>) {
    let key = |row: &Vec<String>| -> usize {
        let Some(first) = row.first() else { return usize::MAX };
        let t = first.trim_start_matches('<').trim_end_matches('>');
        order.get(t).copied().unwrap_or(usize::MAX)
    };
    let mut idx: Vec<usize> = (0..table.rows.len()).collect();
    idx.sort_by_key(|&i| key(&table.rows[i]));
    table.rows = idx.iter().map(|&i| table.rows[i].clone()).collect();
    if table.tsv_rows.len() == idx.len() {
        table.tsv_rows = idx.iter().map(|&i| table.tsv_rows[i].clone()).collect();
    }
}

/// Split a `--query`/`--select`/`--construct` value list into `<FILE> <OUTPUT>`
/// pairs.
///
/// The option is repeatable and EVERY pair runs, not just the first: EFO's
/// `all_reports` passes seven `-s q out` pairs and CL's `custom_reports` five,
/// and each one has to produce its report.
///
/// A LONE trailing `FILE` is the send-the-result-to-`--output`/stdout form, so an
/// odd-length list ends in that shape.
fn query_pairs(v: &[PathBuf]) -> Vec<(&std::path::Path, Option<&std::path::Path>)> {
    let mut out = Vec::new();
    let mut chunks = v.chunks_exact(2);
    for pair in chunks.by_ref() {
        out.push((pair[0].as_path(), Some(pair[1].as_path())));
    }
    if let [lone] = chunks.remainder() {
        out.push((lone.as_path(), None));
    }
    out
}

/// The result format a format name selects for a solution table.
///
/// Only `tsv` names the tab-separated writer; every other name — including an
/// extension that is not a result format at all — is CSV, not TSV. EFO builds
/// `components/efo_terms.txt` from a `--select` with no `--format` written to a
/// `$@.tmp` path, and the file that has to come out is the CRLF-terminated CSV
/// its release carries.
fn parse_result_format(name: &str) -> ResultFormat {
    match name.trim_start_matches('-').to_ascii_lowercase().as_str() {
        "tsv" => ResultFormat::Tsv,
        // owlmake's own addition: a JSON result table.
        "json" | "jsonld" => ResultFormat::Json,
        _ => ResultFormat::Csv,
    }
}

/// Result-format resolution: an explicit `--format` wins; failing that the
/// OUTPUT path's extension; failing that the query form's default — SELECT
/// `csv`, ASK `txt`, CONSTRUCT/DESCRIBE `ttl`.
///
/// The extension step is what keeps `--query q.sparql out.csv` with no
/// `--format` from writing a TSV into a `.csv` file.
fn resolve_result_format(
    explicit: Option<&str>,
    out: Option<&std::path::Path>,
    sparql: &str,
) -> ResultFormat {
    // The query TYPE is settled before the format is consulted: an ASK always
    // prints a bare `true`/`false`, whatever `--format` said.
    if crate::sparql::query_form(sparql) == crate::sparql::QueryForm::Ask {
        return ResultFormat::Txt;
    }
    if let Some(name) = explicit.filter(|s| !s.is_empty()) {
        return parse_result_format(name);
    }
    if let Some(ext) = out.and_then(|p| p.extension()).and_then(|e| e.to_str()) {
        return parse_result_format(ext);
    }
    // The query form's default: SELECT -> csv. (A CONSTRUCT never reaches the
    // table renderer — it is serialized as RDF — so only the SELECT default
    // matters.)
    ResultFormat::Csv
}

/// The same resolution for a CONSTRUCT's RDF serialization.
fn resolve_rdf_format(explicit: Option<&str>, out: Option<&std::path::Path>) -> RdfFormat {
    if let Some(name) = explicit.filter(|s| !s.is_empty()) {
        return parse_rdf_format(name);
    }
    match out.and_then(|p| p.extension()).and_then(|e| e.to_str()) {
        Some(ext) => parse_rdf_format(ext),
        None => RdfFormat::Turtle, // the query form's default: CONSTRUCT -> ttl
    }
}

/// The file extension a `--queries` result gets in `--output-dir`: the query
/// file's base name plus the result format's name.
fn result_extension(fmt: ResultFormat) -> &'static str {
    match fmt {
        ResultFormat::Csv => "csv",
        ResultFormat::Json => "json",
        ResultFormat::Tsv => "tsv",
        ResultFormat::Txt => "txt",
    }
}

/// The same, for a `--queries` entry that is a CONSTRUCT.
fn rdf_extension(fmt: RdfFormat) -> &'static str {
    match fmt {
        RdfFormat::NTriples => "nt",
        RdfFormat::RdfXml => "xml",
        RdfFormat::JsonLd { .. } => "jsonld",
        _ => "ttl",
    }
}

/// Map a --format name to an RDF serialization for CONSTRUCT output. Falls back
/// to Turtle for table formats (tsv/csv) and unknown names.
fn parse_rdf_format(name: &str) -> RdfFormat {
    match name.to_ascii_lowercase().as_str() {
        "nt" | "ntriples" | "n-triples" => RdfFormat::NTriples,
        // NOT `owl`: only tsv/ttl/jsonld/nt/nq/csv/xml/sxml name a syntax, and
        // anything else falls through to Turtle below. EFO writes its CONSTRUCT
        // to `components/gwas_template.owl`, whose extension is `owl`, and that
        // file is Turtle on disk.
        "rdfxml" | "rdf/xml" | "xml" => RdfFormat::RdfXml,
        "jsonld" | "json-ld" | "json" => RdfFormat::JsonLd {
            profile: oxigraph::io::JsonLdProfileSet::empty(),
        },
        // ttl/turtle and table formats (tsv/csv) default to Turtle.
        _ => RdfFormat::Turtle,
    }
}

/// Render a query table in the requested result format.
///
/// A SELECT that binds nothing renders as an EMPTY file — no header row. The
/// header describes a table, and there is no table; a report of "no results" is
/// an empty file. An ASK is unaffected, having no header and always an answer,
/// and so is the JSON table, whose object carries its own column list.
fn render_table(table: &crate::sparql::QueryTable, fmt: ResultFormat) -> String {
    if table.rows.is_empty() && matches!(fmt, ResultFormat::Csv | ResultFormat::Tsv) {
        return String::new();
    }
    match fmt {
        ResultFormat::Csv => table.render(true),
        ResultFormat::Tsv => table.render(false),
        ResultFormat::Json => render_json(table),
        // An ASK table is the single `result` cell; only the boolean is printed.
        ResultFormat::Txt => {
            let v = table.rows.first().and_then(|r| r.first()).map(String::as_str);
            format!("{}\n", v.unwrap_or("false"))
        }
    }
}

/// Put a solution table into its release order, then hand it back for rendering.
///
/// Every query path comes through here — `--query`, `-s`/`--select` and
/// `-Q`/`--queries` alike — so a `GROUP_CONCAT` report reproduces whichever flag
/// ran it: MONDO's `mondo_obsoletioncandidates.tsv` and EFO's
/// `reports/basic-report.tsv` (a `group_concat` over `hasDbXref`, run via `-s`)
/// depend on that.
fn finish_table(
    table: &mut QueryTable,
    q: &Queryable,
    sparql: &str,
    tdb_order: Option<&std::collections::HashMap<String, usize>>,
) {
    // The clauses that settle the order are read from the parsed query; what
    // reads the text for its patterns below reads it without its comments.
    let modifiers = crate::sparql::solution_modifiers(sparql);
    let sparql = &crate::sparql::without_comments(sparql);
    // A GROUP BY decides the row order on its own: the groups are accumulated in a
    // hash table keyed by the group binding, and the result is read back out of it
    // in slot order. That happens above the graph, so it stands whether or not the
    // rows came from `--tdb`.
    let grouped = modifiers.order_by.is_none()
        && apply_jena_group_order(table, q, sparql, &modifiers);
    // An `ORDER BY` sorts by its conditions and then, for solutions those leave
    // equal, by the whole binding — see `apply_order_by_tiebreak`.
    if let Some(order) = &modifiers.order_by {
        apply_order_by_tiebreak(table, order);
    }
    match tdb_order {
        Some(o) => {
            if !modifiers.sorts_anywhere && !grouped {
                apply_tdb_order(table, o);
            }
        }
        None => {
            // No `--tdb`: the in-memory graph's per-subject hash-bucket order
            // decides how GROUP_CONCAT accumulates.
            let cols = concat_columns(sparql, &table.columns);
            if !cols.is_empty() {
                apply_jena_concat_order(table, q, &cols);
            } else if !grouped && !modifiers.sorts_anywhere {
                // A plain SELECT has no order of its own: the rows come out in the
                // order the graph answers the pattern in.
                if !apply_jena_union_scan_order(table, q, sparql)
                    && !apply_jena_scan_order(table, q, sparql)
                    && !apply_jena_path_distinct_order(table, q, sparql)
                {
                    apply_jena_union_path_distinct_order(table, q, sparql);
                }
            }
        }
    }
    renumber_blank_nodes(table);
}

/// Order the rows of a `SELECT DISTINCT ?w` whose body binds a driving variable
/// by a fully-bound pattern and reaches `?w` over `?v <p>* ?w`.
///
/// The graph answers the driving pattern from its object bunch, in slot order;
/// each binding's path enumerates depth-first from it
/// ([`Queryable::forward_path_order`]); and DISTINCT keeps each `?w` at its
/// first appearance across that whole stream. Bindings a filter removed
/// establish no appearance, so the driving values are restricted to the ones an
/// unprojected run of the same body still binds.
fn apply_jena_path_distinct_order(table: &mut QueryTable, q: &Queryable, sparql: &str) -> bool {
    const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    if table.columns.len() != 1 || table.rows.len() < 2 {
        return false;
    }
    if !sparql.to_ascii_uppercase().contains("DISTINCT") {
        return false;
    }
    let prefixes = query_prefixes(sparql);
    let expand = |t: &str| -> Option<String> {
        if let Some(i) = t.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            return Some(i.to_string());
        }
        if t == "a" {
            return Some(RDF_TYPE.to_string());
        }
        let (name, local) = t.split_once(':')?;
        let (_, ns) = prefixes.iter().find(|(n, _)| n == name)?;
        Some(format!("{ns}{local}"))
    };
    let is_var = |t: &str| t.starts_with('?') || t.starts_with('$');
    let w = table.columns[0].clone();
    let patterns = main_patterns(sparql);
    // `?v <p>* ?w` with `?w` the projected variable.
    let Some((v, path_pred)) = patterns.iter().find_map(|(s, p, o)| {
        let sv = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        let pred = p.strip_suffix('*')?;
        let ov = o.strip_prefix('?').or_else(|| o.strip_prefix('$'))?;
        if ov != w || sv == w {
            return None;
        }
        Some((sv.to_string(), expand(pred)?))
    }) else {
        return false;
    };
    // The driving pattern: `?v <pred> <obj>`, both terms bound.
    let Some((dpred, dobj)) = patterns.iter().find_map(|(s, p, o)| {
        let sv = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        if sv != v || is_var(p) || is_var(o) || p.ends_with('*') {
            return None;
        }
        Some((expand(p)?, expand(o)?))
    }) else {
        return false;
    };
    let Some(outer) = q.object_subjects(&dobj, &dpred) else {
        return false;
    };
    // The driving values that survive the body's filters, from an unprojected
    // run of the same body.
    let surviving: std::collections::HashSet<String> = {
        let block = match where_block(sparql) {
            Some(b) => b,
            None => return false,
        };
        let prologue = {
            let up = sparql.to_ascii_uppercase();
            match up.find("SELECT") {
                Some(at) => &sparql[..at],
                None => return false,
            }
        };
        let aux = format!("{prologue}SELECT * WHERE {block}");
        let Ok(t) = q.query_table(&aux) else { return false };
        let Some(vc) = t.columns.iter().position(|c| *c == v) else { return false };
        t.rows.iter().filter_map(|r| r.get(vc).cloned()).collect()
    };
    let mut rank: std::collections::HashMap<String, usize> = Default::default();
    let mut k = 0usize;
    for start in outer {
        if !surviving.contains(&start) {
            continue;
        }
        for node in q.forward_path_order(&start, &path_pred) {
            rank.entry(node).or_insert_with(|| {
                let r = k;
                k += 1;
                r
            });
        }
    }
    if rank.is_empty() {
        return false;
    }
    let mut idx: Vec<usize> = (0..table.rows.len()).collect();
    idx.sort_by_key(|&i| {
        let val = table.rows[i].first().map(String::as_str).unwrap_or("");
        (rank.get(val).copied().unwrap_or(usize::MAX), i)
    });
    reorder_rows(table, &idx);
    true
}

/// The first pattern of a body, where it fixes its predicate alone: its subject's
/// variable, the predicate and its object's variable.
fn leading_predicate(sparql: &str) -> Option<(String, String, String)> {
    let patterns = main_patterns(sparql);
    let (s, p, o) = patterns.first().filter(|(_, p, _)| !p.ends_with(['*', '+', '?']))?;
    let predicate = match p.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
        Some(iri) => iri.to_string(),
        None if p == "a" => "http://www.w3.org/1999/02/22-rdf-syntax-ns#type".to_string(),
        None => {
            let (name, local) = p.split_once(':')?;
            let prefixes = query_prefixes(sparql);
            let (_, ns) = prefixes.iter().find(|(n, _)| n == name)?;
            format!("{ns}{local}")
        }
    };
    Some((bare_var(s)?, predicate, bare_var(o)?))
}

/// Order the rows of a body whose first pattern fixes only its predicate, and
/// where no other fixes its object: the graph answers that pattern from the
/// predicate's bunch, in slot order, and joins the others to each pair it finds.
/// The rows of one pair keep the order they arrived in. The table shows both of
/// the pattern's variables.
fn apply_jena_predicate_scan_order(table: &mut QueryTable, q: &Queryable, sparql: &str) -> bool {
    if table.tsv_rows.len() != table.rows.len() {
        return false;
    }
    let Some((s, predicate, o)) = leading_predicate(sparql) else { return false };
    let col_of = |v: &str| table.columns.iter().position(|c| c == v);
    let (Some(sc), Some(oc)) = (col_of(&s), col_of(&o)) else { return false };
    let Some(pairs) = q.predicate_terms(&predicate) else { return false };
    let mut rank: std::collections::HashMap<(String, String), usize> = Default::default();
    for (k, (subject, object)) in pairs.into_iter().enumerate() {
        rank.entry((format!("<{subject}>"), object)).or_insert(k);
    }
    let place = |i: usize| {
        let row = &table.tsv_rows[i];
        rank.get(&(row[sc].clone(), row[oc].clone())).copied().unwrap_or(usize::MAX)
    };
    let mut idx: Vec<usize> = (0..table.rows.len()).collect();
    idx.sort_by_cached_key(|&i| (place(i), i));
    reorder_rows(table, &idx);
    true
}

/// The groups a block opens with — `{ … } UNION { … } …` — each without its
/// braces, and whatever follows the last of them. A block that does not open
/// with a group has none. `None` when a group's braces do not close.
fn union_groups(inner: &str) -> Option<(Vec<&str>, &str)> {
    let mut groups: Vec<&str> = Vec::new();
    let mut rest = inner;
    loop {
        let trimmed = rest.trim_start();
        if !trimmed.starts_with('{') {
            return Some((groups, trimmed));
        }
        let mut depth = 0usize;
        let mut close = None;
        for (i, &b) in trimmed.as_bytes().iter().enumerate() {
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close?;
        groups.push(&trimmed[1..close]);
        let after = trimmed[close + 1..].trim_start();
        if after.to_ascii_uppercase().starts_with("UNION") {
            rest = &after[5..];
        } else {
            return Some((groups, after));
        }
    }
}

/// Order the rows of a `SELECT DISTINCT` whose body is a UNION of groups that
/// each hold one triple pattern — or, for one column, a lone pattern with only
/// its predicate bound — by the order the graph answers it in: the branches in
/// turn, each pattern answered from the index its bound terms select (the
/// object's bunch when the object is bound, the predicate's when only the
/// predicate is), and DISTINCT keeping each row at its first appearance. A
/// solution the body's filters remove establishes no appearance: the solutions
/// come from a run of the same body that projects every variable.
fn apply_jena_union_scan_order(table: &mut QueryTable, q: &Queryable, sparql: &str) -> bool {
    const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    if table.columns.is_empty() || table.rows.len() < 2 {
        return false;
    }
    if !sparql.to_ascii_uppercase().contains("DISTINCT") {
        return false;
    }
    let prefixes = query_prefixes(sparql);
    let expand = |t: &str| -> Option<String> {
        if let Some(i) = t.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            return Some(i.to_string());
        }
        if t == "a" {
            return Some(RDF_TYPE.to_string());
        }
        let (name, local) = t.split_once(':')?;
        let (_, ns) = prefixes.iter().find(|(n, _)| n == name)?;
        Some(format!("{ns}{local}"))
    };
    let var_of = |t: &str| t.strip_prefix('?').or_else(|| t.strip_prefix('$')).map(str::to_string);
    let Some(block) = where_block(sparql) else { return false };
    let inner = &block[1..block.len() - 1];
    let Some((groups, rest)) = union_groups(inner) else { return false };
    let branches: Vec<(String, String, String)> = match groups.len() {
        0 if table.columns.len() == 1 => {
            let pats = patterns_in(&format!("{inner} ."));
            let [(s, p, o)] = pats.as_slice() else { return false };
            if var_of(s).is_none() || var_of(p).is_some() || var_of(o).is_none() {
                return false;
            }
            vec![(s.clone(), p.clone(), o.clone())]
        }
        0 | 1 => return false,
        _ => {
            // Anything after the union other than a filter joins against it.
            let tail = rest.trim();
            if !(tail.is_empty() || tail.to_ascii_uppercase().starts_with("FILTER")) {
                return false;
            }
            let mut v = Vec::new();
            for g in &groups {
                let pats = patterns_in(&format!("{g} ."));
                let [pat] = pats.as_slice() else { return false };
                v.push(pat.clone());
            }
            v
        }
    };
    // Terms are compared in their solution-table form, so a literal and an IRI
    // with the same text stay apart.
    if table.tsv_rows.len() != table.rows.len() {
        return false;
    }
    // Each solution the body keeps, as its bound variables and their values.
    let surviving: std::collections::HashSet<Vec<(String, String)>> = {
        let prologue = match sparql.to_ascii_uppercase().find("SELECT") {
            Some(at) => &sparql[..at],
            None => return false,
        };
        let Ok(t) = q.query_table(&format!("{prologue}SELECT * WHERE {block}")) else { return false };
        t.tsv_rows
            .iter()
            .map(|r| {
                let mut key: Vec<(String, String)> = t
                    .columns
                    .iter()
                    .zip(r)
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(c, v)| (c.clone(), v.clone()))
                    .collect();
                key.sort();
                key
            })
            .collect()
    };
    let mut rank: std::collections::HashMap<Vec<String>, usize> = Default::default();
    for (s, p, o) in &branches {
        let (Some(sv), Some(pred)) = (var_of(s), expand(p)) else { return false };
        if p.ends_with('*') {
            return false;
        }
        let solutions: Vec<Vec<(String, String)>> = match var_of(o) {
            None => {
                let Some(obj) = expand(o) else { return false };
                let Some(subjects) = q.object_subjects(&obj, &pred) else { continue };
                subjects.into_iter().map(|x| vec![(sv.clone(), format!("<{x}>"))]).collect()
            }
            Some(ov) if ov != sv => {
                let Some(pairs) = q.predicate_terms(&pred) else { continue };
                pairs.into_iter().map(|(x, y)| vec![(sv.clone(), format!("<{x}>")), (ov.clone(), y)]).collect()
            }
            Some(_) => return false,
        };
        for solution in solutions {
            let mut key = solution.clone();
            key.sort();
            if !surviving.contains(&key) {
                continue;
            }
            let value_of = |c: &String| solution.iter().find(|(v, _)| v == c).map(|(_, value)| value.clone());
            let next = rank.len();
            rank.entry(table.columns.iter().map(|c| value_of(c).unwrap_or_default()).collect()).or_insert(next);
        }
    }
    if rank.is_empty() {
        return false;
    }
    let mut idx: Vec<usize> = (0..table.rows.len()).collect();
    idx.sort_by_key(|&i| {
        (rank.get(&table.tsv_rows[i]).copied().unwrap_or(usize::MAX), i)
    });
    reorder_rows(table, &idx);
    true
}

/// Order the rows of a `SELECT DISTINCT ?w` whose body is a union of walks to
/// one variable — `{ ?v <p>* <A> } UNION { ?v <p>* <B> } … ?v <q> ?w` — by the
/// order the graph answers it in: the branches in turn, each enumerating `?v`
/// along the walk back from its root ([`Queryable::path_order`]), each
/// binding's `?w` values in its subject bunch's slot order, and DISTINCT
/// keeping each `?w` at its first appearance. A binding a filter removes
/// establishes no appearance: the pairs come from a run of the same body that
/// projects both variables.
fn apply_jena_union_path_distinct_order(table: &mut QueryTable, q: &Queryable, sparql: &str) -> bool {
    use crate::sparql::jena_order as jo;
    if table.columns.len() != 1 || table.rows.len() < 2 {
        if std::env::var_os("OM_SCAN_DEBUG").is_some() { eprintln!("[union-scan] bail 1"); } return false;
    }
    if !sparql.to_ascii_uppercase().contains("DISTINCT") {
        if std::env::var_os("OM_SCAN_DEBUG").is_some() { eprintln!("[union-scan] bail 2"); } return false;
    }
    let prefixes = query_prefixes(sparql);
    let expand = |t: &str| -> Option<String> {
        if let Some(i) = t.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            return Some(i.to_string());
        }
        let (name, local) = t.split_once(':')?;
        let (_, ns) = prefixes.iter().find(|(n, _)| n == name)?;
        Some(format!("{ns}{local}"))
    };
    let var_of = |t: &str| t.strip_prefix('?').or_else(|| t.strip_prefix('$')).map(str::to_string);
    let w = table.columns[0].clone();
    let Some(block) = where_block(sparql) else { return false };
    let inner = &block[1..block.len() - 1];
    let Some((groups, rest)) = union_groups(inner) else { return false };
    if groups.len() < 2 {
        if std::env::var_os("OM_SCAN_DEBUG").is_some() { eprintln!("[union-scan] bail 3"); } return false;
    }
    // Each group is one walk `?v <p>* <root>`, all to the same variable over the
    // same property.
    let mut roots: Vec<String> = Vec::new();
    let mut v: Option<String> = None;
    let mut pred: Option<String> = None;
    for g in &groups {
        let pats = patterns_in(&format!("{g} ."));
        let [(s, p, o)] = pats.as_slice() else { return false };
        let (Some(sv), Some(p)) = (var_of(s), p.strip_suffix('*')) else { return false };
        if o.starts_with('?') || o.starts_with('$') {
            if std::env::var_os("OM_SCAN_DEBUG").is_some() { eprintln!("[union-scan] bail 4"); } return false;
        }
        let (Some(p), Some(root)) = (expand(p), expand(o)) else { return false };
        if v.as_ref().is_some_and(|x| *x != sv) || pred.as_ref().is_some_and(|x| *x != p) {
            if std::env::var_os("OM_SCAN_DEBUG").is_some() { eprintln!("[union-scan] bail 5"); } return false;
        }
        v = Some(sv);
        pred = Some(p);
        roots.push(root);
    }
    let (Some(v), Some(pred)) = (v, pred) else { return false };
    // What follows reaches `?w` from `?v` by one property.
    let after = patterns_in(&format!("{rest} ."));
    let Some(qpred) = after.iter().find_map(|(s, p, o)| {
        if var_of(s)? != v || var_of(o)? != w || p.ends_with('*') || p.starts_with('?') {
            return None;
        }
        expand(p)
    }) else {
        if std::env::var_os("OM_SCAN_DEBUG").is_some() { eprintln!("[union-scan] bail 6"); } return false;
    };
    // The (?v, ?w) pairs the body yields.
    let pairs: Vec<(String, String)> = {
        let prologue = {
            let up = sparql.to_ascii_uppercase();
            match up.find("SELECT") {
                Some(at) => &sparql[..at],
                None => return false,
            }
        };
        let aux = format!("{prologue}SELECT DISTINCT ?{v} ?{w} WHERE {block}");
        let Ok(t) = q.query_table(&aux) else { return false };
        let (Some(vc), Some(wc)) =
            (t.columns.iter().position(|c| *c == v), t.columns.iter().position(|c| *c == w))
        else {
            if std::env::var_os("OM_SCAN_DEBUG").is_some() { eprintln!("[union-scan] bail 7"); } return false;
        };
        t.rows.iter().filter_map(|r| Some((r.get(vc)?.clone(), r.get(wc)?.clone()))).collect()
    };
    // Under `--use-graphs` the default graph is the union of the named graphs:
    // every pattern is answered graph by graph, a triple counted once.
    let graphs = q.named_graphs();
    let mut v_rank: std::collections::HashMap<String, usize> = Default::default();
    let mut k = 0usize;
    for root in &roots {
        let walk = if graphs.is_empty() {
            q.path_order(root, &pred)
        } else {
            Queryable::union_path_order(graphs, root, &pred)
        };
        for node in walk {
            v_rank.entry(node).or_insert_with(|| {
                let r = k;
                k += 1;
                r
            });
        }
    }
    if v_rank.is_empty() {
        if std::env::var_os("OM_SCAN_DEBUG").is_some() { eprintln!("[union-scan] bail 8"); } return false;
    }
    // Each binding's values, in its bunch's slot order.
    let mut w_rank: std::collections::HashMap<(String, String), usize> = Default::default();
    let mut seen_subject: std::collections::HashSet<&str> = Default::default();
    for (sub, _) in &pairs {
        if !seen_subject.insert(sub.as_str()) {
            continue;
        }
        let sources: Vec<&Queryable> = if graphs.is_empty() { vec![q] } else { graphs.iter().collect() };
        let mut slot = 0usize;
        for g in sources {
            let Some(bunch) = g.subject_bunch(sub) else { continue };
            let s = jo::node_hash(sub);
            let hashes: Vec<Option<i32>> = bunch
                .iter()
                .map(|(p, _, oh)| oh.map(|oh| jo::triple_hash(s, jo::node_hash(p), oh)))
                .collect();
            for &i in jo::bunch_order(&hashes).iter() {
                let (p, lex, _) = &bunch[i];
                if *p == qpred {
                    w_rank.entry((sub.clone(), lex.clone())).or_insert(slot);
                }
                slot += 1;
            }
        }
    }
    let mut ordered: Vec<&(String, String)> = pairs.iter().collect();
    ordered.sort_by_key(|(sub, val)| {
        (
            v_rank.get(sub).copied().unwrap_or(usize::MAX),
            w_rank.get(&(sub.clone(), val.clone())).copied().unwrap_or(usize::MAX),
        )
    });
    let mut first: std::collections::HashMap<&str, usize> = Default::default();
    for (_, val) in ordered {
        let n = first.len();
        first.entry(val.as_str()).or_insert(n);
    }
    if std::env::var_os("OM_SCAN_DEBUG").is_some() {
        eprintln!("[union-scan] roots={roots:?} pairs={} v_rank={} w_rank={} first={}", pairs.len(), v_rank.len(), w_rank.len(), first.len());
        let mut by_rank: Vec<(&String, &usize)> = v_rank.iter().collect();
        by_rank.sort_by_key(|(_, r)| **r);
        eprintln!("[union-scan] first subjects: {:?}", by_rank.iter().take(6).map(|(s, _)| s.rsplit('/').next().unwrap_or(s)).collect::<Vec<_>>());
        let mut ord: Vec<&(String, String)> = pairs.iter().collect();
        ord.sort_by_key(|(sub, val)| (v_rank.get(sub).copied().unwrap_or(usize::MAX), w_rank.get(&(sub.clone(), val.clone())).copied().unwrap_or(usize::MAX)));
        eprintln!("[union-scan] first pairs: {:?}", ord.iter().take(8).map(|(s, v)| format!("{} {}", s.rsplit('/').next().unwrap_or(s), v)).collect::<Vec<_>>());
    }
    let mut idx: Vec<usize> = (0..table.rows.len()).collect();
    idx.sort_by_key(|&i| {
        let val = table.rows[i].first().map(String::as_str).unwrap_or("");
        (first.get(val).copied().unwrap_or(usize::MAX), i)
    });
    reorder_rows(table, &idx);
    true
}

/// Name every blank node the result mentions for the position it first appears at.
///
/// A blank node has no name of its own — the one the store holds is an artefact of
/// how the document was read. What reaches the file is the order the rows mention
/// it in, so a result that returns a blank node says the same thing every time it
/// is run, whatever the store called it.
fn renumber_blank_nodes(table: &mut QueryTable) {
    if !table.select {
        return;
    }
    let mut names: std::collections::HashMap<String, String> = Default::default();
    let mut next = 0usize;
    for r in 0..table.rows.len() {
        for c in 0..table.rows[r].len() {
            let Some(label) = table.rows[r][c].strip_prefix("_:").map(str::to_string) else {
                continue;
            };
            if label.is_empty() {
                continue;
            }
            let name = names
                .entry(label)
                .or_insert_with(|| {
                    let n = format!("_:b{next}");
                    next += 1;
                    n
                })
                .clone();
            table.rows[r][c] = name;
        }
        if let Some(tsv) = table.tsv_rows.get_mut(r) {
            for cell in tsv.iter_mut() {
                if let Some(label) = cell.strip_prefix("_:") {
                    if let Some(n) = names.get(label) {
                        *cell = n.clone();
                    }
                }
            }
        }
    }
}

/// The `WHERE { … }` block of a query, braces included.
fn where_block(sparql: &str) -> Option<&str> {
    let at = sparql.to_ascii_uppercase().find("WHERE")?;
    let open = sparql[at..].find('{')? + at;
    let bytes = sparql.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&sparql[open..=i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The position each group was first reached in, by the values of its keys in
/// their solution-table form: the solutions are grouped as they are found, so it
/// is the order a run of the same body finds the keys in. `None` when no order is
/// known for the body's solutions.
fn group_scan_ranks(
    q: &Queryable,
    sparql: &str,
    keys: &[String],
) -> Option<std::collections::HashMap<Vec<String>, usize>> {
    let block = where_block(sparql)?;
    let prologue = &sparql[..sparql.to_ascii_uppercase().find("SELECT")?];
    // The keys, and beside them the variables the solutions are ordered by.
    let solutions = |others: Vec<String>| -> Option<(String, QueryTable)> {
        let mut variables = keys.to_vec();
        for v in others {
            if !variables.contains(&v) {
                variables.push(v);
            }
        }
        let projected: Vec<String> = variables.iter().map(|v| format!("?{v}")).collect();
        let body = format!("{prologue}SELECT DISTINCT {} WHERE {block}", projected.join(" "));
        let table = q.query_table(&body).ok()?;
        Some((body, table))
    };
    let patterns = main_patterns(sparql);
    let fixes_its_object = |(s, _, o): &(String, String, String)| bare_var(s).is_some() && !o.starts_with(['?', '$']);
    let union = union_groups(&block[1..block.len() - 1]).is_some_and(|(groups, _)| groups.len() > 1);
    let fixed = patterns.iter().any(fixes_its_object);
    // Anything else reads the whole graph, whose order is not known.
    if !union && !fixed && leading_predicate(sparql).is_none() {
        return None;
    }
    let (body, mut table) = if union {
        solutions(Vec::new())?
    } else {
        let mut others: Vec<String> = patterns.iter().filter_map(|(s, _, _)| bare_var(s)).collect();
        others.extend(patterns.first().and_then(|(_, _, o)| bare_var(o)));
        solutions(others)?
    };
    let ordered = if union {
        apply_jena_union_scan_order(&mut table, q, &body)
    } else if fixed {
        apply_jena_scan_order(&mut table, q, &body)
    } else {
        apply_jena_predicate_scan_order(&mut table, q, &body)
    };
    if !ordered {
        return None;
    }
    let mut ranks = std::collections::HashMap::new();
    for (rank, row) in table.tsv_rows.iter().enumerate() {
        ranks.entry(row[..keys.len()].to_vec()).or_insert(rank);
    }
    Some(ranks)
}

/// The hash of a solution cell's node, from its solution-table form: an IRI's or
/// a blank node's by its name, and a literal's by its value
/// ([`crate::sparql::literal_value_hash`]).
fn cell_hash(cell: &str) -> Option<i32> {
    let iri = cell.strip_prefix('<').and_then(|c| c.strip_suffix('>'));
    if let Some(name) = iri.or_else(|| cell.strip_prefix("_:")) {
        return Some(crate::sparql::jena_order::node_hash(name));
    }
    let (value, language, datatype) = literal_parts(cell);
    crate::sparql::literal_value_hash(&value, &datatype, language.is_some())
}

/// Put the rows of a `GROUP BY` query into the order the grouping hash table hands
/// its groups back in: ascending slot, and within a slot the order the groups were
/// first reached in. The query's `DISTINCT`, `OFFSET` and `LIMIT` are of the rows
/// in that order. (A slot more than eight groups share is kept as a tree, whose
/// order this does not reproduce.)
///
/// Returns whether the order was applied. It is not when the query does not group,
/// or when a key has no reproducible hash: an expression without a name, whose
/// variable is made up on each run, or a value [`cell_hash`] has none for.
fn apply_jena_group_order(
    table: &mut QueryTable,
    q: &Queryable,
    sparql: &str,
    modifiers: &crate::sparql::SolutionModifiers,
) -> bool {
    use crate::sparql::jena_order as jo;
    let keys = &modifiers.group_by;
    if keys.is_empty() || table.tsv_rows.len() != table.rows.len() {
        return false;
    }
    // The rows are placed among every group's, by the keys. Where the query shows
    // neither, they are read again with both.
    let cut = modifiers.offset > 0 || modifiers.limit.is_some();
    let hidden = keys.iter().any(|k| !table.columns.contains(k));
    if hidden && modifiers.reduced {
        return false;
    }
    let every_row = if cut || hidden {
        match q.grouped_rows(sparql) {
            Ok(rows) => Some(rows),
            Err(_) => return false,
        }
    } else {
        None
    };
    let rows = every_row.as_ref().unwrap_or(table);
    let mut cols: Vec<usize> = Vec::with_capacity(keys.len());
    for key in keys {
        let Some(col) = rows.columns.iter().position(|c| c == key) else { return false };
        cols.push(col);
    }
    let mut hashes: Vec<i32> = Vec::with_capacity(rows.rows.len());
    for row in &rows.tsv_rows {
        let mut entries: Vec<(&str, i32)> = Vec::with_capacity(keys.len());
        // An unbound value is not in the key at all.
        for (key, cell) in keys.iter().zip(cols.iter().map(|&c| &row[c])).filter(|(_, cell)| !cell.is_empty()) {
            let Some(hash) = cell_hash(cell) else { return false };
            entries.push((key, hash));
        }
        hashes.push(jo::binding_hash(&entries));
    }
    // The table holds every group, those a `HAVING` leaves out among them.
    let groups = if modifiers.filters_groups { q.group_count(sparql).ok() } else { None };
    let capacity = jo::group_table_capacity(groups.unwrap_or(rows.rows.len()));
    let slots: Vec<usize> = hashes.iter().map(|h| jo::group_slot(*h, capacity)).collect();
    // The extra scan is only worth its cost when a slot really is shared.
    let shared = {
        let mut seen = std::collections::HashSet::new();
        slots.iter().any(|s| !seen.insert(*s))
    };
    let ranks = if shared { group_scan_ranks(q, sparql, keys) } else { None };
    let rank_of = |i: usize| -> usize {
        let key: Vec<String> = cols.iter().map(|&c| rows.tsv_rows[i][c].clone()).collect();
        ranks.as_ref().and_then(|r| r.get(&key)).copied().unwrap_or(usize::MAX)
    };
    let mut idx: Vec<usize> = (0..rows.rows.len()).collect();
    idx.sort_by_cached_key(|&i| (slots[i], rank_of(i), i));
    let Some(rows) = every_row else {
        reorder_rows(table, &idx);
        return true;
    };
    // Back to the query's own columns, and to the rows it keeps.
    let own = table.columns.len();
    if modifiers.distinct {
        let mut seen = std::collections::HashSet::new();
        idx.retain(|&i| seen.insert(&rows.tsv_rows[i][..own]));
    }
    let kept = idx.iter().skip(modifiers.offset).take(modifiers.limit.unwrap_or(usize::MAX));
    (table.rows, table.tsv_rows) =
        kept.map(|&i| (rows.rows[i][..own].to_vec(), rows.tsv_rows[i][..own].to_vec())).unzip();
    true
}

/// `?v` / `$v` as the variable name, `None` for anything else.
fn bare_var(tok: &str) -> Option<String> {
    let name = tok.strip_prefix('?').or_else(|| tok.strip_prefix('$'))?;
    (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .then(|| name.to_string())
}

/// The kind rank an RDF term sorts under: unbound first, then blank nodes, IRIs
/// and literals.
fn term_rank(t: &str) -> u8 {
    if t.is_empty() {
        0
    } else if t.starts_with("_:") {
        1
    } else if t.starts_with('<') {
        2
    } else {
        3
    }
}

/// A literal cell split into (lexical form, language, datatype IRI). A bare
/// number or boolean is the abbreviated form of its XSD datatype.
fn literal_parts(t: &str) -> (String, Option<String>, String) {
    const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
    if let Some(body) = t.strip_prefix('"') {
        let mut lex = String::new();
        let mut it = body.char_indices();
        let mut close = body.len();
        while let Some((i, c)) = it.next() {
            match c {
                '\\' => match it.next().map(|(_, c)| c) {
                    Some('n') => lex.push('\n'),
                    Some('r') => lex.push('\r'),
                    Some('t') => lex.push('\t'),
                    Some(other) => lex.push(other),
                    None => {}
                },
                '"' => {
                    close = i;
                    break;
                }
                c => lex.push(c),
            }
        }
        let tail = &body[(close + 1).min(body.len())..];
        if let Some(lang) = tail.strip_prefix('@') {
            return (lex, Some(lang.to_string()), format!("{XSD}string"));
        }
        if let Some(dt) = tail.strip_prefix("^^<").and_then(|d| d.strip_suffix('>')) {
            return (lex, None, dt.to_string());
        }
        return (lex, None, format!("{XSD}string"));
    }
    let dt = if t == "true" || t == "false" {
        "boolean"
    } else if t.contains(['e', 'E']) {
        "double"
    } else if t.contains('.') {
        "decimal"
    } else {
        "integer"
    };
    (t.to_string(), None, format!("{XSD}{dt}"))
}

/// Two solution cells in RDF-term order: unbound before bound, then blank nodes,
/// IRIs and literals. Literals compare by lexical form, then a plain string
/// before a tagged or typed one, then language tag (case-insensitively first),
/// then datatype IRI.
fn compare_rdf_terms(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (ra, rb) = (term_rank(a), term_rank(b));
    if ra != rb {
        return ra.cmp(&rb);
    }
    match ra {
        0 => Ordering::Equal,
        1 => a[2..].cmp(&b[2..]),
        2 => a[1..a.len() - 1].cmp(&b[1..b.len() - 1]),
        _ => {
            if a == b {
                return Ordering::Equal;
            }
            let (la, lga, da) = literal_parts(a);
            let (lb, lgb, db) = literal_parts(b);
            let x = la.cmp(&lb);
            if x != Ordering::Equal {
                return x;
            }
            const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
            let simple = |lang: &Option<String>, dt: &str| lang.is_none() && dt == XSD_STRING;
            if simple(&lga, &da) {
                return Ordering::Less;
            }
            if simple(&lgb, &db) {
                return Ordering::Greater;
            }
            match (&lga, &lgb) {
                (Some(x), Some(y)) => {
                    let ci = x.to_lowercase().cmp(&y.to_lowercase());
                    if ci != Ordering::Equal {
                        return ci;
                    }
                    x.cmp(y)
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => da.cmp(&db),
            }
        }
    }
}

/// Break the ties an `ORDER BY` leaves.
///
/// Sorting is by the conditions the query names, and two solutions equal on all
/// of them are then compared VARIABLE BY VARIABLE, in variable-name order, in
/// RDF-term order — so the sequence is total and does not depend on the order the
/// solutions arrived in. EFO's `reports/obsoletes.tsv` orders by `?cls` alone and
/// has up to three rows per class; without the tie-break their order is whatever
/// the graph handed back.
///
/// `order` is the query's own `ORDER BY`. The sort keys are read out of the
/// projected columns, so nothing is done when a condition is an expression or a
/// variable the query does not project.
fn apply_order_by_tiebreak(table: &mut QueryTable, order: &[crate::sparql::SortKey]) {
    if table.tsv_rows.len() != table.rows.len() {
        return;
    }
    let Some(order) = order_by_tiebreak(&table.columns, &table.tsv_rows, order) else { return };
    let rows: Vec<Vec<String>> = order.iter().map(|&i| table.rows[i].clone()).collect();
    let tsv: Vec<Vec<String>> = order.iter().map(|&i| table.tsv_rows[i].clone()).collect();
    table.rows = rows;
    table.tsv_rows = tsv;
}

/// The order [`apply_order_by_tiebreak`] puts sorted rows in, each row given
/// by its cells in SPARQL-TSV form: a permutation of the rows, or `None` when
/// it leaves them as they are.
pub(crate) fn order_by_tiebreak(
    columns: &[String],
    tsv_rows: &[Vec<String>],
    order: &[crate::sparql::SortKey],
) -> Option<Vec<usize>> {
    let n = tsv_rows.len();
    if n < 2 {
        return None;
    }
    let mut key_cols: Vec<usize> = Vec::with_capacity(order.len());
    for key in order {
        let i = key.variable.as_ref().and_then(|v| columns.iter().position(|c| c == v))?;
        key_cols.push(i);
    }
    // The comparison runs over every variable, in NAME order.
    let mut by_name: Vec<usize> = (0..columns.len()).collect();
    by_name.sort_by(|a, b| columns[*a].cmp(&columns[*b]));

    let cell = |r: usize, c: usize| -> &str { tsv_rows[r].get(c).map(String::as_str).unwrap_or("") };
    let keys: Vec<Vec<&str>> = (0..n).map(|r| key_cols.iter().map(|&c| cell(r, c)).collect()).collect();
    let syntactic = |a: usize, b: usize| -> std::cmp::Ordering {
        for &c in &by_name {
            let o = compare_rdf_terms(cell(a, c), cell(b, c));
            if o != std::cmp::Ordering::Equal {
                return o;
            }
        }
        std::cmp::Ordering::Equal
    };
    let mut order: Vec<usize> = (0..n).collect();
    let mut i = 0usize;
    while i < n {
        let mut j = i + 1;
        while j < n && keys[j] == keys[i] {
            j += 1;
        }
        if j - i > 1 {
            order[i..j].sort_by(|&a, &b| syntactic(a, b));
        }
        i = j;
    }
    if order.iter().enumerate().all(|(k, &v)| k == v) {
        return None;
    }
    Some(order)
}

/// Minimal JSON rendering of a result table (array of column->value objects).
fn render_json(table: &crate::sparql::QueryTable) -> String {
    let mut out = String::from("[\n");
    for (ri, row) in table.rows.iter().enumerate() {
        out.push_str("  {");
        for (ci, col) in table.columns.iter().enumerate() {
            if ci > 0 {
                out.push(',');
            }
            let val = row.get(ci).map(String::as_str).unwrap_or("");
            out.push_str(&format!("{}: {}", json_str(col), json_str(val)));
        }
        out.push('}');
        if ri + 1 < table.rows.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    out
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> anyhow::Result<Option<crate::model::Model>> {
    // The switches as the command reads them: with an update
    // `--temporary-file` alone; otherwise `--create-tdb`, then unless that is
    // on `--tdb`, then `--keep-tdb-mappings` on disk (`--tdb` or a
    // `--tdb-directory`) or `--use-graphs` in memory. A switch it does not
    // read is left alone, whatever it says.
    let read = |switch: &Option<Switch>, name: &str| Switch::read(switch.as_ref(), name, false);
    let (mut temporary_file, mut create_tdb, mut on_disk, mut keep_tdb_mappings, mut use_graphs) =
        (false, false, false, false, false);
    if !args.update.is_empty() {
        temporary_file = read(&args.temporary_file, "temporary-file")?;
    } else {
        create_tdb = read(&args.create_tdb, "create-tdb")?;
        if !create_tdb {
            on_disk = read(&args.tdb, "tdb")? || args.tdb_directory.is_some();
            if on_disk {
                keep_tdb_mappings = read(&args.keep_tdb_mappings, "keep-tdb-mappings")?;
            } else {
                use_graphs = read(&args.use_graphs, "use-graphs")?;
            }
        }
    }
    // `-g,--use-graphs true` resolves the `owl:imports` closure and MERGES it into
    // the model before the store is loaded, so the single graph the query sees is
    // the root ontology unioned with everything it imports. Without the flag the
    // root document is loaded on its own and only its own axioms are visible.
    let mut model = if use_graphs {
        crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?
    } else {
        crate::cmd::take_or_load_no_imports(piped, args.input.as_deref(), &args.common)?
    };
    args.common.apply(&mut model)?;

    // SPARQL is evaluated in memory, but --tdb/--create-tdb/--temporary-file still
    // materialize a real on-disk dataset (kept afterwards only with
    // --keep-tdb-mappings).
    if use_graphs && crate::progress::verbosity() >= 1 {
        status!("query: --use-graphs: querying the root ontology unioned with its import closure");
    }
    let want_tdb = on_disk || create_tdb || temporary_file;
    let tdb = if want_tdb {
        crate::cmd::materialize_tdb(
            &model,
            args.tdb_directory.as_deref(),
            temporary_file,
        )?
    } else {
        None
    };

    // Empty means "no `--format` on the command line" (see the field's docs), which
    // is what lets `resolve_result_format` fall back to the output extension and
    // then to the query form.
    let explicit_fmt = Some(args.format.as_str()).filter(|s| !s.is_empty());

    // Apply any SPARQL UPDATE files to the model. This mutates the model that is
    // passed along the chain / saved by --output. We round-trip through an
    // oxigraph store: load triples, apply updates, dump back, reparse.
    if !args.update.is_empty() {
        let rdf = crate::io::rendering(&model)?;
        let store = Store::new().map_err(|e| anyhow!("store init: {e}"))?;
        load_preserving_literals(&store, &rdf)?;
        crate::sparql::type_list_cells(&store)?;
        for upath in &args.update {
            let sparql = std::fs::read_to_string(upath)
                .with_context(|| format!("reading update {}", upath.display()))?;
            crate::sparql::update(&store, &sparql)
                .map_err(|e| anyhow!("SPARQL UPDATE error in {}: {e}", upath.display()))?;
        }
        // A STANDALONE `owl:Axiom` reification — one whose asserted triple is
        // absent — still denotes the annotated axiom, so a `--update` that inserts
        // only the reification must still yield it. MONDO's `clingen-labels.ru`
        // does exactly that: it moves an `rdfs:label` to a `hasExactSynonym` by
        // inserting an `owl:Axiom` block and no
        // `?entity oboInOwl:hasExactSynonym ?label` triple, and what has to come
        // out is `AnnotationAssertion(Annotation(hasSynonymType …) hasExactSynonym
        // MONDO_0007057 "…")`. Re-assert the base triple here so the reification
        // re-absorbs on the reparse.
        //
        // "Orphan" can only be decided by node identity, and an ANONYMOUS target —
        // an RDF list, an anonymous class expression — is a different node in the
        // reification than in the assertion it annotates: RDF/XML mints a fresh
        // node per `rdf:parseType="Collection"`. So a reification with a blank-node
        // target whose subject already asserts that property is annotating the
        // existing assertion, not orphaned; re-asserting it would add a second
        // axiom. RO's eight annotated `owl:propertyChainAxiom` edges are exactly
        // this shape.
        crate::sparql::update(
            &store,
            "PREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
             INSERT { ?s ?p ?t }\n\
             WHERE {\n\
               ?ax a owl:Axiom ;\n\
                   owl:annotatedSource ?s ;\n\
                   owl:annotatedProperty ?p ;\n\
                   owl:annotatedTarget ?t .\n\
               FILTER NOT EXISTS { ?s ?p ?t }\n\
               FILTER (!isBlank(?t) || NOT EXISTS { ?s ?p ?any })\n\
             }",
        )
        .map_err(|e| anyhow!("re-asserting orphan reifications: {e}"))?;
        let mut dumped = Vec::new();
        // RDF/XML is a graph (not dataset) format, so dump the default graph.
        store
            .dump_graph_to_writer(GraphNameRef::DefaultGraph, RdfFormat::RdfXml, &mut dumped)
            .map_err(|e| anyhow!("dumping updated store: {e}"))?;
        let dumped = unmask_literals(dumped);
        let updated = crate::io::load_from(std::io::Cursor::new(dumped), Format::RdfXml)?;
        // Preserve the original prefix map and document metadata for downstream
        // serialization — `from_parts` alone would drop the scanned xmlns/idspaces
        // the RDF/XML and OBO writers need.
        let mut out = crate::model::Model::from_parts(
            updated.ont,
            crate::model::clone_prefixes(&model.prefixes),
        );
        out.carry_meta_from(&model);
        // The updated ontology is read back, as a document is: it is as read.
        out.mark_root_as_read();
        // The round trip retypes every untyped literal: a literal with no datatype
        // comes back out of the store as `xsd:string`, where an OFN / RDF-XML parse
        // gives `rdf:PlainLiteral`. That reorders a subject's triples, because
        // literals sort on the datatype IRI first — `"…7189"` comes before
        // `"…9285"^^xsd:anyURI` while it is plain, and after it once it is
        // `xsd:string`. Set AFTER carry_meta_from, which would copy the input's
        // value.
        out.plain_literals_typed = true;
        // Whether the round trip also drops the document format's prefixes is
        // decided by the one recorded fact `Plan::emulate_robot_version`, resolved at
        // ingest. The boundary is 1.9.9:
        //
        // - Below 1.9.9 the prefix map does not survive the update, which is why
        //   `subsets/mondo-clingen.owl` must not keep the `xmlns:doap` /
        //   `xmlns:protege` it inherits from `mondo-base.owl`.
        // - At 1.9.9 and above it does, including prefixes no entity uses: HPO's
        //   `hp-fr.owl` carries `xmlns:HP` and `xmlns:IAO` out of its first merge
        //   input, `translations/hp-fr.babelon.owl`, and neither appears as a
        //   QName anywhere in the body.
        //
        // The same recorded fact decides how OBO Graphs JSON nests axiom
        // annotations: both artefact conventions changed in the same generation, so
        // `build::set_robot_behaviours` reads that one version and sets both — no
        // repo can end up with the pre-1.9.9 JSON nesting and the post-1.9.9 prefix
        // handling, a combination no release carries. It is a property of the repo
        // and not of whoever invokes owlmake: MONDO pins its build toolchain, so
        // MONDO gets the below-1.9.9 answer whatever image is on the machine.
        //
        // Only the LOSING side is asserted here. Keeping the format's prefixes
        // means the update leaves the prefix map as it found it, so the value
        // `carry_meta_from` already copied stands — writing `false` would undo a
        // preceding `filter`, which builds a new ontology and clears the map for
        // its own reasons. `mondo-simple.owl` runs both, in that order.
        if !update_keeps_prefixes() {
            out.new_document_format();
        }
        // Restore the ontology's identity. A round-trip through triples loses the
        // distinction between the ontology's `owl:versionIRI` and an ordinary
        // annotation on the ontology node, so the reparse hands back the version IRI
        // as an `OntologyAnnotation`. Drop that stray annotation: left in place it
        // writes a second, stale `<owl:versionIRI>` into `mondo-simple.owl` and a
        // wrong `data-version:` into its OBO.
        {
            use horned_owl::model::{Component, MutableOntology};
            const VERSION_IRI: &str = "http://www.w3.org/2002/07/owl#versionIRI";
            let stray: Vec<_> = out
                .ont
                .iter()
                .filter(|ac| match &ac.component {
                    Component::OntologyAnnotation(oa) => oa.0.ap.0.as_ref() == VERSION_IRI,
                    _ => false,
                })
                .cloned()
                .collect();
            for ac in stray {
                out.ont.remove(&ac);
            }
            // An update does not change the ontology's identity, so the ID before
            // it is the ID after it. Take the input's WHOLE `OntologyID` rather
            // than only filling in a missing one: the round trip rebuilds an ID
            // from the `<ont> a owl:Ontology` triple alone, which carries the
            // ontology IRI but no VERSION IRI, and a present-but-incomplete ID
            // would leave uPheno's `mirror/merged.owl` without the
            // `…/bfo/2019-08-26/bfo.owl` version IRI its first input declares.
            let input_id = model
                .ont
                .iter()
                .find(|ac| matches!(ac.component, Component::OntologyID(_)))
                .cloned();
            if let Some(id) = input_id {
                let stale: Vec<_> = out
                    .ont
                    .iter()
                    .filter(|ac| matches!(ac.component, Component::OntologyID(_)))
                    .cloned()
                    .collect();
                for ac in stale {
                    out.ont.remove(&ac);
                }
                out.ont.insert(id);
            }
        }
        model = out;
    }

    let mut q = Queryable::from_model(&model)?;
    // `--use-graphs`: the root and each ontology it imports directly are graphs of
    // their own, and the default graph is their union.
    if use_graphs {
        let direct: Vec<crate::model::ImportSource> =
            model.import_sources.iter().filter(|s| s.direct).cloned().collect();
        if !direct.is_empty() {
            let mut root = model.clone();
            crate::cmd::restore_root_for_save(&mut root);
            let mut docs = vec![crate::sparql::GraphDoc::Root(root)];
            docs.extend(direct.into_iter().map(crate::sparql::GraphDoc::Import));
            q.set_graph_docs(docs);
        }
    }

    // `--tdb true` puts a SELECT with no `ORDER BY` into DOCUMENT order rather than
    // the store's own order: rows sort on the first column's term, keyed by where
    // that term first appears in the `--input` file — on MONDO's
    // `release-report.sparql` over `mondo-base.owl`, all 36,079 rows. The key is a
    // byte scan of `--input`, so a model piped in from a previous step has no
    // document to key on and `--tdb true` leaves its solution order untouched.
    // Only built when `--tdb true` is actually given, so no other query is
    // re-ordered.
    let tdb_order: Option<std::collections::HashMap<String, usize>> =
        if on_disk { args.input.as_deref().and_then(first_appearance_order) } else { None };

    let mut ran_any = false;

    // `-q,--query <FILE> <OUTPUT>` pairs (repeatable), via either the canonical
    // `--query` (when given an OUTPUT) or the explicit `--query-pair`. A lone
    // `--query <FILE>` (single value) is the to-`--output`/stdout form, handled
    // with `--query-string` below.
    let query_as_pairs: &[PathBuf] = if args.query.len() >= 2 { &args.query } else { &[] };
    for pair in args.query_pairs.chunks(2).chain(query_as_pairs.chunks(2)) {
        if pair.len() != 2 {
            bail!("--query expects FILE and OUTPUT");
        }
        let out = pair[1].as_path();
        let sparql = std::fs::read_to_string(&pair[0])
            .with_context(|| format!("reading query {}", pair[0].display()))?;
        // `--query` takes any query form: a CONSTRUCT writes RDF in `--format`,
        // not a solution table (MONDO's `mirror-hgnc` relies on this).
        let rdf_fmt = resolve_rdf_format(explicit_fmt, Some(out));
        let output = q
            .run_query(&sparql, rdf_fmt)
            .with_context(|| format!("running query {}", pair[0].display()))?;
        match output {
            QueryOutput::Graph(rdf) => {
                let rdf = if rdf_fmt == RdfFormat::Turtle {
                    construct_jena_ttl(&q, &sparql).unwrap_or(rdf)
                } else {
                    rdf
                };
                std::fs::write(out, rdf)?
            }
            QueryOutput::Table(mut table) => {
                finish_table(&mut table, &q, &sparql, tdb_order.as_ref());
                let fmt = resolve_result_format(explicit_fmt, Some(out), &sparql);
                std::fs::write(out, render_table(&table, fmt))?
            }
        }
        ran_any = true;
    }

    // `-Q,--queries <FILE>...`: each to output-dir or stdout. These have no
    // OUTPUT path, so the format falls back to the query form's default.
    for qpath in &args.queries {
        let sparql = std::fs::read_to_string(qpath)
            .with_context(|| format!("reading query {}", qpath.display()))?;
        let rdf_fmt = resolve_rdf_format(explicit_fmt, None);
        let table_fmt = resolve_result_format(explicit_fmt, None, &sparql);
        let output = q
            .run_query(&sparql, rdf_fmt)
            .with_context(|| format!("running query {}", qpath.display()))?;
        let (rendered, ext) = match output {
            QueryOutput::Graph(rdf) => {
                let rdf = if rdf_fmt == RdfFormat::Turtle {
                    construct_jena_ttl(&q, &sparql).unwrap_or(rdf)
                } else {
                    rdf
                };
                (rdf, rdf_extension(rdf_fmt))
            }
            QueryOutput::Table(mut table) => {
                finish_table(&mut table, &q, &sparql, tdb_order.as_ref());
                (render_table(&table, table_fmt).into_bytes(), result_extension(table_fmt))
            }
        };
        match &args.output_dir {
            Some(dir) => {
                std::fs::create_dir_all(dir)?;
                let stem = qpath
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "query".to_string());
                std::fs::write(dir.join(format!("{stem}.{ext}")), rendered)?;
            }
            None => std::io::Write::write_all(&mut std::io::stdout(), &rendered)?,
        }
        ran_any = true;
    }

    // `-c,--construct <FILE> <OUTPUT>` (repeatable): run each CONSTRUCT and
    // write its RDF graph. A trailing lone FILE goes to --output/stdout.
    for (path, out) in query_pairs(&args.construct) {
        let sparql = std::fs::read_to_string(path)
            .with_context(|| format!("reading query {}", path.display()))?;
        let target = out.or(args.output.as_deref());
        let rdf_fmt = resolve_rdf_format(explicit_fmt, target);
        let mut rdf = q
            .construct(&sparql, rdf_fmt)
            .with_context(|| format!("running query {}", path.display()))?;
        if rdf_fmt == RdfFormat::Turtle {
            if let Some(pretty) = construct_jena_ttl(&q, &sparql) {
                rdf = pretty;
            }
        }
        match target {
            Some(p) => std::fs::write(p, rdf)?,
            None => std::io::Write::write_all(&mut std::io::stdout(), &rdf)?,
        }
        ran_any = true;
    }

    // `-s,--select <FILE> <OUTPUT>` (repeatable): run each SELECT and write
    // its result table. Same path as --query for a SELECT query.
    for (path, out) in query_pairs(&args.select) {
        let sparql = std::fs::read_to_string(path)
            .with_context(|| format!("reading query {}", path.display()))?;
        let target = out.or(args.output.as_deref());
        let mut table = q
            .query_table(&sparql)
            .with_context(|| format!("running query {}", path.display()))?;
        finish_table(&mut table, &q, &sparql, tdb_order.as_ref());
        let rendered = render_table(&table, resolve_result_format(explicit_fmt, target, &sparql));
        match target {
            Some(p) => std::fs::write(p, rendered)?,
            None => print!("{rendered}"),
        }
        ran_any = true;
    }

    // Single query (a lone `--query <FILE>`, or an inline string) → --output/stdout.
    let single = match (args.query.as_slice(), &args.query_string) {
        ([path], _) => Some(std::fs::read_to_string(path)?),
        (_, Some(s)) => Some(s.clone()),
        _ => None,
    };
    if let Some(sparql) = single {
        let out = args.output.as_deref();
        let rendered = match q.run_query(&sparql, resolve_rdf_format(explicit_fmt, out))? {
            QueryOutput::Graph(rdf) => rdf,
            QueryOutput::Table(mut table) => {
                finish_table(&mut table, &q, &sparql, tdb_order.as_ref());
                render_table(&table, resolve_result_format(explicit_fmt, out, &sparql)).into_bytes()
            }
        };
        match &args.output {
            Some(p) => std::fs::write(p, rendered)?,
            None => std::io::Write::write_all(&mut std::io::stdout(), &rendered)?,
        }
        ran_any = true;
    }

    if !ran_any && args.update.is_empty() {
        bail!("query requires --query/--query-string, --construct, --select, --query-pair, --queries, or --update");
    }

    // If only updates ran (no query wrote to --output), save the updated model.
    // Only a *single*-form query (no dedicated OUTPUT) consumes --output — which,
    // since `--select`/`--construct` chunk in twos, is an ODD-length list.
    let wrote_output = args.query.len() == 1
        || args.query_string.is_some()
        || args.construct.len() % 2 == 1
        || args.select.len() % 2 == 1;
    if !wrote_output {
        crate::cmd::maybe_save(&mut model, args.output.as_deref(), None)?;
    }

    // Remove the on-disk TDB dataset unless --keep-tdb-mappings was given.
    crate::cmd::cleanup_tdb(tdb, keep_tdb_mappings);

    Ok(Some(model))
}

/// The `CONSTRUCT { … }` template block, braces included.
fn construct_block(sparql: &str) -> Option<&str> {
    let at = sparql.to_ascii_uppercase().find("CONSTRUCT")?;
    let open = sparql[at..].find('{')? + at;
    let bytes = sparql.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&sparql[open..=i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The query rewritten to SELECT the solutions its template is instantiated
/// over: the `CONSTRUCT { … }` block becomes `SELECT *`, everything else stays.
fn construct_as_select(sparql: &str) -> Option<String> {
    let at = sparql.to_ascii_uppercase().find("CONSTRUCT")?;
    let block = construct_block(sparql)?;
    let block_end = block.as_ptr() as usize - sparql.as_ptr() as usize + block.len();
    Some(format!("{}SELECT *{}", &sparql[..at], &sparql[block_end..]))
}

/// The Turtle layout `--format ttl` gives a constructed graph: an aligned
/// `@prefix` block, then one cluster per subject — subjects in the graph's own
/// slot order, predicates grouped and column-aligned, `a` for `rdf:type`.
/// `None` when the query or its result uses a shape this layout does not cover
/// (a blank node, a template literal, no driving pattern), and the caller then
/// keeps the line-per-triple serializer.
fn construct_jena_ttl(q: &Queryable, sparql: &str) -> Option<Vec<u8>> {
    use crate::io::jena_ttl::{write_pretty, Dialect, JNode, JenaGraph};
    const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
    let dbg = std::env::var_os("OM_SCAN_DEBUG").is_some();
    let prefixes = query_prefixes(sparql);
    let expand = |t: &str| -> Option<String> {
        if let Some(i) = t.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            return Some(i.to_string());
        }
        if t == "a" {
            return Some(RDF_TYPE.to_string());
        }
        let (name, local) = t.split_once(':')?;
        let (_, ns) = prefixes.iter().find(|(n, _)| n == name)?;
        Some(format!("{ns}{local}"))
    };
    let is_var = |t: &str| t.starts_with('?') || t.starts_with('$');
    let template = patterns_in(construct_block(sparql)?);
    if dbg {
        eprintln!("[construct-ttl] template={template:?}");
    }
    if template.is_empty() {
        return None;
    }
    // Any literal or blank node in the template puts the graph outside this
    // layout.
    for (s, p, o) in &template {
        for t in [s, p, o] {
            if t.starts_with('"') || t.starts_with('_') || t.starts_with('[') {
                return None;
            }
        }
        if !is_var(o) && expand(o).is_none() {
            return None;
        }
    }
    // How solution groups are ranked. A query that sorts its solutions ranks
    // groups by arrival: the solutions already carry the order the graph is
    // built in. Otherwise a driving pattern's index order decides — the object
    // index when a pattern fixes predicate and object, the predicate index when
    // the first pattern fixes only its predicate. A driving bunch whose every
    // triple is unplaceable (each has a blank node at an end) pins no order at
    // all, and the arrival order stands in as the deterministic choice.
    let sorted = crate::sparql::solution_modifiers(sparql).order_by.is_some();
    let sparql = &crate::sparql::without_comments(sparql);
    let patterns = main_patterns(sparql);
    // The variable the groups form on: the template's first VARIABLE subject.
    // A pattern that binds some OTHER variable — a reification join's axiom
    // node — fixes no group order however bound it is.
    let tvar: Option<String> = template
        .iter()
        .find(|(s, _, _)| is_var(s))
        .map(|(s, _, _)| s.trim_start_matches(['?', '$']).to_string());
    // Per driving-subject rank, per driving-pair rank; at most one is filled.
    let mut rank: std::collections::HashMap<String, usize> = Default::default();
    let mut pair_rank: std::collections::HashMap<(String, String), usize> = Default::default();
    let (dvar, ovar): (String, Option<String>) = if sorted {
        (String::new(), None)
    } else if let Some((v, path_seq)) = patterns.first().and_then(|(s, p, o)| {
        // A path that opens the block is answered before any other pattern is
        // asked, so its walk back from the bound object is the order of the
        // solutions whichever variable it binds — the template's subject or a
        // node the template states only as an object.
        let v = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        let pred = p.strip_suffix('*')?;
        if is_var(o) {
            return None;
        }
        let seq = q.path_order(&expand(o)?, &expand(pred)?);
        (seq.len() > 1).then(|| (v.to_string(), seq))
    }) {
        if dbg {
            eprintln!("[construct-ttl] leading path binds {v} ({} nodes)", path_seq.len());
        }
        for s in path_seq {
            let k = rank.len();
            rank.entry(s).or_insert(k);
        }
        (v, None)
    } else if let Some((v, dpred, dobj)) = patterns.iter().find_map(|(s, p, o)| {
        let v = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        if Some(v) != tvar.as_deref() || is_var(p) || is_var(o) || p.ends_with('*') {
            return None;
        }
        Some((v.to_string(), expand(p)?, expand(o)?))
    }) {
        if dbg {
            eprintln!("[construct-ttl] driving {v} {dpred} {dobj}");
        }
        for s in q.object_subjects(&dobj, &dpred)? {
            let k = rank.len();
            rank.entry(s).or_insert(k);
        }
        (v, None)
    } else if let Some((v, path_seq)) = patterns.iter().find_map(|(s, p, o)| {
        // `?v <p>* <O>`: the graph binds ?v by walking back from the bound
        // object, and that walk is the group order.
        let v = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        let pred = p.strip_suffix('*')?;
        if Some(v) != tvar.as_deref() || is_var(o) {
            return None;
        }
        // A path that walks nothing pins no order: fall through to the
        // remaining drivers rather than pinning an empty one.
        let seq = q.path_order(&expand(o)?, &expand(pred)?);
        if seq.len() <= 1 {
            return None;
        }
        Some((v.to_string(), seq))
    }) {
        if dbg {
            eprintln!("[construct-ttl] driving {v} <p>* ({} nodes)", path_seq.len());
        }
        for s in path_seq {
            let k = rank.len();
            rank.entry(s).or_insert(k);
        }
        (v, None)
    } else {
        let (s, p, o) = patterns.first()?;
        let v = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
        if is_var(p) || !is_var(o) {
            return None;
        }
        let dpred = expand(p)?;
        if dbg {
            eprintln!("[construct-ttl] driving {v} {dpred} ?");
        }
        // The predicate index yields (subject, object) pairs, and a solution's
        // place is its own pair's — a subject whose earlier triples all failed
        // the query's filters enters the graph at its first SURVIVING pair, not
        // at its first appearance. The solutions are therefore re-visited in
        // pair order, and grouped by arrival.
        let ovar = o.trim_start_matches(['?', '$']).to_string();
        for pair in q.predicate_pairs(&dpred)? {
            let k = pair_rank.len();
            pair_rank.entry(pair).or_insert(k);
        }
        (v.to_string(), Some(ovar))
    };
    if dbg {
        eprintln!(
            "[construct-ttl] subject-ranks={} pair-ranks={}",
            rank.len(),
            pair_rank.len()
        );
    }
    // Ranking by arrival groups on the template's subject variable: the driving
    // variable may bind nodes the template never states.
    let by_arrival = rank.is_empty() && pair_rank.is_empty();
    let dvar = if by_arrival {
        let s = &template.first()?.0;
        if !is_var(s) {
            return None;
        }
        s.trim_start_matches(['?', '$']).to_string()
    } else {
        dvar
    };
    let select = construct_as_select(sparql)?;
    let (vars, rows) = match q.raw_solutions(&select) {
        Ok(x) => x,
        Err(e) => {
            if dbg {
                eprintln!("[construct-ttl] solutions: {e}");
            }
            return None;
        }
    };
    let dcol = vars.iter().position(|v| *v == dvar)?;
    // A pair-driven query's solutions are visited in their pairs' index order —
    // a solution the index cannot place aborts the layout rather than inventing
    // a position for it.
    let visit: Vec<usize> = match &ovar {
        Some(ovar) if !pair_rank.is_empty() => {
            let ocol = vars.iter().position(|v| v == ovar)?;
            let mut keyed: Vec<(usize, usize)> = Vec::with_capacity(rows.len());
            for (r, row) in rows.iter().enumerate() {
                use oxigraph::model::Term;
                let (Some(Term::NamedNode(s)), Some(Term::NamedNode(o))) = (
                    row.get(dcol).and_then(|t| t.as_ref()),
                    row.get(ocol).and_then(|t| t.as_ref()),
                ) else {
                    return None;
                };
                let k = *pair_rank.get(&(s.as_str().to_string(), o.as_str().to_string()))?;
                keyed.push((k, r));
            }
            keyed.sort_unstable();
            keyed.into_iter().map(|(_, r)| r).collect()
        }
        _ => {
            // Within one driving subject, the graph answers each further
            // pattern on that subject from the subject's own bunch, in slot
            // order — so a solution's place among its subject's is where the
            // inner pattern's value sits in that bunch. One inner pattern
            // `?dvar <p> ?x` is enough to rank on; with none, arrival stands.
            let inner = patterns.iter().find_map(|(s, p, o)| {
                let sv = s.strip_prefix('?').or_else(|| s.strip_prefix('$'))?;
                if sv != dvar || is_var(p) || p.ends_with('*') || !is_var(o) {
                    return None;
                }
                let iv = o.trim_start_matches(['?', '$']).to_string();
                Some((expand(p)?, iv))
            });
            match inner {
                Some((ipred, ivar)) if !rank.is_empty() => {
                    use crate::sparql::jena_order as jo;
                    let icol = vars.iter().position(|v| *v == ivar)?;
                    let mut bunch_ranks: std::collections::HashMap<
                        String,
                        std::collections::HashMap<String, usize>,
                    > = Default::default();
                    let mut keyed: Vec<(usize, usize, usize)> = Vec::with_capacity(rows.len());
                    for (r, row) in rows.iter().enumerate() {
                        use oxigraph::model::Term;
                        let Some(Term::NamedNode(s)) = row.get(dcol).and_then(|t| t.as_ref())
                        else {
                            return None;
                        };
                        let subj = s.as_str().to_string();
                        let lex = match row.get(icol).and_then(|t| t.as_ref()) {
                            Some(Term::NamedNode(n)) => n.as_str().to_string(),
                            Some(Term::Literal(l)) => l.value().to_string(),
                            _ => String::new(),
                        };
                        let ranks = match bunch_ranks.get(&subj) {
                            Some(m) => m,
                            None => {
                                let mut m: std::collections::HashMap<String, usize> =
                                    Default::default();
                                if let Some(bunch) = q.subject_bunch(&subj) {
                                    let sh = jo::node_hash(&subj);
                                    let hashes: Vec<Option<i32>> = bunch
                                        .iter()
                                        .map(|(pred, _, oh)| {
                                            oh.map(|oh| {
                                                jo::triple_hash(sh, jo::node_hash(pred), oh)
                                            })
                                        })
                                        .collect();
                                    for (k, &i) in jo::bunch_order(&hashes).iter().enumerate() {
                                        let (pred, lex, _) = &bunch[i];
                                        if *pred == ipred {
                                            m.entry(lex.clone()).or_insert(k);
                                        }
                                    }
                                }
                                bunch_ranks.entry(subj.clone()).or_insert(m)
                            }
                        };
                        let outer = rank.get(&subj).copied().unwrap_or(usize::MAX);
                        let ir = ranks.get(&lex).copied().unwrap_or(usize::MAX);
                        keyed.push((outer, ir, r));
                    }
                    keyed.sort_unstable();
                    keyed.into_iter().map(|(_, _, r)| r).collect()
                }
                _ => (0..rows.len()).collect(),
            }
        }
    };
    // Solutions grouped under the driving subject: groups in the object index's
    // order when it places them, else in the order the visit reaches them.
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut group_of: std::collections::HashMap<String, usize> = Default::default();
    for &r in &visit {
        let Some(oxigraph::model::Term::NamedNode(n)) =
            rows[r].get(dcol).and_then(|t| t.as_ref())
        else {
            return None;
        };
        let key = n.as_str();
        let g = match group_of.get(key) {
            Some(&g) => g,
            None => {
                let k = if rank.is_empty() { groups.len() } else { *rank.get(key)? };
                groups.push((k, Vec::new()));
                group_of.insert(key.to_string(), groups.len() - 1);
                groups.len() - 1
            }
        };
        groups[g].1.push(r);
    }
    groups.sort_by_key(|(k, _)| *k);
    // Instantiate the template per solution, in that order. A triple with an
    // unbound variable is skipped; a literal subject or predicate is skipped
    // too, having nothing it could state.
    let mut graph = JenaGraph::default();
    let term_of = |t: &str, row: &[Option<oxigraph::model::Term>]| -> Option<Option<JNode>> {
        use oxigraph::model::Term;
        if is_var(t) {
            let v = t.trim_start_matches(['?', '$']);
            let col = vars.iter().position(|c| c == v)?;
            return Some(match &row[col] {
                Some(Term::NamedNode(n)) => Some(JNode::Iri(n.as_str().to_string())),
                Some(Term::Literal(l)) => Some(JNode::Lit {
                    lex: l.value().to_string(),
                    lang: l.language().map(|s| s.to_string()),
                    dt: (l.language().is_none() && l.datatype().as_str() != XSD_STRING)
                        .then(|| l.datatype().as_str().to_string()),
                }),
                None => None,
                _ => return None,
            });
        }
        Some(Some(JNode::Iri(expand(t)?)))
    };
    for (_, group) in &groups {
        for &r in group {
            for (ts, tp, to) in &template {
                let (s, p, o) = (
                    term_of(ts, &rows[r])?,
                    term_of(tp, &rows[r])?,
                    term_of(to, &rows[r])?,
                );
                let (Some(s), Some(p), Some(o)) = (s, p, o) else { continue };
                let (JNode::Iri(_), JNode::Iri(p)) = (&s, &p) else { continue };
                let p = p.clone();
                graph.add(s, &p, o);
            }
        }
    }
    if graph.is_empty() {
        return None;
    }
    write_pretty(&graph, &prefixes, Dialect::Query)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    /// EFO's `all_reports` passes SEVEN `-s FILE OUT` pairs and CL's
    /// `custom_reports` five; every pair has to run.
    #[test]
    fn every_select_pair_runs() {
        let v = vec![p("a.sparql"), p("a.tsv"), p("b.sparql"), p("b.tsv"), p("c.sparql"), p("c.tsv")];
        let pairs = query_pairs(&v);
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[2].0, std::path::Path::new("c.sparql"));
        assert_eq!(pairs[2].1, Some(std::path::Path::new("c.tsv")));
    }

    /// An ODD-length list ends in the lone-FILE form — owlmake's own addition on
    /// top of the FILE/OUTPUT pairing, so its shape is owlmake's to change: the
    /// result goes to `--output`/stdout.
    #[test]
    fn a_trailing_lone_file_goes_to_output() {
        let v = vec![p("a.sparql"), p("a.tsv"), p("b.sparql")];
        let pairs = query_pairs(&v);
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[1], (std::path::Path::new("b.sparql"), None));

        assert!(query_pairs(&[]).is_empty());
        assert_eq!(query_pairs(&[p("only.sparql")]), vec![(std::path::Path::new("only.sparql"), None)]);
    }

    /// `--format` wins, then the OUTPUT extension, then the query form.
    #[test]
    fn result_format_falls_back_the_way_robot_does() {
        let select = "SELECT ?s WHERE { ?s ?p ?o }";
        let ask = "ASK { ?s ?p ?o }";
        assert_eq!(
            resolve_result_format(Some("tsv"), Some(&p("out.csv")), select),
            ResultFormat::Tsv
        );
        assert_eq!(
            resolve_result_format(None, Some(&p("out.csv")), select),
            ResultFormat::Csv
        );
        assert_eq!(
            resolve_result_format(None, Some(&p("out.tsv")), select),
            ResultFormat::Tsv
        );
        // No OUTPUT: the query form's default — SELECT csv, ASK txt.
        assert_eq!(resolve_result_format(None, None, select), ResultFormat::Csv);
        // An ASK ignores the format entirely.
        assert_eq!(resolve_result_format(None, None, ask), ResultFormat::Txt);
        assert_eq!(resolve_result_format(Some("tsv"), Some(&p("a.tsv")), ask), ResultFormat::Txt);
        // An empty `--format` is "not given" (the clap default).
        assert_eq!(resolve_result_format(Some(""), Some(&p("o.csv")), select), ResultFormat::Csv);
        // OBA's `--format --csv` typo still resolves to CSV.
        assert_eq!(resolve_result_format(Some("--csv"), None, select), ResultFormat::Csv);
        // An extension that names no result format is CSV, not TSV — EFO's
        // `--select … $@.tmp` produces a CRLF file.
        assert_eq!(resolve_result_format(None, Some(&p("efo_terms.txt.tmp")), select), ResultFormat::Csv);
        assert_eq!(resolve_result_format(None, Some(&p("mondo_terms.txt")), select), ResultFormat::Csv);
    }

    #[test]
    fn rdf_format_falls_back_to_the_output_extension_then_turtle() {
        assert_eq!(resolve_rdf_format(None, Some(&p("g.nt"))), RdfFormat::NTriples);
        assert_eq!(resolve_rdf_format(None, Some(&p("g.xml"))), RdfFormat::RdfXml);
        assert_eq!(resolve_rdf_format(None, None), RdfFormat::Turtle);
        // `owl` is NOT one of them: only tsv/ttl/jsonld/nt/nq/csv/xml/sxml name a
        // syntax and anything else falls back to Turtle — which is why EFO's
        // `components/gwas_template.owl`, written by a CONSTRUCT under an `.owl`
        // name, really is Turtle on disk.
        assert_eq!(resolve_rdf_format(None, Some(&p("g.owl"))), RdfFormat::Turtle);
        // MONDO's `mirror-hgnc`: `query --format ttl --query construct-hgnc.sparql
        // mirror/hgnc.owl` — the explicit `--format` must beat the `.owl` extension.
        assert_eq!(resolve_rdf_format(Some("ttl"), Some(&p("mirror/hgnc.owl"))), RdfFormat::Turtle);
    }

    /// An ASK result is written as a bare boolean line, with no header.
    #[test]
    fn ask_renders_as_a_bare_boolean() {
        let t = QueryTable {
            columns: vec!["result".into()],
            rows: vec![vec!["true".into()]],
            tsv_rows: Vec::new(),
            select: false,
        };
        assert_eq!(render_table(&t, ResultFormat::Txt), "true\n");
    }

    /// A SELECT that binds nothing renders as an empty file, not a lone header,
    /// in tsv and csv alike. A bound row still carries its header.
    #[test]
    fn an_empty_solution_set_writes_nothing() {
        let t = QueryTable {
            columns: vec!["term".into(), "term_label".into()],
            rows: Vec::new(),
            tsv_rows: Vec::new(),
            select: true,
        };
        assert_eq!(render_table(&t, ResultFormat::Tsv), "");
        assert_eq!(render_table(&t, ResultFormat::Csv), "");
        // A bound row still carries its header.
        let t2 = QueryTable {
            columns: vec!["term".into()],
            rows: vec![vec!["<http://example.org/a>".into()]],
            tsv_rows: Vec::new(),
            select: true,
        };
        assert!(render_table(&t2, ResultFormat::Tsv).starts_with("?term"));
    }
}
