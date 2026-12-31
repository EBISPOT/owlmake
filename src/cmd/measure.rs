//! `measure` — report the metrics of an ontology (see [`crate::metrics`]).

use std::path::{Path, PathBuf};

use anyhow::bail;
use clap::Args as ClapArgs;

use crate::cmd::reason::ReasonerKind;
use crate::metrics::{self, Metrics, Value};
use crate::model::Model;

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// Output file (defaults to stdout).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Output format: `tsv`, `csv`, `yaml`, `json` or `html`. By default the one
    /// the output file's extension names, and `tsv` where it names none.
    #[arg(short, long)]
    pub format: Option<String>,
    /// What to measure: `essential` (entity and axiom counts, OWL 2 profiles),
    /// `extended` (also counts by kind, the expressivity, the namespaces used)
    /// or `all` (also the shape of the class hierarchy). Each with `-reasoner`
    /// behind it adds whether the ontology is consistent, and how many of its
    /// classes are unsatisfiable.
    #[arg(short = 'm', long = "metrics", default_value = "essential")]
    pub metrics: String,
    /// The reasoner a `-reasoner` set of metrics asks: `elk`, `structural`,
    /// `emr`, `owlmake`, `whelk`, `hermit` or `jfact`.
    #[arg(short = 'r', long = "reasoner", default_value = "elk")]
    pub reasoner: String,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> anyhow::Result<Option<Model>> {
    let format = match &args.format {
        Some(name) => Format::named(name)?,
        None => Format::of(args.output.as_deref()),
    };
    let (name, reasoned) = match args.metrics.strip_suffix("-reasoner") {
        Some(name) => (name, true),
        None => (args.metrics.as_str(), false),
    };
    let set = match name {
        "essential" => metrics::Set::Essential,
        "extended" => metrics::Set::Extended,
        "all" => metrics::Set::All,
        _ => bail!("METRICS TYPE ERROR unknown metrics type: {}", args.metrics),
    };
    let reasoner = ReasonerKind::parse(&args.reasoner)?;

    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let (root, imports) = crate::cmd::closure_documents(&model)?;
    let mut found = metrics::measure(&root, &imports, set)?;
    if reasoned {
        let (consistent, unsatisfiable) = reasoner.unsatisfiable_classes(&model)?;
        found.value("consistent", consistent);
        // An inconsistent ontology has no answer, which is stated as -1.
        let count = if consistent { unsatisfiable.len() as i64 } else { -1 };
        found.value("unsatisfiable_class_count", Value::Count(count));
    }

    let text = format.write(&found);
    match &args.output {
        Some(path) => std::fs::write(path, text)?,
        None => print!("{text}"),
    }
    Ok(Some(model))
}

/// How the metrics are written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Tsv,
    Csv,
    Yaml,
    Json,
    Html,
}

impl Format {
    fn named(name: &str) -> anyhow::Result<Format> {
        Ok(match name {
            "tsv" => Format::Tsv,
            "csv" => Format::Csv,
            "yaml" => Format::Yaml,
            "json" => Format::Json,
            "html" => Format::Html,
            _ => bail!("METRICS FORMAT ERROR unknown metrics format: {name}"),
        })
    }

    /// The format an output file's extension names.
    fn of(output: Option<&Path>) -> Format {
        match output.and_then(|p| p.extension()).and_then(|e| e.to_str()) {
            Some("yml") => Format::Yaml,
            Some(extension) => Format::named(extension).unwrap_or(Format::Tsv),
            None => Format::Tsv,
        }
    }

    pub fn write(self, metrics: &Metrics) -> String {
        match self {
            Format::Tsv => table(metrics, '\t'),
            Format::Csv => table(metrics, ','),
            Format::Yaml => yaml(metrics),
            Format::Json => json(metrics),
            Format::Html => html(metrics),
        }
    }
}

const COLUMNS: [&str; 3] = ["metric", "metric_value", "metric_type"];

/// The metrics as the rows of a table: a row for each single value, each member
/// of a list and each entry of a map, sorted by metric and then by value. An
/// empty value comes after the others.
fn rows(metrics: &Metrics) -> Vec<[String; 3]> {
    let cell = |text: &str| text.replace('\t', " ");
    let mut rows = Vec::new();
    for (name, value) in &metrics.values {
        rows.push([name.clone(), cell(&value.to_string()), "single_value".to_string()]);
    }
    for (name, members) in &metrics.lists {
        rows.extend(members.iter().map(|m| [name.clone(), cell(m), "list_value".to_string()]));
    }
    for (name, entries) in &metrics.maps {
        rows.extend(
            entries
                .iter()
                .map(|(k, v)| [name.clone(), format!("{k} {}", cell(&v.to_string())), "map_value".to_string()]),
        );
    }
    let key = |text: &str| (text.trim().is_empty(), text.encode_utf16().collect::<Vec<u16>>());
    rows.sort_by_cached_key(|row| (key(&row[0]), key(&row[2]), key(&row[1])));
    rows
}

fn table(metrics: &Metrics, delimiter: char) -> String {
    let mut out = crate::table::record(&COLUMNS, delimiter);
    for row in rows(metrics) {
        out.push_str(&crate::table::record(&row, delimiter));
    }
    out
}

/// The table as a page of its own.
fn html(metrics: &Metrics) -> String {
    let mut out = String::from(
        "<head>\n  <link rel=\"stylesheet\" href=\"\
         https://stackpath.bootstrapcdn.com/bootstrap/4.5.2/css/bootstrap.min.css\">\n</head>\n<body>\n\
         <table class=\"table table-bordered table-striped\">\n\
         <thead class=\"bg-dark text-white header-row\">\n<tr>\n",
    );
    for column in COLUMNS {
        out.push_str(&format!("  <th>{column}</th>\n"));
    }
    out.push_str("</tr>\n</thead>\n");
    for row in rows(metrics) {
        out.push_str("\t<tr>\n");
        for cell in row {
            out.push_str(&format!("\t\t<td>{cell}</td>\n"));
        }
        out.push_str("\t</tr>\n");
    }
    out.push_str("</table>\n</body>\n");
    out
}

fn json_value(value: &Value) -> String {
    match value {
        Value::Text(text) => crate::cmd::export::json_string(text),
        other => other.to_string(),
    }
}

/// One object, `metrics`: the single values, then the lists, then the maps, each
/// sorted by name.
fn json(metrics: &Metrics) -> String {
    let member = |name: &str, value: String| format!("    {}: {value}", crate::cmd::export::json_string(name));
    let block = |open: char, members: Vec<String>, close: char| match members.is_empty() {
        true => format!("{open}{close}"),
        false => format!("{open}\n      {}\n    {close}", members.join(",\n      ")),
    };
    let string = crate::cmd::export::json_string;
    let mut members: Vec<String> =
        metrics.values.iter().map(|(name, value)| member(name, json_value(value))).collect();
    members.extend(
        metrics.lists.iter().map(|(name, list)| member(name, block('[', list.iter().map(|m| string(m)).collect(), ']'))),
    );
    members.extend(metrics.maps.iter().map(|(name, map)| {
        let entries = map.iter().map(|(k, v)| format!("{}: {}", string(k), json_value(v))).collect();
        member(name, block('{', entries, '}'))
    }));
    format!("{{\n  \"metrics\": {{\n{}\n  }}\n}}", members.join(",\n"))
}

/// What [`json`] states, as YAML: a text in double quotes, a name bare.
fn yaml(metrics: &Metrics) -> String {
    let mut out = String::from("metrics:\n");
    for (name, value) in &metrics.values {
        out.push_str(&format!("  {name}: {}\n", json_value(value)));
    }
    for (name, list) in &metrics.lists {
        match list.is_empty() {
            true => out.push_str(&format!("  {name}: []\n")),
            false => out.push_str(&format!("  {name}:\n")),
        }
        for member in list {
            out.push_str(&format!("  - {}\n", crate::cmd::export::json_string(member)));
        }
    }
    for (name, map) in &metrics.maps {
        match map.is_empty() {
            true => out.push_str(&format!("  {name}: {{}}\n")),
            false => out.push_str(&format!("  {name}:\n")),
        }
        for (key, value) in map {
            let key = if key.is_empty() { "''" } else { key };
            out.push_str(&format!("    {key}: {}\n", json_value(value)));
        }
    }
    out
}
