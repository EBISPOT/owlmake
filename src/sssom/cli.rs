//! The `owlmake sssom` command line. It is intercepted in `main` before the
//! command-chaining harness (a SSSOM command line has positional inputs and
//! `--<slot>` options that the chainer must not see), then parsed here
//! command-by-command: each subcommand carries its own long/short options,
//! `--x/--no-x` boolean pairs, and — for `filter`/`annotate` — one dynamically
//! generated `--<slot>` option per SSSOM schema slot.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::cliques::{self, Counts};
use super::converter::SSSOM_BUILT_IN;
use super::io;
use crate::emulation::Behaviour;
use super::schema::{has_slot, Of};
use super::table::{number_cell, Table};
use super::{is_multivalued, value_to_cell, MappingSet, KEY_FEATURES, MAPPING_SET_SLOTS, SLOT_ORDER};

/// Top-level entry point. Returns a process exit code.
pub fn main(args: &[String]) -> i32 {
    match run(args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("sssom: error: {e:#}");
            1
        }
    }
}

/// The commands of `sssom` that owlmake runs.
pub(crate) const COMMANDS: &[&str] = &[
    "convert", "parse", "validate", "split", "ptable", "dedupe", "dosql", "diff", "partition",
    "cliquesummary", "crosstab", "correlations", "merge", "rewire", "reconcile-prefixes", "sort",
    "filter", "annotate", "remove", "invert",
];

/// Those it knows and does not run.
pub(crate) const NOT_RUN: &[&str] = &["sparql", "serve-rdf"];

/// owlmake's own: `transform` is `sssom-cli`.
const OTHERS: &[&str] = &["transform", "help"];

fn run(args: &[String]) -> Result<i32> {
    // Global options precede the subcommand: -v/--verbose, -q/--quiet, --version.
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-v" | "--verbose" | "-q" | "--quiet" => i += 1,
            "--version" => {
                println!("sssom, version {} (owlmake)", env!("CARGO_PKG_VERSION"));
                return Ok(0);
            }
            "--help" | "-h" => {
                print_main_help();
                return Ok(0);
            }
            s if s.starts_with('-') => bail!("no such option: {s}"),
            _ => break,
        }
    }
    if i >= args.len() {
        print_main_help();
        return Ok(0);
    }
    let cmd = args[i].clone();
    let rest = &args[i + 1..];
    if NOT_RUN.contains(&cmd.as_str()) {
        bail!("`sssom {cmd}` is recognised but not yet implemented in owlmake");
    }
    if ![COMMANDS, OTHERS].concat().contains(&cmd.as_str()) {
        bail!("no such command '{cmd}'.");
    }
    match cmd.as_str() {
        "convert" => cmd_convert(rest),
        "parse" => cmd_parse(rest),
        "validate" => cmd_validate(rest),
        "split" => cmd_split(rest),
        "dedupe" => cmd_dedupe(rest),
        "diff" => cmd_diff(rest),
        "merge" => cmd_merge(rest),
        "sort" => cmd_sort(rest),
        "filter" => cmd_filter(rest),
        "annotate" => cmd_annotate(rest),
        "remove" => cmd_remove(rest),
        "invert" => cmd_invert(rest),
        "reconcile-prefixes" => cmd_reconcile_prefixes(rest),
        "crosstab" => cmd_crosstab(rest),
        "correlations" => cmd_correlations(rest),
        "partition" => cmd_partition(rest),
        "cliquesummary" => cmd_cliquesummary(rest),
        "ptable" => cmd_ptable(rest),
        "rewire" => cmd_rewire(rest),
        // The SSSOM/Transform rule engine, reachable both as
        // `owlmake sssom transform` and through the `sssom-cli` entry point;
        // the two share one mapping model.
        "transform" => Ok(crate::sssom::sssom_cli::main(rest)),
        "help" => {
            print_main_help();
            Ok(0)
        }
        "dosql" => cmd_dosql(rest),
        _ => unreachable!(),
    }
}

// ────────────────────────────── tiny option parser ──────────────────────────

/// A value option: every accepted spelling (`-o`, `--output`) maps to a canonical
/// name and a value arity (1 or 2).
struct Val(&'static str, usize, &'static [&'static str]);
/// A boolean option: every accepted spelling maps to canonical name + the value
/// it sets (so `--no-foo` → ("foo", false)).
struct Flag(&'static str, bool, &'static [&'static str]);

#[derive(Default)]
struct Parsed {
    pos: Vec<String>,
    vals: BTreeMap<String, Vec<String>>,
    flags: BTreeMap<String, bool>,
}
impl Parsed {
    fn val(&self, k: &str) -> Option<&str> {
        self.vals.get(k).and_then(|v| v.first()).map(String::as_str)
    }
    fn multi(&self, k: &str) -> Vec<String> {
        self.vals.get(k).cloned().unwrap_or_default()
    }
    fn flag(&self, k: &str, default: bool) -> bool {
        self.flags.get(k).copied().unwrap_or(default)
    }
    /// The value of an option that is given one of the words for true or false.
    fn truth(&self, k: &str, default: bool) -> Result<bool> {
        let Some(word) = self.vals.get(k).and_then(|v| v.last()) else { return Ok(default) };
        match word.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "t" | "yes" | "y" | "on" => Ok(true),
            "0" | "false" | "f" | "no" | "n" | "off" => Ok(false),
            _ => bail!("option --{} takes true or false, not '{word}'", k.replace('_', "-")),
        }
    }
}

/// Parse `tokens` against the value/flag specs. When `dynamic` is set, an unknown
/// `--name`/`--name=val` is accepted as a single-value option named `name` (this
/// is how `filter`/`annotate` accept one `--<slot>` per schema slot).
fn parse(tokens: &[String], vals: &[Val], flags: &[Flag], dynamic: bool) -> Result<Parsed> {
    let mut out = Parsed::default();
    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "--help" || tok == "-h" {
            // Defer to a generic note; full per-command help text is large.
            println!("(owlmake sssom) options follow the upstream sssom CLI.");
            std::process::exit(0);
        }
        if tok.starts_with('-') && tok != "-" {
            let (name, inline) = match tok.split_once('=') {
                Some((n, v)) => (n.to_string(), Some(v.to_string())),
                None => (tok.clone(), None),
            };
            if let Some(Flag(canon, set, _)) = flags.iter().find(|f| f.2.contains(&name.as_str())) {
                out.flags.insert(canon.to_string(), *set);
                i += 1;
                continue;
            }
            if let Some(Val(canon, n, _)) = vals.iter().find(|v| v.2.contains(&name.as_str())) {
                let mut collected = Vec::new();
                if let Some(v) = inline {
                    collected.push(v);
                }
                i += 1;
                while collected.len() < *n {
                    let v = tokens.get(i).with_context(|| format!("option {name} requires a value"))?;
                    collected.push(v.clone());
                    i += 1;
                }
                out.vals.entry(canon.to_string()).or_default().extend(collected);
                continue;
            }
            // Short combined form like `-oFILE`.
            if !name.starts_with("--") && name.len() > 2 {
                let short = &name[..2];
                if let Some(Val(canon, _, _)) = vals.iter().find(|v| v.2.contains(&short)) {
                    out.vals.entry(canon.to_string()).or_default().push(name[2..].to_string());
                    i += 1;
                    continue;
                }
            }
            if dynamic && name.starts_with("--") {
                let canon = name[2..].replace('-', "_");
                let v = match inline {
                    Some(v) => v,
                    None => {
                        i += 1;
                        tokens.get(i).with_context(|| format!("option {name} requires a value"))?.clone()
                    }
                };
                out.vals.entry(canon).or_default().push(v);
                i += 1;
                continue;
            }
            bail!("no such option: {name}");
        } else {
            out.pos.push(tok.clone());
            i += 1;
        }
    }
    Ok(out)
}

// shared option specs
fn output_opt() -> Val {
    Val("output", 1, &["-o", "--output"])
}

/// Open the configured output sink (file or stdout).
fn writer(output: Option<&str>) -> Result<Box<dyn Write>> {
    match output {
        Some(p) if p != "-" => Ok(Box::new(
            std::fs::File::create(p).with_context(|| format!("creating {p}"))?,
        )),
        _ => Ok(Box::new(std::io::stdout())),
    }
}

/// Serialize a mapping set to `output` in `format` (defaults: explicit format,
/// else output extension, else tsv).
fn write_output(
    ms: &MappingSet,
    output: Option<&str>,
    format: Option<&str>,
    condense: bool,
) -> Result<()> {
    let fmt = format
        .map(str::to_string)
        .or_else(|| {
            output
                .filter(|o| *o != "-")
                .and_then(|o| Path::new(o).extension().and_then(|e| e.to_str()).map(str::to_string))
        })
        .unwrap_or_else(|| "tsv".to_string());
    let mut w = writer(output)?;
    let condense = condense && lifts_shared_slots();
    let text = match fmt.as_str() {
        "tsv" => io::write_table(ms, '\t', condense, false)?,
        "csv" => io::write_table(ms, ',', condense, false)?,
        "json" => io::to_json(ms, condense)?,
        "owl" | "rdf" | "ttl" | "turtle" | "nt" | "xml" => {
            if matches!(fmt.as_str(), "nt" | "xml") {
                eprintln!("sssom: serialisation '{fmt}' not supported, using turtle instead.");
            }
            let mut ms = ms.clone();
            if condense {
                ms.condense();
            }
            super::turtle::to_turtle(&ms, fmt == "owl")?
        }
        "ontoportal_json" => to_ontoportal_json(ms)?,
        "fhir_json" => to_fhir_json(ms)?,
        other => bail!("Unknown output format: {other}"),
    };
    w.write_all(text.as_bytes())?;
    if !text.ends_with('\n') {
        w.write_all(b"\n")?;
    }
    Ok(())
}

/// Write a set as every command that makes one writes it: a table with its header, what
/// all its mappings have in common said once there. A set that states no identifier or no
/// licence is given the ones that stand for that.
fn write_set(mut ms: MappingSet, output: Option<&str>) -> Result<()> {
    state_required_slots(&mut ms);
    let mut w = writer(output)?;
    w.write_all(as_a_table(&ms)?.as_bytes())?;
    Ok(())
}

/// Whether a command says of each mapping what its set says of them all as it reads the set,
/// and lifts what every mapping says into the set's header as it writes one.
fn lifts_shared_slots() -> bool {
    !Behaviour::SharedSlotsStayWhereTheyAre.is_reproduced()
}

/// The text of a set as a command that makes one writes it.
fn as_a_table(ms: &MappingSet) -> Result<String> {
    io::write_table(ms, '\t', lifts_shared_slots(), false)
}

/// Give a set the slots every set has to state, where it does not state them itself.
fn state_required_slots(ms: &mut MappingSet) {
    for (slot, value) in [
        ("mapping_set_id", format!("{}mappings/owlmake", super::SSSOM_URI_PREFIX)),
        ("license", super::DEFAULT_LICENSE.to_string()),
    ] {
        ms.metadata.entry(slot.into()).or_insert(serde_yaml::Value::String(value));
    }
}

fn require_input(p: &Parsed, cmd: &str) -> Result<PathBuf> {
    p.pos
        .first()
        .map(PathBuf::from)
        .with_context(|| format!("sssom {cmd}: missing INPUT argument"))
}

// ───────────────────────────────── commands ─────────────────────────────────

fn cmd_convert(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[output_opt(), Val("output_format", 1, &["-O", "--output-format"])],
        &[
            Flag("propagate", true, &["--propagate"]),
            Flag("propagate", false, &["--no-propagate"]),
            Flag("condense", true, &["--condense"]),
            Flag("condense", false, &["--no-condense"]),
            Flag("canonical", true, &["--canonical"]),
        ],
        false,
    )?;
    let input = require_input(&p, "convert")?;
    let mut ms = read_set(&input, None, None, p.flag("propagate", true))?;
    state_required_slots(&mut ms);
    // `--canonical` rewrites the set into canonical SSSOM/TSV form before writing.
    if p.flag("canonical", false) {
        ms.canonicalize();
    }
    write_output(&ms, p.val("output"), p.val("output_format"), p.flag("condense", true))?;
    Ok(0)
}

fn cmd_parse(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[
            Val("input_format", 1, &["-I", "--input-format"]),
            Val("metadata", 1, &["-m", "--metadata"]),
            output_opt(),
            Val("mapping_predicate_filter", 1, &["-F", "--mapping-predicate-filter"]),
            Val("prefix_map_mode", 1, &["-C", "--prefix-map-mode"]),
        ],
        &[
            Flag("propagate", true, &["--propagate"]),
            Flag("propagate", false, &["--no-propagate"]),
            Flag("condense", true, &["--condense"]),
            Flag("condense", false, &["--no-condense"]),
            Flag("clean_prefixes", true, &["-p", "--clean-prefixes"]),
            Flag("clean_prefixes", false, &["--no-clean-prefixes"]),
            Flag("strict_clean_prefixes", true, &["--strict-clean-prefixes"]),
            Flag("strict_clean_prefixes", false, &["--no-strict-clean-prefixes"]),
            Flag("embedded_mode", true, &["-E", "--embedded-mode"]),
            Flag("embedded_mode", false, &["--non-embedded-mode"]),
        ],
        false,
    )?;
    let input = require_input(&p, "parse")?;
    // owlmake builds the effective prefix map by merging the file's curie_map with
    // the built-in prefixes — the `merged` mode. Other modes aren't supported —
    // warn rather than silently ignore the flag.
    if let Some(mode) = p.val("prefix_map_mode") {
        if mode != "merged" {
            eprintln!("sssom parse: --prefix-map-mode '{mode}' is not supported; using 'merged'");
        }
    }
    if !p.flag("embedded_mode", true) {
        eprintln!("sssom parse: --non-embedded-mode is not supported; writing an embedded TSV");
    }
    let metadata = p.val("metadata").map(PathBuf::from);
    let (format, propagate) = (p.val("input_format"), p.flag("propagate", true));
    let preds = p.multi("mapping_predicate_filter");
    let mut ms = read_set_for(&input, format, metadata.as_deref(), propagate, &preds)?;

    // Predicate filter (repeatable): a graph is read by it, a table keeps the rows it lists.
    if !preds.is_empty() && io::format_of(&input, format) != "obographs-json" {
        ms.mappings.retain(|m| m.get("predicate_id").map(|v| preds.contains(v)).unwrap_or(false));
        Table::read(&ms).into_set(&mut ms);
    }
    state_required_slots(&mut ms);
    if p.flag("clean_prefixes", true) {
        clean_prefixes(&mut ms, p.flag("strict_clean_prefixes", true))?;
    }
    // -E/--non-embedded-mode is honoured only for tsv; we always embed (the
    // common case); a follow-up could split the .yaml sidecar.
    write_output(&ms, p.val("output"), None, p.flag("condense", true))?;
    Ok(0)
}

/// Read the mapping set at `path` as every command that works on one takes it: it
/// declares the prefixes built into SSSOM, whose namespaces a `curie_map` does not
/// change; where `propagate` says so, what the set says of all its mappings is said of
/// each; a mapping that gives no justification has the one that says so; and the columns
/// and the rows are in order (see [`Table::read`]). A command that writes the set writes
/// all of that.
fn read_set(path: &Path, format: Option<&str>, metadata: Option<&Path>, propagate: bool) -> Result<MappingSet> {
    read_set_for(path, format, metadata, propagate, &[])
}

/// [`read_set`], where the mappings of an OBO Graphs document are those of `predicates`.
fn read_set_for(
    path: &Path,
    format: Option<&str>,
    metadata: Option<&Path>,
    propagate: bool,
    predicates: &[String],
) -> Result<MappingSet> {
    let mut ms = io::read_path_without_null_markers(path, format, metadata, predicates)?;
    for (prefix, namespace) in SSSOM_BUILT_IN {
        ms.curie_map.insert(prefix.to_string(), namespace.to_string());
    }
    // A slot that has a list holds one where the text of it is given.
    for (slot, value) in &mut ms.metadata {
        if let serde_yaml::Value::String(text) = value {
            if is_multivalued(slot) {
                let items = text.split('|').map(|item| serde_yaml::Value::String(item.trim().to_string()));
                *value = serde_yaml::Value::Sequence(items.collect());
            }
        }
    }
    if Behaviour::SetSchemaOf1_6.is_reproduced() {
        ms.metadata.retain(|slot, _| has_slot(slot, Of::Set));
        ms.columns.retain(|slot| has_slot(slot, Of::Mapping));
        for mapping in &mut ms.mappings {
            mapping.retain(|slot, _| has_slot(slot, Of::Mapping));
        }
    }
    if propagate && lifts_shared_slots() {
        ms.propagate();
    }
    for mapping in &mut ms.mappings {
        mapping
            .entry("mapping_justification".into())
            .or_insert_with(|| super::MAPPING_JUSTIFICATION_UNSPECIFIED.to_string());
    }
    Table::read(&ms).into_set(&mut ms);
    Ok(ms)
}

/// The table of a set read with [`read_set`].
fn table_of(ms: &MappingSet) -> Table {
    Table::of(&ms.columns, &ms.mappings)
}

/// Drop `curie_map` entries whose prefix is unused, but for the built-in ones, which
/// a set declares whether a CURIE uses them or not; in strict mode, error when a
/// CURIE uses a prefix that is neither declared nor built-in.
fn clean_prefixes(ms: &mut MappingSet, strict: bool) -> Result<()> {
    let mut used = ms.prefixes_used();
    if strict {
        for p in &used {
            if !ms.curie_map.contains_key(p) && io::builtin_namespace(p).is_none() {
                bail!("undeclared prefix in CURIE: {p}");
            }
        }
    }
    used.extend(SSSOM_BUILT_IN.iter().map(|(prefix, _)| prefix.to_string()));
    ms.curie_map.retain(|p, _| used.contains(p));
    Ok(())
}

fn cmd_validate(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[Val("validation_types", 1, &["-V", "--validation-types"])],
        &[
            Flag("propagate", true, &["--propagate"]),
            Flag("propagate", false, &["--no-propagate"]),
        ],
        false,
    )?;
    let input = require_input(&p, "validate")?;
    let mut ms = io::read_path_without_null_markers(&input, None, None, &[])?;
    if p.flag("propagate", true) {
        // What the set states for all its mappings is still stated by the set.
        let stated = ms.metadata.clone();
        ms.propagate();
        ms.metadata = stated;
    }
    // Map the requested validation types to conformance categories. With no
    // `--validation-types`, run the full SSSOM 1.1 conformance check.
    let requested = p.multi("validation_types");
    let mut cats: Vec<&str> = Vec::new();
    let mut want_structure = false;
    if requested.is_empty() {
        cats.extend_from_slice(super::conformance::ALL_CATEGORIES);
        want_structure = true;
    } else {
        for t in &requested {
            match t.as_str() {
                // The LinkML/JSON-schema-style structural check covers required
                // slots, enums, datatypes, cross-field rules, version, extensions
                // and record-id consistency.
                "JsonSchema" => cats.extend_from_slice(&[
                    "required", "enum", "datatype", "crossfield", "version", "extension",
                    "record_id",
                ]),
                "PrefixMapCompleteness" => cats.push("prefix"),
                "StrictCurieFormat" => cats.push("curie"),
                "structure" => want_structure = true,
                "Shacl" | "Sparql" => {
                    eprintln!("sssom validate: '{t}' validation is not implemented; skipping.");
                }
                // Allow naming a conformance category directly.
                c if super::conformance::ALL_CATEGORIES.contains(&c) => cats.push(c),
                other => bail!("unknown validation type: {other}"),
            }
        }
    }
    let mut errors = super::conformance::run(&ms, &cats);
    // Structural checks need the raw text and only apply to the SSSOM/TSV form.
    if want_structure {
        let is_tsv = input
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| matches!(e, "tsv" | "csv" | "sssom"))
            .unwrap_or(true);
        if is_tsv {
            if let Ok(text) = std::fs::read_to_string(&input) {
                errors.extend(super::conformance::structure(&text));
            }
        }
    }
    if errors.is_empty() {
        Ok(0)
    } else {
        for e in &errors {
            eprintln!("{e}");
        }
        Ok(1)
    }
}

fn cmd_sort(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[output_opt(), Val("by_columns", 1, &["-k", "--by-columns"]), Val("by_rows", 1, &["-r", "--by-rows"])],
        &[],
        false,
    )?;
    let input = require_input(&p, "sort")?;
    // A set is in order, its columns and its rows, once it is read, so neither option
    // leaves one as the file has it.
    for option in ["by_columns", "by_rows"] {
        p.truth(option, true)?;
    }
    write_set(read_set(&input, None, None, true)?, p.val("output"))?;
    Ok(0)
}

/// `sssom dosql -Q "<SQL>" <FILE>…` — see [`super::dosql`].
fn cmd_dosql(rest: &[String]) -> Result<i32> {
    let p = parse(rest, &[Val("query", 1, &["-Q", "--query"]), output_opt()], &[], false)?;
    let Some(query) = p.val("query") else {
        bail!("`sssom dosql` needs a query (-Q/--query)");
    };
    // `run_sql_query` binds each input to `df{n}` AND to its stemmed filename,
    // and the loop leaves the LAST one visible as the bare name `df` — which is
    // the binding MONDO's query uses.
    let inputs = p.pos.clone();
    if inputs.is_empty() {
        bail!("`sssom dosql` needs at least one input file");
    }
    let mut tables: Vec<(String, MappingSet)> = Vec::new();
    for (i, path) in inputs.iter().enumerate() {
        let path = PathBuf::from(path);
        let ms = read_set(&path, None, None, true)?;
        tables.push((format!("df{}", i + 1), ms.clone()));
        tables.push((super::dosql::stem_binding(&path), ms.clone()));
        if i + 1 == inputs.len() {
            tables.push(("df".to_string(), ms));
        }
    }
    write_set(super::dosql::run(&query, &tables)?, p.val("output"))?;
    Ok(0)
}

/// `sssom filter`: the mappings whose value in each named slot matches one of the
/// patterns given for it.
fn cmd_filter(rest: &[String]) -> Result<i32> {
    // `dynamic` accepts one `--<slot>` per mapping slot (repeatable).
    let p = parse(rest, &[output_opt()], &[], true)?;
    let input = require_input(&p, "filter")?;
    let mut ms = read_set(&input, None, None, true)?;
    let slots: Vec<(&String, &Vec<String>)> = p.vals.iter().filter(|(slot, _)| *slot != "output").collect();
    for (slot, _) in &slots {
        if !SLOT_ORDER.contains(&slot.as_str()) {
            bail!("no such option: --{slot}");
        }
        if !ms.columns.contains(slot) {
            bail!("sssom filter: {} has no column `{slot}`", input.display());
        }
    }
    let mut table = table_of(&ms);
    table.rows.retain(|row| {
        slots.iter().all(|(slot, patterns)| row.get(*slot).is_some_and(|value| patterns.iter().any(|p| is_like(value, p))))
    });
    table.into_set(&mut ms);
    write_set(ms, p.val("output"))?;
    Ok(0)
}

/// Whether `value` matches `pattern` as SQL's `LIKE` has it: `%` stands for any text, `_`
/// for one character, and the case of a letter of ASCII does not count.
fn is_like(value: &str, pattern: &str) -> bool {
    fn matches(value: &[char], pattern: &[char]) -> bool {
        match pattern.split_first() {
            None => value.is_empty(),
            Some(('%', rest)) => (0..=value.len()).any(|i| matches(&value[i..], rest)),
            Some((c, rest)) => value
                .split_first()
                .is_some_and(|(v, others)| (*c == '_' || v.eq_ignore_ascii_case(c)) && matches(others, rest)),
        }
    }
    matches(&value.chars().collect::<Vec<_>>(), &pattern.chars().collect::<Vec<_>>())
}

fn cmd_annotate(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[output_opt(), Val("replace_multivalued", 1, &["--replace-multivalued"])],
        &[],
        true,
    )?;
    let input = require_input(&p, "annotate")?;
    let replace = p.truth("replace_multivalued", false)?;
    let mut ms = read_set(&input, None, None, true)?;
    for (slot, values) in p.vals.iter().filter(|(k, _)| !["output", "replace_multivalued"].contains(&k.as_str())) {
        if !MAPPING_SET_SLOTS.contains(&slot.as_str()) {
            bail!("no such option: --{slot}");
        }
        let value = if is_multivalued(slot) {
            let mut list = match ms.metadata.get(slot).filter(|_| !replace) {
                Some(stated) => super::flatten_value(stated),
                None => Vec::new(),
            };
            for value in values {
                if !list.contains(value) {
                    list.push(value.clone());
                }
            }
            serde_yaml::Value::Sequence(list.into_iter().map(serde_yaml::Value::String).collect())
        } else {
            serde_yaml::Value::String(values.first().cloned().unwrap_or_default())
        };
        ms.dates.remove(slot);
        ms.metadata.insert(slot.clone(), value);
    }
    write_set(ms, p.val("output"))?;
    Ok(0)
}

/// `sssom remove`: the set without the mappings another set has too. What is left is
/// written in the order of its terms and predicates, and declares the prefixes it uses.
fn cmd_remove(rest: &[String]) -> Result<i32> {
    let p = parse(rest, &[output_opt(), Val("remove_map", 1, &["--remove-map"])], &[], false)?;
    let input = require_input(&p, "remove")?;
    let mut ms = read_set(&input, None, None, true)?;
    let rm_path = p.val("remove_map").context("sssom remove: --remove-map is required")?;
    let rm = read_set(Path::new(rm_path), None, None, true)?;
    let keys: std::collections::BTreeSet<Vec<String>> = rm.mappings.iter().map(key_tuple).collect();
    let mut table = table_of(&ms);
    table.rows.retain(|m| !keys.contains(&key_tuple(m)));
    table.sort_by_columns(KEY_FEATURES, false);
    table.into_set(&mut ms);
    clean_prefixes(&mut ms, true)?;
    write_set(ms, p.val("output"))?;
    Ok(0)
}

/// The identity tuple (subject/predicate/object/predicate_modifier) used to match
/// records across sets for `remove`, `dedupe`, and merge de-duplication.
fn key_tuple(m: &super::Mapping) -> Vec<String> {
    KEY_FEATURES.iter().map(|k| m.get(*k).cloned().unwrap_or_default()).collect()
}

fn cmd_dedupe(rest: &[String]) -> Result<i32> {
    let p = parse(rest, &[output_opt()], &[], false)?;
    let input = require_input(&p, "dedupe")?;
    let mut ms = read_set(&input, None, None, true)?;
    table_of(&ms).without_redundant_rows().into_set(&mut ms);
    write_set(ms, p.val("output"))?;
    Ok(0)
}

/// `sssom diff`: the mappings of two sets in one, each with a `comment` that says whether
/// the other set relates the same subject to the same object too, under any predicate.
/// First the pairs the first set alone has, then the ones of the second, then the ones of
/// both; the pairs of a set in the order it has them.
fn cmd_diff(rest: &[String]) -> Result<i32> {
    let p = parse(rest, &[output_opt()], &[], false)?;
    let [first, second] = p.pos.as_slice() else { bail!("sssom diff: requires two INPUT arguments") };
    let (a, b) = (read_set(Path::new(first), None, None, true)?, read_set(Path::new(second), None, None, true)?);
    type Pair = (String, String);
    // The rows of each pair of terms a set relates, and the place of the pair in it.
    let by_pair = |ms: &MappingSet| {
        let mut table = table_of(ms);
        if !table.columns.iter().any(|c| c == "comment") {
            table.columns.push("comment".to_string());
        }
        let mut pairs: BTreeMap<Pair, (usize, Vec<super::Mapping>)> = BTreeMap::new();
        for (place, row) in std::mem::take(&mut table.rows).into_iter().enumerate() {
            let side = |slot: &str| row.get(slot).cloned().unwrap_or_default();
            pairs.entry((side("subject_id"), side("object_id"))).or_insert((place, Vec::new())).1.push(row);
        }
        (table.columns, pairs)
    };
    let ((columns_a, in_a), (columns_b, in_b)) = (by_pair(&a), by_pair(&b));
    let part = |columns: &[String], mut pairs: Vec<&(usize, Vec<super::Mapping>)>, comment: &str| {
        pairs.sort_by_key(|(place, _)| *place);
        let mut rows: Vec<super::Mapping> = pairs.into_iter().flat_map(|(_, rows)| rows.clone()).collect();
        for row in &mut rows {
            row.insert("comment".to_string(), comment.to_string());
        }
        Table { columns: columns.to_vec(), rows }
    };
    let only = |of: &BTreeMap<Pair, (usize, Vec<super::Mapping>)>, not_in: &BTreeMap<Pair, (usize, Vec<super::Mapping>)>| {
        of.iter().filter(|(pair, _)| !not_in.contains_key(*pair)).map(|(_, rows)| rows.clone()).collect::<Vec<_>>()
    };
    let mut tables = vec![
        part(&columns_a, only(&in_a, &in_b).iter().collect(), "UNIQUE_1"),
        part(&columns_b, only(&in_b, &in_a).iter().collect(), "UNIQUE_2"),
    ];
    let mut common: Vec<(&Pair, usize)> =
        in_a.iter().filter(|(pair, _)| in_b.contains_key(*pair)).map(|(pair, (place, _))| (pair, *place)).collect();
    common.sort_by_key(|(_, place)| *place);
    for (pair, _) in common {
        tables.push(part(&columns_a, vec![&in_a[pair]], "COMMON_TO_BOTH"));
        tables.push(part(&columns_b, vec![&in_b[pair]], "COMMON_TO_BOTH"));
    }
    tables.retain(|table| !table.rows.is_empty());
    let mut out = MappingSet::new();
    declare_prefixes_of(&mut out, [&a, &b]);
    out.metadata.insert(
        "comment".into(),
        serde_yaml::Value::String(format!(
            "Diff between {first} and {second}. See comment column for information."
        )),
    );
    Table::together(tables).drop_duplicates(None).into_set(&mut out);
    write_set(out, p.val("output"))?;
    Ok(0)
}

/// Declare in `ms` the prefixes `sets` declare, each as the first set that has it does.
fn declare_prefixes_of<'a>(ms: &mut MappingSet, sets: impl IntoIterator<Item = &'a MappingSet>) {
    for set in sets {
        for (prefix, namespace) in &set.curie_map {
            ms.curie_map.entry(prefix.clone()).or_insert_with(|| namespace.clone());
        }
    }
}

/// `sssom merge`: the mappings of several sets as one new set, which says of each mapping
/// which set it comes from. What a set says of itself — its identifier, its licence, its
/// title — it says of a set that is not this one, and it is not carried over.
fn cmd_merge(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[output_opt(), Val("reconcile", 1, &["-R", "--reconcile"])],
        &[
            Flag("propagate", true, &["--propagate"]),
            Flag("propagate", false, &["--no-propagate"]),
            Flag("condense", true, &["--condense"]),
            Flag("condense", false, &["--no-condense"]),
        ],
        false,
    )?;
    if p.pos.is_empty() {
        bail!("sssom merge: requires at least one INPUT argument");
    }
    let reconcile = p.truth("reconcile", false)?;
    const SOURCE: &str = "mapping_source";
    let mut merged = MappingSet::new();
    let mut tables = Vec::new();
    let mut sources_added = 0;
    for input in &p.pos {
        let mut ms = read_set(Path::new(input), None, None, p.flag("propagate", true))?;
        declare_prefixes_of(&mut merged, [&ms]);
        if !lifts_shared_slots() {
            let mut table = table_of(&ms);
            for (slot, value) in &ms.metadata {
                if has_slot(slot, Of::Mapping) && !table.columns.contains(slot) {
                    table.add_column(slot, Some(&value_to_cell(value)));
                }
            }
            tables.push(table);
            continue;
        }
        ms.propagate();
        let mut table = table_of(&ms);
        if !table.columns.iter().any(|c| c == SOURCE) {
            table.add_column(SOURCE, ms.metadata.get("mapping_set_id").map(value_to_cell).as_deref());
            sources_added += 1;
        }
        tables.push(table);
    }
    // Two sets that hold one mapping would each give it a source of its own, so a source
    // added here does not make two mappings of it.
    let mut table = Table::together(tables).drop_duplicates((sources_added > 1).then_some(SOURCE));
    if reconcile {
        table = table.without_redundant_rows();
    }
    table.into_set(&mut merged);
    state_required_slots(&mut merged);
    write_output(&merged, p.val("output"), None, p.flag("condense", true))?;
    Ok(0)
}

/// The predicate the mapping from the object to the subject has, for each predicate a
/// mapping can be inverted under.
const INVERSE_PREDICATES: &[(&str, &str)] = &[
    ("skos:closeMatch", "skos:closeMatch"),
    ("skos:relatedMatch", "skos:relatedMatch"),
    ("skos:exactMatch", "skos:exactMatch"),
    ("skos:narrowMatch", "skos:broadMatch"),
    ("skos:broadMatch", "skos:narrowMatch"),
    ("semapv:crossSpeciesExactMatch", "semapv:crossSpeciesExactMatch"),
    ("semapv:crossSpeciesNarrowMatch", "semapv:crossSpeciesBroadMatch"),
    ("semapv:crossSpeciesBroadMatch", "semapv:crossSpeciesNarrowMatch"),
    ("semapv:crossSpeciesCloseMatch", "semapv:crossSpeciesCloseMatch"),
    ("owl:equivalentClass", "owl:equivalentClass"),
    ("owl:sameAs", "owl:sameAs"),
];

/// The inverses there are as well under [`Behaviour::InvertsSubclasses`].
const INVERSE_SUBCLASS_PREDICATES: &[(&str, &str)] =
    &[("rdfs:subClassOf", "sssom:superClassOf"), ("sssom:superClassOf", "rdfs:subClassOf")];

/// The predicates a mapping is turned under, each with the one it then has.
pub(super) fn inverse_predicates() -> BTreeMap<String, String> {
    let subclasses = if Behaviour::InvertsSubclasses.is_reproduced() { INVERSE_SUBCLASS_PREDICATES } else { &[] };
    INVERSE_PREDICATES.iter().chain(subclasses).map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// `sssom invert` — see [`Table::inverted`].
fn cmd_invert(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[
            output_opt(),
            Val("subject_prefix", 1, &["-P", "--subject-prefix"]),
            Val("inverse_map", 1, &["--inverse-map"]),
        ],
        &[
            Flag("merge_inverted", true, &["--merge-inverted"]),
            Flag("merge_inverted", false, &["--no-merge-inverted"]),
            Flag("update_justification", true, &["--update-justification"]),
            Flag("update_justification", false, &["--no-update-justification"]),
        ],
        false,
    )?;
    let input = require_input(&p, "invert")?;
    let mut ms = read_set(&input, None, None, true)?;
    // The predicates of an `--inverse-map` are the only ones there are.
    let inverse: BTreeMap<String, String> = match p.val("inverse_map") {
        None => inverse_predicates(),
        Some(path) => {
            #[derive(serde::Deserialize)]
            struct InverseMap {
                inverse_predicate_map: BTreeMap<String, String>,
            }
            let text = std::fs::read_to_string(path).with_context(|| format!("reading --inverse-map {path}"))?;
            serde_yaml::from_str::<InverseMap>(&text)
                .with_context(|| format!("parsing --inverse-map {path}"))?
                .inverse_predicate_map
        }
    };
    table_of(&ms)
        .inverted(
            p.val("subject_prefix"),
            &inverse,
            p.flag("update_justification", true),
            p.flag("merge_inverted", true),
        )
        .into_set(&mut ms);
    write_set(ms, p.val("output"))?;
    Ok(0)
}

fn cmd_reconcile_prefixes(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[output_opt(), Val("reconcile_prefix_file", 1, &["-p", "--reconcile-prefix-file"])],
        &[],
        false,
    )?;
    let input = require_input(&p, "reconcile-prefixes")?;
    let mut ms = read_set(&input, None, None, true)?;
    let file = p
        .val("reconcile_prefix_file")
        .context("sssom reconcile-prefixes: --reconcile-prefix-file is required")?;
    let text = std::fs::read_to_string(file).with_context(|| format!("reading {file}"))?;
    let stated = super::io::yaml_value(&text, Behaviour::KeyStatedTwiceIsLostInParse).with_context(|| format!("parsing {file}"))?;
    let pairs = |key: &str| -> Result<BTreeMap<String, String>> {
        let pairs = stated.get(key).with_context(|| format!("{file} has no `{key}`"))?;
        serde_yaml::from_value(pairs.clone()).with_context(|| format!("reading `{key}` of {file}"))
    };
    // A prefix is renamed unless another one that keeps its name has the new one.
    let mut names = pairs("prefix_synonyms")?;
    names.retain(|old, _| ms.curie_map.contains_key(old));
    while let Some(taken) =
        names.iter().find(|(old, new)| new != old && ms.curie_map.contains_key(*new) && !names.contains_key(*new)).map(|(old, _)| old.clone())
    {
        names.remove(&taken);
    }
    let renamed = |prefix: &str| names.get(prefix).cloned().unwrap_or_else(|| prefix.to_string());
    let curie = |text: &str| match text.split_once(':') {
        Some((prefix, local)) => format!("{}:{local}", renamed(prefix)),
        None => text.to_string(),
    };
    for mapping in &mut ms.mappings {
        for (_, cell) in mapping.iter_mut().filter(|(slot, _)| super::is_entity_reference(slot)) {
            *cell = cell.split('|').map(curie).collect::<Vec<_>>().join("|");
        }
    }
    for (_, value) in ms.metadata.iter_mut().filter(|(slot, _)| super::is_entity_reference(slot)) {
        match value {
            serde_yaml::Value::String(text) => *text = curie(text),
            serde_yaml::Value::Sequence(items) => {
                for item in items {
                    if let serde_yaml::Value::String(text) = item {
                        *text = curie(text);
                    }
                }
            }
            _ => {}
        }
    }
    // Then a prefix, by its old name or the new one, has another namespace, unless that is one
    // of another prefix.
    let namespaces = pairs("prefix_expansion_reconciliation")?;
    let taken: std::collections::BTreeSet<String> = ms.curie_map.values().cloned().collect();
    ms.curie_map = std::mem::take(&mut ms.curie_map)
        .into_iter()
        .map(|(old, namespace)| {
            let new = renamed(&old);
            let other = namespaces.get(&new).or_else(|| namespaces.get(&old)).filter(|other| !taken.contains(*other));
            (new, other.cloned().unwrap_or(namespace))
        })
        .collect();
    write_set(ms, p.val("output"))?;
    Ok(0)
}

/// The set, the slots and the table of `crosstab` and `correlations`.
fn counts(p: &Parsed, command: &str) -> Result<(Counts, String)> {
    let ms = read_set(&require_input(p, command)?, None, None, true)?;
    let fields = p.multi("fields");
    let (by_row, by_column) = match &fields[..] {
        [by_row, by_column] => (by_row.as_str(), by_column.as_str()),
        _ => ("subject_category", "object_category"),
    };
    let transpose = match p.val("transpose").map(str::to_lowercase).as_deref() {
        None | Some("0" | "false" | "f" | "no" | "n" | "off") => false,
        Some("1" | "true" | "t" | "yes" | "y" | "on") => true,
        Some(other) => bail!("sssom {command}: '{other}' is not a boolean, for --transpose"),
    };
    let (by_row, by_column) = if transpose { (by_column, by_row) } else { (by_row, by_column) };
    Ok((Counts::of(&ms.mappings, by_row, by_column)?, by_row.to_string()))
}

fn counts_options() -> [Val; 3] {
    [output_opt(), Val("fields", 2, &["-f", "--fields"]), Val("transpose", 1, &["-t", "--transpose"])]
}

fn cmd_crosstab(rest: &[String]) -> Result<i32> {
    let p = parse(rest, &counts_options(), &[], false)?;
    let (counts, name) = counts(&p, "crosstab")?;
    write!(writer(p.val("output"))?, "{}", counts.table(&name, |row, column| counts.count(row, column).to_string()))?;
    Ok(0)
}

/// `correlations` — how many mappings there would be with each pair of values if the one slot
/// said nothing of the other: as a table, and then on standard output pair by pair, the least
/// first.
fn cmd_correlations(rest: &[String]) -> Result<i32> {
    let p = parse(rest, &counts_options(), &[], false)?;
    let (counts, name) = counts(&p, "correlations")?;
    if counts.rows.is_empty() {
        bail!("No matched entities in this dataset!");
    }
    let mut w = writer(p.val("output"))?;
    write!(w, "{}", counts.table(&name, |row, column| number_cell(counts.expected(row, column))))?;
    drop(w);
    let mut pairs: Vec<(f64, &str, &str)> = Vec::new();
    for row in &counts.rows {
        pairs.extend(counts.columns.iter().map(|column| (counts.expected(row, column), row.as_str(), column.as_str())));
    }
    pairs.sort_by(|(a, ..), (b, ..)| a.total_cmp(b));
    for (expected, row, column) in pairs {
        println!("{}\t{row}\t{column}", number_cell(expected));
    }
    Ok(0)
}

fn cmd_ptable(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[
            output_opt(),
            Val("inverse_factor", 1, &["-W", "--inverse-factor"]),
            Val("default_confidence", 1, &["--default-confidence"]),
        ],
        &[],
        false,
    )?;
    let number = |name: &str| -> Result<Option<f64>> {
        p.val(name).map(|text| text.parse().with_context(|| format!("sssom ptable: '{text}' is no number"))).transpose()
    };
    let default = number("default_confidence")?;
    if default.is_some_and(|confidence| !(0.0..=1.0).contains(&confidence)) {
        bail!("sssom ptable: --default-confidence is from 0 to 1");
    }
    let ms = read_set(&require_input(&p, "ptable")?, None, None, true)?;
    let rows = cliques::probabilities(&ms.mappings, number("inverse_factor")?.unwrap_or(0.5), default)?;
    write!(writer(p.val("output"))?, "{rows}")?;
    Ok(0)
}

fn cmd_split(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[Val("output_directory", 1, &["-d", "--output-directory"]), Val("method", 1, &["--method"])],
        &[],
        false,
    )?;
    let input = require_input(&p, "split")?;
    let ms = read_set(&input, None, None, true)?;
    let dir = p.val("output_directory").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

    // Group by subject_prefix + predicate local-id + object_prefix, all
    // lowercased and joined with `_`, written out as `<key>.sssom.tsv`.
    let mut groups: BTreeMap<String, MappingSet> = BTreeMap::new();
    for m in &ms.mappings {
        let (Some(s), Some(pr), Some(o)) =
            (m.get("subject_id"), m.get("predicate_id"), m.get("object_id"))
        else {
            continue;
        };
        let sp = s.split_once(':').map(|(p, _)| p).unwrap_or("");
        let op = o.split_once(':').map(|(p, _)| p).unwrap_or("");
        let pl = pr.split_once(':').map(|(_, l)| l).unwrap_or(pr);
        let key = format!("{}_{}_{}", sp.to_lowercase(), pl.to_lowercase(), op.to_lowercase());
        let entry = groups.entry(key).or_insert_with(|| {
            let mut sub = MappingSet::new();
            sub.metadata = ms.metadata.clone();
            sub.curie_map = ms.curie_map.clone();
            sub
        });
        entry.mappings.push(m.clone());
    }
    for (name, mut sub) in groups {
        Table::read(&sub).into_set(&mut sub);
        state_required_slots(&mut sub);
        clean_prefixes(&mut sub, false)?;
        let path = dir.join(format!("{name}.sssom.tsv"));
        std::fs::write(&path, as_a_table(&sub)?)
            .with_context(|| format!("writing {}", path.display()))?;
        eprintln!("sssom split: wrote {}", path.display());
    }
    Ok(0)
}

fn cmd_partition(rest: &[String]) -> Result<i32> {
    let p = parse(rest, &[Val("output_directory", 1, &["-d", "--output-directory"])], &[], false)?;
    if p.pos.is_empty() {
        bail!("sssom partition: requires at least one INPUT argument");
    }
    let dir = p.val("output_directory").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&dir)?;
    let mut all = MappingSet::new();
    for input in &p.pos {
        let ms = read_set(Path::new(input), None, None, true)?;
        for (prefix, namespace) in ms.curie_map {
            all.curie_map.entry(prefix).or_insert(namespace);
        }
        if let Some(license) = ms.metadata.get("license") {
            all.metadata.entry("license".to_string()).or_insert_with(|| license.clone());
        }
        all.mappings.extend(ms.mappings);
    }
    for (i, clique) in cliques::cliques(&all.mappings)?.iter().enumerate() {
        let mut part = MappingSet { metadata: all.metadata.clone(), curie_map: all.curie_map.clone(), ..MappingSet::new() };
        part.mappings = clique.iter().map(|&i| all.mappings[i].clone()).collect();
        Table::read(&part).into_set(&mut part);
        state_required_slots(&mut part);
        let path = dir.join(format!("clique_{}.sssom.tsv", i + 1));
        std::fs::write(&path, as_a_table(&part)?).with_context(|| format!("writing {}", path.display()))?;
        eprintln!("sssom partition: wrote {}", path.display());
    }
    Ok(0)
}

fn cmd_cliquesummary(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[output_opt(), Val("metadata", 1, &["-m", "--metadata"]), Val("statsfile", 1, &["-s", "--statsfile"])],
        &[],
        false,
    )?;
    let input = require_input(&p, "cliquesummary")?;
    let ms = read_set(&input, None, p.val("metadata").map(Path::new), true)?;
    let summary = cliques::Summary::of(&ms.mappings)?;
    write!(writer(p.val("output"))?, "{}", summary.text())?;
    if let Some(file) = p.val("statsfile") {
        std::fs::write(file, summary.statistics()).with_context(|| format!("writing {file}"))?;
    }
    Ok(0)
}

/// `rewire` — rewrite an ontology, collapsing entities linked by
/// `owl:equivalentClass`/`owl:equivalentProperty` mappings onto a single IRI:
/// subject→object by default, with `--precedence <prefix>` (repeatable) breaking
/// ambiguous targets. Reuses owlmake's ontology I/O and bulk IRI-rename core.
fn cmd_rewire(rest: &[String]) -> Result<i32> {
    let p = parse(
        rest,
        &[
            output_opt(),
            Val("mapping_file", 1, &["-m", "--mapping-file"]),
            Val("input_format", 1, &["-I", "--input-format"]),
            Val("output_format", 1, &["-O", "--output-format"]),
            Val("precedence", 1, &["--precedence"]),
        ],
        &[],
        false,
    )?;
    let input = require_input(&p, "rewire")?;
    let map_file = p.val("mapping_file").context("sssom rewire: --mapping-file is required")?;
    let ms = read_set(Path::new(map_file), None, None, true)?;
    let precedence = p.multi("precedence");
    let in_fmt = p.val("input_format").unwrap_or("turtle");
    let out_fmt = p.val("output_format").unwrap_or("turtle");

    // Build the subject→object rewire map over equivalence mappings, resolving a
    // source with two candidate targets via `--precedence`.
    let mut rewire: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for m in &ms.mappings {
        let Some(pred) = m.get("predicate_id") else { continue };
        if pred != "owl:equivalentClass" && pred != "owl:equivalentProperty" {
            continue;
        }
        let (Some(src), Some(tgt)) = (m.get("subject_id"), m.get("object_id")) else { continue };
        let (src, tgt) = (src.clone(), tgt.clone());
        match rewire.get(&src) {
            Some(curr) => {
                if precedence.is_empty() {
                    bail!("Ambiguous rewire: {src} -> {tgt} vs {curr}");
                }
                let pfx = |c: &str| c.split_once(':').map(|(p, _)| p.to_string()).unwrap_or_default();
                let tgt_idx = precedence.iter().position(|p| *p == pfx(&tgt));
                let curr_idx = precedence.iter().position(|p| *p == pfx(curr));
                if let Some(ti) = tgt_idx {
                    if curr_idx.map(|ci| ti < ci).unwrap_or(true) {
                        rewire.insert(src, tgt);
                    }
                }
            }
            None => {
                rewire.insert(src, tgt);
            }
        }
    }

    // Expand CURIEs to full IRIs and rewrite the ontology.
    let expanded: std::collections::HashMap<String, String> =
        rewire.iter().map(|(k, v)| (ms.expand(k), ms.expand(v))).collect();
    let model = crate::io::load_with(&input, Some(in_fmt))?;
    let renamed = crate::cmd::rename::rename_model(model, &expanded)?;
    let fmt = crate::io::Format::from_name(out_fmt)?;
    let mut buf = Vec::new();
    crate::io::write_to_ref(&renamed, &mut buf, fmt)?;
    let mut w = writer(p.val("output"))?;
    w.write_all(&buf)?;
    eprintln!("sssom rewire: rewired {} entit(ies)", expanded.len());
    Ok(0)
}

// ─────────────────────────── extra JSON serializers ─────────────────────────

fn to_ontoportal_json(ms: &MappingSet) -> Result<String> {
    let mut list: Vec<serde_json::Value> = Vec::new();
    for m in &ms.mappings {
        let mut obj = serde_json::Map::new();
        let subj = m.get("subject_id").map(|s| ms.expand(s)).unwrap_or_default();
        let obj_id = m.get("object_id").map(|s| ms.expand(s)).unwrap_or_default();
        obj.insert(
            "classes".into(),
            serde_json::Value::Array(vec![
                serde_json::Value::String(subj),
                serde_json::Value::String(obj_id),
            ]),
        );
        let mut put = |k: &str, v: String| {
            if !v.is_empty() {
                obj.insert(k.into(), serde_json::Value::String(v));
            }
        };
        put("subject_source_id", m.get("subject_source").cloned().unwrap_or_default());
        put("object_source_id", m.get("object_source").cloned().unwrap_or_default());
        put(
            "source_name",
            ms.metadata.get("mapping_set_id").map(super::value_to_cell).unwrap_or_default(),
        );
        if let Some(just) = m.get("mapping_justification") {
            put("source", ms.expand(just));
        }
        put("comment", m.get("comment").cloned().unwrap_or_default());
        if let Some(pred) = m.get("predicate_id") {
            obj.insert(
                "relation".into(),
                serde_json::Value::Array(vec![serde_json::Value::String(ms.expand(pred))]),
            );
        }
        list.push(serde_json::Value::Object(obj));
    }
    Ok(serde_json::to_string_pretty(&serde_json::Value::Array(list))?)
}

fn to_fhir_json(ms: &MappingSet) -> Result<String> {
    // Minimal FHIR ConceptMap rendering of the mapping set.
    let mut elements: Vec<serde_json::Value> = Vec::new();
    for m in &ms.mappings {
        let subj = m.get("subject_id").cloned().unwrap_or_default();
        let obj = m.get("object_id").cloned().unwrap_or_default();
        let equivalence = match m.get("predicate_id").map(String::as_str) {
            Some("skos:exactMatch") | Some("owl:equivalentClass") => "equivalent",
            Some("skos:broadMatch") => "wider",
            Some("skos:narrowMatch") => "narrower",
            Some("rdfs:subClassOf") => "subsumes",
            _ => "relatedto",
        };
        elements.push(serde_json::json!({
            "code": subj,
            "target": [{"code": obj, "equivalence": equivalence}],
        }));
    }
    let cm = serde_json::json!({
        "resourceType": "ConceptMap",
        "url": ms.metadata.get("mapping_set_id").map(super::value_to_cell).unwrap_or_default(),
        "group": [{"element": elements}],
    });
    Ok(serde_json::to_string_pretty(&cm)?)
}

// ──────────────────────────────── help text ─────────────────────────────────

fn print_main_help() {
    println!(
        "owlmake sssom — SSSOM mapping-set toolkit\n\
         a native Rust reimplementation of the `sssom` CLI (not the original Python tool)\n\n\
         Usage: owlmake sssom <command> [options]\n\n\
         Options:\n  -v, --verbose\n  -q, --quiet\n  --version\n  --help\n\n\
         Commands:\n  {}",
        [COMMANDS, OTHERS].concat().join("\n  ")
    );
}

