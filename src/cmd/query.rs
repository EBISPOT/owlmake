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
use oxigraph::io::RdfFormat;
use oxigraph::model::GraphNameRef;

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

/// Reorder both representations of a table by a row permutation.
fn reorder_rows(table: &mut QueryTable, idx: &[usize]) {
    table.rows = idx.iter().map(|&i| table.rows[i].clone()).collect();
    if table.tsv_rows.len() == idx.len() {
        table.tsv_rows = idx.iter().map(|&i| table.tsv_rows[i].clone()).collect();
    }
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
    //
    // What a group puts together follows the order of its solutions, which the
    // graph decides.
    let in_order = if modifiers.accumulates && tdb_order.is_none() {
        crate::sparql::grouped(q, sparql).ok().flatten()
    } else {
        None
    };
    if let Some(answer) = in_order.as_ref().and_then(|g| q.grouped_table(sparql, g).ok()) {
        *table = answer;
    }
    let grouped = modifiers.order_by.is_none()
        && apply_jena_group_order(table, q, sparql, &modifiers, in_order.as_ref());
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
            // A plain SELECT has no order of its own: the rows come out in the
            // order the graph answers the pattern in.
            if !grouped && !modifiers.sorts_anywhere {
                let ordered = crate::sparql::rows_in_order(q, sparql).ok().flatten();
                if let Some(ordered) = ordered.filter(|t| t.rows.len() == table.rows.len()) {
                    *table = ordered;
                }
            }
        }
    }
    renumber_blank_nodes(table);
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
    in_order: Option<&crate::sparql::Grouped>,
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
        match q.grouped_rows(sparql, in_order) {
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
    let scanned = if shared && in_order.is_none() { crate::sparql::grouped(q, sparql).ok().flatten() } else { None };
    let ranks = in_order.or(scanned.as_ref()).map(|g| &g.first_reached);
    let rank_of = |i: usize| -> usize {
        let key: Vec<String> = cols.iter().map(|&c| rows.tsv_rows[i][c].clone()).collect();
        ranks.and_then(|r| r.get(&key)).copied().unwrap_or(usize::MAX)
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
        let store = crate::sparql::store_of(&model)?;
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
            // The folder is the caller's to make.
            Some(dir) => {
                let stem = qpath
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "query".to_string());
                let out = dir.join(format!("{stem}.{ext}"));
                std::fs::write(&out, rendered).with_context(|| format!("writing {}", out.display()))?;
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
/// `None` when the graph is empty or holds a blank node, and the caller then keeps
/// the line-per-triple serializer.
fn construct_jena_ttl(q: &Queryable, sparql: &str) -> Option<Vec<u8>> {
    use crate::io::jena_ttl::{write_pretty, Dialect, JNode, JenaGraph};
    use oxigraph::model::Term;
    use spargebra::term::{NamedNodePattern, TermPattern};
    const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
    let prefixes = query_prefixes(sparql);
    let template = crate::sparql::construct_template(sparql)?;
    // The graph is built solution by solution, in the order the query gives them:
    // its own where it sorts them, and otherwise the one the graph finds them in.
    let select = construct_as_select(sparql)?;
    let sorted = crate::sparql::solution_modifiers(sparql).order_by.is_some();
    let in_order = if sorted { None } else { crate::sparql::solutions_in_order(q, &select).ok().flatten() };
    let (vars, rows) = match in_order {
        Some(found) => (found.columns, found.rows),
        None => q.raw_solutions(&select).ok()?,
    };
    // Instantiate the template per solution, in that order. A triple with an
    // unbound variable is skipped; a literal subject or predicate is skipped
    // too, having nothing it could state.
    let mut graph = JenaGraph::default();
    let node = |term: &Term| -> Option<JNode> {
        Some(match term {
            Term::NamedNode(n) => JNode::Iri(n.as_str().to_string()),
            Term::Literal(l) => JNode::Lit {
                lex: l.value().to_string(),
                lang: l.language().map(|s| s.to_string()),
                dt: (l.language().is_none() && l.datatype().as_str() != XSD_STRING)
                    .then(|| l.datatype().as_str().to_string()),
            },
            _ => return None,
        })
    };
    let bound = |v: &str, row: &[Option<Term>]| -> Option<Option<JNode>> {
        match vars.iter().position(|c| c == v).and_then(|col| row[col].as_ref()) {
            Some(term) => Some(Some(node(term)?)),
            None => Some(None),
        }
    };
    let term_of = |t: &TermPattern, row: &[Option<Term>]| -> Option<Option<JNode>> {
        match t {
            TermPattern::Variable(v) => bound(v.as_str(), row),
            TermPattern::NamedNode(n) => Some(node(&Term::NamedNode(n.clone()))),
            TermPattern::Literal(l) => Some(node(&Term::Literal(l.clone()))),
            _ => None,
        }
    };
    for row in &rows {
        for t in &template {
            let p = match &t.predicate {
                NamedNodePattern::NamedNode(n) => Some(JNode::Iri(n.as_str().to_string())),
                NamedNodePattern::Variable(v) => bound(v.as_str(), row)?,
            };
            let (s, o) = (term_of(&t.subject, row)?, term_of(&t.object, row)?);
            let (Some(s @ JNode::Iri(_)), Some(JNode::Iri(p)), Some(o)) = (s, p, o) else { continue };
            graph.add(s, &p, o);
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
