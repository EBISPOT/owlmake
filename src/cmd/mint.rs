//! `kgcl:mint` — give the entities with temporary IDs definitive ones (the
//! `allocate-definitive-ids` target of an edit file).
//!
//! CL's release process lets editors add terms with *temporary* IDs under a
//! reserved prefix (`…/CL_99xxxxx`). A CI job then rewrites each temporary IRI to
//! the next free *definitive* ID and reserializes: `mint` rewrites the IRIs, then
//! passes the model on to a chained `convert` that writes the OFN back over the
//! edit file.
//!
//! The definitive IDs are those of the range that `--minted-id-prefix` and
//! `--min-id` state, or of one that an ID policy (`*-idranges.owl`) allocates: for
//! CL, `Automation`, `[20000, 120000)`. With `--keep-deprecated` a temporary term
//! stays, as a deprecated one that its replacement stands for, and with
//! `--minted-from-property` the replacement says which it was.
//!
//! Allocation is deterministic: temporary IRIs are taken in ascending numeric
//! order and assigned the lowest free IDs in the range (skipping any an entity of
//! the ontology has, and in a build as ODK 1.7 one of its imports). Which
//! definitive ID a given temporary IRI receives is owlmake's own choice — the
//! target runs only in CI and commits its own output, so determinism and
//! non-collision are what the repo depends on, not one particular pairing. One
//! that is several entities, a class and an individual, is given an ID for each
//! and has the last.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{AnnotatedComponent, AnnotationSubject, AnnotationValue, Component, Literal, RcStr};

use crate::changes::Change;
use crate::io::entities;
use crate::kgcl::{apply, ids};
use crate::model::Model;
use crate::emulation::Behaviour;

/// What a temporary IRI begins with where nothing else is said.
pub(crate) const TEMPORARY: &str = "http://purl.obolibrary.org/temp#";
/// Whose range is taken where none is named.
const OWNER: &str = "auto-minter";
const LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";
const REPLACED_BY: &str = "http://purl.obolibrary.org/obo/IAO_0100001";
const BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(short, long)]
    pub format: Option<String>,
    /// IRI prefix that marks a temporary ID, e.g.
    /// `http://purl.obolibrary.org/obo/CL_99`. Every entity whose IRI starts with
    /// this prefix is given a definitive ID.
    #[arg(long, value_name = "IRI", default_value = TEMPORARY)]
    pub temp_id_prefix: String,
    /// What the IRI of a definitive ID begins with, for a range that no ID policy
    /// states. Needs `--min-id`.
    #[arg(long, value_name = "IRI")]
    pub minted_id_prefix: Option<String>,
    /// The first number of the range that `--minted-id-prefix` is for.
    #[arg(long, value_name = "NUMBER", allow_negative_numbers = true)]
    pub min_id: Option<i64>,
    /// The number above the last one of that range (default: 1000 numbers).
    #[arg(long, value_name = "NUMBER", allow_negative_numbers = true)]
    pub max_id: Option<i64>,
    /// How many digits an ID of that range has (default: 7).
    #[arg(long, value_name = "DIGITS")]
    pub pad_width: Option<usize>,
    /// The ID policy to draw definitive IDs from. Defaults to the one
    /// `*-idranges.owl` in the folder the command runs in.
    #[arg(long, value_name = "FILE")]
    pub id_range_file: Option<PathBuf>,
    /// Name (the `allocatedto` owner) of the ID range of that policy, e.g.
    /// `Automation` (default: `auto-minter`).
    #[arg(long, value_name = "NAME")]
    pub id_range_name: Option<String>,
    /// The annotation property that links a definitive ID to the temporary one it
    /// replaces, as an IRI.
    #[arg(long, value_name = "IRI")]
    pub minted_from_property: Option<String>,
    /// Keep the temporary terms, as deprecated ones.
    #[arg(long)]
    pub keep_deprecated: bool,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    // Load the edit file's OWN axioms only — mint reallocates IDs that live in the
    // edit file and must preserve its `Import(...)` declarations rather than
    // flatten the whole import closure into the reserialised output.
    //
    // The load reads what the closure declares all the same. The RDF/XML renderer
    // gives every signature entity a section, materialising a bare
    // `<owl:Class rdf:about="…"/>` stub for one nothing declares — unless an
    // imported ontology has it in signature. Knowing what the closure declares is
    // what keeps the reserialised edit file from carrying thousands of stubs for
    // terms it merely references (EFO's PR/CHEBI/MONDO classes), while an entity
    // that neither the imports nor the edit file declares still gets its stub.
    // Piped into a build pipeline there is no `-i` to resolve a closure from, and
    // the executor has already supplied it.
    let mut model = crate::cmd::take_or_load_no_imports(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let range = range(args)?;

    // The in-memory ontology is an unordered set, so recover the source file's
    // `Import(...)` order from its text and preserve it on output — reserialising
    // the edit file must not reshuffle its imports.
    let import_order = source_import_order(args.input.as_deref());

    let mut taken = apply::names(&model);
    if !Behaviour::MintOverlooksImports.is_reproduced() {
        taken.extend(entities::of_the_imports(&model).map(|(_, iri)| iri));
    }
    let entities = entities::signature(&model).into_iter().map(|(_, iri)| iri);
    let mut temporary: Vec<String> = entities.filter(|iri| iri.starts_with(&args.temp_id_prefix)).collect();
    temporary.sort_by(|a, b| suffix_num(a).cmp(&suffix_num(b)).then_with(|| a.cmp(b)));

    let mut map: HashMap<String, String> = HashMap::new();
    let mut free = range.iris().filter(|iri| !taken.contains(iri));
    for iri in &temporary {
        let Some(definitive) = free.next() else {
            bail!(
                "mint: the range of IDs [{}..={}] is exhausted — {} temporary ID(s) still unallocated",
                range.low,
                range.high,
                temporary.len() - map.len()
            );
        };
        map.insert(iri.clone(), definitive);
    }
    status!("mint: allocated {} definitive ID(s) of `{}` [{}..={}]", map.len(), range.prefix, range.low, range.high);

    let added = said_of_the_temporary(&model, &map, args);
    let mut model = crate::cmd::rename::rename_model(model, &map)?;
    crate::changes::make(&mut model, added);
    model.import_order = import_order;
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// The range the definitive IDs are of.
fn range(args: &Args) -> Result<ids::Range> {
    if let Some(prefix) = &args.minted_id_prefix {
        let Some(low) = args.min_id else {
            bail!("mint: --minted-id-prefix needs the first number of its range, --min-id");
        };
        return ids::Range::stated(prefix, low, args.max_id, args.pad_width);
    }
    let Some(policy) = args.id_range_file.clone().or_else(ids::policy_here) else {
        bail!(
            "mint: there is no one *-idranges.owl file here to draw IDs from: name it with --id-range-file, or state a \
             range with --minted-id-prefix and --min-id"
        );
    };
    ids::Range::of_a_policy(&policy, &[args.id_range_name.as_deref().unwrap_or(OWNER)])
}

/// What is said of the temporary IRIs of `map` once each has the definitive one it is
/// mapped to: that it is where that one comes from, and, for one that is kept, that it is
/// deprecated, with its declarations as they were. Its label is `obsolete` and the label
/// it had, where that is in English or in no language; of several, the last it has.
fn said_of_the_temporary(model: &Model, map: &HashMap<String, String>, args: &Args) -> Vec<Change> {
    let link = |iri: &str| AnnotationValue::IRI(model.build.iri(iri));
    let mut added = Vec::new();
    let mut say = |subject: &str, property: &str, value| {
        added.push(Change::Add(apply::assertion(model, subject, property, value, Default::default())));
    };
    // In the order of the IRIs, which is the same on every run.
    let pairs: BTreeMap<&String, &String> = map.iter().collect();
    if let Some(property) = &args.minted_from_property {
        pairs.iter().for_each(|(temporary, definitive)| say(definitive, property, link(temporary)));
    }
    if !args.keep_deprecated {
        return added;
    }
    let mut about: HashMap<&str, Vec<_>> = HashMap::new();
    let mut assertions = 0;
    for ac in model.ont.iter() {
        if let Component::AnnotationAssertion(ax) = &ac.component {
            assertions += 1;
            match &ax.subject {
                AnnotationSubject::IRI(iri) if map.contains_key(&**iri) => about.entry(iri).or_default().push(ac),
                _ => {}
            }
        }
    }
    for (temporary, definitive) in pairs {
        let yes = Literal::Datatype { literal: "true".to_string(), datatype_iri: model.build.iri(BOOLEAN) };
        say(temporary, DEPRECATED, AnnotationValue::Literal(yes));
        say(temporary, REPLACED_BY, link(definitive));
        let found = about.remove(temporary.as_str()).unwrap_or_default();
        let label = |ac: &AnnotatedComponent<RcStr>| match &ac.component {
            Component::AnnotationAssertion(ax) if &*ax.ann.ap.0 == LABEL => match &ax.ann.av {
                AnnotationValue::Literal(label) => Some(of_an_obsolete(label)),
                _ => None,
            },
            _ => None,
        };
        let found = apply::in_the_order_held(model, temporary, found, assertions);
        if let Some(label) = found.into_iter().rev().find_map(label) {
            say(temporary, LABEL, AnnotationValue::Literal(label));
        }
    }
    let kept = |ac: &&AnnotatedComponent<RcStr>| {
        entities::declaration(&ac.component).is_some_and(|(_, iri)| map.contains_key(iri))
    };
    added.extend(model.ont.iter().filter(kept).cloned().map(Change::Add));
    added
}

/// The label of a term that had `label` and is obsolete.
fn of_an_obsolete(label: &Literal<RcStr>) -> Literal<RcStr> {
    match label {
        Literal::Language { literal, lang } => match lang.eq_ignore_ascii_case("en") {
            true => Literal::Language { literal: format!("obsolete {literal}"), lang: lang.clone() },
            false => label.clone(),
        },
        Literal::Simple { literal } | Literal::Datatype { literal, .. } => {
            Literal::Simple { literal: format!("obsolete {literal}") }
        }
    }
}

/// Recover the `Import(<IRI>)` order from the source file's text. The parsed
/// ontology is an unordered set, so this is the only place the document order
/// survives. Returns an empty vec when there is no file input or it can't be read.
fn source_import_order(input: Option<&std::path::Path>) -> Vec<String> {
    let Some(path) = input else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let mut order = Vec::new();
    for line in text.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("Import(<") {
            if let Some(end) = rest.find('>') {
                order.push(rest[..end].to_string());
            }
        }
    }
    order
}

/// Numeric value of an IRI's trailing digit run (for ordering temp IRIs);
/// non-numeric suffixes sort first as 0.
fn suffix_num(iri: &str) -> i64 {
    let digits: String = iri.chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    digits.chars().rev().collect::<String>().parse::<i64>().unwrap_or(0)
}
