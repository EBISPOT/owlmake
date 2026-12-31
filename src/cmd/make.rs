//! `make` — resolve an ontology repo's plan (its `owlmake.yaml`, or one
//! generated from the repo's build configuration by ingest) and run the
//! requested targets, without modifying the repo. Build targets are given
//! positionally, the repo directory with `-C`.
//!
//! This module also backs the curated build commands surfaced at the top level
//! (`prepare-release`, `refresh-imports`, `all-imports`, `test`): they are thin
//! wrappers over the same routing, so `owlmake refresh-imports` and
//! `owlmake make refresh-imports` behave identically.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;

use crate::model::Model;
use crate::build::{self, ExecOpts, ImportsMode, PatternsMode};
use crate::odk::{OdkRepo, OwlmakeSpec};
use crate::plan::{Assignment, Named, Plan, RunOption, MAKELEVEL};
use crate::spec;
use super::make_options::Reporting;

#[derive(ClapArgs)]
#[command(version, display_name = "om", disable_version_flag = true)]
pub struct Args {
    /// Targets to build: e.g. `owlmake oba.owl oba-base.owl oba.obo`. As well as
    /// release artefacts (matched by filename `oba.owl`, artefact name `base`, or
    /// export format `obo`), the standard build targets are accepted here too
    /// (`refresh-imports`, `prepare-release`, `test`, …), as is any other target
    /// the repository defines. With no targets, every artefact configured in the
    /// repo is built.
    #[arg(value_name = "TARGET")]
    pub targets: Vec<String>,
    /// Print owlmake's version, as `om --version` does, and build nothing.
    #[arg(long = "version", action = clap::ArgAction::Version)]
    pub version: Option<bool>,

    /// `-B`/`--always-make`: run every target's recipe even when its output is
    /// newer than its prerequisites. Execution applies the up-to-date test to
    /// recipe targets, so without this there is no way to force a rebuild
    /// (MONDO's CI passes `-B`).
    #[arg(short = 'B', long = "always-make")]
    pub always_make: bool,

    /// `-k`/`--keep-going`: when a target fails, carry on with the targets that
    /// do not depend on it, then exit non-zero. A release with one unbuildable
    /// artefact still produces the rest.
    #[arg(short = 'k', long = "keep-going", overrides_with = "stop")]
    pub keep_going: bool,

    /// `-S`/`--no-keep-going`: stop at the first target that fails, as a run does that is
    /// given neither. This and `-k` undo each other: the last one given holds, over what
    /// the make that started this one was given too.
    #[arg(short = 'S', long = "no-keep-going", visible_alias = "stop", overrides_with = "keep_going")]
    pub stop: bool,

    /// `-i`/`--ignore-errors`: go on past a line of a recipe that fails, with the next
    /// line, and take the target for made. What is left undone is said. A target no rule
    /// makes still ends the run.
    #[arg(short = 'i', long = "ignore-errors")]
    pub ignore_errors: bool,

    /// `-n`/`--dry-run`: print the recipes this run would carry out, in the order
    /// it would, and carry out none. What a target is made from is looked at as a
    /// build looks at it, taking each target whose recipe is printed for made, and
    /// a make that a recipe starts prints its own. Nothing is written.
    #[arg(short = 'n', long = "dry-run", visible_aliases = ["just-print", "recon"], conflicts_with_all = ["plan_only", "regenerate"])]
    pub dry_run: bool,

    /// `-j`/`--jobs`: build up to this many targets at once. With no number, as many as
    /// can be (`unlimited`). A target starts once everything it needs is built, and
    /// targets that need nothing of each other run side by side; with one job, targets are
    /// built one after another: the goals in the order given, each after what it needs, in
    /// the order it lists them.
    #[arg(short = 'j', long = "jobs", value_name = "N", default_value = "1", value_parser = super::make_options::jobs)]
    pub jobs: usize,

    /// `-W`/`--assume-new`: pretend the named file was just modified. Targets
    /// that depend on it run their recipes, and what it is made from is brought up to
    /// date. Its own recipe runs only where no date says whether it should: under
    /// `-B`, and where it needs a phony target. This is how `recreate-components`
    /// forces the component recipes over their stamps.
    #[arg(short = 'W', long = "assume-new", visible_aliases = ["what-if", "new-file"], value_name = "FILE")]
    pub assume_new: Vec<String>,

    /// Directory of the ontology repo to build (its root, the `src/ontology`
    /// directory, or the `<id>-odk.yaml` file). Defaults to the current
    /// directory.
    #[arg(short = 'C', long = "directory", visible_alias = "repo", value_name = "DIR", default_value = ".")]
    pub repo: PathBuf,

    /// The build configuration to read, as `make` takes it. The one of the
    /// repository says nothing, since that is the build the plan states. Any
    /// other file is a build of its own, whose plan file is `FILE.owlmake.yaml`
    /// in the directory the build runs in.
    #[arg(short = 'f', long = "file", visible_alias = "makefile", value_name = "FILE")]
    pub build_files: Vec<PathBuf>,

    /// Rebuild these target groups even where their outputs are present, e.g.
    /// `--rebuild imports --rebuild mirrors`: every target of the group that
    /// what the run builds needs is made again, and so is what is made from it.
    ///
    /// The groups a repo exposes, and the targets each covers, are recorded in
    /// the plan (`refresh_groups`) and listed by `--plan-only`. ODK's
    /// `IMP=`/`MIR=`/`PAT=` spellings are accepted as positional tokens too.
    #[arg(long = "rebuild", value_name = "GROUP", value_delimiter = ',')]
    pub rebuild: Vec<String>,

    /// Reuse these groups' existing outputs instead of rebuilding them.
    #[arg(long = "keep", value_name = "GROUP", value_delimiter = ',')]
    pub keep: Vec<String>,

    /// Print every target this repo can build, one per line, and exit.
    ///
    /// This is the stable machine-readable view of the runnable target surface, by name
    /// alone: `--plan-only` prints the targets with their steps, for a person to read.
    #[arg(long)]
    pub list_targets: bool,

    /// Print every FILE this repo can build, one per line, and exit: the
    /// targets `--list-targets` prints, less those that name no file — phony
    /// targets, bare names, and rules whose recipe never writes its own target
    /// (`check_rdfxml_%: %`, which reads its prerequisite and writes nothing).
    /// This is the surface a comparison of two builds' outputs walks.
    #[arg(long, conflicts_with = "list_targets")]
    pub list_files: bool,

    /// Only print the plan, each of its targets with its steps; do not build
    /// anything, and write nothing. Add `--regenerate` to write the plan file as well.
    #[arg(long)]
    pub plan_only: bool,

    /// Serialization of the generated plan: `yaml` (default, `owlmake.yaml`) or
    /// `json` (`owlmake.json`). Both are accepted when building; if a repo
    /// commits both they must describe the same build.
    #[arg(long, default_value = "yaml", value_name = "FORMAT")]
    pub plan_format: String,

    /// Write the plan file from the repository's build configuration.
    ///
    /// This is the only thing that writes a plan file: without it a build
    /// leaves the repository's plan files alone. A repository that keeps a plan
    /// file is built from it. Where one exists beside the build configuration,
    /// a build first checks that it still matches and fails if it does not, so
    /// that the file is the same build with the Makefile and without it. This is
    /// how you create it, and how you update it after changing the build. With
    /// `--plan-only`, it writes without building. A repository with no build
    /// configuration, built from its plan file alone, is refused: the file is
    /// changed there by editing it.
    #[arg(long)]
    pub regenerate: bool,

    /// How to obtain import modules: `cached` (reuse committed mirror/import
    /// files; default) or `fresh` (rebuild them).
    ///
    /// `--imports fresh` is the older spelling of `--rebuild imports`, and means
    /// the same thing: rebuild the `imports` group from the plan's own recorded
    /// pipelines. It no longer selects a different import BUILDER.
    ///
    /// With neither spelling given the answer comes from the PLAN, which records
    /// whether an ordinary build of this repo rebuilds its import modules
    /// (`refresh_groups`, set by ingest from the repo's own `IMP` default).
    #[arg(long)]
    pub imports: Option<String>,

    /// How to obtain `patterns/definitions.owl`: `regenerate` (rebuild from the
    /// DOSDP patterns with owlmake's dosdp engine, `PAT=true`; default) or
    /// `cached` (reuse the committed file, `PAT=false`).
    #[arg(long, default_value = "regenerate")]
    pub patterns: String,

    /// Output directory for built artefacts (default: the ontology directory).
    #[arg(long)]
    pub output_dir: Option<PathBuf>,

    /// Restrict to specific release artefacts (repeatable). The flag form of the
    /// positional targets above — matched by artefact name (e.g. `full`), target
    /// filename (e.g. `oba.owl`), or export format (e.g. `obo`); combined with any
    /// positional targets.
    #[arg(short = 'a', long = "artefact")]
    pub artefacts: Vec<String>,

    /// What `-s`, `-w`, `--trace`, `-l 4` and make's other options for how it reports
    /// said, one word of `MAKEFLAGS` each. They change nothing here, and the makes and
    /// scripts this run starts are told of them.
    #[arg(long = "reporting", hide = true, allow_hyphen_values = true)]
    pub reporting: Vec<String>,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

/// Shared options for the curated build commands that produce artefacts
/// (`prepare-release`).
#[derive(ClapArgs)]
pub struct TargetArgs {
    #[arg(short = 'C', long = "directory", visible_alias = "repo", value_name = "DIR", default_value = ".")]
    pub repo: PathBuf,
    /// Output directory for built artefacts (default: the ontology directory).
    #[arg(short, long)]
    pub output_dir: Option<PathBuf>,
    /// How to obtain import modules: `cached` (default) or `fresh`.
    #[arg(long, default_value = "cached")]
    pub imports: String,
    /// `VAR=value` assignments, as `om make` takes them (`IMP=true`, `PAT=false`).
    #[arg(value_name = "VAR=VALUE")]
    pub assignments: Vec<String>,
    /// How to obtain `patterns/definitions.owl`: `regenerate` (`PAT=true`;
    /// default) or `cached` (`PAT=false`).
    #[arg(long, default_value = "regenerate")]
    pub patterns: String,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

/// Options for `refresh-imports`.
#[derive(ClapArgs)]
pub struct RefreshArgs {
    #[arg(short = 'C', long = "directory", visible_alias = "repo", value_name = "DIR", default_value = ".")]
    pub repo: PathBuf,
    /// Leave the mirrors of imports marked `is_large` as they are (`refresh-imports-excluding-large`).
    #[arg(long)]
    pub exclude_large: bool,
    /// `VAR=value` assignments, as `om make` takes them (`MIR=false`).
    #[arg(value_name = "VAR=VALUE")]
    pub assignments: Vec<String>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

/// Options for the curated commands that need only a repo directory
/// (`all-imports`, `test`).
#[derive(ClapArgs)]
pub struct RepoArgs {
    #[arg(short = 'C', long = "directory", visible_alias = "repo", value_name = "DIR", default_value = ".")]
    pub repo: PathBuf,
    /// `VAR=value` assignments, as `om make` takes them (`IMP=false`, `MIR=false`).
    #[arg(value_name = "VAR=VALUE")]
    pub assignments: Vec<String>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

/// How a requested target maps onto owlmake's handling.
enum Kind {
    /// A release artefact (built by the native pipeline).
    Artefact,
    /// The steps of a target whose prerequisites stand ahead of them in the
    /// selection ([`splice`]): run once those are made, and not where one of
    /// them failed. `after` is what the target needs, as it was spliced.
    Steps { after: Vec<String> },
    /// `all_imports` — rebuild every individual import module.
    AllImports,
    /// A pattern product, made by owlmake's own engine.
    Patterns,
    /// One mirror, by file (`mirror/<id>.owl`) or by the phony that fetches it
    /// (`mirror-<id>`). The payload is the import id.
    Mirror(String),
    /// One import module (`imports/<id>_import.owl`), built by its product's
    /// recorded pipeline rather than by the replayed rule the plan may also
    /// carry for the same file. The payload is the import id.
    ImportModule(String),
    /// Any other target the plan defines — QC targets included — run by
    /// executing the recipe the plan records for it.
    Recipe,
    /// A repo-scaffolding or housekeeping target owlmake deliberately does not
    /// run; the payload says why.
    Unsupported(&'static str),
    /// A source file the run or the plan's default build names: nothing makes it,
    /// and it has to be there when its turn comes, whether the repository holds it
    /// or a recipe before it wrote it.
    Source,
    /// What the target named here needs, which is no target and was not there when
    /// the run began. A recipe before it may write it, so it is looked for when its
    /// turn comes.
    File { needed_by: String },
    /// No matching artefact, special target, or plan rule: a file, where there is
    /// one when its turn comes.
    Unknown,
}

/// Whether `name` is a phony name the plan has no target for: nothing is to be done
/// for one.
fn is_a_name_alone(plan: &Plan, name: &str) -> bool {
    plan.is_phony(name) && !plan.artefacts.iter().chain(&plan.prerequisites).any(|a| a.target == name)
}

/// Every mirror target, in the two spellings [`mirror_target_id`] accepts. Named
/// off the `mirrors` refresh group, which is where the plan writes down what the
/// mirror switch covers. A mirror that pattern rules alone make, from a file that is not
/// there and that nothing makes, is none until that file is, as a target of
/// [`stated_targets`] is not. `pinned` says that the run has the mirrors off.
fn mirror_targets(repo: &OdkRepo, plan: &Plan, pinned: bool) -> Vec<String> {
    let Some(g) = plan.refresh_groups.iter().find(|g| g.name == "mirrors") else {
        return Vec::new();
    };
    let exists = |file: &str| repo.dir.join(file).exists();
    let can_be_had = |need: &String| {
        exists(need)
            || plan_target(plan, need)
            || plan.is_phony(need)
            || is_pattern_product(plan, need)
            || mirror_target_id(plan, need).is_some()
            || build::image::is_served(need)
    };
    let has_a_rule = |id: &str| {
        let made = |i: &crate::plan::ImportPlan| {
            !i.mirror_by_pattern || i.mirror_inputs.iter().chain(&i.mirror_order_only).all(can_be_had)
        };
        plan.imports.iter().filter(|i| i.id == id).all(made)
    };
    // A run with the mirrors off has no rule for a mirror whose rule goes with their switch,
    // though it may have one for the name that fetches it.
    let goes = |id: &str| {
        let goes = |i: &crate::plan::ImportPlan| !i.mirror_outside_its_switch && !i.mirror_tests_its_switch;
        pinned && plan.imports.iter().any(|i| i.id == id && goes(i))
    };
    let mut out = Vec::new();
    for t in &g.targets {
        if let Some(id) = mirror_target_id(plan, t).filter(|id| exists(t) || has_a_rule(id)) {
            out.extend((exists(t) || !goes(&id)).then(|| t.clone()));
            out.extend(Some(format!("mirror-{id}")).filter(|name| mirror_target_id(plan, name).is_some()));
        }
    }
    out
}

/// The DOSDP products the pattern stage writes, in the plan's spelling. They
/// carry no plan rule (owlmake's own engine makes them), so every place that
/// enumerates buildable targets has to add them back.
fn pattern_product_targets(plan: &Plan) -> Vec<String> {
    let Some(d) = plan.dosdp.as_ref() else { return Vec::new() };
    let mut out = vec![d.output.clone()];
    if let Some(p) = std::path::Path::new(&d.output).parent() {
        out.push(p.join("pattern.owl").to_string_lossy().into_owned());
    }
    // The per-pattern products, one pair per pattern: the `.ofn` module the
    // generator writes beside its data table, and the `.txt` term file the seed
    // is built from. They are files the build produces and a caller can name, so
    // they belong in every enumeration of the target surface — `definitions.owl`
    // alone hides fifty-eight of them.
    for p in &d.patterns {
        let data = std::path::Path::new(&p.data);
        for ext in ["ofn", "txt"] {
            out.push(data.with_extension(ext).to_string_lossy().into_owned());
        }
    }
    // The pattern half of the import seed, where the build has a rule for it: the
    // plan's `native_targets` hold each path owlmake makes by none of its own.
    let native = plan.native_targets.iter();
    out.extend(native.filter(|t| crate::build::PatternSeed::named(t).is_some()).cloned());
    out
}

/// The import id `target` names, when it is one of that import's mirror targets:
/// `mirror-<id>`, or `<id>.owl` in the directory the plan keeps its mirrors in
/// ([`spec::mirror_dir`]). A file of that name in any other directory is another
/// target: `components/hp.owl` is no mirror. The merged mirror is NOT one of these
/// — it has a rule of its own and runs as an ordinary recipe. Neither is a mirror
/// nothing in the build makes, which is a file, nor a `mirror-<id>` the build does
/// not define: the plan's `native_targets` hold each one it does.
fn mirror_target_id(plan: &Plan, target: &str) -> Option<String> {
    let target = crate::plan::plain_name(target);
    let mirrors = crate::plan::plain_name(spec::mirror_dir(&plan.variables)).trim_end_matches('/');
    let (id, phony) = match target.strip_prefix("mirror-").filter(|id| !id.contains('/')) {
        Some(id) => (id.to_string(), true),
        None => {
            let file = target.strip_prefix(mirrors)?.strip_prefix('/')?;
            (file.strip_suffix(".owl").filter(|id| !id.contains('/'))?.to_string(), false)
        }
    };
    if id == "merged" {
        return None;
    }
    let made = |i: &crate::plan::ImportPlan| {
        !i.has_no_mirror_rule() && (!phony || plan.native_targets.iter().any(|t| t == target))
    };
    plan.imports.iter().any(|i| i.id == id && made(i)).then_some(id)
}

/// Whether `target` names one of the DOSDP products the pattern stage writes.
/// The one answer is `pattern_product_targets`: whatever that enumeration names,
/// this predicate accepts, so a product a caller can list is always one a caller
/// can ask for.
fn is_pattern_product(plan: &Plan, target: &str) -> bool {
    pattern_product_targets(plan).iter().any(|t| t == target)
}

/// Whether `target` names one of the plan's release artefacts (by filename,
/// artefact name, or export format).
fn is_artefact(plan: &Plan, target: &str) -> bool {
    artefact_named(plan, target).is_some()
}

/// The release artefact `target` names ([`is_artefact`]), as the plan names it. A target of
/// the plan is what its whole name says: in a build with one called `json`, that is no short
/// name of `<id>.json`.
fn artefact_named<'a>(plan: &'a Plan, target: &str) -> Option<&'a str> {
    let artefact = |name: &str| plan.artefacts.iter().map(|a| a.target.as_str()).find(|a| *a == name);
    // A build with no ontology id has no products named after one.
    let id = Some(&plan.id).filter(|id| !id.is_empty() && plan_entry(plan, target).is_none());
    artefact(target).or_else(|| {
        let id = id?;
        artefact(&format!("{id}-{target}.owl")).or_else(|| artefact(&format!("{id}.{target}")))
    })
}

/// The one target the plan defines that the goal `t` names, as the plan names it: that
/// of its name, a release artefact named in short, or the plan's own release
/// ([`release_entry`]).
fn target_named(plan: &Plan, t: &str) -> Option<String> {
    let release = || match t.replace('-', "_").as_str() {
        "all" | "prepare_release" | "prepare_release_fast" => release_entry(plan, t),
        _ => None,
    };
    let artefact = || artefact_named(plan, t).and_then(|target| plan_entry(plan, target));
    plan_entry(plan, t).or_else(artefact).or_else(release).map(|a| a.target.clone())
}

fn classify(plan: &Plan, target: &str) -> Kind {
    if is_artefact(plan, target) {
        return Kind::Artefact;
    }
    // The DOSDP products are written by owlmake's own engine and so carry no plan
    // RULE — but they are release artefacts, and a target that cannot be named
    // cannot be asked for, so they are classified here: `om make
    // ../patterns/definitions.owl` runs the pattern stage that produces it.
    // Only when the plan carries no rule for it, though: a repo may build its
    // own `pattern.owl` beside the DOSDP output — MONDO reasons and reduces one
    // from `pattern-with-imports.owl` — and that recorded recipe wins.
    if is_pattern_product(plan, target) && !plan_target(plan, target) {
        return Kind::Patterns;
    }
    // The mirrors are the same shape as the pattern products: the executor builds
    // each from its import's `source` and `mirror_steps`, so they carry no plan
    // rule — and a target that cannot be named cannot be run. `om make
    // mirror-envo` fetches that one mirror and leaves the copy it is made from,
    // and `om make mirror/envo.owl` puts that in place too, which is what makes a
    // single mirror replayable on its own.
    if let Some(id) = mirror_target_id(plan, target) {
        return Kind::Mirror(id);
    }
    // The merged import is the same shape: a release asset whose path the plan
    // names and whose rule it deliberately does not carry, because owlmake builds
    // the whole merged pipeline natively. Under base merging that pipeline IS
    // `all_imports`.
    //
    // Only when the plan carries NO rule for it, though. A repo whose merged
    // import reads `mirror/merged.owl` — UBERON, MONDO — HAS a recorded recipe
    // (`native_import_targets` deliberately does not claim it), and routing that
    // to `all_imports` sent it to a builder that discards `IMP`: `om make
    // IMP=false MIR=false imports/merged_import.owl` re-downloaded every mirror
    // and OVERWROTE the committed merged import, where GNU make — whose module
    // and mirror rules do not exist under those flags — does nothing at all.
    if plan.merged_import.as_deref() == Some(target) && !plan_target(plan, target) {
        return Kind::AllImports;
    }
    // An import module the plan records as a product runs the product's own
    // pipeline. The plan may carry the replayed rule for the same file too, and
    // `Kind::Recipe` would run that instead — the rule agrees with the product
    // only until the product is edited.
    if let Some(imp) = crate::build::import_module_for(plan, target) {
        return Kind::ImportModule(imp.id.clone());
    }
    // The well-known phony target names are underscore-separated; owlmake accepts
    // the dashed form too, so normalize before matching them.
    match target.replace('-', "_").as_str() {
        // The names of a release are targets of a build that defines them, and of no
        // other.
        "all" | "prepare_release" | "prepare_release_fast" if release_entry(plan, target).is_some() => Kind::Recipe,
        // The name that builds the imports is a target of a build that defines it, and one
        // like any other where the build has no import.
        // The ones that refresh them are recipes like any other: a make of
        // `all_imports` under the switches the recipe gives, with what it names ahead
        // of it (`refresh-imports`) or the files it treats as new
        // (`no-mirror-refresh-imports`).
        "all_imports"
            if spelled_target(plan, target) && (plan.merged_import.is_some() || !plan.imports.is_empty()) =>
        {
            Kind::AllImports
        }
        // `clean` runs from its recorded recipe like any other target: the
        // recipe's own realpath guard keeps the removals inside the repo.
        "seed" | "seed_via_docker" => {
            Kind::Unsupported("bootstraps a new ODK repository; use the ODK seed tooling")
        }
        // Everything else the PLAN defines. There is no QC special case: a QC
        // target is a target, its recipe is recorded like any other, and it runs
        // through the same path. Intercepting the well-known QC target names and
        // running a fixed list of checks instead would recognise one set of
        // variable spellings and nothing else — EFO's eleven `VCHECKS` would come
        // out as `[SKIP] no SPARQL_VALIDATION_CHECKS configured`, a check that
        // passes by doing nothing. Whether a target is QC is not a question
        // dispatch needs to answer.
        _ if plan_target(plan, target) => Kind::Recipe,
        _ => Kind::Unknown,
    }
}

pub fn step(_piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    build_what_is_asked(args, true)
}

/// Build what `args` asks for. `files_are_goals` says whether a target may be the name
/// of a file no rule makes, of which there is nothing to be done: a target named on a
/// command line is a name of the caller's, and one that a command builds under its own
/// name (`om test`) is a target the plan has to have.
fn build_what_is_asked(args: &Args, files_are_goals: bool) -> Result<Option<Model>> {
    // Positional `VAR=value` tokens are variable assignments, not targets:
    // `om make test IMP=false PAT=false MIR=false` is spelled as the build
    // configuration's own tool spells it. Each names a switch or a parameter
    // the plan declares, or is refused.
    // `--strict` / `--xml-entities` change what a BUILD produces, so they are
    // plan state, not invocation state — and `execute_plan` sets both from the
    // plan. Accepting them here and then overwriting them would be a silent
    // "do less", so refuse instead of ignoring.
    if args.common.strict || args.common.xml_entities {
        bail!(
            "`--strict` / `--xml-entities` change what a build produces, so they are plan state: \
             set `strict: true` / `xml_entities: true` in owlmake.yaml (they still work on \
             `om convert`, `om merge` and the other single-command entry points)"
        );
    }
    // A make a recipe starts runs under what the make that started it was
    // given: its assignments, ahead of the ones on this command line, its
    // flags, and what its options said of the rebuild switches.
    let handed_down = handed_down();
    let mut options = GroupOptions::of(args)?;
    let given: Vec<String> =
        handed_down.assignments.iter().map(Assignment::to_string).chain(args.targets.iter().cloned()).collect();
    let (targets, mut make_vars) = partition_make_args(&given)?;
    let mut targets: Vec<String> = targets.iter().map(|t| crate::plan::plain_name(t).to_string()).collect();
    if targets.is_empty() && args.artefacts.is_empty() {
        targets.extend(make_vars.goal()?);
    }
    for said in [&options, &handed_down.options] {
        let groups = said.rebuild.iter().map(|g| (g, true)).chain(said.keep.iter().map(|g| (g, false)));
        make_vars.groups.extend(groups.map(|(group, on)| (group.clone(), on)));
    }
    let imports_said = options.imports.as_deref().or(handed_down.options.imports.as_deref());
    make_vars.imports_cached = imports_said == Some("cached");
    // The assignments are NOT written into owlmake's own environment. They belong
    // to the recipes that read them, so they are carried on `ExecOpts` and applied
    // per spawn — a process-global `set_var` would make this run's invocation
    // visible to every later read in the process (jq's `$ENV` among them) and leak
    // into unrelated work in the same process.

    // No assignment of the run reaches the reading of the build configuration:
    // the plan describes the repository, whatever this run asks of it. What a
    // run may set is what the plan declares — its switches and its parameters —
    // and each is resolved against the plan below.
    let plan_format = spec::PlanFormat::parse(&args.plan_format)?;
    let plan_write = if args.regenerate { PlanWrite::Regenerate } else { PlanWrite::Check };
    let goals: Vec<String> = targets.iter().chain(args.artefacts.iter()).cloned().collect();
    make_vars.goals = goals.clone();
    let run = make_vars.clone();
    let given = move |name: &str, parameter: &crate::plan::Parameter| run_value(name, parameter, &run).0;
    let is_started_by_a_make = make_vars.level() > 0;
    let build = crate::odk::elsewhere::build_of_a_run(&args.repo, &args.build_files, is_started_by_a_make)?;
    let (repo, full_plan) = obtain_plan(build.load()?, plan_format, plan_write, &make_vars, &goals)?;
    // A run that the build itself stops builds nothing, whatever it names. One that only
    // lists or prints is told.
    if let Some(stop) = full_plan.stops.first() {
        match args.plan_only || args.list_targets || args.list_files {
            true => status!("make: a build given no more than this stops: {}", stop.text),
            false => bail!("{}", stop.text),
        }
    }
    // The options of the run: its own, those of the make that started it, and those
    // the build gives every run.
    let of_every_run = |option: RunOption| full_plan.run_options.contains(&option);
    // `-S` undoes the `-k` of a command line and not one the build gives.
    let keep_going = !args.stop && (args.keep_going || handed_down.flags.keep_going);
    let flags = Flags {
        always_make: args.always_make || handed_down.flags.always_make || of_every_run(RunOption::AlwaysMake),
        keep_going: keep_going || of_every_run(RunOption::KeepGoing),
        ignore_errors: args.ignore_errors || handed_down.flags.ignore_errors || of_every_run(RunOption::IgnoreErrors),
        dry_run: args.dry_run || handed_down.flags.dry_run || of_every_run(RunOption::DryRun),
    };
    let Flags { always_make, keep_going, ignore_errors, dry_run } = flags;
    let mut reporting = Reporting::default();
    args.reporting.iter().for_each(|word| reporting.take(word));
    reporting.take_up(handed_down.reporting);
    if make_vars.level() > 0 || args.repo != Path::new(".") {
        reporting.name_the_directory();
    }
    // The plan's recorded `emulate_robot_version` selects the two version-dependent byte
    // behaviours — whether OBO Graphs JSON nests axiom-annotation `meta`, and
    // whether a SPARQL update inherits the document's prefixes — and, by being
    // stated at all, whether OBO `[Instance]` frames are written and read.
    // Read from the plan, so a plan-only repo produces the same bytes as the repo
    // it came from.
    crate::build::set_robot_behaviours(&full_plan);
    // The proxies a download goes through are the ones a process a step starts
    // would find: this run's assignments of them, ahead of the environment's.
    crate::io::net::set_run_assignments(&crate::build::recipe::given(&make_vars.env));

    // A switch this plan cannot vary is REFUSED, not ignored. Which rules exist
    // under `ifeq ($(BRI),true)` was decided when the plan was made, and the plan
    // holds one branch's rules; accepting a switch it cannot honour and building
    // the recorded branch anyway would be a build quietly doing something other
    // than what was asked. A switch the plan describes both halves of is a run
    // input and is resolved below, whichever half its value selects.
    //
    // Its value, and any other name, was taken when the plan was bound for this
    // run ([`bind_run_inputs`]).
    let can_vary = full_plan.switches();
    // Of a name assigned more than once the last counts, which is this command line's own where
    // the make that started it has handed one down.
    let last_of = |(at, _): &(usize, &(String, String))| {
        let (name, _) = &make_vars.all[*at];
        !make_vars.all[at + 1..].iter().any(|(later, _)| later == name)
    };
    let last_given = make_vars.all.iter().enumerate().filter(last_of).map(|(_, one)| one);
    for (name, value) in last_given.chain(&make_vars.inputs_of_the_environment(&full_plan)) {
        if can_vary.contains(name.as_str()) {
            continue;
        }
        let Some(planned) = full_plan.gating_flags.get(name) else {
            continue;
        };
        // A run that gives the value without the blank it ends with here builds the same,
        // where the plan describes no other build of it ([`bind_assigned`]). The release
        // version and the day are stated with one where a conditional tells the two apart.
        let is_input = matches!(name.as_str(), "VERSION" | "TODAY");
        let but_for_a_blank = planned.ends_with([' ', '\t']) && value.trim_end() == planned.trim_end();
        // One the build tells from the stated value by none of its conditionals has its rules.
        let is_alike = is_input && full_plan.switch_words.get(name).is_some_and(|words| words.alike(planned, value));
        if value == planned || is_alike || (but_for_a_blank && !is_input) {
            continue;
        }
        bail!(
            "`{name}={value}` asks for a build this plan does not describe: it was resolved \
             with `{name}={}`, and which rules exist depends on that.\n\
             The switches this plan can vary are: {}",
            if planned.is_empty() { "(unset)" } else { planned },
            if can_vary.is_empty() {
                "(none)".to_string()
            } else {
                can_vary.iter().map(|flag| format!("`{flag}`")).collect::<Vec<_>>().join(", ")
            },
        );
    }

    // `IMP`, `MIR` and `PAT` steer this run only where the plan has the switch: its
    // configuration tests it (`gating_flags`), or a group of targets is switched by
    // it. Anywhere else the assignment is a name the build never reads. It reaches
    // the environment of every step, as every assignment does, and pins nothing — not
    // the imports and mirrors the plan keeps by default, which a configuration that
    // never mentions the switch builds under every value of it.
    let has_switch = |flag: &str| {
        full_plan.gating_flags.contains_key(flag) || full_plan.refresh_groups.iter().any(|g| g.flag == flag)
    };
    // `IMP`: whether the import modules are built again from their mirrors. `MIR`:
    // whether the mirrors are downloaded again, and nothing else: the two are
    // independent, so `IMP=true MIR=false` cuts the modules again from the mirrors on
    // disk, and what `MIR=true` alone implies for the modules is decided where the
    // mode is resolved. `PAT`: whether the pattern products are generated.
    let assigned = |flag: &str| make_vars.assigns(&full_plan, flag).filter(|_| has_switch(flag));
    // `--imports` says of the modules what an environment's `IMP` would.
    let by_environment = |flag: &str| make_vars.gives(&full_plan, flag).is_some_and(|(_, from)| from != "the command line");
    let imports = assigned("IMP").filter(|_| options.imports.is_none() || !by_environment("IMP"));
    let imports = imports.map(|on| if on { ImportsMode::Fresh } else { ImportsMode::Cached });
    let mir = assigned("MIR");
    let patterns = assigned("PAT").map(|on| if on { PatternsMode::Regenerate } else { PatternsMode::Cached });
    // What the make that started this one said of a switch by an option holds
    // here too, unless this run says something of the same switch itself.
    options.take_up(handed_down.options, |group| {
        let flag = match full_plan.refresh_groups.iter().find(|g| g.name == group) {
            Some(g) => g.flag.clone(),
            None => crate::plan::switch_named(full_plan.gating_flags.keys(), group),
        };
        has_switch(&flag) && make_vars.all.iter().any(|(name, _)| *name == flag)
    });
    let of_this_make = told_to_recipes(
        makeflags(flags, &reporting, &options, &make_vars.written),
        &make_vars.written,
        make_vars.level(),
        full_plan.emulation().reproduces(crate::emulation::Behaviour::OverridesAreNotExported),
    );
    make_vars.env.extend(of_this_make);

    // An `IMP=`/`MIR=`/`PAT=` assignment overrides the flag default; otherwise the
    // `--imports`/`--patterns` flags apply.
    // `IMP` and `MIR` are INDEPENDENT switches: `IMP` decides whether the import
    // modules are rebuilt, `MIR` whether their mirrors are re-downloaded first.
    // Repos gate the two separately, and a mirror recipe typically asks for both,
    // so `MIR=false` must not force `Cached` over an explicit `IMP=true`:
    // `IMP=true MIR=false` — rebuild the modules from the mirrors already on disk —
    // is how imports are reworked offline, and has to stay expressible.
    // `--rebuild imports` / `--keep imports` are the group spellings of
    // `--imports fresh` / `--imports cached`, so they steer the import machinery
    // the same way — naming the group and having the modules reused anyway is the
    // switch not reaching the step it gates.
    //
    // With none of them given the answer comes from the PLAN, exactly as it does
    // for the mirrors below and for every switch of the repository's own: the
    // `imports` group records whether an ordinary build of this repo rebuilds its
    // modules, and MP's says it does. A hardcoded `cached` here is the plan not
    // reaching the step it gates.
    let plan_rebuilds_imports = full_plan
        .refresh_groups
        .iter()
        .find(|g| g.name == "imports")
        .map(|g| matches!(g.default, crate::plan::Freshness::Rebuild))
        .unwrap_or(false);
    let flag_imports = options.imports.as_deref().map(parse_imports).transpose()?;
    // A switch the configuration leaves off is off for a run that says nothing
    // of it, as it is for one that says so.
    let left_off = |flag: &str| full_plan.written_on(flag) == Some(false);
    let (imports_left_off, mirrors_left_off, patterns_left_off) = (left_off("IMP"), left_off("MIR"), left_off("PAT"));
    // What the run says of `IMP` itself. `--keep imports` says of the modules
    // what `IMP=false` says, whatever is said of the mirrors beside it, and
    // `MIR=true` outranks `--imports`.
    let said_of_imports = match imports {
        Some(m) => Some(m),
        None if options.keeps("imports") => Some(ImportsMode::Cached),
        None if options.rebuilds("imports") => Some(flag_imports.unwrap_or(ImportsMode::Fresh)),
        None if imports_left_off => Some(flag_imports.unwrap_or(ImportsMode::Cached)),
        None if mir == Some(true) => None,
        None => flag_imports,
    };
    // Mirrors fetched again imply that the import path runs: each is a new input to
    // the module built from it. `MIR=true` fetches them where the configuration leaves
    // them alone. Where it has `MIR = true` itself the assignment says what the plan
    // is written under, and the rules there are decide as they do without it.
    let turns_mirrors_on = mir == Some(true) && mirrors_left_off;
    let imports_mode = said_of_imports.unwrap_or(
        if turns_mirrors_on || options.rebuilds("mirrors") || plan_rebuilds_imports {
            ImportsMode::Fresh
        } else {
            ImportsMode::Cached
        },
    );
    // `MIR=` is the assignment spelling, `--rebuild mirrors` / `--keep mirrors`
    // the group spelling. Both are resolved here and carried into `ExecOpts` — a
    // switch the plan declares has to reach the step it gates, not merely be
    // validated against the plan's groups.
    //
    // With none of them given the answer comes from the PLAN, which records
    // whether an ordinary build of this repo re-fetches its mirrors
    // (`refresh_groups`, set by ingest). It used to be a hardcoded `true`, and
    // that is the plan not reaching the step it gates: EFO declares
    // `mirrors: default: keep` because no rule of its Makefile downloads
    // anything, and owlmake re-fetched all fourteen anyway — building the
    // release against whatever upstream had published that morning rather than
    // against the committed cache the reference build uses.
    //
    // A plan with no `mirrors` group has nothing to refresh, so the value is
    // moot; `true` keeps the older behaviour for anything that reaches here
    // without one.
    let plan_refreshes_mirrors = full_plan
        .refresh_groups
        .iter()
        .find(|g| g.name == "mirrors")
        .map(|g| matches!(g.default, crate::plan::Freshness::Rebuild))
        .unwrap_or(true);
    let said_of_mirrors = match mir {
        Some(v) => Some(v),
        None if options.rebuilds("mirrors") => Some(true),
        None if options.keeps("mirrors") || mirrors_left_off => Some(false),
        None => None,
    };
    let refresh_mirrors = match said_of_mirrors {
        Some(true) => turns_mirrors_on || options.rebuilds("mirrors") || plan_refreshes_mirrors,
        Some(false) => false,
        None => plan_refreshes_mirrors,
    };
    // `PAT=` is the assignment spelling, `--rebuild patterns` / `--keep
    // patterns` the group spelling and `--patterns` the older one.
    let said_of_patterns = match patterns {
        Some(m) => Some(m),
        None if options.keeps("patterns") => Some(PatternsMode::Cached),
        None if options.rebuilds("patterns") => Some(PatternsMode::Regenerate),
        None if patterns_left_off => Some(PatternsMode::Cached),
        None => None,
    };
    let patterns_mode = said_of_patterns.unwrap_or(PatternsMode::Regenerate);
    // Which recipe each target takes, decided from those same switches.
    //
    // A target whose recipe differs by branch carries both, so a run that flips a
    // switch RUNS the other branch instead of finding the target pinned. This is
    // the only place the two meet, and it is before every read of the plan below
    // — `--plan-only` prints what would run, and a phase builds it.
    let switches: Vec<(String, bool)> = {
        // A switch the run says nothing of has the value the plan is written
        // under. That is not the same question as whether an ordinary build
        // fetches the mirrors again or cuts the modules again, which the groups'
        // defaults answer: a configuration that sets `MIR = true` has the rules
        // of `MIR=true`, also where none of them fetches on every build.
        let written_under = |flag: &str, otherwise: bool| full_plan.written_on(flag).unwrap_or(otherwise);
        let mut v = vec![
            ("MIR".to_string(), said_of_mirrors.unwrap_or_else(|| written_under("MIR", refresh_mirrors))),
            (
                "IMP".to_string(),
                said_of_imports.map(|m| matches!(m, ImportsMode::Fresh)).unwrap_or_else(|| {
                    written_under("IMP", matches!(imports_mode, ImportsMode::Fresh))
                }),
            ),
            (
                "PAT".to_string(),
                said_of_patterns.map(|m| m == PatternsMode::Regenerate).unwrap_or_else(|| written_under("PAT", true)),
            ),
        ];
        // …and every switch of the repository's own, resolved the same way: the
        // assignment as the configuration spells it, then `--rebuild`/`--keep`,
        // then what the plan says an ordinary build does.
        for g in &full_plan.refresh_groups {
            if v.iter().any(|(f, _)| f == &g.flag) || g.flag.is_empty() {
                continue;
            }
            let on = match make_vars.assigns(&full_plan, &g.flag) {
                Some(on) => on,
                None if options.rebuilds(&g.name) => true,
                None if options.keeps(&g.name) => false,
                // One the switches this run gives turn off has no rule to build it by.
                None => matches!(g.default, crate::plan::Freshness::Rebuild) && full_plan.written_on(&g.flag) != Some(false),
            };
            v.push((g.flag.clone(), on));
        }
        // …and one that covers no target, and decides what a variable is or how
        // a target is made.
        for flag in full_plan.switches() {
            if !v.iter().any(|(f, _)| f == flag) {
                v.push((flag.to_string(), make_vars.turns_on(&full_plan, flag)));
            }
        }
        v
    };
    // A target that opens the edit file reads the import modules it declares, as
    // they stand. No rule names them as something the target is made from, so
    // they are not the target's to make or to bring up to date: EFO's
    // `allocate-definitive-ids`, which needs the edit file and nothing else,
    // rewrites it without fetching a mirror, and where a module is not on disk
    // the step that opens the edit file fails for want of it. That is so of a run
    // asked to rebuild the imports too: it rebuilds what its goals need of them.
    //
    // `IMP=false` / `--keep imports` is the caller pinning the imports group for
    // THIS run, and a switch the configuration leaves off pins its group in every
    // run that does not turn it on. It has to travel with the other run inputs,
    // because the entry points that mean "rebuild the imports" would otherwise
    // overrule it.
    let imports_pinned = matches!(imports, Some(ImportsMode::Cached))
        || options.keep.iter().any(|g| g == "imports")
        || (imports_left_off && matches!(imports_mode, ImportsMode::Cached));
    let imports_kept = imports.is_none() && options.keeps("imports");
    let mirrors_kept = options.keeps("mirrors");
    let mirrors_pinned = mir == Some(false)
        || options.keep.iter().any(|g| g == "mirrors")
        || (mirrors_left_off && !refresh_mirrors);
    // Every OTHER group the plan declares — `patterns`, and the ones a repository
    // invented, like UBERON's `bridges` — that this run KEEPS. `mirrors` and
    // `imports` are above; they steer the import machinery as well as the pins,
    // so they keep their own fields rather than becoming names in a list.
    //
    // Read off the same resolution the branch selection uses, so a switch cannot
    // pick one branch and pin under the other.
    let kept_groups = |plan: &Plan| -> Vec<String> {
        plan.refresh_groups
            .iter()
            .filter(|g| !["mirrors", "imports"].contains(&g.name.as_str()))
            .filter(|g| {
                !g.targets.is_empty() && switches.iter().any(|(f, on)| *f == g.flag && !on)
            })
            .map(|g| g.name.clone())
            .collect()
    };
    let assume_new: Vec<String> =
        args.assume_new.iter().map(|file| file.trim_start_matches("./").to_string()).collect();
    let as_this_run_builds = |plan: Plan| -> Result<Plan> {
        let mut plan = spec::bind_switches(plan, &switches);
        plan.replace_only_what_the_environment_has(&|name| parameter_in_environment(name).is_some(), &|name| {
            make_vars.all.iter().any(|(named, _)| named == name)
        });
        let ruleless = crate::build::ruleless(&plan, mirrors_pinned, mirrors_kept, imports_pinned, imports_kept, &kept_groups(&plan));
        // A run asked for nothing is asked for what the plan names.
        let asked_for = if goals.is_empty() { plan.default_targets.clone() } else { goals.clone() };
        crate::plan::stems::choose_for_the_files(&mut plan, &repo.dir, ruleless, &asked_for)?;
        build::assume_new(&mut plan, &assume_new, &repo.dir, &repo.root);
        Ok(plan)
    };
    let mut full_plan = as_this_run_builds(full_plan)?;
    if !(args.plan_only || args.list_targets || args.list_files) {
        let asked_for = if goals.is_empty() { &full_plan.default_targets } else { &goals };
        if let Some(why) = spec::refused_by_a_value(&full_plan, asked_for) {
            bail!("{why}");
        }
    }
    // Where the lines of a recipe part is said for a run that goes on past one that
    // fails. What a run builds from no longer has it.
    if !args.plan_only {
        crate::plan::lines::settle(&mut full_plan, ignore_errors && !dry_run);
    }
    let kept_groups = kept_groups(&full_plan);

    if args.list_targets || args.list_files {
        let ruleless = crate::build::ruleless(&full_plan, mirrors_pinned, mirrors_kept, imports_pinned, imports_kept, &kept_groups);
        let mut names: Vec<String> = stated_targets(&repo, &full_plan, ruleless)?
            .into_iter()
            .filter(|a| !args.list_files || full_plan.writes_target(a))
            .map(|a| a.target.clone())
            .chain(pattern_product_targets(&full_plan))
            .chain(full_plan.merged_import.clone())
            .chain(mirror_targets(&repo, &full_plan, mirrors_pinned))
            // A pattern target is a target for every name of its shape, and so
            // is no one file.
            .chain(full_plan.pattern_targets.iter().filter(|_| !args.list_files).map(|p| p.target.clone()))
            .filter(|name| !args.list_files || full_plan.names_a_file(name))
            .collect();
        names.sort();
        names.dedup();
        for n in names {
            println!("{n}");
        }
        return Ok(None);
    }


    // Selected targets = positional targets plus any `--artefact` flags. No
    // targets means the plan's `default_targets`, resolved HERE, before anything
    // branches — so a bare `owlmake`, a bare `owlmake make` and
    // `owlmake <those targets>` are literally the same code path. What the
    // default means was decided at plan time (EFO's `all` ends in `qc`); nothing
    // downstream re-derives it.
    // `test` on a repo whose QC target is spelled `qc` (EFO) means that one.
    let named = |t: &String| {
        if t == "test" && !plan_target(&full_plan, "test") && plan_target(&full_plan, "qc") {
            "qc".to_string()
        } else {
            t.clone()
        }
    };
    let mut selection: Vec<String> =
        targets.iter().chain(args.artefacts.iter()).map(named).collect();
    let defaulted = selection.is_empty();
    if defaulted {
        selection = full_plan.default_targets.clone();
        // A plan is said whole, whatever a bare build of it makes.
        if selection.is_empty() && !args.plan_only {
            bail!(
                "this plan names no default targets and none were given\navailable targets: {}",
                known_targets(&repo, &full_plan)?
            );
        }
    }
    // Each goal goes into the selection as the run builds it ([`splice`]), so
    // every index of `selection` is covered by exactly one phase below. Nothing is
    // copied to the repository root but by a recipe that says so: a build leaves what
    // it makes where it makes it.
    //
    // Recipes that give each other variables run in the order the goals reach them: a
    // target the plan defines is then made as its own rule says, with what it needs in
    // the order it lists it, the release artefacts among it.
    let reached: Vec<String> =
        selection.iter().map(|t| target_named(&full_plan, t).unwrap_or_else(|| t.clone())).collect();
    let one_by_one = full_plan.passes_variables(&reached);
    let selection: Vec<Goal> = {
        let mut spliced = Vec::with_capacity(selection.len());
        for t in &selection {
            if let Some(target) = target_named(&full_plan, t).filter(|_| one_by_one) {
                spliced.push(Goal::Target(target));
                continue;
            }
            splice(&repo, &full_plan, t, None, &mut spliced, &mut Vec::new())?;
        }
        spliced
    };

    // A target the plan names and has no rule for under this run's switches is
    // the file of its name, where there is one: `extra.txt`, with its only rule
    // inside `ifeq ($(X),true)` and `X` off.
    let stands = |t: &str| {
        full_plan.artefacts.iter().chain(&full_plan.prerequisites).any(|a| a.target == t && a.missing_rule)
            && repo.dir.join(t).exists()
    };
    // A goal that is neither a target nor a file fails when its turn comes: what
    // is named before it is built, as is what comes after it under `-k`. One
    // owlmake does not run is refused before anything is. There is nothing to be
    // done for a phony name with no rule, as for a file, there or not, that the run takes
    // as new (`-W FILE`).
    let taken_as_new = |t: &str| assume_new.iter().any(|file| file == t.trim_start_matches("./"));
    let is_file = |t: &String| {
        files_are_goals
            && targets.contains(t)
            && (repo.dir.join(t).exists() || is_a_name_alone(&full_plan, t) || taken_as_new(t))
    };
    let kinds: Vec<(String, Kind)> = selection
        .iter()
        .map(|g| match g {
            Goal::Target(t) => match classify(&full_plan, t) {
                Kind::Artefact if one_by_one && plan_target(&full_plan, t) => (t.clone(), Kind::Recipe),
                Kind::Unknown if defaulted || is_file(t) || stands(t) => (t.clone(), Kind::Source),
                kind => (t.clone(), kind),
            },
            Goal::StepsOf(t, after) => (t.clone(), Kind::Steps { after: after.clone() }),
            Goal::File(t, by) => (t.clone(), Kind::File { needed_by: by.clone() }),
        })
        .collect();
    for (t, kind) in &kinds {
        match kind {
            // There is no plan of what nothing makes.
            Kind::Unknown if args.plan_only => bail!(
                "{}\navailable targets: {}",
                build::without_a_rule(t, None),
                known_targets(&repo, &full_plan)?
            ),
            // That a bare build fails for want of one is for that build to say.
            Kind::File { needed_by } if args.plan_only && !defaulted => {
                return Err(build::without_a_rule(t, Some(needed_by)))
            }
            Kind::Unsupported(why) => {
                bail!("`{t}` is an ODK-infrastructure target owlmake does not run ({why})")
            }
            _ => {}
        }
    }

    if args.plan_only {
        let artefacts: Vec<String> =
            kinds.iter().filter(|(_, k)| matches!(k, Kind::Artefact)).map(|(t, _)| t.clone()).collect();
        let plan = if selection.is_empty() || (artefacts.is_empty() && !kinds.is_empty()) {
            full_plan
        } else {
            as_this_run_builds(plan_of_artefacts(&repo, &artefacts, &given, &make_vars)?)?
        };
        println!("{plan}");
        for (t, kind) in &kinds {
            match kind {
                Kind::Artefact | Kind::Source | Kind::File { .. } => {}
                Kind::Steps { .. } => status!("make: `{t}` would run its own steps once what it needs is made"),
                _ => status!("make: `{t}` would run as a non-artefact target"),
            }
        }
        return Ok(None);
    }
    // The resolved build-mode switches are NOT published to the process
    // environment. An environment variable that changes what a build produces is a
    // bypass channel around the plan, and a value re-derived for the environment
    // can disagree with the one owlmake acted on — `imports_mode` ignores `MIR`
    // when `IMP` is given, so `IMP=true MIR=false` would advertise `MIR=true` while
    // owlmake pins the mirrors. A script that needs the value gets it as an
    // explicit `VAR=value` on the command line, which `run_env` carries to the
    // spawn.
    // `--rebuild`/`--keep` name groups the PLAN declares. Asking to rebuild a
    // group the plan does not have is a hard error — it is a request the plan
    // cannot satisfy — unless it is one of the standard build's, which a
    // repository with nothing in it has all the same: `--rebuild imports` is
    // `IMP=true` where nothing is imported. That is a no-op with a note, and so is
    // asking to KEEP any group: preserving something the plan cannot rebuild is
    // trivially satisfied, and refusing it would break `MIR=false` on a repo that
    // declares no such group at all. Membership says what CAN be re-fetched, the
    // default says whether an ordinary build DOES.
    for g in &args.rebuild {
        if full_plan.refresh_groups.iter().any(|r| &r.name == g) {
            continue;
        }
        if crate::plan::STANDARD_SWITCHES.iter().any(|flag| crate::plan::switch_group_name(flag) == *g) {
            status!("make: nothing named `{g}` in this plan to rebuild");
        } else {
            bail!(
                "this plan declares no `{g}` group to rebuild\navailable groups: {}",
                if full_plan.refresh_groups.is_empty() {
                    "(none)".to_string()
                } else {
                    full_plan.refresh_groups.iter().map(|r| r.name.clone()).collect::<Vec<_>>().join(", ")
                }
            );
        }
    }
    for g in &args.keep {
        if !full_plan.refresh_groups.iter().any(|r| &r.name == g) {
            status!("make: nothing named `{g}` in this plan to keep");
        }
    }
    // A group whose switch the run turns off has no rule to run again.
    let rebuild: Vec<String> = full_plan
        .refresh_groups
        .iter()
        .filter(|g| options.rebuilds(&g.name))
        .filter(|g| !switches.iter().any(|(flag, on)| *flag == g.flag && !on))
        .map(|g| g.name.clone())
        .collect();

    for g in &kept_groups {
        status!("make: keeping the `{g}` group — its targets are used as they stand");
    }

    let output_dir = args.output_dir.clone().unwrap_or_else(|| repo.dir.clone());
    // A directory the run would write nothing in is one the caller waits for in
    // vain, so the run is refused before it makes anything. A goal that nothing
    // makes is an error of its own, named when its turn comes.
    if args.output_dir.is_some()
        && !kinds.iter().any(|(_, kind)| matches!(kind, Kind::Artefact | Kind::Unknown))
        && !build::is_same_entry(&output_dir, &repo.dir)
    {
        bail!(
            "`--output-dir {}` is where a run writes the release targets it makes, and {}: nothing would be written \
             there. Every other target is written where its own steps write it",
            output_dir.display(),
            if full_plan.artefacts.is_empty() {
                "this build has none"
            } else if one_by_one {
                "this run makes each as its own rule says, since its recipes give each other variables"
            } else {
                "this run makes none"
            }
        );
    }
    let build_dirs: &[&Path] = if dry_run { &[] } else { &[&output_dir, &repo.dir] };
    let _run_dirs = crate::build::RunDirs::begin(build_dirs);
    if !dry_run {
        build::unfinished::watch();
    }

    // One selection, run in three phases so the repo's declared order is kept
    // while the release artefacts still share a single merge/reason pipeline:
    //   1. non-artefact targets that PRECEDE the first artefact;
    //   2. every artefact, together;
    //   3. everything after it.
    // A plan whose `default_targets` end in a QC target therefore runs the release
    // and then the QC, in that order, which is what the repo asked for.
    let artefacts: Vec<String> =
        kinds.iter().filter(|(_, k)| matches!(k, Kind::Artefact)).map(|(t, _)| t.clone()).collect();

    if !dry_run {
        build::refuse_shell(&full_plan, &make_vars.env)?;
    }
    // This run's inputs, shared by every phase: a non-artefact target has to see
    // `-B` and the `VAR=value` assignments exactly as the artefact path does.
    let run_opts = ExecOpts {
        imports_mode,
        patterns_mode,
        refresh_mirrors,
        imports_pinned,
        imports_kept,
        imports_off: switches.iter().any(|(flag, on)| flag == "IMP" && !on),
        mirrors_pinned,
        mirrors_kept,
        kept_groups,
        output_dir: output_dir.clone(),
        run_env: make_vars.env.clone(),
        always_make,
        dry_run,
        keep_going,
        ignore_errors,
        jobs: if one_by_one { 1 } else { args.jobs },
        assume_new: assume_new.clone(),
        asked_for: goals.clone(),
        goals: artefacts.clone(),
        rebuild,
    };
    // A run that builds nothing takes each target it has said the recipe of for made.
    let there = |t: &str| {
        let path = repo.dir.join(t);
        path.exists() || repo.pretended.made(&path).is_some()
    };
    let run_one = |t: &str, kind: &Kind, repo: &OdkRepo, plan: &Plan| -> Result<()> {
        match kind {
            Kind::Artefact => Ok(()), // phase 2
            Kind::AllImports => build::build_all_imports(repo, plan, &run_opts),
            Kind::Patterns => {
                if !build::build_pattern_product(repo, plan, t, &run_opts)? {
                    status!("make: no DOSDP patterns configured");
                }
                Ok(())
            }
            Kind::Mirror(id) => build::refresh_one_mirror(repo, plan, t, id, &run_opts),
            Kind::ImportModule(id) => build::build_import_module(repo, plan, id, &run_opts),
            Kind::Recipe => build::run_target_recipe(repo, plan, t, &run_opts),
            Kind::Steps { .. } => build::run_target_steps(repo, plan, t, &run_opts),
            Kind::Source if there(t) || is_a_name_alone(&full_plan, t) || taken_as_new(t) => {
                if !defaulted {
                    status!("make: nothing to be done for `{t}`");
                }
                Ok(())
            }
            Kind::Source if defaulted => bail!("no rule to make target `{t}`, needed by the default build"),
            Kind::Source => Err(build::without_a_rule(t, None)),
            // It may be there by now, where an earlier goal wrote it.
            Kind::File { needed_by } => match there(t) {
                true => Ok(()),
                false => Err(build::without_a_rule(t, Some(needed_by))),
            },
            Kind::Unknown if is_file(&t.to_string()) => {
                status!("make: nothing to be done for `{t}`");
                Ok(())
            }
            Kind::Unknown => Err(build::without_a_rule(t, None)),
            Kind::Unsupported(_) => unreachable!(),
        }
    };

    // The first that fails ends the run, a check like any other: what comes after it is
    // not made, unless the run keeps going (`-k`), which exits non-zero at the end. A
    // repository with one failing check (HPO: `hp_error`, `fastobo`; OBA:
    // `check_children_oba`) has its release built under `-k`.
    let mut failures: Vec<String> = Vec::new();
    // A file that is there before anything is built is not one the build made on
    // its way to something else, whatever the plan says of its name.
    let there_before: Vec<String> =
        full_plan.transient_targets.iter().filter(|t| repo.dir.join(t).exists()).cloned().collect();
    // The artefacts of a batch that failed before the pipeline reached any one
    // of them: none of them is made.
    let mut unmade: Vec<String> = Vec::new();

    // The goals run in the order given. A defaulted build builds every artefact
    // together where the first one stands, so the release artefacts share one
    // merge/reason pipeline; named goals build each unbroken run of artefacts
    // together, and what comes between them runs between them — the order a
    // caller lists its goals in is part of what it asked for.
    let mut artefact_err: Option<anyhow::Error> = None;
    // What ended the run before its last goal, where artefacts were being made.
    let mut ended_by: Option<anyhow::Error> = None;
    let mut defaulted_built = false;
    // The goals that are neither targets nor files, each with what is said of it.
    let mut no_targets: Vec<(&String, String)> = Vec::new();
    // A default goal that names every artefact is built as the release, from the
    // whole plan. One that names part of it is built as those targets are when
    // named.
    let whole_release = defaulted
        && full_plan
            .artefacts
            .iter()
            .filter(|a| !a.missing_rule)
            .all(|a| kinds.iter().any(|(t, _)| *t == a.target));
    let mut i = 0usize;
    while i < kinds.len() {
        let (t, kind) = &kinds[i];
        if !matches!(kind, Kind::Artefact) {
            i += 1;
            // Steps whose prerequisites were not all made do not run. One left half made
            // keeps those of one target alone from it.
            if let Kind::Steps { after } = kind {
                let failed = repo.failed.lock().unwrap().clone();
                if let Some(bad) = after.iter().find(|n| match repo.claims.fails_with(n) {
                    Some(with_it) => with_it.as_deref() == Some(t.as_str()),
                    None => failures.contains(*n) || unmade.contains(*n) || failed.contains(*n),
                }) {
                    status!("make: *** [{t}] not remade because of errors: `{bad}` failed in this run");
                    continue;
                }
            }
            if let Err(e) = run_one(t, kind, &repo, &full_plan) {
                status!("make: [FAIL] {t}: {e:#}");
                if matches!(kind, Kind::Unknown) && no_targets.is_empty() {
                    status!("make: available targets: {}", known_targets(&repo, &full_plan)?);
                }
                if matches!(kind, Kind::Unknown | Kind::File { .. }) {
                    no_targets.push((t, format!("{e:#}")));
                }
                failures.push(t.to_string());
                if !keep_going {
                    if i < kinds.len() {
                        status!("make: stopping here: what comes after it is not made (`-k` goes on)");
                    }
                    break;
                }
            }
            continue;
        }
        let batch: Vec<String> = if defaulted {
            i += 1;
            if defaulted_built {
                continue;
            }
            defaulted_built = true;
            artefacts.clone()
        } else {
            let run: Vec<String> = kinds[i..]
                .iter()
                .take_while(|(_, k)| matches!(k, Kind::Artefact))
                .map(|(t, _)| t.clone())
                .collect();
            i += run.len();
            run
        };
        // A build of the whole release hands `build_plan` the FULL plan; a subset
        // gets a subset plan. Partial replay of a full artefact set rewrites
        // artefacts the full plan produces, at the wrong sizes.
        let batch_opts = ExecOpts { goals: batch.clone(), ..run_opts.clone() };
        let r = if whole_release {
            build_plan(&repo, &full_plan, &batch_opts)
        } else {
            let mut plan = as_this_run_builds(plan_of_artefacts(&repo, &batch, &given, &make_vars)?)?;
            crate::plan::lines::settle(&mut plan, ignore_errors && !dry_run);
            build_plan(&repo, &plan, &batch_opts)
        };
        // Under `-k` an artefact failure is reported and the targets AFTER the
        // artefacts still run: they are separate targets, and the ones that do
        // not depend on the failed artefact are buildable.
        match r {
            Ok(()) => {}
            Err(e) if keep_going => {
                status!("make: [FAIL] {e:#}");
                let failed = repo.failed.lock().unwrap();
                if !batch.iter().any(|a| failed.contains(a) || repo.claims.fails_with(a).is_some()) {
                    unmade.extend(batch.iter().cloned());
                }
                artefact_err = Some(e);
            }
            Err(e) => {
                ended_by = Some(e);
                break;
            }
        }
    }
    // A target left half made fails the run, whether or not another fails with it.
    if failures.is_empty() && artefact_err.is_none() {
        failures = repo.claims.half_made();
    }
    // Whatever this run wrote on its way to something else and does not keep —
    // excluding the targets the caller named, which are goals rather than
    // intermediates however the plan classifies them. What a goal needs is none:
    // `all: out.txt` keeps no `out.txt` the build says it removes. A build that failed
    // removes them too.
    build::sweep_transients(&repo, &full_plan, &goals, &there_before, keep_going, dry_run);
    if let Some(e) = ended_by {
        return Err(e);
    }
    if !failures.is_empty() || artefact_err.is_some() {
        let mut parts: Vec<String> = Vec::new();
        if let Some(e) = &artefact_err {
            parts.push(format!("{e:#}"));
        }
        failures.retain(|t| !no_targets.iter().any(|(none, _)| *none == t));
        if !failures.is_empty() {
            parts.push(format!("{} target(s) failed: {}", failures.len(), failures.join(", ")));
        }
        parts.extend(no_targets.into_iter().map(|(_, said)| said));
        bail!("{}", parts.join("; "));
    }
    Ok(None)
}

// --- Curated build commands -----------------------------------------------
//
// Each is `om make <target>` under a name of its own, and runs as exactly that:
// one path decides what a switch means, what the plan's groups default to and
// how a target is dispatched, so `om test IMP=false` and `om make test IMP=false`
// cannot come to differ.

/// Run `target` as `om make <target> <assignments…>` would.
fn make_target(
    repo: &std::path::Path,
    target: &str,
    assignments: &[String],
    common: &crate::cmd::CommonArgs,
    configure: impl FnOnce(&mut Args),
) -> Result<()> {
    let (targets, _) = partition_make_args(assignments)?;
    if let Some(t) = targets.first() {
        bail!(
            "`{t}` is not a `VAR=value` assignment, and this command builds `{target}` only: \
             name other targets with `om make {target} {t}`"
        );
    }
    let mut args = Args {
        version: None,
        targets: std::iter::once(target.to_string()).chain(assignments.iter().cloned()).collect(),
        always_make: false,
        build_files: Vec::new(),
        keep_going: false,
        stop: false,
        ignore_errors: false,
        dry_run: false,
        jobs: 1,
        assume_new: Vec::new(),
        repo: repo.to_path_buf(),
        rebuild: Vec::new(),
        keep: Vec::new(),
        list_targets: false,
        list_files: false,
        plan_only: false,
        plan_format: "yaml".to_string(),
        regenerate: false,
        imports: None,
        patterns: "regenerate".to_string(),
        output_dir: None,
        artefacts: Vec::new(),
        reporting: Vec::new(),
        common: common.clone(),
    };
    configure(&mut args);
    build_what_is_asked(&args, false).map(|_| ())
}

/// `prepare-release`: `om make prepare_release`.
pub fn prepare_release(a: &TargetArgs) -> Result<()> {
    make_target(&a.repo, "prepare_release", &a.assignments, &a.common, |args| {
        args.imports = Some(a.imports.clone());
        args.patterns = a.patterns.clone();
        args.output_dir = a.output_dir.clone();
    })
}

/// `refresh-imports`: rebuild import modules from upstream (native).
pub fn refresh_imports(a: &RefreshArgs) -> Result<()> {
    let target = if a.exclude_large { "refresh-imports-excluding-large" } else { "refresh-imports" };
    make_target(&a.repo, target, &a.assignments, &a.common, |_| {})
}

/// `all-imports`: rebuild every individual import module from upstream.
pub fn all_imports(a: &RepoArgs) -> Result<()> {
    make_target(&a.repo, "all_imports", &a.assignments, &a.common, |_| {})
}

/// `update-repo`: bring the repository's files into step with its options. It is what the
/// target `update_repo` runs, and builds nothing.
#[cfg(not(target_arch = "wasm32"))]
pub fn update_repo(a: &RepoArgs) -> Result<()> {
    let (targets, _) = partition_make_args(&a.assignments)?;
    if let Some(t) = targets.first() {
        bail!("`{t}` is not a `VAR=value` assignment, and this command builds nothing");
    }
    crate::odk::update::update_repo(&OdkRepo::load(&a.repo)?)
}

#[cfg(target_arch = "wasm32")]
pub fn update_repo(_: &RepoArgs) -> Result<()> {
    bail!("`update-repo` rewrites a repository's files, which the wasm build has none of")
}

/// `test`: run the repository's own QC target, from the plan.
///
/// There is no built-in QC pipeline: whatever the repo declares under this name
/// is what runs. The checks those recipes ask for are `om report`, `om reason`
/// and `om verify`, so a QC run needs nothing beyond the `om` binary itself.
pub fn test(a: &RepoArgs) -> Result<()> {
    make_target(&a.repo, "test", &a.assignments, &a.common, |_| {})
}

// --- helpers --------------------------------------------------------------

/// What to do about the plan file when the repo has a build configuration the
/// plan is generated from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlanWrite {
    /// Write nothing. A plan file the repository already holds is checked
    /// against what ingest produces, and the build fails if it differs. The
    /// default for every build.
    Check,
    /// Write the plan file with what ingest produces (`--regenerate`).
    Regenerate,
}

/// The repository a build runs from, and its full plan.
///
/// A repository that keeps a plan file is built from that file. Where its build
/// configuration is still in the tree, the file is first checked against what
/// the configuration generates, and the build fails if they differ; under
/// [`PlanWrite::Regenerate`] the file is written from the configuration instead,
/// which a repository with no configuration refuses: its file is the build, and
/// there is nothing to write it from.
/// Either way the build that follows, `--plan-only` and `--list-targets` read
/// the repository resolved from the file, as it is resolved once the
/// configuration is gone. The configuration is the build only where no plan file
/// is kept.
///
/// The plan that comes back is this run's ([`bind_run_inputs`]), with a target
/// for each of `goals` that only a pattern target builds ([`add_pattern_goals`]).
fn obtain_plan(
    repo: OdkRepo,
    format: spec::PlanFormat,
    write: PlanWrite,
    run: &MakeVars,
    goals: &[String],
) -> Result<(OdkRepo, Plan)> {
    let given = |name: &str, parameter: &crate::plan::Parameter| run_value(name, parameter, run).0;
    let (repo, mut plan) = if repo.built_from_file() {
        if write == PlanWrite::Regenerate {
            bail!(
                "`--regenerate` writes the plan file from the build configuration, and {} has none: \
                 it is built from its plan file alone, which is changed by editing it",
                repo.root.display()
            );
        }
        let plan = repo.plan_for(&[], &given)?;
        (repo, plan)
    } else {
        match regen_plan(&repo, format, write)? {
            Kept::None(rules) => {
                let plan = repo.plan_from(&rules, &given)?;
                (repo, plan)
            }
            Kept::File(path) => {
                status!(
                    "make: building from the plan file {}, which the build configuration generates",
                    path.display()
                );
                let repo = OdkRepo::from_plan_file(&path)?;
                let plan = repo.plan_for(&[], &given)?;
                (repo, plan)
            }
        }
    };
    plan = spec::name_targets(&plan, &|name| value_given(&plan, run, name), &repo.dir)?.unwrap_or(plan);
    pattern_targets_of_the_run(&mut plan, run);
    add_pattern_goals(&repo, &mut plan, goals)?;
    let plan = bind_run_inputs(&repo, plan, run)?;
    Ok((repo, plan))
}

/// Which plan a repository with a build configuration is built from.
enum Kept {
    /// No plan file is kept: the plan is the one these rules of the configuration give.
    None(crate::odk::WorkedOut),
    /// The plan file at this path, which describes the configuration's build:
    /// it was checked against what the configuration generates, or written
    /// from it.
    File(std::path::PathBuf),
}

/// Add to `plan` what builds each of `goals` that it names nowhere else and
/// that is of the shape of one of its pattern targets: the target made for the
/// name, and the intermediates it is built from ([`crate::plan::stems`]).
///
/// Done before the run's inputs are bound, so each target made here is bound
/// as every other target is.
fn add_pattern_goals(repo: &OdkRepo, plan: &mut Plan, goals: &[String]) -> Result<()> {
    for goal in goals {
        // `test` on a plan whose QC target is `qc` names that one.
        if goal == "test" && !plan_target(plan, "test") && plan_target(plan, "qc") {
            continue;
        }
        if matches!(classify(plan, goal), Kind::Unknown) {
            crate::plan::stems::add_targets_for(plan, goal, goals, &repo.dir)?;
        }
    }
    Ok(())
}

/// Make the pattern targets of `plan` what they are in this run, before a name is made
/// from any: each has the rule there is under the run's switches
/// ([`crate::plan::stems::take_switched`]), and what one looks up for a text the plan
/// has nothing for is what the run gives the variable named after that text, on its
/// command line or in its environment, as a make would read it there.
fn pattern_targets_of_the_run(plan: &mut Plan, run: &MakeVars) {
    use crate::plan::stem_values::{named_after, StemValue};
    crate::plan::stems::take_switched(plan, &|plan, flag| run.turns_on(plan, flag));
    let ways = plan.pattern_targets.iter_mut().flat_map(|target| {
        std::iter::once(&mut target.stem_values).chain(target.branches.iter_mut().map(|b| &mut b.stem_values))
    });
    let looked_up = ways.flatten().filter_map(|value| match value {
        StemValue::LookUp { values, variable, .. } => Some((values, variable)),
        _ => None,
    });
    for (values, variable) in looked_up {
        // What the command line gives stands over what the environment does.
        let given = variables_named_like(variable).into_iter().chain(run.all.iter().cloned());
        let of_a_text = given.filter_map(|(name, value)| {
            let text = named_after(variable, &name).filter(|text| !text.is_empty())?;
            (!values.contains_key(text)).then(|| (text.to_string(), value))
        });
        let new: Vec<(String, String)> = of_a_text.collect();
        values.extend(new);
    }
}

/// `plan` as this run builds it: each target is built as the cases of the
/// run's parameters call for, each parameter the plan declares has the value
/// the run gives it, in every step that refers to it, and the release version and
/// the clock are the run's. The one way a plan becomes one a build runs, so no
/// plan reaches a build with a reference nothing gave a value. A parameter's
/// value comes first, since its default may be the day or the time of the build.
///
/// Which pattern target makes each target one makes is settled after this, once
/// the switches of the run say which rules there are
/// ([`crate::plan::stems::choose_for_the_files`]): the pattern targets are bound
/// here as the targets they make are.
fn bind_run_inputs(repo: &OdkRepo, plan: Plan, run: &MakeVars) -> Result<Plan> {
    let plan = spec::name_targets(&plan, &|name| value_given(&plan, run, name), &repo.dir)?.unwrap_or(plan);
    let mut plan = spec::bind_blanks(&plan, &|name| value_given(&plan, run, name), &repo.dir)?.unwrap_or(plan);
    let gives = |name: &str| run.all.iter().any(|(given, _)| given == name);
    plan = spec::give_captures(&plan, &gives, &repo.dir)?.unwrap_or(plan);
    refuse_values_not_stated(&plan, run)?;
    pattern_targets_of_the_run(&mut plan, run);
    // A variable is what the configuration makes it under this run's switches.
    let on: std::collections::BTreeMap<String, bool> =
        plan.switches().into_iter().map(|flag| (flag.to_string(), run.turns_on(&plan, flag))).collect();
    plan.take_variables(&|flag| on.get(flag) == Some(&true));
    plan.leave_to_their_recipes(&|flag| on.get(flag) == Some(&false));
    // And it stops under those its lines stop it under.
    plan.stops.retain(|stop| stop.under.iter().all(|(flag, value)| on.get(flag) == Some(&crate::plan::is_on(value))));
    // Where a run gives what a recipe of the build does, a default is the one it has then.
    if let Some(entry) = entry_of(&plan, &differing_assignments(&plan, &run.all)).cloned() {
        plan.parameters.values_mut().for_each(|parameter| parameter.take_default_given(&entry));
    }
    make_defaults(&mut plan, run)?;
    // Each input of every run is what its command line says, and else what its environment
    // does where the plan has it read there, but for one no run gives another value.
    let at_the_release = |plan: &Plan| {
        let (version, today) = inputs_of_the_run(plan, run);
        bind_run_version(repo, plan, version.as_deref(), today.as_deref(), run.clock.as_deref())
    };
    // The version and the day of the run, where a parameter is told by a text made of one.
    let release = release_of_the_run(repo, &plan, &at_the_release)?;
    let bound = |text: &str| {
        let text = release.iter().fold(text.to_string(), |text, (reference, value)| text.replace(reference, value));
        crate::plan::text::read(&text).into_owned()
    };
    let (mut values, named) = run_parameters(&plan, run, &bound)?;
    // An option that turns a switch off, or on, is the switch given that value: a recipe
    // that tests it (`if [ $(MIR) = true ]`) finds it so too.
    let switches = plan.switches();
    for (name, value) in values.iter_mut().filter(|(name, _)| switches.contains(name.as_str()) && !named.contains_key(name)) {
        let cached = || (name == "IMP" && run.imports_cached).then_some(false);
        let Some(on) = run.option(name).or_else(cached) else { continue };
        let said = on.to_string();
        if plan.turned_on(name, value) != on && plan.turned_on(name, &said) == on {
            *value = said;
        }
    }
    // Which recipe a target has is settled by the case of each value before
    // the value itself is given to the steps of that recipe.
    let mut plan = spec::bind_cases(plan, &values, &named, &bound);
    // A switch that decides something of other runs alone is none of this one, which may give it
    // any value.
    let without_those_of_others = |plan: &mut Plan| {
        let left: std::collections::BTreeSet<String> = plan.switches().into_iter().map(str::to_string).collect();
        plan.gating_flags.retain(|flag, _| !on.contains_key(flag) || left.contains(flag));
    };
    without_those_of_others(&mut plan);
    // What a run gives is text, whatever it reads as.
    let as_stated = |(name, value): &(String, String)| match named.contains_key(name) {
        true => (name.clone(), crate::plan::text::stated(value).into_owned()),
        false => (name.clone(), value.clone()),
    };
    let stated: Vec<(String, String)> = values.iter().map(as_stated).collect();
    let plan = spec::bind_parameters(plan, &stated, &repo.dir)?;
    let mut plan = at_the_release(&plan)?;
    // Every name a target needs is told now, but for what the name of a pattern target gives.
    let targets = plan.artefacts.iter_mut().chain(&mut plan.prerequisites);
    targets.for_each(crate::plan::one_file::settle_target);
    // A value the environment gives stands where no command line names another, and where
    // the build assigns none.
    let stands = |name: &str| !plan.assigned.contains_key(name);
    let in_environment = named.iter().filter(|(name, from)| **from == Named::InTheEnvironment && stands(name));
    let of_the_environment = in_environment.filter_map(|(name, _)| values.iter().find(|(n, _)| n == name).cloned());
    let given: Vec<(String, String)> = of_the_environment.chain(run.all.iter().cloned()).collect();
    // The values a recipe gives may be made of the version, which is now the
    // run's.
    let mut plan = bind_assigned(plan, &given)?;
    without_those_of_others(&mut plan);
    Ok(plan)
}

/// The release version and the day `run` gives `plan`, where it gives them.
fn inputs_of_the_run(plan: &Plan, run: &MakeVars) -> (Option<String>, Option<String>) {
    let of_the_environment = run.inputs_of_the_environment(plan);
    let input = |name: &str, assigned: &Option<String>| -> Option<String> {
        let in_environment = || of_the_environment.iter().find(|(n, _)| n == name).map(|(_, value)| value.clone());
        let overrides = plan.parameters.get(name).is_some_and(|parameter| parameter.overrides);
        assigned.clone().filter(|_| !overrides).or_else(in_environment)
    };
    (input("VERSION", &run.version), input("TODAY", &run.today))
}

/// What each reference to the release version and to the day is in a run of `plan`, where a
/// parameter of the plan is told by a text that holds one
/// ([`crate::plan::Parameter::is_told_by_the_release`]). `at_the_release` gives a plan those
/// of the run.
fn release_of_the_run(
    repo: &OdkRepo,
    plan: &Plan,
    at_the_release: &dyn Fn(&Plan) -> Result<Plan>,
) -> Result<Vec<(&'static str, String)>> {
    use crate::plan::{VERSION_REF, VERSION_TODAY};
    if !plan.parameters.values().any(crate::plan::Parameter::is_told_by_the_release) {
        return Ok(Vec::new());
    }
    // As the plan is bound to them, which a parameter of no plan is given here to be read back.
    const READ_BACK: &str = "the version and the day";
    let mut asked = spec::OwlmakeSpec::from_plan(plan).into_plan(&repo.dir);
    for (n, reference) in [VERSION_REF, VERSION_TODAY].into_iter().enumerate() {
        let parameter = crate::plan::Parameter { default: reference.to_string(), ..Default::default() };
        asked.parameters.insert(format!("{READ_BACK} {n}"), parameter);
    }
    let bound = at_the_release(&asked)?;
    let value = |n: usize| bound.parameters[&format!("{READ_BACK} {n}")].default.clone();
    Ok(vec![(VERSION_REF, value(0)), (VERSION_TODAY, value(1))])
}

/// The plan of the release artefacts `names` and what they are made from, for this run. The
/// names are the run's, and a plan states one that holds the version, or the day, with a
/// reference (`x_{version}.csv`): such a one is asked for as the plan states it.
fn plan_of_artefacts(
    repo: &OdkRepo,
    names: &[String],
    given: &dyn Fn(&str, &crate::plan::Parameter) -> String,
    run: &MakeVars,
) -> Result<Plan> {
    let of_the_run = |names: &[String]| bind_run_inputs(repo, repo.plan_for(names, given)?, run);
    let plan = of_the_run(names)?;
    if names.iter().all(|name| is_artefact(&plan, name)) {
        return Ok(plan);
    }
    // Each name the plan states is given to it as a parameter, to be read back as this run has it.
    const READ_BACK: &str = "the release artefact";
    let mut stated = repo.plan_for(&[], given)?;
    let targets: Vec<String> = stated.artefacts.iter().map(|a| a.target.clone()).collect();
    for (n, target) in targets.iter().enumerate() {
        let parameter = crate::plan::Parameter { default: target.clone(), ..Default::default() };
        stated.parameters.insert(format!("{READ_BACK} {n}"), parameter);
    }
    let bound = bind_run_inputs(repo, stated, run)?;
    let in_this_run = |n: usize| bound.parameters[&format!("{READ_BACK} {n}")].default.as_str();
    let as_stated = |name: &String| (0..targets.len()).find(|n| in_this_run(*n) == name).map(|n| targets[n].clone());
    of_the_run(&names.iter().map(|name| as_stated(name).unwrap_or_else(|| name.clone())).collect::<Vec<_>>())
}

/// Make each default of `plan` that refers to other parameters (`{param:MAIN_FILES} tmp.owl`)
/// of the values those have in a run whose assignments are `assigned`.
fn make_defaults(plan: &mut Plan, run: &MakeVars) -> Result<()> {
    type Parameters = std::collections::BTreeMap<String, crate::plan::Parameter>;
    fn made(name: &str, parameters: &Parameters, run: &MakeVars, within: usize) -> Result<String> {
        let Some(parameter) = parameters.get(name).filter(|_| within <= parameters.len()) else {
            bail!("the default of a parameter refers to `{name}`, which the plan declares no parameter of that has a value of its own");
        };
        match run_value(name, parameter, run) {
            (value, Some(_)) => Ok(value),
            (default, None) => crate::plan::bind_params(&default, &|of| made(of, parameters, run, within + 1)),
        }
    }
    let declared = plan.parameters.clone();
    for parameter in plan.parameters.values_mut() {
        parameter.default = crate::plan::bind_params(&parameter.default, &|of| made(of, &declared, run, 1))?;
    }
    Ok(())
}

/// What `plan` states of its variables for the cases of its parameters that `run` is of.
fn cases_of_the_run<'p>(plan: &'p Plan, run: &'p MakeVars) -> impl Iterator<Item = &'p crate::plan::AssignedCase> {
    let is_the_runs = |(of, case): &(String, crate::plan::Case)| {
        plan.parameters.get(of).is_some_and(|parameter| {
            let (value, by) = run_value(of, parameter, run);
            parameter.case(&value, by, &str::to_string) == *case
        })
    };
    plan.assigned_cases.iter().filter(move |case| case.of.cases().is_some_and(|cases| cases.iter().all(is_the_runs)))
}

/// The value `run` gives the variable `name` of `plan`: on its command line, or in its
/// environment where that gives the variable one.
fn value_given(plan: &Plan, run: &MakeVars, name: &str) -> Option<String> {
    // One that the build assigns for the runs of the cases of this one is not the environment's.
    let is_assigned = plan.assigned.contains_key(name) || cases_of_the_run(plan, run).any(|case| case.assigns(name));
    let by_environment = |p: &&crate::plan::Parameter| !p.command_line_only && !is_assigned;
    let in_environment = || {
        let parameter = plan.parameters.get(name).filter(by_environment)?;
        parameter_in_environment(name).map(|value| parameter.with_what_is_added(value))
    };
    run.gives(plan, name).map(|(value, _)| value).or_else(in_environment)
}

/// Refuse a value this run gives a switch that is not as good, to the build, as one of
/// the two the plan states it under ([`crate::plan::SwitchWords::alike`]): one the
/// configuration tells from both, or one whose text a step would hold.
fn refuse_values_not_stated(plan: &Plan, run: &MakeVars) -> Result<()> {
    for name in plan.switches() {
        let Some((value, from)) = run.gives(plan, name) else { continue };
        // One held to a default in such a run is asked for there ([`run_parameters`]).
        if cases_of_the_run(plan, run).any(|case| case.fixed.contains_key(name) || case.left_to_the_run.contains(name)) {
            continue;
        }
        let words = plan.words_of(name);
        let stated = plan.stated_values(name);
        let half = stated.iter().find(|stated| words.turned_on_by(stated) == words.turned_on_by(&value));
        // A value the plan describes the build under as one of a set is held to that
        // ([`bind_assigned`]).
        let stated_so = half.is_some_and(|half| words.alike(half, &value) || says_the_blank_of(plan, name, half, &value));
        if stated_so || is_described(plan, name, &value) {
            continue;
        }
        let named = |texts: &mut dyn Iterator<Item = &String>| {
            texts.map(|text| if text.is_empty() { "nothing".to_string() } else { format!("`{text}`") }).collect::<Vec<_>>().join(" and ")
        };
        bail!(
            "`{name}={value}`, from {from}, asks for a build this plan does not describe: the build {} with {}, and \
             the plan is written under {}.",
            match half.is_some_and(|half| words.held.contains(half)) {
                true => format!("writes the value of `{name}` into its steps, beside comparing it"),
                false => format!("compares `{name}`"),
            },
            named(&mut words.words().into_iter()),
            named(&mut stated.iter()),
        );
    }
    Ok(())
}

/// Whether `plan` describes the build of a run that gives the variable `name` this value
/// ([`Plan::recipe_assignments`]).
fn is_described(plan: &Plan, name: &str, value: &str) -> bool {
    plan.recipe_assignments.iter().any(|entry| entry.get(name).map(String::as_str) == Some(value))
}

/// Whether the steps of `plan` say what they are without the blank that `stated`, the value
/// it is written under for the switch `name`, ends with ([`crate::plan::blank_ref`]), and
/// `value` is that. Where they do not, [`Plan::assigned`] has the value with its blank.
fn says_the_blank_of(plan: &Plan, name: &str, stated: &str, value: &str) -> bool {
    let of_assigned = plan.assigned.get(name).and_then(|value| value.as_deref());
    stated != value && stated.trim_end() == value && of_assigned != Some(stated)
}

/// Resolve this run's release version against the plan's default and bind it in.
///
/// A plan is written with the version as a reference, so it is written once and
/// released on any date; a plan that is about to RUN needs the date itself. This
/// is the one place the two meet, and it runs after the plan is written — the
/// file on disk keeps the reference.
fn bind_run_version(
    repo: &OdkRepo,
    plan: &Plan,
    requested: Option<&str>,
    today: Option<&str>,
    clock: Option<&str>,
) -> Result<Plan> {
    let version = match (requested, &plan.version_file) {
        (Some(requested), _) => Some(requested.to_string()),
        // The version is what the file holds as the build starts. One that is
        // not there, or holds nothing, gives none, and it is the target that
        // uses the version that fails: the others are built without it.
        (None, Some(file)) => std::fs::read_to_string(repo.dir.join(file))
            .ok()
            .map(|text| crate::plan::file_contents(&text))
            .filter(|version| !version.is_empty()),
        // The plan's own version may be the day (`{today}`), which is this run's.
        (None, None) => Some(plan.version.clone()),
    };
    let bound = spec::bind_version(plan, version.as_deref(), today, clock, &repo.dir)?;
    // A version the run names is read from no file.
    let version_file = bound.version_file.clone().filter(|_| requested.is_none());
    Ok(Plan { version_file, ..bound })
}

/// Generate the plan from the repo's build configuration, and settle which plan
/// the build runs. A build writes nothing about the configuration into the
/// repository: a plan file exists only because `--regenerate` was asked to
/// write one (at the repo root).
///
/// A plan file the repository holds is therefore one somebody decided to keep.
/// A build does not overwrite it: it is checked against what ingest produces,
/// in either spelling, and a disagreement is an error. See
/// [`check_plan_file`] for why that has to be louder than a rewrite. A file
/// that passes is the build, as the file `--regenerate` writes is.
fn regen_plan(repo: &OdkRepo, format: spec::PlanFormat, write: PlanWrite) -> Result<Kept> {
    regen_plan_of(repo, format, write, &mut BTreeSet::new())
}

/// [`regen_plan`], where the plan files of the builds `written` are written already.
fn regen_plan_of(
    repo: &OdkRepo,
    format: spec::PlanFormat,
    write: PlanWrite,
    written: &mut BTreeSet<crate::odk::elsewhere::Build>,
) -> Result<Kept> {
    let plan_path = repo.root.join(format.file_name_for(&repo.build_files));
    let rules = repo.worked_out()?;
    rules.left_out.iter().for_each(|line| status!("{line}"));
    let full = repo.plan_from(&rules, &|_, parameter| parameter.default.clone())?;
    let spec = repo.plan_file(&full)?;
    if write == PlanWrite::Check {
        // Both spellings are checked; where both are kept they describe one
        // build, and the build runs from the YAML one, as it does once the
        // configuration is gone ([`spec::find_in`]).
        let mut kept = None;
        for format in [spec::PlanFormat::Yaml, spec::PlanFormat::Json] {
            let path = repo.root.join(format.file_name_for(&repo.build_files));
            if path.is_file() {
                check_plan_file(&path, &spec)?;
                kept.get_or_insert(path);
            }
        }
        return Ok(match kept {
            Some(path) => Kept::File(path),
            None => Kept::None(rules),
        });
    }
    spec::save(&spec, &plan_path)?;
    status!("make: regenerated {} from the build config", plan_path.display());
    // Keep an existing plan in the OTHER spelling in step. Leaving it
    // stale would make the next build fail the "both files, same build" check for
    // no reason the user did anything about.
    let other = match format {
        spec::PlanFormat::Yaml => spec::PlanFormat::Json,
        spec::PlanFormat::Json => spec::PlanFormat::Yaml,
    };
    let other = repo.root.join(other.file_name_for(&repo.build_files));
    if other.is_file() {
        spec::save(&spec, &other)?;
        status!("make: regenerated {} alongside it", other.display());
    }
    status!("make: (run `owlmake schema` for the JSON Schema to validate it against)");
    // Another build that a recipe starts has a plan file of its own in the directory it runs
    // in. One no plan can state is refused where the recipe starts it.
    written.insert(repo.as_named());
    for build in repo.builds_started(&full) {
        if written.contains(&build) {
            continue;
        }
        let its = match written.iter().find(|one| one.has_the_plan_file_of(&build)) {
            Some(one) => Err(anyhow::anyhow!("its plan file would have the name of that of the {one}")),
            None => build.load().and_then(|its| regen_plan_of(&its, format, write, written)),
        };
        if let Err(e) = its {
            status!("make: warning: a recipe starts the {build}, and no plan file states that one: {e:#}");
        }
    }
    Ok(Kept::File(plan_path))
}

/// A repository's plan file and the build configuration it was generated from
/// must describe the SAME build. This fails the build when they do not.
///
/// The plan is a pure function of the build configuration, so the two can only
/// disagree because the plan is stale. A plan file that passes is the build, the
/// same build with the configuration in the tree and without it, which is the
/// point of keeping a plan file at all; a stale one would build something the
/// configuration no longer says. Overwriting it instead would hide the same
/// thing a second way: the plan a reviewer reads would never be the plan that
/// ran, and a migration could look finished while the plan file still described
/// a different build.
///
/// Both sides are resolved under the SAME configuration — the repository's own,
/// never the caller's — so nothing a run asks for can make the plan look stale.
/// A release date is a run input, and the plan states it as a default and refers
/// to it; a build on a different day, with different switches, compares equal.
fn check_plan_file(path: &Path, fresh: &OwlmakeSpec) -> Result<()> {
    let on_disk = spec::load(path).with_context(|| {
        format!(
            "the plan file {} cannot be read, so it cannot be the build that runs \
             (rewrite it with `om make --regenerate`, or delete it)",
            path.display()
        )
    })?;
    // Compare what each plan MEANS to the build, by putting the fresh one
    // through the same write-then-read cycle the one on disk has already been
    // through. Reading spells every path one way, so a value the build
    // configuration spells another (`./mirror/x.owl`) is a NORMAL FORM once read
    // and comparing the raw in-memory forms would report a difference for it, on a
    // plan owlmake itself had just written.
    let fresh = round_trip(fresh, path)?;

    let old = serde_json::to_value(&on_disk)?;
    let new = serde_json::to_value(&fresh)?;
    if old == new {
        return Ok(());
    }

    let mut diffs = Vec::new();
    value_diffs(&old, &new, String::new(), &mut diffs, 25);
    if diffs.is_empty() {
        diffs.push("(the two differ, and no field could be named: compare the file with what `om make --plan-only` prints)".to_string());
    }
    let shown = diffs.len();
    let listing: String =
        diffs.iter().map(|d| format!("  {d}\n")).collect::<Vec<_>>().concat();
    bail!(
        "the plan file {} is not what this repository's build configuration generates.\n\n\
         {listing}{}\n\
         The plan is generated from the build configuration, so this means the plan file \
         is stale — and it is the plan that builds once the build configuration is gone. \
         Building from the generated plan while leaving the file in place would \
         make the file under review a different build from the one that ran.\n\n\
         Run `om make --regenerate` to rewrite it from the build configuration and check the \
         diff; or delete it, if this repository is not meant to keep a plan file.",
        path.display(),
        if shown == 25 { "  … (truncated)\n" } else { "" },
    )
}

/// Put a freshly generated plan through the write-then-read cycle a plan file
/// has been through, so the two can be compared in the same normal form.
///
/// The temp file sits BESIDE the real plan on purpose: the paths of a plan file are
/// from the directory its build runs in, which is told from where the file is.
fn round_trip(fresh: &OwlmakeSpec, path: &Path) -> Result<OwlmakeSpec> {
    let ext = match spec::PlanFormat::of_path(path) {
        spec::PlanFormat::Json => "json",
        spec::PlanFormat::Yaml => "yaml",
    };
    let tmp = path.with_file_name(format!(".owlmake-plan-check.{}.{ext}", std::process::id()));
    spec::save(fresh, &tmp)?;
    let loaded = spec::load(&tmp);
    let _ = std::fs::remove_file(&tmp);
    loaded.context("internal: a freshly generated plan did not read back")
}

/// Collect up to `limit` human-readable paths at which two plans differ.
/// `old` is the plan file, `new` what the build configuration generates.
fn value_diffs(
    old: &serde_json::Value,
    new: &serde_json::Value,
    at: String,
    out: &mut Vec<String>,
    limit: usize,
) {
    use serde_json::Value;
    if out.len() >= limit {
        return;
    }
    let here = |k: &str| if at.is_empty() { k.to_string() } else { format!("{at}.{k}") };
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                match (a.get(k), b.get(k)) {
                    (Some(x), Some(y)) => value_diffs(x, y, here(k), out, limit),
                    (Some(x), None) => {
                        out.push(format!("{}: the plan file has {}, the build config has no such field", here(k), brief(x)))
                    }
                    (None, Some(y)) => {
                        out.push(format!("{}: missing from the plan file (build config gives {})", here(k), brief(y)))
                    }
                    (None, None) => {}
                }
                if out.len() >= limit {
                    return;
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                value_diffs(x, y, format!("{at}[{i}]"), out, limit);
                if out.len() >= limit {
                    return;
                }
            }
        }
        // Different lengths: name the entries that moved rather than only the
        // counts. "a 14-entry list, build config gives a 16-entry list" says
        // something changed but never what, which is the one thing the reader
        // needs to judge whether the plan or the build configuration is wrong.
        (Value::Array(a), Value::Array(b)) => {
            let only = |x: &Vec<Value>, y: &Vec<Value>| -> Vec<String> {
                x.iter().filter(|v| !y.contains(v)).take(5).map(brief).collect()
            };
            let (dropped, added) = (only(a, b), only(b, a));
            out.push(format!(
                "{at}: {} entries in the plan file, {} from the build config{}{}",
                a.len(),
                b.len(),
                if dropped.is_empty() { String::new() } else { format!("; only in the plan file: {}", dropped.join(", ")) },
                if added.is_empty() { String::new() } else { format!("; only from the build config: {}", added.join(", ")) },
            ));
        }
        _ if old != new => {
            out.push(format!("{at}: the plan file has {}, build config gives {}", brief(old), brief(new)))
        }
        _ => {}
    }
}

/// A value short enough to sit in an error message.
fn brief(v: &serde_json::Value) -> String {
    let mut s = match v {
        serde_json::Value::String(s) => format!("`{s}`"),
        serde_json::Value::Array(a) => format!("a {}-entry list", a.len()),
        serde_json::Value::Object(o) => format!("{} field(s)", o.len()),
        other => other.to_string(),
    };
    if s.chars().count() > 90 {
        s = format!("{}…", s.chars().take(89).collect::<String>());
    }
    s
}

/// The names a run may always assign: the release version and the day and
/// time it stamps.
fn is_run_input(name: &str) -> bool {
    matches!(name, "TODAY" | "VERSION" | "CLOCK")
}

/// What a run gives the variables the configuration assigns, and the parameters
/// that decided part of the plan's shape, where it differs from the value the
/// plan is written under, by name. The last assignment of a
/// name is the one the run takes: its own command line's, after what the make
/// that started it handed down.
///
/// The ontology command may be named another way that is the same command to
/// every step ([`crate::plan::same_launcher`]), which differs from nothing.
fn differing_assignments(plan: &Plan, given: &[(String, String)]) -> std::collections::BTreeMap<String, String> {
    let mut last: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    for (name, value) in given {
        last.insert(name, value);
    }
    let mut out = std::collections::BTreeMap::new();
    for (name, value) in last {
        if is_run_input(name) {
            continue;
        }
        // The blank a value ends with is no part of what the plan is written under, but
        // where the plan describes the build without it as another.
        let described = is_described(plan, name, value.trim());
        let of_a_parameter = || {
            let held = |p: &&crate::plan::Parameter| p.fixed || (p.switch && described);
            let fixed = plan.parameters.get(name).filter(|p| held(p) && !states_the_half(plan, name, value));
            fixed.map(|p| Some(if described { p.default.as_str() } else { p.default.trim() }.to_string()))
        };
        // Another value of one whose own text is in what is built is that of a set of values the
        // plan describes, or of no build.
        if described && plan.switches().contains(name) && !is_a_half(plan, name, value) {
            out.insert(name.to_string(), value.trim_start().to_string());
            continue;
        }
        // Either half of a switch that a case of the parameters turns is one the plan states.
        let is_turned = |case: &crate::plan::AssignedCase| matches!(case.assigned.get(name), Some(Some(there)) if plan.selects_the_other_half(name, there));
        // The other half of a switch is no other value of a variable.
        if plan.selects_the_other_half(name, value) || (plan.assigned_cases.iter().any(is_turned) && is_a_half(plan, name, value)) {
            continue;
        }
        // One a conditional tests, where a recipe of the build gives it another value. The default
        // it has in this run is none.
        let of_a_conditional = || {
            let is_the_default = |p: &crate::plan::Parameter| !p.computed && crate::plan::same_value(&p.default, value);
            let given = !plan.parameters.get(name).is_some_and(is_the_default) && plan.recipe_assignments.iter().any(|entry| entry.contains_key(name));
            let tested = plan.tested_as_no_switch().find(|(tested, _)| given && *tested == name);
            tested.map(|(_, value)| Some(value.to_string()))
        };
        let planned = plan.assigned.get(name).cloned().or_else(of_a_parameter).or_else(of_a_conditional);
        let Some(planned) = planned else { continue };
        // Of a variable the configuration also assigns, the plan says so of a command line's
        // value by itself, or not at all.
        let of_a_command_line = |p: &crate::plan::Parameter| p.replaced_by_command_line || !plan.assigned.contains_key(name);
        if plan.parameters.get(name).is_some_and(|p| p.is_told_by_name() && of_a_command_line(p)) {
            continue;
        }
        let same = match &planned {
            _ if read_first_otherwise(plan, name, value) => false,
            Some(planned) if crate::plan::same_value(planned, value) => true,
            // A value stated with the blank it ends with is another one without it.
            Some(planned) if plan.switches().contains(name) => {
                planned.trim_end() != value && plan.words_of(name).alike(planned, value)
            }
            Some(planned) if name == crate::plan::LAUNCHER => {
                crate::plan::same_launcher(planned, value, plan.catalog_file.as_deref())
            }
            _ => false,
        };
        if !same {
            out.insert(name.to_string(), value.trim_start().to_string());
        }
    }
    out
}

/// Whether `value` is as good, for the switch `name`, as one of the two that `plan` states what is
/// built under ([`Plan::stated_values`]).
fn is_a_half(plan: &Plan, name: &str, value: &str) -> bool {
    plan.stated_values(name).iter().any(|stated| plan.words_of(name).alike(stated, value))
}

/// Whether `name` is a switch that a command line may give `value`: the plan states
/// what is built under the half that selects, wherever the configuration reads the
/// switch. That is the half it is not written under, or `value` is as good as what the
/// plan was written under where the configuration assigns the switch nothing. Where that
/// is what the switch is in all of this run's plan, its other half is stated nowhere.
fn states_the_half(plan: &Plan, name: &str, value: &str) -> bool {
    let default = plan.parameters.get(name).map_or("", |parameter| parameter.default.as_str());
    let written = plan.written_on(name);
    let assigned_nowhere = written == Some(plan.turned_on(name, default));
    plan.switches().contains(name)
        && ((!assigned_nowhere && written.is_some_and(|on| on != plan.turned_on(name, value)))
            || plan.words_of(name).alike(default, value))
}

/// Whether the configuration reads `name` where it does not assign it, and part of
/// the plan was decided there under something other than `value`.
fn read_first_otherwise(plan: &Plan, name: &str, value: &str) -> bool {
    let otherwise = |p: &crate::plan::Parameter| p.fixed && (p.computed || crate::plan::is_another_value(&p.default, value));
    plan.parameters.get(name).is_some_and(otherwise)
}

/// The entry of [`Plan::recipe_assignments`] that a run is under whose values for the variables
/// the plan holds at one are `differing`, where those are not the plan's: the one it gives all
/// of, and of several the one that says the most.
fn entry_of<'p>(
    plan: &'p Plan,
    differing: &std::collections::BTreeMap<String, String>,
) -> Option<&'p std::collections::BTreeMap<String, String>> {
    let is_given = |entry: &&std::collections::BTreeMap<String, String>| {
        entry.iter().all(|(name, value)| differing.get(name) == Some(value))
    };
    plan.recipe_assignments.iter().filter(is_given).max_by_key(|entry| entry.len())
}

/// `plan` as a run builds it under what the run gives the variables the
/// configuration assigns.
///
/// A parameter and an input of every run are given to the steps that read
/// them, a variable the build configuration assigns and only its recipes read
/// among them, and a name the build never reads reaches no step's text: each
/// process a step starts has it in its environment, as it has every
/// assignment of the run. Any other variable the configuration assigns is held
/// by the plan at one value, so a run that gives it that value changes
/// nothing: the one the plan says it has in the runs of these cases of the
/// parameters ([`Plan::assigned_cases`]). Its other values the plan describes are those a recipe of the
/// build gives a make it starts ([`Plan::recipe_assignments`]): a run whose
/// differing values are exactly one such entry builds under it, and any other
/// is refused by name.
fn bind_assigned(plan: Plan, given: &[(String, String)]) -> Result<Plan> {
    let mut plan = plan;
    let mut differing = differing_assignments(&plan, given);
    let entry = entry_of(&plan, &differing).cloned();
    // The other variables of such a run are what the configuration makes them under the entry.
    if let Some(entry) = &entry {
        plan.take_assigned(|of| of.assigned() == Some(entry));
        differing = differing_assignments(&plan, given);
    }
    if differing.is_empty() {
        return Ok(spec::bind_assignments(plan, None));
    }
    if let Some(entry) = entry.filter(|entry| *entry == differing) {
        let mut plan = spec::bind_assignments(plan, Some(&entry));
        // What the plan says of the halves of a switch the entry gives a value is of other runs.
        let is_of_others = |of: &crate::plan::BranchOf| of.switches_named().is_some_and(|flags| flags.keys().any(|flag| entry.contains_key(flag)));
        let targets = plan.artefacts.iter_mut().chain(&mut plan.prerequisites).chain(&mut plan.pattern_targets);
        targets.for_each(|a| a.branches.retain(|branch| !is_of_others(&branch.of)));
        plan.default_target_cases.retain(|goal| !is_of_others(&goal.of));
        // The build is now the one under those values.
        for (name, value) in entry {
            plan.parameters.remove(&name);
            if let Some(tested) = plan.gating_flags.get_mut(&name) {
                tested.clone_from(&value);
            }
            plan.assigned.insert(name, Some(value));
        }
        return Ok(plan);
    }
    if let Some((name, value, parameter)) =
        differing.iter().filter(|(name, _)| !plan.assigned.contains_key(*name)).find_map(|(name, value)| {
            Some((name, value, plan.parameters.get(name)?))
        })
    {
        return Err(decided_under_another(name, value, "the command line", parameter));
    }
    // Named by the first value no entry gives that variable, or else the first.
    let given_by_recipes = |name: &str| -> Vec<String> {
        let mut values: Vec<String> =
            plan.recipe_assignments.iter().filter_map(|entry| entry.get(name).cloned()).collect();
        values.sort();
        values.dedup();
        values
    };
    let (name, value) = differing
        .iter()
        .find(|(name, value)| !given_by_recipes(name).contains(value))
        .or_else(|| differing.iter().next())
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .expect("a differing value");
    let value_of = |value: &str| if value.is_empty() { "no value".to_string() } else { format!("the value `{value}`") };
    // A variable read where it is not assigned — before its assignment, or under
    // a switch that leaves the assignment out — has two values, and a command
    // line gives it one.
    if let Some(parameter) = plan.parameters.get(name).filter(|parameter| parameter.fixed) {
        let assigned = plan.assigned.get(name).cloned().flatten();
        if parameter.computed {
            bail!(
                "`{name}={value}` asks for a build this plan does not describe: a line reads `{name}` above the last that \
                 gives it a value, and has another there. The plan is written under both, and a command line gives the \
                 one value in both places."
            );
        }
        if assigned.as_deref().map(str::trim) != Some(parameter.default.trim()) {
            bail!(
                "`{name}={value}` asks for a build this plan does not describe: the build reads `{name}` where it \
                 does not assign it, and there it has {}, and where it does, and there it has {}. The plan is written \
                 under both, and a command line gives the one value in both places.",
                value_of(&parameter.default),
                assigned.as_deref().map_or("a value it works out as it runs".to_string(), value_of),
            );
        }
    }
    let written = plan
        .assigned
        .get(name)
        .map_or_else(|| plan.gating_flags.get(name).map(String::as_str), |value| value.as_deref())
        .map(value_of);
    let others = given_by_recipes(name);
    let besides = match (others.is_empty(), others.contains(&value.to_string())) {
        (true, _) => String::new(),
        (false, false) => format!(
            ", and under {} that a recipe of the build gives it",
            others.iter().map(|v| format!("`{v}`")).collect::<Vec<_>>().join(", ")
        ),
        (false, true) => format!(
            ", and under `{value}` only with what a recipe of the build gives the other variables beside it: {}",
            plan.recipe_assignments
                .iter()
                .filter(|entry| entry.get(name).map(String::as_str) == Some(value))
                .map(|entry| entry.iter().map(|(n, v)| format!("`{n}={v}`")).collect::<Vec<_>>().join(" "))
                .collect::<Vec<_>>()
                .join("; ")
        ),
    };
    // One that a conditional gives its value has it for the parameters of this run.
    let by_case = plan.assigned_cases.iter().any(|case| case.assigned.contains_key(name));
    let there = if by_case { " under what else this run gives" } else { "" };
    let Some(written) = written else {
        bail!(
            "`{name}={value}` asks for a build this plan does not describe: the build gives `{name}` a value it works \
             out as it runs{there}, which no command line gives, and the plan is written under that{besides}."
        );
    };
    bail!(
        "`{name}={value}` asks for a build this plan does not describe: the build gives `{name}` \
         {written}{there}, and the plan is written under that{besides}. A run may name `{name}` with {} \
         and no other.{}",
        if others.is_empty() { "that value" } else { "those values" },
        if name == crate::plan::LAUNCHER {
            " The ontology command may also be named with other logging options, or with the \
             plan's own catalog."
        } else {
            ""
        },
    )
}

/// The value a run whose assignments are `assigned` gives the parameter `name`, and
/// where it names one: on its command line, else in its environment. One it names
/// nowhere has its default.
fn run_value(
    name: &str,
    parameter: &crate::plan::Parameter,
    run: &MakeVars,
) -> (String, Option<Named>) {
    if crate::plan::asked::is_asked(name) {
        let on_the_command_line = |name: &str| run.all.iter().any(|(given, _)| given == name).then_some(Named::OnTheCommandLine);
        let given = |name: &str| on_the_command_line(name).or_else(|| parameter_in_environment(name).map(|_| Named::InTheEnvironment));
        let asked = crate::plan::asked::value(name, &run.goals, &given);
        let by = asked.is_some().then_some(Named::OnTheCommandLine);
        return (asked.unwrap_or_else(|| parameter.default.clone()), by);
    }
    let named = run.all.iter().rev().find(|(n, _)| n == name && !parameter.overrides);
    if let Some((_, value)) = named {
        return (value.clone(), Some(Named::OnTheCommandLine));
    }
    let environment = !parameter.command_line_only && !parameter.overrides;
    match environment.then(|| parameter_in_environment(name)).flatten() {
        Some(value) => (parameter.with_what_is_added(value), Some(Named::InTheEnvironment)),
        None => (parameter.default.clone(), None),
    }
}

/// The refusal of a run whose `value` for the parameter `name` is none the plan
/// describes the build under.
fn decided_under_another(name: &str, value: &str, from: &str, parameter: &crate::plan::Parameter) -> anyhow::Error {
    anyhow::anyhow!(
        "`{name}={value}`, from {from}, asks for a build this plan does not describe: the plan \
         was written with `{name}` {}, and part of its shape was decided under that.",
        match parameter.default.as_str() {
            _ if parameter.computed => "as the value the build works out for it".to_string(),
            crate::plan::VERSION_CLOCK => "as the day the build runs".to_string(),
            "" => "unset".to_string(),
            default => format!("as `{default}`"),
        },
    )
}

/// The value this run gives each parameter the plan declares: the one named on
/// the command line, else the one the run's environment holds, else the
/// parameter's default. A parameter the build gives its default itself takes
/// no value from the environment ([`crate::plan::Parameter::command_line_only`]), and one
/// no run gives another value has its default ([`crate::plan::Parameter::overrides`]).
/// With them come the parameters the run names a value for, each with where.
///
/// A parameter the plan's shape was decided under describes the build under
/// its default, and under each value a recipe of the build gives it
/// ([`Plan::recipe_assignments`]). A run that gives it another value is refused:
/// here, but for one named on the command line that such an entry may hold,
/// which [`bind_assigned`] decides once the entries hold the run's version.
fn run_parameters(
    plan: &Plan,
    run: &MakeVars,
    bound: &dyn Fn(&str) -> String,
) -> Result<(Vec<(String, String)>, std::collections::BTreeMap<String, Named>)> {
    let mut values = Vec::with_capacity(plan.parameters.len());
    let mut given = std::collections::BTreeMap::new();
    let mut held = Vec::new();
    for (name, parameter) in &plan.parameters {
        let (value, by) = run_value(name, parameter, run);
        let from = match by {
            Some(Named::OnTheCommandLine) => "the command line",
            Some(Named::InTheEnvironment) => "the environment",
            None => "the plan",
        };
        let in_environment = parameter.held_in_environment.and_then(|of_what| Some((of_what, parameter_in_environment(name)?)));
        if let Some((of_what, held)) = in_environment {
            use crate::plan::HeldInEnvironment;
            let depends = match of_what {
                HeldInEnvironment::Value => "what a recipe finds of a value there",
                HeldInEnvironment::Processes => "whether the processes of a recipe have it",
            };
            if of_what == HeldInEnvironment::Processes || from != "the command line" {
                bail!(
                    "`{name}={held}`, from the environment, asks for a build this plan does not describe: a line of the \
                     build configuration gives `{name}` to targets as a default, so {depends} depends on what was made \
                     before it.{}",
                    match of_what {
                        HeldInEnvironment::Value if !parameter.fixed => format!(" `{name}={held}` on the command line is taken."),
                        _ => String::new(),
                    }
                );
            }
        }
        if let Some(by) = by {
            given.insert(name.clone(), by);
        }
        // What a command line gives a variable the build also assigns is held to
        // both of its values, and one a recipe gives too to the values recipes
        // give, where the plan is bound to them ([`bind_assigned`]).
        let settled_there = from == "the command line"
            && (plan.assigned.contains_key(name)
                || plan.recipe_assignments.iter().any(|entry| entry.contains_key(name)));
        let stated = from == "the command line" && states_the_half(plan, name, &value);
        // What the configuration makes is worked out as a build runs, and no value is
        // known to be the same.
        let differs = crate::plan::is_another_value(&parameter.default, &value) || (parameter.computed && from != "the plan");
        if parameter.fixed && differs && !settled_there && !stated {
            held.push((name, decided_under_another(name, &value, from, parameter)));
        }
        if parameter.defined && value.is_empty() && from != "the plan" {
            bail!(
                "`{name}=`, from {from}, asks for a build this plan does not describe: which rules exist depends on \
                 whether `{name}` is defined, and the plan is written for a run in which it is."
            );
        }
        let is_one_name = || value.split_whitespace().count() == 1 && !value.contains(['*', '?', '[']);
        if parameter.one_file && from != "the plan" && !is_one_name() {
            bail!(
                "`{name}={value}`, from {from}, asks for a build this plan does not describe: a target needs the file \
                 `{name}` names beside others, or a step names it by itself, and the plan is written for a value that \
                 is the name of one."
            );
        }
        if parameter.no_pattern && from != "the plan" && value.contains(['%', '\\']) {
            bail!(
                "`{name}={value}`, from {from}, asks for a build this plan does not describe: the configuration puts \
                 the value ahead of the `%` of a `patsubst`, which reads a `%` and a `\\` there, and the plan is written \
                 for a value that has neither."
            );
        }
        values.push((name.clone(), value));
    }
    // One that the configuration assigns in the runs of these cases is no parameter in them, and
    // decides nothing by what it is in others.
    let case = |name: &str| -> Option<crate::plan::Case> {
        let value = &values.iter().find(|(n, _)| n == name)?.1;
        Some(plan.parameters.get(name)?.case(value, given.get(name).copied(), bound))
    };
    let is_the_runs = |of: &crate::plan::BranchOf| of.cases().is_some_and(|cases| cases.iter().all(|(n, c)| case(n).as_ref() == Some(c)));
    let of_these: std::collections::BTreeSet<String> = {
        let there = |name: &&String| plan.assigned_cases.iter().any(|case| case.assigns(name) && is_the_runs(&case.of));
        plan.parameters.keys().filter(there).cloned().collect()
    };
    let is_assigned = |name: &String| of_these.contains(name);
    // One that they hold to a default is the parameter it is held to there.
    let of_the_run = plan.assigned_cases.iter().filter(|case| is_the_runs(&case.of));
    let fixed: Vec<_> = of_the_run.flat_map(|case| case.fixed.iter().map(move |(name, default)| (name, default, case))).collect();
    for (name, default, case) in &fixed {
        let Some((_, value)) = values.iter().find(|(n, _)| n == *name) else { continue };
        let from = match given.get(*name) {
            Some(Named::OnTheCommandLine) => "the command line",
            Some(Named::InTheEnvironment) => "the environment",
            None => continue,
        };
        // One that is among the values the plan describes a build under is held to that
        // ([`bind_assigned`]).
        let is_settled_there = from == "the command line" && is_described(plan, name, value);
        if !is_settled_there && !case.is_as_good(name, default, value) {
            let there = crate::plan::Parameter { fixed: true, default: default.to_string(), ..Default::default() };
            return Err(decided_under_another(name, value, from, &there));
        }
    }
    if let Some((_, refused)) = held.into_iter().find(|(name, _)| !is_assigned(name) && !fixed.iter().any(|(held, ..)| held == name)) {
        return Err(refused);
    }
    // Nor does one that they assign take what the environment of the run has for it.
    for (name, value) in values.iter_mut().filter(|(name, _)| of_these.contains(name)) {
        if given.get(name) == Some(&Named::InTheEnvironment) {
            given.remove(name);
            value.clone_from(&plan.parameters[name].default);
        }
    }
    // Two texts a plan tells apart may be one in this run, and it says what each builds and
    // not what both do.
    for (name, value) in &values {
        let parameter = &plan.parameters[name];
        let told: Vec<&String> = parameter.cases.iter().chain(&parameter.stripped_cases).filter(|text| bound(text) == *value).collect();
        if told.len() > 1 && parameter.is_told_by_the_release() && told[0] != told[1] {
            bail!(
                "`{name}={value}` asks for a build this plan does not describe: with the release version of this run that is \
                 both `{}` and `{}`, and the plan says what each of them builds and not what the two do together.",
                told[0],
                told[1]
            );
        }
    }
    Ok((values, given))
}

/// The variables of this run's environment that are among those `variable` names, by which
/// a pattern target of the plan looks one up.
fn variables_named_like(variable: &str) -> Vec<(String, String)> {
    let named = |name: &str| crate::plan::stem_values::named_after(variable, name).is_some();
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(name, _)| named(name))
        .collect()
}

/// What the environment of this run holds for the variable `name`. The one place a
/// build reads a variable of its environment by a name it was given, and the name is
/// always a parameter of the plan, or one the command line adds a value to or gives one
/// only where the environment has none (`NAME+=VALUE`, `NAME?=VALUE`).
fn parameter_in_environment(name: &str) -> Option<String> {
    let value = std::env::var(name).ok()?;
    Some(if name == MAKELEVEL { level_of(&value).to_string() } else { value })
}

/// The variable make tells every command a recipe starts its own command line
/// in: the flags a recursive make runs under as the one that started it does,
/// then ` -- ` and each assignment.
const MAKEFLAGS: &str = "MAKEFLAGS";

/// What the options of a run say of the rebuild switches, by the group each
/// names.
#[derive(Default, Debug, PartialEq)]
struct GroupOptions {
    /// `--rebuild`.
    rebuild: Vec<String>,
    /// `--keep`, and `--patterns cached`, which says it of `patterns`.
    keep: Vec<String>,
    /// `--imports`. `cached` keeps the modules there are and makes one that is
    /// absent, and `fresh` makes one again only where it is out of date, so
    /// neither is `--keep imports` or `--rebuild imports`.
    imports: Option<String>,
}

impl GroupOptions {
    fn of(args: &Args) -> Result<GroupOptions> {
        let mut keep = args.keep.clone();
        if parse_patterns(&args.patterns)? == PatternsMode::Cached {
            keep.push("patterns".to_string());
        }
        Ok(GroupOptions { rebuild: args.rebuild.clone(), keep, imports: args.imports.clone() })
    }

    fn rebuilds(&self, group: &str) -> bool {
        self.rebuild.iter().any(|g| g == group)
    }

    /// Whether `group` is kept. One named to be rebuilt as well is rebuilt.
    fn keeps(&self, group: &str) -> bool {
        self.keep.iter().any(|g| g == group) && !self.rebuilds(group)
    }

    /// Take what `handed` says of each group these options do not name and
    /// this run has not `assigned` the switch of.
    fn take_up(&mut self, handed: GroupOptions, assigned: impl Fn(&str) -> bool) {
        let open = |group: &str| {
            !(self.rebuilds(group)
                || self.keep.iter().any(|g| g == group)
                || (group == "imports" && self.imports.is_some())
                || assigned(group))
        };
        let imports = handed.imports.filter(|_| open("imports"));
        let rebuild: Vec<String> = handed.rebuild.into_iter().filter(|g| open(g)).collect();
        let keep: Vec<String> = handed.keep.into_iter().filter(|g| open(g)).collect();
        self.imports = self.imports.take().or(imports);
        self.rebuild.extend(rebuild);
        self.keep.extend(keep);
    }
}

/// The flags of a run that hold for every make it starts.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Flags {
    /// `-B`.
    always_make: bool,
    /// `-k`.
    keep_going: bool,
    /// `-i`.
    ignore_errors: bool,
    /// `-n`.
    dry_run: bool,
}

/// What the make that started this one hands down to it.
#[derive(Default, Debug, PartialEq)]
struct HandedDown {
    /// The assignments of its command line, which are this run's too unless
    /// its own command line names the variable.
    assignments: Vec<Assignment>,
    flags: Flags,
    /// What its options say of the rebuild switches, which holds here for
    /// each switch this run's own command line says nothing of.
    options: GroupOptions,
    /// How it was told to report.
    reporting: Reporting,
    /// The options it was given that change what a build makes and that this command
    /// has not, each as it was written.
    without: Vec<String>,
}

/// What this run is handed down: what `MAKEFLAGS` holds in its environment.
/// A run started by no make has none.
fn handed_down() -> HandedDown {
    std::env::var("MAKEFLAGS").map(|flags| read_makeflags(&flags)).unwrap_or_default()
}

/// What `flags`, a value of `MAKEFLAGS`, hands down.
///
/// Its words are split at blanks; a backslash keeps the character after it,
/// and `$$` is one `$`. A word that gives a variable a value ([`Assignment::read`]) does so
/// wherever it stands. Before the word `--` the others are flags: the first word as it
/// stands and a later one after its dash are single letters, and a word that
/// opens with two dashes is a flag by its name: `--rebuild=`, `--keep=` and
/// `--imports=` are this command's own. A flag this command has none for is
/// passed over, as make passes over these three.
fn read_makeflags(flags: &str) -> HandedDown {
    let mut words: Vec<String> = Vec::new();
    let (mut word, mut open) = (String::new(), false);
    let mut chars = flags.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                word.extend(chars.next());
                open = true;
            }
            '$' if chars.peek() == Some(&'$') => {
                chars.next();
                word.push('$');
                open = true;
            }
            ' ' | '\t' => {
                if open {
                    words.push(std::mem::take(&mut word));
                    open = false;
                }
            }
            c => {
                word.push(c);
                open = true;
            }
        }
    }
    if open {
        words.push(word);
    }
    let mut out = HandedDown::default();
    let groups = |names: &str| -> Vec<String> { names.split(',').map(str::to_string).collect() };
    let mut flags_ended = false;
    for (i, word) in words.iter().enumerate() {
        if let Some(assignment) = Assignment::read(word).filter(|given| !given.name.starts_with('-')) {
            out.assignments.push(assignment);
            continue;
        }
        if flags_ended {
            continue;
        }
        match word.as_str() {
            "--" => flags_ended = true,
            "--always-make" => out.flags.always_make = true,
            "--keep-going" => out.flags.keep_going = true,
            "--ignore-errors" => out.flags.ignore_errors = true,
            "--no-keep-going" | "--stop" => {
                out.flags.keep_going = false;
                out.without.push(word.clone());
            }
            "--dry-run" | "--just-print" | "--recon" => out.flags.dry_run = true,
            long if CHANGE_A_BUILD.iter().any(|name| long.split('=').next() == Some(name)) => out.without.push(word.clone()),
            long if long.starts_with("--") => match long.split_once('=') {
                Some(("--rebuild", names)) => out.options.rebuild.extend(groups(names)),
                Some(("--keep", names)) => out.options.keep.extend(groups(names)),
                Some(("--imports", mode)) => out.options.imports = Some(mode.to_string()),
                _ => out.reporting.take(long),
            },
            _ => {
                let letters = match word.strip_prefix('-') {
                    Some(letters) => letters,
                    None if i == 0 => word,
                    None => continue,
                };
                for (at, letter) in letters.char_indices() {
                    match letter {
                        // The rest of the word is how many, how much or how.
                        'j' => break,
                        'l' | 'O' => {
                            out.reporting.take(&format!("-{}", &letters[at..]));
                            break;
                        }
                        'B' => out.flags.always_make = true,
                        'i' => out.flags.ignore_errors = true,
                        'k' => out.flags.keep_going = true,
                        'S' => {
                            out.flags.keep_going = false;
                            out.without.push("-S".to_string());
                        }
                        'e' | 'L' | 'q' | 't' => out.without.push(format!("-{letter}")),
                        // The rest of the word is what one of these is given.
                        'E' | 'I' | 'o' | 'W' => {
                            out.without.push(word.clone());
                            break;
                        }
                        'n' => out.flags.dry_run = true,
                        other => out.reporting.take(&format!("-{other}")),
                    }
                }
            }
        }
    }
    out
}

/// The options of make that change what a build makes and that this command has not,
/// by name; the letters are where they are read ([`read_makeflags`]).
const CHANGE_A_BUILD: [&str; 11] = [
    "--environment-overrides", "--check-symlink-times", "--question", "--touch", "--old-file",
    "--assume-old", "--assume-new", "--new-file", "--what-if", "--eval", "--include-dir",
];

/// The options `flags`, a value a build configuration gives `MAKEFLAGS`, gives every run
/// of the build, and each word of it that would change what a build makes and that this
/// command has no option for.
pub(crate) fn options_of_makeflags(flags: &str) -> (Vec<RunOption>, Vec<String>) {
    let HandedDown { assignments, flags, without, .. } = read_makeflags(flags);
    let given = [
        (RunOption::AlwaysMake, flags.always_make),
        (RunOption::DryRun, flags.dry_run),
        (RunOption::IgnoreErrors, flags.ignore_errors),
        (RunOption::KeepGoing, flags.keep_going),
    ];
    let options = given.into_iter().filter(|(_, on)| *on).map(|(option, _)| option).collect();
    (options, assignments.iter().map(Assignment::to_string).chain(without).collect())
}

/// The `MAKEFLAGS` of a run with these flags, told to report so, with `options` and
/// `assignments`: the flags as single letters, then what says how to report in more than
/// a letter and each of `options` as words (`--trace`, `--keep=imports`), then ` -- `
/// and one assignment of each variable, the variable named last
/// standing first. A variable named more than once
/// stands where it was first named, with the last value it was given, which
/// is the one the run takes. In a value a blank and a backslash follow a
/// backslash and a `$` is doubled, which [`read_makeflags`] reads back as
/// the value.
fn makeflags(flags: Flags, reporting: &Reporting, options: &GroupOptions, assignments: &[Assignment]) -> String {
    let quoted = |value: &str| -> String {
        let mut out = String::with_capacity(value.len());
        for c in value.chars() {
            match c {
                '$' => out.push_str("$$"),
                ' ' | '\t' | '\\' => {
                    out.push('\\');
                    out.push(c);
                }
                c => out.push(c),
            }
        }
        out
    };
    let letters =
        [('B', flags.always_make), ('i', flags.ignore_errors), ('k', flags.keep_going), ('n', flags.dry_run)];
    let mut letters: Vec<char> =
        letters.iter().filter(|(_, on)| *on).map(|(letter, _)| *letter).chain(reporting.letters()).collect();
    letters.sort_by_key(|letter| (letter.to_ascii_lowercase(), letter.is_ascii_uppercase()));
    let mut flags: String = letters.into_iter().collect();
    for word in reporting.words() {
        flags.push_str(&format!(" {word}"));
    }
    for (option, names) in [("rebuild", &options.rebuild), ("keep", &options.keep)] {
        if !names.is_empty() {
            flags.push_str(&format!(" --{option}={}", quoted(&names.join(","))));
        }
    }
    if let Some(mode) = &options.imports {
        flags.push_str(&format!(" --imports={}", quoted(mode)));
    }
    let mut taken: Vec<&Assignment> = Vec::new();
    for given in assignments {
        match taken.iter_mut().find(|taken| taken.name == given.name) {
            Some(held) => *held = given,
            None => taken.push(given),
        }
    }
    taken.reverse();
    if taken.is_empty() {
        return flags;
    }
    let assignments: Vec<String> = taken.iter().map(|given| format!("{}{}{}", given.name, given.operator, quoted(&given.text))).collect();
    format!("{flags} -- {}", assignments.join(" "))
}

/// What every process of a recipe finds in its environment about the make that runs
/// it, for a run with these `makeflags` and `assignments` that itself runs at `level`:
///
/// - `MAKEFLAGS`;
/// - `MFLAGS`, the flags of `makeflags` as a command line would give them, without the
///   assignments, unless the run assigns `MFLAGS` itself;
/// - `MAKEOVERRIDES`, only where the run has assignments: the reference make keeps
///   there, which stands for all of them, unless the run assigns it. A build that follows
///   ODK 1.7 (`as_in_odk_1_7`) tells of none;
/// - `MAKELEVEL`, how many makes the process is under, whatever the run assigns.
fn told_to_recipes(makeflags: String, assignments: &[Assignment], level: u32, as_in_odk_1_7: bool) -> Vec<(String, String)> {
    let assigns = |name: &str| assignments.iter().any(|given| given.name == name);
    let flags = match makeflags.split_once(" -- ") {
        Some((flags, _)) => flags,
        None => &makeflags,
    };
    let as_options = match flags.trim_start() {
        "" => String::new(),
        named if named.starts_with('-') => named.to_string(),
        letters => format!("-{letters}"),
    };
    let mut told = Vec::new();
    if !assigns("MFLAGS") {
        told.push(("MFLAGS".to_string(), as_options));
    }
    if !assignments.is_empty() && !assigns("MAKEOVERRIDES") && !as_in_odk_1_7 {
        told.push(("MAKEOVERRIDES".to_string(), "${-*-command-variables-*-}".to_string()));
    }
    told.push((MAKELEVEL.to_string(), level.wrapping_add(1).to_string()));
    told.push((MAKEFLAGS.to_string(), makeflags));
    told
}

/// How many makes are above this one: what `given`, the `MAKELEVEL` it was started
/// with, says, and none where there is no number.
fn level_of(given: &str) -> u32 {
    let given = given.trim_start();
    let digits = given.strip_prefix('+').unwrap_or(given);
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().unwrap_or(0)
}

/// `VAR=value` assignments pulled out of the positional target list.
#[derive(Default, Clone)]
struct MakeVars {
    /// The release version this run stamps (`VERSION=`). The plan carries a
    /// default and refers to it from every string that needs it, so a caller
    /// can release the SAME plan under any version.
    version: Option<String>,
    /// The CALENDAR DATE this run stamps (`TODAY=`), which is a different fact
    /// from the release version: a repo can release version `3.93.0` on any
    /// day, and `VERSION=3.93.0` says nothing about the date. A run that names
    /// none falls back to the clock. A plan whose version is the day
    /// (`{today}`) stamps this as its version too.
    today: Option<String>,
    clock: Option<String>,
    /// The assignments placed in the environment of every command a step
    /// spawns, as a command-line assignment is for a recipe: a script the build
    /// runs, and a build a step starts, read the run's value there.
    env: Vec<(String, String)>,
    /// EVERY assignment, with the value it gives, in the order given. Each is resolved
    /// against the plan: a switch it declares, a parameter it declares, or a name it
    /// declares nothing under, which is refused.
    all: Vec<(String, String)>,
    /// The targets the run is asked for.
    goals: Vec<String>,
    /// What the makes the recipes start are handed down of them ([`makeflags`]): the text of
    /// each as the command line writes it, and the value of one an operator gives there and
    /// then (`NAME:=VALUE`).
    written: Vec<Assignment>,
    /// The groups the options of the run name, each with whether they rebuild
    /// it: `--rebuild` and `--keep`, and those of the make that started this one
    /// after them.
    groups: Vec<(String, bool)>,
    /// `--imports cached`: a recipe that tests the switch of the imports finds it off. The
    /// module there is is kept as [`GroupOptions::imports`] says.
    imports_cached: bool,
}

impl MakeVars {
    /// Take `given`, a word of the command line, after the words before it. `NAME+=VALUE`
    /// adds to what those give the variable, or to what the environment does, and
    /// `NAME?=VALUE` says nothing of one that either gives a value.
    fn take(&mut self, given: Assignment) -> Result<()> {
        let Assignment { name, operator, text } = &given;
        let is_known = name == crate::plan::shell::FLAGS_NAME || name == crate::plan::DEFAULT_GOAL;
        if let Some(why) = crate::plan::why_no_parameter(name).filter(|_| !is_known) {
            bail!("`{given}` gives a variable a value that no run can: {why}.");
        }
        let before = self.written.iter().rev().find(|before| before.name == *name).cloned();
        let of_the_environment = || {
            let text = parameter_in_environment(name)?;
            Some(Assignment { name: name.clone(), operator: "=", text })
        };
        let written = match *operator {
            "!=" => bail!("`{given}` gives `{name}` what a command prints, and reading a command line runs none: give it the text."),
            "?=" if before.is_some() => return Ok(()),
            "?=" => match of_the_environment() {
                // The makes the recipes start are handed it down as a command line gives it.
                Some(there) => {
                    self.written.push(there);
                    return Ok(());
                }
                None => Assignment { operator: "=", ..given.clone() },
            },
            "+=" => match before.or_else(of_the_environment) {
                Some(there) if there.text.is_empty() => Assignment { text: text.clone(), ..there },
                Some(there) => Assignment { text: format!("{} {text}", there.text), ..there },
                None => Assignment { operator: "=", ..given.clone() },
            },
            _ => given.clone(),
        };
        let value = text_given(&written.text).map_err(|reference| {
            anyhow::anyhow!(
                "`{given}` gives `{name}` what `{reference}` holds, and a run gives a variable text alone: write the \
                 value out, and `$$` for a `$`."
            )
        })?;
        if name == "VPATH" && !value.trim().is_empty() {
            bail!(
                "`{given}` has make look in other folders too for the files that rules name, and a plan names each file \
                 where it is: no run can be given it."
            );
        }
        apply_make_var(self, name, &value);
        self.written.push(match written.operator {
            ":=" => Assignment { text: value, ..written },
            _ => written,
        });
        Ok(())
    }

    /// The value this run gives the switch `flag` of `plan`, with where it does: the one
    /// its command line assigns, else, where the plan leaves the switch to the run
    /// ([`crate::plan::Parameter::switch`]) and no option names its group, the one its
    /// environment holds.
    fn gives(&self, plan: &Plan, flag: &str) -> Option<(String, &'static str)> {
        let assigned = self.all.iter().rev().find(|(name, _)| name == flag);
        let of_the_run = || plan.parameters.get(flag).is_some_and(|parameter| parameter.switch) && self.option(flag).is_none();
        let in_environment = || parameter_in_environment(flag).filter(|_| of_the_run());
        assigned
            .map(|(_, value)| (value.clone(), "the command line"))
            .or_else(|| in_environment().map(|value| (value, "the environment")))
    }

    /// The release version and the day this run's environment gives it, by the variables:
    /// each that `plan` says the environment may give ([`Plan::parameters`]), with no value
    /// of the build's that stands over it, and that its command line does not name.
    fn inputs_of_the_environment(&self, plan: &Plan) -> Vec<(String, String)> {
        let given = |p: &crate::plan::Parameter| !p.command_line_only && !p.replaced_by_command_line && !p.overrides;
        let read = |name: &&&str| plan.parameters.get(**name).is_some_and(given);
        let named = |name: &&&str| self.all.iter().any(|(given, _)| given == **name);
        let names = ["VERSION", "TODAY"];
        let names = names.iter().filter(read).filter(|name| !named(name));
        let given = |name: &&str| {
            Some((name.to_string(), plan.parameters.get(*name)?.with_what_is_added(parameter_in_environment(name)?)))
        };
        names.filter_map(given).collect()
    }

    /// The target a run that asks for none builds, where its command line names it
    /// (`.DEFAULT_GOAL=all`).
    fn goal(&self) -> Result<Option<String>> {
        let Some((name, value)) = self.all.iter().rev().find(|(name, _)| name == crate::plan::DEFAULT_GOAL) else {
            return Ok(None);
        };
        match value.split_whitespace().collect::<Vec<_>>()[..] {
            [goal] => Ok(Some(crate::plan::plain_name(goal).to_string())),
            _ => bail!("`{name}={value}` names no one target, and none was asked for"),
        }
    }

    /// How many makes this run is under: what its command line gives `MAKELEVEL`, else
    /// what the make that started it left in its environment.
    fn level(&self) -> u32 {
        let assigned = self.all.iter().rev().find(|(name, _)| name == MAKELEVEL);
        let given = assigned.map(|(_, value)| value.clone()).or_else(|| parameter_in_environment(MAKELEVEL));
        given.as_deref().map_or(0, level_of)
    }

    /// What an option of this run says of the group of the switch `flag`: whether it is
    /// built again.
    fn option(&self, flag: &str) -> Option<bool> {
        let group = crate::plan::switch_group_name(flag);
        self.groups.iter().find(|(name, _)| *name == group).map(|(_, on)| *on)
    }

    /// Whether the value this run gives the switch `flag` of `plan` turns it on.
    fn assigns(&self, plan: &Plan, flag: &str) -> Option<bool> {
        self.gives(plan, flag).map(|(value, _)| plan.turned_on(flag, &value))
    }

    /// Whether this run has the switch `flag` of `plan` on: as the value it gives says,
    /// else as an option says of the group, else as the plan is written under what the
    /// run says of the other switches ([`Plan::on_by_default`]).
    fn turns_on(&self, plan: &Plan, flag: &str) -> bool {
        let said = |flag: &str| self.assigns(plan, flag).or_else(|| self.option(flag));
        // The configuration gives it a value of its own in the runs of a case of the parameters.
        let there = || cases_of_the_run(plan, self).find_map(|case| case.assigned.get(flag)?.as_ref()).map(|value| plan.turned_on(flag, value));
        said(flag).or_else(there).unwrap_or_else(|| plan.on_by_default(flag, &said))
    }
}

/// Split the words that give a variable a value ([`Assignment::read`]) out of the
/// positional arguments, returning the real build targets and the parsed variable
/// assignments. Only the first `=` separates name from value, so
/// `ROBOT_ENV=ROBOT_JAVA_ARGS=-Xmx6G` binds `ROBOT_ENV` to `ROBOT_JAVA_ARGS=-Xmx6G`. One
/// that gives a value no run of a plan can take is refused, and says why.
fn partition_make_args(raw: &[String]) -> Result<(Vec<String>, MakeVars)> {
    let mut targets = Vec::new();
    let mut vars = MakeVars::default();
    for word in raw {
        match Assignment::read(word) {
            Some(given) => vars.take(given)?,
            None => targets.push(word.clone()),
        }
    }
    Ok((targets, vars))
}

/// The value the text a command line gives a variable comes to: `$$` in it is one `$`. The
/// first reference to a variable it holds in the place of one.
fn text_given(text: &str) -> Result<String, String> {
    let mut value = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('$') {
        value.push_str(before);
        let Some(more) = after.strip_prefix('$') else {
            let end = match after.chars().next() {
                Some(open @ ('(' | '{')) => after.find(if open == '(' { ')' } else { '}' }).map_or(after.len(), |at| at + 1),
                next => next.map_or(0, char::len_utf8),
            };
            return Err(format!("${}", &after[..end]));
        };
        value.push('$');
        rest = more;
    }
    value.push_str(rest);
    Ok(value)
}

fn apply_make_var(vars: &mut MakeVars, name: &str, value: &str) {
    vars.all.push((name.to_string(), value.to_string()));
    match name {
        // The release version and the day of the build. Neither is a
        // build-configuration read: the plan refers to each by one reference.
        // `VERSION=` replaces the version's default for this run, and `TODAY=`
        // is the day, which is the version too wherever the plan's version is
        // the day.
        "VERSION" => {
            vars.version = Some(value.to_string());
            vars.env.push((name.to_string(), value.to_string()));
        }
        "TODAY" => {
            vars.today = Some(value.to_string());
            vars.env.push((name.to_string(), value.to_string()));
        }
        // The calendar day for the recipes that read the clock itself rather
        // than the release date. It defaults to the day the build runs; naming
        // it makes such a build reproducible on any later day.
        "CLOCK" => vars.clock = Some(value.trim().to_string()),
        // Anything else is a parameter the plan declares, or is refused before
        // anything runs. The steps that refer to it are given the value, and it
        // is in the environment of the commands they spawn.
        _ => vars.env.push((name.to_string(), value.to_string())),
    }
}

fn parse_imports(s: &str) -> Result<ImportsMode> {
    match s {
        "cached" => Ok(ImportsMode::Cached),
        "fresh" => Ok(ImportsMode::Fresh),
        other => bail!("unknown --imports mode `{other}` (expected `cached` or `fresh`)"),
    }
}

fn parse_patterns(s: &str) -> Result<PatternsMode> {
    match s {
        "regenerate" | "fresh" | "true" => Ok(PatternsMode::Regenerate),
        "cached" | "false" => Ok(PatternsMode::Cached),
        other => bail!("unknown --patterns mode `{other}` (expected `regenerate` or `cached`)"),
    }
}

/// Execute a plan, refusing to run a partial release (any uncovered step on the
/// release path is a hard error — the printed plan shows exactly what and why).
fn build_plan(repo: &OdkRepo, plan: &Plan, opts: &ExecOpts) -> Result<()> {
    let gaps = plan.blocking_gaps();
    if !gaps.is_empty() {
        // Say WHAT is wrong, here, in the message that stops the build. A count
        // and an invitation to re-run under another flag makes the reader work
        // for something already known — and the commonest gap of all is a named
        // input that is simply not there, which is one line to read and one file
        // to restore.
        bail!(
            "{} step(s) on the release path are not covered by owlmake:\n  {}",
            gaps.len(),
            gaps.join("\n  ")
        );
    }
    if opts.dry_run {
        return build::execute(repo, plan, opts);
    }
    if plan.id.is_empty() {
        status!("make: executing the release plan");
    } else {
        status!("make: executing release plan for `{}`", plan.id);
    }
    build::execute(repo, plan, opts)?;
    status!("make: done.");
    Ok(())
}

fn known_targets(repo: &OdkRepo, plan: &Plan) -> Result<String> {
    let mut names: Vec<String> = stated_targets(repo, plan, Default::default())?
        .into_iter()
        .map(|a| a.target.clone())
        .chain(pattern_product_targets(plan))
        .chain(plan.merged_import.clone())
        .chain(plan.pattern_targets.iter().map(|p| p.target.clone()))
        .collect();
    names.sort();
    names.dedup();
    Ok(names.join(", "))
}

/// The targets the plan states and the build has a rule for as the tree stands,
/// and those whose file is there already. A target its pattern target makes
/// from a file that is not there and that nothing makes is none until the file
/// is ([`crate::plan::stems::PatternMade`]). `ruleless` is what the run has no rule
/// for ([`crate::build::ruleless`]).
fn stated_targets<'a>(
    repo: &OdkRepo,
    plan: &'a Plan,
    ruleless: std::collections::HashSet<String>,
) -> Result<Vec<&'a crate::plan::ArtefactPlan>> {
    let exists = |file: &str| repo.dir.join(file).exists();
    let made = crate::plan::stems::PatternMade::of(plan, ruleless, &[])?;
    Ok(plan
        .artefacts
        .iter()
        .chain(plan.prerequisites.iter())
        .filter(|a| !a.missing_rule)
        .filter(|a| exists(&a.target) || made.missing_for(&a.target, &exists).is_none())
        .collect())
}

/// Whether the plan defines `target` as something it can build.
fn plan_target(plan: &Plan, target: &str) -> bool {
    plan_entry(plan, target).is_some()
}

/// Whether the plan defines `target` under the name given or under that name
/// with `-` and `_` taken for each other.
fn spelled_target(plan: &Plan, target: &str) -> bool {
    [target.to_string(), target.replace('-', "_"), target.replace('_', "-")].iter().any(|name| plan_target(plan, name))
}

/// The plan's entry for `target`, when it defines it as something it can build.
fn plan_entry<'a>(plan: &'a Plan, target: &str) -> Option<&'a crate::plan::ArtefactPlan> {
    plan.artefacts
        .iter()
        .chain(plan.prerequisites.iter())
        .find(|a| a.target == target && !a.missing_rule)
}

/// One entry of a run's selection ([`splice`]).
#[derive(Clone, PartialEq)]
enum Goal {
    /// A target, built as [`classify`] says.
    Target(String),
    /// The steps of a target whose prerequisites stand ahead of them, with what
    /// the target needs as it was spliced.
    StepsOf(String, Vec<String>),
    /// What the second needs, which is neither a target nor a file as yet.
    File(String, String),
}

/// Add the goal `t` to the selection `out` as the run builds it.
///
/// The plan's own `prepare_release` and `all` are what they need, spliced in
/// where the goal stands, followed by their own steps, which run once those
/// prerequisites are made. Each prerequisite is dispatched as if it had been
/// named, so it is built by what builds it — the release artefacts
/// together by the release pipeline (`prepare_release` opens the grouping
/// targets through which it reaches them, see [`release_selection`]),
/// `all_imports` by the import builder, `qc` by its recipe. EFO's `all:
/// all_imports all_gwas all_components release qc` is those five, in that
/// order. Any other target of the plan's own, under these names too, is run as
/// its recipe says, and so is an `all` that needs a file a line says is on the way to
/// others: that is made once the others are.
///
/// `needed_by` names the target `t` is a prerequisite of. A prerequisite with
/// no rule is a file that target reads: it is made of nothing and has only to
/// be there when its turn comes.
fn splice(
    repo: &OdkRepo,
    plan: &Plan,
    t: &str,
    needed_by: Option<&str>,
    out: &mut Vec<Goal>,
    stack: &mut Vec<String>,
) -> Result<()> {
    fn add(out: &mut Vec<Goal>, goal: Goal) {
        if !out.contains(&goal) {
            out.push(goal);
        }
    }
    let name = t.replace('-', "_");
    if matches!(name.as_str(), "all" | "prepare_release" | "prepare_release_fast") {
        match release_entry(plan, t) {
            Some(a) if name == "all" && waits_for_the_others(repo, plan, a) => {
                add(out, Goal::Target(a.target.clone()));
                return Ok(());
            }
            // One with several rules runs the steps of each before it makes what the next needs.
            Some(a) if !a.needs.is_empty() && name != "prepare_release_fast" && a.rules().is_none() => {
                // A prerequisite that leads back to the target is dropped.
                if stack.contains(&a.target) {
                    return Ok(());
                }
                let needs = if name == "prepare_release" {
                    let needs = release_selection(plan, &a.needs);
                    let runs = describe_release(plan, &needs);
                    match (runs.is_empty(), !a.has_a_recipe()) {
                        (false, true) => status!("make: `{}` runs {runs}", a.target),
                        (false, false) => status!("make: `{}` runs {runs}, then its own steps", a.target),
                        (true, _) => {}
                    }
                    needs
                } else {
                    a.needs.clone()
                };
                stack.push(a.target.clone());
                for n in &needs {
                    splice(repo, plan, n, Some(&a.target), out, stack)?;
                }
                stack.pop();
                if a.has_a_recipe() {
                    add(out, Goal::StepsOf(a.target.clone(), needs));
                }
                return Ok(());
            }
            Some(a) => {
                add(out, Goal::Target(a.target.clone()));
                return Ok(());
            }
            None => {}
        }
    }
    if let Some(by) = needed_by {
        if matches!(classify(plan, t), Kind::Unknown) {
            if repo.dir.join(t).exists() || is_a_name_alone(plan, t) {
                return Ok(());
            }
            add(out, Goal::File(t.to_string(), by.to_string()));
            return Ok(());
        }
    }
    add(out, Goal::Target(t.to_string()));
    Ok(())
}

/// Whether something `a` needs is on the way to others, so that it is made once the others
/// are, and nothing of the release is among them. Where nothing makes one of the others and it
/// is not there, `a` fails for want of that when its turn comes, with what stands before it made.
fn waits_for_the_others(repo: &OdkRepo, plan: &Plan, a: &crate::plan::ArtefactPlan) -> bool {
    // One a line says is on the way and that nothing makes is asked for last as well.
    let is_missed = |need: &String| {
        plan.listed_on_the_way.contains(need) && plan_entry(plan, need).is_none() && !repo.dir.join(need).exists()
    };
    let is_on_the_way = |need: &String| {
        !plan.is_phony(need)
            && (is_missed(need)
                || plan_entry(plan, need).is_some_and(|a| a.intermediate || plan.transient_targets.contains(&a.target)))
    };
    let can_be_had = |need: &String| {
        !matches!(classify(plan, need), Kind::Unknown)
            || repo.dir.join(need).exists()
            || is_a_name_alone(plan, need)
            || is_missed(need)
    };
    a.needs.iter().any(is_on_the_way) && a.needs.iter().all(can_be_had) && !a.needs.iter().any(|need| is_artefact(plan, need))
}

/// The plan's own target under the release name `t`, spelled as given or with
/// `_` for each `-`.
fn release_entry<'a>(plan: &'a Plan, t: &str) -> Option<&'a crate::plan::ArtefactPlan> {
    plan_entry(plan, t).or_else(|| plan_entry(plan, &t.replace('-', "_")))
}

/// What `prepare_release` runs ahead of its own steps: `needs`, what its plan
/// entry needs, in the plan's order, with every grouping target (one with
/// prerequisites and no steps) through which it reaches the files the release
/// publishes opened into its members. So the release artefacts are built by the
/// release pipeline, those that stand together in one go, the checks and reports
/// grouped with them run where they stand, and the import modules are left to the
/// release pipeline.
fn release_selection(plan: &Plan, needs: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    open_release_needs(plan, needs, &mut out, &mut std::collections::HashSet::new());
    out
}

fn open_release_needs(
    plan: &Plan,
    needs: &[String],
    out: &mut Vec<String>,
    seen: &mut std::collections::HashSet<String>,
) {
    for n in needs {
        if !seen.insert(n.clone()) {
            continue;
        }
        if crate::build::import_module_for(plan, n).is_some() && !published(plan, n) {
            // The release pipeline builds the import modules, kept or rebuilt as
            // the run's import mode says.
        } else if let Some(members) = grouped(plan, n).filter(|_| reaches_published(plan, n)) {
            open_release_needs(plan, members, out, seen);
        } else if !out.contains(n) {
            out.push(n.clone());
        }
    }
}

/// The members of a grouping target: one with prerequisites and no steps.
fn grouped<'a>(plan: &'a Plan, target: &str) -> Option<&'a [String]> {
    plan_entry(plan, target)
        .filter(|a| !a.has_a_recipe() && !a.needs.is_empty())
        .map(|a| a.needs.as_slice())
}

/// Whether `target` is a file the release publishes: an artefact at the top of
/// the build directory.
fn published(plan: &Plan, target: &str) -> bool {
    !target.contains('/') && plan.artefacts.iter().any(|a| a.target == target && !a.missing_rule)
}

/// Whether `target` is a grouping target with a published file among its members,
/// or among the members of a grouping target it holds.
fn reaches_published(plan: &Plan, target: &str) -> bool {
    let mut stack = vec![target];
    let mut seen = std::collections::HashSet::new();
    while let Some(t) = stack.pop() {
        if !seen.insert(t) {
            continue;
        }
        for m in grouped(plan, t).unwrap_or_default() {
            if published(plan, m) {
                return true;
            }
            stack.push(m.as_str());
        }
    }
    false
}

/// The release's selection as the run announces it, the artefacts counted
/// rather than listed.
fn describe_release(plan: &Plan, selection: &[String]) -> String {
    let artefact = |n: &String| plan.artefacts.iter().any(|a| &a.target == n && !a.missing_rule);
    let mut parts: Vec<String> = Vec::new();
    let mut counted = false;
    for n in selection {
        if !artefact(n) {
            parts.push(format!("`{n}`"));
        } else if !counted {
            counted = true;
            let k = selection.iter().filter(|n| artefact(n)).count();
            parts.push(format!("the {k} release artefact(s)"));
        }
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(args: &[&str]) -> (Vec<String>, MakeVars) {
        partition_make_args(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    /// What a command line that gives each variable the text beside it assigns.
    fn written(given: &[(&str, &str)]) -> Vec<Assignment> {
        given.iter().filter_map(|(name, text)| Assignment::read(&format!("{name}={text}"))).collect()
    }

    /// `MAKEFLAGS` is read as GNU Make 4.4.1 writes it, and written the same
    /// way: the flags as letters, then ` -- ` and the assignments, the last
    /// given first, a blank after a backslash and a `$` doubled.
    #[test]
    fn makeflags_are_read_and_written_as_make_writes_them() {
        let pairs = written;
        let flags = |letters: &str| Flags {
            always_make: letters.contains('B'),
            keep_going: letters.contains('k'),
            ignore_errors: letters.contains('i'),
            dry_run: letters.contains('n'),
        };
        let handed = |assignments: &[(&str, &str)], letters: &str| HandedDown {
            assignments: pairs(assignments),
            flags: flags(letters),
            ..HandedDown::default()
        };
        let none = GroupOptions::default();
        let quiet = Reporting::default();
        let told = |words: &[&str]| {
            let mut reporting = Reporting::default();
            words.iter().for_each(|word| reporting.take(word));
            reporting
        };
        // What `make show`, `make show X=1`, `make -B show X=1 'Y=a b'`,
        // `make -k -B show 'Y=a$$b' "Z=it's"` and their recursive makes hold.
        assert_eq!(read_makeflags(""), HandedDown::default());
        assert_eq!(read_makeflags(" -- X=1"), handed(&[("X", "1")], ""));
        assert_eq!(read_makeflags("B -- Y=a\\ b X=1"), handed(&[("Y", "a b"), ("X", "1")], "B"));
        let silent = HandedDown { reporting: told(&["-s"]), ..handed(&[("Y", "a$$b"), ("Z", "it's")], "Bk") };
        assert_eq!(read_makeflags("Bks -- Y=a$$$$b Z=it's"), silent);
        // What `make -wsrRkB show`, `make -d -l 4 --trace show` and
        // `make -s --no-print-directory show X=1` hold.
        for (letters, words, said) in [
            ("Bk", &["-r", "-R", "-s", "-w"][..], "BkrRsw"),
            ("", &["-d", "-l4", "--trace"], "d -l4 --trace"),
            ("", &["-s", "--no-print-directory"], "s --no-print-directory"),
        ] {
            assert_eq!(makeflags(flags(letters), &told(words), &none, &[]), said);
            assert_eq!(read_makeflags(said), HandedDown { reporting: told(words), ..handed(&[], letters) });
        }
        // What `make -n -B -k show` and `make -n show X=1` hold.
        assert_eq!(read_makeflags("Bkn"), handed(&[], "Bkn"));
        assert_eq!(read_makeflags("n -- X=1"), handed(&[("X", "1")], "n"));
        // What `make -k -B -i show` and `make -i show X=1` hold.
        assert_eq!(read_makeflags("Bik"), handed(&[], "Bik"));
        assert_eq!(read_makeflags("i -- X=1"), handed(&[("X", "1")], "i"));
        assert_eq!(read_makeflags("--ignore-errors"), handed(&[], "i"));
        assert_eq!(makeflags(flags("Bik"), &quiet, &none, &[]), "Bik");
        // What a shell profile sets.
        assert_eq!(read_makeflags("-j8 -k"), handed(&[], "k"));
        assert_eq!(read_makeflags("--always-make --jobs=4"), handed(&[], "B"));
        assert_eq!(read_makeflags("--dry-run"), handed(&[], "n"));

        assert_eq!(makeflags(flags(""), &quiet, &none, &[]), "");
        assert_eq!(makeflags(flags("Bk"), &quiet, &none, &[]), "Bk");
        assert_eq!(makeflags(flags("Bkn"), &quiet, &none, &[]), "Bkn");
        assert_eq!(makeflags(flags(""), &quiet, &none, &pairs(&[("X", "1")])), " -- X=1");
        assert_eq!(makeflags(flags("B"), &quiet, &none, &pairs(&[("X", "1"), ("Y", "a b")])), "B -- Y=a\\ b X=1");
        assert_eq!(makeflags(flags("Bk"), &quiet, &none, &pairs(&[("Y", "a$$b"), ("Z", "it's")])), "Bk -- Z=it's Y=a$$$$b");
        // What `make show X=1 X=2` and `make show X=1 Y=2 X=3` hold: the last
        // value of a variable, where the variable was first named.
        assert_eq!(makeflags(flags(""), &quiet, &none, &pairs(&[("X", "1"), ("X", "2")])), " -- X=2");
        assert_eq!(makeflags(flags(""), &quiet, &none, &pairs(&[("X", "1"), ("Y", "2"), ("X", "3")])), " -- Y=2 X=3");
        // Whatever a value holds, it is read back as it was given.
        let given = pairs(&[("A", "a b\tc"), ("B", "back\\slash"), ("C", "$(X) $$ `x`"), ("D", "")]);
        let back = read_makeflags(&makeflags(flags("B"), &quiet, &none, &given));
        assert_eq!(back.assignments.iter().rev().cloned().collect::<Vec<_>>(), given);
        assert_eq!(back.flags, flags("B"));
    }

    /// An option a build configuration gives every run is read however it is written, one
    /// that changes nothing of what a build makes is passed over, and one that does and
    /// that this command has not is named, as is an assignment.
    #[test]
    fn the_options_of_a_configuration_are_read() {
        use RunOption::*;
        for (flags, options, without) in [
            (" -k", &[KeepGoing][..], &[][..]),
            ("k", &[KeepGoing], &[]),
            ("--keep-going --warn-undefined-variables --no-print-directory", &[KeepGoing], &[]),
            ("-Bj4 -rR", &[AlwaysMake], &[]),
            ("-skj4 -l 2.5", &[KeepGoing], &[]),
            ("-Otarget -k", &[KeepGoing], &[]),
            ("--output-sync=target --debug=b -n", &[DryRun], &[]),
            ("", &[], &[]),
            ("-ik", &[IgnoreErrors, KeepGoing], &[]),
            ("--ignore-errors -s", &[IgnoreErrors], &[]),
            ("--touch -e", &[], &["--touch", "-e"]),
            ("-Wsome/file.txt --assume-old=x", &[], &["-Wsome/file.txt", "--assume-old=x"]),
            ("-k X=1", &[KeepGoing], &["X=1"]),
            ("-S", &[], &["-S"]),
        ] {
            let (read, not_had) = options_of_makeflags(flags);
            assert_eq!((read.as_slice(), not_had.iter().map(String::as_str).collect::<Vec<_>>().as_slice()), (options, without), "{flags}");
        }
    }

    /// What a process of a recipe is told of the make it is under is what GNU Make 4.3
    /// tells it: under `make`, `make X=1`, `make -B -k X=1`, `make MFLAGS=9 X=1`,
    /// `make MAKEOVERRIDES=x` and a make that another one started.
    #[test]
    fn a_recipe_is_told_which_make_runs_it() {
        let told = |flags: &str, given: &[(&str, &str)], level: u32| -> Vec<String> {
            let given = written(given);
            let told = told_to_recipes(flags.to_string(), &given, level, false);
            told.into_iter().map(|(name, value)| format!("{name}={value}")).collect()
        };
        // GNU Make 4.4.1, in the image of ODK 1.7, keeps what stands for the assignments to
        // itself.
        let there = told_to_recipes(" -- X=1".to_string(), &written(&[("X", "1")]), 0, true);
        assert_eq!(there.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["MFLAGS", "MAKELEVEL", "MAKEFLAGS"]);
        let reference = "MAKEOVERRIDES=${-*-command-variables-*-}";
        assert_eq!(told("", &[], 0), ["MFLAGS=", "MAKELEVEL=1", "MAKEFLAGS="]);
        assert_eq!(told(" -- X=1", &[("X", "1")], 0), ["MFLAGS=", reference, "MAKELEVEL=1", "MAKEFLAGS= -- X=1"]);
        assert_eq!(told("Bk -- X=1", &[("X", "1")], 1), ["MFLAGS=-Bk", reference, "MAKELEVEL=2", "MAKEFLAGS=Bk -- X=1"]);
        assert_eq!(told(" --keep=imports", &[], 0), ["MFLAGS=--keep=imports", "MAKELEVEL=1", "MAKEFLAGS= --keep=imports"]);
        let own = [("MFLAGS", "9"), ("X", "1")];
        assert_eq!(told("k -- X=1 MFLAGS=9", &own, 0), [reference, "MAKELEVEL=1", "MAKEFLAGS=k -- X=1 MFLAGS=9"]);
        let own = [("MAKEOVERRIDES", "x")];
        assert_eq!(told(" -- MAKEOVERRIDES=x", &own, 0)[..2], ["MFLAGS=", "MAKELEVEL=1"]);
        for (given, level) in [("3", 3), (" 7", 7), ("+7", 7), ("2x", 2), ("", 0), ("abc", 0), ("-3", 0)] {
            assert_eq!(level_of(given), level, "{given:?}");
        }
    }

    /// What a run's options say of the rebuild switches is handed down as
    /// words of `MAKEFLAGS` and read back as it was said. A make that has an
    /// option or an assignment of its own for a switch goes by that.
    #[test]
    fn options_for_the_switches_are_handed_down() {
        let names = |given: &[&str]| -> Vec<String> { given.iter().map(|g| g.to_string()).collect() };
        let options = |rebuild: &[&str], keep: &[&str], imports: Option<&str>| GroupOptions {
            rebuild: names(rebuild),
            keep: names(keep),
            imports: imports.map(str::to_string),
        };
        let given = written(&[("X", "1")]);
        let keep_going = Flags { keep_going: true, ..Flags::default() };
        let flags = makeflags(keep_going, &Reporting::default(), &options(&["mirrors"], &["patterns", "bridges"], Some("cached")), &given);
        assert_eq!(flags, "k --rebuild=mirrors --keep=patterns,bridges --imports=cached -- X=1");
        let back = read_makeflags(&flags);
        assert_eq!(back.options, options(&["mirrors"], &["patterns", "bridges"], Some("cached")));
        assert!(back.flags == keep_going && back.assignments == given);
        assert_eq!(makeflags(Flags::default(), &Reporting::default(), &options(&[], &["imports"], None), &[]), " --keep=imports");

        let handed = || options(&["mirrors"], &["imports", "bridges"], None);
        let taken = |mut own: GroupOptions, assigned: &str| {
            own.take_up(handed(), |group| group == assigned);
            own
        };
        assert_eq!(taken(options(&[], &[], None), ""), handed());
        assert_eq!(taken(options(&[], &[], None), "imports"), options(&["mirrors"], &["bridges"], None));
        assert_eq!(taken(options(&["imports"], &[], None), ""), options(&["imports", "mirrors"], &["bridges"], None));
        assert_eq!(taken(options(&[], &["mirrors"], None), ""), options(&[], &["mirrors", "imports", "bridges"], None));
        assert_eq!(taken(options(&[], &[], Some("fresh")), ""), options(&["mirrors"], &["bridges"], Some("fresh")));
    }

    /// CL's `qc.yml`: `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false`.
    #[test]
    fn qc_invocation_splits_vars_from_the_test_target() {
        let (targets, vars) = split(&["ROBOT_ENV=ROBOT_JAVA_ARGS=-Xmx6G", "test", "IMP=false", "PAT=false", "MIR=false"]);
        assert_eq!(targets, vec!["test"]);
        // The nested `=` stays in the value, exactly as make binds it — and the
        // workflow flags are exported alongside it, because make exports every
        // command-line variable to recipe environments and the ODK's recipes
        // recurse through `$(MAKE) … PAT=false`.
        assert_eq!(
            vars.env,
            vec![
                ("ROBOT_ENV".to_string(), "ROBOT_JAVA_ARGS=-Xmx6G".to_string()),
                ("IMP".to_string(), "false".to_string()),
                ("PAT".to_string(), "false".to_string()),
                ("MIR".to_string(), "false".to_string()),
            ]
        );
    }

    /// CL's `diff.yml`: `make IMP=FALSE PAT=FALSE MIR=FALSE cl-base.owl` (uppercase FALSE).
    #[test]
    fn diff_invocation_keeps_the_artefact_target() {
        let (targets, vars) = split(&["IMP=FALSE", "PAT=FALSE", "MIR=FALSE", "cl-base.owl"]);
        assert_eq!(targets, vec!["cl-base.owl"]);
        // Exported as make would, with the value as written.
        assert_eq!(
            vars.env,
            vec![
                ("IMP".to_string(), "FALSE".to_string()),
                ("PAT".to_string(), "FALSE".to_string()),
                ("MIR".to_string(), "FALSE".to_string()),
            ]
        );
    }

    /// A switch is on for the word the build compares it with, and for no other that
    /// says the same: `IMP=FALSE` and `IMP=yes` are both what `ifeq ($(IMP),true)`
    /// takes for off. The one named last is the one a run takes, and an option speaks
    /// for a switch no assignment names.
    #[test]
    fn a_run_turns_a_switch_on_by_the_word_the_build_compares_it_with() {
        let mut plan = Plan::default();
        plan.gating_flags = [("IMP", "true"), ("KEEP", "true"), ("MIR", "yes")].map(|(k, v)| (k.into(), v.into())).into();
        let words = crate::plan::SwitchWords { compared_with: ["false".to_string()].into(), ..Default::default() };
        plan.switch_words.insert("KEEP".into(), words);
        let on = |args: &[&str], flag: &str| split(args).1.turns_on(&plan, flag);
        for (value, imp, keep) in
            [("true", true, true), ("yes", false, true), ("FALSE", false, true), ("false", false, false), ("", false, true)]
        {
            assert_eq!(on(&[&format!("IMP={value}")], "IMP"), imp, "IMP={value}");
            assert_eq!(on(&[&format!("KEEP={value}")], "KEEP"), keep, "KEEP={value}");
        }
        assert!(on(&["IMP=false", "IMP=true"], "IMP") && on(&[], "IMP") && !on(&[], "MIR"));
        let mut vars = split(&["MIR=true"]).1;
        vars.groups = vec![("imports".to_string(), false), ("mirrors".to_string(), false)];
        assert!(!vars.turns_on(&plan, "IMP") && vars.turns_on(&plan, "MIR"));
        assert_eq!(vars.assigns(&plan, "IMP"), None);
    }

    /// A word with a `=` in it assigns a variable, whose name need be none a shell can read.
    /// One whose name has a `:`, a `#` or a blank in it is a target, and one that gives a
    /// value no run can is refused.
    #[test]
    fn a_word_that_assigns_a_variable_is_no_target() {
        let assigned = |vars: &MakeVars| -> Vec<String> { vars.all.iter().map(|(name, value)| format!("{name} {value}")).collect() };
        let given =
            ["cl.owl", "1file=x", "a/b=2", "c.d-e=f=g", "r+s=t", ".a=2", "a,b=2", "a%b:=2", " x = y z ", "n=a$$b", "1=2", "a;b=2"];
        let (targets, vars) = split(&given);
        assert_eq!(targets, vec!["cl.owl"]);
        let all = ["1file x", "a/b 2", "c.d-e f=g", "r+s t", ".a 2", "a,b 2", "a%b 2", "x y z ", "n a$b", "1 2", "a;b 2"];
        assert_eq!(assigned(&vars), all);
        // Each operator, after what the words before it say of the variable.
        let (_, vars) = split(&["q:=1", "q+=2", "q?=3", "q::=4", "p+=5", "p+= 6", "o?=7", "o?=8", "e=", "e+=9"]);
        assert_eq!(assigned(&vars), ["q 1", "q 1 2", "q 4", "p 5", "p 5 6", "o 7", "e ", "e 9"]);
        let written: Vec<String> = vars.written.iter().map(|given| given.to_string()).collect();
        assert_eq!(written, ["q:=1", "q:=1 2", "q:=4", "p=5", "p=5 6", "o=7", "e=", "e=9"]);
        let others = ["a:b=2", "a#b=2", "a b=2", "$(a)=2", "tmp/x"];
        let (targets, vars) = split(&others);
        assert_eq!(targets, others);
        assert!(vars.all.is_empty() && vars.env.is_empty());
        for (word, said) in [
            ("=x", "names no variable"),
            ("a'b=2", "has a `'`"),
            ("@a=2", "has a `@`"),
            (".RECIPEPREFIX=>", "a variable of make's own"),
            ("a!=date", "what a command prints"),
            ("a=x$(b)y", "what `$(b)` holds"),
            ("a=x$by", "what `$b` holds"),
        ] {
            let refused = partition_make_args(&[word.to_string()]).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(refused.contains(word) && refused.contains(said), "{word}: {refused}");
        }
    }
}
