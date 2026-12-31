//! `inference-diff` — what a change to an ontology's logical definitions does to its
//! inferred hierarchy.
//!
//! The ontology is compared with a base version of it. For every class whose logical
//! definition differs between the two — an equivalence that names it and that only one of
//! them has — the report lists the classes that are no longer inferred below it and those
//! that newly are. UBERON's workflows run it over every pull request.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{ClassExpression as CE, Component};

use crate::cmd::reason::ReasonerKind;
use crate::cmd::select;
use crate::model::{DocLabel, Model};

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

#[derive(ClapArgs)]
pub struct Args {
    /// The ontology as it is with the change.
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// Write the ontology, which is left as it is, to this file.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// The version of the ontology to compare it with. Without one nothing is compared.
    #[arg(short = 'b', long = "base-file")]
    pub base_file: Option<PathBuf>,
    /// Catalog for resolving the imports of the base version (defaults to the one
    /// beside it).
    #[arg(short = 'B', long = "base-catalog")]
    pub base_catalog: Option<PathBuf>,
    /// The reasoner that infers both hierarchies.
    #[arg(short = 'r', long, default_value = "elk")]
    pub reasoner: String,
    /// Report only on classes whose IRI starts with this (CURIE/IRI, repeatable).
    #[arg(long = "base-iri")]
    pub base_iri: Vec<String>,
    /// The report to write.
    #[arg(short = 'd', long = "diff-output", default_value = "inference-diff.md")]
    pub diff_output: PathBuf,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut head = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut head)?;
    match &args.base_file {
        None => status!("inference-diff: no --base-file is given, so nothing is compared"),
        Some(file) => {
            let kind = ReasonerKind::parse_without_emr(&args.reasoner)?;
            let within: Vec<String> =
                args.base_iri.iter().map(|iri| select::expand_with_document_prefixes(&head, iri)).collect();
            let catalog = args.base_catalog.as_deref();
            let mut base = crate::cmd::load_before_imports(catalog, Some(file), || crate::io::load(file))?;
            match catalog {
                Some(catalog) => crate::cmd::merge_import_closure(&mut base, catalog)?,
                None => args.common.apply_catalog(&mut base, Some(file))?,
            }
            let report = report(&base, &head, &within, kind)?;
            std::fs::write(&args.diff_output, report)
                .with_context(|| format!("writing {}", args.diff_output.display()))?;
        }
    }
    crate::cmd::maybe_save(&mut head, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(head))
}

/// The report on `head` against `base`, of the classes whose IRI starts with one of
/// `within`, or of all where it is empty.
fn report(base: &Model, head: &Model, within: &[String], kind: ReasonerKind) -> Result<String> {
    let changed = classes_defined_otherwise(base, head, within);
    let mut out = format!("Number of classes with modified logical definitions: {}\n", changed.len());
    if changed.is_empty() {
        return Ok(out);
    }
    let (names_in_base, names_in_head) = (own_labels(base), own_labels(head));
    // The reasoner of the head is the first there is, and that of the base the first asked.
    let mut numbers = crate::reason::elk_order::Numbers::of(2);
    let below_in_base = below(base, &changed, kind, &mut numbers, 1)?;
    let below_in_head = below(head, &changed, kind, &mut numbers, 0)?;
    let link = |names: &HashMap<String, String>, iri: &str| {
        format!("[{}]({iri})", names.get(iri).map_or(iri, String::as_str))
    };
    out.push('\n');
    for class in &in_set_order(&changed) {
        writeln!(out, "## {}", link(&names_in_head, class))?;
        let (was, is) = (&below_in_base[class], &below_in_head[class]);
        let without = |these: &[String], others: &[String]| -> Vec<String> {
            let others: HashSet<&String> = others.iter().collect();
            these.iter().filter(|class| !others.contains(class)).cloned().collect()
        };
        let (removed, added) = (without(was, is), without(is, was));
        if removed.is_empty() && added.is_empty() {
            out.push_str("No changes in inferred subclasses.\n");
        }
        if !removed.is_empty() {
            writeln!(out, "Removed subclasses: {}", removed.len())?;
            for sub in &removed {
                writeln!(out, "* {}", link(&names_in_base, sub))?;
            }
        }
        if !added.is_empty() {
            if !removed.is_empty() {
                out.push('\n');
            }
            writeln!(out, "Added subclasses: {}", added.len())?;
            for sub in &added {
                writeln!(out, "* {}", link(&names_in_head, sub))?;
            }
        }
        out.push('\n');
    }
    Ok(out)
}

/// `classes` in the order a hash set of them holds them, which is the order the report lists
/// them in.
fn in_set_order(classes: &BTreeSet<String>) -> Vec<String> {
    let classes: Vec<&String> = classes.iter().collect();
    let hashes: Vec<i32> = classes.iter().map(|iri| crate::owlapi_hash::class_hash(iri)).collect();
    crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|at| classes[at].clone()).collect()
}

/// The classes an equivalence names that one of the two ontologies has and the other has
/// not, each with its imports.
fn classes_defined_otherwise(base: &Model, head: &Model, within: &[String]) -> BTreeSet<String> {
    // An equivalence is the set of its operands, however a file orders them.
    let equivalences = |model: &Model| -> HashSet<_> {
        let stated = model.ont.iter().filter_map(|ac| match &ac.component {
            Component::EquivalentClasses(equal) => {
                let mut operands = equal.0.clone();
                operands.sort();
                operands.dedup();
                Some((operands, ac.ann.clone()))
            }
            _ => None,
        });
        stated.collect()
    };
    let (in_base, in_head) = (equivalences(base), equivalences(head));
    in_base
        .symmetric_difference(&in_head)
        .flat_map(|(operands, _)| operands)
        .filter_map(|operand| match operand {
            CE::Class(class) => Some(class.0.to_string()),
            _ => None,
        })
        .filter(|iri| within.is_empty() || within.iter().any(|start| iri.starts_with(start.as_str())))
        .collect()
}

/// The label the ontology itself gives each entity: what its imports call one is not
/// asked, and an entity without a label is named by its IRI.
fn own_labels(model: &Model) -> HashMap<String, String> {
    let mut model = model.clone();
    crate::cmd::set_imports_apart(&mut model);
    let labels = crate::cmd::doc_labels(&model).into_iter();
    labels
        .filter_map(|(iri, label)| match label {
            DocLabel::Literal(text) => Some((iri, text)),
            DocLabel::Iri(_) => None,
        })
        .collect()
}

/// The classes inferred to be below each of `classes`: strictly below, so one that is
/// equivalent to it is not, and with every unsatisfiable class, which is below all. They are
/// in the order the report lists them: of two in one place of a hash set of them, the one
/// the reasoner answers first is ahead, which for the EL one follows its nodes
/// ([`crate::reason::elk_order::Nodes`]) and for another is the first by IRI.
fn below(
    model: &Model,
    classes: &BTreeSet<String>,
    kind: ReasonerKind,
    numbers: &mut crate::reason::elk_order::Numbers,
    nth: u32,
) -> Result<HashMap<String, Vec<String>>> {
    let inferred = crate::cmd::reason::Hierarchy::of(model, kind)?;
    if !inferred.is_consistent() {
        bail!("inference-diff: the ontology is inconsistent, so nothing can be inferred from it");
    }
    let unsatisfiable: HashSet<String> =
        inferred.unsatisfiable().iter().cloned().chain([OWL_NOTHING.to_string()]).collect();
    let top: HashSet<String> = inferred.top().iter().cloned().chain([OWL_THING.to_string()]).collect();
    let nodes = inferred.nodes(model, numbers, nth)?;
    let mut out = HashMap::new();
    for class in classes {
        if let Some(found) = nodes.as_ref().and_then(|nodes| nodes.strictly_below(class)) {
            out.insert(class.clone(), found);
            continue;
        }
        let mut found: BTreeSet<String> = BTreeSet::new();
        if !unsatisfiable.contains(class) {
            found.extend(match top.contains(class) {
                true => crate::cmd::reason::signature_classes(model).into_iter().filter(|c| !top.contains(c)).collect(),
                false => inferred.strictly_below(class),
            });
            found.extend(unsatisfiable.iter().cloned());
        }
        out.insert(class.clone(), in_set_order(&found));
    }
    Ok(out)
}
