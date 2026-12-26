//! `query` — run a SPARQL SELECT/ASK/CONSTRUCT over the ontology.
//!
//! Supports repeatable `--query <FILE> <OUTPUT>`, `--queries <FILE>...`, single
//! `--query`/`--query-string`, multiple `--update <FILE>` (SPARQL UPDATE applied
//! to the model), result `--format`, and `--output-dir`.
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
use crate::sparql::{query_prefixes, QueryForm, QueryTable, Queryable};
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
    /// Run one or more SPARQL query files (repeatable). Each result goes to a file
    /// in --output-dir, or in the working directory, named for the query and its
    /// format.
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
    /// Result format: csv, tsv, sxml or json for a SELECT, and ttl, nt, nq, xml or
    /// jsonld for a CONSTRUCT or a DESCRIBE; an ASK writes `true` or `false`
    /// whatever it is. The default is EMPTY, meaning "not given": an absent
    /// `--format` means "derive it", from the OUTPUT file's extension and then from
    /// the query form (see [`format_name`]). A hard `tsv` default would silently write TSV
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

/// What a query's result is written in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Syntax {
    Csv,
    Tsv,
    /// SPARQL Query Results XML.
    ResultsXml,
    /// owlmake's own addition: a JSON result table.
    Json,
    Turtle,
    NTriples,
    /// N-Quads, which writes the triples of the default graph as N-Triples does.
    NQuads,
    RdfXml,
    JsonLd,
}

/// The syntax a format name selects for a result: of solutions, or of the triples
/// a CONSTRUCT or DESCRIBE gives (`graph`).
///
/// A name that selects none — an extension that is not a result format, or no
/// name at all — is CSV for solutions and Turtle for triples. EFO builds
/// `components/efo_terms.txt` from a `--select` with no `--format` written to a
/// `$@.tmp` path, and the file that has to come out is the CRLF-terminated CSV
/// its release carries; and `components/gwas_template.owl`, which a CONSTRUCT
/// writes, is Turtle.
fn syntax_named(name: &str, graph: bool) -> Syntax {
    match name.to_ascii_lowercase().as_str() {
        "csv" => Syntax::Csv,
        "tsv" => Syntax::Tsv,
        "sxml" => Syntax::ResultsXml,
        "ttl" => Syntax::Turtle,
        "nt" => Syntax::NTriples,
        "nq" => Syntax::NQuads,
        "xml" => Syntax::RdfXml,
        "jsonld" => Syntax::JsonLd,
        "json" if graph => Syntax::JsonLd,
        "json" => Syntax::Json,
        "ntriples" | "n-triples" if graph => Syntax::NTriples,
        "rdfxml" | "rdf/xml" if graph => Syntax::RdfXml,
        "json-ld" if graph => Syntax::JsonLd,
        _ if graph => Syntax::Turtle,
        _ => Syntax::Csv,
    }
}

/// The name of the format a result is written in: `--format`, or else the
/// extension of the file it goes to, or else, for a result with no file named,
/// the query form's own — SELECT `csv`, ASK `txt`, CONSTRUCT and DESCRIBE `ttl`.
///
/// The extension step is what keeps `--query q.sparql out.csv` with no
/// `--format` from writing a TSV into a `.csv` file.
fn format_name(explicit: &str, out: Option<&std::path::Path>, sparql: &str) -> String {
    if !explicit.is_empty() {
        return explicit.to_string();
    }
    if let Some(out) = out {
        return out.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    }
    match crate::sparql::query_form(sparql) {
        QueryForm::Select => "csv",
        QueryForm::Ask => "txt",
        QueryForm::Construct | QueryForm::Describe => "ttl",
    }
    .to_string()
}

/// Run a query and write its result in the format `name` names.
///
/// An ASK gives `true` or `false` whatever the format. A result that holds
/// nothing is an empty file, whatever the format: with no solutions there is no
/// table for a header to describe. Any other result fails in a syntax that cannot
/// hold it: solutions as RDF, or triples as a table.
fn answer(
    q: &Queryable,
    sparql: &str,
    name: &str,
    tdb_order: Option<&std::collections::HashMap<String, usize>>,
) -> anyhow::Result<Vec<u8>> {
    match crate::sparql::query_form(sparql) {
        QueryForm::Ask => {
            let table = q.query_table(sparql)?;
            let holds = table.rows.first().and_then(|r| r.first()).is_some_and(|v| v == "true");
            Ok(holds.to_string().into_bytes())
        }
        QueryForm::Select => {
            let mut table = q.query_table(sparql)?;
            finish_table(&mut table, q, sparql, tdb_order);
            let syntax = syntax_named(name, false);
            if table.rows.is_empty() && syntax != Syntax::Json {
                return Ok(Vec::new());
            }
            render_solutions(&table, syntax).map(String::into_bytes)
        }
        QueryForm::Construct | QueryForm::Describe => {
            q.explain_if_asked(sparql);
            let graph = result_graph(q, sparql)?;
            if graph.as_ref().is_some_and(crate::io::jena_ttl::JenaGraph::is_empty) {
                return Ok(Vec::new());
            }
            let (written, plain) = match (syntax_named(name, true), &graph) {
                (Syntax::Turtle, Some(graph)) => (
                    crate::io::jena_ttl::write_pretty(
                        graph,
                        &query_prefixes(sparql),
                        crate::io::jena_ttl::Dialect::Query,
                    ),
                    RdfFormat::Turtle,
                ),
                (Syntax::NTriples | Syntax::NQuads, Some(graph)) => {
                    (Some(crate::io::jena_ttl::write_ntriples(graph)), RdfFormat::NTriples)
                }
                (Syntax::Turtle, None) => (None, RdfFormat::Turtle),
                (Syntax::NTriples | Syntax::NQuads, None) => (None, RdfFormat::NTriples),
                (Syntax::RdfXml, _) => (None, RdfFormat::RdfXml),
                (Syntax::JsonLd, _) => {
                    (None, RdfFormat::JsonLd { profile: oxigraph::io::JsonLdProfileSet::empty() })
                }
                (Syntax::Csv, _) => bail!("No output format for Lang:CSV"),
                (Syntax::Tsv, _) => bail!("No output format for Lang:TSV"),
                (Syntax::ResultsXml, _) => bail!("No output format for Lang:SPARQL-Results-XML"),
                (Syntax::Json, _) => unreachable!("`json` names JSON-LD for triples"),
            };
            match written {
                Some(written) => Ok(written),
                None => q.construct(sparql, plain),
            }
        }
    }
}

/// Render a table of solutions, of which there is at least one, or none in JSON,
/// whose object carries its own column list.
fn render_solutions(table: &QueryTable, syntax: Syntax) -> anyhow::Result<String> {
    let lang = match syntax {
        Syntax::Csv => return Ok(table.render(true)),
        Syntax::Tsv => return Ok(table.render(false)),
        Syntax::Json => return Ok(render_json(table)),
        Syntax::ResultsXml => return Ok(render_results_xml(table)),
        Syntax::Turtle => "Turtle",
        Syntax::NTriples => "N-Triples",
        Syntax::NQuads => "N-Quads",
        Syntax::RdfXml => "RDF/XML",
        Syntax::JsonLd => "JSON-LD",
    };
    bail!("Not registered as a SPARQL result set output syntax: Lang:{lang}")
}

/// A table of solutions as SPARQL Query Results XML. A variable a solution leaves
/// unbound has no binding in it.
fn render_results_xml(table: &QueryTable) -> String {
    let text = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\r', "&#x0D;")
            .replace('\n', "&#x0A;")
    };
    let value = |cell: &str| {
        if let Some(iri) = cell.strip_prefix('<').and_then(|c| c.strip_suffix('>')) {
            return format!("<uri>{}</uri>", text(iri));
        }
        if let Some(label) = cell.strip_prefix("_:") {
            return format!("<bnode>{}</bnode>", text(label));
        }
        let (value, language, datatype) = literal_parts(cell);
        let kind = match language {
            Some(language) => format!(" xml:lang=\"{language}\""),
            None if datatype == "http://www.w3.org/2001/XMLSchema#string" => String::new(),
            None => format!(" datatype=\"{datatype}\""),
        };
        format!("<literal{kind}>{}</literal>", text(&value))
    };
    let mut out = String::from(
        "<?xml version=\"1.0\"?>\n<sparql xmlns=\"http://www.w3.org/2005/sparql-results#\">\n  <head>\n",
    );
    for column in &table.columns {
        out.push_str(&format!("    <variable name=\"{column}\"/>\n"));
    }
    out.push_str("  </head>\n  <results>\n");
    for row in &table.tsv_rows {
        out.push_str("    <result>\n");
        for (column, cell) in table.columns.iter().zip(row).filter(|(_, cell)| !cell.is_empty()) {
            out.push_str(&format!(
                "      <binding name=\"{column}\">\n        {}\n      </binding>\n",
                value(cell)
            ));
        }
        out.push_str("    </result>\n");
    }
    out.push_str("  </results>\n</sparql>\n");
    out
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

    // Apply any SPARQL UPDATE files to the model. This mutates the model that is
    // passed along the chain / saved by --output. We round-trip through an
    // oxigraph store: load triples, apply updates, dump back, reparse.
    if !args.update.is_empty() {
        let store = crate::sparql::store_of(&mut model)?;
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
        drop(store);
        let updated = crate::io::load_bytes(dumped, Format::RdfXml)?;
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

    if asks_a_query(args) {
        run_queries(&mut model, args, use_graphs, on_disk)?;
    } else if args.update.is_empty() {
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

/// Whether the command line gives a query to run, beside the updates.
fn asks_a_query(args: &Args) -> bool {
    args.query_string.is_some()
        || [&args.query, &args.query_pairs, &args.queries, &args.construct, &args.select]
            .iter()
            .any(|given| !given.is_empty())
}

/// Run every query `args` gives over `model`, each to its own output.
fn run_queries(
    model: &mut crate::model::Model,
    args: &Args,
    use_graphs: bool,
    on_disk: bool,
) -> anyhow::Result<()> {
    let mut q = Queryable::from_lent_model(model)?;
    // `--use-graphs`: the root and each ontology it imports directly are graphs of
    // their own, and the default graph is their union.
    if use_graphs {
        let direct: Vec<crate::model::ImportSource> =
            model.import_sources.iter().filter(|s| s.direct).cloned().collect();
        if !direct.is_empty() {
            let mut root = model.clone();
            crate::cmd::set_imports_apart(&mut root);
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

    let result = |path: &std::path::Path, out: Option<&std::path::Path>| -> anyhow::Result<(String, Vec<u8>)> {
        let sparql =
            std::fs::read_to_string(path).with_context(|| format!("reading query {}", path.display()))?;
        let name = format_name(&args.format, out, &sparql);
        let written = answer(&q, &sparql, &name, tdb_order.as_ref())
            .with_context(|| format!("running query {}", path.display()))?;
        Ok((name, written))
    };

    // `-q,--query <FILE> <OUTPUT>` pairs (repeatable), via either the canonical
    // `--query` (when given an OUTPUT) or the explicit `--query-pair`. Each takes
    // any query form: a CONSTRUCT writes its triples, not a table of them
    // (MONDO's `mirror-hgnc` is one). A lone `--query <FILE>` (single value) is
    // the to-`--output`/stdout form, handled with `--query-string` below.
    let query_as_pairs: &[PathBuf] = if args.query.len() >= 2 { &args.query } else { &[] };
    for pair in args.query_pairs.chunks(2).chain(query_as_pairs.chunks(2)) {
        let [path, out] = pair else { bail!("--query expects FILE and OUTPUT") };
        std::fs::write(out, result(path, Some(out))?.1)?;
    }

    // `-Q,--queries <FILE>...`: each to a file in the output directory, or in the
    // working directory where none is given, named for the query and its format.
    for path in &args.queries {
        let (name, written) = result(path, None)?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        // The folder is the caller's to make.
        let out = args.output_dir.clone().unwrap_or_default().join(format!("{stem}.{name}"));
        std::fs::write(&out, written).with_context(|| format!("writing {}", out.display()))?;
    }

    // `-c,--construct <FILE> <OUTPUT>` and `-s,--select <FILE> <OUTPUT>`
    // (repeatable): as `--query`. A trailing lone FILE goes to --output/stdout.
    for (path, out) in query_pairs(&args.construct).into_iter().chain(query_pairs(&args.select)) {
        let out = out.or(args.output.as_deref());
        write_result(out, &result(path, out)?.1)?;
    }

    // Single query (a lone `--query <FILE>`, or an inline string) → --output/stdout.
    let single = match (args.query.as_slice(), &args.query_string) {
        ([path], _) => Some(std::fs::read_to_string(path)?),
        (_, Some(s)) => Some(s.clone()),
        _ => None,
    };
    if let Some(sparql) = single {
        let out = args.output.as_deref();
        let name = format_name(&args.format, out, &sparql);
        write_result(out, &answer(&q, &sparql, &name, tdb_order.as_ref())?)?;
    }
    Ok(())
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

/// Write a result to `out`, or to standard output, where one that does not end
/// its last line has it ended.
fn write_result(out: Option<&std::path::Path>, written: &[u8]) -> anyhow::Result<()> {
    use std::io::Write;
    let Some(out) = out else {
        let mut stdout = std::io::stdout();
        stdout.write_all(written)?;
        if written.last().is_some_and(|b| *b != b'\n') {
            stdout.write_all(b"\n")?;
        }
        return Ok(());
    };
    std::fs::write(out, written).with_context(|| format!("writing {}", out.display()))
}

/// The graph a CONSTRUCT or a DESCRIBE gives, its triples in the order they go
/// into it. `None` for a CONSTRUCT whose template names a triple as a term.
fn result_graph(q: &Queryable, sparql: &str) -> anyhow::Result<Option<crate::io::jena_ttl::JenaGraph>> {
    if crate::sparql::query_form(sparql) == QueryForm::Describe {
        return described_graph(q, sparql).map(Some);
    }
    constructed_graph(q, sparql)
}

/// A term as a graph holds it. A blank node among solutions in the graph's own
/// order is an IRI whose name starts `_:`.
fn graph_node(term: &oxigraph::model::Term) -> Option<crate::io::jena_ttl::JNode> {
    use crate::io::jena_ttl::JNode;
    use oxigraph::model::Term;
    const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
    Some(match term {
        Term::NamedNode(n) => match n.as_str().strip_prefix("_:") {
            Some(label) => JNode::Bnode(label.to_string()),
            None => JNode::Iri(n.as_str().to_string()),
        },
        Term::BlankNode(b) => JNode::Bnode(b.as_str().to_string()),
        Term::Literal(l) => JNode::Lit {
            lex: l.value().to_string(),
            lang: l.language().map(|s| s.to_string()),
            dt: (l.language().is_none() && l.datatype().as_str() != XSD_STRING)
                .then(|| l.datatype().as_str().to_string()),
        },
        #[allow(unreachable_patterns)]
        _ => return None,
    })
}

/// The graph a DESCRIBE gives: the statements about each node it describes, and
/// about each blank node those name, at every depth.
fn described_graph(q: &Queryable, sparql: &str) -> anyhow::Result<crate::io::jena_ttl::JenaGraph> {
    use crate::io::jena_ttl::{JNode, JenaGraph};
    use crate::sparql::jena_order as jo;

    fn add_about(
        q: &Queryable,
        node: &JNode,
        graph: &mut JenaGraph,
        visited: &mut std::collections::HashSet<JNode>,
    ) -> anyhow::Result<()> {
        let name = match node {
            JNode::Iri(iri) => iri.clone(),
            JNode::Bnode(label) => format!("_:{label}"),
            JNode::Lit { .. } => return Ok(()),
        };
        visited.insert(node.clone());
        for (predicate, object) in q.statements_about(&name)? {
            let Some(object) = graph_node(&object) else { continue };
            graph.add(node.clone(), &predicate, object.clone());
            if matches!(object, JNode::Bnode(_)) && !visited.contains(&object) {
                add_about(q, &object, graph, visited)?;
            }
        }
        Ok(())
    }

    // The nodes are described in the order of a hash set of them.
    let nodes: Vec<JNode> = q.described(sparql)?.iter().filter_map(graph_node).collect();
    let hashes: Vec<i32> = nodes
        .iter()
        .map(|n| match n {
            JNode::Iri(name) | JNode::Bnode(name) => jo::node_hash(name),
            JNode::Lit { .. } => 0,
        })
        .collect();
    let mut graph = JenaGraph::default();
    for i in crate::owlapi_hash::hashset_order(&hashes) {
        add_about(q, &nodes[i], &mut graph, &mut Default::default())?;
    }
    Ok(graph)
}

/// The graph a CONSTRUCT gives, built solution by solution in the order the query
/// gives them: its own where it sorts them, and otherwise the one the graph finds
/// them in. The template's blank nodes are new ones in each solution.
fn constructed_graph(q: &Queryable, sparql: &str) -> anyhow::Result<Option<crate::io::jena_ttl::JenaGraph>> {
    use crate::io::jena_ttl::{JNode, JenaGraph};
    use oxigraph::model::Term;
    use spargebra::term::{NamedNodePattern, TermPattern};
    let (Some(template), Some(select)) = (crate::sparql::construct_template(sparql), construct_as_select(sparql))
    else {
        // The parser reports what is wrong with it.
        return Ok(None);
    };
    let sorted = crate::sparql::solution_modifiers(sparql).order_by.is_some();
    let in_order = if sorted { None } else { crate::sparql::solutions_in_order(q, &select).ok().flatten() };
    let (vars, rows) = match in_order {
        Some(found) => (found.columns, found.rows),
        None => q.raw_solutions(&select)?,
    };
    let mut graph = JenaGraph::default();
    for (r, row) in rows.iter().enumerate() {
        let bound = |v: &str| -> Option<JNode> {
            vars.iter().position(|c| c == v).and_then(|col| row[col].as_ref()).and_then(graph_node)
        };
        // `Err` is a term the graph cannot hold.
        let term_of = |t: &TermPattern| -> Result<Option<JNode>, ()> {
            Ok(match t {
                TermPattern::Variable(v) => bound(v.as_str()),
                TermPattern::NamedNode(n) => graph_node(&Term::NamedNode(n.clone())),
                TermPattern::Literal(l) => graph_node(&Term::Literal(l.clone())),
                TermPattern::BlankNode(b) => Some(JNode::Bnode(format!("r{r}{}", b.as_str()))),
                #[allow(unreachable_patterns)]
                _ => return Err(()),
            })
        };
        for t in &template {
            let p = match &t.predicate {
                NamedNodePattern::NamedNode(n) => Some(JNode::Iri(n.as_str().to_string())),
                NamedNodePattern::Variable(v) => bound(v.as_str()),
            };
            let (Ok(s), Ok(o)) = (term_of(&t.subject), term_of(&t.object)) else { return Ok(None) };
            // A triple with an unbound variable is skipped, and so is one with a
            // literal for a subject or anything but an IRI for a predicate.
            let (Some(s), Some(JNode::Iri(p)), Some(o)) = (s, p, o) else { continue };
            if !matches!(s, JNode::Lit { .. }) {
                graph.add(s, &p, o);
            }
        }
    }
    Ok(Some(graph))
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
    fn a_format_is_named_by_the_option_the_file_or_the_query() {
        let select = "SELECT ?s WHERE { ?s ?p ?o }";
        assert_eq!(format_name("tsv", Some(&p("out.csv")), select), "tsv");
        assert_eq!(format_name("", Some(&p("out.csv")), select), "csv");
        assert_eq!(format_name("", Some(&p("out")), select), "");
        assert_eq!(format_name("", None, select), "csv");
        assert_eq!(format_name("", None, "ASK { ?s ?p ?o }"), "txt");
        assert_eq!(format_name("", None, "DESCRIBE <http://example.org/a>"), "ttl");
        assert_eq!(format_name("", None, "CONSTRUCT { ?s ?p ?o } WHERE { ?s ?p ?o }"), "ttl");
    }

    /// A name that is no result format is CSV for solutions and Turtle for triples:
    /// OBA's `--format --csv`, EFO's `--select … $@.tmp` and its CONSTRUCT into
    /// `components/gwas_template.owl`.
    #[test]
    fn a_name_that_is_no_format_is_the_result_s_own() {
        for name in ["", "--csv", "tmp", "txt", "owl"] {
            assert_eq!(syntax_named(name, false), Syntax::Csv, "{name}");
            assert_eq!(syntax_named(name, true), Syntax::Turtle, "{name}");
        }
        assert_eq!(syntax_named("TSV", false), Syntax::Tsv);
        assert_eq!(syntax_named("nt", true), Syntax::NTriples);
        assert_eq!(syntax_named("xml", true), Syntax::RdfXml);
    }
}
