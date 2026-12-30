//! The graph-surgery operations UBERON's release path needs, so `owlmake make`
//! can build the composite products end to end:
//!
//! - [`extract_ontology_subset`] — `--extract-ontology-subset [--fill-gaps] --subset NAME`
//!   (UBERON's `common-anatomy.owl`).
//! - [`extract_mingraph`] — `--extract-mingraph` (composite `-basic`).
//! - [`remove_axiom_annotations`] — `--remove-axiom-annotations`.
//! - [`make_subset_by_properties`] — `--make-subset-by-properties -f PROPS`
//!   (composite `-basic`).
//! - [`list_cycles`] — `--list-cycles [-f]` (UBERON's `uberon-basic-allcycles`
//!   check).
//! - [`extract_properties`] — `--extract-properties [-s] --list PROP… //` (RO's
//!   `subsets/ro-*.owl`).
//! - [`remove_subset`] — `--remove-subset` and, in [`crate::cmd::owltools_view`],
//!   `--bpvo` (UBERON's `uberon-partview.owl`).
//! - [`remove_tbox`] and [`keep_annotations`] — `--remove-tbox` and
//!   `--remove-annotation-assertions -r -l -s -d` (RO's `subsets/ro-chado.obo`).
//!
//! Subset extraction here is a different operation from [`crate::cmd::subset`]:
//! it keeps the tagged slice ∪ its full graph-ancestor closure and then prunes
//! whatever the slice left dangling, where [`crate::cmd::subset`] keeps the
//! tagged classes and bridges the hierarchy across the ones it drops. The two
//! products differ, so the two stay separate code paths.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use anyhow::Result;
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationSubject, AnnotationValue, ClassExpression as CE,
    Component, DeclareObjectProperty, Literal, ObjectPropertyExpression as OPE, SubObjectPropertyExpression,
};

use horned_owl::model::MutableOntology as _;

use crate::model::{Model, Str};

/// `owltools --extract-ontology-subset [--fill-gaps] --subset NAME`.
#[derive(ClapArgs)]
pub struct SubsetArgs {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// The named `oboInOwl:inSubset` slice (e.g. `common_anatomy`).
    #[arg(short, long)]
    pub subset: String,
    /// Extend the subset to its full graph-ancestor closure before slicing.
    #[arg(long = "fill-gaps", num_args = 0..=1, default_missing_value = "true", default_value = "false")]
    pub fill_gaps: bool,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run_subset(args: SubsetArgs) -> Result<()> {
    step_subset(None, &args)?;
    Ok(())
}

/// Entry point for the `owltools` argv token — the name UBERON's composite
/// `-basic` and `common-anatomy` recipes invoke these operations under. A recipe
/// line such as
///   `owltools --use-catalog composite-metazoan.owl --extract-mingraph
///    --remove-axiom-annotations --make-subset-by-properties -f PROPS
///    -o -f obo --no-check out.tmp`
/// arrives here whole through the `owltools` shim the build writes onto the
/// recipe's PATH, which re-executes this binary. Such a line runs through the
/// shell path because it also greps and annotates. Input is the first
/// positional; the ops run in order; the output section begins at `-o`
/// (`-f FMT` then the file).
pub fn owltools_main(args: &[String]) -> i32 {
    // What it reads is read in the profile it saves in: see
    // `Model::owlapi_456`.
    match crate::io::obo::reading_456(|| owltools_run(args)) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("owltools: {e:#}");
            1
        }
    }
}

/// A property `--extract-properties` is given, by its label, its shorthand or its
/// identifier, and whether it is one of a `--list`.
struct NamedProperty {
    name: String,
    listed: bool,
}

enum OwltoolsAct {
    /// `--extract-mingraph [--idspace SPACE] [-a]`.
    Mingraph { idspace: Option<String>, keep_annotations: bool },
    RemoveAxiomAnnotations,
    MakeSubsetByProps(Vec<String>),
    OntologySubset { subset: String, fill_gaps: bool },
    /// `--merge-support-ontologies [-l]`: fold every ontology after the first into
    /// it; with `-l`, but for the labels of what the first labels itself.
    MergeSupport { keep_labels: bool },
    /// `--merge-imports-closure`: the axioms of every ontology the source
    /// imports become the source's own.
    MergeImportsClosure,
    /// `--merge-axiom-annotations`: the source's axioms that differ only in
    /// their annotations become one axiom that has them all.
    MergeAxiomAnnotations,
    /// `--run-reasoner [-r NAME] [-u] [-m FILE] [-x]`.
    RunReasoner { list_unsat: bool, remove_unsat: bool, module: Option<String> },
    /// `--merge-equivalence-sets [-s PREFIX SCORE]… [-l PREFIX SCORE]…
    /// [-c PREFIX SCORE]… [-d PREFIX SCORE]… [-P PREFIX]… [-x]`: a set's leader,
    /// and the member its labels, comments and definitions are kept of, by
    /// prefix; the prefixes two classes of which are not merged; and whether the
    /// cross-references between annotated classes go.
    MergeEquivalenceSets(crate::cmd::merge_equivalent_sets::Options),
    /// `--remove-dangling`.
    RemoveDangling,
    /// `--remove-subset [-d|--keep-dangling] SUBSET`.
    RemoveSubset { subset: String, keep_dangling: bool },
    /// `--build-property-view-ontology|--bpvo …`.
    PropertyView(crate::cmd::owltools_view::Options),
    /// `--list-cycles [-f|--fail-on-cycle]`.
    ListCycles { fail: bool },
    /// `--extract-properties [-s|--subproperties] [--no-shorthand] [-p PROP]…
    /// [--list PROP… //]`.
    ExtractProperties { props: Vec<NamedProperty>, subproperties: bool, shorthand: bool },
    /// `--remove-tbox`.
    RemoveTbox,
    /// `--remove-annotation-assertions -r [-l] [-s] [-d]`: the properties whose
    /// assertions stay.
    KeepAnnotations(Vec<&'static str>),
    /// `--set-ontology-id [-v|--version-iri IRI] IRI`.
    SetOntologyId { iri: String, version: Option<String> },
    /// `--export-parents [-p LIST] [-o FILE]`: a table of every class's direct
    /// inferred parents over each listed property.
    ExportParents { props: Vec<String>, output: Option<String> },
    /// `--ontology-to-markdown [-l LEVEL] DIR`: a page for each entity.
    Markdown { dir: String, level: i32 },
    /// An ontology named after an operation: it joins the support ontologies there.
    Support,
    /// `-o|--output [-f FORMAT [--no-check]] FILE`: write the ontology as it stands
    /// there. The operations after it go on from the same ontology.
    Write { file: String, format: crate::io::Format, checked: bool },
}

fn owltools_run(args: &[String]) -> Result<i32> {
    use anyhow::Context;
    // Any number of ontologies may precede the first operation: the FIRST is the
    // source ontology and the rest are SUPPORT ontologies, which
    // `--merge-support-ontologies` then folds in. MONDO's `debug.owl` passes
    // three (`mondo-edit.obo disjoint_sibs.owl imports/equivalencies.owl`).
    let mut inputs: Vec<String> = Vec::new();
    let mut acts: Vec<OwltoolsAct> = Vec::new();
    // `--no-check` holds for every OBO file written after it.
    let mut checked = true;
    // The reasoner a view is worked out with, which any operation before it may name.
    let mut reasoner = "hermit".to_string();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            // Logging level only — `CommandRunner` sets a log4j level and nothing
            // about the output changes. Failing on them (as an unknown `--` op)
            // stopped MONDO's `debug.owl` and `test_nomerge` before their first
            // real operation.
            "--use-catalog" | "--silence-elk" | "--no-logging" | "--log-error"
            | "--log-warning" | "--log-info" | "--log-debug" | "--no-debug"
            | "--monitor-memory" => {}
            "--merge-support-ontologies" => {
                let mut keep_labels = false;
                while args.get(i + 1).is_some_and(|a| a == "-l" || a == "--labels") {
                    keep_labels = true;
                    i += 1;
                }
                acts.push(OwltoolsAct::MergeSupport { keep_labels });
            }
            "--merge-imports-closure" | "--merge-import-closure" => {
                acts.push(OwltoolsAct::MergeImportsClosure);
                // `--ni` drops the import declarations, which the merge does
                // without it: they stand for axioms the ontology now holds.
                if args.get(i + 1).is_some_and(|a| a == "--ni") {
                    i += 1;
                }
            }
            "--merge-axiom-annotations" => acts.push(OwltoolsAct::MergeAxiomAnnotations),
            "--remove-dangling" => acts.push(OwltoolsAct::RemoveDangling),
            "--remove-subset" => {
                let mut keep_dangling = false;
                while args.get(i + 1).is_some_and(|a| a == "-d" || a == "--keep-dangling") {
                    keep_dangling = true;
                    i += 1;
                }
                i += 1;
                let subset = args.get(i).context("owltools: --remove-subset names no subset")?.clone();
                acts.push(OwltoolsAct::RemoveSubset { subset, keep_dangling });
            }
            "--build-property-view-ontology" | "--bpvo" => {
                let (view, read) = crate::cmd::owltools_view::Options::read(&args[i + 1..], &reasoner)?;
                reasoner.clone_from(&view.reasoner);
                acts.push(OwltoolsAct::PropertyView(view));
                i += read;
            }
            "--export-parents" => {
                let mut props: Vec<String> = Vec::new();
                let mut out: Option<String> = None;
                let mut j = i + 1;
                while j < args.len() {
                    match args[j].as_str() {
                        "-p" | "--plist" => {
                            // The list runs to the next option.
                            j += 1;
                            while j < args.len() && !args[j].starts_with('-') {
                                props.push(args[j].clone());
                                j += 1;
                            }
                            continue;
                        }
                        "-o" | "--output" => {
                            out = args.get(j + 1).cloned();
                            j += 1;
                        }
                        _ => break,
                    }
                    j += 1;
                }
                acts.push(OwltoolsAct::ExportParents { props, output: out });
                i = j;
                continue;
            }
            "--list-cycles" => {
                let fail =
                    matches!(args.get(i + 1).map(String::as_str), Some("-f" | "--fail-on-cycle"));
                if fail {
                    i += 1;
                }
                acts.push(OwltoolsAct::ListCycles { fail });
            }
            // `--reasoner NAME` only selects which reasoner the later operations use, and
            // so do `--init-reasoner -r NAME` and `--run-reasoner -r NAME`. A view is worked
            // out with the one named; every other operation has the EL engine.
            "--reasoner" => {
                if let Some(name) = args.get(i + 1).filter(|a| !a.starts_with("--")) {
                    reasoner.clone_from(name);
                    i += 1;
                }
            }
            "--init-reasoner" => {
                while args.get(i + 1).is_some_and(|a| a == "-r") {
                    let name = args.get(i + 2).context("owltools: -r names no reasoner")?;
                    reasoner.clone_from(name);
                    i += 2;
                }
            }
            "--run-reasoner" => {
                let mut list_unsat = false;
                let mut remove_unsat = false;
                let mut module = None;
                let mut j = i + 1;
                while j < args.len() {
                    match args[j].as_str() {
                        "-r" | "--reasoner" => {
                            j += 1;
                            if let Some(name) = args.get(j) {
                                reasoner.clone_from(name);
                            }
                        }
                        "-u" | "--list-unsatisfiable" => list_unsat = true,
                        "-x" | "--remove-unsatisfiable" => {
                            remove_unsat = true;
                            list_unsat = true;
                        }
                        "-m" | "--unsatisfiable-module" => {
                            module = args.get(j + 1).cloned();
                            j += 1;
                        }
                        // Each of these changes what the command prints or
                        // writes, and none is implemented: refused by name.
                        opt @ ("--assert-implied" | "--indirect" | "-e" | "--show-explanation"
                        | "--trace-module-axioms") => {
                            anyhow::bail!("owltools --run-reasoner {opt} is not supported");
                        }
                        _ => break,
                    }
                    j += 1;
                }
                acts.push(OwltoolsAct::RunReasoner { list_unsat, remove_unsat, module });
                i = j;
                continue;
            }
            "--merge-equivalence-sets" => {
                use crate::cmd::merge_equivalent_sets::{Options, Scores};
                let (mut iri, mut label, mut comment, mut definition) = (vec![], vec![], vec![], vec![]);
                let (mut preserve, mut drop_xrefs) = (vec![], false);
                let mut j = i + 1;
                while j < args.len() {
                    let scores = match args[j].as_str() {
                        "-s" => &mut iri,
                        "-l" => &mut label,
                        "-c" => &mut comment,
                        "-d" => &mut definition,
                        "-P" | "--preserve" => {
                            preserve.push(args.get(j + 1).context("owltools: -P names no prefix")?.clone());
                            j += 2;
                            continue;
                        }
                        "-x" => {
                            drop_xrefs = true;
                            j += 1;
                            continue;
                        }
                        _ => break,
                    };
                    let (Some(prefix), Some(score)) = (args.get(j + 1), args.get(j + 2)) else {
                        anyhow::bail!("owltools: {} takes a prefix and a score", args[j]);
                    };
                    let score: f64 =
                        score.parse().with_context(|| format!("owltools: {score} is no score of {prefix}"))?;
                    scores.push((prefix.clone(), score));
                    j += 3;
                }
                let merge = Options {
                    iri: Scores::of_prefixes(iri),
                    label: Scores::of_prefixes(label),
                    comment: Scores::of_prefixes(comment),
                    definition: Scores::of_prefixes(definition),
                    preserve,
                    reasoner: crate::cmd::reason::ReasonerKind::Elk,
                    drop_xrefs,
                    imports_annotate: true,
                };
                acts.push(OwltoolsAct::MergeEquivalenceSets(merge));
                i = j;
                continue;
            }
            "--extract-mingraph" => {
                let (mut idspace, mut keep_annotations) = (None, false);
                while let Some(option) = args.get(i + 1) {
                    match option.as_str() {
                        "--idspace" => {
                            idspace = Some(args.get(i + 2).context("owltools: --idspace names no id space")?.clone());
                            i += 1;
                        }
                        "-a" | "--preserve-ontology-annotations" => keep_annotations = true,
                        _ => break,
                    }
                    i += 1;
                }
                acts.push(OwltoolsAct::Mingraph { idspace, keep_annotations });
            }
            "--remove-axiom-annotations" => acts.push(OwltoolsAct::RemoveAxiomAnnotations),
            "--make-subset-by-properties" => {
                let mut props = Vec::new();
                let mut j = i + 1;
                while j < args.len() {
                    let t = &args[j];
                    if t == "//" {
                        j += 1;
                        break;
                    }
                    if t == "-f" || t == "--force" || t == "-n" || t == "--no-remove-dangling" {
                        j += 1;
                        continue;
                    }
                    if t == "-o" || t.starts_with("--") {
                        break;
                    }
                    props.push(t.clone());
                    j += 1;
                }
                acts.push(OwltoolsAct::MakeSubsetByProps(props));
                i = j;
                continue;
            }
            "--extract-properties" => {
                let (mut props, mut subproperties, mut shorthand) = (Vec::new(), false, true);
                let mut named = false;
                i += 1;
                while let Some(option) = args.get(i) {
                    match option.as_str() {
                        "-p" | "--prop" => {
                            named = true;
                            let name = args.get(i + 1).context("owltools --extract-properties -p names no property")?;
                            props.push(NamedProperty { name: name.clone(), listed: false });
                            i += 1;
                        }
                        // A list ends at `//` or at the next option.
                        "--list" => {
                            named = true;
                            while let Some(name) = args.get(i + 1).filter(|a| *a != "//" && !a.starts_with('-')) {
                                props.push(NamedProperty { name: name.clone(), listed: true });
                                i += 1;
                            }
                            i += usize::from(args.get(i + 1).is_some_and(|a| a == "//"));
                        }
                        "-s" | "--subproperties" => subproperties = true,
                        "--no-shorthand" => shorthand = false,
                        _ => break,
                    }
                    i += 1;
                }
                if !named {
                    anyhow::bail!("owltools --extract-properties: no property is named (`-p PROP`, `--list PROP… //`)");
                }
                acts.push(OwltoolsAct::ExtractProperties { props, subproperties, shorthand });
                continue;
            }
            "--remove-tbox" => acts.push(OwltoolsAct::RemoveTbox),
            "--remove-annotation-assertions" => {
                let mut kept = OBSOLESCENCE.to_vec();
                let mut relations = false;
                while let Some(option) = args.get(i + 1) {
                    match option.as_str() {
                        "-r" | "--preserve-relations" => relations = true,
                        "-l" | "--preserve-labels" => kept.push(RDFS_LABEL),
                        "-s" | "--preserve-synonyms" => kept.extend(SYNONYMS),
                        "-d" | "--preserve-definitions" => kept.push("http://purl.obolibrary.org/obo/IAO_0000115"),
                        "-p" | "--preserve-property" => {
                            anyhow::bail!("owltools --remove-annotation-assertions {option} is not supported")
                        }
                        _ => break,
                    }
                    i += 1;
                }
                if !relations {
                    anyhow::bail!("owltools --remove-annotation-assertions is supported with -r alone");
                }
                acts.push(OwltoolsAct::KeepAnnotations(kept));
            }
            "--ontology-to-markdown" => {
                let mut level = 2;
                while args.get(i + 1).is_some_and(|a| a == "-l" || a == "--level") {
                    let value = args.get(i + 2).context("owltools: `-l` needs a level")?;
                    level = value.parse().map_err(|_| anyhow::anyhow!("owltools: `{value}` is no level"))?;
                    i += 2;
                }
                i += 1;
                let dir = args.get(i).context("owltools: --ontology-to-markdown needs a directory")?.clone();
                acts.push(OwltoolsAct::Markdown { dir, level });
            }
            "--set-ontology-id" => {
                let mut version = None;
                if args.get(i + 1).is_some_and(|a| a == "-v" || a == "--version-iri") {
                    version = args.get(i + 2).cloned();
                    i += 2;
                }
                let iri = args.get(i + 1).filter(|a| !a.starts_with('-'));
                let iri = iri.context("owltools --set-ontology-id names no IRI")?.clone();
                acts.push(OwltoolsAct::SetOntologyId { iri, version });
                i += 1;
            }
            "--extract-ontology-subset" => {
                let mut subset = String::new();
                let mut fill_gaps = false;
                let mut j = i + 1;
                while j < args.len() {
                    match args[j].as_str() {
                        "--fill-gaps" => fill_gaps = true,
                        "--minimal" => fill_gaps = false,
                        "-s" | "--subset" => {
                            if j + 1 < args.len() {
                                subset = args[j + 1].clone();
                                j += 1;
                            }
                        }
                        "-u" | "--iri" | "--uri" | "-i" | "--input-file" => {
                            j += 1;
                        }
                        t if t == "-o" || t.starts_with("--extract") || t.starts_with("--make") => {
                            break
                        }
                        _ => {}
                    }
                    j += 1;
                }
                acts.push(OwltoolsAct::OntologySubset { subset, fill_gaps });
                i = j;
                continue;
            }
            "-o" | "--output" => {
                // The format is `-f`, and RDF/XML when there is no `-f`. The file NAME
                // does not decide it — MONDO's `test_nomerge` writes to a path with no
                // extension at all, and reading the name would leave that check unable
                // to run.
                let mut format = crate::io::Format::RdfXml;
                while args.get(i + 1).is_some_and(|a| a == "-f") {
                    format = output_format(args.get(i + 2).with_context(|| format!("owltools: {a} -f names no format"))?)?;
                    i += 2;
                    if format == crate::io::Format::Obo
                        && args.get(i + 1).is_some_and(|a| a == "-n" || a == "--no-check")
                    {
                        checked = false;
                        i += 1;
                    }
                }
                let file = args.get(i + 1).filter(|a| !a.starts_with('-'));
                let file = file.with_context(|| format!("owltools: {a} names no file"))?.clone();
                acts.push(OwltoolsAct::Write { file, format, checked });
                i += 1;
            }
            // An operation owlmake does not implement must FAIL. Silently ignoring
            // it and exiting 0 turns "owlmake cannot do this" into "the check
            // passed": MONDO's test target reaches this parser for `debug.owl`,
            // `debug_inference_check.owl` and `test_nomerge`, and a no-op would
            // report each of those checks as having succeeded.
            s if s.starts_with("--") => {
                anyhow::bail!(
                    "owltools operation `{s}` is not implemented by owlmake\n                     (owlmake reimplements the owltools operations ODK builds use;                      an unimplemented one must fail rather than silently do nothing)"
                );
            }
            s if s.starts_with('-') => anyhow::bail!("owltools: `{s}` is no option of what stands before it"),
            s => {
                inputs.push(s.to_string());
                if !acts.is_empty() {
                    acts.push(OwltoolsAct::Support);
                }
            }
        }
        i += 1;
    }

    let _strings_apart = crate::io::turtle::tell_strings_apart();
    let _atoms_hashed = crate::io::hash_rule_atoms();
    let (first, rest) = inputs.split_first().context("owltools: no input ontology given")?;
    let input = std::path::Path::new(first);
    // An ontology is named by its file or by its address, which is the file the catalog
    // maps it to, where that does, and is fetched where it does not.
    let open = |name: &str| {
        let read = || match ["file:", "http:", "https:"].iter().any(|scheme| name.starts_with(scheme)) {
            true => crate::cmd::load_iri_via_catalog(name, None, &crate::cmd::import_catalog(None, Some(input))?),
            false => crate::io::load(std::path::Path::new(name)),
        };
        crate::cmd::load_before_imports(None, Some(input), read).with_context(|| format!("owltools: loading {name}"))
    };
    let mut model = open(first)?;
    // The input's `owl:imports` closure is loaded too (resolved through a
    // sibling catalog when one exists): the reasoner and the module extractor
    // must see the closure's axioms, while a save still writes only the root
    // ontology's own components.
    crate::cmd::resolve_imports_auto(&mut model, None, Some(input))
        .with_context(|| format!("owltools: resolving imports of {first}"))?;
    let mut named: std::collections::VecDeque<Model> = Default::default();
    for p in rest {
        let mut read = open(p)?;
        // What it imports is found where the source ontology's imports are, is read
        // with it, and is not part of it.
        crate::cmd::resolve_imports_auto(&mut read, None, Some(input))
            .with_context(|| format!("owltools: resolving imports of {p}"))?;
        crate::cmd::set_imports_apart(&mut read);
        named.push_back(read);
    }
    let names = if named.is_empty() { Vec::new() } else { ontology_names(std::iter::once(&model).chain(&named)) };
    let mut names = names.into_iter().skip(1);
    // The support ontologies, each by what it is called: those named before the first
    // operation, and each of the others from where the line names it.
    let mut support: Vec<(Model, String)> = Vec::new();
    let mut join = |model: &mut Model, support: &mut Vec<(Model, String)>| {
        let (Some(read), Some(name)) = (named.pop_front(), names.next()) else { return };
        // A functional write names an entity by the labels of every document read.
        if model.banner_docs.is_empty() {
            model.banner_docs.push(crate::cmd::banner_doc_of(model, true));
        }
        add_documents(model, Vec::from([crate::cmd::banner_doc_of(&read, false)]));
        add_documents(model, read.banner_docs.iter().filter(|doc| !doc.root).cloned().collect());
        support.push((read, name));
    };
    let later = acts.iter().filter(|act| matches!(act, OwltoolsAct::Support)).count();
    for _ in later..rest.len() {
        join(&mut model, &mut support);
    }
    let mut acts = acts.into_iter().peekable();
    while let Some(act) = acts.next() {
        model = match act {
            OwltoolsAct::Support => {
                join(&mut model, &mut support);
                model
            }
            // What is written is a copy where the ontology is still wanted.
            OwltoolsAct::Write { file, format, checked } if acts.peek().is_none() => {
                write_ontology(model, &file, format, checked)?;
                return Ok(0);
            }
            OwltoolsAct::Write { file, format, checked } => {
                write_ontology(model.clone(), &file, format, checked)?;
                model
            }
            OwltoolsAct::ExportParents { props, output } => {
                export_parents(&model, &props, output.as_deref())?;
                model
            }
            OwltoolsAct::ExtractProperties { props, subproperties, shorthand } => {
                extract_properties(&model, &props, subproperties, shorthand)?
            }
            OwltoolsAct::Markdown { dir, level } => {
                crate::cmd::owltools_markdown::write(&model, std::path::Path::new(&dir), level)?;
                model
            }
            OwltoolsAct::RemoveTbox => remove_tbox(model),
            OwltoolsAct::KeepAnnotations(kept) => keep_annotations(model, &kept),
            OwltoolsAct::SetOntologyId { iri, version } => {
                set_ontology_id(&mut model, &iri, version.as_deref());
                model
            }
            OwltoolsAct::Mingraph { idspace, keep_annotations } => {
                extract_mingraph(model, idspace.as_deref(), keep_annotations)?
            }
            OwltoolsAct::RemoveAxiomAnnotations => remove_axiom_annotations(model),
            OwltoolsAct::MakeSubsetByProps(props) => make_subset_by_properties(model, &props),
            OwltoolsAct::OntologySubset { subset, fill_gaps } => {
                extract_ontology_subset(model, &subset, fill_gaps)
            }
            OwltoolsAct::MergeSupport { keep_labels } => {
                let merged = merge_support_ontologies(model, std::mem::take(&mut support), keep_labels)?;
                with_its_imports(merged, input).with_context(|| format!("owltools: resolving imports of {first}"))?
            }
            OwltoolsAct::MergeImportsClosure => merge_imports_closure(model)?,
            OwltoolsAct::MergeAxiomAnnotations => crate::cmd::repair::repair_with(
                model,
                &crate::cmd::repair::RepairOptions { merge_axiom_annotations: true, ..Default::default() },
            ),
            OwltoolsAct::RemoveDangling => remove_dangling(model),
            OwltoolsAct::RemoveSubset { subset, keep_dangling } => {
                let model = remove_subset(model, &support, &subset);
                if keep_dangling { model } else { remove_dangling(model) }
            }
            OwltoolsAct::PropertyView(options) => property_view(model, &mut support, &options)?,
            OwltoolsAct::ListCycles { fail } => {
                let cycles = list_cycles(std::iter::once(&model).chain(support.iter().map(|(read, _)| read)));
                if cycles > 0 && fail {
                    return Ok(1);
                }
                model
            }
            OwltoolsAct::RunReasoner { list_unsat, remove_unsat, module } => {
                match run_reasoner(model, list_unsat, remove_unsat, module.as_deref())? {
                    Some(m) => m,
                    None => return Ok(1),
                }
            }
            OwltoolsAct::MergeEquivalenceSets(merge) => {
                let mut merged = crate::cmd::merge_equivalent_sets::merge_equivalent_sets(model, &merge)?;
                // The operations after it work on the imports as well.
                crate::cmd::take_imports_back(&mut merged);
                merged
            }
        };
    }
    Ok(0)
}

/// The format `-o -f NAME` names.
fn output_format(name: &str) -> Result<crate::io::Format> {
    match name {
        "xml" => Ok(crate::io::Format::OwlXml),
        name => crate::io::Format::from_name(name),
    }
}

/// `owltools -o`: write `model` to `file`, a path or a `file://` IRI. With `checked`
/// off, `--no-check`, an OBO file is written from its own frames alone: they are not
/// checked, and nothing but them names what a clause is about.
fn write_ontology(mut model: Model, file: &str, format: crate::io::Format, checked: bool) -> Result<()> {
    take_profile(&mut model, format);
    model.obo_structure_check = checked;
    model.obo_axioms_labelled = checked;
    if let Some(closure) = model.imports_closure.as_mut().filter(|_| !checked) {
        closure.labels.clear();
    }
    // The save writes the ROOT ontology: inlined-closure axioms come back
    // out and the `owl:imports` declarations go back in.
    crate::cmd::set_imports_apart(&mut model);
    let path = match crate::io::file_iri_path(file).filter(|_| file.starts_with("file://")) {
        Some(path) => path,
        None => PathBuf::from(file),
    };
    crate::io::save_as(&mut model, &path, format)
}

/// Make `model` ready to be written in `format` as this command writes: in the
/// profile of [`Model::owlapi_456`], where every anonymous class expression is
/// rendered in full at each reference and the document carries no `rdf:nodeID`.
/// Functional syntax alone keeps the prefixes of the source. RDF/XML has one made of
/// each namespace an element is named in, so a source's `oio:` is `oboInOwl:`.
///
/// A source in Manchester syntax has a prefix that no `Prefix:` of it states, `dc:`,
/// and one that states it has its own.
fn take_profile(model: &mut Model, format: crate::io::Format) {
    use crate::io::Format;
    model.owlapi_456 = true;
    if format != Format::Functional {
        model.new_document_format();
    } else if model.syntax == Some(Format::Manchester) && !model.rdf_prefixes.iter().any(|(p, _)| p == "dc") {
        model.rdf_prefixes.push(("dc".to_string(), "http://purl.org/dc/elements/1.1/".to_string()));
    }
}

/// What the run calls each of the ontologies it was given, in the order they were
/// read: by its IRI and its version IRI, and one with no IRI by a number,
/// `Anonymous-4`.
///
/// Reading a document takes as many numbers as its syntax needs, and one more in
/// functional or Manchester syntax where the ontology has no IRI; the documents it
/// imports, those not read before, take theirs after it. An ontology is called by
/// the first, second or third of its document's own. An OBO document always gives
/// its ontology an IRI.
fn ontology_names<'a>(inputs: impl Iterator<Item = &'a Model>) -> Vec<String> {
    use crate::io::Format;
    let mut taken = 0;
    let mut read: Vec<crate::model::BannerDoc> = Vec::new();
    let mut names = Vec::new();
    for input in inputs {
        let own = crate::cmd::banner_doc_of(input, true);
        let imported = input.banner_docs.iter().filter(|doc| !doc.root).cloned();
        let mut docs = Vec::from([own]);
        docs.extend(imported.filter(|doc| !read.contains(doc)));
        for (i, doc) in docs.iter().enumerate() {
            let named = doc.iri.is_some();
            let (own, takes) = match doc.syntax {
                Some(Format::Functional) => (2, if named { 2 } else { 3 }),
                Some(Format::Manchester) => (3, if named { 3 } else { 4 }),
                Some(Format::Obo) => (1, 4),
                _ => (1, 2),
            };
            if i == 0 {
                names.push(match (&doc.iri, doc.syntax) {
                    (Some(iri), _) => ontology_name(iri, doc.version.as_deref()),
                    (None, Some(Format::Obo)) => ontology_name(OBO_WITH_NO_NAME, None),
                    (None, _) => format!("Anonymous-{}", taken + own),
                });
            }
            taken += takes;
        }
        read.append(&mut docs);
    }
    names
}

/// The IRI of an OBO document's ontology where its header has no `ontology:`.
const OBO_WITH_NO_NAME: &str = "http://purl.obolibrary.org/obo/TEMP";

/// What an ontology is called by its IRI and its version IRI.
fn ontology_name(iri: &str, version: Option<&str>) -> String {
    format!("OntologyIRI(<{iri}>) VersionIRI(<{}>)", version.unwrap_or("null"))
}

/// The comment that says an ontology holds `merged`, called `name`
/// ([`ontology_names`]): how many axioms it has, and how many of those are
/// logical. A plain string and the same one typed `xsd:string` make one axiom.
fn includes(merged: &Model, name: &str) -> String {
    let (mut axioms, mut logical) = (0, 0);
    let mut typed: HashSet<AnnotatedComponent<Str>> = HashSet::new();
    for ac in merged.ont.iter() {
        if matches!(
            ac.component,
            Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) | Component::OntologyAnnotation(_)
        ) {
            continue;
        }
        if let std::borrow::Cow::Owned(untyped) = crate::strings::untyped(ac) {
            if merged.ont.i().contains(&untyped) || !typed.insert(untyped) {
                continue;
            }
        }
        axioms += 1;
        logical += usize::from(crate::cmd::select::is_logical(&ac.component));
    }
    format!("Includes Ontology(OntologyID({name})) [Axioms: {axioms} Logical Axioms: {logical}]")
}

/// `owltools --merge-support-ontologies [-l]`: `model` with the axioms and the
/// imports of each of `support`, and a comment that names it and counts its axioms.
/// With `keep_labels`, an entity that has a label is given no other.
///
/// The ontology that is returned holds none of what its imports lent it: what it
/// imports may have changed ([`with_its_imports`]).
fn merge_support_ontologies(
    mut model: Model,
    support: Vec<(Model, String)>,
    keep_labels: bool,
) -> Result<Model> {
    crate::cmd::set_imports_apart(&mut model);
    let label_of = |ac: &AnnotatedComponent<Str>| match &ac.component {
        Component::AnnotationAssertion(a) if &*a.ann.ap.0 == RDFS_LABEL => match (&a.subject, &a.ann.av) {
            (AnnotationSubject::IRI(iri), AnnotationValue::Literal(_)) => Some(iri.to_string()),
            _ => None,
        },
        _ => None,
    };
    let mut comments: Vec<String> = Vec::new();
    for (mut merged, name) in support {
        comments.push(RDFS_COMMENT.to_string());
        comments.push(includes(&merged, &name));
        if keep_labels {
            let labelled: HashSet<String> = model.ont.iter().filter_map(label_of).collect();
            let gone: Vec<_> = merged
                .ont
                .iter()
                .filter(|ac| match &ac.component {
                    Component::AnnotationAssertion(a) if &*a.ann.ap.0 == RDFS_LABEL => {
                        matches!(&a.subject, AnnotationSubject::IRI(iri) if labelled.contains(&**iri))
                    }
                    _ => false,
                })
                .cloned()
                .collect();
            for ac in gone {
                merged.ont.remove(&ac);
            }
        }
        crate::cmd::merge::merge_into(&mut model, &merged, &Default::default());
        for ac in merged.ont.iter().filter(|ac| matches!(ac.component, Component::Import(_))) {
            model.ont.insert(ac.clone());
        }
    }
    if comments.is_empty() {
        return Ok(model);
    }
    crate::cmd::annotate::annotate(model, None, None, &comments, &[], false)
}

/// Add `read` to the documents that name what `model` holds, each once.
fn add_documents(model: &mut Model, read: Vec<crate::model::BannerDoc>) {
    for doc in read {
        if !model.banner_docs.contains(&doc) {
            model.banner_docs.push(doc);
        }
    }
}

/// `model` with what its imports lend it: the content held apart from it, or, where
/// it has come to import something else, that of the closure read anew from where
/// the ontology at `input` finds its imports.
fn with_its_imports(mut model: Model, input: &std::path::Path) -> Result<Model> {
    if !crate::cmd::take_imports_back(&mut model) {
        model.imports_closure = None;
        let (root, read) = std::mem::take(&mut model.banner_docs).into_iter().partition(|doc| doc.root);
        model.banner_docs = root;
        crate::cmd::resolve_imports_auto(&mut model, None, Some(input))?;
        add_documents(&mut model, read);
    }
    Ok(model)
}

/// `owltools --merge-imports-closure`: what `model`'s imports lent it becomes
/// its own, and it imports nothing. A comment on the ontology names each one
/// merged, with the number of its axioms.
fn merge_imports_closure(mut model: Model) -> Result<Model> {
    use anyhow::Context;
    if model.import_sources.is_empty() {
        return Ok(model);
    }
    let mut comments: Vec<String> = Vec::new();
    for source in std::mem::take(&mut model.import_sources) {
        let mut imported = match &source.path {
            Some(path) => crate::io::load_import(path)?,
            None => crate::io::load_import_iri(&source.iri)?,
        };
        model.imports_changed.give(&source, &mut imported);
        let (iri, version) = crate::cmd::annotate::ontology_iris(&imported);
        let iri = iri.with_context(|| {
            format!("owltools --merge-imports-closure: the import <{}> is an ontology with no IRI", source.iri)
        })?;
        comments.push(RDFS_COMMENT.to_string());
        comments.push(includes(&imported, &ontology_name(&iri, version.as_deref())));
    }
    model.detach_import_closure();
    crate::cmd::annotate::annotate(model, None, None, &comments, &[], false)
}

/// `owltools --set-ontology-id [-v VERSION] IRI`: the ontology's IRI, and its
/// version IRI, which it has none of where none is given.
pub(crate) fn set_ontology_id(model: &mut Model, iri: &str, version: Option<&str>) {
    let old: Vec<_> =
        model.ont.iter().filter(|ac| matches!(ac.component, Component::OntologyID(_))).cloned().collect();
    for id in old {
        model.ont.remove(&id);
    }
    model.ont.insert(Component::OntologyID(horned_owl::model::OntologyID {
        iri: Some(model.build.iri(iri)),
        viri: version.map(|v| model.build.iri(v)),
    }));
}

/// `owltools --remove-tbox`: `model` without its classes — their declarations,
/// their annotations and the axioms that relate one class expression to another.
/// What a property, an individual or a key says of a class stays.
fn remove_tbox(mut model: Model) -> Model {
    let classes = crate::cmd::select::entities(&model).classes;
    let gone: Vec<_> = model
        .ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::DeclareClass(_)
            | Component::SubClassOf(_)
            | Component::EquivalentClasses(_)
            | Component::DisjointClasses(_)
            | Component::DisjointUnion(_) => true,
            Component::AnnotationAssertion(a) => {
                matches!(&a.subject, AnnotationSubject::IRI(iri) if classes.contains(&**iri))
            }
            _ => false,
        })
        .cloned()
        .collect();
    for ac in gone {
        model.ont.remove(&ac);
    }
    model
}

/// What `--remove-annotation-assertions` always keeps: that an entity is obsolete
/// and what to use for it.
const OBSOLESCENCE: [&str; 3] = [
    "http://www.w3.org/2002/07/owl#deprecated",
    "http://purl.obolibrary.org/obo/IAO_0100001",
    "http://www.geneontology.org/formats/oboInOwl#consider",
];

/// The synonyms `--remove-annotation-assertions -s` keeps.
const SYNONYMS: [&str; 4] = [
    "http://www.geneontology.org/formats/oboInOwl#hasExactSynonym",
    "http://www.geneontology.org/formats/oboInOwl#hasRelatedSynonym",
    "http://www.geneontology.org/formats/oboInOwl#hasBroadSynonym",
    "http://www.geneontology.org/formats/oboInOwl#hasNarrowSynonym",
];

/// `owltools --remove-annotation-assertions -r`: `model` with no annotation of an
/// entity but those of the properties `kept`, each with the annotations it
/// carries itself. The ontology's own annotations stay.
fn keep_annotations(mut model: Model, kept: &[&str]) -> Model {
    let gone: Vec<_> = model
        .ont
        .iter()
        .filter(|ac| matches!(&ac.component, Component::AnnotationAssertion(a) if !kept.contains(&&*a.ann.ap.0)))
        .cloned()
        .collect();
    for ac in gone {
        model.ont.remove(&ac);
    }
    model
}

/// The object property of `known`, those of `model`, that `name` names: by its label, its
/// shorthand, its IRI, or its identifier, `BFO:0000050` or `BFO_0000050`.
fn known_property(model: &Model, known: &HashSet<String>, name: &str) -> Option<String> {
    let is_property = |iri: &String| known.contains(iri.as_str());
    let identified = |id: &str| Some(crate::io::obo::expand_obo_id(id)).filter(is_property);
    let named = resolve_property(model, name).filter(is_property);
    named.or_else(|| identified(name)).or_else(|| identified(&name.replacen('_', ":", 1)))
}

/// The IRI of an ontology `--extract-properties` makes, until
/// `--set-ontology-id` names it.
const EXTRACTED_PROPERTIES: &str = "http://purl.obolibrary.org/obo/temporary/properties";

/// `owltools --extract-properties`: a new ontology of the object properties
/// `names` name, and of every property they are described with
/// ([`described_properties`]).
fn extract_properties(model: &Model, names: &[NamedProperty], subproperties: bool, shorthand: bool) -> Result<Model> {
    let known = crate::cmd::select::entities(model).object_properties;
    let mut waiting: Vec<String> = Vec::new();
    for NamedProperty { name, listed } in names {
        match known_property(model, &known, name) {
            Some(iri) => waiting.push(iri),
            // An IRI, or an identifier in a list, that no property has is one
            // nothing is said of.
            None if name.starts_with("http") || (*listed && !name.contains(' ')) => {
                eprintln!("warning: owltools --extract-properties: no object property is called `{name}`");
            }
            None => anyhow::bail!("owltools --extract-properties: no object property is called `{name}`"),
        }
    }
    let labels = owltools_labels(model);
    let (properties, mut ont) =
        described_properties(model, waiting, subproperties, shorthand.then_some(&labels))?;
    crate::dosdp::declare_signature(&mut ont, &model.build);
    let mut out = Model::from_parts(ont, Default::default());
    out.new_document_format();
    out.banner_labels = labels
        .into_iter()
        .filter(|(iri, _)| properties.contains(iri))
        .map(|(iri, label)| (iri, crate::model::DocLabel::Literal(label)))
        .collect();
    set_ontology_id(&mut out, EXTRACTED_PROPERTIES, None);
    Ok(out)
}

/// The object properties `from` and every one they are described with, and the
/// axioms that describe them, a declaration of each among them.
///
/// It takes, for each property, the annotations of it and the axioms about it —
/// its super-properties, equivalents, disjoints and inverses, its domain and
/// range, its characteristics — and goes on to every property one of those
/// mentions; with `subproperties`, to the property's sub-properties too. The
/// axioms are the source ontology's own, not those of what it imports. A property
/// chain, a rule and an axiom about a class say nothing of one property and stay
/// behind.
///
/// With `labels`, a property that has one is given the identifier it has in OBO
/// as an `oboInOwl:hasDbXref`, and its label with `_` for each space as an
/// `oboInOwl:shorthand`: OBO output then names it so. One the ontology states as
/// a string already is not stated twice.
fn described_properties(
    model: &Model,
    from: Vec<String>,
    subproperties: bool,
    labels: Option<&HashMap<String, String>>,
) -> Result<(BTreeSet<String>, crate::model::Onto)> {
    use std::collections::BTreeMap;
    const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

    // What there is to say of each property, and its sub-properties.
    let mut about: BTreeMap<String, Vec<&AnnotatedComponent<Str>>> = BTreeMap::new();
    let mut subs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let named = |ope: &OPE<Str>| match ope {
        OPE::ObjectProperty(p) => Some(p.0.to_string()),
        OPE::InverseObjectProperty(_) => None,
    };
    for ac in model.ont.iter().filter(|ac| !model.imported_components.contains(*ac)) {
        let subjects: Vec<String> = match &ac.component {
            Component::AnnotationAssertion(a) => match &a.subject {
                AnnotationSubject::IRI(iri) => vec![iri.to_string()],
                AnnotationSubject::AnonymousIndividual(_) => vec![],
            },
            Component::SubObjectPropertyOf(a) => {
                let SubObjectPropertyExpression::ObjectPropertyExpression(sub) = &a.sub else { continue };
                if let Some(sup) = named(&a.sup) {
                    let Some(sub) = named(sub) else {
                        if subproperties {
                            anyhow::bail!(
                                "owltools --extract-properties: the inverse of a property is a sub-property of <{sup}>, \
                                 and only a property can be extracted"
                            );
                        }
                        continue;
                    };
                    subs.entry(sup).or_default().push(sub);
                }
                named(sub).into_iter().collect()
            }
            Component::EquivalentObjectProperties(a) => a.0.iter().filter_map(named).collect(),
            Component::DisjointObjectProperties(a) => a.0.iter().filter_map(named).collect(),
            Component::InverseObjectProperties(a) => [&a.0, &a.1].into_iter().filter_map(named).collect(),
            Component::ObjectPropertyDomain(a) => named(&a.ope).into_iter().collect(),
            Component::ObjectPropertyRange(a) => named(&a.ope).into_iter().collect(),
            Component::FunctionalObjectProperty(a) => named(&a.0).into_iter().collect(),
            Component::InverseFunctionalObjectProperty(a) => named(&a.0).into_iter().collect(),
            Component::ReflexiveObjectProperty(a) => named(&a.0).into_iter().collect(),
            Component::IrreflexiveObjectProperty(a) => named(&a.0).into_iter().collect(),
            Component::SymmetricObjectProperty(a) => named(&a.0).into_iter().collect(),
            Component::AsymmetricObjectProperty(a) => named(&a.0).into_iter().collect(),
            Component::TransitiveObjectProperty(a) => named(&a.0).into_iter().collect(),
            _ => vec![],
        };
        for subject in subjects {
            about.entry(subject).or_default().push(ac);
        }
    }

    let mut waiting = from;
    let mut properties: BTreeSet<String> = BTreeSet::new();
    let mut ont = crate::model::Onto::new();
    while let Some(property) = waiting.pop() {
        if !properties.insert(property.clone()) {
            continue;
        }
        for ac in about.get(&property).into_iter().flatten() {
            waiting.extend(object_properties_in(&ac.component));
            ont.insert((*ac).clone());
        }
        if subproperties {
            waiting.extend(subs.get(&property).into_iter().flatten().cloned());
        }
    }

    let b = &model.build;
    for property in &properties {
        ont.insert(Component::DeclareObjectProperty(DeclareObjectProperty(b.object_property(property.as_str()))));
        let Some(label) = labels.and_then(|labels| labels.get(property)) else { continue };
        for (ap, text) in [
            (SHORTHAND, label.replace(' ', "_")),
            (HAS_DBXREF, crate::io::obo::iri_identifier(property)),
        ] {
            let say = |av: Literal<Str>| {
                AnnotatedComponent::from(Component::AnnotationAssertion(AnnotationAssertion {
                    subject: b.iri(property.as_str()).into(),
                    ann: Annotation {
                        ap: b.annotation_property(ap),
                        av: AnnotationValue::Literal(av),
                        ann: Default::default(),
                    },
                }))
            };
            if !ont.i().contains(&say(Literal::Simple { literal: text.clone() })) {
                ont.insert(say(Literal::Datatype { literal: text, datatype_iri: b.iri(XSD_STRING) }));
            }
        }
    }
    Ok((properties, ont))
}

/// `owltools --extract-mingraph` / `--remove-axiom-annotations` (no operands).
#[derive(ClapArgs)]
pub struct SimpleArgs {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

/// `owltools --make-subset-by-properties [-f] PROPS…`.
#[derive(ClapArgs)]
pub struct MakeSubsetByPropsArgs {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// Force-remove dangling axioms; always on in owlmake.
    #[arg(short = 'f', long = "force", num_args = 0, default_value_t = false)]
    pub force: bool,
    /// The object-property keep-list (CURIE / IRI / label / shorthand).
    #[arg(value_name = "PROPS", trailing_var_arg = true)]
    pub props: Vec<String>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn step_mingraph(piped: Option<Model>, args: &SimpleArgs) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let mut model = extract_mingraph(model, None, false)?;
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

pub fn run_mingraph(args: SimpleArgs) -> Result<()> {
    step_mingraph(None, &args)?;
    Ok(())
}

pub fn step_remove_axiom_annotations(piped: Option<Model>, args: &SimpleArgs) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let mut model = remove_axiom_annotations(model);
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

pub fn run_remove_axiom_annotations(args: SimpleArgs) -> Result<()> {
    step_remove_axiom_annotations(None, &args)?;
    Ok(())
}

pub fn step_make_subset_by_properties(
    piped: Option<Model>,
    args: &MakeSubsetByPropsArgs,
) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let mut model = make_subset_by_properties(model, &args.props);
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

pub fn run_make_subset_by_properties(args: MakeSubsetByPropsArgs) -> Result<()> {
    step_make_subset_by_properties(None, &args)?;
    Ok(())
}

pub fn step_subset(piped: Option<Model>, args: &SubsetArgs) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let mut model = extract_ontology_subset(model, &args.subset, args.fill_gaps);
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

const IN_SUBSET: &str = "http://www.geneontology.org/formats/oboInOwl#inSubset";
/// The property an ontology states the OBO id of an entity with.
const OBO_ID: &str = "http://www.geneontology.org/formats/oboInOwl#id";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const RDFS_COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";

/// The local name of an IRI (after the last `#` or `/`).
fn local_name(iri: &str) -> &str {
    iri.rsplit(['#', '/']).next().unwrap_or(iri)
}

/// Classes carrying `oboInOwl:inSubset` whose value names `subset_name`
/// (by full IRI or by local name).
fn inset_seed(model: &Model, subset_name: &str) -> HashSet<String> {
    let mut seed = HashSet::new();
    for ac in model.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        if aa.ann.ap.0.as_ref() != IN_SUBSET {
            continue;
        }
        let AnnotationSubject::IRI(subj) = &aa.subject else { continue };
        let matches = match &aa.ann.av {
            AnnotationValue::IRI(v) => {
                let v = v.as_ref();
                v == subset_name || local_name(v) == subset_name
            }
            AnnotationValue::Literal(l) => {
                let v = l.literal();
                v == subset_name || local_name(v) == subset_name
            }
            _ => false,
        };
        if matches {
            seed.insert(subj.as_ref().to_string());
        }
    }
    seed
}

/// The upward graph edges `--extract-ontology-subset --fill-gaps` walks: each
/// named class maps to the named classes its superclass expressions and its
/// equivalence partners point at. Extending the seed over these edges is what
/// fills the gaps — a kept class keeps its ancestors instead of leaving a
/// superclass reference behind for the dangling prune to delete.
fn outgoing_named(model: &Model) -> HashMap<String, HashSet<String>> {
    let mut edges: HashMap<String, HashSet<String>> = HashMap::new();
    // Named outgoing targets of a superclass expression: a named superclass, an
    // intersection's operands, and a restriction's named filler (`p some D` → D).
    // Only the *forward* (subclass → superclass/filler) direction is walked —
    // never the reverse — so the closure stays within the seed's genuine
    // ancestors and does not descend into specific classes (e.g. reaching
    // `human`/`nucleus` from an abstract seed).
    fn targets_of(ce: &CE<Str>, out: &mut HashSet<String>) {
        match ce {
            CE::Class(c) => {
                out.insert(c.0.to_string());
            }
            CE::ObjectSomeValuesFrom { bce, .. } | CE::ObjectAllValuesFrom { bce, .. } => {
                targets_of(bce, out)
            }
            CE::ObjectIntersectionOf(parts) => {
                for p in parts {
                    targets_of(p, out);
                }
            }
            _ => {}
        }
    }
    for ac in model.ont.iter() {
        match &ac.component {
            Component::SubClassOf(sc) => {
                if let CE::Class(sub) = &sc.sub {
                    let e = edges.entry(sub.0.to_string()).or_default();
                    targets_of(&sc.sup, e);
                }
            }
            Component::EquivalentClasses(eq) => {
                // Each named member's is_a parents are the named classes / genus
                // of the other members (forward direction only).
                for (i, m) in eq.0.iter().enumerate() {
                    let CE::Class(x) = m else { continue };
                    let e = edges.entry(x.0.to_string()).or_default();
                    for (j, other) in eq.0.iter().enumerate() {
                        if i != j {
                            targets_of(other, e);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    edges
}

/// Reflexive-transitive ancestor closure of `seed` over [`outgoing_named`].
fn ancestor_closure(seed: &HashSet<String>, edges: &HashMap<String, HashSet<String>>) -> HashSet<String> {
    let mut acc: HashSet<String> = seed.clone();
    let mut frontier: Vec<String> = seed.iter().cloned().collect();
    while let Some(c) = frontier.pop() {
        if let Some(ts) = edges.get(&c) {
            for t in ts {
                if acc.insert(t.clone()) {
                    frontier.push(t.clone());
                }
            }
        }
    }
    acc
}

/// Collect the class / named-individual / object-property IRIs referenced
/// anywhere in `comps` (the entity kinds the dangling check considers).
fn danglable_entities(comps: &[AnnotatedComponent<Str>]) -> HashSet<String> {
    use horned_owl::model::{Class, NamedIndividual, ObjectProperty};
    use horned_owl::visitor::immutable::{Visit, Walk};

    #[derive(Default)]
    struct Collect {
        iris: Vec<String>,
    }
    impl Visit<Str> for Collect {
        fn visit_class(&mut self, c: &Class<Str>) {
            self.iris.push(c.0.as_ref().to_string());
        }
        fn visit_object_property(&mut self, p: &ObjectProperty<Str>) {
            self.iris.push(p.0.as_ref().to_string());
        }
        fn visit_named_individual(&mut self, i: &NamedIndividual<Str>) {
            self.iris.push(i.0.as_ref().to_string());
        }
    }
    let mut walk = Walk::new(Collect::default());
    for ac in comps {
        walk.component(&ac.component);
    }
    walk.into_visit().iris.into_iter().collect()
}

/// The set of entity IRIs that have at least one `AnnotationAssertion`. An
/// entity referenced by an axiom but with no annotation assertion is *dangling*:
/// nothing among the kept axioms says what it is.
fn annotated_subjects(comps: &[AnnotatedComponent<Str>]) -> HashSet<String> {
    let mut out = HashSet::new();
    for ac in comps {
        if let Component::AnnotationAssertion(aa) = &ac.component {
            if let AnnotationSubject::IRI(i) = &aa.subject {
                out.insert(i.as_ref().to_string());
            }
        }
    }
    out
}

/// Collect the named classes and object properties mentioned by an axiom's class
/// expressions. Only `SubClassOf`, `EquivalentClasses` and `DisjointClasses`
/// contribute; every other component yields nothing.
fn signature_entities(comp: &Component<Str>, out: &mut HashSet<String>) {
    use horned_owl::model::Component as C;
    // One walk over the expression tree picks up both kinds: a class name, and the
    // property of an existential or universal restriction. Expression forms that
    // carry neither — nominals, `has_value`, cardinality — add nothing.
    fn ce_entities(ce: &CE<Str>, out: &mut HashSet<String>) {
        match ce {
            CE::Class(c) => {
                out.insert(c.0.to_string());
            }
            CE::ObjectSomeValuesFrom { ope, bce } => {
                if let OPE::ObjectProperty(p) = ope {
                    out.insert(p.0.to_string());
                }
                ce_entities(bce, out);
            }
            CE::ObjectAllValuesFrom { ope, bce } => {
                if let OPE::ObjectProperty(p) = ope {
                    out.insert(p.0.to_string());
                }
                ce_entities(bce, out);
            }
            CE::ObjectIntersectionOf(v) | CE::ObjectUnionOf(v) => {
                for p in v {
                    ce_entities(p, out);
                }
            }
            CE::ObjectComplementOf(b) => ce_entities(b, out),
            _ => {}
        }
    }
    match comp {
        C::SubClassOf(sc) => {
            ce_entities(&sc.sub, out);
            ce_entities(&sc.sup, out);
        }
        C::EquivalentClasses(eq) => {
            for m in &eq.0 {
                ce_entities(m, out);
            }
        }
        C::DisjointClasses(d) => {
            for m in &d.0 {
                ce_entities(m, out);
            }
        }
        _ => {}
    }
}

/// `--extract-ontology-subset [--fill-gaps] --subset NAME`: the ontology reduced
/// to the classes tagged with the named subset, with everything the reduction
/// leaves dangling pruned. With `fill_gaps` the tagged seed is first extended to
/// its graph-ancestor closure, so the slice keeps a connected hierarchy — the
/// path UBERON's `common-anatomy.owl` takes, and the only one a release recipe
/// exercises.
///
/// Without it (`--minimal`) the slice is the tagged classes alone, and gaps are
/// NOT spanned: where the graph relates two tagged classes only through untagged
/// intermediates, that relation is dropped rather than bridged by a direct edge
/// between the two. That mode is a plain slice, untested territory, and a
/// divergence to settle before a recipe relies on it.
pub fn extract_ontology_subset(model: Model, subset_name: &str, fill_gaps: bool) -> Model {
    let mut subset = inset_seed(&model, subset_name);
    if fill_gaps {
        let edges = outgoing_named(&model);
        subset = ancestor_closure(&subset, &edges);
    }

    // All classes NOT in the (extended) subset — used to drop their annotation
    // assertions. Non-class subjects (properties) are never excluded.
    let all_classes = crate::cmd::select::entities(&model).classes;
    let exclude: HashSet<String> = all_classes.difference(&subset).cloned().collect();

    // First pass: select the axioms the slice keeps. The result is a *fresh*
    // ontology built from the retained axioms, so the source ontology's own
    // header annotations are NOT carried over — the recipe's later `annotate`
    // step re-adds only the ontology/version IRI.
    let mut kept: Vec<AnnotatedComponent<Str>> = Vec::new();
    for ac in model.ont.iter() {
        if matches!(&ac.component, Component::OntologyAnnotation(_)) {
            continue;
        }
        let include = match &ac.component {
            Component::SubClassOf(sc) => matches!(&sc.sub, CE::Class(c) if subset.contains(c.0.as_ref())),
            Component::EquivalentClasses(eq) => eq.0.iter().any(|m| match m {
                CE::Class(c) => subset.contains(c.0.as_ref()),
                _ => {
                    // any named class in the expression's signature
                    let mut sig = HashSet::new();
                    signature_entities(&ac.component, &mut sig);
                    sig.iter().any(|i| subset.contains(i))
                }
            }),
            Component::AnnotationAssertion(aa) => match &aa.subject {
                AnnotationSubject::IRI(i) => !exclude.contains(i.as_ref()),
                _ => true,
            },
            // Declarations, property axioms, disjoints, ontology annotations …
            _ => true,
        };
        if include {
            kept.push(ac.clone());
        }
    }

    let kept = drop_dangling(kept);

    rebuild(model, kept)
}

/// Remove dangling axioms. An entity that is a class / named individual / object
/// property is *dangling* when it has no annotation assertion in the kept set;
/// every axiom referencing a dangling entity (in its logical signature) is
/// removed — including its declaration. Datatypes, data properties and
/// annotation properties are not subject to the check, and annotation *values*
/// are not part of the logical signature, so a surviving axiom may still carry a
/// dangling annotation-value IRI.
fn drop_dangling(comps: Vec<AnnotatedComponent<Str>>) -> Vec<AnnotatedComponent<Str>> {
    // Danglable entities: classes / individuals / object properties referenced by
    // any kept axiom (declared OR merely mentioned) — the entity kinds the check
    // covers (datatypes / data / annotation properties excluded).
    let danglable = danglable_entities(&comps);

    // Entities that carry at least one annotation assertion are not dangling.
    let annotated = annotated_subjects(&comps);
    let dangling: HashSet<String> = danglable.difference(&annotated).cloned().collect();
    if dangling.is_empty() {
        return comps;
    }

    comps
        .into_iter()
        .filter(|ac| {
            let sig = crate::sig::signature(&ac.component);
            !sig.iter().any(|e| dangling.contains(e))
        })
        .collect()
}

const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";
const OBO_IN_OWL: &str = "http://www.geneontology.org/formats/oboInOwl#";
const SHORTHAND: &str = "http://www.geneontology.org/formats/oboInOwl#shorthand";
const HAS_DBXREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";

/// Classes annotated `owl:deprecated "true"`, i.e. the obsolete ones.
fn obsolete_classes(model: &Model) -> HashSet<String> {
    let mut out = HashSet::new();
    for ac in model.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        if aa.ann.ap.0.as_ref() != OWL_DEPRECATED {
            continue;
        }
        let AnnotationSubject::IRI(subj) = &aa.subject else { continue };
        if crate::model::asserts_deprecated(&aa.ann.av) {
            out.insert(subj.as_ref().to_string());
        }
    }
    out
}

/// `--extract-mingraph [--idspace SPACE] [-a]`: the class graph of the ontology
/// itself as a new ontology, `urn:unnamed:ontology#ont1`, that imports nothing.
/// It holds
///
///  * the subclass and equivalence axioms no obsolete class is in, and every
///    label;
///  * a declaration of each class that is not obsolete, or with `--idspace` of
///    each such class of the id space and every class above it, the axioms about
///    any other class left out;
///  * the object properties those axioms use, and every one that is above such a
///    property or shares an axiom with one ([`described_properties`]), but none
///    of the inverses, equivalents, disjoints, domains and ranges that name it;
///  * the annotations an OBO tag exists for, of the annotations its axioms have;
///  * the annotations of the ontology, with `-a`;
///
/// and one label of a class or an object property that has several, and one value
/// of a header tag OBO allows once ([`one_of_each`]).
pub fn extract_mingraph(mut model: Model, idspace: Option<&str>, keep_annotations: bool) -> Result<Model> {
    // What the closure says of an entity counts, as what it is called and as
    // obsolete; the graph is of the ontology's own axioms.
    let obsolete = obsolete_classes(&model);
    let labels = owltools_labels(&model);
    let banner_labels = crate::io::comment_labels(&model)
        .into_iter()
        .map(|(iri, label)| (iri, crate::model::DocLabel::Literal(label)))
        .collect();
    crate::cmd::set_imports_apart(&mut model);
    let own_obsolete = obsolete_classes(&model);

    let mut graph: BTreeSet<AnnotatedComponent<Str>> = model
        .ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::SubClassOf(_) | Component::EquivalentClasses(_) => {
                !entities_of(&ac.component, crate::sig::kind::CLASS).iter().any(|c| obsolete.contains(c))
            }
            Component::AnnotationAssertion(aa) => aa.ann.ap.0.as_ref() == RDFS_LABEL,
            _ => false,
        })
        .cloned()
        .collect();

    let mut in_space: HashMap<&str, &str> = HashMap::new();
    if idspace.is_some() {
        for ac in model.ont.iter() {
            if let Component::AnnotationAssertion(aa) = &ac.component {
                if let (OBO_ID, AnnotationSubject::IRI(i), AnnotationValue::Literal(l)) =
                    (aa.ann.ap.0.as_ref(), &aa.subject, &aa.ann.av)
                {
                    in_space.insert(i.as_ref(), l.literal());
                }
            }
        }
    }
    // An id outside the OBO base is the one the ontology states for the class.
    let id = |class: &str| match class.starts_with("http://purl.obolibrary.org/obo/") {
        true => crate::io::obo::iri_identifier(class),
        false => in_space.get(class).unwrap_or(&class).to_string(),
    };
    let seed: HashSet<String> = model
        .ont
        .iter()
        .flat_map(|ac| entities_of(&ac.component, crate::sig::kind::CLASS))
        .filter(|c| !own_obsolete.contains(c))
        .filter(|c| idspace.is_none_or(|space| id(c).starts_with(&format!("{space}:"))))
        .collect();
    let kept = ancestor_closure(&seed, &superclass_edges(&graph));
    graph.retain(|ac| !defined_classes(&ac.component).iter().any(|c| !kept.contains(*c)));
    for class in &kept {
        graph.insert(Component::DeclareClass(horned_owl::model::DeclareClass(model.build.class(class.as_str()))).into());
    }

    let used: Vec<String> =
        graph.iter().flat_map(|ac| entities_of(&ac.component, crate::sig::kind::OBJECT_PROPERTY)).collect();
    let (_, properties) = described_properties(&model, used, false, Some(&labels))?;
    graph.extend(properties.into_iter().filter(|ac| match &ac.component {
        Component::AnnotationAssertion(aa) => {
            let property = aa.ann.ap.0.to_lowercase();
            property == RDFS_LABEL || property.contains("shorthand") || property.contains("xref")
        }
        Component::InverseObjectProperties(_)
        | Component::ObjectPropertyDomain(_)
        | Component::ObjectPropertyRange(_)
        | Component::EquivalentObjectProperties(_)
        | Component::DisjointObjectProperties(_) => false,
        _ => true,
    }));

    let mut ont = crate::model::Onto::new();
    ont.insert(Component::OntologyID(horned_owl::model::OntologyID {
        iri: Some(model.build.iri("urn:unnamed:ontology#ont1")),
        viri: None,
    }));
    for mut ac in graph {
        ac.ann.retain(|a| crate::cmd::release_runner::has_obo_tag(a.ap.0.as_ref()));
        ont.insert(ac);
    }
    if keep_annotations {
        for ac in model.ont.iter().filter(|ac| matches!(ac.component, Component::OntologyAnnotation(_))) {
            ont.insert(ac.clone());
        }
    }
    let mut out = Model::from_parts(ont, Default::default());
    out.banner_labels = banner_labels;
    out.plain_literals_typed = model.plain_literals_typed;
    one_of_each(&mut out);
    out.new_document_format();
    Ok(out)
}

/// Leave each class and object property one label, and the ontology one value of
/// each header tag that OBO allows once: of several, the first in a hash set of
/// them. What goes is reported.
fn one_of_each(model: &mut Model) {
    const HEADER: [&str; 6] =
        ["ontology", "hasOBOFormatVersion", "date", "default-namespace", "saved-by", "auto-generated-by"];
    let order = model.natural_order();
    let mut entities: HashSet<String> = HashSet::new();
    // By subject, or by property for the header: each value's hash and axiom.
    let mut groups: std::collections::BTreeMap<String, Vec<(i32, &AnnotatedComponent<Str>)>> = Default::default();
    let mut of_subject: HashMap<&str, usize> = HashMap::new();
    for ac in model.ont.iter() {
        entities.extend(entities_of(&ac.component, crate::sig::kind::CLASS));
        entities.extend(entities_of(&ac.component, crate::sig::kind::OBJECT_PROPERTY));
        match &ac.component {
            Component::AnnotationAssertion(aa) => {
                let AnnotationSubject::IRI(i) = &aa.subject else { continue };
                *of_subject.entry(i.as_ref()).or_default() += 1;
                if aa.ann.ap.0.as_ref() == RDFS_LABEL {
                    let hash =
                        crate::owlapi_hash::annotation_assertion_hash(i.as_ref(), RDFS_LABEL, &aa.ann.av, &ac.ann, order);
                    groups.entry(i.to_string()).or_default().push((hash, ac));
                }
            }
            Component::OntologyAnnotation(oa) => {
                let property = oa.0.ap.0.as_ref();
                if property.strip_prefix(OBO_IN_OWL).is_some_and(|tag| HEADER.contains(&tag)) {
                    groups.entry(property.to_string()).or_default().push((crate::owlapi_hash::annotation_hash(&oa.0), ac));
                }
            }
            _ => {}
        }
    }
    let assertions = of_subject.values().sum();
    let mut gone: Vec<AnnotatedComponent<Str>> = Vec::new();
    let mut repeated: Vec<&str> = Vec::new();
    for (of, group) in &groups {
        if group.len() < 2 || !(entities.contains(of) || of.starts_with(OBO_IN_OWL)) {
            continue;
        }
        repeated.push(of);
        let hashes: Vec<i32> = group.iter().map(|(hash, _)| *hash).collect();
        let total = of_subject.get(of.as_str()).copied().unwrap_or(group.len());
        let added = crate::owlapi_hash::subject_assertion_order(&hashes, total, assertions);
        let hashes: Vec<i32> = added.iter().map(|i| hashes[*i]).collect();
        let first = added[crate::owlapi_hash::hashset_order(&hashes)[0]];
        gone.extend(group.iter().enumerate().filter(|(i, _)| *i != first).map(|(_, (_, ac))| (*ac).clone()));
    }
    if !repeated.is_empty() {
        let more = if repeated.len() > 5 { ", …" } else { "" };
        eprintln!(
            "warning: owltools --extract-mingraph: {} have several labels or values where OBO allows one, and keep one: {}{more}",
            repeated.len(),
            repeated.iter().take(5).copied().collect::<Vec<_>>().join(", ")
        );
    }
    for ac in &gone {
        model.ont.remove(ac);
    }
}

/// The entities of one kind in an axiom's signature.
fn entities_of(c: &Component<Str>, kind: u8) -> Vec<String> {
    crate::sig::typed_signature(c).into_iter().filter(|(k, _)| *k == kind).map(|(_, iri)| iri).collect()
}

/// The classes a subclass or equivalence axiom is about: the subclass, or each
/// class it makes equivalent, where that is a named one.
fn defined_classes(c: &Component<Str>) -> Vec<&str> {
    fn named(ce: &CE<Str>) -> Option<&str> {
        match ce {
            CE::Class(c) => Some(c.0.as_ref()),
            _ => None,
        }
    }
    match c {
        Component::SubClassOf(a) => named(&a.sub).into_iter().collect(),
        Component::EquivalentClasses(a) => a.0.iter().filter_map(named).collect(),
        _ => Vec::new(),
    }
}

/// From each class the subclass and equivalence axioms of `graph` are about to
/// every class in what they put above it or make it equivalent to.
fn superclass_edges(graph: &BTreeSet<AnnotatedComponent<Str>>) -> HashMap<String, HashSet<String>> {
    let mut edges: HashMap<String, HashSet<String>> = HashMap::new();
    for ac in graph {
        for class in defined_classes(&ac.component) {
            edges
                .entry(class.to_string())
                .or_default()
                .extend(entities_of(&ac.component, crate::sig::kind::CLASS).into_iter().filter(|c| c != class));
        }
    }
    edges
}

/// `--remove-axiom-annotations`: replace every annotated axiom of the ontology
/// with its annotation-free version. Ontology annotations and
/// annotation-assertion *values* are untouched; only the annotations attached to
/// an axiom are cleared. An axiom an import lent is the import's, and is left as
/// it is.
pub fn remove_axiom_annotations(mut model: Model) -> Model {
    use horned_owl::model::MutableOntology;
    let annotated: Vec<AnnotatedComponent<Str>> = model
        .ont
        .iter()
        .filter(|ac| !ac.ann.is_empty() && !model.imported_components.contains(*ac))
        .cloned()
        .collect();
    for ac in annotated {
        model.ont.remove(&ac);
        model.ont.insert(AnnotatedComponent { component: ac.component, ann: Default::default() });
    }
    model
}

/// Object-property IRIs used in a component's signature (not annotation
/// properties or classes).
fn object_properties_in(comp: &Component<Str>) -> HashSet<String> {
    use horned_owl::model::ObjectProperty;
    use horned_owl::visitor::immutable::{Visit, Walk};
    #[derive(Default)]
    struct Collect {
        iris: Vec<String>,
    }
    impl Visit<Str> for Collect {
        fn visit_object_property(&mut self, p: &ObjectProperty<Str>) {
            self.iris.push(p.0.as_ref().to_string());
        }
    }
    let mut walk = Walk::new(Collect::default());
    walk.component(comp);
    walk.into_visit().iris.into_iter().collect()
}

/// Resolve one token of the object-property keep-list: a CURIE (`BFO:0000050`),
/// full IRI, `rdfs:label`, or `oboInOwl:shorthand`.
fn resolve_property(model: &Model, token: &str) -> Option<String> {
    // CURIE or IRI first.
    if token.starts_with("http://") || token.starts_with("https://") {
        return Some(token.to_string());
    }
    if token.contains(':') && !token.contains(' ') {
        // One of a prefix neither the document nor the command line binds is an
        // OBO id.
        let iri = crate::cmd::select::expand_with_document_prefixes(model, token);
        return Some(if iri != token { iri } else { crate::io::obo::expand_obo_id(token) });
    }
    // Otherwise a label or shorthand of a declared object property.
    let obj_props = crate::cmd::select::entities(model).object_properties;
    for ac in model.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        let AnnotationSubject::IRI(subj) = &aa.subject else { continue };
        if !obj_props.contains(subj.as_ref()) {
            continue;
        }
        let ap = aa.ann.ap.0.as_ref();
        if ap == RDFS_LABEL || ap == SHORTHAND {
            if let AnnotationValue::Literal(l) = &aa.ann.av {
                if l.literal() == token {
                    return Some(subj.as_ref().to_string());
                }
            }
        }
    }
    None
}

/// Map each object property to its asserted direct super-properties
/// (`SubObjectPropertyOf(P, Q)`, named only).
fn super_property_map(model: &Model) -> HashMap<String, HashSet<String>> {
    use horned_owl::model::SubObjectPropertyExpression as SOPE;
    let mut m: HashMap<String, HashSet<String>> = HashMap::new();
    for ac in model.ont.iter() {
        if let Component::SubObjectPropertyOf(sp) = &ac.component {
            if let (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(sub)), OPE::ObjectProperty(sup)) =
                (&sp.sub, &sp.sup)
            {
                m.entry(sub.0.to_string()).or_default().insert(sup.0.to_string());
            }
        }
    }
    m
}

/// The transitive super-properties of `p`, from the asserted
/// `SubObjectPropertyOf` edges alone — no reasoning, and `p` itself is not
/// included unless a cycle leads back to it.
fn super_properties(p: &str, supers: &HashMap<String, HashSet<String>>) -> HashSet<String> {
    let mut acc = HashSet::new();
    let mut stack = vec![p.to_string()];
    while let Some(x) = stack.pop() {
        if let Some(ss) = supers.get(&x) {
            for s in ss {
                if acc.insert(s.clone()) {
                    stack.push(s.clone());
                }
            }
        }
    }
    acc
}

/// `--make-subset-by-properties -f PROPS`, where `-f` forces the dangling removal
/// owlmake always performs. Remove every axiom that uses an object property
/// outside `props`; when such an axiom is `SubClassOf(X, p some Y)` with a named
/// `X`, first re-add the weakened `SubClassOf(X, p' some Y)` for each
/// super-property `p'` of `p` that is in `props`. Finally drop dangling axioms.
pub fn make_subset_by_properties(model: Model, prop_tokens: &[String]) -> Model {
    let filter: HashSet<String> =
        prop_tokens.iter().filter_map(|t| resolve_property(&model, t)).collect();
    let supers = super_property_map(&model);

    let mut kept: Vec<AnnotatedComponent<Str>> = Vec::new();
    let mut added: Vec<AnnotatedComponent<Str>> = Vec::new();
    for ac in model.ont.iter() {
        let mut used = object_properties_in(&ac.component);
        used.retain(|p| !filter.contains(p));
        if used.is_empty() {
            // No out-of-subset property → keep as-is.
            kept.push(ac.clone());
            continue;
        }
        // Axiom uses an excluded property → drop it, but try the super-property
        // rewrite for a named-subject existential SubClassOf.
        if let Component::SubClassOf(sc) = &ac.component {
            if let (CE::Class(sub), CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce }) =
                (&sc.sub, &sc.sup)
            {
                let sps = super_properties(p.0.as_ref(), &supers);
                for sp in sps.iter().filter(|sp| filter.contains(*sp)) {
                    let new_sup = CE::ObjectSomeValuesFrom {
                        ope: OPE::ObjectProperty(model.build.object_property(sp.as_str())),
                        bce: bce.clone(),
                    };
                    added.push(AnnotatedComponent {
                        component: Component::SubClassOf(horned_owl::model::SubClassOf {
                            sub: CE::Class(sub.clone()),
                            sup: new_sup,
                        }),
                        ann: Default::default(),
                    });
                }
            }
        }
        // else: dropped.
    }
    kept.extend(added);
    let kept = drop_dangling(kept);
    rebuild(model, kept)
}

/// Rebuild a [`Model`] from a component vector, preserving the prefix map and
/// serialization metadata of `base`. Components picked from an ontology and what
/// its imports lent it are complete without the imports, and the result has none.
fn rebuild(base: Model, comps: Vec<AnnotatedComponent<Str>>) -> Model {
    use horned_owl::model::MutableOntology;
    use horned_owl::ontology::set::SetOntology;
    let mut ont = SetOntology::new();
    for ac in comps {
        ont.insert(ac);
    }
    let mut m = Model::from_parts(ont, base.prefixes);
    m.banner_labels = base.banner_labels;
    m.import_order = base.import_order;
    m.idspaces = base.idspaces;
    m.closure_lent = base.closure_lent;
    m.detach_import_closure();
    m
}

// ───────────────────────── reasoner-driven operations ───────────────────────

/// `owltools --run-reasoner [-u] [-m FILE] [-x]`.
///
/// With `-u` it prints one `UNSAT: <class>` line per unsatisfiable class and then
/// `NUMBER_OF_UNSATISFIABLE_CLASSES: n`; with `-m FILE` it writes the ⊥-module
/// seeded by those classes to `FILE` — unconditionally, so a coherent ontology
/// leaves an essentially empty module behind, which is exactly what MONDO's
/// `debug.owl` is. An unsatisfiable class without `-x` fails the step; returning
/// `Ok(None)` here is that failure. With `-x` the unsatisfiable classes are
/// removed and the command ends there.
///
/// Otherwise it goes on to list what the reasoner infers: `all inferences`,
/// `Consistent? <bool>`, then for each class a line
/// `INFERENCE: <class> SubClassOf <super>` per direct inferred superclass that no
/// `SubClassOf` axiom asserts (`owl:Thing` aside), and a line
/// `INFERENCE: <class> EquivalentTo <other>` per other class equivalent to it,
/// `owl:Thing` and `owl:Nothing` among them. An unsatisfiable class is equivalent to
/// `owl:Nothing` and to every other, and its direct superclasses are the satisfiable
/// classes with no satisfiable class below them. Classes are listed in
/// [`listing_order`]; a class's superclasses, and its equivalents, in hash-set order.
///
/// The property domain/range check above it is skipped under an EL reasoner,
/// which does not answer property-domain queries.
fn run_reasoner(
    mut model: Model,
    list_unsat: bool,
    remove_unsat: bool,
    module: Option<&str>,
) -> Result<Option<Model>> {
    let reasoner = crate::reason::Reasoner::classify(&model);
    let labels = owltools_labels(&model);
    let ids = crate::io::obo::IdCtx::new(&model);
    // A class as the command prints it: its identifier with any namespace up to
    // the last `#` or `/` cut away, then its label in quotes — or the identifier
    // again when it has no label.
    let render = |iri: &str| {
        let id = if is_builtin_class(iri) { iri.to_string() } else { ids.id(iri) };
        let id = id.rsplit_once('#').map_or(id.as_str(), |(_, t)| t);
        let id = id.rsplit_once('/').map_or(id, |(_, t)| t).to_string();
        match labels.get(iri) {
            Some(l) => format!("{id} '{l}'"),
            None => format!("{id} {id}"),
        }
    };
    if list_unsat || module.is_some() {
        let mut unsats = reasoner.unsatisfiable();
        unsats.sort();
        unsats.retain(|c| !is_builtin_class(c));
        if list_unsat {
            for c in &unsats {
                println!("UNSAT: {}", render(c));
            }
            println!("NUMBER_OF_UNSATISFIABLE_CLASSES: {}", unsats.len());
        }
        if let Some(path) = module {
            let seeds: HashSet<String> = unsats.iter().cloned().collect();
            let mut m = crate::extract::extract(&model, &seeds, crate::extract::Method::Bot);
            // The module is a NEW, anonymous ontology — it does not inherit the
            // input's ontology IRI, and imports nothing.
            m.detach_import_closure();
            let ids: Vec<AnnotatedComponent<Str>> = m
                .ont
                .iter()
                .filter(|ac| matches!(ac.component, Component::OntologyID(_) | Component::DocIRI(_)))
                .cloned()
                .collect();
            for ac in ids {
                m.ont.remove(&ac);
            }
            let path = std::path::Path::new(path);
            take_profile(&mut m, crate::io::Format::from_path(path)?);
            crate::io::save(&mut m, path)?;
        }
        if list_unsat && !unsats.is_empty() {
            if !remove_unsat {
                eprintln!("Ontology has unsat classes - will not proceed");
                return Ok(None);
            }
            let drop: Vec<AnnotatedComponent<Str>> = model
                .ont
                .iter()
                .filter(|ac| crate::sig::signature(&ac.component).iter().any(|i| seeds_contains(&unsats, i)))
                .cloned()
                .collect();
            for ac in drop {
                model.ont.remove(&ac);
            }
            return Ok(Some(model));
        }
    }

    println!("all inferences");
    let consistent = reasoner.is_consistent();
    println!("Consistent? {consistent}");
    if !consistent {
        eprintln!("Ontology is inconsistent: no class has superclasses to list");
        return Ok(None);
    }
    let asserted: HashSet<(&str, &str)> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::SubClassOf(sc) => match (&sc.sub, &sc.sup) {
                (CE::Class(c), CE::Class(d)) => Some((c.0.as_ref(), d.0.as_ref())),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let classes = listing_order(&model);
    let mut equivalents: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    for (c, d) in reasoner.equivalent_class_pairs() {
        equivalents.entry(c.clone()).or_default().push(d.clone());
        equivalents.entry(d).or_default().push(c);
    }
    for c in reasoner.equivalent_to_thing() {
        equivalents.entry(c).or_default().push(OWL_THING.to_string());
    }
    let mut supers: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    for (c, d) in reasoner.direct_subsumptions() {
        supers.entry(c).or_default().push(d);
    }
    use crate::owlapi_hash::{class_hash, class_node_order, hashset_order};
    // Classes equivalent to one another, as the reasoner's node of them holds them.
    let node = |members: Vec<String>| -> Vec<String> {
        class_node_order(&members).into_iter().map(|i| members[i].clone()).collect()
    };
    let node_of =
        |c: &String| node(equivalents.get(c).into_iter().flatten().chain([c]).cloned().collect());
    // A class's superclasses in the order of the set their nodes are poured into, one node
    // after another in the order of the set of the nodes, where each goes by the sum of its
    // members' hashes.
    let in_set_order = |supers: &[String]| -> Vec<String> {
        let mut nodes: Vec<Vec<String>> = Vec::new();
        let mut seen: HashSet<&String> = HashSet::new();
        for d in supers {
            if !seen.contains(d) {
                nodes.push(node_of(d));
                seen.extend(equivalents.get(d).into_iter().flatten().chain([d]));
            }
        }
        nodes.sort_by(|a, b| a.iter().min().cmp(&b.iter().min()));
        let hashes: Vec<i32> =
            nodes.iter().map(|node| node.iter().fold(0i32, |sum, c| sum.wrapping_add(class_hash(c)))).collect();
        let poured: Vec<&String> = hashset_order(&hashes).into_iter().flat_map(|i| &nodes[i]).collect();
        let hashes: Vec<i32> = poured.iter().map(|c| class_hash(c)).collect();
        hashset_order(&hashes).into_iter().map(|i| poured[i].clone()).collect()
    };
    // The unsatisfiable classes are one node, below the satisfiable ones nothing else is below.
    let unsatisfiable: HashSet<String> = reasoner.unsatisfiable().into_iter().collect();
    let nothing = node(unsatisfiable.iter().cloned().chain([OWL_NOTHING.to_string()]).collect());
    let mut lowest: Vec<String> = Vec::new();
    if !unsatisfiable.is_empty() {
        let above_another: HashSet<&String> = supers.values().flatten().collect();
        lowest.extend(classes.iter().filter(|c| !unsatisfiable.contains(*c) && !above_another.contains(c)).cloned());
        lowest = in_set_order(&lowest);
    }
    for c in &classes {
        if is_builtin_class(c) {
            continue;
        }
        let shown = render(c);
        let (above, equal) = if unsatisfiable.contains(c) {
            (lowest.clone(), nothing.clone())
        } else {
            (in_set_order(supers.get(c).map_or(&[], Vec::as_slice)), node_of(c))
        };
        for d in &above {
            if is_builtin_class(d) || asserted.contains(&(c.as_str(), d.as_str())) {
                continue;
            }
            println!("INFERENCE: {shown} SubClassOf {}", render(d));
        }
        for d in equal.iter().filter(|d| *d != c) {
            println!("INFERENCE: {shown} EquivalentTo {}", render(d));
        }
    }
    Ok(Some(model))
}

/// The order `--run-reasoner` lists classes in: a Trove hash set's, filled with
/// the ontology's classes, then its named individuals, then its object
/// properties, each kind in IRI order. Only the classes are returned.
fn listing_order(model: &Model) -> Vec<String> {
    use crate::owlapi_hash::{class_hash, named_individual_hash, object_property_hash};
    use crate::sig::kind;
    let mut by_kind: [HashSet<String>; 3] = Default::default();
    for ac in model.ont.iter() {
        for (k, iri) in crate::sig::typed_signature(&ac.component) {
            let at = match k {
                kind::CLASS => 0,
                kind::NAMED_INDIVIDUAL => 1,
                kind::OBJECT_PROPERTY => 2,
                _ => continue,
            };
            by_kind[at].insert(iri);
        }
    }
    let hash: [fn(&str) -> i32; 3] = [class_hash, named_individual_hash, object_property_hash];
    let batches: Vec<Vec<(i32, (usize, String))>> = by_kind
        .into_iter()
        .enumerate()
        .map(|(k, iris)| {
            let mut iris: Vec<String> = iris.into_iter().collect();
            iris.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
            iris.into_iter().map(|iri| (hash[k](&iri), (k, iri))).collect()
        })
        .collect();
    crate::owlapi_hash::trove_set_order(&batches)
        .into_iter()
        .filter_map(|(k, iri)| (k == 0).then_some(iri))
        .collect()
}

fn seeds_contains(unsats: &[String], iri: &str) -> bool {
    unsats.iter().any(|u| u == iri)
}

/// `owl:Thing`/`owl:Nothing` — `OWLClass.isBuiltIn()`, which the `-u` loop skips.
const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

fn is_builtin_class(iri: &str) -> bool {
    iri == OWL_THING || iri == OWL_NOTHING
}

/// `owltools --remove-dangling`: drop every axiom whose logical signature
/// references a *dangling* entity — a class / object property / named
/// individual with no `AnnotationAssertion` of its own (see [`drop_dangling`]).
/// Declarations of dangling entities go with their axioms; annotation
/// assertions never do, because a dangling subject or value IRI is not part of
/// the assertion's logical signature.
///
/// It is the ontology alone that is asked: an entity only an import annotates
/// dangles, and what the imports state stays.
fn remove_dangling(mut model: Model) -> Model {
    let comps: Vec<AnnotatedComponent<Str>> =
        model.ont.iter().filter(|ac| !model.imported_components.contains(ac)).cloned().collect();
    let danglable = danglable_entities(&comps);
    let annotated = annotated_subjects(&comps);
    let dangling: HashSet<String> = danglable.difference(&annotated).cloned().collect();
    if dangling.is_empty() {
        return model;
    }
    let drop: Vec<AnnotatedComponent<Str>> = comps
        .into_iter()
        .filter(|ac| {
            crate::sig::signature(&ac.component).iter().any(|e| dangling.contains(e))
        })
        .collect();
    for ac in drop {
        model.ont.remove(&ac);
    }
    model
}

/// `owltools --remove-subset -d SUBSET`: `model` without what it says of the classes in
/// the subset `subset`: their annotations, and the axioms that put one below something,
/// make it equivalent to or disjoint with something, or say what it is the disjoint union
/// of. Their declarations stay, and so does every other axiom that names one.
///
/// A class is in the subset where `model`, its imports or one of `support` says so, with
/// the subset's name or an IRI that ends in it (`…/uberon/core#grouping_class`). What the
/// imports state stays.
fn remove_subset(mut model: Model, support: &[(Model, String)], subset: &str) -> Model {
    let mut classes: HashSet<String> = HashSet::new();
    let mut tagged: HashSet<String> = HashSet::new();
    for read in std::iter::once(&model).chain(support.iter().map(|(read, _)| read)) {
        let apart = read.imports_apart.iter().flat_map(|apart| &apart.components);
        for ac in read.ont.iter().chain(apart) {
            classes.extend(entities_of(&ac.component, crate::sig::kind::CLASS));
            let Component::AnnotationAssertion(a) = &ac.component else { continue };
            let AnnotationSubject::IRI(iri) = &a.subject else { continue };
            let named = match &a.ann.av {
                AnnotationValue::Literal(l) => l.literal() == subset,
                AnnotationValue::IRI(value) => crate::io::obo::iri_identifier(value) == subset,
                AnnotationValue::AnonymousIndividual(_) => false,
            };
            if named && &*a.ann.ap.0 == IN_SUBSET {
                tagged.insert(iri.to_string());
            }
        }
    }
    tagged.retain(|iri| classes.contains(iri) && !is_builtin_class(iri));
    let is_gone = |ce: &CE<Str>| matches!(ce, CE::Class(c) if tagged.contains(&*c.0));
    let gone: Vec<_> = model
        .ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::AnnotationAssertion(a) => {
                matches!(&a.subject, AnnotationSubject::IRI(iri) if tagged.contains(&**iri))
            }
            Component::SubClassOf(a) => is_gone(&a.sub),
            Component::EquivalentClasses(a) => a.0.iter().any(is_gone),
            Component::DisjointClasses(a) => a.0.iter().any(is_gone),
            Component::DisjointUnion(a) => tagged.contains(&*a.0 .0),
            _ => false,
        })
        .filter(|ac| !model.imported_components.contains(ac))
        .cloned()
        .collect();
    for ac in gone {
        model.ont.remove(&ac);
    }
    model
}

/// `owltools --bpvo`: the view of `model` over an object property
/// ([`crate::cmd::owltools_view`]), of `model`'s own axioms and those of the support
/// ontology, where there is one, which is classified under it. The view is written to a
/// file, or with `--replace` is the ontology from here on, or else joins `support`.
fn property_view(
    mut model: Model,
    support: &mut Vec<(Model, String)>,
    options: &crate::cmd::owltools_view::Options,
) -> Result<Model> {
    use crate::cmd::owltools_view as view;
    use anyhow::Context;
    if support.len() > 1 {
        anyhow::bail!("owltools --bpvo: {} support ontologies are given, and a view has one at most", support.len());
    }
    let name = options.property.as_deref().context("owltools --bpvo: no property is named (`-p PROPERTY`)")?;
    let known = crate::cmd::select::entities(&model).object_properties;
    let property = known_property(&model, &known, name)
        .or_else(|| name.starts_with("http:").then(|| name.to_string()))
        .with_context(|| format!("owltools --bpvo: no object property is called `{name}`"))?;
    let of_closure = view::classes_of(&model);
    crate::cmd::set_imports_apart(&mut model);
    let mut views = view::build(&model, support.first().map(|(read, _)| read), &of_closure, &property, options)?;
    if let Some(file) = &options.asserted_file {
        write_ontology(views.asserted.clone(), file, crate::io::Format::RdfXml, true)?;
    }
    let mut made = views.inferred.take().unwrap_or(views.asserted);
    // A functional write names an entity by the labels of every document there is.
    crate::cmd::stand_beside(&mut made, &model);
    if let Some(file) = &options.output {
        write_ontology(made, file, crate::io::Format::RdfXml, true)?;
    } else if options.replace {
        return Ok(made);
    } else {
        let (iri, _) = crate::cmd::annotate::ontology_iris(&made);
        support.push((made, ontology_name(&iri.unwrap_or_default(), None)));
    }
    crate::cmd::take_imports_back(&mut model);
    Ok(model)
}

/// A node of the graph `--list-cycles` walks: a named class or individual, or a
/// class expression, which points on to what it is built from.
#[derive(Clone, PartialEq, Eq, Hash)]
enum CycleNode {
    Class(String),
    Individual(String),
    Expr(CE<Str>),
}

impl CycleNode {
    fn of(ce: &CE<Str>) -> Self {
        match ce {
            CE::Class(c) => CycleNode::Class(c.0.to_string()),
            other => CycleNode::Expr(other.clone()),
        }
    }

    fn individual(i: &horned_owl::model::Individual<Str>) -> Self {
        match i {
            horned_owl::model::Individual::Named(n) => CycleNode::Individual(n.0.to_string()),
            horned_owl::model::Individual::Anonymous(a) => {
                CycleNode::Individual(format!("_:{}", a.0.as_ref()))
            }
        }
    }

    /// A named class or a named individual: what the cycles are counted from.
    /// `owl:Thing` and `owl:Nothing` are not among them.
    fn is_counted(&self) -> bool {
        match self {
            CycleNode::Class(iri) => !is_builtin_class(iri),
            CycleNode::Individual(id) => !id.starts_with("_:"),
            CycleNode::Expr(_) => false,
        }
    }
}

fn ope_label(ope: &OPE<Str>) -> String {
    match ope {
        OPE::ObjectProperty(p) => p.0.to_string(),
        OPE::InverseObjectProperty(p) => format!("inverse({})", p.0),
    }
}

/// What a class expression points to: a restriction to its filler, an
/// intersection to its operands. A union, a complement, a one-of, a self
/// restriction, a data restriction and a restriction of cardinality 0 point
/// nowhere.
fn expr_edges(ce: &CE<Str>) -> Vec<(CycleNode, Option<String>)> {
    match ce {
        CE::ObjectSomeValuesFrom { ope, bce } => {
            vec![(CycleNode::of(bce), Some(format!("{} some", ope_label(ope))))]
        }
        CE::ObjectAllValuesFrom { ope, bce } => {
            vec![(CycleNode::of(bce), Some(format!("{} only", ope_label(ope))))]
        }
        CE::ObjectHasValue { ope, i } => {
            vec![(CycleNode::individual(i), Some(format!("{} value", ope_label(ope))))]
        }
        CE::ObjectMinCardinality { n, ope, bce }
        | CE::ObjectMaxCardinality { n, ope, bce }
        | CE::ObjectExactCardinality { n, ope, bce }
            if *n > 0 =>
        {
            vec![(CycleNode::of(bce), Some(format!("{} some", ope_label(ope))))]
        }
        CE::ObjectIntersectionOf(ops) => ops.iter().map(|o| (CycleNode::of(o), None)).collect(),
        _ => Vec::new(),
    }
}

/// The asserted graph: a class points to each superclass in its `SubClassOf`
/// axioms, named or not (an equivalence adds no edge), an individual to its
/// types and to the individuals its object property assertions name, and each
/// class expression reached to what it is built from.
#[derive(Default)]
struct CycleGraph {
    index: HashMap<CycleNode, usize>,
    nodes: Vec<CycleNode>,
    edges: Vec<Vec<(usize, Option<String>)>>,
}

impl CycleGraph {
    fn node(&mut self, n: CycleNode) -> usize {
        if let Some(&i) = self.index.get(&n) {
            return i;
        }
        let i = self.nodes.len();
        self.index.insert(n.clone(), i);
        self.nodes.push(n);
        self.edges.push(Vec::new());
        i
    }

    fn edge(&mut self, from: CycleNode, to: CycleNode, label: Option<String>) {
        let (f, t) = (self.node(from), self.node(to));
        self.edges[f].push((t, label));
    }

    fn of<'a>(models: impl Iterator<Item = &'a Model>) -> Self {
        let mut g = CycleGraph::default();
        for m in models {
            for ac in m.ont.iter() {
                match &ac.component {
                    Component::SubClassOf(sc) => {
                        if let CE::Class(c) = &sc.sub {
                            g.edge(CycleNode::Class(c.0.to_string()), CycleNode::of(&sc.sup), None);
                        }
                    }
                    Component::ClassAssertion(ca) => g.edge(
                        CycleNode::individual(&ca.i),
                        CycleNode::of(&ca.ce),
                        Some("instanceOf".to_string()),
                    ),
                    Component::ObjectPropertyAssertion(pa) => g.edge(
                        CycleNode::individual(&pa.from),
                        CycleNode::individual(&pa.to),
                        Some(ope_label(&pa.ope)),
                    ),
                    _ => {}
                }
            }
        }
        // Unfolding an expression can reach new ones, which are unfolded in turn.
        let mut next = 0;
        while next < g.nodes.len() {
            if let CycleNode::Expr(ce) = g.nodes[next].clone() {
                for (to, label) in expr_edges(&ce) {
                    let t = g.node(to);
                    g.edges[next].push((t, label));
                }
            }
            next += 1;
        }
        g
    }

    /// The strongly connected component of each node (Tarjan's algorithm, kept
    /// iterative so a long chain of superclasses cannot exhaust the stack).
    fn components(&self) -> Vec<usize> {
        let n = self.nodes.len();
        let (mut index, mut low) = (vec![usize::MAX; n], vec![0usize; n]);
        let (mut on_stack, mut comp) = (vec![false; n], vec![usize::MAX; n]);
        let (mut stack, mut next_index, mut next_comp) = (Vec::new(), 0usize, 0usize);
        for root in 0..n {
            if index[root] != usize::MAX {
                continue;
            }
            index[root] = next_index;
            low[root] = next_index;
            next_index += 1;
            stack.push(root);
            on_stack[root] = true;
            let mut work: Vec<(usize, usize)> = vec![(root, 0)];
            while let Some(top) = work.last_mut() {
                let v = top.0;
                if top.1 < self.edges[v].len() {
                    let w = self.edges[v][top.1].0;
                    top.1 += 1;
                    if index[w] == usize::MAX {
                        index[w] = next_index;
                        low[w] = next_index;
                        next_index += 1;
                        stack.push(w);
                        on_stack[w] = true;
                        work.push((w, 0));
                    } else if on_stack[w] {
                        low[v] = low[v].min(index[w]);
                    }
                } else {
                    work.pop();
                    if let Some(&(u, _)) = work.last() {
                        low[u] = low[u].min(low[v]);
                    }
                    if low[v] == index[v] {
                        while let Some(w) = stack.pop() {
                            on_stack[w] = false;
                            comp[w] = next_comp;
                            if w == v {
                                break;
                            }
                        }
                        next_comp += 1;
                    }
                }
            }
        }
        comp
    }

    /// The labels along a shortest path from `from` to `to` (to `from` itself
    /// through at least one edge when they are the same node), or `None`.
    fn path_labels(&self, from: usize, to: usize) -> Option<Vec<String>> {
        let mut prev: HashMap<usize, (usize, Option<String>)> = HashMap::new();
        let mut queue = std::collections::VecDeque::new();
        for (t, l) in &self.edges[from] {
            if !prev.contains_key(t) {
                prev.insert(*t, (from, l.clone()));
                queue.push_back(*t);
            }
        }
        while let Some(v) = queue.pop_front() {
            if v == to {
                let (mut labels, mut at) = (Vec::new(), to);
                loop {
                    let (p, l) = prev[&at].clone();
                    labels.extend(l);
                    if p == from {
                        break;
                    }
                    at = p;
                }
                labels.reverse();
                return Some(labels);
            }
            for (t, l) in &self.edges[v] {
                if !prev.contains_key(t) {
                    prev.insert(*t, (v, l.clone()));
                    queue.push_back(*t);
                }
            }
        }
        None
    }
}

/// `--list-cycles`: the objects that are each other's ancestors in the asserted
/// graph of `models`. An ancestor is anything reachable over the graph's edges,
/// class expressions included, so two objects are each other's ancestors exactly
/// when they share a strongly connected component, and an object is its own when
/// it lies on a cycle.
///
/// For every named class or individual on a cycle, each member of its component
/// is one cycle — the count ends the output as `Number of cycles: N`. Each pair
/// of an object and a named class in its component is also printed, with the
/// properties along a shortest path from one to the other. Prints to standard
/// output and returns the count.
pub(crate) fn list_cycles<'a>(models: impl Iterator<Item = &'a Model>) -> usize {
    let g = CycleGraph::of(models);
    let comp = g.components();
    let mut size = vec![0usize; g.nodes.len()];
    for &c in &comp {
        size[c] += 1;
    }
    let on_cycle =
        |v: usize| size[comp[v]] > 1 || g.edges[v].iter().any(|(t, _)| *t == v);
    let name = |v: usize| match &g.nodes[v] {
        CycleNode::Class(iri) | CycleNode::Individual(iri) => iri.clone(),
        CycleNode::Expr(_) => String::new(),
    };
    let mut counted: Vec<usize> =
        (0..g.nodes.len()).filter(|&v| g.nodes[v].is_counted() && on_cycle(v)).collect();
    counted.sort_by_key(|&v| name(v));
    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for (v, node) in g.nodes.iter().enumerate() {
        if matches!(node, CycleNode::Class(_)) {
            members.entry(comp[v]).or_default().push(v);
        }
    }
    let mut cycles = 0;
    for &x in &counted {
        cycles += size[comp[x]];
        let mut classes = members.get(&comp[x]).cloned().unwrap_or_default();
        classes.sort_by_key(|&v| name(v));
        for y in classes {
            if let Some(labels) = g.path_labels(x, y) {
                let via = if labels.is_empty() { "subClassOf".to_string() } else { labels.join(", ") };
                println!("{} in-cycle-with {} // via [{via}]", name(x), name(y));
            }
        }
    }
    println!("Number of cycles: {cycles}");
    cycles
}

/// `--export-parents`: one row per class of the source ontology — its id and
/// label, then for each property the ids and labels of its parents over that
/// property, `|`-joined. A parent over `p` is a filler `D` with the class
/// entailed under `p some D`, kept only where no other such filler is more
/// specific; two fillers that are equivalent under `p` both stay. Rows are in
/// IRI order; an obsolete or unsatisfiable class has no row, and neither have
/// `owl:Thing` and `owl:Nothing`. A cell's fillers stand in hash-set order,
/// seeded by the order the restriction classes were met in.
fn export_parents(
    model: &Model,
    prop_tokens: &[String],
    output: Option<&str>,
) -> Result<()> {
    use anyhow::Context;
    use std::io::Write;
    let props: Vec<String> = prop_tokens
        .iter()
        .map(|t| resolve_property(model, t).with_context(|| format!("owltools: unknown property `{t}`")))
        .collect::<Result<_>>()?;
    let all_classes: std::collections::BTreeSet<String> = model
        .ont
        .iter()
        .flat_map(|ac| crate::sig::typed_signature(&ac.component))
        .filter(|(k, _)| *k == crate::sig::kind::CLASS)
        .map(|(_, iri)| iri)
        .collect();

    // One named class per (property, filler), equivalent to the restriction,
    // classified with the ontology: `C ⊑ p some D` is then a plain named
    // subsumption.
    let aux_iri = |p: &str, d: &str| format!("{d}__{}", p.replace([':', '/'], "_"));
    let mut aux = model.clone();
    let mut aux_map: HashMap<String, (usize, String)> = HashMap::new();
    for (pi, p) in props.iter().enumerate() {
        for d in &all_classes {
            let iri = aux_iri(p, d);
            aux.ont.insert(Component::EquivalentClasses(horned_owl::model::EquivalentClasses(vec![
                CE::Class(aux.build.class(iri.clone())),
                CE::ObjectSomeValuesFrom {
                    ope: OPE::ObjectProperty(aux.build.object_property(p.clone())),
                    bce: Box::new(CE::Class(aux.build.class(d.clone()))),
                },
            ])));
            aux_map.insert(iri, (pi, d.clone()));
        }
    }
    let reasoner = crate::reason::el::Reasoner::classify(&aux);
    let unsat: HashSet<String> = reasoner.unsatisfiable().into_iter().collect();
    let pairs = reasoner.all_subsumptions();
    let entailed: HashSet<(&str, &str)> = pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    // Strict superclasses: an equivalent is the class's own node, not above it.
    let mut supers: HashMap<&str, Vec<&str>> = HashMap::new();
    for (a, b) in &pairs {
        if !entailed.contains(&(b.as_str(), a.as_str())) {
            supers.entry(a.as_str()).or_default().push(b.as_str());
        }
    }

    let labels = owltools_labels(model);
    let label = |iri: &str| labels.get(iri).cloned().unwrap_or_else(|| "null".to_string());
    let ids = crate::io::obo::IdCtx::new(model);
    let deprecated: HashSet<String> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa)
                if aa.ann.ap.0.as_ref() == "http://www.w3.org/2002/07/owl#deprecated" =>
            {
                let AnnotationSubject::IRI(s) = &aa.subject else { return None };
                let is_true = match &aa.ann.av {
                    AnnotationValue::Literal(Literal::Simple { literal })
                    | AnnotationValue::Literal(Literal::Language { literal, .. })
                    | AnnotationValue::Literal(Literal::Datatype { literal, .. }) => literal == "true",
                    _ => false,
                };
                is_true.then(|| s.as_ref().to_string())
            }
            _ => None,
        })
        .collect();

    // A hash set's iteration order over `items`, which arrive in their
    // insertion order.
    fn in_set_order<'a>(items: Vec<&'a str>) -> Vec<&'a str> {
        let hashes: Vec<i32> = items.iter().map(|i| crate::owlapi_hash::class_hash(i)).collect();
        crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|i| items[i]).collect()
    }

    let mut text = String::new();
    text.push_str("ClassID\tClassLabel");
    for p in &props {
        let frag = crate::owlapi_hash::iri_split(p).1;
        let cn = format!("{frag} {}", label(p));
        text.push_str(&format!("\t{cn} ID\t{cn} Label"));
    }
    text.push('\n');
    // The source ontology's own classes: the table lists these and is reasoned over
    // everything.
    let source_classes: std::collections::BTreeSet<String> = model
        .ont
        .iter()
        .filter(|ac| !model.imported_components.contains(ac))
        .flat_map(|ac| crate::sig::typed_signature(&ac.component))
        .filter(|(k, _)| *k == crate::sig::kind::CLASS)
        .map(|(_, iri)| iri)
        .collect();
    let mut classes: Vec<&String> = source_classes.iter().collect();
    classes.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
    for c in classes {
        if c == OWL_THING || c == OWL_NOTHING || deprecated.contains(c.as_str()) || unsat.contains(c.as_str()) {
            continue;
        }
        text.push_str(&ids.id(c));
        text.push('\t');
        text.push_str(&label(c));
        // Every superclass, as the reasoner's flattened node set hands them over;
        // the set holds owl:Thing too, which sizes it.
        let mut flat: Vec<&str> = supers.get(c.as_str()).cloned().unwrap_or_default();
        if !flat.contains(&OWL_THING) {
            flat.push(OWL_THING);
        }
        flat.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
        let flat = in_set_order(flat);
        for (pi, _) in props.iter().enumerate() {
            let over_p: Vec<&str> =
                flat.iter().copied().filter(|x| aux_map.get(*x).is_some_and(|(q, _)| *q == pi)).collect();
            let over_p = in_set_order(over_p);
            let direct: Vec<&str> = over_p
                .iter()
                .copied()
                .filter(|x| {
                    !over_p.iter().any(|y| y != x && supers.get(y).is_some_and(|s| s.contains(x)))
                })
                .collect();
            let fillers: Vec<&str> = direct.iter().map(|x| aux_map[*x].1.as_str()).collect();
            let ordered = in_set_order(fillers);
            let l1: Vec<String> = ordered.iter().map(|d| ids.id(d)).collect();
            let l2: Vec<String> = ordered.iter().map(|d| label(d)).collect();
            text.push('\t');
            text.push_str(&l1.join("|"));
            text.push('\t');
            text.push_str(&l2.join("|"));
        }
        text.push('\n');
    }
    match output {
        Some(path) => std::fs::write(path, text).with_context(|| format!("owltools: writing {path}"))?,
        None => std::io::stdout().write_all(text.as_bytes())?,
    }
    Ok(())
}

/// The label owltools reports for each entity: the first literal `rdfs:label`
/// in a hash set of the entity's label annotations — bucket order by the
/// annotation's hash, and within a bucket the order the ontology hands the
/// entity's annotation assertions over, which is bucket order by axiom hash
/// over every annotation of that subject.
pub(crate) fn owltools_labels(model: &Model) -> HashMap<String, String> {
    const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
    let mut cands: HashMap<String, Vec<(i32, i32, Option<String>)>> = HashMap::new();
    let mut subject_ann_count: HashMap<String, usize> = HashMap::new();
    let mut assertions = 0usize;
    for ac in model.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        assertions += 1;
        let AnnotationSubject::IRI(subj) = &aa.subject else { continue };
        let subj = subj.as_ref().to_string();
        *subject_ann_count.entry(subj.clone()).or_insert(0) += 1;
        if aa.ann.ap.0.as_ref() != RDFS_LABEL {
            continue;
        }
        let (val, dt, lang, is_iri) = crate::io::obo::av_lit_parts(&aa.ann.av);
        let axiom_hash = crate::owlapi_hash::annotation_assertion_hash(
            &subj,
            RDFS_LABEL,
            &aa.ann.av,
            &ac.ann,
            model.natural_order(),
        );
        let ann_hash =
            crate::io::obo::owlapi_annotation_hash_full(RDFS_LABEL, &val, dt.as_deref(), lang.as_deref(), is_iri);
        cands.entry(subj).or_default().push((axiom_hash, ann_hash, (!is_iri).then_some(val)));
    }
    cands
        .into_iter()
        .filter_map(|(subj, c)| {
            let total = subject_ann_count.get(&subj).copied().unwrap_or(c.len());
            let by_axiom: Vec<i32> = c.iter().map(|(h, _, _)| *h).collect();
            let handed: Vec<&(i32, i32, Option<String>)> =
                crate::owlapi_hash::subject_assertion_order(&by_axiom, total, assertions)
                    .into_iter()
                    .map(|i| &c[i])
                    .collect();
            let by_ann: Vec<i32> = handed.iter().map(|(_, h, _)| *h).collect();
            crate::owlapi_hash::hashset_order(&by_ann)
                .into_iter()
                .find_map(|i| handed[i].2.clone())
                .map(|text| (subj, text))
        })
        .collect()
}
