//! SSSOM commands that act on the OWL ontology flowing through a command chain
//! (rather than on a standalone mapping set):
//!
//! - `sssom:xref-extract` — harvest `oboInOwl:hasDbXref` annotations into a SSSOM
//!   mapping set, written to `--mapping-file`.
//! - `sssom:inject` — generate OWL axioms from a mapping set, either by
//!   interpreting a SSSOM/T ruleset (the transformation language) or, with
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

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationProperty, AnnotationSubject,
    AnnotationValue, ClassExpression as CE, Component, Literal, MutableOntology,
    SubClassOf,
};

use super::filter::{Asked, Filter, Kind, Pattern};
use super::prefixes::PrefixMap;
use super::text::{Argument, Text, Value};
use super::{io as sio, MappingSet};
use crate::model::{Model, Str};

const OIO: &str = "http://www.geneontology.org/formats/oboInOwl#";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const HAS_DBXREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";
const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";

/// Dispatch a chained `sssom:<sub>` command over the in-flight ontology.
pub fn chain_step(model: Option<Model>, sub: &str, args: &[String]) -> Result<()> {
    match sub {
        "xref-extract" => xref_extract(model, args),
        "inject" => {
            let mut m = inject(model, args)?;
            let opts = parse_opts(args, INJECT_VALUED);
            // A dispatch table writes its own files and nothing else.
            if let (Some(o), None) = (opts.one("output"), opts.one("dispatch")) {
                match opts.one("format") {
                    Some(f) => crate::io::save_as(&mut m, Path::new(o), crate::io::Format::from_name(f)?)?,
                    None => crate::io::save(&mut m, Path::new(o))?,
                }
            }
            Ok(())
        }
        "rename" => {
            // Terminal `sssom:rename` with its own `-o`. (When followed by more
            // chain commands it is handled as a *producing* step in `run_chain`.)
            let mut m = rename(model, args)?;
            let opts = parse_opts(args, RENAME_VALUED);
            if let Some(o) = opts.one("output") {
                match opts.one("format") {
                    Some(f) => crate::io::save_as(&mut m, Path::new(o), crate::io::Format::from_name(f)?)?,
                    None => crate::io::save(&mut m, Path::new(o))?,
                }
            }
            Ok(())
        }
        other => bail!("sssom:{other} is not supported in a ROBOT chain"),
    }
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
            let prefixes = PrefixMap::new(rule_prefixes(&m));
            named.iter().map(|p| prefixes.expand(p).unwrap_or_else(|_| p.clone())).collect()
        }
    };
    let with_labels = opts.has("l") || opts.has("labels");
    let (mut renamed, mut labels) = (crate::cmd::rename::JavaMap::default(), HashMap::new());
    for f in opts.many("sssom") {
        for mapping in read_set(f, None)?.mappings {
            let slot = |name: &str| mapping.get(name).filter(|v| !v.is_empty()).cloned();
            let (Some(subject), Some(object)) = (slot("subject_id"), slot("object_id")) else { continue };
            if any || slot("predicate_id").is_some_and(|p| predicates.contains(&p)) {
                if let Some(label) = slot("object_label").filter(|_| with_labels) {
                    labels.insert(object.clone(), label);
                }
                renamed.put(&subject, &object);
            }
        }
    }
    crate::cmd::rename::rename_full(&mut m, &renamed, &labels, true)?;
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

/// The prefixes every mapping set has without declaring them.
pub(super) fn builtin_prefixes() -> impl Iterator<Item = (String, String)> {
    super::BUILTIN_PREFIXES.iter().map(|(name, namespace)| (name.to_string(), namespace.to_string()))
}

/// Those, and in front of them the ones a CURIE on the command line is read with.
fn rule_prefixes(model: &Model) -> Vec<(String, String)> {
    builtin_prefixes().chain(model.context.entries()).collect()
}

/// The mapping set in a file, as [`as_declared`] has it.
pub(super) fn read_set(file: &str, metadata: Option<&Path>) -> Result<MappingSet> {
    let path = Path::new(file);
    // A set is a table whatever its file is called, unless the name says another format.
    let named = path.extension().and_then(|e| e.to_str()).filter(|e| matches!(*e, "csv" | "json"));
    let mut set = sio::read_path(path, Some(named.unwrap_or("tsv")), metadata)
        .with_context(|| format!("reading mapping set {file}"))?;
    as_declared(&mut set).with_context(|| format!("reading mapping set {file}"))?;
    Ok(set)
}

/// Have a set say what it means by its own declarations: each entity it refers to by its
/// IRI, and the slots that the version it declares has.
pub(super) fn as_declared(set: &mut MappingSet) -> Result<()> {
    refer_by_iri(set)?;
    set.restrict_to_declared_version();
    Ok(())
}

/// Write each entity `set` refers to by its IRI. A set whose CURIEs have a prefix that it
/// does not declare is refused.
fn refer_by_iri(set: &mut MappingSet) -> Result<()> {
    let prefixes = PrefixMap::new(set.effective_prefixes());
    let mut undeclared = std::collections::BTreeSet::new();
    each_reference(set, |id| {
        prefixes.expand(id).unwrap_or_else(|prefix| {
            undeclared.insert(prefix);
            id.to_string()
        })
    });
    if !undeclared.is_empty() {
        bail!("prefixes that are not declared: {}", undeclared.into_iter().collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

/// Put `written` in the place of each reference to an entity, in the mappings of `set`
/// and in what it says of itself.
pub(super) fn each_reference(set: &mut MappingSet, mut written: impl FnMut(&str) -> String) {
    for (slot, cell) in set.mappings.iter_mut().flat_map(|m| m.iter_mut()) {
        if super::is_entity_reference(slot) && !cell.is_empty() {
            let references: Vec<String> = slot_values(slot, cell).iter().map(|id| written(id)).collect();
            *cell = references.join("|");
        }
    }
    for (_, value) in set.metadata.iter_mut().filter(|(slot, _)| super::is_entity_reference(slot)) {
        match value {
            serde_yaml::Value::String(id) => *id = written(id),
            serde_yaml::Value::Sequence(ids) => {
                for id in ids {
                    if let serde_yaml::Value::String(id) = id {
                        *id = written(id);
                    }
                }
            }
            _ => {}
        }
    }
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

/// Map IRI → first `rdfs:label`, and the set of entities carrying `owl:deprecated true`,
/// as `axioms` say. A label in no language is an entity's label before one in any.
pub(super) fn labels_and_obsoletes<'a>(
    axioms: impl Iterator<Item = &'a AnnotatedComponent<Str>>,
) -> (HashMap<String, String>, HashSet<String>) {
    let (mut labels, mut in_a_language) = (HashMap::new(), HashMap::new());
    let mut obsolete = HashSet::new();
    for ac in axioms {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        let AnnotationSubject::IRI(s) = &aa.subject else { continue };
        let prop = aa.ann.ap.0.as_ref();
        if prop == RDFS_LABEL {
            if let AnnotationValue::Literal(l) = &aa.ann.av {
                let of = match l {
                    Literal::Language { .. } => &mut in_a_language,
                    _ => &mut labels,
                };
                of.entry(s.as_ref().to_string()).or_insert_with(|| lit_text(l));
            }
        } else if prop == OWL_DEPRECATED && crate::model::asserts_deprecated(&aa.ann.av) {
            obsolete.insert(s.as_ref().to_string());
        }
    }
    for (entity, label) in in_a_language {
        labels.entry(entity).or_insert(label);
    }
    (labels, obsolete)
}

pub(super) fn ontology_iri(model: &Model) -> Option<String> {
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
    let metadata = opts.one("metadata").map(Path::new);
    let mut ms = if opts.has("append") || opts.has("replace") {
        let file = dest.context("sssom:xref-extract: --append and --replace name the set by --mapping-file")?;
        let mut set = read_set(file, metadata)?;
        if opts.has("replace") {
            set.mappings.clear();
        }
        set
    } else if let Some(metadata) = metadata {
        let text = std::fs::read_to_string(metadata).with_context(|| format!("reading {}", metadata.display()))?;
        let mut set = sio::read_metadata(&text).with_context(|| format!("reading {}", metadata.display()))?;
        refer_by_iri(&mut set).with_context(|| format!("reading {}", metadata.display()))?;
        set
    } else {
        MappingSet::new()
    };
    if opts.has("add-pubdate") {
        ms.metadata.insert("publication_date".into(), serde_yaml::Value::String(crate::plan::today()));
        ms.dates.insert("publication_date".into());
    }

    // The prefixes the command line has, and those of the set the mappings go into.
    let mut prefixes: BTreeMap<String, String> = model.context.entries().into_iter().collect();
    prefixes.extend(ms.curie_map.clone());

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
    // The rows stand in the order of their IRIs, which is why every `skos:` predicate
    // (`http://…`) precedes `semapv:crossSpeciesExactMatch` (`https://…`), and why one
    // `--map-prefix-to-predicate` gives by a CURIE follows both. A row with no label
    // stands where the label `null` would.
    ms.mappings.extend(found.mappings);
    ms.mappings.sort_by_cached_key(|m| {
        let cell = |slot: &str| m.get(slot).cloned();
        let label = cell("subject_label").unwrap_or_else(|| "null".to_string());
        (cell("subject_id"), label, cell("predicate_id"), cell("object_id"), cell("mapping_justification"))
    });
    ms.mappings.dedup();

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
        ms.set_mapping_cardinality();
        drop_duplicates(&mut ms);
        if verbose {
            report_dropped_duplicates(&found.identities);
        }
    }

    // Set-level metadata: what the command line says, else what the set already does,
    // else what the ontology says about itself.
    if let Some(id) = opts.one("set_id") {
        ms.metadata.insert("mapping_set_id".into(), serde_yaml::Value::String(id.to_string()));
    } else if let (Some(s), false) = (&ontology_iri(&model), ms.metadata.contains_key("mapping_set_id")) {
        let stem = s.strip_suffix(".owl").unwrap_or(s);
        ms.metadata.insert(
            "mapping_set_id".into(),
            serde_yaml::Value::String(format!("{stem}/mappings.sssom.tsv")),
        );
    }
    let of_ontology = || ontology_annotation_iri(&model, "http://purl.org/dc/terms/license");
    if let Some(license) = opts.one("set_license") {
        ms.metadata.insert("license".into(), serde_yaml::Value::String(license.to_string()));
    } else if let (false, Some(license)) = (ms.metadata.contains_key("license"), of_ontology()) {
        ms.metadata.insert("license".into(), serde_yaml::Value::String(license));
    }

    // A table names its terms by CURIEs. curie_map: the prefixes of what is written, so
    // one whose every cross-reference was dropped as a duplicate is not declared.
    ms.curie_map.extend(found.prefixes);
    let declared = PrefixMap::new(ms.effective_prefixes());
    each_reference(&mut ms, |id| declared.shorten(id));
    ms.prune_curie_map();
    ms.recompute_columns();

    let tsv = sio::write_table_styled(&ms, '\t', true, false, sio::MetaStyle::Java)?;
    match dest {
        Some(path) => {
            if let Some(parent) = Path::new(path).parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).ok();
            }
            std::fs::write(path, tsv).with_context(|| format!("writing {path}"))?;
        }
        None => print!("{tsv}"),
    }
    eprintln!("sssom:xref-extract: extracted {} mapping(s)", ms.mappings.len());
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
fn mapping_record_hash(m: &super::Mapping) -> i32 {
    let hash = |slot: &str| m.get(slot).map(|cell| crate::owlapi_hash::java_string_hash(cell));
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
    mappings: Vec<super::Mapping>,
    /// The prefixes their subjects, predicates and objects have.
    prefixes: BTreeMap<String, String>,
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
    prefixes: &BTreeMap<String, String>,
    pred_map: &BTreeMap<String, String>,
    which: Extracted,
) -> Found {
    let (labels, obsolete) = labels_and_obsoletes(model.ont.iter());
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

    let by_length = PrefixMap::new(prefixes.clone());
    let source_iri = ontology_iri(model);
    let mut found = Found { mappings: Vec::new(), prefixes: BTreeMap::new(), identities: Vec::new() };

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
            if let Some((prefix, namespace)) = prefixes.get_key_value(prefix) {
                found.prefixes.insert(prefix.clone(), namespace.clone());
            }
        }
        let mut m = super::Mapping::new();
        m.insert("subject_id".into(), subject_iri.clone());
        if let Some(l) = labels.get(&subject_iri) {
            m.insert("subject_label".into(), l.clone());
        }
        m.insert("predicate_id".into(), predicate);
        m.insert("object_id".into(), object);
        m.insert("mapping_justification".into(), "https://w3id.org/semapv/vocab/UnspecifiedMatching".into());
        // Every row's subject comes from this ontology; the writer condenses the
        // shared value into the set's `subject_source`, so a set with no rows
        // states none.
        if let Some(s) = &source_iri {
            m.insert("subject_source".into(), s.clone());
        }
        found.identities.push((mapping_record_hash(&m), by_length.shorten(&subject_iri), xref.clone()));
        found.mappings.push(m);
    }
    found
}

/// `--drop-duplicates`: drop mappings whose cardinality is many-to-one or
/// many-to-many (keep 1:1 and 1:n).
fn drop_duplicates(ms: &mut MappingSet) {
    // subject → #distinct objects, object → #distinct subjects.
    let mut by_subj: HashMap<&str, HashSet<&str>> = HashMap::new();
    let mut by_obj: HashMap<&str, HashSet<&str>> = HashMap::new();
    for m in &ms.mappings {
        let (Some(s), Some(o)) = (m.get("subject_id"), m.get("object_id")) else { continue };
        by_subj.entry(s).or_default().insert(o);
        by_obj.entry(o).or_default().insert(s);
    }
    let drop: Vec<bool> = ms
        .mappings
        .iter()
        .map(|m| {
            let (Some(s), Some(o)) = (m.get("subject_id"), m.get("object_id")) else {
                return false;
            };
            // object mapped by many subjects → many-to-one / many-to-many: drop.
            by_obj.get(o.as_str()).map(|set| set.len() > 1).unwrap_or(false)
                && by_subj.get(s.as_str()).map(|_| true).unwrap_or(false)
        })
        .collect();
    let mut i = 0;
    ms.mappings.retain(|_| {
        let keep = !drop[i];
        i += 1;
        keep
    });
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
/// file and dispatched files are written on the way; the caller writes `-o`.
pub fn inject(model: Option<Model>, args: &[String]) -> Result<Model> {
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

    // Load and concatenate the mapping sets.
    let direct = opts.has("direct");
    let mut ms = MappingSet::new();
    let mut parts = Vec::new();
    for f in opts.many("sssom") {
        parts.push(read_set(f, opts.one("sssom_metadata").map(Path::new))?);
    }
    if opts.has("extract") {
        parts.push(cross_references(&model));
    }
    if parts.is_empty() {
        bail!("sssom:inject: no mapping set: give one with --sssom, or --extract");
    }
    // What the first set declares and says of itself is what the mappings of them all are
    // then a set of; the prefixes of another are for its own CURIEs.
    let declared_by_set = parts[0].curie_map.clone();
    for (at, mut part) in parts.into_iter().enumerate() {
        // What a set says of all its mappings, each of them says.
        part.propagate();
        if at == 0 {
            ms.metadata = part.metadata;
        }
        ms.mappings.extend(part.mappings);
    }

    // The prefixes the rules are read by, and shorten an IRI with: the ones every set
    // has, those of the command line's prefix map, the first set's where asked for, and
    // the ruleset's own, a later one of a name in place of an earlier.
    let mut prefixes = match opts.has("no-default-prefixes") {
        true => builtin_prefixes().collect(),
        false => rule_prefixes(&model),
    };
    if opts.has("use-input-prefix-map") {
        prefixes.extend(declared_by_set);
    }
    let mut ruleset = match opts.one("ruleset") {
        Some(path) => {
            if let Some(reasoner) = opts.one("reasoner") {
                crate::cmd::reason::ReasonerKind::parse(reasoner)?;
            }
            let text = std::fs::read_to_string(path).with_context(|| format!("reading ruleset {path}"))?;
            parse_ruleset(&text, prefixes).with_context(|| format!("the ruleset {path}"))?
        }
        None => Ruleset { prefixes: PrefixMap::new(prefixes), ..Ruleset::default() },
    };
    if ruleset.rules.iter().any(|rule| matches!(rule.action, Action::Include)) {
        bail!("include() is for `sssom-cli`: sssom:inject makes axioms of each mapping its rules do not stop");
    }
    let mut rules = option_rules(&opts, &ruleset.prefixes)?;
    rules.append(&mut ruleset.rules);
    // A run of the rules of some tags leaves out every other, and the options' too; one
    // without the rules of some tags is asked for where no such run is.
    let (include, exclude) = (opts.many("include"), opts.many("exclude"));
    rules.retain(|rule| match include.is_empty() {
        true => !rule.tags.iter().any(|t| exclude.contains(t)),
        false => rule.tags.iter().any(|t| include.contains(t)),
    });

    ms.set_mapping_cardinality();
    let names = Names::new(&model, &ms, &ruleset);
    // Run the rules (the engine borrows the model; drop it before reusing `model`).
    let mut out = Engine::new(&model, &ruleset.prefixes, &names, &ruleset.defaults).run(&mut ms, &rules)?;
    if opts.has("error-on-unshortenable-iris") {
        let iris = ruleset.prefixes.unshortened();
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
        match opts.one("bridge_format") {
            Some(f) => crate::io::save_as(&mut m, Path::new(bridge), crate::io::Format::from_name(f)?),
            None => crate::io::save(&mut m, Path::new(bridge)),
        }
        .with_context(|| format!("writing bridge {bridge}"))?;
    }

    // `--no-merge`: the generated axioms do NOT go into the in-flight ontology.
    // With it, a `-o` writes the input back unchanged; without it, `-o` writes the
    // input plus the axioms.
    if opts.has("no-merge") {
        for (_, axs) in out.iter_mut() {
            axs.clear();
        }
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
        write_dispatched(&names, &mut out, &table, &dir, &version)?;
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
        describe_as(&ms, &mut m);
    }
    Ok(m)
}

/// Leave in `ms` what `rules` make of its mappings: those a rule includes, as they are
/// when it does, or every mapping where there is no rule.
///
/// The rules are read by `prefixes`, which their IRIs are shortened with too.
pub(super) fn transform(ms: &mut MappingSet, rules: &[String], prefixes: Vec<(String, String)>) -> Result<()> {
    if rules.is_empty() {
        return Ok(());
    }
    let mut every = Ruleset { prefixes: PrefixMap::new(prefixes.iter().cloned()), ..Ruleset::default() };
    for rule in rules {
        let read = parse_ruleset(rule, prefixes.clone()).with_context(|| format!("the rule `{rule}`"))?;
        for made in &read.rules {
            let of_ontology =
                matches!(made.action, Action::Annotate { .. } | Action::CreateAxiom { .. }) || made.filter.asks_ontology();
            if of_ontology {
                bail!("`{rule}`: a mapping set is transformed with no ontology to ask or to add to");
            }
        }
        every.rules.extend(read.rules);
        every.defaults.extend(read.defaults);
    }
    let none = Model::new();
    let names = Names::new(&none, &MappingSet::new(), &every);
    let mut engine = Engine::new(&none, &every.prefixes, &names, &every.defaults);
    engine.makes_axioms = false;
    engine.run(ms, &every.rules)?;
    ms.mappings = engine.included;
    Ok(())
}

/// The rules the options of `sssom:inject` stand for, in the order they run: all of them
/// before the ruleset's.
fn option_rules(opts: &Opts, prefixes: &PrefixMap) -> Result<Vec<Rule>> {
    let slot = |written: &str| Argument::parse(written, prefixes);
    let mut rules = Vec::new();
    let mut add = |filter: Filter, action: Action| rules.push(Rule { tags: Vec::new(), filter, counts: false, action });
    let except = |filter: Filter| Filter::Not(Box::new(filter));
    if opts.has("invert") {
        add(Filter::Always, Action::Invert);
    }
    for (option, name) in [("only_subject_in", "subject_id"), ("only_object_in", "object_id")] {
        if let Some(prefix) = opts.one(option) {
            let namespace = prefixes.entity(prefix).with_context(|| format!("--{}", option.replace('_', "-")))?;
            add(except(Filter::Is { slot: name, pattern: Pattern::Prefix(namespace) }), Action::Stop);
        }
    }
    // A side is there if the ontology has a class of its IRI that is not deprecated.
    for (option, name) in [("check-subject", "%{subject_id}"), ("check-object", "%{object_id}")] {
        if opts.has(option) {
            let class = Argument::Iri("http://www.w3.org/2002/07/owl#Class".to_string());
            let is_class = Filter::IsA { entity: slot(name)?, parent: class, kind: None };
            add(except(is_class.and(Filter::Exists(slot(name)?))), Action::Stop);
        }
    }
    let of = |subject: &str, object: &str| Filter::Cardinality(subject.to_string(), object.to_string());
    if opts.has("drop-duplicate-subjects") {
        add(of("*", "n"), Action::Stop);
    }
    if opts.has("drop-duplicate-objects") {
        add(of("n", "*"), Action::Stop);
    }
    if let Some(given) = opts.one("cross_species") {
        let (taxon, label) = given.split_once(',').map_or((given, None), |(taxon, label)| (taxon, Some(label)));
        let is_cross_species = Filter::Is {
            slot: "predicate_id",
            pattern: Pattern::Text("https://w3id.org/semapv/vocab/crossSpeciesExactMatch".to_string()),
        };
        let taxon = prefixes.entity(taxon).context("--cross-species")?;
        add(is_cross_species, Action::CrossSpecies { taxon, label: label.map(str::to_string) });
    }
    if opts.has("direct") {
        add(Filter::Always, Action::Direct);
    }
    if opts.has("hasdbxref") {
        let annotate = Action::Annotate {
            entity: slot("%{subject_id}")?,
            prop: Argument::Iri(HAS_DBXREF.to_string()),
            value: slot("%{object_id|short}")?,
            kind: ValueKind::Text,
            annots: Annots::default(),
        };
        add(Filter::Always, annotate);
    }
    Ok(rules)
}

/// The mappings that the ontology's own cross-references are, as
/// `sssom:xref-extract` finds them with none of its options.
fn cross_references(model: &Model) -> MappingSet {
    let prefixes: BTreeMap<String, String> = model.context.entries().into_iter().collect();
    let found = xref_mappings(model, &prefixes, &treat_xrefs_predicates(model), Extracted::default());
    MappingSet { curie_map: found.prefixes, mappings: found.mappings, ..MappingSet::new() }
}

// ─────────────────────── the direct translation of a mapping ───────────────────

/// Predicates a mapping asserts as an annotation on its subject, whatever the
/// ontology in flight says of them.
const ANNOTATION_PREDICATES: &[&str] = &[
    "http://www.geneontology.org/formats/oboInOwl#hasDbXref",
    "http://www.w3.org/2000/01/rdf-schema#seeAlso",
    "http://www.w3.org/2004/02/skos/core#exactMatch",
    "http://www.w3.org/2004/02/skos/core#closeMatch",
    "http://www.w3.org/2004/02/skos/core#relatedMatch",
    "http://www.w3.org/2004/02/skos/core#narrowMatch",
    "http://www.w3.org/2004/02/skos/core#broadMatch",
    "https://w3id.org/semapv/vocab/crossSpeciesExactMatch",
    "https://w3id.org/semapv/vocab/crossSpeciesCloseMatch",
    "https://w3id.org/semapv/vocab/crossSpeciesNarrowMatch",
    "https://w3id.org/semapv/vocab/crossSpeciesBroadMatch",
];

/// The namespaces the slot properties are written in.
const SLOT_PROPERTY_PREFIXES: [(&str, &str); 6] = [
    ("sssom", "https://w3id.org/sssom/"),
    ("dcterms", "http://purl.org/dc/terms/"),
    ("pav", "http://purl.org/pav/"),
    ("prov", "http://www.w3.org/ns/prov#"),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
    ("owl", "http://www.w3.org/2002/07/owl#"),
];

/// What an enumerated slot value is the name of.
fn enumerated_iri(value: &str) -> Option<&'static str> {
    Some(match value {
        "owl class" => "http://www.w3.org/2002/07/owl#Class",
        "owl object property" => "http://www.w3.org/2002/07/owl#ObjectProperty",
        "owl data property" => "http://www.w3.org/2002/07/owl#DatatypeProperty",
        "owl annotation property" => "http://www.w3.org/2002/07/owl#AnnotationProperty",
        "owl named individual" => "http://www.w3.org/2002/07/owl#NamedIndividual",
        "skos concept" => "http://www.w3.org/2004/02/skos/core#Concept",
        "rdfs resource" => "http://www.w3.org/2000/01/rdf-schema#Resource",
        "rdfs class" => "http://www.w3.org/2000/01/rdf-schema#Class",
        "rdfs literal" => "http://www.w3.org/2000/01/rdf-schema#Literal",
        "rdfs datatype" => "http://www.w3.org/2000/01/rdf-schema#Datatype",
        "rdf property" => "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property",
        "composed entity expression" => "https://w3id.org/sssom/ComposedEntityExpression",
        "Not" => "https://w3id.org/sssom/NegatedPredicate",
        _ => return None,
    })
}

/// The annotation property a slot is written with.
fn slot_property(slot: &str) -> String {
    let curie = super::slot_predicate(slot);
    match curie.split_once(':') {
        Some((p, local)) => match SLOT_PROPERTY_PREFIXES.iter().find(|(prefix, _)| *prefix == p) {
            Some((_, ns)) => format!("{ns}{local}"),
            None => curie,
        },
        None => curie,
    }
}

/// The values a mapping's cell holds: one, or for a multivalued slot those between its `|`s.
fn slot_values(slot: &str, cell: &str) -> Vec<String> {
    if super::MULTIVALUED_SLOTS.contains(&slot) {
        cell.split('|').map(|v| v.trim().to_string()).collect()
    } else {
        vec![cell.to_string()]
    }
}

/// A slot's value(s) as annotations: an entity reference is an IRI, a URI an
/// `xsd:anyURI`, a number an `xsd:double`, a date an `xsd:date`, anything else a
/// plain literal. A multivalued slot gives one annotation per value.
fn slot_annotations(slot: &str, values: &[String]) -> Vec<Annotation<Str>> {
    let build = horned_owl::model::Build::new();
    let property = build.annotation_property(slot_property(slot));
    let typed = |literal: String, datatype: &str| Literal::Datatype {
        literal,
        datatype_iri: build.iri(format!("http://www.w3.org/2001/XMLSchema#{datatype}")),
    };
    values
        .iter()
        .filter(|v| !v.is_empty())
        .map(|v| {
            let enumerated = matches!(slot, "subject_type" | "object_type" | "predicate_type" | "predicate_modifier");
            let av = if let Some(iri) = enumerated.then(|| enumerated_iri(v)).flatten() {
                AnnotationValue::IRI(build.iri(iri))
            } else if super::is_entity_reference(slot) {
                AnnotationValue::IRI(build.iri(v.as_str()))
            } else if super::URI_SLOTS.contains(&slot) {
                AnnotationValue::Literal(typed(v.clone(), "anyURI"))
            } else if super::NUMERIC_SLOTS.contains(&slot) {
                let text = v.parse::<f64>().map(crate::java_number::double_to_string).unwrap_or_else(|_| v.clone());
                AnnotationValue::Literal(typed(text, "double"))
            } else if matches!(slot, "mapping_date" | "publication_date" | "review_date") {
                AnnotationValue::Literal(typed(v.clone(), "date"))
            } else {
                AnnotationValue::Literal(Literal::Simple { literal: v.clone() })
            };
            Annotation { ann: Default::default(), ap: property.clone(), av }
        })
        .collect()
}

/// A mapping as the axiom the standard says it is, annotated with the mapping's
/// metadata.
///
/// What kind of axiom follows from the predicate: what the mapping says its
/// `predicate_type` is; else `owl:equivalentClass`, `rdfs:subClassOf`, their two
/// counterparts for properties and the [`ANNOTATION_PREDICATES`]; else what the ontology in
/// flight has the predicate as. An annotation property asserts `predicate(subject,
/// object)`, and so does a predicate that is none of these; an object property between two
/// classes says `subject ⊑ predicate some object`.
///
/// An `owl:equivalentClass` mapping states the object equivalent to ITSELF, not to
/// the subject, in the plugin ODK runs (sssom-java 1.10.0). That says nothing, and
/// no file the plugin writes carries it; what is left is that the object is
/// declared a class. The one trace this does not reproduce is in the functional
/// syntax written in the same run, which heads an empty section with the class's
/// name: a comment and three blank lines.
fn direct_axiom(m: &super::Mapping, ontology: &Ontology) -> Option<AnnotatedComponent<Str>> {
    use crate::sig::kind;
    use horned_owl::model::{
        EquivalentDataProperties, EquivalentObjectProperties, ObjectPropertyExpression as OPE,
        SubAnnotationPropertyOf, SubDataPropertyOf, SubObjectPropertyExpression, SubObjectPropertyOf,
    };
    let build = horned_owl::model::Build::new();
    let field = |slot: &str| m.get(slot).filter(|v| !v.is_empty());
    let (subject, predicate, object) = (field("subject_id")?, field("predicate_id")?, field("object_id")?);
    let asserts = || {
        Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(build.iri(subject.as_str())),
            ann: Annotation {
                ann: Default::default(),
                ap: build.annotation_property(predicate.as_str()),
                av: AnnotationValue::IRI(build.iri(object.as_str())),
            },
        })
    };
    let relates = || {
        Component::SubClassOf(SubClassOf {
            sub: CE::Class(build.class(subject.as_str())),
            sup: CE::ObjectSomeValuesFrom {
                ope: OPE::ObjectProperty(build.object_property(predicate.as_str())),
                bce: Box::new(CE::Class(build.class(object.as_str()))),
            },
        })
    };
    // What a side is: what the mapping says, else what the ontology has it as.
    const PROPERTIES: [(&str, u8); 3] = [
        ("owl object property", kind::OBJECT_PROPERTY),
        ("owl annotation property", kind::ANNOTATION_PROPERTY),
        ("owl data property", kind::DATA_PROPERTY),
    ];
    let stated = |slot: &str| field(slot).map(String::as_str);
    let property = |slot: &str, iri: &str| match stated(slot) {
        Some(stated) => PROPERTIES.iter().find(|(name, _)| *name == stated).map(|(_, kind)| *kind),
        None => PROPERTIES.iter().find(|(_, kind)| ontology.is(iri, *kind)).map(|(_, kind)| *kind),
    };
    let is_class = |slot: &str, iri: &str| match stated(slot) {
        Some(stated) => matches!(stated, "owl class" | "rdfs class" | "rdfs resource"),
        None => ontology.is(iri, kind::CLASS),
    };
    // The kind of property both sides are, where they are one.
    let of_properties = || {
        let subject = property("subject_type", subject)?;
        (property("object_type", object) == Some(subject)).then_some(subject)
    };
    let object_property = |iri: &str| OPE::ObjectProperty(build.object_property(iri));
    let by_vocabulary = match predicate.as_str() {
        "http://www.w3.org/2002/07/owl#equivalentClass" => {
            Some(Component::DeclareClass(horned_owl::model::DeclareClass(build.class(object.as_str()))))
        }
        "http://www.w3.org/2000/01/rdf-schema#subClassOf" => Some(Component::SubClassOf(SubClassOf {
            sub: CE::Class(build.class(subject.as_str())),
            sup: CE::Class(build.class(object.as_str())),
        })),
        "http://www.w3.org/2002/07/owl#equivalentProperty" => match of_properties() {
            Some(kind::OBJECT_PROPERTY) => Some(Component::EquivalentObjectProperties(EquivalentObjectProperties(
                [subject, object].map(|iri| object_property(iri)).to_vec(),
            ))),
            Some(kind::DATA_PROPERTY) => Some(Component::EquivalentDataProperties(EquivalentDataProperties(
                [subject, object].map(|iri| build.data_property(iri.as_str())).to_vec(),
            ))),
            _ => None,
        },
        "http://www.w3.org/2000/01/rdf-schema#subPropertyOf" => match of_properties() {
            Some(kind::OBJECT_PROPERTY) => Some(Component::SubObjectPropertyOf(SubObjectPropertyOf {
                sub: SubObjectPropertyExpression::ObjectPropertyExpression(object_property(subject)),
                sup: object_property(object),
            })),
            Some(kind::DATA_PROPERTY) => Some(Component::SubDataPropertyOf(SubDataPropertyOf {
                sub: build.data_property(subject.as_str()),
                sup: build.data_property(object.as_str()),
            })),
            Some(kind::ANNOTATION_PROPERTY) => Some(Component::SubAnnotationPropertyOf(SubAnnotationPropertyOf {
                sub: build.annotation_property(subject.as_str()),
                sup: build.annotation_property(object.as_str()),
            })),
            _ => None,
        },
        iri if ANNOTATION_PREDICATES.contains(&iri) => Some(asserts()),
        _ => None,
    };
    let component = match (stated("predicate_type"), by_vocabulary) {
        (Some("owl annotation property"), _) => asserts(),
        (Some("owl object property"), _) => relates(),
        (_, Some(axiom)) => axiom,
        _ if ontology.is(predicate, kind::ANNOTATION_PROPERTY) => asserts(),
        _ if ontology.is(predicate, kind::OBJECT_PROPERTY)
            && is_class("subject_type", subject)
            && is_class("object_type", object) =>
        {
            relates()
        }
        _ => asserts(),
    };
    let mut axiom = AnnotatedComponent::from(component);
    // A declaration is not a statement the mapping's metadata could be about.
    if !matches!(axiom.component, Component::DeclareClass(_)) {
        for slot in super::SLOT_ORDER {
            if matches!(*slot, "subject_id" | "predicate_id" | "object_id" | "mapping_cardinality") {
                continue;
            }
            let Some(cell) = field(slot) else { continue };
            axiom.ann.extend(slot_annotations(slot, &slot_values(slot, cell)));
        }
    }
    Some(axiom)
}

/// Make `m` the mapping set as an ontology: the set's id is its IRI, and
/// everything else the set says of itself annotates it.
fn describe_as(ms: &MappingSet, m: &mut Model) {
    let build = horned_owl::model::Build::new();
    for (slot, value) in &ms.metadata {
        // The version is how the set is to be read, not something it says.
        if matches!(slot.as_str(), "mapping_set_id" | "curie_map" | "extension_definitions" | "sssom_version") {
            continue;
        }
        let values: Vec<String> = match value {
            serde_yaml::Value::Sequence(items) => items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string).or_else(|| serde_yaml::to_string(v).ok()))
                .map(|v| v.trim().to_string())
                .collect(),
            serde_yaml::Value::String(v) => vec![v.clone()],
            other => serde_yaml::to_string(other).map(|v| vec![v.trim().to_string()]).unwrap_or_default(),
        };
        for ann in slot_annotations(slot, &values) {
            m.ont.insert(Component::OntologyAnnotation(horned_owl::model::OntologyAnnotation(ann)));
        }
    }
    if let Some(id) = ms.metadata.get("mapping_set_id").and_then(|v| v.as_str()) {
        m.ont.insert(Component::OntologyID(horned_owl::model::OntologyID {
            iri: Some(build.iri(id)),
            viri: None,
        }));
    }
}

// ───────────────────────── SSSOM/T ruleset model ────────────────────────────

#[derive(Debug)]
enum Action {
    /// Leave the mapping out from here on.
    Stop,
    Invert,
    /// Put the mapping, as it is, into what the rules make of the set. The rules after it
    /// are for the mapping still, and one that includes it again puts it there twice.
    Include,
    SetVar { name: String, value: Argument },
    /// `assign("slot", value, …)`: each slot given its value, all of them made of the mapping
    /// as it was.
    Assign(Vec<(&'static str, Argument)>),
    /// `annotate(entity, prop, value, /type="…")`: the entity annotated.
    Annotate { entity: Argument, prop: Argument, value: Argument, kind: ValueKind, annots: Annots },
    /// `create_axiom("…")`: an axiom in the Manchester syntax.
    CreateAxiom { text: Text, annots: Annots },
    /// `--direct`: the axiom the standard says a mapping is.
    Direct,
    /// `--cross-species TAXON,LABEL`: the subject is the object where it is part of a
    /// member of the taxon, and is told from the object's own name by the label.
    CrossSpecies { taxon: String, label: Option<String> },
}

/// What the value of an annotation is.
#[derive(Debug, Clone)]
enum ValueKind {
    Text,
    Iri,
    Datatype(String),
}

/// What of a mapping annotates the axiom a rule makes of it.
#[derive(Debug, Clone, Default)]
struct Annots {
    /// The slots `/annots="slot,…"` names: `metadata` for all but the three a mapping
    /// is made of, `mapping` for those three, `all` for every one, and a name after a
    /// `-` for one that is left out.
    slots: Vec<&'static str>,
    /// Whether each is annotated by the property of its own name in SSSOM's namespace,
    /// `/annots_uris="direct"`, and not by the one the standard gives it.
    by_name: bool,
}

/// One action, with everything that says which mappings it is for: a rule inside another
/// has the tags of both, and is for the mappings both are for when it runs.
#[derive(Debug)]
struct Rule {
    tags: Vec<String>,
    filter: Filter,
    /// Whether mappings are counted anew for it, if any have gone or been turned round
    /// since they were.
    counts: bool,
    action: Action,
}

#[derive(Debug, Default)]
struct Ruleset {
    prefixes: PrefixMap,
    rules: Vec<Rule>,
    /// The variables a header-level `set_var(name, value)` sets for every mapping, in the
    /// order the ruleset sets them; the first of a name is its value. They are DEFAULTS: a
    /// rule may set the same name to something else.
    defaults: Vec<(String, Argument)>,
    /// The entities a `declare(…)` names, each with the kind it gives them.
    declared: Vec<(String, String)>,
}

// ───────────────────────── SSSOM/T ruleset parser ───────────────────────────

/// A statement of a ruleset: the text of it, and what stands in the braces that end it.
struct Statement<'a> {
    text: &'a str,
    block: Option<&'a str>,
}

/// Read a ruleset, whose own prefixes join `prefixes`. What it holds that is no rule, and
/// what owlmake has no rule for, is refused by name: a rule left out would be a build that
/// makes fewer axioms and does not say so.
fn parse_ruleset(text: &str, mut prefixes: Vec<(String, String)>) -> Result<Ruleset> {
    let text = without_comments(text);
    let (declarations, statements): (Vec<Statement>, Vec<Statement>) =
        statements(&text).into_iter().partition(|s| s.text.starts_with("prefix "));
    for declaration in declarations {
        let Some((name, namespace)) = declaration.text["prefix ".len()..].split_once(':') else {
            bail!("`{}`: a prefix is declared as `prefix NAME: <IRI>`", declaration.text);
        };
        let namespace = namespace.trim().trim_start_matches('<').trim_end_matches('>').trim();
        prefixes.push((name.trim().to_string(), namespace.to_string()));
    }
    let mut ruleset = Ruleset { prefixes: PrefixMap::new(prefixes), ..Ruleset::default() };
    for statement in statements {
        if !read_directive(statement.text, &mut ruleset)? {
            read_rule(&statement, None, &ruleset.prefixes, &mut ruleset.rules)?;
        }
    }
    Ok(ruleset)
}

/// `text` with the comment of each line left out. A `#` in an `<IRI>` or in a string is
/// text: `prefix oboInOwl: <http://www.geneontology.org/formats/oboInOwl#>` has one.
fn without_comments(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    for line in text.lines() {
        let mut in_iri = false;
        let mut cut = 0;
        while let Some(&c) = line.as_bytes().get(cut) {
            match c {
                b'"' | b'\'' if !in_iri => {
                    cut = past_string(line.as_bytes(), cut);
                    continue;
                }
                b'<' => in_iri = true,
                b'>' => in_iri = false,
                b'#' if !in_iri => break,
                _ => {}
            }
            cut += 1;
        }
        cleaned.push_str(&line[..cut]);
        cleaned.push('\n');
    }
    cleaned
}

/// The statements of a ruleset, or of a block in one. A statement ends at a `;` or with
/// the `{…}` it has, and the declaration of a prefix ends with its line.
fn statements(text: &str) -> Vec<Statement<'_>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() || bytes[i] == b';' {
            i += 1;
            continue;
        }
        let start = i;
        if text[start..].starts_with("prefix ") {
            i += text[start..].find('\n').unwrap_or(text.len() - start);
            found.push(Statement { text: text[start..i].trim().trim_end_matches(';').trim_end(), block: None });
            continue;
        }
        let mut block = None;
        while i < bytes.len() && bytes[i] != b';' {
            match bytes[i] {
                b'"' | b'\'' => {
                    i = past_string(bytes, i);
                    continue;
                }
                // The braces of `%{slot}` are a placeholder's.
                b'%' if bytes.get(i + 1) == Some(&b'{') => i = past_braces(bytes, i + 1),
                b'{' => {
                    let end = past_braces(bytes, i);
                    block = Some((i, end));
                    i = end;
                    break;
                }
                _ => i += 1,
            }
        }
        found.push(match block {
            Some((open, end)) => {
                Statement { text: text[start..open].trim_end(), block: Some(&text[open + 1..(end - 1).max(open + 1)]) }
            }
            None => Statement { text: text[start..i].trim_end(), block: None },
        });
    }
    found
}

/// Past the `}` that closes the `{` at `start`.
fn past_braces(bytes: &[u8], start: usize) -> usize {
    let (mut i, mut depth) = (start, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => {
                i = past_string(bytes, i);
                continue;
            }
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
        if depth == 0 {
            break;
        }
    }
    i
}

/// Take a statement that says something of the whole ruleset into it: `declare(entity, …,
/// /type="…")`, entities its axioms may name although the ontology does not declare them,
/// and `set_var(name, value)`, a variable every mapping has. `false` if it is neither.
///
/// UBERON's bridge ruleset opens with `set_var("TAXREL", BFO:0000050)` and then narrows it
/// to `BFO:0000066` for the two mappings whose object is a life-stage class.
fn read_directive(statement: &str, ruleset: &mut Ruleset) -> Result<bool> {
    if let Some(args) = call_args(statement, "declare") {
        let (entities, options): (Vec<_>, Vec<_>) =
            split_top_commas(&args).into_iter().partition(|a| !a.trim_start().starts_with('/'));
        let kind = option_of(&options, "type").unwrap_or("class".to_string());
        if !["class", "object_property", "data_property", "individual", "datatype", "annotation_property"]
            .contains(&kind.as_str())
        {
            bail!("`{statement}`: `{kind}` is no type of entity");
        }
        for entity in entities {
            ruleset.declared.push((kind.clone(), ruleset.prefixes.entity(entity.trim())?));
        }
        return Ok(true);
    }
    if let Some(args) = call_args(statement, "set_var").map(|args| split_top_commas(&args)).filter(|a| a.len() == 2) {
        ruleset.defaults.push((unquote(&args[0]), Argument::parse(&args[1], &ruleset.prefixes)?));
        return Ok(true);
    }
    Ok(false)
}

/// Take a rule, `[tag] FILTER -> ACTION`, into `rules`: one for each action it has.
///
/// A rule may have a block in place of its action, `FILTER -> { ACTION; ACTION; }` or
/// `FILTER { RULE RULE }`. Each statement in it is a rule too, or an action with no filter
/// of its own, and has the tags and the filter of the rule `around` it. UBERON's bridges
/// are almost entirely this form: every taxon-specific rule pairs an `EquivalentTo:` with a
/// `SubClassOf:` inside one block.
fn read_rule(
    statement: &Statement,
    around: Option<(&[String], &Filter)>,
    prefixes: &PrefixMap,
    rules: &mut Vec<Rule>,
) -> Result<()> {
    let (own_tags, rest) = parse_tags(statement.text);
    let (filter, action) = match (statement.block, rest.split_once("->")) {
        (Some(_), _) => (rest.trim().strip_suffix("->").unwrap_or(rest).trim(), ""),
        (None, Some((filter, action))) => (filter.trim(), action.trim()),
        (None, None) if around.is_some() => ("", rest.trim()),
        (None, None) => bail!("`{}` is no rule: a rule is a filter, `->` and an action", statement.text),
    };
    let own = Filter::parse(filter, prefixes)?;
    let (tags, filter) = match around {
        Some((tags, filter)) => ([tags, &own_tags].concat(), filter.clone().and(own)),
        None => (own_tags, own),
    };
    match statement.block {
        Some(block) => {
            for inside in statements(block) {
                read_rule(&inside, Some((&tags, &filter)), prefixes, rules)?;
            }
        }
        None => {
            let counts = filter.asks_cardinality();
            rules.push(Rule { tags, filter, counts, action: parse_action(action, prefixes)? });
        }
    }
    Ok(())
}

/// Strip leading `[tag]` markers, returning the tags and the remainder.
fn parse_tags(s: &str) -> (Vec<String>, &str) {
    let mut tags = Vec::new();
    let mut s = s.trim_start();
    while let Some(rest) = s.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            tags.push(rest[..end].trim().to_string());
            s = rest[end + 1..].trim_start();
        } else {
            break;
        }
    }
    (tags, s)
}

fn parse_action(s: &str, prefixes: &PrefixMap) -> Result<Action> {
    let s = s.trim();
    match s {
        "stop()" => return Ok(Action::Stop),
        "invert()" => return Ok(Action::Invert),
        "include()" => return Ok(Action::Include),
        _ => {}
    }
    let argument = |written: &str| Argument::parse(written, prefixes);
    if let Some(args) = call_args(s, "set_var") {
        let a = split_top_commas(&args);
        if a.len() == 2 {
            return Ok(Action::SetVar { name: unquote(&a[0]), value: argument(&a[1])? });
        }
    }
    if let Some(args) = call_args(s, "assign").map(|args| split_top_commas(&args)).filter(|a| a.len() % 2 == 0) {
        let pairs = args.chunks(2).map(|pair| {
            let name = unquote(&pair[0]);
            if !pair[0].trim().starts_with(['"', '\'']) {
                bail!("`{s}`: the name of a slot is a text in quotes");
            }
            let slot = mapping_slot(&name).with_context(|| format!("`{s}`: `{name}` is no slot of a mapping"))?;
            let value = argument(&pair[1])?;
            if let Some(text) = value.constant() {
                fits_slot(slot, &text).with_context(|| format!("`{s}`"))?;
            }
            Ok((slot, value))
        });
        return Ok(Action::Assign(pairs.collect::<Result<_>>()?));
    }
    if let Some(args) = call_args(s, "annotate") {
        let a = split_top_commas(&args);
        // Three positional arguments; anything further is a `/keyword="value"`.
        if a.len() >= 3 && are_options(&a[3..], &["annots", "annots_uris", "type"]) {
            let kind = match option_of(&a[3..], "type") {
                None => ValueKind::Text,
                Some(kind) if kind.eq_ignore_ascii_case("iri") => ValueKind::Iri,
                Some(datatype) => ValueKind::Datatype(prefixes.entity(&datatype)?),
            };
            return Ok(Action::Annotate {
                entity: argument(&a[0])?,
                prop: argument(&a[1])?,
                value: argument(&a[2])?,
                kind,
                annots: annots(&a[3..]),
            });
        }
    }
    if let Some(args) = call_args(s, "create_axiom") {
        let a = split_top_commas(&args);
        if are_options(&a[1..], &["annots", "annots_uris"]) {
            return Ok(Action::CreateAxiom { text: Text::parse(&unquote(&a[0]))?, annots: annots(&a[1..]) });
        }
    }
    // An action the engine cannot map is an ERROR, not a rule that quietly does
    // nothing: the rule would match its mappings and make no axiom of them.
    bail!(
        "unsupported SSSOM/T action `{s}`: owlmake implements stop(), invert(), \
         include(), assign(), set_var(), annotate() and create_axiom(). A rule it \
         cannot map would silently do nothing, so it is refused rather than skipped."
    )
}

/// The slot of a mapping that has this name.
fn mapping_slot(name: &str) -> Option<&'static str> {
    super::MAPPING_COLUMN_ORDER.iter().copied().find(|slot| *slot == name)
}

/// Refuse a value that the slot cannot have.
fn fits_slot(slot: &str, value: &str) -> Result<()> {
    use super::conformance::{is_iso_date, ENTITY_TYPES};
    if value.is_empty() {
        if matches!(slot, "subject_id" | "predicate_id" | "object_id" | "mapping_justification") {
            bail!("a mapping has to have a `{slot}`");
        }
        return Ok(());
    }
    let fits = match slot {
        "subject_type" | "object_type" | "predicate_type" => ENTITY_TYPES.contains(&value),
        "predicate_modifier" => value == "Not",
        _ if super::NUMERIC_SLOTS.contains(&slot) => value.parse::<f64>().is_ok(),
        _ if slot.ends_with("_date") => is_iso_date(value),
        _ => true,
    };
    if !fits {
        bail!("`{value}` is no value of `{slot}`");
    }
    Ok(())
}

/// If `s` is `name( … )`, return the inner argument text.
pub(super) fn call_args(s: &str, name: &str) -> Option<String> {
    let s = s.trim();
    let rest = s.strip_prefix(name)?.trim_start();
    let rest = rest.strip_prefix('(')?;
    let rest = rest.strip_suffix(')')?;
    Some(rest.to_string())
}

/// Whether each of `args` is one of the options `names`, written `/name="value"`.
fn are_options(args: &[String], names: &[&str]) -> bool {
    let name = |a: &String| Some(a.trim().strip_prefix('/')?.split_once('=')?.0.trim().to_string());
    args.iter().all(|a| name(a).is_some_and(|name| names.contains(&name.as_str())))
}

/// The value the arguments `args` give the option `name`, written `/name="value"`.
pub(super) fn option_of(args: &[String], name: &str) -> Option<String> {
    args.iter().find_map(|a| {
        let (option, value) = a.trim().strip_prefix('/')?.split_once('=')?;
        (option.trim() == name).then(|| unquote(value))
    })
}

/// What the options of a function that makes an axiom say annotates it.
fn annots(options: &[String]) -> Annots {
    let list = option_of(options, "annots").unwrap_or_default();
    let mapping = ["subject_id", "predicate_id", "object_id"];
    let named = |name: &str| -> Vec<&'static str> {
        let every = super::SLOT_ORDER.iter().copied();
        match name.to_ascii_lowercase().as_str() {
            "all" => every.collect(),
            "mapping" => mapping.to_vec(),
            "metadata" => every.filter(|slot| !mapping.contains(slot)).collect(),
            _ => every.filter(|slot| *slot == name).collect(),
        }
    };
    let (mut slots, mut left_out) = (Vec::new(), Vec::new());
    for name in list.split(',').map(str::trim) {
        match name.strip_prefix('-') {
            Some(name) => left_out.extend(named(name)),
            None => slots.extend(named(name)),
        }
    }
    slots.retain(|slot| !left_out.contains(slot));
    Annots { slots, by_name: option_of(options, "annots_uris").as_deref() == Some("direct") }
}

/// Where the quoted text that begins at `start` ends: the index after the quote that
/// closes it. A quote after a backslash is a character of the text.
pub(super) fn past_string(text: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < text.len() {
        match text[i] {
            b'\\' => i += 1,
            c if c == text[start] => return i + 1,
            _ => {}
        }
        i += 1;
    }
    text.len()
}

/// The text an argument stands for: what is in its quotes, where a backslash before a
/// quote or a backslash stands for that character, or an argument in none as it is.
pub(super) fn unquote(s: &str) -> String {
    let s = s.trim();
    let quoted = |quote: char| s.strip_prefix(quote).and_then(|x| x.strip_suffix(quote));
    let Some(inner) = quoted('"').or_else(|| quoted('\'')) else { return s.to_string() };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(&d @ ('"' | '\'' | '\\')) if c == '\\' => {
                out.push(d);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

pub(super) fn split_top_commas(s: &str) -> Vec<String> {
    let bytes = s.as_bytes();
    let (mut out, mut depth, mut start, mut i) = (Vec::new(), 0i32, 0, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => {
                i = past_string(bytes, i);
                continue;
            }
            b'(' | b'{' => depth += 1,
            b')' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push(s[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(s[start..].to_string());
    out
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

// ───────────────────────────── the engine ───────────────────────────────────

struct Engine<'a> {
    prefixes: &'a PrefixMap,
    names: &'a Names<'a>,
    ontology: Ontology<'a>,
    /// The variables that are set, each with the mappings it has the value for: the first
    /// of a name that is for a mapping gives it its value.
    variables: Vec<(String, Filter, &'a Argument)>,
    /// The mappings a rule has included.
    included: Vec<super::Mapping>,
    /// Whether the rules make axioms, in which a side that has no label anywhere is called
    /// `Unknown subject`.
    makes_axioms: bool,
    build: horned_owl::model::Build<Str>,
}

/// What rules make: axioms by the tag of the rule, those of a rule with none under the
/// empty one.
type Generated = BTreeMap<String, Vec<AnnotatedComponent<Str>>>;

impl<'a> Engine<'a> {
    fn new(
        model: &'a Model,
        prefixes: &'a PrefixMap,
        names: &'a Names<'a>,
        defaults: &'a [(String, Argument)],
    ) -> Self {
        Engine {
            prefixes,
            names,
            ontology: Ontology::new(model),
            variables: defaults.iter().map(|(name, value)| (name.clone(), Filter::Always, value)).collect(),
            included: Vec::new(),
            makes_axioms: true,
            build: horned_owl::model::Build::new(),
        }
    }

    /// Run each rule over every mapping the rules before it have left, and give the axioms
    /// they make. `ms` is left with what the last of them leaves.
    ///
    /// A mapping's cardinality is of the mappings that are left when a rule asks for it.
    fn run(&mut self, ms: &mut MappingSet, rules: &'a [Rule]) -> Result<Generated> {
        let mut out = Generated::new();
        let mut recount = true;
        for rule in rules {
            if rule.counts && recount {
                ms.set_mapping_cardinality();
                recount = false;
            }
            match &rule.action {
                Action::Stop => {
                    let before = ms.mappings.len();
                    ms.mappings.retain(|m| !rule.filter.holds(m, self));
                    recount |= ms.mappings.len() < before;
                }
                Action::Include => {
                    let included = ms.mappings.iter().filter(|m| rule.filter.holds(m, self)).cloned();
                    self.included.extend(included.collect::<Vec<_>>());
                }
                Action::Assign(pairs) => {
                    for m in &mut ms.mappings {
                        if rule.filter.holds(m, self) {
                            recount = true;
                            let values: Vec<String> = pairs.iter().map(|(_, value)| self.argument(value, m)).collect();
                            for ((slot, _), value) in pairs.iter().zip(values) {
                                fits_slot(slot, &value)?;
                                match value.is_empty() {
                                    true => m.remove(*slot),
                                    false => m.insert(slot.to_string(), value),
                                };
                            }
                        }
                    }
                }
                Action::Invert => {
                    let before = std::mem::take(&mut ms.mappings);
                    for mut m in before {
                        if rule.filter.holds(&m, self) {
                            recount = true;
                            if !invert(&mut m) {
                                continue;
                            }
                        }
                        ms.mappings.push(m);
                    }
                }
                Action::SetVar { name, value } => {
                    self.variables.insert(0, (name.clone(), rule.filter.clone(), value));
                }
                action => {
                    for m in &ms.mappings {
                        if rule.filter.holds(m, self) {
                            let axioms = self.axioms(action, m)?;
                            match rule.tags.is_empty() {
                                true => out.entry(String::new()).or_default().extend(axioms),
                                false => {
                                    for tag in &rule.tags {
                                        out.entry(tag.clone()).or_default().extend(axioms.iter().cloned());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// The axioms a rule makes of a mapping.
    fn axioms(&self, action: &Action, m: &super::Mapping) -> Result<Vec<AnnotatedComponent<Str>>> {
        let side = |slot: &str| m.get(slot).map(String::as_str).unwrap_or_default();
        Ok(match action {
            Action::Stop | Action::Invert | Action::Include | Action::SetVar { .. } | Action::Assign(_) => Vec::new(),
            Action::Direct => direct_axiom(m, &self.ontology).into_iter().collect(),
            Action::Annotate { entity, prop, value, kind, annots } => {
                let value = self.argument(value, m);
                let value = match kind {
                    ValueKind::Text => AnnotationValue::Literal(Literal::Simple { literal: value }),
                    ValueKind::Iri => AnnotationValue::IRI(self.build.iri(value)),
                    ValueKind::Datatype(iri) => AnnotationValue::Literal(Literal::Datatype {
                        literal: value,
                        datatype_iri: self.build.iri(iri.as_str()),
                    }),
                };
                let mut axiom = self.annotation(&self.argument(entity, m), &self.argument(prop, m), value);
                axiom.ann = annotations(annots, m);
                vec![axiom]
            }
            Action::CreateAxiom { text, annots } => {
                let text = text.fill(|name| self.value_of(name, m), self.prefixes, true);
                let component = manchester_axiom(&self.build, self.names, &text)?;
                vec![AnnotatedComponent { component, ann: annotations(annots, m) }]
            }
            Action::CrossSpecies { taxon, label } => {
                let class = |iri: &str| CE::Class(self.build.class(iri));
                let part_of = self.build.object_property("http://purl.obolibrary.org/obo/BFO_0000050");
                let in_taxon = CE::ObjectSomeValuesFrom {
                    ope: horned_owl::model::ObjectPropertyExpression::ObjectProperty(part_of),
                    bce: Box::new(class(taxon)),
                };
                let axiom = horned_owl::model::EquivalentClasses(vec![
                    class(side("subject_id")),
                    CE::ObjectIntersectionOf(vec![class(side("object_id")), in_taxon]),
                ]);
                let mut axioms = vec![Component::EquivalentClasses(axiom).into()];
                // A subject the set gives no label has none to tell from its namesakes.
                if let (Some(label), false) = (label, side("subject_label").is_empty()) {
                    let literal = format!("{} ({label})", side("subject_label"));
                    let value = AnnotationValue::Literal(Literal::Simple { literal });
                    axioms.push(self.annotation(side("subject_id"), "http://purl.obolibrary.org/obo/IAO_0000589", value));
                }
                axioms
            }
        })
    }

    fn annotation(&self, subject: &str, property: &str, value: AnnotationValue<Str>) -> AnnotatedComponent<Str> {
        Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(self.build.iri(subject)),
            ann: Annotation { ann: Default::default(), ap: AnnotationProperty(self.build.iri(property)), av: value },
        })
        .into()
    }

    /// What a placeholder of this name stands for in a mapping: a variable, a slot, or
    /// nothing where it is neither.
    ///
    /// A variable set under a filter has its value for the mappings the filter holds of
    /// where the variable is READ. UBERON's bridges turn on this:
    /// `is_a(%{object_id}, UBERON:0000105) -> set_var("TAXREL", BFO:0000066)` stands above
    /// the `invert()` that puts UBERON on the object side, and is for the mappings that
    /// have it there when `%TAXREL` is used.
    fn value_of(&self, name: &str, m: &super::Mapping) -> Option<Value> {
        let mut variables = self.variables.iter().filter(|(n, ..)| n == name).peekable();
        if variables.peek().is_some() {
            let value = variables.find(|(_, filter, _)| filter.holds(m, self));
            return Some(Value::One(value.map(|(_, _, value)| self.argument(value, m)).unwrap_or_default()));
        }
        let cell = m.get(name).filter(|cell| !cell.is_empty());
        // The label of a side is the set's, else the ontology's.
        if let Some(side) = name.strip_suffix("_label").filter(|side| matches!(*side, "subject" | "object")) {
            let of_entity = || m.get(&format!("{side}_id")).and_then(|iri| self.ontology.label(iri));
            let unknown = || if self.makes_axioms { format!("Unknown {side}") } else { String::new() };
            let label = cell.cloned().or_else(of_entity).unwrap_or_else(unknown);
            return Some(Value::One(label));
        }
        match cell {
            Some(cell) if super::is_multivalued(name) => Some(Value::Many(slot_values(name, cell))),
            Some(cell) if super::NUMERIC_SLOTS.contains(&name) => {
                Some(Value::One(cell.parse().map_or_else(|_| cell.clone(), crate::java_number::double_to_string)))
            }
            Some(cell) => Some(Value::One(cell.clone())),
            None => mapping_slot(name).map(|_| Value::One(String::new())),
        }
    }
}

impl Asked for Engine<'_> {
    fn exists(&self, iri: &str) -> bool {
        self.ontology.kinds().contains_key(iri) && !self.ontology.deprecated().contains(iri)
    }

    fn is_a(&self, iri: &str, parent: &str, kind: Option<Kind>) -> bool {
        self.ontology.is_a(iri, parent, kind)
    }

    fn argument(&self, argument: &Argument, m: &super::Mapping) -> String {
        match argument {
            Argument::Iri(iri) => iri.clone(),
            Argument::Text(text) => text.fill(|name| self.value_of(name, m), self.prefixes, false),
        }
    }
}

/// What rules ask of the ontology, each part of it worked out when it is first asked for.
struct Ontology<'a> {
    model: &'a Model,
    /// Each entity of the ontology's own axioms, and the kinds of entity it is.
    kinds: OnceCell<HashMap<String, u8>>,
    labelled: OnceCell<(HashMap<String, String>, HashSet<String>)>,
    /// The classes, and the properties, that each one stands below.
    above_class: OnceCell<HashMap<String, HashSet<String>>>,
    above_property: OnceCell<HashMap<String, HashSet<String>>>,
}

impl<'a> Ontology<'a> {
    fn new(model: &'a Model) -> Self {
        Ontology {
            model,
            kinds: OnceCell::new(),
            labelled: OnceCell::new(),
            above_class: OnceCell::new(),
            above_property: OnceCell::new(),
        }
    }

    fn own_axioms(&self) -> impl Iterator<Item = &AnnotatedComponent<Str>> {
        self.model.ont.iter().filter(|ac| !self.model.imported_components.contains(ac))
    }

    fn kinds(&self) -> &HashMap<String, u8> {
        self.kinds.get_or_init(|| {
            let mut kinds = HashMap::new();
            for (kind, iri) in self.own_axioms().flat_map(|ac| crate::sig::typed_signature(&ac.component)) {
                *kinds.entry(iri).or_default() |= kind;
            }
            kinds
        })
    }

    fn is(&self, iri: &str, kind: u8) -> bool {
        self.kinds().get(iri).is_some_and(|kinds| kinds & kind != 0)
    }

    fn label(&self, iri: &str) -> Option<String> {
        self.labelled.get_or_init(|| labels_and_obsoletes(self.own_axioms())).0.get(iri).cloned()
    }

    fn deprecated(&self) -> &HashSet<String> {
        &self.labelled.get_or_init(|| labels_and_obsoletes(self.own_axioms())).1
    }

    /// Whether an entity is `parent` or stands below it. One that is equivalent to
    /// `parent` stands beside it, not below. Below a name of the OWL vocabulary is every
    /// entity of the kind it names.
    fn is_a(&self, iri: &str, parent: &str, kind: Option<Kind>) -> bool {
        use crate::sig::kind::{ANNOTATION_PROPERTY, CLASS, DATA_PROPERTY, OBJECT_PROPERTY};
        let named = match parent.strip_prefix("http://www.w3.org/2002/07/owl#") {
            Some("Class" | "Thing") => Some(CLASS),
            Some("ObjectProperty" | "topObjectProperty") => Some(OBJECT_PROPERTY),
            Some("DataProperty" | "topDataProperty") => Some(DATA_PROPERTY),
            Some("AnnotationProperty") => Some(ANNOTATION_PROPERTY),
            _ => None,
        };
        if let Some(named) = named {
            return self.is(iri, named);
        }
        let is_property = || self.is(iri, OBJECT_PROPERTY | DATA_PROPERTY);
        let above = match kind.unwrap_or_else(|| if is_property() { Kind::Property } else { Kind::Class }) {
            Kind::Class => self.above_class.get_or_init(|| {
                let mut above: HashMap<String, HashSet<String>> = HashMap::new();
                for (sub, sup) in crate::reason::el::Reasoner::classify(self.model).all_subsumptions() {
                    above.entry(sub).or_default().insert(sup);
                }
                above
            }),
            Kind::Property => self.above_property.get_or_init(|| properties_above(self.model)),
        };
        let stands_below = |sub: &str, sup: &str| above.get(sub).is_some_and(|above| above.contains(sup));
        iri == parent || (stands_below(iri, parent) && !stands_below(parent, iri))
    }
}

/// What each entity of the ontology's own axioms is, as a `subject_type` says it.
pub(super) fn entity_types(model: &Model) -> HashMap<String, String> {
    use crate::sig::kind::{ANNOTATION_PROPERTY, CLASS, DATA_PROPERTY, NAMED_INDIVIDUAL, OBJECT_PROPERTY};
    let ontology = Ontology::new(model);
    let types = [
        (CLASS, "owl class"),
        (OBJECT_PROPERTY, "owl object property"),
        (ANNOTATION_PROPERTY, "owl annotation property"),
        (DATA_PROPERTY, "owl data property"),
        (NAMED_INDIVIDUAL, "owl named individual"),
    ];
    let of = |kinds: u8| types.iter().find(|(kind, _)| kinds & kind != 0).map(|(_, name)| name.to_string());
    ontology.kinds().iter().filter_map(|(iri, kinds)| Some((iri.clone(), of(*kinds)?))).collect()
}

/// The properties each property stands below, by the axioms that say so.
fn properties_above(model: &Model) -> HashMap<String, HashSet<String>> {
    use horned_owl::model::{ObjectPropertyExpression as OPE, SubObjectPropertyExpression as SOPE};
    let mut told: HashMap<String, Vec<String>> = HashMap::new();
    let mut tell = |sub: &str, sup: &str| told.entry(sub.to_string()).or_default().push(sup.to_string());
    for ac in model.ont.iter() {
        match &ac.component {
            Component::SubObjectPropertyOf(axiom) => {
                if let (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(sub)), OPE::ObjectProperty(sup)) =
                    (&axiom.sub, &axiom.sup)
                {
                    tell(sub.0.as_ref(), sup.0.as_ref());
                }
            }
            Component::SubDataPropertyOf(axiom) => tell(axiom.sub.0.as_ref(), axiom.sup.0.as_ref()),
            Component::EquivalentObjectProperties(axiom) => {
                for one in &axiom.0 {
                    for other in &axiom.0 {
                        if let (OPE::ObjectProperty(one), OPE::ObjectProperty(other)) = (one, other) {
                            tell(one.0.as_ref(), other.0.as_ref());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut above = HashMap::new();
    for property in told.keys() {
        let mut reached = HashSet::new();
        let mut next = vec![property.clone()];
        while let Some(property) = next.pop() {
            for sup in told.get(&property).into_iter().flatten() {
                if reached.insert(sup.clone()) {
                    next.push(sup.clone());
                }
            }
        }
        above.insert(property.clone(), reached);
    }
    above
}

/// The annotations `annots` says the axiom made of a mapping has.
fn annotations(annots: &Annots, m: &super::Mapping) -> std::collections::BTreeSet<Annotation<Str>> {
    let build = horned_owl::model::Build::new();
    let mut out = std::collections::BTreeSet::new();
    for slot in &annots.slots {
        let Some(cell) = m.get(*slot) else { continue };
        for mut ann in slot_annotations(slot, &slot_values(slot, cell)) {
            if annots.by_name {
                ann.ap = build.annotation_property(format!("https://w3id.org/sssom/{slot}"));
            }
            out.insert(ann);
        }
    }
    out
}

/// Turn a mapping round: each side has what the other had, the predicate is the one that
/// says the same from there, and so is the cardinality. `false` for a mapping whose
/// predicate has no such counterpart: there is no mapping the other way.
fn invert(m: &mut super::Mapping) -> bool {
    const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
    const SEMAPV: &str = "https://w3id.org/semapv/vocab/";
    let predicate = m.get("predicate_id").cloned().unwrap_or_default();
    let turned = |name: &'static str| -> Option<&'static str> {
        Some(match name {
            "narrowMatch" => "broadMatch",
            "broadMatch" => "narrowMatch",
            "crossSpeciesNarrowMatch" => "crossSpeciesBroadMatch",
            "crossSpeciesBroadMatch" => "crossSpeciesNarrowMatch",
            same => same,
        })
    };
    let inverse = [
        (SKOS, ["exactMatch", "narrowMatch", "broadMatch", "relatedMatch", "closeMatch"].as_slice()),
        (
            SEMAPV,
            &["crossSpeciesExactMatch", "crossSpeciesNarrowMatch", "crossSpeciesBroadMatch", "crossSpeciesCloseMatch"],
        ),
        ("http://www.w3.org/2002/07/owl#", &["sameAs", "equivalentClass", "equivalentProperty"]),
        ("http://www.w3.org/2000/01/rdf-schema#", &["seeAlso"]),
        (OIO, &["hasDbXref"]),
    ]
    .into_iter()
    .find_map(|(namespace, names)| {
        let name = predicate.strip_prefix(namespace)?;
        let name = names.iter().find(|n| **n == name)?;
        Some(format!("{namespace}{}", turned(name)?))
    });
    let Some(inverse) = inverse else { return false };
    m.insert("predicate_id".to_string(), inverse);
    if let Some((subject, object)) = m.get("mapping_cardinality").and_then(|c| c.split_once(':')) {
        let turned = format!("{object}:{subject}");
        m.insert("mapping_cardinality".to_string(), turned);
    }
    for of in ["id", "label", "category", "source", "source_version", "type", "match_field", "preprocessing"] {
        let (subject, object) = (format!("subject_{of}"), format!("object_{of}"));
        let (was_subject, was_object) = (m.remove(&subject), m.remove(&object));
        m.extend(was_subject.map(|cell| (object, cell)));
        m.extend(was_object.map(|cell| (subject, cell)));
    }
    true
}

/// The entities the axioms of a ruleset may name: those the ontology and what it
/// imports declare, those the ruleset declares, and the two sides of each mapping. A
/// name is a CURIE, or an IRI in angle brackets or in none.
struct Names<'a> {
    prefixes: &'a PrefixMap,
    known: crate::cmd::select::Entities,
}

impl<'a> Names<'a> {
    fn new(model: &Model, ms: &MappingSet, ruleset: &'a Ruleset) -> Self {
        let mut names = Names { prefixes: &ruleset.prefixes, known: crate::cmd::select::entities(model) };
        for entity in model.imports_closure.iter().flat_map(|closure| &closure.declared) {
            if let Some((kind, iri)) = entity.split_once('\0') {
                names.add(kind, iri.to_string());
            }
        }
        for (kind, iri) in &ruleset.declared {
            names.add(kind, iri.clone());
        }
        for m in &ms.mappings {
            for side in ["subject", "object"] {
                let kind = m.get(&format!("{side}_type")).map_or("", String::as_str);
                if let Some(iri) = m.get(&format!("{side}_id")) {
                    names.add(kind, iri.clone());
                }
            }
        }
        names
    }

    /// Add an entity of the kind `kind` names: as an imports closure, a `declare(…)`
    /// or a mapping's `subject_type` says it. One of no kind is a class.
    fn add(&mut self, kind: &str, iri: String) {
        let known = &mut self.known;
        let names = match kind {
            "op" | "object_property" | "owl object property" => &mut known.object_properties,
            "dp" | "data_property" | "owl data property" => &mut known.data_properties,
            "ap" | "annotation_property" | "owl annotation property" => &mut known.annotation_properties,
            "ni" | "individual" | "owl named individual" => &mut known.individuals,
            "dt" | "datatype" | "rdfs datatype" => &mut known.datatypes,
            "rdfs literal" | "rdf property" | "composed entity expression" => return,
            _ => &mut known.classes,
        };
        names.insert(iri);
    }

    fn iri(&self, name: &str) -> String {
        match name.strip_prefix('<').and_then(|n| n.strip_suffix('>')) {
            Some(iri) => iri.to_string(),
            None => self.prefixes.expand(name).unwrap_or_else(|_| name.to_string()),
        }
    }

    fn of(&self, known: &HashSet<String>, name: &str) -> Option<String> {
        Some(self.iri(name)).filter(|iri| known.contains(iri))
    }
}

impl crate::io::manchester_parse::Lookup for Names<'_> {
    fn class(&self, name: &str, _create: bool) -> Option<String> {
        const BUILTIN: [&str; 2] = ["http://www.w3.org/2002/07/owl#Thing", "http://www.w3.org/2002/07/owl#Nothing"];
        self.of(&self.known.classes, name).or_else(|| Some(self.iri(name)).filter(|iri| BUILTIN.contains(&iri.as_str())))
    }
    fn object_property(&self, name: &str) -> Option<String> {
        self.of(&self.known.object_properties, name)
    }
    fn data_property(&self, name: &str) -> Option<String> {
        self.of(&self.known.data_properties, name)
    }
    fn datatype(&self, name: &str) -> Option<String> {
        let builtin = |iri: &String| {
            iri.starts_with("http://www.w3.org/2001/XMLSchema#") || iri == "http://www.w3.org/2000/01/rdf-schema#Literal"
        };
        self.of(&self.known.datatypes, name).or_else(|| Some(self.iri(name)).filter(builtin))
    }
    fn individual(&self, name: &str) -> Option<String> {
        self.of(&self.known.individuals, name)
    }
}

/// The axiom `text` is in the Manchester syntax, of the entities `names` knows.
fn manchester_axiom(build: &horned_owl::model::Build<Str>, names: &Names, text: &str) -> Result<Component<Str>> {
    crate::io::manchester_parse::parse_axiom(build, text, names).map_err(|e| {
        let may_name = if e.starts_with("could not resolve") {
            ": an axiom names what the ontology declares, what the ruleset does with declare(), and the subject \
             and object of a mapping"
        } else {
            ""
        };
        anyhow::anyhow!("axiom `{text}`: {e}{may_name}")
    })
}

fn write_dispatched(
    names: &Names,
    out: &mut BTreeMap<String, Vec<AnnotatedComponent<Str>>>,
    table: &DispatchTable,
    dir: &Path,
    version: &str,
) -> Result<()> {
    let build = horned_owl::model::Build::new();
    for (tag, axs) in out.iter_mut() {
        if tag.is_empty() {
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
        for ax in axs.drain(..) {
            m.ont.insert(ax);
        }
        // `add-axiom: <Manchester>` entries (e.g. the taxon-constraint axiom that
        // makes a species bridge sound).
        for spec in &entry.add_axioms {
            m.ont.insert(manchester_axiom(&build, names, spec)?);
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
        crate::io::save(&mut m, &dir.join(file))
            .with_context(|| format!("writing bridge {file}"))?;
    }
    Ok(())
}
