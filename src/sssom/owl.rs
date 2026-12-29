//! SSSOM commands that act on the OWL ontology flowing through a command chain
//! (rather than on a standalone mapping set):
//!
//! - `sssom:xref-extract` — harvest `oboInOwl:hasDbXref` annotations into a SSSOM
//!   mapping set, written to `--mapping-file`.
//! - `sssom:inject` — generate OWL axioms from a mapping set, either by a SSSOM/T
//!   ruleset, which `typed::rules` reads and runs and `axioms` makes axioms by, or, with
//!   `--direct`, by the standard translation of each mapping; optionally
//!   dispatching them to per-file bridge ontologies via a dispatch table. With
//!   `--create` they go into a new ontology rather than the one in flight, and
//!   `--create --direct` together export the mapping set as an ontology.
//!
//! - `sssom:rename` — rewrite entity IRIs from a mapping set's
//!   `subject_id → object_id` pairs.
//!
//! These three are the whole `sssom:` surface that acts on an ontology. Each may
//! be invoked mid-chain (`merge … sssom:inject …`), in which case owlmake runs the
//! preceding chain to obtain the in-flight ontology and hands it here, or on its
//! own with `-i`/`-I`, in which case this module loads the ontology itself.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use horned_owl::model::{AnnotatedComponent, AnnotationSubject, AnnotationValue, Component, Literal, MutableOntology};

use super::axioms::{deprecated, describe_as, labels_for_sets, Annots, Axiom, Axioms, InFlight, ValueKind};
use super::typed::format::Format;
use super::typed::rules::{Filter, First, Ontology, Rules};
use super::typed::{read, write, Mapping, Namespaces, Of, Prefixes, Set};
use crate::model::{Model, Str};

const OIO: &str = "http://www.geneontology.org/formats/oboInOwl#";
const HAS_DBXREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";

/// Dispatch a chained `sssom:<sub>` command over the in-flight ontology.
pub fn chain_step(model: Option<Model>, sub: &str, args: &[String]) -> Result<()> {
    match sub {
        "xref-extract" => xref_extract(model, args),
        "inject" => inject(model, args, false).map(|_| ()),
        "rename" => rename(model, args).map(|_| ()),
        other => bail!("sssom:{other} is not supported in a ROBOT chain"),
    }
}

/// Write the ontology a command leaves to its `-o`, where it has one.
fn save_output(model: &mut Model, opts: &Opts) -> Result<()> {
    crate::cmd::maybe_save(model, opts.one("output").map(Path::new), opts.one("format"))
}

const RENAME_VALUED: &[(&str, &[&str])] = &[
    ("output", &["-o", "--output"]),
    ("sssom", &["-s", "--sssom"]),
    ("predicate", &["-p", "--predicate"]),
    ("format", &["--format"]),
];
const RENAME_FLAGS: &[&str] = &["-l", "--labels"];

/// `sssom:rename` — rewrite entity IRIs in the ontology using a SSSOM mapping
/// set: a mapping whose predicate says its object takes the subject's place, which
/// `IAO:0100001` (term replaced by) does unless `--predicate` names others, or `all`,
/// renames the subject to the object. With `--labels` the object's label comes to be the
/// entity's. UBERON corrects import IRIs so (`import-corrections.sssom.tsv`) before it
/// extracts the `local-emapa`/`local-ma`/`local-xao` modules. Returns the renamed model so
/// it can produce the in-flight ontology for the rest of a command chain.
pub fn rename(model: Option<Model>, args: &[String]) -> Result<Model> {
    refuse_unknown_options("sssom:rename", args, RENAME_VALUED, RENAME_FLAGS)?;
    let opts = parse_opts(args, RENAME_VALUED);
    let mut m = load_model(model, &opts)?;
    if opts.many("sssom").is_empty() {
        bail!("sssom:rename: no mapping set: give one with --sssom");
    }
    let named = opts.many("predicate");
    let any = named.iter().any(|p| p.eq_ignore_ascii_case("all") || p.eq_ignore_ascii_case("any"));
    let predicates: Vec<String> = match named {
        [] => vec!["http://purl.obolibrary.org/obo/IAO_0100001".to_string()],
        named => {
            let prefixes = rule_prefixes(&m);
            named.iter().map(|p| prefixes.expand(p, &mut BTreeSet::new())).collect()
        }
    };
    let with_labels = opts.has("l") || opts.has("labels");
    let (mut renamed, mut labels) = (crate::cmd::rename::JavaMap::default(), HashMap::new());
    for f in opts.many("sssom") {
        for mapping in read_set(f, None)?.mappings {
            let slot = |name: &str| mapping.text(name).filter(|v| !v.is_empty()).map(str::to_string);
            let (Some(subject), Some(object)) = (slot("subject_id"), slot("object_id")) else { continue };
            if any || slot("predicate_id").is_some_and(|p| predicates.contains(&p)) {
                if let Some(label) = slot("object_label").filter(|_| with_labels) {
                    labels.insert(object.clone(), label);
                }
                renamed.put(&subject, &object);
            }
        }
    }
    // What is renamed is the ontology's own, as `rename` has it: its imports say what they said.
    crate::cmd::set_imports_apart(&mut m);
    crate::cmd::rename::rename_full(&mut m, &renamed, &labels, true)?;
    save_output(&mut m, &opts)?;
    Ok(m)
}

// ─────────────────────────────── arg parsing ────────────────────────────────

/// A tiny option parser: `valued` keys consume the next token (repeatable),
/// everything else is a boolean flag. Aliases share a canonical key, and a value may
/// follow its option as `--option=value`.
struct Opts {
    vals: HashMap<String, Vec<String>>,
    flags: HashSet<String>,
}

impl Opts {
    fn one(&self, key: &str) -> Option<&str> {
        self.vals.get(key).and_then(|v| v.first()).map(String::as_str)
    }
    fn many(&self, key: &str) -> &[String] {
        self.vals.get(key).map(Vec::as_slice).unwrap_or(&[])
    }
    fn has(&self, key: &str) -> bool {
        self.flags.contains(key)
    }
}

/// Options every `sssom:` step accepts, as every command does: the input the
/// step loads when it is not fed by a preceding chain command, and the catalog
/// that resolves that input's imports.
const SHARED_OPTS: &[(&str, &[&str])] = &[
    ("input", &["-i", "--input"]),
    ("input_iri", &["-I", "--input-iri"]),
    ("catalog", &["--catalog"]),
    ("prefixes", &["-P", "--prefixes"]),
    ("prefix", &["-p", "--prefix"]),
    ("add_prefix", &["--add-prefix"]),
    ("add_prefixes", &["--add-prefixes"]),
];

/// The global options a step was given (`om --add-prefix … sssom:inject …` puts
/// them on the step), as every other command reads them.
fn common_args(opts: &Opts) -> crate::cmd::CommonArgs {
    crate::cmd::CommonArgs {
        catalog: opts.one("catalog").map(PathBuf::from),
        prefixes: opts.one("prefixes").map(PathBuf::from),
        prefix: opts.many("prefix").to_vec(),
        add_prefix: opts.many("add_prefix").to_vec(),
        add_prefixes: opts.many("add_prefixes").iter().map(PathBuf::from).collect(),
        noprefixes: opts.has("noprefixes"),
        ..Default::default()
    }
}

/// Parse `args`. `valued` lists `(canonical, &[aliases])` flags that take a value.
fn parse_opts(args: &[String], valued: &[(&str, &[&str])]) -> Opts {
    let mut vals: HashMap<String, Vec<String>> = HashMap::new();
    let mut flags: HashSet<String> = HashSet::new();
    let mut i = 0;
    while i < args.len() {
        let tok = &args[i];
        if let Some((canon, value)) = tok.split_once('=').and_then(|(name, v)| Some((valued_option(name, valued)?, v))) {
            vals.entry(canon.to_string()).or_default().push(value.to_string());
            i += 1;
            continue;
        }
        if let Some(canon) = valued_option(tok, valued) {
            if i + 1 < args.len() {
                vals.entry(canon.to_string()).or_default().push(args[i + 1].clone());
                i += 2;
                continue;
            }
        }
        if let Some(stripped) = tok.strip_prefix("--") {
            flags.insert(stripped.to_string());
        } else if let Some(stripped) = tok.strip_prefix('-') {
            flags.insert(stripped.to_string());
        }
        i += 1;
    }
    Opts { vals, flags }
}

/// The option `written` names that takes a value: one of `valued`, or one every step has.
fn valued_option<'a>(written: &str, valued: &'a [(&'a str, &'a [&'a str])]) -> Option<&'a str> {
    valued.iter().chain(SHARED_OPTS).find(|(_, names)| names.contains(&written)).map(|(name, _)| *name)
}

/// Refuse what is no option of `command`, whose own take a value (`valued`) or take none
/// (`flags`): an option nothing reads would leave out what it asks for and not say so.
fn refuse_unknown_options(command: &str, args: &[String], valued: &[(&str, &[&str])], flags: &[&str]) -> Result<()> {
    const EVERYWHERE: [&str; 9] =
        ["-v", "-vv", "-vvv", "--verbose", "--very-verbose", "--very-very-verbose", "--strict", "--noprefixes", "-x"];
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let name = arg.split_once('=').map_or(arg.as_str(), |(name, _)| name);
        if valued_option(arg, valued).is_some() {
            if args.next().is_none() {
                bail!("{command}: `{arg}` has no value");
            }
        } else if valued_option(name, valued).is_none()
            && !flags.contains(&arg.as_str())
            && !EVERYWHERE.contains(&arg.as_str())
            && arg != "--xml-entities"
        {
            bail!("{command} has no option `{arg}`");
        }
    }
    Ok(())
}

fn load_model(model: Option<Model>, opts: &Opts) -> Result<Model> {
    if let Some(mut m) = model {
        common_args(opts).apply(&mut m)?;
        return Ok(m);
    }
    // A standalone `sssom:` call takes its ontology from a file or, as CL does
    // when it builds `zfa.sssom.tsv`, straight from an IRI
    // (`sssom:xref-extract -I http://…/zfa.owl`). Either way the import closure is
    // resolved as it is for every other command, honouring `--catalog`.
    let common = common_args(opts);
    if let Some(iri) = opts.one("input_iri") {
        let mut m = crate::io::load_iri(iri, None)?;
        common.apply_catalog(&mut m, None)?;
        common.apply(&mut m)?;
        return Ok(m);
    }
    let input = opts
        .one("input")
        .context("sssom: no piped ontology and no --input given")?;
    let path = Path::new(input);
    let mut m = crate::io::load_with(path, None)?;
    common.apply_catalog(&mut m, Some(path))?;
    common.apply(&mut m)?;
    Ok(m)
}

// ─────────────────────────────── prefix maps ────────────────────────────────

/// The prefixes every mapping set has without declaring them, and in front of them the ones a
/// CURIE on the command line is read with.
fn rule_prefixes(model: &Model) -> Prefixes {
    let mut prefixes = Prefixes::builtin();
    prefixes.extend(&model.context.entries().into_iter().collect());
    prefixes
}

/// The mapping set in a file, whose header is in `metadata` where that is given.
fn read_set(file: &str, metadata: Option<&str>) -> Result<Set> {
    read::file(file, metadata, &read::Options::default())
}

// ───────────────────────────────── xref-extract ─────────────────────────────

fn lit_text(l: &Literal<Str>) -> String {
    match l {
        Literal::Simple { literal } => literal.clone(),
        Literal::Language { literal, .. } => literal.clone(),
        Literal::Datatype { literal, .. } => literal.clone(),
    }
}

/// Build a prefix→predicate map (the predicate by its IRI) from the ontology's `treat-xrefs-as-*` header
/// annotations: each tag names a prefix and fixes the mapping predicate an xref
/// to that prefix stands for.
fn treat_xrefs_predicates(model: &Model) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut put = |key: &str, val: &str, pred: &str| {
        if key.ends_with("genus-differentia") {
            // value is "PREFIX part_of NCBITaxon:X" → take the prefix.
            if let Some(pfx) = val.split_whitespace().next() {
                map.insert(pfx.to_string(), pred.to_string());
            }
        } else {
            map.insert(val.trim().to_string(), pred.to_string());
        }
    };
    for ac in model.ont.iter() {
        let Component::OntologyAnnotation(oa) = &ac.component else { continue };
        let prop = oa.0.ap.0.as_ref();
        let AnnotationValue::Literal(l) = &oa.0.av else { continue };
        let v = lit_text(l);
        match prop.strip_prefix(OIO) {
            Some("treat-xrefs-as-equivalent") => put(prop, &v, "http://www.w3.org/2004/02/skos/core#exactMatch"),
            Some("treat-xrefs-as-is_a") => put(prop, &v, "http://www.w3.org/2004/02/skos/core#broadMatch"),
            Some("treat-xrefs-as-has-subclass") => put(prop, &v, "http://www.w3.org/2004/02/skos/core#narrowMatch"),
            Some("treat-xrefs-as-genus-differentia")
            | Some("treat-xrefs-as-reverse-genus-differentia") => {
                put(
                    "treat-xrefs-as-genus-differentia",
                    &v,
                    "https://w3id.org/semapv/vocab/crossSpeciesExactMatch",
                )
            }
            _ => {}
        }
    }
    map
}

fn ontology_iri(model: &Model) -> Option<String> {
    model.ont.iter().find_map(|ac| match &ac.component {
        Component::OntologyID(id) => id.iri.as_ref().map(|i| i.as_ref().to_string()),
        _ => None,
    })
}

/// An ontology annotation's value as an IRI, for the set-level metadata.
fn ontology_annotation_iri(model: &Model, prop: &str) -> Option<String> {
    model.ont.iter().find_map(|ac| match &ac.component {
        Component::OntologyAnnotation(oa) if oa.0.ap.0.as_ref() == prop => match &oa.0.av {
            AnnotationValue::IRI(i) => Some(i.as_ref().to_string()),
            AnnotationValue::Literal(l) => Some(lit_text(l)),
            _ => None,
        },
        _ => None,
    })
}

const XREF_EXTRACT_VALUED: &[(&str, &[&str])] = &[
    ("mapping_file", &["--mapping-file"]),
    ("output", &["-o", "--output"]),
    ("map_pred", &["--map-prefix-to-predicate"]),
    ("metadata", &["--metadata"]),
    ("set_id", &["--set-id"]),
    ("set_license", &["--set-license"]),
];
const XREF_EXTRACT_FLAGS: &[&str] = &[
    "--add-pubdate",
    "--all-xrefs",
    "--append",
    "--drop-duplicates",
    "--ignore-treat-xrefs",
    "--include-obsoletes",
    "--permissive",
    "--replace",
];

fn xref_extract(model: Option<Model>, args: &[String]) -> Result<()> {
    refuse_unknown_options("sssom:xref-extract", args, XREF_EXTRACT_VALUED, XREF_EXTRACT_FLAGS)?;
    let opts = parse_opts(args, XREF_EXTRACT_VALUED);
    let started = std::time::Instant::now();
    let model = load_model(model, &opts)?;
    // `-v` lowers the console's log level to warnings, so the duplicates this
    // drops are reported, and so is how long the command took.
    let verbose = args.iter().any(|a| matches!(a.as_str(), "-v" | "-vv" | "-vvv" | "--verbose"));
    let dest = opts.one("mapping_file").or_else(|| opts.one("output"));

    // The set the mappings go into: the one in the file, whole (`--append`) or without
    // its mappings (`--replace`), the one a metadata file describes, or a new one.
    let metadata = opts.one("metadata");
    let mut set = if opts.has("append") || opts.has("replace") {
        let file = dest.context("sssom:xref-extract: --append and --replace name the set by --mapping-file")?;
        // It is a table, whatever its name.
        let table = read::Options { format: Some(read::Format::Tsv), ..Default::default() };
        let mut set = read::file(file, metadata, &table)?;
        if opts.has("replace") {
            set.mappings.clear();
        }
        // How many mappings an entity has is another number with those that come to them.
        for mapping in &mut set.mappings {
            mapping.set("mapping_cardinality", None);
        }
        set
    } else if let Some(metadata) = metadata {
        read::header(metadata, &read::Options { checked: read::Checked::Nothing, ..Default::default() })?
    } else {
        Set::default()
    };
    if opts.has("add-pubdate") {
        set.set_text("publication_date", &crate::plan::today());
    }

    // The prefixes the command line has, and those of the set the mappings go into.
    let mut prefixes: Prefixes = model.context.entries().into_iter().collect();
    prefixes.extend(&set.prefixes);

    // prefix → predicate map from treat-xrefs-as-* plus --map-prefix-to-predicate.
    //
    // `--ignore-treat-xrefs` drops the ontology's own `treat-xrefs-as-*` tags, so
    // only the prefixes named on the command line yield mappings. That is how a
    // caller extracts one ontology's cross-references to a single target: ZFA
    // declares `treat-xrefs-as-equivalent` for TAO, CARO and VSAO, and asking for
    // `CL` alone means the other three prefixes contribute nothing.
    let mut pred_map = if opts.has("ignore-treat-xrefs") {
        std::collections::BTreeMap::new()
    } else {
        treat_xrefs_predicates(&model)
    };
    for spec in opts.many("map_pred") {
        let Some((prefix, predicate)) = spec.split_once(' ') else {
            bail!("sssom:xref-extract: `{spec}` is no prefix and the predicate for it, as `CL skos:exactMatch` is");
        };
        pred_map.insert(prefix.to_string(), predicate.trim().to_string());
    }
    let which = Extracted {
        all: opts.has("all-xrefs"),
        of_obsoletes: opts.has("include-obsoletes"),
        of_unknown_prefixes: opts.has("permissive"),
    };
    let found = xref_mappings(&model, &prefixes, &pred_map, which);
    // Each is there once, whether the set had it or the ontology says it twice.
    set.mappings.extend(found.mappings);
    set.mappings.sort_by(Mapping::order);
    set.mappings.dedup();

    // `mapping_cardinality` is what `--drop-duplicates` decides by, so it is
    // computed only when that option is given — and then it stays on the rows it
    // kept, giving the set a sixth column. UBERON's `uberon-local.sssom.tsv` asks
    // for the de-duplication and carries it; uPheno's `uberon.sssom.tsv` does not,
    // and came out with six columns against five.
    //
    // Computed BEFORE the de-duplication, so the cardinality describes the
    // mappings the ontology asserts rather than the ones that survive it.
    // UBERON:0006376 xrefs both `EMAPA:29671` and `MA:0002628`, so it is `1:n` —
    // and stays `1:n` on the one row that survives.
    if opts.has("drop-duplicates") {
        let all: Vec<usize> = (0..set.mappings.len()).collect();
        Set::fill_cardinality(&mut set.mappings, &all, &[]);
        set.mappings.retain(|mapping| !matches!(mapping.text("mapping_cardinality"), Some("n:1" | "n:n")));
        if verbose {
            report_dropped_duplicates(&found.identities);
        }
    }

    // Set-level metadata: what the command line says, else what the set already does,
    // else what the ontology says about itself.
    if let Some(id) = opts.one("set_id") {
        set.set_text("mapping_set_id", id);
    } else if let (Some(iri), None) = (ontology_iri(&model), set.text("mapping_set_id")) {
        set.set_text("mapping_set_id", &format!("{}/mappings.sssom.tsv", iri.strip_suffix(".owl").unwrap_or(&iri)));
    }
    if let Some(license) = opts.one("set_license") {
        set.set_text("license", license);
    } else if set.text("license").is_none() {
        if let Some(license) = ontology_annotation_iri(&model, "http://purl.org/dc/terms/license") {
            set.set_text("license", &license);
        }
    }

    // A table names its terms by CURIEs, and declares the prefixes of what is written: one
    // whose every cross-reference was dropped as a duplicate is not declared.
    set.prefixes.extend(&found.prefixes);
    let extracted = set.mappings.len();
    let tsv = write::table(set, &write::Options::default(), Default::default());
    match dest {
        Some(path) => {
            if let Some(parent) = Path::new(path).parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).ok();
            }
            std::fs::write(path, tsv).with_context(|| format!("writing {path}"))?;
        }
        None => print!("{tsv}"),
    }
    eprintln!("sssom:xref-extract: extracted {extracted} mapping(s)");
    if verbose {
        let ms_elapsed = started.elapsed().as_millis() as f64 / 1000.0;
        let mut secs = format!("{ms_elapsed}");
        if !secs.contains('.') {
            secs.push_str(".0");
        }
        crate::cmd::reason::log_warn("org.obolibrary.robot.CommandManager", &format!("Subcommand Timing: sssom:xref-extract took {secs} seconds"));
    }
    Ok(())
}

/// The hash of an extracted mapping as a record of its forty-nine fields, of
/// which an extracted mapping sets six: a null field counts 43, a set one its
/// string hash, folded in field order with 59.
fn mapping_record_hash(m: &Mapping) -> i32 {
    let hash = |slot: &str| m.text(slot).map(crate::owlapi_hash::java_string_hash);
    let mut fields: [Option<i32>; 49] = [None; 49];
    fields[3] = hash("subject_id");
    fields[4] = hash("subject_label");
    fields[6] = hash("predicate_id");
    fields[9] = hash("object_id");
    fields[12] = hash("mapping_justification");
    fields[21] = hash("subject_source");
    fields.iter().fold(1i32, |r, f| r.wrapping_mul(59).wrapping_add(f.unwrap_or(43)))
}

/// The warnings for the cross-references `--drop-duplicates` drops: one per
/// cross-reference that several classes claim, naming them. The mappings stand
/// in the order of the set of every extracted mapping, keyed by its record
/// hash; the cross-references in the order of the table keyed by their names.
fn report_dropped_duplicates(identities: &[(i32, String, String)]) {
    let spread = |h: i32| {
        let h = h as u32;
        (h ^ (h >> 16)) as usize
    };
    let mut claims: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (_, s, o) in identities {
        claims.entry(o.as_str()).or_default().insert(s.as_str());
    }
    let cap = crate::owlapi_hash::java_hashset_capacity(identities.len());
    let mut order: Vec<usize> = (0..identities.len()).collect();
    order.sort_by_key(|&i| spread(identities[i].0) & (cap - 1));
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for i in order {
        let (_, s, o) = &identities[i];
        if claims.get(o.as_str()).is_none_or(|c| c.len() < 2) {
            continue;
        }
        match groups.iter_mut().find(|(k, _)| *k == o.as_str()) {
            Some((_, v)) => v.push(s.as_str()),
            None => groups.push((o.as_str(), vec![s.as_str()])),
        }
    }
    let key_cap = crate::owlapi_hash::java_hashset_capacity(groups.len());
    let mut keys: Vec<usize> = (0..groups.len()).collect();
    keys.sort_by_key(|&k| spread(crate::owlapi_hash::java_string_hash(groups[k].0)) & (key_cap - 1));
    for k in keys {
        let (object, subjects) = &groups[k];
        crate::cmd::reason::log_warn(
            "org.incenp.obofoundry.sssom.robot.XrefExtractCommand",
            &format!("Cross-reference ignored: {object} mapped to {}", subjects.join(", ")),
        );
    }
}

/// Which cross-references `sssom:xref-extract` takes for mappings, beyond those whose
/// prefix has a predicate, of classes that are in use.
#[derive(Default)]
struct Extracted {
    all: bool,
    of_obsoletes: bool,
    of_unknown_prefixes: bool,
}

/// The mappings an ontology's cross-references are.
struct Found {
    /// Each with its entities by their IRIs, but for a predicate the command line gives
    /// and a cross-reference of an unknown prefix, which are as they are written.
    mappings: Vec<Mapping>,
    /// The prefixes their subjects, predicates and objects have.
    prefixes: Prefixes,
    /// What identifies each to the warnings: its hash as a record of the mapping's fields,
    /// and its subject and object identifiers.
    identities: Vec<(i32, String, String)>,
}

/// The mappings the ontology's cross-references are. A cross-reference is one if
/// `pred_map` has a predicate for its prefix.
///
/// Only CLASSES yield mappings. An `xref:` on a Typedef is a cross-reference of
/// the relation, not a term mapping, and extracting them added 35 rows to
/// UBERON's `uberon-local.sssom.tsv` that the reference does not have — every
/// one of them a self-mapping (`BSPO:0000096 → BSPO:0000096`) from a property
/// whose stanza xrefs itself, and between them the only reason the file
/// declared a `BSPO:` prefix at all.
/// …and only the classes and assertions the INPUT ontology itself carries.
/// An import is loaded (the catalog resolves it, and the labels come from it)
/// but its content is not this ontology's cross-references: extracting over
/// the closure gave CL's local set 14,838 UBERON rows and a curie map naming
/// prefixes CL never cross-references.
fn xref_mappings(
    model: &Model,
    prefixes: &Prefixes,
    pred_map: &BTreeMap<String, String>,
    which: Extracted,
) -> Found {
    let (labels, obsolete) = (labels_for_sets(model), deprecated(model.ont.iter()));
    let root = |ac: &AnnotatedComponent<Str>| !model.imported_components.contains(ac);
    let classes: HashSet<String> = model
        .ont
        .iter()
        .filter(|ac| root(ac))
        .filter_map(|ac| match &ac.component {
            Component::DeclareClass(d) => Some(d.0 .0.as_ref().to_string()),
            _ => None,
        })
        .collect();

    let by_length = Namespaces::of(prefixes);
    let source_iri = ontology_iri(model);
    let mut found = Found { mappings: Vec::new(), prefixes: Prefixes::default(), identities: Vec::new() };

    for ac in model.ont.iter() {
        if !root(ac) {
            continue;
        }
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        if aa.ann.ap.0.as_ref() != HAS_DBXREF {
            continue;
        }
        let AnnotationSubject::IRI(subj) = &aa.subject else { continue };
        let subject_iri = subj.as_ref().to_string();
        if !classes.contains(&subject_iri) {
            continue;
        }
        if !which.of_obsoletes && obsolete.contains(&subject_iri) {
            continue;
        }
        let AnnotationValue::Literal(lit) = &aa.ann.av else { continue };
        let xref = lit_text(lit);
        let Some((prefix, local)) = xref.split_once(':') else { continue };
        let namespace = prefixes.get(prefix);
        let predicate = pred_map.get(prefix).cloned().or_else(|| which.all.then(|| HAS_DBXREF.to_string()));
        let (true, Some(predicate)) = (namespace.is_some() || which.of_unknown_prefixes, predicate) else { continue };
        let object = namespace.map_or_else(|| xref.clone(), |ns| format!("{ns}{local}"));
        let subject = by_length.split(&subject_iri);
        let named = [Some(prefix), subject.map(|(prefix, _)| prefix), which.all.then_some("oboInOwl")];
        for prefix in named.into_iter().flatten() {
            if let Some(namespace) = prefixes.get(prefix) {
                found.prefixes.set(prefix, namespace);
            }
        }
        let mut m = Mapping::default();
        m.set_text("subject_id", &subject_iri);
        if let Some(label) = labels.get(subject_iri.as_str()) {
            m.set_text("subject_label", label);
        }
        m.set_text("predicate_id", &predicate);
        m.set_text("object_id", &object);
        m.set_text("mapping_justification", "https://w3id.org/semapv/vocab/UnspecifiedMatching");
        // Every row's subject comes from this ontology; the writer condenses the
        // shared value into the set's `subject_source`, so a set with no rows
        // states none.
        if let Some(source) = &source_iri {
            m.set_text("subject_source", source);
        }
        found.identities.push((mapping_record_hash(&m), by_length.shorten(&subject_iri), xref.clone()));
        found.mappings.push(m);
    }
    found
}

// ───────────────────────────── SSSOM/T inject ───────────────────────────────

/// The options of `sssom:inject` that take a value, and those that take none.
const INJECT_VALUED: &[(&str, &[&str])] = &[
    ("output", &["-o", "--output"]),
    ("sssom", &["-s", "--sssom"]),
    ("sssom_metadata", &["--sssom-metadata"]),
    ("ruleset", &["--ruleset"]),
    ("dispatch", &["--dispatch-table"]),
    ("include", &["--include-rule"]),
    ("exclude", &["--exclude-rule"]),
    ("only_subject_in", &["--only-subject-in"]),
    ("only_object_in", &["--only-object-in"]),
    ("cross_species", &["--cross-species"]),
    ("format", &["--format"]),
    ("bridge_file", &["--bridge-file"]),
    ("bridge_iri", &["--bridge-iri"]),
    ("bridge_format", &["--bridge-format"]),
    ("reasoner", &["-r", "--reasoner"]),
    // The release version a dispatch table's `%date` expands to. Unset, it is the date
    // this run happens on, which is what a repo releasing under its build date means by it.
    ("version", &["--version"]),
];
const INJECT_FLAGS: &[&str] = &[
    "--check-object",
    "--check-subject",
    "--create",
    "--direct",
    "--drop-duplicate-objects",
    "--drop-duplicate-subjects",
    "--error-on-unshortenable-iris",
    "--extract",
    "--hasdbxref",
    "--invert",
    "--no-default-prefixes",
    "--no-merge",
    "--use-input-prefix-map",
];

/// Apply `sssom:inject` and return the ontology it leaves in flight: the input
/// with the generated axioms in it, or without them under `--no-merge`. A bridge
/// file, dispatched files and the output are written on the way. Where no command
/// follows (`goes_on`) and it has no output, the axioms go nowhere but those files.
pub fn inject(model: Option<Model>, args: &[String], goes_on: bool) -> Result<Model> {
    refuse_unknown_options("sssom:inject", args, INJECT_VALUED, INJECT_FLAGS)?;
    let opts = parse_opts(args, INJECT_VALUED);
    // `--create`: the axioms go into an ontology of their own, which starts with
    // nothing in it and no prefixes but the ones its axioms turn out to need.
    let model = if opts.has("create") {
        let mut fresh = Model::new();
        fresh.new_document_format();
        fresh.plain_literals_typed = true;
        common_args(&opts).apply(&mut fresh)?;
        fresh
    } else {
        load_model(model, &opts)?
    };

    // The mapping sets as one: what the first says of itself is what the mappings of them all
    // are then a set of, and the prefixes of another are for its own CURIEs.
    let direct = opts.has("direct");
    let mut sets = opts.many("sssom").iter().map(|file| read_set(file, opts.one("sssom_metadata"))).collect::<Result<Vec<_>>>()?;
    if opts.has("extract") {
        sets.push(cross_references(&model));
    }
    let mut sets = sets.into_iter();
    let mut set = sets.next().context("sssom:inject: no mapping set: give one with --sssom, or --extract")?;
    set.mappings.extend(sets.flat_map(|other| other.mappings));

    // The prefixes the rules are read by, and shorten an IRI with: the ones every set
    // has, those of the command line's prefix map, the first set's where asked for, and
    // the ruleset's own, a later one of a name in place of an earlier.
    let mut prefixes = if opts.has("no-default-prefixes") { Prefixes::builtin() } else { rule_prefixes(&model) };
    if opts.has("use-input-prefix-map") {
        prefixes.extend(&set.prefixes);
    }
    let ontology = InFlight::new(&model);
    let mut rules = Rules::new(&prefixes, Some(&ontology as &dyn Ontology));
    if let Some(path) = opts.one("ruleset") {
        if let Some(reasoner) = opts.one("reasoner") {
            crate::cmd::reason::ReasonerKind::parse(reasoner)?;
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("reading ruleset {path}"))?;
        rules.read(&text).with_context(|| format!("the ruleset {path}"))?;
    }
    rules.begin_with(option_rules(&opts, &rules, &ontology)?);
    // A run of the rules of some tags leaves out every other, and the options' too; one
    // without the rules of some tags is asked for where no such run is.
    let (include, exclude) = (opts.many("include"), opts.many("exclude"));
    rules.retain(|tags| match include.is_empty() {
        true => !tags.iter().any(|t| exclude.contains(t)),
        false => tags.iter().any(|t| include.contains(t)),
    });

    let all: Vec<usize> = (0..set.mappings.len()).collect();
    Set::fill_cardinality(&mut set.mappings, &all, &[]);
    // The axioms by the tag of their rule, those of a rule with none under the empty one.
    let mut out: BTreeMap<String, Vec<AnnotatedComponent<Str>>> = BTreeMap::new();
    let axioms = Axioms::new(&ontology, &rules);
    rules.run(std::mem::take(&mut set.mappings), |axiom, tags, mappings, at| {
        let made = axioms.of(axiom, &mappings[at])?;
        match tags {
            [] => out.entry(String::new()).or_default().extend(made),
            tags => {
                for tag in tags {
                    out.entry(tag.clone()).or_default().extend(made.iter().cloned());
                }
            }
        }
        Ok(())
    })?;
    if opts.has("error-on-unshortenable-iris") {
        let iris = rules.names().namespaces.unshortened();
        if !iris.is_empty() {
            bail!("{} IRI(s) that no declared prefix shortens: {}", iris.len(), iris.join(", "));
        }
    }

    // `--bridge-file` writes the generated axioms as a standalone ontology, the
    // way `--dispatch-table` does per tag but into one file. UBERON's mappings
    // component is exactly this: `--no-merge --bridge-file components/mappings.owl
    // --bridge-iri …/components/mappings.owl`.
    if let Some(bridge) = opts.one("bridge_file") {
        let build = horned_owl::model::Build::new();
        // A bridge is a NEW document, not one read from a file, so it declares only what
        // its own axioms use: the structural namespaces and those of its properties. The
        // prefixes of the ruleset are for reading the ruleset.
        let mut m = Model::new();
        m.new_document_format();
        m.plain_literals_typed = true;
        for (_, axs) in out.iter() {
            for ax in axs {
                m.ont.insert(ax.clone());
            }
        }
        if let Some(iri) = opts.one("bridge_iri") {
            m.ont.insert(Component::OntologyID(horned_owl::model::OntologyID {
                iri: Some(build.iri(iri)),
                viri: None,
            }));
        }
        let format = opts.one("bridge_format").map(crate::io::Format::from_name).transpose()?;
        write_bridge(&mut m, Path::new(bridge), format, &model)?;
    }

    if let Some(dispatch) = opts.one("dispatch") {
        let table = parse_dispatch(&std::fs::read_to_string(dispatch)
            .with_context(|| format!("reading dispatch table {dispatch}"))?);
        let dir = Path::new(dispatch).parent().unwrap_or(Path::new(".")).to_path_buf();
        // The version this run stamps into `%date`. A date is a run input, so it
        // is read here once and handed to the writer rather than reached for
        // inside it.
        let version = opts
            .one("version")
            .map(str::to_string)
            .unwrap_or_else(crate::plan::today);
        write_dispatched(&axioms, &out, &table, &dir, &version, &model)?;
    }
    // `--no-merge`: the generated axioms do NOT go into the in-flight ontology.
    // With it, a `-o` writes the input back unchanged; without it, `-o` writes the
    // input plus the axioms.
    if opts.has("no-merge") {
        out.clear();
    }
    drop((axioms, rules));
    if !goes_on && opts.one("output").is_none() {
        return Ok(model);
    }
    // The generated axioms go INTO the ontology in flight: what comes out is the
    // input plus those axioms.
    let mut m = model;
    let generated = out.iter().any(|(_, axs)| !axs.is_empty());
    let made: Vec<_> = out.into_values().flatten().collect();
    let mut held = crate::identity::Held::beside(&m.ont, &made);
    for axiom in made {
        // A string a rule makes is an `xsd:string`, whatever those of the document are.
        let axiom = match m.plain_literals_typed {
            true => axiom,
            false => crate::strings::typed(&axiom).into_owned(),
        };
        held.insert(&mut m.ont, axiom);
    }
    // A mapping set exported as an ontology is that set: its id is the ontology's
    // IRI and what it says of itself annotates the ontology.
    if generated && direct && opts.has("create") {
        describe_as(&set, &mut m);
    }
    save_output(&mut m, &opts)?;
    Ok(m)
}

/// The rules the options of `sssom:inject` stand for, in the order they run: all of them
/// before the ruleset's, and read by the same prefixes.
fn option_rules<'a>(
    opts: &Opts,
    rules: &Rules<'a, Axiom<'a>>,
    ontology: &'a InFlight<'a>,
) -> Result<Vec<(Filter<'a>, First<Axiom<'a>>)>> {
    let names = rules.names();
    let entity = |written: &str, option: &str| {
        let mut undeclared = BTreeSet::new();
        let iri = names.prefixes.expand(written, &mut undeclared);
        match undeclared.first() {
            _ if !written.contains(':') => bail!("{option}: `{written}` is no CURIE"),
            Some(prefix) => bail!("{option}: Undeclared prefix: {prefix}"),
            None => Ok(iri),
        }
    };
    let slot = |name: &str| Of::Mapping.slot(name).map(|(at, _)| at).expect("a mapping has the slot");
    let mut first = Vec::new();
    if opts.has("invert") {
        first.push((Filter::All, First::Invert));
    }
    for (option, name) in [("only_subject_in", "subject_id"), ("only_object_in", "object_id")] {
        if let Some(prefix) = opts.one(option) {
            let text = entity(prefix, &format!("--{}", option.replace('_', "-")))?;
            first.push((Filter::Text { slot: slot(name), text, begins: true }.not(), First::Stop));
        }
    }
    // A side is there if the ontology has a class of its IRI that is not deprecated.
    for (option, name) in [("check-subject", "%{subject_id}"), ("check-object", "%{object_id}")] {
        if opts.has(option) {
            let side = || Format::parse(name, names);
            let class = Format::parse("http://www.w3.org/2002/07/owl#Class", names)?;
            let is_class = Filter::IsA { entity: side()?, parent: class, among: None, ontology };
            first.push((is_class.and(Filter::Exists(side()?, ontology)).not(), First::Stop));
        }
    }
    if opts.has("drop-duplicate-subjects") {
        first.push((Filter::Cardinality(vec!["1:n", "n:n"]), First::Stop));
    }
    if opts.has("drop-duplicate-objects") {
        first.push((Filter::Cardinality(vec!["n:1", "n:n"]), First::Stop));
    }
    if let Some(given) = opts.one("cross_species") {
        let (taxon, label) = given.split_once(',').map_or((given, None), |(taxon, label)| (taxon, Some(label)));
        let text = "https://w3id.org/semapv/vocab/crossSpeciesExactMatch".to_string();
        let is_cross_species = Filter::Text { slot: slot("predicate_id"), text, begins: false };
        let taxon = entity(taxon, "--cross-species")?;
        first.push((is_cross_species, First::Make(Axiom::CrossSpecies { taxon, label: label.map(str::to_string) })));
    }
    if opts.has("direct") {
        first.push((Filter::All, First::Make(Axiom::Direct(Annots::of_direct()))));
    }
    if opts.has("hasdbxref") {
        let annotate = Axiom::Annotation {
            entity: Format::parse("%{subject_id}", names)?,
            property: Format::parse(HAS_DBXREF, names)?,
            value: Format::parse("%{object_id|short}", names)?,
            kind: ValueKind::Text,
            annots: Annots::default(),
        };
        first.push((Filter::All, First::Make(annotate)));
    }
    Ok(first)
}

/// The mappings that the ontology's own cross-references are, as
/// `sssom:xref-extract` finds them with none of its options.
fn cross_references(model: &Model) -> Set {
    let prefixes: Prefixes = model.context.entries().into_iter().collect();
    let found = xref_mappings(model, &prefixes, &treat_xrefs_predicates(model), Extracted::default());
    Set { prefixes: found.prefixes, mappings: found.mappings, ..Set::default() }
}

// ───────────────────────── dispatch table parser ────────────────────────────

#[derive(Debug, Default, Clone)]
struct DispatchEntry {
    file: Option<String>,
    ontology_iri: Option<String>,
    ontology_version: Option<String>,
    add_axioms: Vec<String>,
    annotations: Vec<(String, String)>, // (dc property local, value)
}

#[derive(Debug, Default)]
struct DispatchTable {
    defaults: DispatchEntry,
    entries: BTreeMap<String, DispatchEntry>,
}

fn parse_dispatch(text: &str) -> DispatchTable {
    let mut table = DispatchTable::default();
    let mut cur_key: Option<String> = None;
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some(name) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            cur_key = Some(name.to_string());
            if name != "__default" {
                table.entries.entry(name.to_string()).or_default();
            }
            continue;
        }
        let Some((k, v)) = l.split_once(':') else { continue };
        let (k, v) = (k.trim(), v.trim().to_string());
        let entry = match cur_key.as_deref() {
            Some("__default") | None => &mut table.defaults,
            Some(key) => table.entries.get_mut(key).unwrap(),
        };
        match k {
            "file" => entry.file = Some(v),
            "ontology-iri" => entry.ontology_iri = Some(v),
            "ontology-version" => entry.ontology_version = Some(v),
            "add-axiom" => entry.add_axioms.push(v),
            other if other.starts_with("dc-") => {
                entry.annotations.push((other[3..].to_string(), v));
            }
            _ => {}
        }
    }
    table
}

/// Write a bridge that mappings injected into `model` make. Where its syntax names entities in
/// comments, they have the labels `model` gives them.
fn write_bridge(bridge: &mut Model, path: &Path, format: Option<crate::io::Format>, model: &Model) -> Result<()> {
    if format.or(crate::io::Format::from_path(path).ok()) == Some(crate::io::Format::Functional) {
        crate::cmd::stand_beside(bridge, model);
    }
    match format {
        Some(format) => crate::io::save_as(bridge, path, format),
        None => crate::io::save(bridge, path),
    }
    .with_context(|| format!("writing bridge {}", path.display()))
}

fn write_dispatched(
    axioms: &Axioms,
    out: &BTreeMap<String, Vec<AnnotatedComponent<Str>>>,
    table: &DispatchTable,
    dir: &Path,
    version: &str,
    model: &Model,
) -> Result<()> {
    let build = horned_owl::model::Build::new();
    for (tag, axs) in out {
        if tag.is_empty() || axs.is_empty() {
            continue;
        }
        let Some(entry) = table.entries.get(tag) else { continue };
        let Some(file) = &entry.file else { continue };
        let mut m = Model::new();
        // A bridge is a NEW ontology, so it inherits no prefix map: it declares
        // the namespaces its own axioms use and nothing else. Left inheriting,
        // it wrote `dc`, `oboInOwl` and every other default binding into a file
        // that mentions two namespaces.
        m.new_document_format();
        m.plain_literals_typed = true;
        for ax in axs {
            m.ont.insert(ax.clone());
        }
        // `add-axiom: <Manchester>` entries (e.g. the taxon-constraint axiom that
        // makes a species bridge sound).
        for spec in &entry.add_axioms {
            m.ont.insert(axioms.written(spec)?);
        }
        // The dc-* directives are the bridge's own ontology annotations, under
        // `http://purl.org/dc/terms/`. They are the bridge's title, description and
        // credits, so a bridge that drops them is unattributed — and the
        // annotation properties they use have to be declared alongside them.
        for (local, value) in
            table.defaults.annotations.iter().chain(entry.annotations.iter())
        {
            let ap = build.annotation_property(format!("http://purl.org/dc/terms/{local}"));
            m.ont.insert(Component::OntologyAnnotation(horned_owl::model::OntologyAnnotation(
                horned_owl::model::Annotation {
                    ann: Default::default(),
                    ap: ap.clone(),
                    av: AnnotationValue::Literal(Literal::Simple { literal: value.clone() }),
                },
            )));
            m.ont.insert(Component::DeclareAnnotationProperty(
                horned_owl::model::DeclareAnnotationProperty(ap),
            ));
        }
        // Ontology IRI and version IRI. `%filename` is the output's stem and
        // `%date` the version this run stamps, so one pattern in the table's
        // `__default` section names every bridge.
        let stem = Path::new(file)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let expand = |pat: &String| -> String {
            pat.replace("%filename", &stem).replace("%date", version)
        };
        let iri_pat = entry.ontology_iri.as_ref().or(table.defaults.ontology_iri.as_ref());
        let viri_pat =
            entry.ontology_version.as_ref().or(table.defaults.ontology_version.as_ref());
        if let Some(pat) = iri_pat {
            let iri = expand(pat);
            if !iri.contains('%') {
                m.ont.insert(Component::OntologyID(horned_owl::model::OntologyID {
                    iri: Some(build.iri(iri.as_str())),
                    viri: viri_pat
                        .map(expand)
                        .filter(|v| !v.contains('%'))
                        .map(|v| build.iri(v.as_str())),
                }));
            }
        }
        // A bridge names only the prefixes its own axioms use. Carrying the whole
        // input's prefix map over writes ninety `xmlns:` declarations into a file
        // that mentions four namespaces.
        write_bridge(&mut m, &dir.join(file), None, model)?;
    }
    Ok(())
}
