//! `report` — run the QC profile over an ontology and emit a violations report.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use clap::Args as ClapArgs;

use crate::build::console_line;
use crate::report::{self, ReportRule, Severity};

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// Report output file. Defaults to stdout. Format follows --format.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Custom reporting profile file: lines of `LEVEL<TAB>rule`, where the rule is
    /// either one of the built-in rule names or `file:<path>` naming a custom
    /// SPARQL query to run as an extra rule. The file REPLACES the default profile
    /// — a rule it omits does not run.
    #[arg(short = 'p', long = "profile", value_name = "FILE")]
    pub profile: Option<PathBuf>,
    /// Output format: tsv (default), csv, html, json or yaml. Defaults to the
    /// --output extension when given.
    #[arg(short = 'f', long = "format")]
    pub format: Option<String>,
    /// Fail if any violation at or above this level is present: ERROR
    /// (default), WARN, INFO, or none.
    #[arg(short = 'F', long = "fail-on", default_value = "ERROR")]
    pub fail_on: String,
    /// Report labels instead of CURIEs for entities (`true` or `yes` in any
    /// case).
    #[arg(short = 'l', long = "labels", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub labels: Option<bool>,
    /// Print this many violations to the terminal (long-only: the `-P` short is
    /// taken by the global `--prefixes`).
    #[arg(long = "print", default_value_t = 0)]
    pub print: usize,
    /// Base namespace for filtering. REPEATABLE — OBA passes two (`…/OBA_` and
    /// `…/oba`), and a violation is kept if its subject is under ANY of them.
    #[arg(long = "base-iri")]
    pub base_iri: Vec<String>,
    /// Limit the number of violations reported PER RULE.
    #[arg(short = 'L', long = "limit")]
    pub limit: Option<usize>,
    /// Load RDF onto disk via TDB. Accepted for compatibility; owlmake
    /// always evaluates the report in memory.
    #[arg(short = 't', long = "tdb", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::BoolParser)]
    pub tdb: Option<bool>,
    /// The folder `--keep-tdb-mappings` leaves a dataset in (`.tdb` without it).
    #[arg(short = 'd', long = "tdb-directory")]
    pub tdb_directory: Option<PathBuf>,
    /// With `--tdb`, leave the ontology in a folder for a later `query --tdb-directory`
    /// (`true` or `yes` in any case).
    #[arg(short = 'k', long = "keep-tdb-mappings", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub keep_tdb_mappings: Option<bool>,
    /// Wrap HTML output in a complete document (`true` or `yes` in any case;
    /// default true). Only affects `--format html`.
    #[arg(long = "standalone", num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub standalone: Option<bool>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

/// `--fail-on`: a level, or `none` to disable the gate. Anything else is rejected
/// with `FAIL ON ERROR '%s' is not a valid fail-on level.` — leaving an
/// unrecognised value to silently disable the gate turns a failing QC target
/// green.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FailOn {
    None,
    At(Severity),
}

impl FailOn {
    fn parse(s: &str) -> anyhow::Result<FailOn> {
        if s.trim().eq_ignore_ascii_case("none") {
            return Ok(FailOn::None);
        }
        match Severity::parse(s.trim()) {
            Some(sev) => Ok(FailOn::At(sev)),
            None => bail!("report: FAIL ON ERROR '{s}' is not a valid fail-on level."),
        }
    }
}

/// The output format: `--format` if given, else the OUTPUT PATH'S EXTENSION, else
/// tsv. An unrecognised name is written as TSV.
fn resolve_format(explicit: Option<&str>, output: Option<&Path>) -> String {
    if let Some(f) = explicit {
        return f.trim().to_ascii_lowercase();
    }
    if let Some(ext) = output.and_then(Path::extension) {
        return ext.to_string_lossy().to_ascii_lowercase();
    }
    "tsv".to_string()
}

/// Print `n` violation rows, one per line, joined by the format's separator, under
/// a `First N violations:` heading.
fn print_n_violations(rows: &[[Cow<'_, str>; 5]], mut n: usize, sep: &str) {
    // `n` is a row count — the heading is printed in addition to the rows it
    // announces. Asking for more rows than exist is not an error: `n` is clamped
    // to the number of rows, so the heading never promises violations the report
    // does not have.
    if rows.len() + 1 <= n {
        n = rows.len();
    }
    console_line(&format!("\nFirst {n} violations:"));
    for row in rows.iter().take(n) {
        console_line(&row.join(sep));
    }
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> anyhow::Result<Option<crate::model::Model>> {
    // Validate the switches BEFORE loading the ontology: a mistyped --fail-on or
    // an output format that cannot be written should not cost a full parse, and
    // must never be discovered after the report has already been written.
    let fail_on = FailOn::parse(&args.fail_on)?;
    let format = resolve_format(args.format.as_deref(), args.output.as_deref());
    if args.output.is_none() && matches!(format.as_str(), "html" | "json" | "yaml" | "xlsx") {
        // These formats are only ever written to a file; say so instead of
        // producing nothing.
        bail!("report: --format {format} requires --output (there is no terminal rendering for it)");
    }
    if format == "xlsx" {
        bail!("report: --format xlsx is not implemented; use tsv, csv, html, json or yaml");
    }

    // Whether a previous command in the chain handed us its model — the signal
    // that stdout is not ours to fill with a table (see the print step below).
    let chained = piped.is_some();
    // NOT `take_or_load`: `report` operates over the ontology it was given and
    // leaves the import chain alone, so a curator gets violations for the terms
    // they curate rather than for everything their imports drag in — resolving the
    // closure on OBA's `oba-edit.obo` yields 18,682 ERRORs, nearly all of them
    // imported entities tripping the custom `biological-attribute-child-violation`
    // rule across a 49 MB merged import. To report over the closure, chain an
    // explicit `merge --collapse-import-closure true` in front of it.
    //
    // `verify` is root-only for the same reason (see src/cmd/verify.rs).
    let mut model =
        crate::cmd::take_or_load_no_imports(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;

    // The report is evaluated in memory. The on-disk dataset `--tdb` asks for is what
    // `--keep-tdb-mappings` leaves behind.
    if args.tdb.unwrap_or(false) && args.keep_tdb_mappings.unwrap_or(false) {
        let dir = args.tdb_directory.as_deref().unwrap_or(std::path::Path::new(crate::cmd::TDB_DIRECTORY));
        // The document as it stands, where it is RDF, and otherwise the ontology.
        let document = args.input.as_deref().and_then(|path| crate::cmd::Dataset::of_rdf(path).ok()).flatten();
        document.map_or_else(|| crate::cmd::Dataset::of_model(&model), Ok)?.leave_in(dir)?;
    }

    // The effective rule set. A `--profile` file REPLACES the default profile
    // rather than layering over it: the default is read only when no path was
    // given, so a rule the file omits does not run at all — and a `file:` rule it
    // names DOES.
    let rules: Vec<ReportRule> = match &args.profile {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("report: reading profile {}", path.display()))?;
            report::parse_profile(&text)?
        }
        None => report::default_profile(),
    };

    let mut result = report::run_report_with_profile(&model, &rules)?;

    // --base-iri: keep only violations whose subject is under one of the base
    // namespaces. The option is repeatable and the namespaces act as a set.
    if !args.base_iri.is_empty() {
        let bases: Vec<String> =
            args.base_iri.iter().map(|b| crate::cmd::select::expand(&model, b)).collect();
        result.rows.retain(|row| {
            let s = crate::cmd::select::expand(&model, &row.subject);
            bases.iter().any(|b| s.starts_with(b))
        });
    }

    // --limit caps violations PER RULE, not per report: the counter restarts for
    // each rule's query, and it counts only the rows that survived the built-in
    // and base-namespace skips. Rows are already grouped by rule, so a per-rule
    // counter over the sequence is exact.
    if let Some(limit) = args.limit {
        let mut rule = String::new();
        let mut seen = 0usize;
        result.rows.retain(|row| {
            if row.rule != rule {
                rule = row.rule.clone();
                seen = 0;
            }
            seen += 1;
            seen <= limit
        });
    }

    // Things are named last: `--base-iri` above keys on what the query found.
    let result = result.named(&report::Names::new(&model, args.labels.unwrap_or(false)));
    let rendered = match format.as_str() {
        "html" => result.to_html(args.standalone.unwrap_or(true)),
        "csv" => result.to_csv(),
        "yaml" => result.to_yaml(),
        "json" => result.to_json(),
        // Any other format name is written as TSV.
        _ => result.to_tsv(),
    };
    if let Some(p) = &args.output {
        std::fs::write(p, &rendered)?;
    }

    // The summary block, on the console, before anything is printed per-violation.
    let errors = result.count_at(Severity::Error);
    let warns = result.count_at(Severity::Warn);
    let infos = result.count_at(Severity::Info);
    if result.violations.is_empty() {
        console_line("No violations found.");
    } else {
        console_line(&format!("Violations: {}", result.violations.len()));
        console_line("-----------------");
        console_line(&format!("ERROR:      {errors}"));
        console_line(&format!("WARN:       {warns}"));
        console_line(&format!("INFO:       {infos}"));
    }

    // With no output file the table is printed instead of written: its heading
    // always, even over no rows, and every row unless `--print` names a count.
    // Only a STANDALONE `om report` does that: mid-chain, stdout belongs to the
    // model the chain serializes. With an output file, rows are printed only on
    // request.
    let sep = if format == "csv" { "," } else { "\t" };
    let rows = result.table_rows(format == "html");
    if args.output.is_none() && !chained {
        let n = if args.print == 0 { rows.len() } else { args.print };
        print_n_violations(&rows, n, sep);
    } else if args.print > 0 {
        print_n_violations(&rows, args.print, sep);
    }

    if let FailOn::At(threshold) = fail_on {
        let n = result.count_at_least(threshold);
        if n > 0 {
            // A failed report is logged on the console, after its rows, and that
            // line is all the command says about it.
            console_line(&format!(
                "{} ERROR org.obolibrary.robot.ReportCommand - Report failed!",
                crate::cmd::reason::log_stamp()
            ));
            return Err(crate::cmd::Reported(format!(
                "report: {n} violation(s) at or above {}",
                threshold.label()
            ))
            .into());
        }
    }
    Ok(Some(model))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fail_on_rejects_an_unknown_level() {
        assert_eq!(FailOn::parse("ERROR").unwrap(), FailOn::At(Severity::Error));
        assert_eq!(FailOn::parse("warn").unwrap(), FailOn::At(Severity::Warn));
        assert_eq!(FailOn::parse("none").unwrap(), FailOn::None);
        // An unrecognised level is an error, never a silently disabled gate.
        let e = FailOn::parse("errors").unwrap_err().to_string();
        assert!(e.contains("not a valid fail-on level"), "{e}");
    }

    #[test]
    fn format_follows_the_output_extension() {
        assert_eq!(resolve_format(None, None), "tsv");
        assert_eq!(resolve_format(None, Some(Path::new("reports/x-obo-report.tsv"))), "tsv");
        assert_eq!(resolve_format(None, Some(Path::new("reports/mondo-edit-report.html"))), "html");
        assert_eq!(resolve_format(None, Some(Path::new("report.YAML"))), "yaml");
        // --format wins over the extension.
        assert_eq!(resolve_format(Some("CSV"), Some(Path::new("report.tsv"))), "csv");
        // No extension to infer from, so the TSV default stands.
        assert_eq!(resolve_format(None, Some(Path::new("report"))), "tsv");
    }

    #[test]
    fn print_n_violations_matches_robots_off_by_one() {
        // Asking for exactly as many rows as there are prints them all…
        let names: Vec<String> = (0..3).map(|i| format!("r{i}")).collect();
        let rows: Vec<_> = names.iter().map(|n| [n.as_str(), "x", "", "", ""].map(Cow::Borrowed)).collect();
        print_n_violations(&rows, 3, "\t");
        // …and asking for more prints all of them too, never panicking.
        print_n_violations(&rows, 99, "\t");
        print_n_violations(&[], 5, "\t");
    }
}
