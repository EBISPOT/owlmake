//! `om owltools`: its command line, read one option after the other, and what each
//! option does to the ontologies the line has opened.
//!
//! The first ontology a line names is its source, and the others are its support
//! ontologies. An [`OwltoolsAct`] is one option with what follows it, and the acts run
//! in the order they are written in. What several of them share stands in modules of
//! its own:
//!
//! - [`crate::cmd::owltools_graph`], the graph of an ontology's subclass axioms:
//!   `--list-cycles`, and the relations between classes the subsets are made of;
//! - [`crate::cmd::owltools_subset`], what keeps or removes part of an ontology:
//!   `--extract-ontology-subset`, `--make-subset-by-properties`, `--remove-subset`,
//!   `--remove-classes-in-idspace`, `--remove-annotation-assertions`, …;
//! - [`crate::cmd::owltools_view`], `--build-property-view-ontology`;
//! - [`crate::cmd::owltools_files`], what writes files beside the ontology:
//!   `--create-slim`, `--extract-bridge-ontologies`, `--verify-changes`, …;
//! - [`crate::cmd::owltools_entities`], what goes entity by entity: `--copy-axioms`,
//!   `--obsolete-replace`, `--rename-entities-via-equivalent-classes`,
//!   `--make-default-abox`, `--i2c`;
//! - [`crate::cmd::owltools_reasoned`], what a reasoner has a part in:
//!   `--materialize-gcis`, `--remove-redundant-svfs`, `--remove-redundant-inferred-svfs`,
//!   `--reasoner-query`; and [`crate::cmd::owltools_entailed`], `--tag-entailed-axioms`.
//!
//! An option that is not there is refused by its name.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::{Context as _, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationSubject, AnnotationValue, ClassExpression as CE,
    Component, DeclareObjectProperty, EquivalentClasses, Literal, ObjectPropertyExpression as OPE, SubClassOf,
    SubObjectPropertyExpression,
};

use horned_owl::model::MutableOntology as _;

use crate::cmd::owltools_entities::{self, Copying};
use crate::cmd::owltools_files::{
    create_slim, disjoint_taxa, extract_bridges, taxon_disjoints, verify_changes, write_external_mappings,
    ExternalMappings, Slim, Taxa,
};
use crate::cmd::owltools_graph::list_cycles;
use crate::cmd::owltools_reasoned::{self, Query};
use crate::cmd::owltools_subset::{
    classes_in_idspace, classes_in_subset, extract_ontology_subset, forget_labels, keep_classes, keep_idspace,
    make_subset_by_properties, remove_annotations, remove_axioms, remove_axioms_about, remove_classes,
    remove_dangling, remove_tbox, remove_unlabelled_types,
    AnnotationsKept, AxiomKind, ByProperties, Dangling, Gaps, Subset, DEFINITION, SYNONYMS,
};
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
    /// `--make-subset-by-properties [-f] [-n] PROP… [//]`.
    MakeSubsetByProps { names: Vec<String>, dangling: Dangling },
    /// `--extract-ontology-subset [-s NAME] [-i FILE] [--fill-gaps|--minimal] [-u IRI]`.
    OntologySubset { subset: Subset, gaps: Gaps },
    /// `--add-imports-from-supports`: the source ontology imports each of the others,
    /// which are support ontologies no more.
    ImportSupport,
    /// `--add-support-from-imports`: what the source ontology imports is a support
    /// ontology too.
    SupportImports,
    /// `--extract-module [-n IRI] [-s IRI] [-c] [-m STAR|TOP|BOT] [NAME… //]`.
    Module(ModuleOf),
    /// `--export-table [-c] FILE`.
    ExportTable { header: bool, file: String },
    /// `--assert-inferred-subclass-axioms`.
    AssertInferred(Inferred),
    /// `--create-slim`.
    Slim(Slim),
    /// `--create-taxon-disjoint-over-in-taxon --root ID [-s] [--compact] [-o FILE|-c|-m]`.
    TaxonDisjoints { taxa: Taxa, to: Made },
    /// `--extract-bridge-ontologies -s ID [-d DIR] [-x]`.
    Bridges { id: String, dir: String, cut: bool },
    /// `--external-mappings-files`.
    ExternalMappings(ExternalMappings),
    /// `--verify-changes -p FILE [-o FILE] [--id-prefix-filter TEXT] [--check-missing-labels]`.
    VerifyChanges { previous: Input, report: Option<String>, prefix: Option<String>, labels: bool },
    /// `--rename-entity OLD NEW`.
    RenameEntity { old: String, new: String },
    /// `--merge ONTOLOGY`: fold it into the source ontology.
    Merge,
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
    RunReasoner(Reasoning),
    /// `--merge-equivalence-sets [-s PREFIX SCORE]… [-l PREFIX SCORE]…
    /// [-c PREFIX SCORE]… [-d PREFIX SCORE]… [-P PREFIX]… [-x]`: a set's leader,
    /// and the member its labels, comments and definitions are kept of, by
    /// prefix; the prefixes two classes of which are not merged; and whether the
    /// cross-references between annotated classes go.
    MergeEquivalenceSets(crate::cmd::merge_equivalent_sets::Options),
    /// `--remove-dangling`.
    RemoveDangling,
    /// `--remove-subset [-d|--keep-dangling] SUBSET`.
    RemoveSubset { name: String, keep_dangling: bool },
    /// `--build-property-view-ontology|--bpvo …`.
    PropertyView(crate::cmd::owltools_view::Options),
    /// `--list-cycles [-f|--fail-on-cycle]`.
    ListCycles { fail: bool },
    /// `--extract-properties [-s|--subproperties] [--no-shorthand] [-p PROP]…
    /// [--list PROP… //]`.
    ExtractProperties { props: Vec<NamedProperty>, subproperties: bool, shorthand: bool },
    /// `--remove-tbox`.
    RemoveTbox,
    /// `--remove-annotation-assertions [-l] [-s] [-d] [-r] [-p IRI]…`.
    RemoveAnnotations(AnnotationsKept),
    /// `--remove-dangling-annotations`.
    RemoveDanglingAnnotations,
    /// `--remove-imports-declarations`, or `--remove-import-declaration IRI`.
    RemoveImports(Option<String>),
    /// `--add-obo-shorthand-to-properties [-m|-r|--always-add]`: whether a property that
    /// has a shorthand or an xref is given another. With `-r|--replace-all` it is, and keeps
    /// those it has.
    AddShorthands { always: bool },
    /// `--remove-external-classes [-k] SPACE` and `--remove-classes-in-idspace [-d]
    /// SPACE`: whether the classes of the id space are those that stay.
    RemoveIdspace { space: String, others: bool, keep_dangling: bool },
    /// `--remove-axioms-about [-v] SPACE`: with `-v`, those about any other class.
    RemoveAxiomsAbout { space: String, others: bool },
    /// `--remove-axioms -t TYPE`, `--remove-disjoints` and `--remove-abox`.
    RemoveAxioms(&'static str, Vec<AxiomKind>),
    /// `--extract-subset [-x] NAME`: whether what is left dangling goes.
    KeepSubset { name: String, keep_dangling: bool },
    /// `--add-ontology-annotation [-u] PROPERTY TEXT`.
    AnnotateOntology { property: String, text: String, datatype: &'static str },
    /// `--set-ontology-id [-v|--version-iri IRI] IRI`.
    SetOntologyId { iri: String, version: Option<String> },
    /// `--export-parents [-p LIST] [-o FILE]`: a table of every class's direct
    /// inferred parents over each listed property.
    ExportParents { props: Vec<String>, output: Option<String> },
    /// `--ontology-to-markdown [-l LEVEL] DIR`: a page for each entity.
    Markdown { dir: String, level: i32 },
    /// `--reasoner NAME`: the reasoner the operations after it ask, of the ontology as it
    /// is here.
    Reasoner(String),
    /// `--tag-entailed-axioms`.
    TagEntailed,
    /// `--materialize-gcis [-m]`: whether the ontology keeps its own axioms.
    MaterializeGcis { merge: bool },
    /// `--remove-redundant-svfs`, and `--remove-redundant-inferred-svfs`.
    RemoveRedundantRelations { inferred: bool },
    /// `--reasoner-query [-r NAME] [-m] [-d|-a|-e] (EXPRESSION|-l LABEL)`.
    ReasonerQuery(Query),
    /// `--make-ontology-from-results IRI`: an ontology of the classes the queries found.
    FromResults { iri: String },
    /// `--copy-axioms -m MAPPING -s SOURCE [-n] [-d] [-l] [--no-strict]`: with `-n` the
    /// ontology is a new one of what is copied.
    CopyAxioms { mapping: Input, source: Input, new: bool, how: Copying },
    /// `--obsolete-replace OLD NEW`.
    ObsoleteReplace { old: String, new: String },
    /// `--rename-entities-via-equivalent-classes [-p PREFIX] [-q PREFIX]`.
    RenameViaEquivalents { from: Option<String>, to: Option<String> },
    /// `--make-default-abox`.
    DefaultAbox,
    /// `--i2c [-s]`: whether nothing else stays in the ontology.
    ClassesOfIndividuals { alone: bool },
    /// An ontology named after an operation: it joins the support ontologies there.
    Support,
    /// `-o|--output [-f FORMAT [--no-check]] FILE`: write the ontology as it stands
    /// there. The operations after it go on from the same ontology.
    Write { file: String, format: crate::io::Format, checked: bool },
}

/// What becomes of an ontology an operation makes.
enum Made {
    /// It is written to a file.
    File(String),
    /// `-c|--copy`: it is the ontology from here on.
    Source,
    /// `-m|--merge`: its axioms join those of the ontology.
    Merged,
}

impl OwltoolsAct {
    /// Whether it asks the reasoner that was named ahead of it.
    fn asks_the_reasoner(&self) -> bool {
        matches!(
            self,
            OwltoolsAct::TagEntailed
                | OwltoolsAct::MaterializeGcis { .. }
                | OwltoolsAct::RemoveRedundantRelations { .. }
                | OwltoolsAct::ReasonerQuery(_)
        )
    }
}

/// The reasoner a line has named.
struct Asked {
    name: String,
    /// The ontology it was named over, where that is another than the one that stands when it
    /// is asked: it knows nothing of what an operation has done since.
    over: Option<Model>,
}

impl Asked {
    /// Which reasoner `operation` asks: the one named, if there is one.
    fn kind(reasoner: &Option<Asked>, operation: &str) -> Result<crate::cmd::reason::ReasonerKind> {
        use crate::cmd::reason::ReasonerKind;
        let named = reasoner.as_ref().map(|reasoner| reasoner.name.as_str());
        match named.with_context(|| format!("owltools {operation}: no reasoner is named ahead of it (`--reasoner NAME`)"))? {
            "elk" | "welk" | "mexr" => Ok(ReasonerKind::Elk),
            "hermit" => Ok(ReasonerKind::Hermit),
            other => anyhow::bail!("owltools {operation}: there is no reasoner `{other}`"),
        }
    }

    /// The ontology it answers of, where `model` is the one that stands. The one that
    /// extends another (`mexr`) follows the ontology.
    fn over<'a>(reasoner: &'a Option<Asked>, model: &'a Model) -> &'a Model {
        let named = reasoner.as_ref().filter(|reasoner| reasoner.name != "mexr");
        named.and_then(|reasoner| reasoner.over.as_ref()).unwrap_or(model)
    }
}

/// How `--assert-inferred-subclass-axioms` states what it infers.
struct Inferred {
    /// `--always-assert-super-classes`: what a definition says of a class is stated in
    /// subclass axioms too.
    always: bool,
    /// `--keepRedundant` for not: a subclass axiom another implies goes.
    remove_redundant: bool,
    /// `--markIsInferred`: each axiom that is added is annotated
    /// `oboInOwl:is_inferred "true"`.
    mark: bool,
    /// `--useIsInferred`, `--ignoreNonInferredForRemove`: only an axiom so annotated
    /// goes.
    marked_alone: bool,
    /// `--allowEquivalencies`: two named classes may be equivalent.
    allow_equivalent: bool,
}

/// What `--run-reasoner` is asked for.
#[derive(Default)]
struct Reasoning {
    /// `-u|--list-unsatisfiable`, and `-x|--remove-unsatisfiable`.
    list_unsat: bool,
    remove_unsat: bool,
    /// `-e|--show-explanation`: with each unsatisfiable class, why it is.
    explain: bool,
    /// `-m|--unsatisfiable-module FILE`.
    module: Option<String>,
    /// `--assert-implied`.
    assert_implied: bool,
}

/// What `--extract-module` takes a module of, and of what.
struct ModuleOf {
    /// `-n`: the IRI of the module, which has none where none is given.
    iri: Option<String>,
    /// `-s|--source`: the ontology, by its IRI; the source ontology where none is given.
    of: Option<String>,
    method: crate::extract::Method,
    /// The entities it is for, by label, IRI or identifier. With `-c|--merge` they are
    /// the classes and object properties the source ontology names.
    seeds: Option<Vec<String>>,
    /// `-d`: it is for what is below each of them as well, as the reasoner of this name finds.
    below: Option<String>,
}

/// An ontology the command line names beside the source ontology.
struct Support {
    /// It, with what it imports held apart from it.
    model: Model,
    /// What it is called ([`ontology_names`]).
    name: String,
    /// Where it was read from.
    from: Option<PathBuf>,
}

/// The file each IRI stands for.
type Catalog = std::collections::BTreeMap<String, PathBuf>;

/// Add what `read` maps to `catalog`, but for what it maps already.
fn add_to_catalog(catalog: &mut Rc<Catalog>, read: Catalog) {
    let mapped = Rc::make_mut(catalog);
    for (iri, file) in read {
        mapped.entry(iri).or_insert(file);
    }
}

/// An ontology a command line names, by its file or its IRI, and what the catalogs
/// named ahead of it map: the ontology itself where it is an IRI, and what it imports.
struct Input {
    name: String,
    catalog: Rc<Catalog>,
    /// `--create-ontology`: it is read from nowhere, and is an empty ontology with this
    /// IRI and version IRI.
    made: Option<(String, Option<String>)>,
}

impl Input {
    fn open(&self) -> Result<Model> {
        if let Some((iri, version)) = &self.made {
            let mut model = Model::new();
            set_ontology_id(&mut model, iri, version.as_deref());
            model.new_document_format();
            return Ok(model);
        }
        use crate::io::imports::{through, Places, Web};
        let is_iri = ["http:", "https:", "file:"].iter().any(|scheme| self.name.starts_with(scheme));
        through(Places { catalog: self.catalog.as_ref().clone(), web: Web::Fetched }, || match is_iri {
            true => crate::cmd::load_iri_via_catalog(&self.name, None, &self.catalog),
            false => crate::io::load(std::path::Path::new(&self.name)),
        })
        .with_context(|| format!("owltools: loading {}", self.name))
    }

    /// The file it is read from, where it is one.
    fn file(&self) -> Option<PathBuf> {
        if ["http:", "https:"].iter().any(|scheme| self.name.starts_with(scheme)) {
            return crate::cmd::catalog_resolve(&self.catalog, &self.name);
        }
        Some(crate::io::file_iri_path(&self.name).unwrap_or_else(|| PathBuf::from(&self.name)))
    }

    /// Lend `model`, read from here, what it imports.
    fn read_imports(&self, model: &mut Model) -> Result<()> {
        crate::cmd::resolve_import_closure(model, &crate::cmd::command_import_rule(&self.catalog))
            .with_context(|| format!("owltools: resolving imports of {}", self.name))
    }
}

/// The names that follow the argument at `i`, up to a `//` or the next option; `i`
/// is left at the last of them, or at the `//`.
fn list_after(args: &[String], i: &mut usize) -> Vec<String> {
    let mut names = Vec::new();
    while let Some(name) = args.get(*i + 1).filter(|name| !name.starts_with('-')) {
        *i += 1;
        if name == "//" {
            break;
        }
        names.push(name.clone());
    }
    names
}

fn owltools_run(args: &[String]) -> Result<i32> {
    // Any number of ontologies may precede the first operation: the FIRST is the
    // source ontology and the rest are SUPPORT ontologies, which
    // `--merge-support-ontologies` then folds in. MONDO's `debug.owl` passes
    // three (`mondo-edit.obo disjoint_sibs.owl imports/equivalencies.owl`).
    let mut inputs: Vec<Input> = Vec::new();
    // What the catalogs named so far map. Of two that map an IRI the first counts.
    let mut catalog: Rc<Catalog> = Default::default();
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
            "--silence-elk" | "--no-logging" | "--log-error"
            | "--log-warning" | "--log-info" | "--log-debug" | "--no-debug"
            | "--monitor-memory" => {}
            "--use-catalog" | "--use-catalog-xml" => {
                let file = std::path::Path::new("catalog-v001.xml");
                let read = crate::cmd::parse_catalog(file).context("owltools: reading catalog-v001.xml")?;
                add_to_catalog(&mut catalog, read);
            }
            "--catalog-xml" => {
                i += 1;
                let file = std::path::Path::new(args.get(i).context("owltools --catalog-xml names no file")?);
                if !file.is_file() {
                    anyhow::bail!("owltools --catalog-xml: there is no file {}", file.display());
                }
                let read = crate::cmd::parse_catalog(file);
                add_to_catalog(&mut catalog, read.with_context(|| format!("owltools: reading {}", file.display()))?);
            }
            "--map-ontology-iri" => {
                let (Some(iri), Some(file)) = (args.get(i + 1), args.get(i + 2)) else {
                    anyhow::bail!("owltools --map-ontology-iri takes an IRI and a file");
                };
                add_to_catalog(&mut catalog, Catalog::from([(iri.clone(), PathBuf::from(file))]));
                i += 2;
            }
            "--merge" => {
                i += 1;
                let name = args.get(i).context("owltools --merge names no ontology")?.clone();
                inputs.push(Input { name, catalog: catalog.clone(), made: None });
                acts.push(OwltoolsAct::Merge);
            }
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
            "--add-imports-from-support" | "--add-imports-from-supports" => acts.push(OwltoolsAct::ImportSupport),
            "--add-support-from-imports" => acts.push(OwltoolsAct::SupportImports),
            "--extract-module" => {
                use crate::extract::Method;
                let mut module =
                    ModuleOf { iri: None, of: None, method: Method::Bot, seeds: Some(Vec::new()), below: None };
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    let mut value = || {
                        i += 1;
                        args.get(i + 1).cloned().with_context(|| format!("owltools {a}: {option} names nothing"))
                    };
                    match option {
                        "-n" => module.iri = Some(value()?),
                        "-s" | "--source" => module.of = Some(value()?),
                        "-c" | "--merge" => module.seeds = None,
                        "-m" | "--module-type" => {
                            module.method = match value()?.as_str() {
                                "BOT" => Method::Bot,
                                "TOP" => Method::Top,
                                "STAR" => Method::Star,
                                other => anyhow::bail!("owltools {a}: `{other}` is no type of module"),
                            }
                        }
                        "-d" => module.below = Some(reasoner.clone()),
                        _ => break,
                    }
                    i += 1;
                }
                if let Some(seeds) = &mut module.seeds {
                    *seeds = list_after(args, &mut i);
                }
                acts.push(OwltoolsAct::Module(module));
            }
            "--export-table" => {
                let header = args.get(i + 1).is_some_and(|a| a == "-c");
                i += 1 + usize::from(header);
                let file = args.get(i).filter(|file| !file.starts_with('-'));
                let file = file.with_context(|| format!("owltools {a} names no file"))?.clone();
                acts.push(OwltoolsAct::ExportTable { header, file });
            }
            "--create-ontology" => {
                let mut version = None;
                while args.get(i + 1).is_some_and(|a| a == "-v" || a == "--version-iri") {
                    version = args.get(i + 2).cloned();
                    i += 2;
                }
                i += 1;
                let iri = args.get(i).with_context(|| format!("owltools {a} names no IRI"))?;
                if !inputs.is_empty() || !acts.is_empty() {
                    anyhow::bail!("owltools {a} is supported ahead of any ontology and any other operation");
                }
                let iri = match iri.starts_with("http:") {
                    true => iri.clone(),
                    false => format!("http://purl.obolibrary.org/obo/{iri}"),
                };
                inputs.push(Input { name: iri.clone(), catalog: catalog.clone(), made: Some((iri, version)) });
            }
            "--assert-inferred-subclass-axioms" => {
                let mut how = Inferred {
                    always: false,
                    remove_redundant: true,
                    mark: false,
                    marked_alone: false,
                    allow_equivalent: false,
                };
                while let Some(option) = args.get(i + 1) {
                    match option.as_str() {
                        "--removeRedundant" => how.remove_redundant = true,
                        "--keepRedundant" => how.remove_redundant = false,
                        "--markIsInferred" => how.mark = true,
                        "--useIsInferred" => (how.mark, how.marked_alone) = (true, true),
                        "--ignoreNonInferredForRemove" => how.marked_alone = true,
                        "--allowEquivalencies" => how.allow_equivalent = true,
                        "--always-assert-super-classes" => how.always = true,
                        "--reportFile" => anyhow::bail!("owltools {a} {option} is not supported"),
                        _ => break,
                    }
                    i += 1;
                }
                // What is marked decides nothing where nothing is marked.
                how.marked_alone &= how.mark;
                acts.push(OwltoolsAct::AssertInferred(how));
            }
            "--create-slim" => {
                let mut slim = Slim::default();
                while let Some(option) = args.get(i + 1) {
                    let value = || args.get(i + 2).cloned().with_context(|| format!("owltools {a}: {option} names nothing"));
                    match option.as_str() {
                        "-i" | "--ids" => slim.ids = value()?,
                        "--output-owl" => slim.owl = Some(value()?),
                        "--output-obo" => slim.obo = Some(value()?),
                        "--old-owl" | "--old-obo" => slim.old.push(value()?),
                        "--iri" => slim.iri = value()?,
                        _ => break,
                    }
                    i += 2;
                }
                if slim.ids.is_empty() || slim.iri.is_empty() || (slim.owl.is_none() && slim.obo.is_none()) {
                    anyhow::bail!("owltools {a} takes a list (`--ids`), an IRI (`--iri`) and a file to write (`--output-owl`, `--output-obo`)");
                }
                acts.push(OwltoolsAct::Slim(slim));
            }
            "--create-taxon-disjoint-over-in-taxon" => {
                let (mut root, mut itself, mut compact) = (None, false, false);
                let mut file = "taxslim-disjoint-over-in-taxon.owl".to_string();
                let (mut copy, mut merge) = (false, false);
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    match option {
                        "-r" | "--root" | "-o" => {
                            i += 1;
                            let value = args.get(i + 1).with_context(|| format!("owltools {a}: {option} names nothing"))?.clone();
                            match option {
                                "-o" => file = value,
                                _ => root = Some(value),
                            }
                        }
                        "-s" => itself = true,
                        "-c" | "--copy" => copy = true,
                        "-m" | "--merge" => merge = true,
                        "--compact" => compact = true,
                        _ => break,
                    }
                    i += 1;
                }
                let root = root.with_context(|| format!("owltools {a}: no taxon is named (`--root ID`)"))?;
                let to = match (merge, copy) {
                    (true, _) => Made::Merged,
                    (false, true) => Made::Source,
                    (false, false) => Made::File(file),
                };
                acts.push(OwltoolsAct::TaxonDisjoints { taxa: Taxa { root, itself, compact }, to });
            }
            "--extract-bridge-ontologies" => {
                let (mut id, mut dir, mut cut) = (None, "bridge/".to_string(), false);
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    match option {
                        "-d" | "-s" => {
                            i += 1;
                            let value = args.get(i + 1).with_context(|| format!("owltools {a}: {option} names nothing"))?.clone();
                            match option {
                                "-d" => dir = value,
                                _ => id = Some(value),
                            }
                        }
                        "-x" => cut = true,
                        "-c" => anyhow::bail!("owltools {a} {option} is not supported"),
                        _ => break,
                    }
                    i += 1;
                }
                let id = id.with_context(|| format!("owltools {a}: it is not said which ontology this is (`-s ID`)"))?;
                acts.push(OwltoolsAct::Bridges { id, dir, cut });
            }
            "--external-mappings-files" => {
                let mut to = ExternalMappings {
                    folder: ".".to_string(),
                    databases: Vec::new(),
                    label_prefix: String::new(),
                    comment_prefix: "!".to_string(),
                };
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    i += 1;
                    if option == "--externals" {
                        to.databases = list_after(args, &mut i);
                        continue;
                    }
                    let value = match option {
                        "-o" | "--output" | "--output-folder" => &mut to.folder,
                        "--label-prefix" => &mut to.label_prefix,
                        "--comment-prefix" => &mut to.comment_prefix,
                        "--go-external-default" => {
                            let default = ["EC", "MetaCyc", "Reactome", "RESID", "UM-BBD_enzymeID", "UM-BBD_pathwayID", "Wikipedia"];
                            to.databases = default.map(String::from).to_vec();
                            to.label_prefix = "GO:".to_string();
                            continue;
                        }
                        "--load-headers-from" | "--load-headers" | "--set-header-file-suffix" => {
                            anyhow::bail!("owltools {a} {option} is not supported")
                        }
                        _ => {
                            i -= 1;
                            break;
                        }
                    };
                    i += 1;
                    *value = args.get(i).with_context(|| format!("owltools {a}: {option} names nothing"))?.clone();
                }
                if to.databases.is_empty() {
                    anyhow::bail!("owltools {a}: no database is named (`--externals DB…`)");
                }
                acts.push(OwltoolsAct::ExternalMappings(to));
            }
            "--verify-changes" => {
                let (mut previous, mut report, mut prefix, mut labels) = (None, None, None, false);
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    let to = match option {
                        "-p" | "--previous" => &mut previous,
                        "-o" | "--report-file" => &mut report,
                        "--id-prefix-filter" => &mut prefix,
                        "--check-missing-labels" => {
                            labels = true;
                            i += 1;
                            continue;
                        }
                        _ => break,
                    };
                    *to = Some(args.get(i + 2).with_context(|| format!("owltools {a}: {option} names nothing"))?.clone());
                    i += 2;
                }
                let name = previous.with_context(|| format!("owltools {a}: no previous version is named (`-p FILE`)"))?;
                acts.push(OwltoolsAct::VerifyChanges { previous: Input { name, catalog: catalog.clone(), made: None }, report, prefix, labels });
            }
            "--rename-entity" => {
                let (Some(old), Some(new)) = (args.get(i + 1).cloned(), args.get(i + 2).cloned()) else {
                    anyhow::bail!("owltools {a} takes the IRI an entity has and the one it is to have");
                };
                acts.push(OwltoolsAct::RenameEntity { old, new });
                i += 2;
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
                    acts.push(OwltoolsAct::Reasoner(name.clone()));
                    i += 1;
                }
            }
            "--init-reasoner" => {
                while args.get(i + 1).is_some_and(|a| a == "-r") {
                    let name = args.get(i + 2).context("owltools: -r names no reasoner")?;
                    reasoner.clone_from(name);
                    i += 2;
                }
                acts.push(OwltoolsAct::Reasoner(reasoner.clone()));
            }
            "--tag-entailed-axioms" => acts.push(OwltoolsAct::TagEntailed),
            "--materialize-gcis" => {
                let merge = args.get(i + 1).is_some_and(|a| a == "-m" || a == "--merge");
                i += usize::from(merge);
                acts.push(OwltoolsAct::MaterializeGcis { merge });
            }
            "--remove-redundant-svfs" => acts.push(OwltoolsAct::RemoveRedundantRelations { inferred: false }),
            "--remove-redundant-inferred-svfs" => acts.push(OwltoolsAct::RemoveRedundantRelations { inferred: true }),
            "--reasoner-query" => {
                let mut query = Query { expression: String::new(), label: false, below: true, above: true, named: false, quiet: false };
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    match option {
                        "-r" => {
                            i += 1;
                            let name = args.get(i + 1).with_context(|| format!("owltools {a}: {option} names no reasoner"))?;
                            query.named |= name.eq_ignore_ascii_case("elk");
                            reasoner.clone_from(name);
                            acts.push(OwltoolsAct::Reasoner(name.clone()));
                        }
                        "-m" => query.named = true,
                        "-d" => (query.below, query.above) = (true, false),
                        "-a" => (query.below, query.above) = (false, true),
                        "-e" => (query.below, query.above) = (false, false),
                        "--cache" => query.quiet = true,
                        "-l" => {
                            query.label = true;
                            i += 1;
                            break;
                        }
                        "-i" | "-x" | "-c" | "--stdin" => anyhow::bail!("owltools {a} {option} is not supported"),
                        _ => break,
                    }
                    i += 1;
                }
                i += 1;
                query.expression = args.get(i).with_context(|| format!("owltools {a} takes a class expression"))?.clone();
                acts.push(OwltoolsAct::ReasonerQuery(query));
            }
            "--make-ontology-from-results" => {
                i += 1;
                let iri = args.get(i).with_context(|| format!("owltools {a} names no IRI"))?;
                if iri.starts_with('-') {
                    anyhow::bail!("owltools {a} {iri} is not supported");
                }
                acts.push(OwltoolsAct::FromResults { iri: iri.clone() });
            }
            "--copy-axioms" => {
                let (mut mapping, mut source, mut new, mut how) = (None, None, false, Copying::default());
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    match option {
                        "-m" | "--map-ontology" | "-s" | "--source-ontology" => {
                            i += 1;
                            let name = args.get(i + 1).with_context(|| format!("owltools {a}: {option} names no ontology"))?.clone();
                            let to = if option.contains("-m") { &mut mapping } else { &mut source };
                            *to = Some(Input { name, catalog: catalog.clone(), made: None });
                        }
                        "-n" | "--new" => new = true,
                        "-l" | "--logic" => how.coherent = true,
                        "--no-strict" => how.greedy = true,
                        "-d" | "--copy-duplicates" => how.duplicates = true,
                        _ => break,
                    }
                    i += 1;
                }
                let mapping = mapping.with_context(|| format!("owltools {a}: no ontology is named that maps the classes (`-m ONTOLOGY`)"))?;
                let source = source.with_context(|| format!("owltools {a}: no ontology is named to copy from (`-s ONTOLOGY`)"))?;
                acts.push(OwltoolsAct::CopyAxioms { mapping, source, new, how });
            }
            "--obsolete-replace" => {
                let (Some(old), Some(new)) = (args.get(i + 1).cloned(), args.get(i + 2).cloned()) else {
                    anyhow::bail!("owltools {a} takes the class that is obsolete and the one that replaces it");
                };
                acts.push(OwltoolsAct::ObsoleteReplace { old, new });
                i += 2;
            }
            "--rename-entities-via-equivalent-classes" => {
                let (mut from, mut to) = (None, None);
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    let prefix = match option {
                        "-p" | "--prefix" => &mut from,
                        "-q" | "--prefix-to" => &mut to,
                        _ => break,
                    };
                    *prefix = Some(args.get(i + 2).with_context(|| format!("owltools {a}: {option} names no prefix"))?.clone());
                    i += 2;
                }
                acts.push(OwltoolsAct::RenameViaEquivalents { from, to });
            }
            "--make-default-abox" => acts.push(OwltoolsAct::DefaultAbox),
            "--i2c" => {
                let alone = args.get(i + 1).is_some_and(|a| a == "-s");
                i += usize::from(alone);
                acts.push(OwltoolsAct::ClassesOfIndividuals { alone });
            }
            // The similarity of the individuals of two ontologies, by the attributes they
            // have in common: a measure over a graph, and no operation on an ontology.
            "--fsim-compare-atts" => {
                anyhow::bail!("owltools {a} is not supported: it measures semantic similarity, which owlmake does not");
            }
            "--run-reasoner" => {
                let mut asked = Reasoning::default();
                let mut j = i + 1;
                while j < args.len() {
                    match args[j].as_str() {
                        "-r" | "--reasoner" => {
                            j += 1;
                            if let Some(name) = args.get(j) {
                                reasoner.clone_from(name);
                                acts.push(OwltoolsAct::Reasoner(name.clone()));
                            }
                        }
                        "-u" | "--list-unsatisfiable" => asked.list_unsat = true,
                        "-x" | "--remove-unsatisfiable" => {
                            asked.remove_unsat = true;
                            asked.list_unsat = true;
                        }
                        "-e" | "--show-explanation" => asked.explain = true,
                        "--assert-implied" => asked.assert_implied = true,
                        "-m" | "--unsatisfiable-module" => {
                            asked.module = args.get(j + 1).cloned();
                            j += 1;
                        }
                        // Each of these changes what the command prints or
                        // writes, and none is implemented: refused by name.
                        opt @ ("--indirect" | "--trace-module-axioms") => {
                            anyhow::bail!("owltools --run-reasoner {opt} is not supported");
                        }
                        _ => break,
                    }
                    j += 1;
                }
                acts.push(OwltoolsAct::RunReasoner(asked));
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
            "--remove-subset" => {
                let mut keep_dangling = false;
                while args.get(i + 1).is_some_and(|a| a == "-d" || a == "--keep-dangling") {
                    keep_dangling = true;
                    i += 1;
                }
                i += 1;
                let name = args.get(i).context("owltools --remove-subset names no subset")?.clone();
                acts.push(OwltoolsAct::RemoveSubset { name, keep_dangling });
            }
            "--build-property-view-ontology" | "--bpvo" => {
                let (view, read) = crate::cmd::owltools_view::Options::read(&args[i + 1..], &reasoner)?;
                reasoner.clone_from(&view.reasoner);
                acts.push(OwltoolsAct::PropertyView(view));
                i += read;
            }
            "--make-subset-by-properties" => {
                let mut dangling = Dangling::Refused;
                while let Some(option) = args.get(i + 1) {
                    match option.as_str() {
                        // With both, what is dangling before does not stop it and stays.
                        "-n" | "--no-remove-dangling" => dangling = Dangling::Kept,
                        "-f" | "--force" if dangling == Dangling::Refused => dangling = Dangling::Removed,
                        "-f" | "--force" => {}
                        _ => break,
                    }
                    i += 1;
                }
                acts.push(OwltoolsAct::MakeSubsetByProps { names: list_after(args, &mut i), dangling });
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
                let mut kept = AnnotationsKept::default();
                while let Some(option) = args.get(i + 1) {
                    match option.as_str() {
                        "-r" | "--preserve-relations" => kept.of_every_entity = true,
                        "-l" | "--preserve-labels" => kept.properties.push(RDFS_LABEL.to_string()),
                        "-s" | "--preserve-synonyms" => kept.properties.extend(SYNONYMS.map(String::from)),
                        "-d" | "--preserve-definitions" => kept.properties.push(DEFINITION.to_string()),
                        // What it says of an entity being obsolete stays with it as without.
                        "--remove-deprecation-axioms" => {}
                        "-p" | "--preserve-property" => {
                            i += 1;
                            let named = args.get(i + 1).with_context(|| format!("owltools {a} {option} names no property"))?;
                            kept.properties.push(named.clone());
                        }
                        _ => break,
                    }
                    i += 1;
                }
                acts.push(OwltoolsAct::RemoveAnnotations(kept));
            }
            "--remove-dangling-annotations" => acts.push(OwltoolsAct::RemoveDanglingAnnotations),
            "--remove-imports-declarations" => acts.push(OwltoolsAct::RemoveImports(None)),
            "--remove-import-declaration" => {
                i += 1;
                let iri = args.get(i).with_context(|| format!("owltools {a} names no import"))?.clone();
                acts.push(OwltoolsAct::RemoveImports(Some(iri)));
            }
            "--add-obo-shorthand-to-properties" => {
                let mut always = false;
                while let Some(option) = args.get(i + 1) {
                    match option.as_str() {
                        "-m" | "--add-missing" => always = false,
                        "--always-add" | "-r" | "--replace-all" => always = true,
                        _ => break,
                    }
                    i += 1;
                }
                acts.push(OwltoolsAct::AddShorthands { always });
            }
            "--remove-external-classes" | "--remove-classes-in-idspace" => {
                let others = a == "--remove-external-classes";
                let (mut space, mut keep_dangling) = (None, false);
                while let Some(option) = args.get(i + 1) {
                    match option.as_str() {
                        "-k" | "--keepDangling" if others => keep_dangling = true,
                        "-d" | "--keep-dangling" if !others => keep_dangling = true,
                        "-s" | "--idspace" if !others => {
                            i += 1;
                            space = args.get(i + 1).cloned();
                        }
                        _ => break,
                    }
                    i += 1;
                }
                if space.is_none() {
                    i += 1;
                    space = args.get(i).filter(|space| !space.starts_with('-')).cloned();
                }
                let space = space.with_context(|| format!("owltools {a} names no id space"))?;
                acts.push(OwltoolsAct::RemoveIdspace { space, others, keep_dangling });
            }
            "--remove-axioms-about" => {
                let mut others = false;
                // What is left dangling stays, with `-d` as without it.
                while let Some(option) = args.get(i + 1).filter(|a| ["-v", "--invert", "-d", "--keep-dangling"].contains(&a.as_str())) {
                    others |= option == "-v" || option == "--invert";
                    i += 1;
                }
                i += 1;
                let space = args.get(i).filter(|space| !space.starts_with('-'));
                let space = space.with_context(|| format!("owltools {a} names no id space"))?.clone();
                acts.push(OwltoolsAct::RemoveAxiomsAbout { space, others });
            }
            "--remove-axioms" => {
                let mut kind = None;
                while args.get(i + 1).is_some_and(|a| a == "-t" || a == "--axiom-type") {
                    let name = args.get(i + 2).with_context(|| format!("owltools {a} -t names no type of axiom"))?;
                    kind = Some(AxiomKind::named(name).with_context(|| format!("owltools {a} -t: `{name}` is no type of axiom"))?);
                    i += 2;
                }
                let kind = kind.with_context(|| format!("owltools {a}: no type of axiom is named (`-t TYPE`)"))?;
                acts.push(OwltoolsAct::RemoveAxioms("--remove-axioms", vec![kind]));
            }
            "--remove-disjoints" => {
                use horned_owl::model::ComponentKind as K;
                let kinds = [K::DisjointClasses, K::DisjointUnion, K::DisjointObjectProperties, K::DisjointDataProperties];
                acts.push(OwltoolsAct::RemoveAxioms("--remove-disjoints", kinds.map(AxiomKind).to_vec()));
            }
            "--remove-abox" => {
                use horned_owl::model::ComponentKind as K;
                let kinds = [K::DifferentIndividuals, K::ClassAssertion, K::ObjectPropertyAssertion, K::DeclareNamedIndividual];
                acts.push(OwltoolsAct::RemoveAxioms("--remove-abox", kinds.map(AxiomKind).to_vec()));
            }
            "--extract-subset" => {
                let mut keep_dangling = true;
                while args.get(i + 1).is_some_and(|a| a == "-x" || a == "--remove-dangling") {
                    keep_dangling = false;
                    i += 1;
                }
                i += 1;
                let name = args.get(i).with_context(|| format!("owltools {a} names no subset"))?.clone();
                acts.push(OwltoolsAct::KeepSubset { name, keep_dangling });
            }
            "--add-ontology-annotation" => {
                let mut datatype = "http://www.w3.org/2001/XMLSchema#string";
                while args.get(i + 1).is_some_and(|a| a == "-u") {
                    datatype = "http://www.w3.org/2001/XMLSchema#anyURI";
                    i += 1;
                }
                let (Some(property), Some(text)) = (args.get(i + 1).cloned(), args.get(i + 2).cloned()) else {
                    anyhow::bail!("owltools {a} takes a property and a text");
                };
                acts.push(OwltoolsAct::AnnotateOntology { property, text, datatype });
                i += 2;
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
                let (mut subset, mut gaps) = (Subset::default(), Gaps::Spanned);
                while let Some(option) = args.get(i + 1).map(String::as_str) {
                    let mut value = || {
                        i += 1;
                        args.get(i + 1).cloned().with_context(|| format!("owltools --extract-ontology-subset: {option} names nothing"))
                    };
                    match option {
                        "--fill-gaps" => gaps = Gaps::Filled,
                        "--minimal" => gaps = Gaps::Left,
                        "-s" | "--subset" => subset.name = Some(value()?),
                        "-u" | "--uri" | "--iri" => subset.iri = Some(value()?),
                        "-i" | "--input-file" => {
                            let file = value()?;
                            let ids = std::fs::read_to_string(&file).with_context(|| format!("owltools: reading {file}"))?;
                            subset.ids = ids.lines().map(str::to_string).collect();
                        }
                        _ => break,
                    }
                    i += 1;
                }
                acts.push(OwltoolsAct::OntologySubset { subset, gaps });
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
                inputs.push(Input { name: s.to_string(), catalog: catalog.clone(), made: None });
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
    let mut model = first.open()?;
    // What the input imports is loaded too: a reasoner and a module are of the whole
    // closure, while a save still writes the ontology's own components alone.
    first.read_imports(&mut model)?;
    let mut named: std::collections::VecDeque<(Model, Option<PathBuf>)> = Default::default();
    for other in rest {
        let mut read = other.open()?;
        // What it imports is read with it, and is not part of it.
        other.read_imports(&mut read)?;
        crate::cmd::set_imports_apart(&mut read);
        named.push_back((read, other.file()));
    }
    let names = if named.is_empty() { Vec::new() } else { ontology_names(std::iter::once(&model).chain(named.iter().map(|(read, _)| read))) };
    let mut names = names.into_iter().skip(1);
    // The support ontologies, each by what it is called: those named before the first
    // operation, and each of the others from where the line names it.
    let mut support: Vec<Support> = Vec::new();
    // Those that have become imports of the source ontology: they are what they were.
    let mut opened: Vec<Support> = Vec::new();
    let mut join = |model: &mut Model, support: &mut Vec<Support>| {
        let (Some((read, from)), Some(name)) = (named.pop_front(), names.next()) else { return };
        note_opened(model, &[&read]);
        support.push(Support { model: read, name, from });
    };
    let later = acts.iter().filter(|act| matches!(act, OwltoolsAct::Support | OwltoolsAct::Merge)).count();
    for _ in later..rest.len() {
        join(&mut model, &mut support);
    }
    // The reasoner that was named last, and what the queries of it have found.
    let mut asked: Option<Asked> = None;
    let mut answers: BTreeSet<String> = BTreeSet::new();
    let mut acts: std::collections::VecDeque<OwltoolsAct> = acts.into();
    while let Some(act) = acts.pop_front() {
        // Another operation than the first that asks it comes to another ontology.
        let asked_later = acts
            .iter()
            .take_while(|act| !matches!(act, OwltoolsAct::Reasoner(_)))
            .skip(usize::from(matches!(act, OwltoolsAct::Reasoner(_))))
            .any(OwltoolsAct::asks_the_reasoner);
        model = match act {
            OwltoolsAct::Reasoner(name) => {
                asked = Some(Asked { name, over: asked_later.then(|| model.clone()) });
                model
            }
            OwltoolsAct::TagEntailed => {
                crate::cmd::owltools_entailed::tag_entailed(&mut model, Asked::kind(&asked, "--tag-entailed-axioms")?)?;
                if let Some(over) = asked.as_mut().and_then(|asked| asked.over.as_mut()).filter(|_| asked_later) {
                    *over = model.clone();
                }
                model
            }
            OwltoolsAct::MaterializeGcis { merge } => {
                let kind = Asked::kind(&asked, "--materialize-gcis")?;
                let axioms = owltools_reasoned::from_general_axioms(&model, Asked::over(&asked, &model), kind)?;
                if !merge {
                    model = new_beside(&model);
                }
                for axiom in axioms {
                    model.ont.insert(axiom);
                }
                model
            }
            OwltoolsAct::RemoveRedundantRelations { inferred: false } => {
                let kind = Asked::kind(&asked, "--remove-redundant-svfs")?;
                let gone = owltools_reasoned::redundant_relations(&model, Asked::over(&asked, &model), kind)?;
                owltools_reasoned::remove(&mut model, &gone);
                model
            }
            OwltoolsAct::RemoveRedundantRelations { inferred: true } => {
                Asked::kind(&asked, "--remove-redundant-inferred-svfs")?;
                if asked.as_ref().is_none_or(|asked| asked.name != "mexr") {
                    anyhow::bail!("owltools --remove-redundant-inferred-svfs asks the reasoner `mexr` (`--reasoner mexr`)");
                }
                let gone = owltools_reasoned::redundant_inferred_relations(&model)?;
                owltools_reasoned::remove(&mut model, &gone);
                model
            }
            OwltoolsAct::ReasonerQuery(query) => {
                let kind = match &asked {
                    None => crate::cmd::reason::ReasonerKind::Hermit,
                    asked => Asked::kind(asked, "--reasoner-query")?,
                };
                let others: Vec<&Model> = support.iter().map(|other| &other.model).collect();
                let expression = query.read(&model, &others)?;
                let (named, over) = if query.named { query.name(&mut model, &expression) } else { (expression.clone(), false) };
                let over = if over { &model } else { Asked::over(&asked, &model) };
                answers.extend(query.answer(&model, &others, over, &named, kind)?);
                model
            }
            OwltoolsAct::FromResults { iri } => {
                let models: Vec<&Model> = std::iter::once(&model).chain(support.iter().map(|other| &other.model)).collect();
                let mut made = owltools_reasoned::of_answers(&models, &answers, &iri);
                crate::cmd::stand_beside(&mut made, &model);
                made
            }
            OwltoolsAct::CopyAxioms { mapping, source, new, how } => {
                let open = |input: &Input| -> Result<Model> {
                    let mut read = input.open()?;
                    input.read_imports(&mut read)?;
                    Ok(read)
                };
                let (mapping, source) = (open(&mapping)?, open(&source)?);
                let copied = owltools_entities::copied(&model, &source, &mapping, &how)?;
                println!("COPIED AXIOMS: {}", copied.len());
                note_opened(&mut model, &[&mapping, &source]);
                if new {
                    model = new_beside(&model);
                }
                for axiom in copied {
                    model.ont.insert(axiom);
                }
                model
            }
            OwltoolsAct::ObsoleteReplace { old, new } => {
                let find = |name: &str| -> Result<String> {
                    let models = std::iter::once(&model).chain(support.iter().map(|other| &other.model));
                    entity_called(models, name).with_context(|| format!("owltools --obsolete-replace: nothing is called `{name}`"))
                };
                let (old, new) = (find(&old)?, find(&new)?);
                let map = HashMap::from([(old.clone(), new.clone())]);
                owltools_entities::replace_obsolete(&mut model, &old, &new, |model| {
                    support.iter_mut().for_each(|other| rename_everywhere(&mut other.model, &map));
                    rename_everywhere(model, &map);
                })?;
                model
            }
            OwltoolsAct::RenameViaEquivalents { from, to } => {
                let models: Vec<&Model> = std::iter::once(&model).chain(support.iter().map(|other| &other.model)).collect();
                let map = owltools_entities::names_of_equivalents(&model, &models, from.as_deref(), to.as_deref());
                support.iter_mut().for_each(|other| rename_everywhere(&mut other.model, &map));
                rename_everywhere(&mut model, &map);
                model
            }
            OwltoolsAct::DefaultAbox => {
                owltools_entities::individuals_of_classes(&mut model);
                model
            }
            OwltoolsAct::ClassesOfIndividuals { alone } => {
                owltools_entities::classes_of_individuals(&mut model, alone);
                model
            }
            OwltoolsAct::Support => {
                join(&mut model, &mut support);
                model
            }
            OwltoolsAct::Merge => {
                let mut read = Vec::new();
                join(&mut model, &mut read);
                with_its_imports(merge_support_ontologies(model, read, false)?, &catalog, &opened)?
            }
            // What is written is a copy where the ontology is still wanted.
            OwltoolsAct::Write { file, format, checked } if acts.is_empty() => {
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
            OwltoolsAct::RemoveTbox => {
                remove_tbox(&mut model);
                support.iter_mut().for_each(|other| drop(remove_tbox(&mut other.model)));
                model
            }
            OwltoolsAct::RemoveAnnotations(kept) => {
                remove_annotations(&mut model, &kept);
                for other in &mut support {
                    let labels = crate::cmd::doc_labels(&other.model);
                    remove_annotations(&mut other.model, &kept);
                    let left = crate::cmd::doc_labels(&other.model);
                    forget_labels(&mut model, &labels.into_keys().filter(|iri| !left.contains_key(iri)).collect());
                }
                model
            }
            OwltoolsAct::RemoveDanglingAnnotations => {
                let mut labels = owltools_labels(&model);
                for other in &support {
                    labels.extend(owltools_labels(&other.model));
                }
                remove_unlabelled_types(&mut model, &labels);
                model
            }
            OwltoolsAct::RemoveImports(iri) => {
                crate::cmd::set_imports_apart(&mut model);
                let gone: Vec<_> = model
                    .ont
                    .iter()
                    .filter(|ac| match &ac.component {
                        Component::Import(import) => iri.as_ref().is_none_or(|iri| *iri == *import.0),
                        _ => false,
                    })
                    .cloned()
                    .collect();
                for ac in gone {
                    model.ont.remove(&ac);
                }
                with_its_imports(model, &catalog, &opened)?
            }
            OwltoolsAct::AddShorthands { always } => {
                add_shorthands(&mut model, always);
                model
            }
            OwltoolsAct::RemoveIdspace { space, others: true, keep_dangling } => {
                keep_idspace(&mut model, &space, keep_dangling);
                model
            }
            OwltoolsAct::RemoveIdspace { space, others: false, keep_dangling } => {
                let closure = std::iter::once(&model).chain(support.iter().map(|other| &other.model));
                let classes = classes_in_idspace(closure, &space);
                remove_classes(&mut model, &classes, keep_dangling);
                model
            }
            OwltoolsAct::RemoveAxiomsAbout { space, others } => {
                remove_axioms_about(&mut model, &space, others);
                model
            }
            OwltoolsAct::RemoveAxioms(operation, kinds) => {
                // The box of an ontology is that of all there are, and its disjoints
                // are its own.
                if operation == "--remove-abox" {
                    support.iter_mut().for_each(|other| remove_axioms(&mut other.model, &kinds, true));
                }
                remove_axioms(&mut model, &kinds, operation != "--remove-disjoints");
                model
            }
            OwltoolsAct::KeepSubset { name, keep_dangling } => {
                let closure = std::iter::once(&model).chain(support.iter().map(|other| &other.model));
                let classes = classes_in_subset(closure, &name);
                keep_classes(&mut model, &classes, keep_dangling);
                model
            }
            OwltoolsAct::AnnotateOntology { property, text, datatype } => {
                model.ont.insert(Component::OntologyAnnotation(horned_owl::model::OntologyAnnotation(Annotation {
                    ap: model.build.annotation_property(property),
                    av: AnnotationValue::Literal(Literal::Datatype { literal: text, datatype_iri: model.build.iri(datatype) }),
                    ann: Default::default(),
                })));
                model
            }
            OwltoolsAct::SetOntologyId { iri, version } => {
                set_ontology_id(&mut model, &iri, version.as_deref());
                model
            }
            OwltoolsAct::Mingraph { idspace, keep_annotations } => {
                extract_mingraph(model, idspace.as_deref(), keep_annotations)?
            }
            OwltoolsAct::RemoveAxiomAnnotations => remove_axiom_annotations(model),
            OwltoolsAct::MakeSubsetByProps { names, dangling } => {
                make_subset_by_properties(model, &ByProperties { names: &names, dangling })?
            }
            OwltoolsAct::OntologySubset { subset, gaps } => {
                let others: Vec<&Model> = support.iter().map(|other| &other.model).collect();
                extract_ontology_subset(model, &others, &subset, gaps)
            }
            OwltoolsAct::MergeSupport { keep_labels } => {
                let merged = merge_support_ontologies(model, std::mem::take(&mut support), keep_labels)?;
                with_its_imports(merged, &catalog, &opened)?
            }
            OwltoolsAct::MergeImportsClosure => merge_imports_closure(model)?,
            OwltoolsAct::MergeAxiomAnnotations => crate::cmd::repair::repair_with(
                model,
                &crate::cmd::repair::RepairOptions { merge_axiom_annotations: true, ..Default::default() },
            ),
            OwltoolsAct::RemoveDangling => remove_dangling(model),
            OwltoolsAct::ImportSupport => {
                for other in std::mem::take(&mut support) {
                    let iri = crate::build::model_ontology_id(&other.model).0;
                    let iri = iri.context("owltools --add-imports-from-supports: an ontology has no IRI to import it by")?;
                    model.ont.insert(Component::Import(horned_owl::model::Import(model.build.iri(iri))));
                    opened.push(other);
                }
                crate::cmd::set_imports_apart(&mut model);
                with_its_imports(model, &catalog, &opened)?
            }
            OwltoolsAct::SupportImports => {
                for source in model.import_sources.clone() {
                    let mut imported = read_import(&source, &opened)?;
                    crate::cmd::set_imports_apart(&mut imported);
                    let (iri, version) = crate::build::model_ontology_id(&imported);
                    let name = ontology_name(iri.as_deref().unwrap_or(&source.iri), version.as_deref());
                    support.push(Support { model: imported, name, from: source.path });
                }
                model
            }
            OwltoolsAct::Module(module) => {
                let made = extract_module(model, std::mem::take(&mut support), &opened, &module)?;
                made
            }
            OwltoolsAct::ExportTable { header, file } => {
                let others: Vec<&Model> = support.iter().map(|other| &other.model).collect();
                export_table(&model, &others, header, &file)?;
                model
            }
            OwltoolsAct::AssertInferred(how) => {
                assert_inferred(&mut model, &how)?;
                model
            }
            OwltoolsAct::Slim(slim) => {
                let others: Vec<&Model> = support.iter().map(|other| &other.model).collect();
                create_slim(&model, &others, &slim)?;
                model
            }
            OwltoolsAct::TaxonDisjoints { taxa, to } => match to {
                Made::File(file) => {
                    write_ontology(taxon_disjoints(&model, &taxa)?, &file, crate::io::Format::RdfXml, true)?;
                    model
                }
                Made::Source => {
                    let mut made = taxon_disjoints(&model, &taxa)?;
                    crate::cmd::stand_beside(&mut made, &model);
                    made
                }
                Made::Merged => {
                    let axioms = disjoint_taxa(&model, &taxa)?;
                    crate::cmd::owltools_subset::on_its_own(&mut model, |model| {
                        for axiom in axioms {
                            model.ont.insert(axiom);
                        }
                    });
                    model
                }
            },
            OwltoolsAct::Bridges { id, dir, cut } => {
                extract_bridges(&mut model, &id, &dir, cut)?;
                model
            }
            OwltoolsAct::ExternalMappings(to) => {
                let others: Vec<&Model> = support.iter().map(|other| &other.model).collect();
                write_external_mappings(&model, &others, &to)?;
                model
            }
            OwltoolsAct::VerifyChanges { previous, report, prefix, labels } => {
                let mut before = previous.open()?;
                previous.read_imports(&mut before)?;
                let now: Vec<&Model> = std::iter::once(&model).chain(support.iter().map(|other| &other.model)).collect();
                if !verify_changes(&now, &before, prefix.as_deref(), labels, report.as_deref())? {
                    return Ok(1);
                }
                model
            }
            OwltoolsAct::RenameEntity { old, new } => {
                let map = HashMap::from([(old, new)]);
                for other in &mut support {
                    rename_everywhere(&mut other.model, &map);
                }
                rename_everywhere(&mut model, &map);
                model
            }
            OwltoolsAct::RemoveSubset { name, keep_dangling } => {
                let closure = std::iter::once(&model).chain(support.iter().map(|other| &other.model));
                let classes = classes_in_subset(closure, &name);
                remove_classes(&mut model, &classes, keep_dangling);
                model
            }
            OwltoolsAct::PropertyView(options) => property_view(model, &mut support, &options)?,
            OwltoolsAct::ListCycles { fail } => {
                let cycles = list_cycles(std::iter::once(&model).chain(support.iter().map(|other| &other.model)));
                if cycles > 0 && fail {
                    return Ok(1);
                }
                model
            }
            OwltoolsAct::RunReasoner(asked) => {
                match run_reasoner(model, &asked)? {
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

/// A new ontology with no axioms and no IRI, beside `model`, which stays open.
fn new_beside(model: &Model) -> Model {
    let mut made = Model::new();
    made.new_document_format();
    crate::cmd::stand_beside(&mut made, model);
    made
}

/// Note that `read` and what they import are open beside `model`: a functional write names an
/// entity by the labels of every document read.
fn note_opened(model: &mut Model, read: &[&Model]) {
    if model.banner_docs.is_empty() {
        model.banner_docs.push(crate::cmd::banner_doc_of(model, true));
    }
    for read in read {
        add_documents(model, Vec::from([crate::cmd::banner_doc_of(read, false)]));
        add_documents(model, read.banner_docs.iter().filter(|doc| !doc.root).cloned().collect());
    }
}

/// The format `-o -f NAME` names, by the names a format has there. A name that is none of
/// them is RDF/XML, as no name is, and one in capitals is none.
fn output_format(name: &str) -> Result<crate::io::Format> {
    use crate::io::Format;
    Ok(match name {
        "obo" => Format::Obo,
        "ofn" | "functional" => Format::Functional,
        "omn" | "manchester" => Format::Manchester,
        "ttl" | "turtle" => Format::Turtle,
        "owx" | "xml" => Format::OwlXml,
        "json" | "og" => Format::OboGraph,
        "trig" | "ojs" | "jsonld" | "oy" | "yaml" => anyhow::bail!("owltools: `-f {name}` is not supported"),
        other => {
            if !["owl", "rdf", "rdfxml"].contains(&other) {
                eprintln!("warning: owltools: `-f {other}` names no format, so RDF/XML is written");
            }
            Format::RdfXml
        }
    })
}

/// `owltools -o`: write `model` to `file`, a path or a `file://` IRI. With `checked`
/// off, `--no-check`, an OBO file is written from its own frames alone: they are not
/// checked, and nothing but them names what a clause is about.
pub(crate) fn write_ontology(mut model: Model, file: &str, format: crate::io::Format, checked: bool) -> Result<()> {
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
    support: Vec<Support>,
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
    for Support { model: mut merged, name, .. } in support {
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
/// it has come to import something else, that of the closure read anew, through
/// `catalog`. An import that is one of `opened` is that ontology as it is by now.
fn with_its_imports(mut model: Model, catalog: &Catalog, opened: &[Support]) -> Result<Model> {
    if crate::cmd::take_imports_back(&mut model) {
        return Ok(model);
    }
    model.imports_closure = None;
    let (root, read) = std::mem::take(&mut model.banner_docs).into_iter().partition(|doc| doc.root);
    model.banner_docs = root;
    let mut waiting: Vec<String> = crate::cmd::imports_of(&model).into_iter().rev().collect();
    let direct: HashSet<String> = waiting.iter().cloned().collect();
    let mut held = crate::identity::Held::of(model.ont.iter());
    let mut lent: HashSet<String> = HashSet::new();
    if !waiting.is_empty() && model.banner_docs.is_empty() {
        model.banner_docs.push(crate::cmd::banner_doc_of(&model, true));
    }
    while let Some(iri) = waiting.pop() {
        if !lent.insert(iri.clone()) {
            continue;
        }
        let known = opened.iter().find(|other| crate::build::model_ontology_id(&other.model).0.as_ref() == Some(&iri));
        let path = match known {
            Some(other) => other.from.clone(),
            None => crate::cmd::command_import_rule(catalog)(&iri)?,
        };
        let source = crate::model::ImportSource { iri: iri.clone(), path, direct: direct.contains(&iri) };
        let read;
        let imported = match (known, &source.path) {
            (Some(other), _) => &other.model,
            (None, path) => {
                read = match path {
                    Some(path) => crate::io::load_import(path),
                    None => crate::io::load_import_iri(&iri),
                }
                .with_context(|| format!("owltools: reading the import <{iri}>"))?;
                &read
            }
        };
        waiting.extend(crate::cmd::imports_of(imported).into_iter().rev());
        crate::cmd::lend_import(&mut model, &mut held, source, imported);
    }
    if !lent.is_empty() {
        crate::cmd::finish_lending(&mut model);
    }
    add_documents(&mut model, read);
    Ok(model)
}

/// `owltools --merge-imports-closure`: what `model`'s imports lent it becomes
/// its own, and it imports nothing. A comment on the ontology names each one
/// merged, with the number of its axioms.
fn merge_imports_closure(mut model: Model) -> Result<Model> {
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

/// The IRI of an ontology `--extract-properties` makes, until
/// `--set-ontology-id` names it.
const EXTRACTED_PROPERTIES: &str = "http://purl.obolibrary.org/obo/temporary/properties";

/// `owltools --extract-properties`: a new ontology of the object properties
/// `names` name, and of every property they are described with
/// ([`described_properties`]).
fn extract_properties(model: &Model, names: &[NamedProperty], subproperties: bool, shorthand: bool) -> Result<Model> {
    let mut waiting: Vec<String> = Vec::new();
    for NamedProperty { name, listed } in names {
        match named_property(model, name) {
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

/// That the shorthand of `property` is `label`, `_` for each space.
fn shorthand_of(b: &horned_owl::model::Build<Str>, property: &str, label: &str) -> AnnotationAssertion<Str> {
    text_of(b, property, SHORTHAND, label.replace(' ', "_"))
}

/// That `property` has the identifier it has in OBO as an xref.
fn xref_of(b: &horned_owl::model::Build<Str>, property: &str) -> AnnotationAssertion<Str> {
    text_of(b, property, HAS_DBXREF, crate::io::obo::iri_identifier(property))
}

/// That `property` gives `of` the string `text`.
pub(crate) fn text_of(b: &horned_owl::model::Build<Str>, of: &str, property: &str, text: String) -> AnnotationAssertion<Str> {
    let datatype_iri = b.iri("http://www.w3.org/2001/XMLSchema#string");
    AnnotationAssertion {
        subject: b.iri(of).into(),
        ann: Annotation {
            ap: b.annotation_property(property),
            av: AnnotationValue::Literal(Literal::Datatype { literal: text, datatype_iri }),
            ann: Default::default(),
        },
    }
}

/// State `said`, a string of an entity, in `ont`, where it is not stated of it as a
/// plain literal already.
fn say(ont: &mut crate::model::Onto, said: AnnotationAssertion<Str>) {
    let mut plain = said.clone();
    if let AnnotationValue::Literal(Literal::Datatype { literal, .. }) = &said.ann.av {
        plain.ann.av = AnnotationValue::Literal(Literal::Simple { literal: literal.clone() });
    }
    if !ont.i().contains(&AnnotatedComponent::from(Component::AnnotationAssertion(plain))) {
        ont.insert(Component::AnnotationAssertion(said));
    }
}

/// `--add-obo-shorthand-to-properties`: give each object property, those of the
/// imports too, its label as an `oboInOwl:shorthand` and its OBO identifier as an
/// `oboInOwl:hasDbXref`, each where the ontology itself states none of it, or
/// `always`. A property with no label is given no shorthand.
fn add_shorthands(model: &mut Model, always: bool) {
    let labels = owltools_labels(model);
    let properties: BTreeSet<String> =
        model.ont.iter().flat_map(|ac| entities_of(&ac.component, crate::sig::kind::OBJECT_PROPERTY)).collect();
    crate::cmd::owltools_subset::on_its_own(model, |model| {
        let mut stated: HashSet<(String, String)> = HashSet::new();
        for ac in model.ont.iter() {
            let Component::AnnotationAssertion(aa) = &ac.component else { continue };
            if let (AnnotationSubject::IRI(subject), property @ (SHORTHAND | HAS_DBXREF)) = (&aa.subject, aa.ann.ap.0.as_ref()) {
                stated.insert((subject.to_string(), property.to_string()));
            }
        }
        for property in properties.iter().filter(|p| !matches!(p.as_str(), OWL_TOP_OBJECT | OWL_BOTTOM_OBJECT)) {
            let missing = |said: &str| always || !stated.contains(&(property.clone(), said.to_string()));
            let build = &model.build;
            if missing(SHORTHAND) {
                match labels.get(property) {
                    Some(label) => say(&mut model.ont, shorthand_of(build, property, label)),
                    None => eprintln!("warning: owltools --add-obo-shorthand-to-properties: <{property}> has no label"),
                }
            }
            if missing(HAS_DBXREF) {
                say(&mut model.ont, xref_of(build, property));
            }
        }
    });
}

const OWL_TOP_OBJECT: &str = "http://www.w3.org/2002/07/owl#topObjectProperty";
const OWL_BOTTOM_OBJECT: &str = "http://www.w3.org/2002/07/owl#bottomObjectProperty";

/// The object property of `model` that is called `name`: by its label, its shorthand,
/// its IRI, or its identifier, `BFO:0000050` or `BFO_0000050`.
fn named_property(model: &Model, name: &str) -> Option<String> {
    let known = crate::cmd::select::entities(model).object_properties;
    let is_property = |iri: &String| known.contains(iri.as_str());
    let identified = |id: &str| Some(crate::io::obo::expand_obo_id(id)).filter(is_property);
    let named = resolve_property(model, name).filter(is_property);
    named.or_else(|| identified(name)).or_else(|| identified(&name.replacen('_', ":", 1)))
}

/// The object properties an axiom about properties describes: the sub-property, not
/// the one above it, and each of those it makes equivalent, disjoint or inverse. A
/// property chain describes none.
pub(crate) fn described_property(axiom: &Component<Str>) -> Vec<String> {
    let named = |ope: &OPE<Str>| match ope {
        OPE::ObjectProperty(p) => Some(p.0.to_string()),
        OPE::InverseObjectProperty(_) => None,
    };
    match axiom {
        Component::SubObjectPropertyOf(a) => match &a.sub {
            SubObjectPropertyExpression::ObjectPropertyExpression(sub) => named(sub).into_iter().collect(),
            SubObjectPropertyExpression::ObjectPropertyChain(_) => vec![],
        },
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
    }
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

    // What there is to say of each property, and its sub-properties.
    let mut about: BTreeMap<String, Vec<&AnnotatedComponent<Str>>> = BTreeMap::new();
    let mut subs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for ac in model.ont.iter().filter(|ac| !model.imported_components.contains(*ac)) {
        let subjects: Vec<String> = match &ac.component {
            Component::AnnotationAssertion(a) => match &a.subject {
                AnnotationSubject::IRI(iri) => vec![iri.to_string()],
                AnnotationSubject::AnonymousIndividual(_) => vec![],
            },
            Component::SubObjectPropertyOf(a) => {
                if let (SubObjectPropertyExpression::ObjectPropertyExpression(sub), OPE::ObjectProperty(sup)) = (&a.sub, &a.sup) {
                    match sub {
                        OPE::ObjectProperty(sub) => subs.entry(sup.0.to_string()).or_default().push(sub.0.to_string()),
                        OPE::InverseObjectProperty(_) if subproperties => anyhow::bail!(
                            "owltools --extract-properties: the inverse of a property is a sub-property of <{}>, \
                             and only a property can be extracted",
                            sup.0
                        ),
                        OPE::InverseObjectProperty(_) => continue,
                    }
                }
                described_property(&ac.component)
            }
            component => described_property(component),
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
        for said in [shorthand_of(b, property, label), xref_of(b, property)] {
            say(&mut ont, said);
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
    let keep = ByProperties { names: &args.props, dangling: Dangling::Removed };
    let mut model = make_subset_by_properties(model, &keep)?;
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
    let subset = Subset { name: Some(args.subset.clone()), ..Default::default() };
    let gaps = if args.fill_gaps { Gaps::Filled } else { Gaps::Spanned };
    let mut model = extract_ontology_subset(model, &[], &subset, gaps);
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// The property an ontology states the OBO id of an entity with.
const OBO_ID: &str = "http://www.geneontology.org/formats/oboInOwl#id";
pub(crate) const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
pub(crate) const RDFS_COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";

/// Reflexive-transitive ancestor closure of `seed` over `edges`.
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

pub(crate) const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";
pub(crate) const OBO_IN_OWL: &str = "http://www.geneontology.org/formats/oboInOwl#";
const SHORTHAND: &str = "http://www.geneontology.org/formats/oboInOwl#shorthand";
pub(crate) const HAS_DBXREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";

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
pub(crate) fn entities_of(c: &Component<Str>, kind: u8) -> Vec<String> {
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
pub(crate) fn object_properties_in(comp: &Component<Str>) -> HashSet<String> {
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
pub(crate) fn resolve_property(model: &Model, token: &str) -> Option<String> {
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

// ───────────────────────── reasoner-driven operations ───────────────────────

/// `owltools --run-reasoner [-u] [-m FILE] [-x]`.
///
/// With `-e` the line of an unsatisfiable class says why it is ([`explanation`]).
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
/// With `assert_implied` each of those is stated too, in the ontology itself.
///
/// The property domain/range check above it is skipped under an EL reasoner,
/// which does not answer property-domain queries.
fn run_reasoner(mut model: Model, asked: &Reasoning) -> Result<Option<Model>> {
    let (list_unsat, module) = (asked.list_unsat, asked.module.as_deref());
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
            let names = asked.explain.then(|| crate::cmd::release_runner::render::Names::of(&model));
            for c in &unsats {
                let why = names.iter().filter_map(|names| Some(explanation(&model, names, c)?)).collect::<String>();
                println!("UNSAT: {}{why}", render(c));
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
            take_profile(&mut m, crate::io::Format::RdfXml);
            crate::io::save_as(&mut m, std::path::Path::new(path), crate::io::Format::RdfXml)?;
        }
        if list_unsat && !unsats.is_empty() {
            if !asked.remove_unsat {
                eprintln!("Ontology has unsat classes - will not proceed");
                return Ok(None);
            }
            remove_classes(&mut model, &unsats.into_iter().collect(), false);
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
    let classes = listing_order(&model)?;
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
    let class = |iri: &str| CE::Class(model.build.class(iri));
    let mut implied: Vec<Component<Str>> = Vec::new();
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
            implied.push(Component::SubClassOf(SubClassOf { sub: class(c), sup: class(d) }));
        }
        // A class is equivalent to itself, and is stated to be: an axiom of one member,
        // which says nothing but that the class is one of the ontology's, so that a class
        // only an import names has an entry of its own.
        implied.push(Component::EquivalentClasses(EquivalentClasses(vec![class(c)])));
        for d in equal.iter().filter(|d| *d != c) {
            println!("INFERENCE: {shown} EquivalentTo {}", render(d));
            implied.push(Component::EquivalentClasses(EquivalentClasses(vec![class(c), class(d)])));
        }
    }
    if asked.assert_implied {
        crate::cmd::owltools_subset::on_its_own(&mut model, |model| {
            for axiom in implied {
                match crate::io::lone_members::twice(&axiom) {
                    Some(_) => crate::io::lone_members::make(model, axiom),
                    None => _ = model.ont.insert(axiom),
                }
            }
        });
    }
    Ok(Some(model))
}

/// The entity that `models` label `name`, or the one of that IRI or OBO identifier that they
/// declare.
fn entity_called<'a>(mut models: impl Iterator<Item = &'a Model> + Clone, name: &str) -> Option<String> {
    let label = models.clone().find_map(|model| {
        owltools_labels(model).into_iter().filter(|(_, label)| label == name).map(|(iri, _)| iri).min()
    });
    label.or_else(|| {
        let iri = crate::io::obo::expand_obo_id(name);
        models.any(|model| crate::io::entities::declared(model).iter().any(|(_, declared)| *declared == iri)).then_some(iri)
    })
}

/// Rename the entities `map` maps in the ontology and in what it imports, each axiom
/// staying the one's or the other's.
fn rename_everywhere(model: &mut Model, map: &HashMap<String, String>) {
    crate::cmd::owltools_subset::on_its_own(model, |model| {
        crate::cmd::rename::rename_entities_at_once(model, map, |_| false);
        crate::cmd::merge_equivalent_sets::rename_in_imports(model, map);
    });
}

/// `--assert-inferred-subclass-axioms`: state in the ontology what it and its imports
/// entail of the classes it names: which class stands directly above another, and which
/// are equivalent; and take out the subclass axioms another then implies. An ontology
/// with an unsatisfiable class is refused, and one with two equivalent named classes
/// where they are not allowed. Of the first kind of classes, and of the second, allowed or
/// not, the ⊥-module of the ontology as it then is stands in a file of its own
/// ([`problem_module`]).
fn assert_inferred(model: &mut Model, how: &Inferred) -> Result<()> {
    use crate::cmd::release_runner::reasoning::{inferred, redundant, Hierarchy};
    const IS_INFERRED: &str = "http://www.geneontology.org/formats/oboInOwl#is_inferred";
    let names = crate::cmd::release_runner::render::Names::of(model);
    let found = crate::cmd::reason::named_superclasses(model, crate::cmd::reason::ReasonerKind::Elk)?;
    if !found.consistent {
        anyhow::bail!("owltools --assert-inferred-subclass-axioms: the ontology is inconsistent");
    }
    let unsatisfiable: BTreeSet<String> = found.unsatisfiable.into_iter().filter(|c| !is_builtin_class(c)).collect();
    let all: Vec<&AnnotatedComponent<Str>> = model.ont.iter().collect();
    let own: Vec<&AnnotatedComponent<Str>> =
        all.iter().copied().filter(|ac| !model.imported_components.contains(*ac)).collect();
    let classes: BTreeSet<String> = own.iter().flat_map(|ac| entities_of(&ac.component, crate::sig::kind::CLASS)).collect();
    let mut pairs = found.pairs;
    // A class with no members is equivalent to every other such class and to owl:Nothing,
    // and below each class that has some.
    for class in &unsatisfiable {
        let nothing = OWL_NOTHING.to_string();
        pairs.push((nothing.clone(), class.clone()));
        let of_all = all.iter().flat_map(|ac| entities_of(&ac.component, crate::sig::kind::CLASS));
        let others = of_all.filter(|other| other != class && other != OWL_THING).chain([nothing]);
        pairs.extend(others.collect::<BTreeSet<String>>().into_iter().map(|other| (class.clone(), other)));
    }
    let hierarchy = Hierarchy::of(pairs, &found.top, &classes);
    let mut added = inferred(model, &own, &all, &classes, &hierarchy, how.always);
    let mark = text_of(&model.build, "", IS_INFERRED, "true".to_string()).ann;
    let is_marked = |ac: &AnnotatedComponent<Str>| {
        ac.ann.iter().any(|a| &*a.ap.0 == IS_INFERRED && matches!(&a.av, AnnotationValue::Literal(l) if l.literal() == "true"))
    };
    let mut gone: Vec<AnnotatedComponent<Str>> = match how.remove_redundant {
        true => redundant(&own, &hierarchy).into_iter().map(|(_, _, axiom)| axiom).collect(),
        false => Vec::new(),
    };
    gone.retain(|ac| !how.marked_alone || is_marked(ac));
    if how.mark {
        for axiom in &mut added {
            axiom.ann.insert(mark.clone());
        }
    }
    crate::cmd::owltools_subset::on_its_own(model, |model| {
        for axiom in added {
            model.ont.insert(axiom);
        }
        for axiom in &gone {
            model.ont.remove(axiom);
        }
    });
    problem_module(model, "assert-unsatisfiable-module.owl", &unsatisfiable)?;
    if !unsatisfiable.is_empty() {
        let classes: Vec<String> = unsatisfiable.iter().map(|class| names.entity(class)).collect();
        anyhow::bail!("owltools --assert-inferred-subclass-axioms: unsatisfiable classes\n{}", classes.join("\n"));
    }
    let mut same: BTreeSet<String> = BTreeSet::new();
    let mut pairs: Vec<String> = Vec::new();
    for class in classes.iter().filter(|class| !is_builtin_class(class)) {
        for other in hierarchy.equivalent.get(class).into_iter().flatten() {
            same.extend([class.clone(), other.clone()]);
            if other > class {
                pairs.push(format!("{} and {}", names.entity(class), names.entity(other)));
            }
        }
    }
    problem_module(model, "assert-equivalent-classes-module.owl", &same)?;
    if !how.allow_equivalent && !same.is_empty() {
        anyhow::bail!("owltools --assert-inferred-subclass-axioms: equivalent named classes\n{}", pairs.join("\n"));
    }
    Ok(())
}

/// Write the ⊥-module of `model` for `classes`, which something is wrong with, to `file` in
/// the folder the command runs in. Where there are none, no file of that name stays there.
fn problem_module(model: &Model, file: &str, classes: &BTreeSet<String>) -> Result<()> {
    if classes.is_empty() {
        return match std::fs::remove_file(file) {
            Err(why) if why.kind() != std::io::ErrorKind::NotFound => Err(why).with_context(|| format!("owltools: removing {file}")),
            _ => Ok(()),
        };
    }
    let whole = crate::extract::extract(model, &classes.iter().cloned().collect(), crate::extract::Method::Bot);
    let mut module = new_beside(model);
    set_ontology_id(&mut module, "owlapi:ontology", None);
    for ac in whole.ont.iter().filter(|ac| crate::cmd::merge::is_axiom(&ac.component)) {
        module.ont.insert(ac.clone());
    }
    write_ontology(module, file, crate::io::Format::RdfXml, true)
}

/// Why the class `iri` has no members, as `--run-reasoner -e` puts it behind the class:
/// the axioms one justification consists of, each after a tab, in the order of a hash
/// set of them.
fn explanation(model: &Model, names: &crate::cmd::release_runner::render::Names, iri: &str) -> Option<String> {
    let class = |iri: &str| CE::Class(model.build.class(iri));
    let goal = Component::SubClassOf(SubClassOf { sub: class(iri), sup: class(OWL_NOTHING) });
    let mut axioms = crate::cmd::explain::one_justification(model, &goal)?;
    let order = model.natural_order();
    axioms.sort_by(|a, b| order.axiom(a, b));
    let hashes: Vec<i32> =
        axioms.iter().map(|ac| crate::owlapi_hash::axiom_hash(&ac.component, &ac.ann, order).unwrap_or(0)).collect();
    let in_order = crate::owlapi_hash::hashset_order(&hashes);
    Some(in_order.into_iter().fold("\texplanation:".to_string(), |text, i| format!("{text}\t{}", names.axiom(&axioms[i]))))
}

/// The order `--run-reasoner` lists classes in: a Trove hash set's, filled for the
/// ontology and each it imports, in the order of a hash set of them, with its classes, then
/// its named individuals, then its object properties, each kind in IRI order. Only the
/// classes are returned.
fn listing_order(model: &Model) -> Result<Vec<String>> {
    use crate::owlapi_hash::{class_hash, named_individual_hash, object_property_hash};
    use crate::sig::kind;
    let (root, imports) = crate::cmd::closure_documents(model)?;
    let mut closure: Vec<&Model> = std::iter::once(&root).chain(imports.iter().map(|(_, import)| import)).collect();
    // Two in one place of the set are in the order a closure is gone through in.
    closure[1..].sort_by_key(|ontology| {
        let (iri, version) = crate::build::model_ontology_id(ontology);
        crate::model::identity_key(iri.as_deref(), version.as_deref())
    });
    let hashes: Vec<i32> = closure
        .iter()
        .map(|ontology| {
            let (iri, version) = crate::build::model_ontology_id(ontology);
            crate::owlapi_hash::ontology_id_hash(iri.as_deref(), version.as_deref())
        })
        .collect();
    closure = crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|at| closure[at]).collect();
    let hash: [(u8, fn(&str) -> i32); 3] = [
        (kind::CLASS, class_hash),
        (kind::NAMED_INDIVIDUAL, named_individual_hash),
        (kind::OBJECT_PROPERTY, object_property_hash),
    ];
    let mut batches: Vec<Vec<(i32, (u8, String))>> = Vec::new();
    for ontology in closure {
        for (k, hash) in hash {
            let named: HashSet<String> = ontology.ont.iter().flat_map(|ac| entities_of(&ac.component, k)).collect();
            let mut named: Vec<String> = named.into_iter().collect();
            named.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
            batches.push(named.into_iter().map(|iri| (hash(&iri), (k, iri))).collect());
        }
    }
    let listed = crate::owlapi_hash::trove_set_order(&batches);
    Ok(listed.into_iter().filter_map(|(k, iri)| (k == kind::CLASS).then_some(iri)).collect())
}

pub(crate) const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
pub(crate) const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

/// `owl:Thing` and `owl:Nothing`.
pub(crate) fn is_builtin_class(iri: &str) -> bool {
    iri == OWL_THING || iri == OWL_NOTHING
}

/// `owltools --bpvo`: the view of `model` over an object property
/// ([`crate::cmd::owltools_view`]), of `model`'s own axioms and those of the support
/// ontology, where there is one, which is classified under it. The view is written to a
/// file, or with `--replace` is the ontology from here on, or else joins `support`.
fn property_view(
    mut model: Model,
    support: &mut Vec<Support>,
    options: &crate::cmd::owltools_view::Options,
) -> Result<Model> {
    use crate::cmd::owltools_view as view;
    if support.len() > 1 {
        anyhow::bail!("owltools --bpvo: {} support ontologies are given, and a view has one at most", support.len());
    }
    let name = options.property.as_deref().context("owltools --bpvo: no property is named (`-p PROPERTY`)")?;
    let property = named_property(&model, name)
        .or_else(|| name.starts_with("http:").then(|| name.to_string()))
        .with_context(|| format!("owltools --bpvo: no object property is called `{name}`"))?;
    let of_closure = view::classes_of(&model);
    crate::cmd::set_imports_apart(&mut model);
    let mut views = view::build(&model, support.first().map(|other| &other.model), &of_closure, &property, options)?;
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
        let name = ontology_name(&iri.unwrap_or_default(), None);
        support.push(Support { model: made, name, from: None });
    }
    crate::cmd::take_imports_back(&mut model);
    Ok(model)
}

/// The ontology read from `source`, or the one of `opened` that it is.
fn read_import(source: &crate::model::ImportSource, opened: &[Support]) -> Result<Model> {
    let known = opened.iter().find(|other| crate::build::model_ontology_id(&other.model).0.as_ref() == Some(&source.iri));
    match (known, &source.path) {
        (Some(other), _) => Ok(other.model.clone()),
        (None, Some(path)) => crate::io::load_import(path),
        (None, None) => crate::io::load_import_iri(&source.iri),
    }
}

/// `--extract-module`: the module of an ontology for the entities `of` names, as a
/// new ontology that imports nothing and says with `dc:source` which one it is of.
fn extract_module(mut model: Model, support: Vec<Support>, opened: &[Support], of: &ModuleOf) -> Result<Model> {
    let mut seeds: HashSet<String> = match &of.seeds {
        None => {
            let own = model.ont.iter().filter(|ac| !model.imported_components.contains(*ac));
            own.flat_map(|ac| crate::sig::typed_signature(&ac.component))
                .filter(|(kind, _)| [crate::sig::kind::CLASS, crate::sig::kind::OBJECT_PROPERTY].contains(kind))
                .map(|(_, iri)| iri)
                .collect()
        }
        Some(names) => {
            let known: HashSet<String> = std::iter::once(&model)
                .chain(support.iter().map(|other| &other.model))
                .flat_map(|model| crate::io::entities::declared(model).into_iter().map(|(_, iri)| iri))
                .collect();
            let labels: HashMap<String, String> =
                owltools_labels(&model).into_iter().map(|(iri, label)| (label, iri)).collect();
            let entity = |name: &String| {
                let iri = labels.get(name).cloned().unwrap_or_else(|| crate::io::obo::expand_obo_id(name));
                if !known.contains(&iri) {
                    eprintln!("warning: owltools --extract-module: nothing that is declared is called `{name}`");
                }
                known.contains(&iri).then_some(iri)
            };
            names.iter().filter_map(entity).collect()
        }
    };
    let labels = crate::io::comment_labels(&model)
        .into_iter()
        .map(|(iri, label)| (iri, crate::model::DocLabel::Literal(label)))
        .collect();
    let is_named = |other: &Model, iri: &str| crate::build::model_ontology_id(other).0.as_deref() == Some(iri);
    let whole = match &of.of {
        Some(iri) if !is_named(&model, iri) => {
            let given = support.iter().chain(opened).find(|other| is_named(&other.model, iri));
            let mut whole = match given {
                Some(other) => other.model.clone(),
                None => {
                    let mut imported = None;
                    for source in &model.import_sources {
                        let read = read_import(source, opened)?;
                        if is_named(&read, iri) {
                            imported = Some(read);
                            break;
                        }
                    }
                    imported.with_context(|| format!("owltools --extract-module: no ontology <{iri}> was opened"))?
                }
            };
            crate::cmd::take_imports_back(&mut whole);
            whole
        }
        _ => {
            if of.seeds.is_none() {
                for other in &support {
                    crate::cmd::merge::merge_into(&mut model, &other.model, &Default::default());
                }
            }
            model
        }
    };
    if let Some(name) = &of.below {
        let asked = Some(Asked { name: name.clone(), over: None });
        let below = owltools_reasoned::below(&whole, &seeds, Asked::kind(&asked, "--extract-module -d")?)?;
        seeds.extend(below);
    }
    let (iri, version) = crate::build::model_ontology_id(&whole);
    let mut module = crate::extract::extract(&whole, &seeds, of.method);
    module.detach_import_closure();
    // What is said of an entity asked for is in the module, though no axiom names it.
    for ac in whole.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        if matches!(&aa.subject, AnnotationSubject::IRI(iri) if seeds.contains(iri.as_ref())) {
            module.ont.insert(ac.clone());
        }
    }
    let header: Vec<_> = module.ont.iter().filter(|ac| !crate::cmd::merge::is_axiom(&ac.component)).cloned().collect();
    for ac in header {
        module.ont.remove(&ac);
    }
    let mut out = Model::from_parts(module.ont, Default::default());
    if let Some(iri) = &of.iri {
        out.ont.insert(Component::OntologyID(horned_owl::model::OntologyID { iri: Some(out.build.iri(iri.as_str())), viri: None }));
    }
    if let Some(from) = version.or(iri) {
        out.ont.insert(Component::OntologyAnnotation(horned_owl::model::OntologyAnnotation(Annotation {
            ap: out.build.annotation_property("http://purl.org/dc/elements/1.1/source"),
            av: AnnotationValue::IRI(out.build.iri(from)),
            ann: Default::default(),
        })));
    }
    out.banner_labels = labels;
    out.plain_literals_typed = whole.plain_literals_typed;
    out.new_document_format();
    Ok(out)
}

/// `--export-table [-c] FILE`: a line for each class and each named individual the
/// ontology itself names: its IRI, its label and its definition, `null` where it has
/// none; with `-c`, under a line that says so. The lines are in the order of a hash
/// set of them, the classes put into it first.
fn export_table(model: &Model, support: &[&Model], header: bool, file: &str) -> Result<()> {
    use crate::owlapi_hash::{class_hash, copy_capacity, iri_cmp, java_hashset_capacity, named_individual_hash};
    let mut named: [Vec<String>; 2] = Default::default();
    for (at, kind) in [crate::sig::kind::CLASS, crate::sig::kind::NAMED_INDIVIDUAL].into_iter().enumerate() {
        let own = model.ont.iter().filter(|ac| !model.imported_components.contains(*ac));
        let iris: HashSet<String> = own.flat_map(|ac| entities_of(&ac.component, kind)).collect();
        named[at] = iris.into_iter().collect();
        named[at].sort_by(|a, b| iri_cmp(a, b));
    }
    let slots = copy_capacity(named[0].len()).max(java_hashset_capacity(named[0].len() + named[1].len())) as u32;
    let slot = |hash: i32| ((hash as u32) ^ (hash as u32 >> 16)) & (slots - 1);
    let mut rows: Vec<(u32, &String)> = named[0].iter().map(|iri| (slot(class_hash(iri)), iri)).collect();
    rows.extend(named[1].iter().map(|iri| (slot(named_individual_hash(iri)), iri)));
    rows.sort_by_key(|(slot, _)| *slot);
    let (mut labels, mut definitions) = (owltools_labels(model), owltools_texts(model, DEFINITION));
    for other in support {
        labels.extend(owltools_labels(other));
        definitions.extend(owltools_texts(other, DEFINITION));
    }
    let text = |texts: &HashMap<String, String>, iri: &str| texts.get(iri).cloned().unwrap_or_else(|| "null".to_string());
    let mut table = String::from(if header { "IRI\tlabel\tdefinition\n" } else { "" });
    for (_, iri) in rows.into_iter().filter(|(_, iri)| !is_builtin_class(iri)) {
        table.push_str(&format!("{iri}\t{}\t{}\n", text(&labels, iri), text(&definitions, iri)));
    }
    std::fs::write(file, table).with_context(|| format!("owltools: writing {file}"))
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
    use std::io::Write;
    let props: Vec<String> = prop_tokens
        .iter()
        .map(|t| resolve_property(model, t).with_context(|| format!("owltools: unknown property `{t}`")))
        .collect::<Result<_>>()?;
    let over = Over::of(model, &props);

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
        if c == OWL_THING || c == OWL_NOTHING || deprecated.contains(c.as_str()) || over.unsatisfiable.contains(c.as_str()) {
            continue;
        }
        text.push_str(&ids.id(c));
        text.push('\t');
        text.push_str(&label(c));
        for at in 0..props.len() {
            let ordered = Over::in_set_order(over.direct(c, at));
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

/// The classes each class is related to over a few object properties: `D` over `p` where the
/// ontology entails `C SubClassOf p some D`.
pub(crate) struct Over {
    pub consistent: bool,
    pub unsatisfiable: HashSet<String>,
    /// For each restriction, by the name it is classified under, which property it is of and
    /// of which class.
    of: HashMap<String, (usize, String)>,
    /// What is strictly above each class.
    above: HashMap<String, Vec<String>>,
}

impl Over {
    /// Those over `props`. A named class for each restriction, equivalent to it, is
    /// classified with the ontology: `C ⊑ p some D` is then a plain named subsumption.
    pub fn of(model: &Model, props: &[String]) -> Over {
        let classes: BTreeSet<String> =
            model.ont.iter().flat_map(|ac| entities_of(&ac.component, crate::sig::kind::CLASS)).collect();
        let mut named = model.clone();
        let mut of: HashMap<String, (usize, String)> = HashMap::new();
        for (at, property) in props.iter().enumerate() {
            for class in &classes {
                let iri = format!("{class}__{}", property.replace([':', '/'], "_"));
                named.ont.insert(Component::EquivalentClasses(EquivalentClasses(vec![
                    CE::Class(named.build.class(iri.as_str())),
                    CE::ObjectSomeValuesFrom {
                        ope: OPE::ObjectProperty(named.build.object_property(property.as_str())),
                        bce: Box::new(CE::Class(named.build.class(class.as_str()))),
                    },
                ])));
                of.insert(iri, (at, class.clone()));
            }
        }
        let reasoner = crate::reason::el::Reasoner::classify(&named);
        let pairs = reasoner.all_subsumptions();
        let entailed: HashSet<(&str, &str)> = pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        // An equivalent is the class's own node, not above it.
        let mut above: HashMap<String, Vec<String>> = HashMap::new();
        for (a, b) in &pairs {
            if !entailed.contains(&(b.as_str(), a.as_str())) {
                above.entry(a.clone()).or_default().push(b.clone());
            }
        }
        let unsatisfiable = reasoner.unsatisfiable().into_iter().collect();
        Over { consistent: reasoner.is_consistent(), unsatisfiable, of, above }
    }

    /// The order of a hash set of the classes `items`, which arrive in their insertion order.
    fn in_set_order(items: Vec<&str>) -> Vec<&str> {
        let hashes: Vec<i32> = items.iter().map(|class| crate::owlapi_hash::class_hash(class)).collect();
        crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|at| items[at]).collect()
    }

    /// The classes `class` is related to over the property at `at`, but for one it is related
    /// to only as a consequence of another: in the order the answer lists their restrictions.
    /// One that is unsatisfiable is related to each that is not.
    pub fn direct(&self, class: &str, at: usize) -> Vec<&str> {
        let above = |class: &str| self.above.get(class).into_iter().flatten().map(String::as_str);
        // Every superclass, as the reasoner's flattened node set hands them over; the set
        // holds owl:Thing too, which sizes it.
        let mut all: Vec<&str> = above(class).collect();
        if !all.contains(&OWL_THING) {
            all.push(OWL_THING);
        }
        if self.unsatisfiable.contains(class) {
            all = self.of.keys().filter(|x| !self.unsatisfiable.contains(*x)).map(String::as_str).collect();
        }
        all.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
        let of = Over::in_set_order(all).into_iter().filter(|x| self.of.get(*x).is_some_and(|(of, _)| *of == at));
        let of = Over::in_set_order(of.collect());
        let implied = |x: &str| of.iter().any(|y| *y != x && above(y).any(|above| above == x));
        of.iter().filter(|x| !implied(x)).map(|x| self.of[*x].1.as_str()).collect()
    }
}

/// The label owltools reports for each entity ([`owltools_texts`]).
pub(crate) fn owltools_labels(model: &Model) -> HashMap<String, String> {
    owltools_texts(model, RDFS_LABEL)
}

/// The text `property` gives each entity: of several, the first in a hash set of the
/// annotations. Two that share a bucket of it stand in the order of a hash set of
/// everything that is said of the entity, and two that share one of that as well in the
/// order of the axioms.
pub(crate) fn owltools_texts(model: &Model, property: &str) -> HashMap<String, String> {
    let order = model.natural_order();
    let mut said: HashMap<&str, (usize, Vec<&AnnotatedComponent<Str>>)> = HashMap::new();
    for ac in model.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        let AnnotationSubject::IRI(subject) = &aa.subject else { continue };
        let (count, texts) = said.entry(subject.as_ref()).or_default();
        *count += 1;
        if aa.ann.ap.0.as_ref() == property {
            texts.push(ac);
        }
    }
    let text_of = |(subject, (count, mut texts)): (&str, (usize, Vec<&AnnotatedComponent<Str>>))| {
        texts.sort_by(|a, b| order.axiom(a, b));
        let values: Vec<(&AnnotatedComponent<Str>, &AnnotationValue<Str>)> = texts
            .iter()
            .filter_map(|ac| match &ac.component {
                Component::AnnotationAssertion(aa) => Some((*ac, &aa.ann.av)),
                _ => None,
            })
            .collect();
        let hashes: Vec<i32> = values
            .iter()
            .map(|(ac, value)| crate::owlapi_hash::annotation_assertion_hash(subject, property, value, &ac.ann, order))
            .collect();
        let values: Vec<&AnnotationValue<Str>> =
            crate::owlapi_hash::hashset_order_of(&hashes, count).into_iter().map(|i| values[i].1).collect();
        let parts: Vec<_> = values.iter().map(|value| crate::io::obo::av_lit_parts(value)).collect();
        let hashes: Vec<i32> = parts
            .iter()
            .map(|(text, datatype, lang, is_iri)| {
                crate::io::obo::owlapi_annotation_hash_full(property, text, datatype.as_deref(), lang.as_deref(), *is_iri)
            })
            .collect();
        let first = crate::owlapi_hash::hashset_order(&hashes).into_iter().find(|&i| !parts[i].3)?;
        Some((subject.to_string(), parts[first].0.clone()))
    };
    said.into_iter().filter_map(text_of).collect()
}
