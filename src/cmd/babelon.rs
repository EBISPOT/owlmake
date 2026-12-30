//! `babelon` — convert a [Babelon](https://github.com/monarch-initiative/babelon)
//! translation TSV into OWL annotation axioms, so a translated ontology (HPO's
//! `hp-fr.owl` and the `*.babelon.owl` it merges) is built from the translation
//! tables alone.
//!
//! For every translation row:
//!
//!  * a direct `AnnotationAssertion(<predicate_id> <subject_id> "<value>"@<lang>)`,
//!  * carrying the Babelon provenance as *axiom annotations* — one
//!    `babelon:<column>` annotation per remaining (non-empty) TSV column
//!    (`source_language`, `source_value`, `translation_language`,
//!    `translation_status`, …),
//!  * plus `Declaration(AnnotationProperty(..))` for each Babelon provenance
//!    property and for `IAO:0000115` / `oboInOwl:hasExactSynonym` when used as a
//!    predicate — a fixed pair, not every predicate that is not an OWL built-in:
//!    a row asserting `oboInOwl:hasRelatedSynonym` or `skos:altLabel` gets no
//!    declaration.
//!
//! `subject_id`/`predicate_id`/`translation_value` map to
//! `owl:annotatedSource`/`owl:annotatedProperty`/`owl:annotatedTarget`; every
//! other column of babelon's becomes a `babelon:` annotation. A CURIE is expanded by the
//! prefix map of the mapping sets, and one whose prefix that has not is a term of the
//! OBO Foundry's (`obo/<PREFIX>_<local>`).
//!
//! `convert` writes the ontology in Turtle ([`turtle`]), or the table as the Babelon
//! profile in JSON ([`babelon_json`]).

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{
    Annotation, AnnotationAssertion, AnnotationSubject, AnnotationValue, AnnotatedComponent, Build,
    Component, Literal, MutableOntology,
};

use crate::cmd::babelon_tsv::{format_float, quote_field, Table, TRANSLATION_FIELDS};
use crate::io::graph_ttl::{Blanks, Graph, Names, Node, RDF_TYPE};
use crate::model::Model;
use crate::sssom::converter::Converter;

const BABELON_NS: &str = "https://w3id.org/babelon/";
const IAO_DEFINITION: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const HAS_EXACT_SYNONYM: &str = "http://www.geneontology.org/formats/oboInOwl#hasExactSynonym";

/// Columns that map to the reified `owl:annotated{Source,Property,Target}` of the
/// assertion rather than to a `babelon:` provenance annotation.
const SUBJECT_COL: &str = "subject_id";
const PREDICATE_COL: &str = "predicate_id";
const VALUE_COL: &str = "translation_value";
const LANG_COL: &str = "translation_language";

#[derive(ClapArgs)]
pub struct Args {
    /// Subcommand: `convert` (the default), `merge`, `parse`, `prepare-translation`,
    /// `statistics` or `translate`.
    /// Accepted positionally so an existing recipe line replays verbatim.
    #[arg(value_name = "SUBCOMMAND")]
    pub subcommand: Option<String>,
    /// Positional inputs (`merge` takes several, every other command one).
    #[arg(value_name = "INPUTS")]
    pub inputs: Vec<PathBuf>,
    /// `prepare-translation`: adapter handle for the ontology (`pronto:hp.obo`).
    #[arg(long = "oak-adapter")]
    pub oak_adapter: Option<String>,
    /// `prepare-translation`: the language being translated into.
    #[arg(long = "language-code")]
    pub language_code: Option<String>,
    /// `prepare-translation`: predicate to translate. Repeatable.
    #[arg(long = "field")]
    pub field: Vec<String>,
    /// `prepare-translation`: file listing the terms to cover (default: all).
    #[arg(long = "term-list")]
    pub term_list: Option<PathBuf>,
    /// `prepare-translation`: where to write rows whose source value moved.
    #[arg(long = "output-source-changed")]
    pub output_source_changed: Option<PathBuf>,
    /// `prepare-translation`: where to write the untranslated rows.
    #[arg(long = "output-not-translated")]
    pub output_not_translated: Option<PathBuf>,
    /// `prepare-translation`: keep untranslated rows in the profile.
    #[arg(long = "include-not-translated", num_args = 1, default_missing_value = "true", value_parser = boolean)]
    pub include_not_translated: Option<bool>,
    /// `prepare-translation`: flip a changed row's status to CANDIDATE.
    #[arg(long = "update-translation-status", num_args = 1, default_missing_value = "true", value_parser = boolean)]
    pub update_translation_status: Option<bool>,
    /// Sort output tables (babelon default: true).
    #[arg(long = "sort-tables", num_args = 1, default_missing_value = "true", value_parser = boolean)]
    pub sort_tables: Option<bool>,
    /// Drop columns outside the babelon schema (babelon default: false).
    #[arg(long = "drop-unknown-columns", num_args = 1, default_missing_value = "true", value_parser = boolean)]
    pub drop_unknown_columns: Option<bool>,
    /// Merge duplicate translations, later files winning (babelon default: false).
    #[arg(long = "update-translations", num_args = 1, default_missing_value = "true", value_parser = boolean)]
    pub update_translations: Option<bool>,
    /// `translate`: translate again what has a translation (babelon default: false).
    #[arg(long = "update-existing", num_args = 1, default_missing_value = "true", value_parser = boolean)]
    pub update_existing: Option<bool>,
    /// `translate`: the model of the service to ask.
    #[arg(long, default_value = "gpt-4")]
    pub model: String,
    /// The Babelon translation TSV to convert.
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// Output file.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// `convert`: `json`, the Babelon profile, or `owl`, an ontology in Turtle. With neither
    /// the ontology is in the format the name of the output says.
    #[arg(short = 't', long = "output-format")]
    pub output_format: Option<String>,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

/// Whether `word` is an option of `babelon` itself, ahead of its command: `-q`, `-vvv`.
pub(crate) fn says_how_much_it_logs(word: &str) -> bool {
    let counted = word.strip_prefix('-').is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| matches!(c, 'v' | 'q')));
    counted || matches!(word, "--verbose" | "--quiet")
}

/// The value of an option that is on or off, in every spelling `babelon` takes.
pub(crate) fn boolean(value: &str) -> std::result::Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "t" | "yes" | "y" | "on" => Ok(true),
        "0" | "false" | "f" | "no" | "n" | "off" => Ok(false),
        _ => Err("neither true nor false".to_string()),
    }
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

/// The commands, `convert` where none is named.
pub(crate) const COMMANDS: &[&str] = &["convert", "merge", "parse", "prepare-translation", "statistics", "translate"];

pub fn step(_piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    use crate::cmd::babelon_tsv as tsv;
    // Defaults when a recipe leaves the table-shaping flags unset.
    let sort_tables = args.sort_tables.unwrap_or(true);
    let drop_unknown = args.drop_unknown_columns.unwrap_or(false);

    if let Some(other) = args.subcommand.as_deref().filter(|name| !COMMANDS.contains(name)) {
        anyhow::bail!("babelon: `{other}` is not one of its commands ({})", COMMANDS.join(", "));
    }
    let one_input = |command: &str| {
        let input = args.inputs.first().or(args.input.as_ref()).map(PathBuf::as_path);
        input.with_context(|| format!("babelon {command}: no input file"))
    };

    match args.subcommand.as_deref() {
        Some("merge") => {
            let table = tsv::merge(
                &args.inputs,
                sort_tables,
                drop_unknown,
                args.update_translations.unwrap_or(false),
            )?;
            match args.output.as_deref() {
                Some(o) => table.write(o)?,
                None => print!("{}", table.to_tsv()),
            }
            return Ok(None);
        }
        Some("prepare-translation") => {
            // `--oak-adapter <scheme>:<file>`: the handle names the scheme and the
            // ontology document. Two schemes name an OBO document — `pronto:` and
            // `simpleobo:` — and owlmake parses the file itself either way, so both
            // are accepted; MONDO reaches `mondo-international.owl` through
            // `simpleobo:mondo-simple.obo`. Any other scheme names a source owlmake
            // does not read, and is rejected rather than silently ignored.
            let adapter = args
                .oak_adapter
                .as_deref()
                .context("babelon prepare-translation: missing --oak-adapter")?;
            let (scheme, path) = adapter
                .split_once(':')
                .context("babelon prepare-translation: --oak-adapter is `<scheme>:<path>`")?;
            if scheme != "pronto" && scheme != "simpleobo" {
                anyhow::bail!(
                    "babelon prepare-translation: unsupported OAK adapter `{scheme}`                      (owlmake reads `pronto:<file.obo>` and `simpleobo:<file.obo>`)"
                );
            }
            let ontology = tsv::TermMeta::from_obo(Path::new(path))?;
            let terms = match &args.term_list {
                Some(p) => Some(
                    std::fs::read_to_string(p)
                        .with_context(|| format!("reading term list {}", p.display()))?
                        .lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>(),
                ),
                None => None,
            };
            let input = args.inputs.first().cloned().or_else(|| args.input.clone());
            let prepared = tsv::prepare_translation(
                input.as_deref(),
                &ontology,
                args.language_code.as_deref().unwrap_or(""),
                &args.field,
                terms.as_deref(),
                args.include_not_translated.unwrap_or(false),
                args.update_translation_status.unwrap_or(true),
            )?;
            // Every output table goes through the same sort/drop/write, and is
            // skipped when no path was given for it.
            for (table, path) in [
                (prepared.profile, args.output.as_deref()),
                (prepared.source_changed, args.output_source_changed.as_deref()),
                (prepared.not_translated, args.output_not_translated.as_deref()),
            ] {
                let Some(path) = path else { continue };
                let mut t = table;
                if sort_tables {
                    t.sort();
                }
                if drop_unknown {
                    t.drop_unknown_columns();
                }
                t.write(path)?;
            }
            return Ok(None);
        }
        Some("statistics") => {
            print!("{}", tsv::statistics(&tsv::Table::read(one_input("statistics")?)?)?);
            return Ok(None);
        }
        Some("parse") => {
            crate::cmd::babelon_xliff::parse_file(one_input("parse")?, args.output.as_deref())?;
            return Ok(None);
        }
        Some("translate") => {
            let input = one_input("translate")?;
            let table = tsv::Table::read(input)?;
            tsv::translate(&table, args.update_existing.unwrap_or(false), &args.model)
                .with_context(|| format!("babelon translate {}", input.display()))?;
            match args.output.as_deref() {
                Some(o) => table.write(o)?,
                None => print!("{}", table.to_tsv()),
            }
            return Ok(None);
        }
        _ => {}
    }

    // Default: `convert`.
    let input = args
        .input
        .as_deref()
        .or_else(|| args.inputs.first().map(|p| p.as_path()))
        .context("babelon: missing input TSV")?;
    if let Some(other) = args.output_format.as_deref().filter(|format| !matches!(*format, "json" | "owl")) {
        bail!("babelon convert: `{other}` is none of the formats it writes (json, owl)");
    }
    let table = read_profile(input, args.drop_unknown_columns.unwrap_or(true))?;
    // `--output-format` is what `babelon` writes: the Babelon profile in JSON, or the
    // ontology in Turtle, whatever the output is called. With none the ontology is written as
    // the name of the output says.
    let text = match args.output_format.as_deref() {
        Some("json") => babelon_json(&table),
        Some(_) => turtle(&table)?,
        None => {
            let mut model = model(&table)?;
            crate::cmd::maybe_save(&mut model, args.output.as_deref(), Some("owl"))?;
            return Ok(Some(model));
        }
    };
    match args.output.as_deref() {
        Some(o) => std::fs::write(o, text).with_context(|| format!("writing {}", o.display()))?,
        None => print!("{text}"),
    }
    if args.output_format.as_deref() == Some("json") {
        return Ok(None);
    }
    let model = model(&table)?;
    Ok(Some(model))
}

/// The Babelon JSON profile: `{"translations": [ … ]}`.
///
/// The profile's layout is fixed: two-space indent, ASCII-only (every non-ASCII
/// character a `\uXXXX` escape), keys in the SCHEMA's slot order rather than the
/// table's column order, and a slot with no value omitted entirely. No trailing
/// newline.
///
/// A value is written in its TABLE spelling, not its parsed one: the profile is
/// produced by writing the table back out and reading it as records, and the
/// reader does not undo the quoting the writer applies — so a value carrying a
/// quote, a tab or a line break appears quoted, with its own quotes doubled.
/// `HP:0000565`'s French definition reads
/// `"Une forme … (""croisés"") …"` in the profile and
/// `Une forme … ("croisés") …` in the table.
///
/// The profile of a table with no row is `{}`.
pub fn babelon_json(table: &Table) -> String {
    if table.rows.is_empty() {
        return "{}".to_string();
    }
    let mut out = String::from("{\n  \"translations\": [\n");
    for (i, row) in table.rows.iter().enumerate() {
        if i > 0 {
            out.push_str(",\n");
        }
        out.push_str("    {\n");
        let mut first = true;
        for field in TRANSLATION_FIELDS {
            let Some(v) = row.get(field).map(|s| s.as_str()).filter(|s| !s.is_empty()) else {
                continue;
            };
            if !first {
                out.push_str(",\n");
            }
            first = false;
            out.push_str("      \"");
            out.push_str(field);
            out.push_str("\": ");
            // `translation_confidence` is the one slot whose schema range is a
            // number, so it renders unquoted, `1` as `1.0`.
            match v.trim().parse().ok().filter(|_| field == CONFIDENCE_COL) {
                Some(number) => out.push_str(&format_float(number)),
                None => out.push_str(&json_string(&quote_field(v))),
            }
        }
        out.push_str("\n    }");
    }
    out.push_str("\n  ]\n}");
    out
}

/// A JSON string literal in the profile's ASCII-only escaping: control characters
/// and every non-ASCII code point as `\uXXXX` (surrogate pairs above the BMP).
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) < 0x7f => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

/// The one babelon slot whose schema range is not string-shaped (`range: double`).
const CONFIDENCE_COL: &str = "translation_confidence";
const XSD_DOUBLE: &str = "http://www.w3.org/2001/XMLSchema#double";

/// The table `path` as `convert` takes it: babelon's own columns, unless the others are to be
/// kept, and of them there is none to keep. A table that is no Babelon table fails by name.
pub fn read_profile(path: &Path, drop_unknown_columns: bool) -> Result<Table> {
    let mut table = Table::read(path)?;
    if drop_unknown_columns {
        table.drop_unknown_columns();
    }
    check(&table).with_context(|| format!("babelon convert {}", path.display()))?;
    Ok(table)
}

/// The columns a translation has to have a value in.
const REQUIRED: [&str; 4] = [SUBJECT_COL, PREDICATE_COL, "source_value", "source_language"];

/// The columns whose value is one of a few.
const ONE_OF: [(&str, &[&str]); 4] = [
    ("translation_status", &["NOT_TRANSLATED", "CANDIDATE", "UNDER_REVIEW", "OFFICIAL"]),
    ("translation_type", &["TRANSLATION", "AUGMENTATION", "CORRECTION"]),
    ("translation_precision", &["EXACT", "BROADER", "NARROWER", "CLOSE"]),
    (
        "translator_expertise",
        &["DOMAIN_EXPERT", "LAYPERSON", "DOMAIN_STUDENT", "PROFESSIONAL_TRANSLATOR", "ALGORITHM", "TECHNICAL_SPECIALIST"],
    ),
];

/// Whether each row of `table` is a translation, and it has no column that babelon has not.
fn check(table: &Table) -> Result<()> {
    if let Some(unknown) = table.columns.iter().find(|column| !TRANSLATION_FIELDS.contains(&column.as_str())) {
        bail!("babelon has no column `{unknown}`");
    }
    for (n, row) in table.rows.iter().enumerate() {
        let n = n + 1;
        if let Some(missing) = REQUIRED.iter().find(|&&column| !row.contains_key(column)) {
            bail!("row {n} has no `{missing}`");
        }
        for (column, known) in ONE_OF {
            if let Some(value) = row.get(column).filter(|value| !known.contains(&value.as_str())) {
                bail!("`{value}` is no `{column}` (row {n}): it is one of {}", known.join(", "));
            }
        }
        if let Some(value) = row.get(CONFIDENCE_COL).filter(|value| value.trim().parse::<f64>().is_err()) {
            bail!("the `{CONFIDENCE_COL}` of row {n} is no number: `{value}`");
        }
    }
    Ok(())
}

/// A translation as an axiom: an annotation of a term, and what is said of it.
struct Translation {
    subject: String,
    predicate: String,
    /// The value with its language, where the row has one and the other.
    value: Option<(String, Option<String>)>,
    /// Each other cell, with its column.
    said: Vec<(&'static str, String)>,
}

/// The rows of `table` as axioms. A cell has the spelling the table is written with, the
/// quotation marks around one that holds a quotation mark included. A term is the IRI that
/// the prefix map of the mapping sets gives its prefix, and one of the OBO Foundry's where
/// that map has none for it. A language is in small letters.
fn translations(table: &Table) -> Result<Vec<Translation>> {
    let prefixes = Converter::standing();
    let mut namespaces: HashMap<String, Option<String>> = HashMap::new();
    let mut iri = |id: &str| {
        let namespace = id.split_once(':').filter(|(_, local)| !local.starts_with("//")).and_then(|(prefix, local)| {
            let known = namespaces.entry(prefix.to_string()).or_insert_with(|| prefixes.expand(&format!("{prefix}:")));
            known.as_ref().map(|namespace| format!("{namespace}{local}"))
        });
        namespace.unwrap_or_else(|| expand_curie(id))
    };
    let mut out = Vec::new();
    for (n, row) in table.rows.iter().enumerate() {
        let cell = |column: &str| row.get(column).map(|value| quote_field(value));
        let language = cell(LANG_COL).map(|language| language.to_lowercase());
        if let Some(language) = language.as_ref().filter(|language| !is_a_language(language)) {
            bail!("the `{LANG_COL}` of row {} is no tag of a language: `{language}`", n + 1);
        }
        let of_the_axiom = [SUBJECT_COL, PREDICATE_COL, VALUE_COL];
        let others = TRANSLATION_FIELDS.into_iter().filter(|column| !of_the_axiom.contains(column));
        out.push(Translation {
            subject: iri(&row[SUBJECT_COL]),
            predicate: iri(&row[PREDICATE_COL]),
            value: cell(VALUE_COL).map(|value| (value, language.clone())),
            said: others.filter_map(|column| cell(column).map(|value| (column, value))).collect(),
        });
    }
    Ok(out)
}

/// Whether `tag` is one of a language: letters, then parts of letters and digits (`pt-br`).
fn is_a_language(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let letters = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphabetic());
    parts.next().is_some_and(letters) && parts.all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Whether `predicate` is declared where a row asserts it: it is this pair, and not every
/// property that OWL does not build in.
fn is_declared(predicate: &str) -> bool {
    predicate == IAO_DEFINITION || predicate == HAS_EXACT_SYNONYM
}

/// `table` as an ontology in Turtle ([`crate::io::graph_ttl`]): the annotation each row is,
/// and an axiom for it, in the order of the rows. A row with no value is an axiom without one.
pub fn turtle(table: &Table) -> Result<String> {
    let (mut graph, blanks) = (Graph::default(), Blanks::default());
    let iri = |iri: String| Node::Iri(iri);
    let owl = |name: &str| format!("http://www.w3.org/2002/07/owl#{name}");
    graph.add(&blanks.next(), RDF_TYPE.into(), iri(owl("Ontology")));
    let mut declared = BTreeSet::new();
    for translation in translations(table)? {
        let axiom = blanks.next();
        graph.add(&axiom, RDF_TYPE.into(), iri(owl("Axiom")));
        graph.add(&axiom, owl("annotatedSource"), iri(translation.subject.clone()));
        graph.add(&axiom, owl("annotatedProperty"), iri(translation.predicate.clone()));
        if is_declared(&translation.predicate) {
            declared.insert(translation.predicate.clone());
        }
        if let Some((text, language)) = translation.value {
            let value = match language {
                Some(language) => Node::Tagged(language, text),
                None => Node::Literal(text, None),
            };
            graph.add(&axiom, owl("annotatedTarget"), value.clone());
            graph.add(&iri(translation.subject), translation.predicate, value);
        }
        for (column, value) in translation.said {
            let property = format!("{BABELON_NS}{column}");
            graph.add(&axiom, property.clone(), Node::Literal(value, (column == CONFIDENCE_COL).then_some("double")));
            declared.insert(property);
        }
    }
    for property in declared {
        graph.add(&iri(property), RDF_TYPE.into(), iri(owl("AnnotationProperty")));
    }
    let mut names = Names::usual();
    for (prefix, namespace) in Converter::standing().prefixes() {
        names.bind(prefix, namespace);
    }
    Ok(graph.write(names))
}

/// `table` as a [`Model`] of annotation axioms, which is what a command that reads the
/// ontology of [`turtle`] has of it. A row with no value annotates nothing.
pub fn model(table: &Table) -> Result<Model> {
    let mut model = Model::new();
    // `convert` builds a NEW ontology from the rows, so it has a FRESH document format: its
    // xmlns block is the built-in namespaces plus the ones the entities actually use, not
    // owlmake's CURIE map. A merge keeps the FIRST input's document format, so a binding
    // nothing uses would reach `hp-fr.owl` and be an `idspace` of `hp-fr.obo`.
    model.new_document_format();
    let b: Build<crate::model::Str> = Build::new();
    let mut declared: BTreeSet<String> = BTreeSet::new();
    let mut rows = 0usize;
    for (translation, row) in translations(table)?.into_iter().zip(&table.rows) {
        let Some((literal, language)) = translation.value else { continue };
        let ids = [(&row[SUBJECT_COL], &translation.subject), (&row[PREDICATE_COL], &translation.predicate)];
        for (p, ns) in ids.into_iter().filter_map(|(id, iri)| curie_binding(id).filter(|(_, ns)| iri.starts_with(ns))) {
            if !model.built_prefixes.iter().any(|(q, _)| *q == p) {
                model.built_prefixes.push((p, ns));
            }
        }
        let av = AnnotationValue::Literal(match language {
            Some(lang) => Literal::Language { literal, lang },
            None => Literal::Simple { literal },
        });
        let mut anns: BTreeSet<Annotation<crate::model::Str>> = BTreeSet::new();
        for (column, literal) in translation.said {
            let property = format!("{BABELON_NS}{column}");
            // The one column whose value is a number.
            let av = match column == CONFIDENCE_COL {
                true => Literal::Datatype {
                    literal: literal.trim().parse().map_or(literal.clone(), format_float),
                    datatype_iri: b.iri(XSD_DOUBLE),
                },
                false => Literal::Simple { literal },
            };
            anns.insert(Annotation {
                ann: Default::default(),
                ap: b.annotation_property(property.as_str()),
                av: AnnotationValue::Literal(av),
            });
            declared.insert(property);
        }
        if is_declared(&translation.predicate) {
            declared.insert(translation.predicate.clone());
        }
        let component = Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(b.iri(translation.subject)),
            ann: Annotation { ann: Default::default(), ap: b.annotation_property(translation.predicate), av },
        });
        model.ont.insert(AnnotatedComponent { component, ann: anns });
        rows += 1;
    }
    for property in &declared {
        let ap = b.annotation_property(property.as_str());
        model.ont.insert(Component::DeclareAnnotationProperty(horned_owl::model::DeclareAnnotationProperty(ap)));
    }
    status!("babelon: converted {rows} translation row(s)");
    Ok(model)
}

/// The prefix binding a CURIE brings that the built-in namespaces do not already
/// cover: `HP:0000001` binds `HP` to `http://purl.obolibrary.org/obo/HP_`.
///
/// `None` for a full IRI, for a bare string, and for the prefixes
/// [`expand_curie`] already knows — those namespaces are declared under their own
/// built-in names, so binding them again would only take the name away.
fn curie_binding(curie: &str) -> Option<(String, String)> {
    if curie.starts_with("http://") || curie.starts_with("https://") {
        return None;
    }
    let (p, _) = curie.split_once(':')?;
    if p.is_empty() || expand_curie(&format!("{p}:x")) != format!("http://purl.obolibrary.org/obo/{p}_x")
    {
        return None;
    }
    Some((p.to_string(), format!("http://purl.obolibrary.org/obo/{p}_")))
}

/// Expand a CURIE with the standard OBO prefix map. Unknown prefixes are treated
/// as OBO ontology IDs (`HP:0001` → `obo/HP_0001`). Full IRIs pass through.
pub fn expand_curie(curie: &str) -> String {
    if curie.starts_with("http://") || curie.starts_with("https://") {
        return curie.to_string();
    }
    let Some((p, l)) = curie.split_once(':') else {
        return curie.to_string();
    };
    let base = match p {
        "rdf" => "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "rdfs" => "http://www.w3.org/2000/01/rdf-schema#",
        "owl" => "http://www.w3.org/2002/07/owl#",
        "xsd" => "http://www.w3.org/2001/XMLSchema#",
        "dc" => "http://purl.org/dc/elements/1.1/",
        "dcterms" => "http://purl.org/dc/terms/",
        "skos" => "http://www.w3.org/2004/02/skos/core#",
        "oboInOwl" | "oio" => "http://www.geneontology.org/formats/oboInOwl#",
        "obo" => "http://purl.obolibrary.org/obo/",
        "babelon" => BABELON_NS,
        _ => return format!("http://purl.obolibrary.org/obo/{p}_{l}"),
    };
    format!("{base}{l}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use horned_owl::model::{ComponentKind, Kinded};

    const TSV: &str = "source_language\ttranslation_language\tsubject_id\tpredicate_id\tsource_value\ttranslation_value\ttranslation_status
en\tcs\tHP:0000001\trdfs:label\tAll\tVše\tOFFICIAL
en\tcs\tHP:0000002\tIAO:0000115\tDefinition.\tDefinice.\tOFFICIAL";

    #[test]
    fn curie_expansion() {
        assert_eq!(expand_curie("HP:0000001"), "http://purl.obolibrary.org/obo/HP_0000001");
        assert_eq!(expand_curie("IAO:0000115"), "http://purl.obolibrary.org/obo/IAO_0000115");
        assert_eq!(expand_curie("rdfs:label"), "http://www.w3.org/2000/01/rdf-schema#label");
        assert_eq!(expand_curie("http://x/y"), "http://x/y");
    }

    /// Everything ahead of the rows' `owl:Axiom`s is as babelon 0.3.4 wrote it, and each of
    /// them is, in an order of its own (`scripts/gen_babelon_turtle_fixture.sh`).
    #[test]
    fn a_table_is_written_in_turtle() {
        let of = |text: &str| {
            let (terms, axioms) = text.split_once("\n[]").map(|(terms, axioms)| (terms.to_string(), format!("\n[]{axioms}"))).unwrap();
            let mut axioms: Vec<String> = axioms.trim_end().split("\n\n").map(|axiom| axiom.trim().to_string()).collect();
            axioms.sort();
            (terms, axioms, text.len() - text.trim_end().len())
        };
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/babelon-turtle");
        let recorded = std::fs::read_to_string(fixture.join("expect.owl")).unwrap();
        let written = turtle(&read_profile(&fixture.join("table.babelon.tsv"), true).unwrap()).unwrap();
        assert_eq!(of(&written), of(&recorded));
    }

    #[test]
    fn converts_rows_to_annotation_assertions() {
        let model = model(&Table::parse(TSV)).unwrap();

        // One AnnotationAssertion per row, each carrying four babelon provenance
        // axiom annotations (source_language/source_value/translation_language/
        // translation_status).
        let mut assertions = 0usize;
        for ac in model.ont.iter() {
            if let Component::AnnotationAssertion(aa) = &ac.component {
                assertions += 1;
                assert!(matches!(&aa.ann.av, AnnotationValue::Literal(Literal::Language { lang, .. }) if lang == "cs"));
                assert_eq!(ac.ann.len(), 4, "expected 4 provenance annotations");
                assert!(ac.ann.iter().all(|a| a.ap.0.as_ref().starts_with(BABELON_NS)));
            }
        }
        assert_eq!(assertions, 2);

        // IAO:0000115 and the four babelon properties are declared (rdfs:label is
        // not one of the two predicates declared on use, so it contributes none).
        let decls: Vec<_> = model
            .ont
            .iter()
            .filter(|ac| ac.component.kind() == ComponentKind::DeclareAnnotationProperty)
            .collect();
        assert_eq!(decls.len(), 5);
    }
}
