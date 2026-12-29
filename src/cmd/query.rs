//! `query` — run a SPARQL SELECT/ASK/CONSTRUCT over the ontology.
//!
//! Supports repeatable `--query <FILE> <OUTPUT>`, `--queries <FILE>...`, single
//! `--query`/`--query-string`, multiple `--update <FILE>` (SPARQL UPDATE applied
//! to the model), result `--format`, and `--output-dir`.
//! Evaluation is always in memory. `--tdb true` and `--tdb-directory` order a solution
//! table with no `ORDER BY` by each term's first appearance in the `--input` file, and
//! `--create-tdb true` leaves the ontology in a folder that a later `--tdb-directory`
//! names in the place of an `--input`.

use std::path::PathBuf;

use anyhow::{anyhow, bail, Context};
use clap::builder::{OsStringValueParser, TypedValueParser};
use clap::Args as ClapArgs;
use oxigraph::io::RdfFormat;

use crate::cmd::Switch;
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
    /// stdout). The serialization format follows --format (ttl, nt, nq, xml or
    /// jsonld), else the OUTPUT extension, else Turtle.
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
    /// saved by --output. No query is run beside an update.
    #[arg(short = 'u', long = "update", num_args = 1..)]
    pub update: Vec<PathBuf>,
    /// Output file for a single query (defaults to stdout), or for the ontology an
    /// --update leaves. With queries that each name their own OUTPUT, with --queries
    /// and with --create-tdb, nothing is written to it.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Directory for query outputs. Used by --queries. Without it, or with an empty
    /// name, they are written in the current one.
    #[arg(short = 'O', long = "output-dir", value_parser = OsStringValueParser::new().map(PathBuf::from))]
    pub output_dir: Option<PathBuf>,
    /// Result format: csv, tsv or sxml for a SELECT, and ttl, nt, nq, xml or jsonld
    /// for a CONSTRUCT or a DESCRIBE; an ASK writes `true` or `false` whatever it
    /// is. Any other name is csv for a SELECT and ttl for the triples of the others. The default is EMPTY, meaning "not given": an absent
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
    /// Give the rows of a SELECT with no ORDER BY in the order the --input file first
    /// has their terms. The query is evaluated in memory either way.
    #[arg(short = 't', long = "tdb", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub tdb: Option<Switch>,
    /// With --tdb or --tdb-directory, leave the ontology in the folder when the
    /// queries are done, for a later --tdb-directory to read.
    #[arg(short = 'k', long = "keep-tdb-mappings", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub keep_tdb_mappings: Option<Switch>,
    /// A folder --create-tdb or --keep-tdb-mappings left an ontology in, which is
    /// queried where no --input is given. What it holds is removed when the queries are
    /// done, unless --keep-tdb-mappings is given. For those two, the folder to make.
    #[arg(short = 'd', long = "tdb-directory")]
    pub tdb_directory: Option<PathBuf>,
    /// Leave the ontology in the folder --tdb-directory names (.tdb without it), and
    /// run no query.
    #[arg(short = 'C', long = "create-tdb", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub create_tdb: Option<Switch>,
    /// Accepted for compatibility: an --update is applied in memory.
    #[arg(short = 'y', long = "temporary-file", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::SwitchParser)]
    pub temporary_file: Option<Switch>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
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
            let mut table = ordered_table(q, sparql, tdb_order)?;
            renumber_blank_nodes(&mut table);
            let syntax = syntax_named(name, false);
            if table.rows.is_empty() {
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
                (Syntax::RdfXml, Some(graph)) => (
                    Some(crate::io::graph_rdfxml::write(graph, &query_prefixes(sparql))?),
                    RdfFormat::RdfXml,
                ),
                (Syntax::JsonLd, Some(graph)) => (
                    Some(crate::io::graph_jsonld::write(graph, &query_prefixes(sparql))),
                    RdfFormat::JsonLd { profile: oxigraph::io::JsonLdProfileSet::empty() },
                ),
                (Syntax::RdfXml, None) => (None, RdfFormat::RdfXml),
                (Syntax::JsonLd, None) => {
                    (None, RdfFormat::JsonLd { profile: oxigraph::io::JsonLdProfileSet::empty() })
                }
                (Syntax::Csv, _) => bail!("No output format for Lang:CSV"),
                (Syntax::Tsv, _) => bail!("No output format for Lang:TSV"),
                (Syntax::ResultsXml, _) => bail!("No output format for Lang:SPARQL-Results-XML"),
            };
            match written {
                Some(written) => Ok(written),
                None => q.construct(sparql, plain),
            }
        }
    }
}

/// Render a table of solutions, of which there is at least one.
fn render_solutions(table: &QueryTable, syntax: Syntax) -> anyhow::Result<String> {
    let lang = match syntax {
        Syntax::Csv => return Ok(table.render(true)),
        Syntax::Tsv => return Ok(table.render(false)),
        Syntax::ResultsXml => {
            let line_end = |c| matches!(c, '\r' | '\n').then(|| format!("&#x{:02X};", c as u32));
            return Ok(render_results_xml(table, line_end));
        }
        Syntax::Turtle => "Turtle",
        Syntax::NTriples => "N-Triples",
        Syntax::NQuads => "N-Quads",
        Syntax::RdfXml => "RDF/XML",
        Syntax::JsonLd => "JSON-LD",
    };
    bail!("Not registered as a SPARQL result set output syntax: Lang:{lang}")
}

/// A table of solutions as SPARQL Query Results XML. A variable a solution leaves
/// unbound has no binding in it. `escape` gives the reference a control character is
/// written as, where it is not written as itself.
pub(crate) fn render_results_xml(table: &QueryTable, escape: impl Fn(char) -> Option<String>) -> String {
    let text = |s: &str| {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                c => match escape(c) {
                    Some(reference) => out.push_str(&reference),
                    None => out.push(c),
                },
            }
        }
        out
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

/// A query's answer with its rows in order: the order its `ORDER BY` puts them in,
/// or the one the graph, or the table a `GROUP BY` gathers its groups in, gives
/// them in.
///
/// Every command that shows a query's rows takes them from here — `query` under
/// each of its flags, `verify` and `report` alike.
pub(crate) fn ordered_table(
    q: &Queryable,
    sparql: &str,
    tdb_order: Option<&std::collections::HashMap<String, usize>>,
) -> anyhow::Result<QueryTable> {
    // The clauses that settle the order are read from the parsed query; what
    // reads the text for its patterns below reads it without its comments.
    let modifiers = crate::sparql::solution_modifiers(sparql);
    let plain = &crate::sparql::without_comments(sparql);
    // A GROUP BY decides the row order on its own, above the graph, so it stands
    // whether or not the rows came from `--tdb`.
    let groups = if modifiers.groups { crate::sparql::groups(q, plain, tdb_order.is_none())? } else { None };
    let (mut table, in_order) = match groups {
        Some(answer) => answer,
        None => (q.query_table(sparql)?, false),
    };
    if !table.select || table.rows.len() < 2 || in_order || modifiers.sorts {
        return Ok(table);
    }
    match tdb_order {
        // Rows that meet those of a subquery with an `ORDER BY` follow that.
        Some(_) if modifiers.sorts_anywhere => {}
        Some(o) => apply_tdb_order(&mut table, o),
        // A plain SELECT has no order of its own: the rows come out in the order
        // the graph answers the pattern in.
        None => {
            let ordered = crate::sparql::rows_in_order(q, plain).ok().flatten();
            let by_order = modifiers.cut_inside || modifiers.reduced;
            if let Some(ordered) = ordered.filter(|t| by_order || t.rows.len() == table.rows.len()) {
                table = ordered;
            }
        }
    }
    Ok(table)
}

/// Name every blank node the result mentions for the position it first appears at.
///
/// A blank node has no name of its own — the one the store holds is an artefact of
/// how the document was read. What reaches the file is the order the rows mention
/// it in, so a result that returns a blank node says the same thing every time it
/// is run, whatever the store called it.
pub(crate) fn renumber_blank_nodes(table: &mut QueryTable) {
    if !table.select {
        return;
    }
    let mut names: std::collections::HashMap<String, String> = Default::default();
    for (row, cells) in table.rows.iter_mut().zip(&mut table.tsv_rows) {
        // A cell's solution-table form tells a node from a text that reads as one.
        for (plain, cell) in row.iter_mut().zip(cells).filter(|(_, cell)| cell.starts_with("_:")) {
            let next = names.len();
            let name = names.entry(cell.clone()).or_insert_with(|| format!("_:b{next}"));
            plain.clone_from(name);
            cell.clone_from(name);
        }
    }
}

/// A literal cell split into (lexical form, language, datatype IRI). A bare
/// number or boolean is the abbreviated form of its XSD datatype.
pub(crate) fn literal_parts(t: &str) -> (String, Option<String>, String) {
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
                    Some('f') => lex.push('\u{c}'),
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
    let (mut create_tdb, mut on_disk, mut keep_tdb_mappings, mut use_graphs) = (false, false, false, false);
    if !args.update.is_empty() {
        read(&args.temporary_file, "temporary-file")?;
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
    // An update's ontology is what the command is for, and a dataset is. A query beside
    // either is not run, and the console says so.
    let runs_queries = args.update.is_empty() && !create_tdb;
    if !runs_queries && asks_a_query(args) {
        let instead = if create_tdb { "--create-tdb true" } else { "--update" };
        status!("query: {instead} is given, so no query is run: {}", asked_queries(args).join(", "));
    }
    // An on-disk query is of its `--input`, or of the dataset the folder it names holds
    // where it gives none.
    let folder = args.tdb_directory.clone().unwrap_or_else(|| crate::cmd::TDB_DIRECTORY.into());
    let dataset = match (&args.input, &args.tdb_directory) {
        (None, Some(dir)) if on_disk || create_tdb => {
            let Some(dataset) = crate::cmd::open_tdb(dir) else {
                bail!(
                    "Running query without an input requires an existing TDB directory: {} holds no dataset",
                    dir.display()
                );
            };
            Some(dataset)
        }
        (None, None) if create_tdb || on_disk && piped.is_none() => {
            bail!("Either an --input or existing --tdb-directory is required")
        }
        _ => None,
    };
    if create_tdb {
        // The chain goes on with the ontology it had.
        if dataset.is_none() {
            let model = crate::cmd::take_or_load_no_imports(None, args.input.as_deref(), &args.common)?;
            crate::cmd::create_tdb(&model, args.input.as_deref(), &folder)?;
        }
        return Ok(piped);
    }
    // `-g,--use-graphs true` resolves the `owl:imports` closure and MERGES it into
    // the model before the store is loaded, so the single graph the query sees is
    // the root ontology unioned with everything it imports. Without the flag the
    // root document is loaded on its own and only its own axioms are visible, and so
    // they are for an ontology that imports nothing, though it has a closure that
    // outlives its imports.
    let imports_nothing = piped.as_ref().is_some_and(crate::model::Model::outlives_imports);
    // A dataset is queried apart from the chain, which goes on with the ontology it had.
    let (chained, piped) = if dataset.is_some() { (piped, None) } else { (None, piped) };
    let mut model = match &dataset {
        Some(dataset) => crate::cmd::take_or_load_no_imports(None, Some(dataset), &args.common)?,
        None => {
            // On disk, `--input` names the document the ontology of a chain was read from.
            let input = args.input.as_deref().filter(|_| piped.is_none() || !on_disk);
            if use_graphs && !imports_nothing {
                crate::cmd::take_or_load(piped, input, &args.common)?
            } else {
                crate::cmd::take_or_load_no_imports(piped, input, &args.common)?
            }
        }
    };
    args.common.apply(&mut model)?;

    if use_graphs && crate::progress::verbosity() >= 1 {
        status!("query: --use-graphs: querying the root ontology unioned with its import closure");
    }
    let document = dataset.as_deref().or(args.input.as_deref()).filter(|_| on_disk);

    // Apply any SPARQL UPDATE files to the model. This mutates the model that is
    // passed along the chain / saved by --output. We round-trip through an
    // oxigraph store: load triples, apply updates, write the graph, read it back.
    if !args.update.is_empty() {
        let updated = crate::sparql::Updated::of(&mut model)?;
        for upath in &args.update {
            let sparql = std::fs::read_to_string(upath)
                .with_context(|| format!("reading update {}", upath.display()))?;
            crate::sparql::update(&updated.store, &sparql)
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
            &updated.store,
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
        let mut updated = crate::cmd::read_graph_of(&model, updated.turtle()?)?;
        // Preserve the original prefix map and document metadata for downstream
        // serialization — `from_parts` alone would drop the scanned xmlns/idspaces
        // the RDF/XML and OBO writers need.
        let mut out = crate::model::Model::from_parts(
            std::mem::take(&mut updated.ont),
            crate::model::clone_prefixes(&model.prefixes),
        );
        out.carry_meta_from(&model);
        out.take_nodes_of(updated);
        out.opened.read_back();
        // The updated ontology is read back, as a document is: it is as read, and what
        // it says it imports is read with it.
        out.mark_root_as_read();
        if std::mem::take(&mut out.imports_unread) {
            out.imports_closure = None;
            out.banner_docs.clear();
            if let Some(from) = out.imports_from.clone() {
                let common = crate::cmd::CommonArgs { catalog: from.catalog, ..Default::default() };
                crate::cmd::read_imports_closure(&mut out, from.input.as_deref(), &common)?;
            }
        }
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
        // Read back with no imports, it has no closure from before, nor the
        // names that one gave.
        if out.outlives_imports() {
            crate::cmd::end_outliving_closure(&mut out);
            crate::cmd::stand_alone(&mut out);
        }
        model = out;
    }

    if runs_queries && asks_a_query(args) {
        run_queries(&mut model, args, use_graphs, document)?;
    } else if runs_queries {
        bail!("query requires --query/--query-string, --construct, --select, --query-pair, --queries, or --update");
    }

    if !args.update.is_empty() {
        crate::cmd::maybe_save(&mut model, args.output.as_deref(), None)?;
    }

    if on_disk && !keep_tdb_mappings {
        crate::cmd::remove_tdb(&folder);
    } else if on_disk && dataset.is_none() {
        crate::cmd::create_tdb(&model, document, &folder)?;
    }

    Ok(chained.or(Some(model)))
}

/// The queries the command line gives, as it names them.
fn asked_queries(args: &Args) -> Vec<String> {
    let mut asked: Vec<String> = Vec::new();
    for pairs in [&args.query, &args.select, &args.construct, &args.query_pairs] {
        asked.extend(query_pairs(pairs).iter().map(|(query, _)| query.display().to_string()));
    }
    asked.extend(args.queries.iter().map(|query| query.display().to_string()));
    asked.extend(args.query_string.iter().map(|_| "--query-string".to_string()));
    asked
}

/// Whether the command line gives a query to run.
fn asks_a_query(args: &Args) -> bool {
    args.query_string.is_some()
        || [&args.query, &args.query_pairs, &args.queries, &args.construct, &args.select]
            .iter()
            .any(|given| !given.is_empty())
}

/// Run every query `args` gives over `model`, each to its own output. `document` is
/// the file the model was read from where the query is on disk.
fn run_queries(
    model: &mut crate::model::Model,
    args: &Args,
    use_graphs: bool,
    document: Option<&std::path::Path>,
) -> anyhow::Result<()> {
    // `--use-graphs`: the root and each ontology of its imports closure are graphs of
    // their own, and the default graph is their union.
    let q = if use_graphs && !model.import_sources.is_empty() {
        Queryable::from_documents(crate::cmd::documents_among_imports(model)?)?
    } else {
        Queryable::from_lent_model(model)?
    };

    // `--tdb true` puts a SELECT with no `ORDER BY` into DOCUMENT order rather than
    // the store's own order: rows sort on the first column's term, keyed by where
    // that term first appears in the `--input` file — on MONDO's
    // `release-report.sparql` over `mondo-base.owl`, all 36,079 rows. The key is a
    // byte scan of `--input`, so a model piped in from a previous step has no
    // document to key on and `--tdb true` leaves its solution order untouched.
    // Only built when `--tdb true` is actually given, so no other query is
    // re-ordered.
    let tdb_order: Option<std::collections::HashMap<String, usize>> = document.and_then(first_appearance_order);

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
            let Some(object) = crate::sparql::jena_node(&object) else { continue };
            graph.add(node.clone(), &predicate, object.clone());
            if matches!(object, JNode::Bnode(_)) && !visited.contains(&object) {
                add_about(q, &object, graph, visited)?;
            }
        }
        Ok(())
    }

    // The nodes are described in the order of a hash set of them.
    let nodes: Vec<JNode> = q.described(sparql)?.iter().filter_map(crate::sparql::jena_node).collect();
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
/// them in. The template's blank nodes are new ones in each solution, named by the
/// solution and by where the template first has them.
fn constructed_graph(q: &Queryable, sparql: &str) -> anyhow::Result<Option<crate::io::jena_ttl::JenaGraph>> {
    use crate::io::jena_ttl::{JNode, JenaGraph};
    use oxigraph::model::Term;
    use spargebra::term::{NamedNodePattern, TermPattern};
    let (Some(template), Some(select)) = (crate::sparql::construct_template(sparql), crate::sparql::construct_as_select(sparql))
    else {
        // The parser reports what is wrong with it.
        return Ok(None);
    };
    let sorted = crate::sparql::solution_modifiers(sparql).sorts;
    let in_order = if sorted { None } else { crate::sparql::solutions_in_order(q, &select).ok().flatten() };
    let (vars, rows) = match in_order {
        Some(found) => (found.columns, found.rows),
        None => q.raw_solutions(&select)?,
    };
    let mut blank_nodes: std::collections::HashMap<&str, usize> = Default::default();
    for term in template.iter().flat_map(|t| [&t.subject, &t.object]) {
        if let TermPattern::BlankNode(b) = term {
            let next = blank_nodes.len();
            blank_nodes.entry(b.as_str()).or_insert(next);
        }
    }
    let mut graph = JenaGraph::default();
    for (r, row) in rows.iter().enumerate() {
        let bound = |v: &str| -> Option<JNode> {
            vars.iter().position(|c| c == v).and_then(|col| row[col].as_ref()).and_then(crate::sparql::jena_node)
        };
        // `Err` is a term the graph cannot hold.
        let term_of = |t: &TermPattern| -> Result<Option<JNode>, ()> {
            Ok(match t {
                TermPattern::Variable(v) => bound(v.as_str()),
                TermPattern::NamedNode(n) => crate::sparql::jena_node(&Term::NamedNode(n.clone())),
                TermPattern::Literal(l) => crate::sparql::jena_node(&Term::Literal(l.clone())),
                TermPattern::BlankNode(b) => Some(JNode::Bnode(format!("r{r}b{}", blank_nodes[b.as_str()]))),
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
