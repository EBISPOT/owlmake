//! Interpret an existing ODK ontology repository (its `<ont>-odk.yaml`, the
//! generated `Makefile`, and the project `<ont>.Makefile` override) and map the
//! release build onto owlmake operations.
//!
//! Ingest works on a repo *without modifying it*: it reads those files as they
//! stand, resolves the **effective** recipe for each requested release artefact
//! (the override is `include`d last, so its assignments and rules win),
//! translates each chained `robot` subcommand in a recipe into the equivalent
//! owlmake operation, and refuses — with a precise list — anything on the
//! release path it cannot map.
//!
//! A human-readable **plan** is always printed first, so the mapping can be
//! verified before anything runs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{bail, Context, Result};

pub(crate) mod gate;
pub(crate) mod makefile;
pub(crate) mod planner;
pub mod builtin;
// Rewrites a repository's files on disk, and reads its XML catalog to do it.
#[cfg(not(target_arch = "wasm32"))]
pub mod update;
pub mod elsewhere;
pub(crate) mod robot;
pub(crate) mod robot_cli;
mod lines;
mod run_text;
pub(crate) mod workflows;
mod yaml;

// The executor lives in `crate::build`: a plan is executed the same way whatever
// produced it, so nothing about running a build belongs under ODK ingest.
pub use crate::spec::{save as save_spec, PlanFormat, PLAN_FILE, PLAN_FILE_JSON};


pub use crate::spec::OwlmakeSpec;

/// The subset of `<ont>-odk.yaml` we read. Unknown keys are ignored by serde.
#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct OdkYaml {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub reasoner: Option<String>,
    #[serde(default)]
    pub release_artefacts: Vec<String>,
    #[serde(default)]
    pub primary_release: Option<String>,
    #[serde(default)]
    pub export_formats: Vec<String>,
    #[serde(default)]
    pub import_group: Option<ImportGroup>,
    #[serde(default)]
    pub components: Option<ComponentGroup>,
    #[serde(default)]
    pub use_dosdps: bool,
}

#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct ImportGroup {
    #[serde(default)]
    pub use_base_merging: bool,
    #[serde(default)]
    pub exclude_iri_patterns: Vec<String>,
    /// ODK `slme_individuals` (the `extract --individuals` mode): how individuals are
    /// handled in the merged import — `include` (default), `minimal`,
    /// `definitions`, or `exclude`. ECTO uses `exclude` (it is class-level).
    #[serde(default)]
    pub slme_individuals: Option<String>,
    #[serde(default)]
    pub products: Vec<ImportProduct>,
}

/// One ODK import product. Also carried in the build plan (`imports[].product`),
/// so a fresh-import run works from the plan rather than re-reading the yaml.
#[derive(
    Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub struct ImportProduct {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror_from: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub make_base: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_base: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub base_iris: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror_type: Option<String>,
    /// ODK `is_large_import`: skipped by the `refresh-imports-excluding-large`
    /// target so the (often huge) source need not be re-mirrored every time.
    #[serde(default, alias = "is_large_import", skip_serializing_if = "std::ops::Not::not")]
    pub is_large: bool,
}

#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct ComponentGroup {
    #[serde(default)]
    pub products: Vec<ComponentProduct>,
}

#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct ComponentProduct {
    pub filename: String,
    #[serde(default)]
    pub use_template: bool,
}

/// A parsed ODK repository rooted at `src/ontology/`.
pub struct OdkRepo {
    /// Targets whose recipe has already run in THIS invocation.
    ///
    /// A target's recipe runs at most once per run however many goals reach it, and
    /// `OdkRepo` is the one value that lives for the whole run — a `build::Repo` is
    /// constructed afresh for every PHASE (`Repo::of_with` per call), so a memo held
    /// there would start empty each time and could not span the QC phase and the
    /// artefact phase. HPO's `test` phase builds `hp.owl` for its profile check and
    /// `test_obo` writes `hp.obo`; without a run-wide memo, rebuilding `hp.owl`
    /// afterwards makes it newer, the release rule re-makes `hp.obo`, and the build
    /// ships its own conversion instead of the product `test_obo` wrote.
    pub built: std::sync::Mutex<std::collections::HashSet<String>>,
    /// What each capture of the plan ([`crate::plan::Plan::captures`]) printed
    /// when this invocation started building: run once, and the same for every
    /// target and every phase of the run.
    pub captured: std::sync::Mutex<Option<std::sync::Arc<Vec<(String, String)>>>>,
    /// Targets whose build FAILED in this invocation.
    ///
    /// Distinct from "not built yet", and the distinction cannot be recovered
    /// from the filesystem — both are an absent file. Under `-k` a failure does
    /// not stop the run, so a later target naming the failed one as a
    /// prerequisite reaches its staleness test with that prerequisite missing;
    /// read as "not newer" it declares the target up to date and whatever is on
    /// disk survives. This is the record that lets the test tell the two apart.
    pub failed: std::sync::Mutex<std::collections::HashSet<String>>,
    /// The targets being built right now, so that a second builder of one waits
    /// for the first rather than racing it or taking a half-written file for a
    /// finished one. See [`crate::build::Claims`].
    pub claims: crate::build::Claims,
    /// The folders the run has read. See [`crate::build::Folders`].
    pub folders: crate::build::Folders,
    /// What a run that only says what it would do has taken for made.
    pub pretended: crate::build::Pretended,
    /// The `src/ontology` directory.
    pub dir: PathBuf,
    /// The repository root — where `owlmake.json` lives (the nearest `.git`
    /// ancestor, or the parent of `src/ontology`, or `dir` as a last resort).
    pub root: PathBuf,
    /// The files by which a make names this build, from `dir`, where it is another than the
    /// one a make in `dir` reads when it names none ([`OwlmakeSpec::build_file`]).
    pub build_files: Vec<PathBuf>,
    /// The words of each make that the recipes of the repository's other builds start for this
    /// one ([`OdkRepo::given_by_other_builds`]), once they are looked for.
    pub(crate) given_by_others: std::sync::Arc<std::sync::OnceLock<Vec<Vec<String>>>>,
    pub yaml: OdkYaml,
    pub make: makefile::MakeModel,
    /// When the repo has no Makefile (or ODK config) but does ship an edit
    /// ontology, this holds its filename (relative to `dir`). The plan is then
    /// the canonical stock release applied to that edit file.
    pub edit_file: Option<String>,
    /// True when `edit_file` was *discovered* (a plain `<id>.owl`/`.obo` in a
    /// non-ODK repo) rather than a real `<id>-edit.*`: the plan is the canonical
    /// stock release scaffolded for this ontology.
    pub seeded: bool,
    /// The repository's `owlmake.yaml`, when it is built from one. Its
    /// targets, imports and switches are threaded into the rules
    /// ([`OwnRules::Stated`]) and the rest of it laid over the plan
    /// ([`OwlmakeSpec::overlay`]); the file is read and never rewritten.
    pub spec: Option<OwlmakeSpec>,
    /// The standard build's configuration, when the rules come from owlmake's
    /// built-in rules for it rather than from a build file: a repository loaded
    /// through [`OdkRepo::load_with_builtin_rules`], or from an `owlmake.yaml`
    /// with the standard build. What [`OdkRepo::under`] resolves
    /// again under another switch value. `None` for a file that says
    /// `use_builtin_rules: false`.
    pub builtin: Option<builtin::Config>,
    /// With the built-in rules, the targets whose rules the repository changed
    /// in the build file generated for its configuration, or added to it: the
    /// rule for each is read from that file in place of the built-in one,
    /// before the rules the repository wrote in its `<id>.Makefile`. Empty
    /// for any other repository. See [`OdkRepo::plan_file`].
    changed_in_generated: Vec<String>,
    /// The variables bound before the rules were built — the ones a plan file
    /// states, and the edit file it names — kept so the same configuration can
    /// be resolved again under another value of a switch (see
    /// [`OdkRepo::under`]) and the two models differ by the
    /// switch alone. Nothing a run assigns is among them.
    pub seeded_vars: Vec<(String, String)>,
    /// The case each parameter named is taken to be of in this resolution of
    /// the configuration ([`OdkRepo::assuming`]); none, for the repository as
    /// a run that gives every parameter its default builds it.
    pub assumed: Vec<(String, crate::plan::Case)>,
    /// The values of switches this resolution of the configuration is made under
    /// ([`OdkRepo::under`]), and with it every further one: none, for the repository as its
    /// configuration has them.
    switched: std::collections::BTreeMap<String, String>,
    /// Whether its build is planned for the values of the switches it is read under, and for
    /// no other ([`OdkRepo::under`]).
    pub one_half: bool,
}

/// What the rules of a repository give ([`OdkRepo::worked_out`]): its plan, with the names
/// of the files its patterns name still to be read.
pub struct WorkedOut {
    plan: crate::plan::Plan,
    /// What there is to say of the lines of the configuration that the plan leaves out.
    pub left_out: Vec<String>,
}

/// The standard build a repository's file leans on ([`OdkRepo::plan_file`]).
struct Underlying {
    /// The options of the repository's configuration, under owlmake's names.
    options: serde_json::Map<String, serde_json::Value>,
    /// The repository read from the built-in rules for them, with the rules it changed in its
    /// generated build file ([`OdkRepo::changed_in_generated`]) and those it wrote itself.
    repo: OdkRepo,
    /// What those rules give.
    rules: WorkedOut,
}

/// Resolve a repository's build configuration: the main file, or each a make names one after
/// the other, with each file it includes read where its line stands. The standard one includes the override file
/// last, whose assignments and rules therefore win.
///
/// `flags` binds switches to a chosen value before the parse, because the
/// conditionals are evaluated as the file is read and so decide which rules the
/// model even has. It is how the SAME configuration is resolved a second time
/// under the other value of a switch, which is what lets a target carry the
/// recipe from the branch this resolution did not take.
fn parse_configuration(
    main_mk: &[PathBuf],
    dir: &Path,
    seeded: &[(String, String)],
    under: makefile::Under,
) -> Result<makefile::MakeModel> {
    telling_recipe_only_variables(under, &[], &|under| parse_configuration_under(main_mk, dir, seeded, under))
}

/// The configuration `resolve` reads, with the variables it assigns that only
/// its recipes read, where the plan can hand a run's value to each reading,
/// read as parameters of the build: a command line gives one another value,
/// and the steps that read it are given that value. Where `under` does not
/// name them, a first resolution tells which they are
/// ([`planner::recipe_only`]) and the configuration is resolved again with
/// them named, so that each is read as the run's value from its first line
/// on. A variable `held` names is none of them: the plan is written under its
/// value.
fn telling_recipe_only_variables(
    under: makefile::Under,
    held: &[&str],
    resolve: &dyn Fn(makefile::Under) -> Result<makefile::MakeModel>,
) -> Result<makefile::MakeModel> {
    // One that refers to the release version or the day where a plan cannot say what it
    // makes of it is read again with the value there.
    let resolve = |under: makefile::Under| -> Result<makefile::MakeModel> {
        let referring = resolve(under)?;
        if !referring.cannot_refer_to_the_release() {
            return Ok(referring);
        }
        let holding = resolve(makefile::Under { release_as_read: true, ..under })?;
        let is_refused = !holding.uncarried.borrow().is_empty();
        Ok(if is_refused { referring } else { holding })
    };
    if under.recipe_only.is_some() {
        return resolve(under);
    }
    let mut first = resolve(makefile::Under { recipe_only: Some(&[]), lists: makefile::Lists::Every, ..under })?;
    let of_the_other_halves = match under.flags.is_empty() {
        true => switches_the_other_halves_ask_for(&first, held, &|flags| {
            resolve(makefile::Under { flags, recipe_only: Some(&[]), lists: makefile::Lists::Every, ..under })
        })?,
        false => Vec::new(),
    };
    let names = match planner::recipe_only(&mut first) {
        Some(names) => names,
        None if first.lists_left().is_empty() && of_the_other_halves.is_empty() => return Ok(first),
        None => Default::default(),
    };
    let names = names.into_iter().filter(|name| !held.contains(&name.as_str()));
    let mut names: Vec<String> = names.collect();
    names.extend(of_the_other_halves.into_iter().filter(|name| !names.contains(name)).collect::<Vec<_>>());
    resolve(makefile::Under { recipe_only: Some(&names), ..under })
}

/// The switches of the imports and the mirrors that `first`, a configuration as it is read for
/// its plan, assigns and reads nowhere, and that recipes alone read where another switch has its
/// other value: the rule of a mirror stands inside `ifeq ($(MIR),true)`, with `MIR = false`, and
/// its recipe asks for `IMP`. A run may give such a one any value, whichever value it gives the
/// other. `there` reads the configuration under the value of a switch; it is read again only
/// where a conditional holds the name of one that nothing reads.
fn switches_the_other_halves_ask_for(
    first: &makefile::MakeModel,
    held: &[&str],
    there: &dyn Fn(&[(&str, &str)]) -> Result<makefile::MakeModel>,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for name in planner::IMPORT_SWITCHES.into_iter().filter(|name| !held.contains(name) && first.assigns_and_never_reads(name)) {
        let mut asked = false;
        let mut elsewhere = false;
        for tested in first.switches_around(name) {
            let other = first.other_value(tested);
            let mut half = there(&[(tested, &other)])?;
            let is_the_recipes = planner::recipe_only(&mut half).is_some_and(|names| names.contains(name));
            asked |= is_the_recipes;
            elsewhere |= !is_the_recipes && !half.assigns_and_never_reads(name);
        }
        if asked && !elsewhere {
            out.push(name.to_string());
        }
    }
    Ok(out)
}

fn parse_configuration_under(
    main_mk: &[PathBuf],
    dir: &Path,
    seeded: &[(String, String)],
    under: makefile::Under,
) -> Result<makefile::MakeModel> {
    let mut make = makefile::MakeModel::parse_files_with_flags(main_mk, dir, seeded, under)?;
    // A recipe's shell — including the `$(shell …)`/backtick substitutions
    // evaluated for it — runs with the configuration's own directory as its
    // working directory; record it so relative paths resolve there rather than
    // against the process cwd.
    make.base_dir = Some(dir.to_path_buf());
    make.refuse_files_not_read();
    make.refuse_a_search_by_vpath();
    if under.flags.is_empty() {
        make.take_switches_of_another_half();
    }
    // The release version is a run input too, so the configuration resolves it to
    // a reference and records what it defaults to.
    make.name_targets_with_a_percent();
    make.name_prerequisites_as_ruled();
    make.join_pattern_rules();
    make.state_plugins();
    make.state_additions(under.first);
    make.bind_release_version();
    make.hold_what_defaults_say();
    make.hold_what_is_assigned_after_a_rule_needs_it();
    make.hold_what_decides_the_rule_of_a_target();
    Ok(make)
}

/// The configuration `read` gives under the cases of its parameters named to it, and those
/// under which no line of it stops the build (`$(error …)`): none where it goes on with
/// every parameter at its default. With `ifndef X` around such a line, what a plan states is
/// the build of a run that gives `X`; what the others stop with is stated beside it
/// ([`crate::plan::Plan::stops`]). `from` are the cases to begin with.
///
/// One that stops under every case tried is given as it is read under those, and is
/// refused where it is planned.
#[allow(clippy::type_complexity)]
fn past_what_stops_it(
    from: &[(String, crate::plan::Case)],
    read: &dyn Fn(&[(String, crate::plan::Case)]) -> Result<makefile::MakeModel>,
) -> Result<(makefile::MakeModel, Vec<(String, crate::plan::Case)>)> {
    const MOST_READ: usize = 32;
    let first = read(from)?;
    if first.stops().is_none() {
        return Ok((first, from.to_vec()));
    }
    let mut left = first.ways_past_the_stop(from);
    let mut tried: Vec<Vec<(String, crate::plan::Case)>> = Vec::new();
    while let Some(mut cases) = left.pop().filter(|_| tried.len() < MOST_READ) {
        cases.sort();
        if tried.contains(&cases) {
            continue;
        }
        let make = read(&cases)?;
        if make.stops().is_none() {
            return Ok((make, cases));
        }
        left.extend(make.ways_past_the_stop(&cases));
        tried.push(cases);
    }
    Ok((first, from.to_vec()))
}

/// Resolve a repository's build configuration from the rules owlmake supplies:
/// the standard build its configuration implies — or nothing, for a repository
/// whose build is all its own — then the rules the repository wrote itself,
/// which win. The same two layers, in the same order, as [`parse_configuration`]
/// reads from files.
fn configuration(
    standard: Option<&builtin::Config>,
    dir: &Path,
    seeded: &[(String, String)],
    under: makefile::Under,
    own: OwnRules,
) -> Result<makefile::MakeModel> {
    // A variable the file states with its value (`assigned`) is one the plan is
    // written under, as it was where the build configuration was read: a
    // reading of it in a target the file states its own way holds the value,
    // so what is left of the standard build no longer tells it from one only
    // recipes read.
    let held: Vec<&str> = match own {
        OwnRules::Stated(spec) => spec.assigned.keys().map(String::as_str).collect(),
        OwnRules::File(_) => Vec::new(),
    };
    telling_recipe_only_variables(under, &held, &|under| configuration_under(standard, dir, seeded, under, own))
}

fn configuration_under(
    standard: Option<&builtin::Config>,
    dir: &Path,
    seeded: &[(String, String)],
    under: makefile::Under,
    own: OwnRules,
) -> Result<makefile::MakeModel> {
    let mut make = match standard {
        Some(config) => builtin::model(config, dir, seeded, under)?,
        None => makefile::MakeModel::with_flags(dir, seeded, under),
    };
    match own {
        OwnRules::File(changed) => {
            // The rules the repository changed in its generated build file, as
            // that file states them under this resolution's switches. Where it
            // has no rule for a target here, the target has none either.
            let own = standard.map(|config| format!("{}.Makefile", config.id)).unwrap_or_default();
            if !changed.is_empty() {
                let generated = makefile::MakeModel::parse_without(&dir.join("Makefile"), &own, seeded, under)?;
                for target in changed {
                    match generated.rules.get(target) {
                        Some(rule) => make.rules.insert(target.clone(), rule.clone()),
                        None => make.rules.remove(target),
                    };
                }
            }
            if standard.is_some() {
                let own_rules = dir.join(&own);
                make.defined_again.clear();
                if own_rules.exists() {
                    make.overlay_file(&own_rules)?;
                }
            }
        }
        // A resolved target has no recipe to read — the planner takes its steps as
        // recorded — but the graph still has to know the target and what it needs.
        OwnRules::Stated(spec) => {
            make.phony.extend(spec.phony.iter().cloned());
            // The repository's own switches take the values it gives them, as its
            // own assignments did; what the run bound still wins.
            for (name, value) in &spec.gating_flags {
                let tested_by_recipes = make.tested_by_recipes_alone(name) && !spec.has_a_rule_under(name);
                if !make.command_line_vars.contains(name) {
                    make.vars.insert(name.clone(), makefile::Variable::recursive(value.as_str()));
                }
                // The recipes of the standard build test it, and no conditional: it is the
                // switch of what those recipes make, and no rule stands under it. One that a
                // rule of the repository's own stands under is a switch as any other is.
                if tested_by_recipes {
                    make.switch_of_the_engines(name);
                    continue;
                }
                // Read as a conditional reads it: what the file states a switch to be puts
                // its value in no step.
                let value = make.value_compared(name);
                make.cond_vars.entry(name.clone()).or_insert(value);
            }
            for (name, words) in &spec.switch_words {
                make.state_switch_words(name, words);
            }
            for c in &spec.captures {
                make.add_capture(&c.name, &c.capture);
            }
            for (special, names) in [(".DELETE_ON_ERROR", spec.delete_on_error.then(Vec::new)), (
                ".PRECIOUS",
                (!spec.precious.is_empty()).then(|| {
                    spec.precious.iter().map(|name| name.replacen(crate::plan::stems::STEM, "%", 1)).collect()
                }),
            )] {
                if let Some(prereqs) = names {
                    make.add_rule(makefile::Rule { targets: vec![special.to_string()], prereqs, ..Default::default() });
                }
            }
            if !(spec.transient_targets.is_empty() && spec.listed_on_the_way.is_empty()) {
                make.add_rule(makefile::Rule {
                    targets: vec![makefile::NOT_KEPT.to_string()],
                    prereqs: spec.transient_targets.iter().chain(&spec.listed_on_the_way).cloned().collect(),
                    order_only: Vec::new(),
                    recipe: Vec::new(),
                    guards: Vec::new(),
                    ..Default::default()
                });
            }
            // A pattern target is a pattern rule, with `%` where its text stands.
            // One that `extends` comes after the rules the standard build has, as a
            // rule in a repository's own Makefile does; any other replaces those for
            // its pattern, and stands in the place of the first of them, unless it
            // says its rule is defined again. The file may state one pattern more
            // than once.
            let pattern = |text: &String| text.replacen(crate::plan::stems::STEM, "%", 1);
            let replaces = |t: &&crate::spec::ArtefactSpec| crate::plan::stems::holds_stem(&t.target) && !t.extends;
            let replaced: std::collections::BTreeSet<String> =
                spec.targets.iter().filter(replaces).map(|t| pattern(&t.target)).collect();
            let again: std::collections::BTreeSet<String> =
                spec.targets.iter().filter(|t| t.defined_again).map(|t| pattern(&t.target)).collect();
            // Those the standard rule still holds the place of.
            let mut placed: std::collections::BTreeSet<String> = Default::default();
            make.pattern_rules.retain(|r| match r.targets.iter().find(|p| replaced.contains(*p)) {
                Some(p) => !again.contains(p) && placed.insert(p.clone()),
                None => true,
            });
            for (at, t) in spec.targets.iter().enumerate() {
                // A target that exists only under a group's switch makes the
                // switch one of the build's, as the conditional around its rule
                // did.
                let guards: Vec<String> =
                    t.when.iter().map(|g| crate::plan::switch_named(spec.gating_flags.keys(), g)).collect();
                // A module whose recipe tests the switch is no rule under a conditional.
                let is_of_a_conditional =
                    |name: &&String| spec.has_a_rule_under(name) || !make.tested_by_recipes_alone(name);
                let of_conditionals: Vec<String> = guards.iter().filter(is_of_a_conditional).cloned().collect();
                make.switch_vars.extend(of_conditionals);
                if crate::plan::stems::holds_stem(&t.target) {
                    let target = pattern(&t.target);
                    if !t.steps.is_empty() {
                        make.stated.insert(target.clone());
                    }
                    // What a build makes from it on the way to something else
                    // stays, unless the file says it goes.
                    if !spec.transient_targets.contains(&t.target) {
                        make.add_rule(makefile::Rule {
                            targets: vec![makefile::KEPT.to_string()],
                            prereqs: vec![target.clone()],
                            order_only: Vec::new(),
                            recipe: Vec::new(),
                            guards: Vec::new(),
                            ..Default::default()
                        });
                    }
                    let has_a_place = !t.extends && placed.remove(&target);
                    let mut rule = makefile::Rule {
                        targets: vec![target],
                        guards,
                        double_colon: t.terminal,
                        stated: Some(makefile::Stated {
                            at,
                            has_a_rule: !t.missing_rule,
                            only_for: t.only_for.clone(),
                            not_for: t.not_for.iter().map(pattern).collect(),
                        }),
                        ..Default::default()
                    };
                    let [needs, order_only] =
                        [&t.needs, &t.order_only].map(|names| names.iter().map(pattern).collect::<Vec<String>>());
                    rule.need_in_order(&needs, &order_only);
                    match has_a_place {
                        true => make.replace_pattern_rule(rule),
                        false => make.add_rule(rule),
                    }
                    continue;
                }
                // One that extends the standard target with no prerequisite is
                // that target as it stands, which the file only releases: the
                // rule that makes it, a pattern rule among them, is still the
                // standard build's.
                if t.extends && t.needs.is_empty() && t.order_only.is_empty() {
                    continue;
                }
                let mut rule = makefile::Rule { targets: vec![t.target.clone()], guards, ..Default::default() };
                rule.need_in_order(&t.needs, &t.order_only);
                if t.extends {
                    // Its prerequisites join the standard target's.
                    make.add_rule(rule);
                } else {
                    // The whole of how the target is built, prerequisites and all.
                    make.stated.insert(t.target.clone());
                    make.read_dollars_in(rule.prereqs.iter().chain(&rule.order_only));
                    make.rules.insert(t.target.clone(), rule);
                }
            }
            make.mirrors_made_of = spec.imports.iter().filter_map(crate::spec::ImportSpec::mirror_made_of).collect();
        }
    }
    make.refuse_files_not_read();
    make.refuse_a_search_by_vpath();
    if under.flags.is_empty() {
        make.take_switches_of_another_half();
    }
    make.name_targets_with_a_percent();
    make.name_prerequisites_as_ruled();
    make.join_pattern_rules();
    make.state_plugins();
    make.state_additions(under.first);
    make.bind_release_version();
    make.hold_what_defaults_say();
    make.hold_what_is_assigned_after_a_rule_needs_it();
    make.hold_what_decides_the_rule_of_a_target();
    Ok(make)
}

/// Where the rules a repository wrote itself come from.
#[derive(Clone, Copy)]
enum OwnRules<'a> {
    /// Its `<id>.Makefile`, after the rules of the targets named here, which
    /// it changed in the build file generated for its configuration or added
    /// to it.
    File(&'a [String]),
    /// What its `owlmake.yaml` states: its targets and phony names, the values
    /// of its own switches, and which of its targets are intermediates.
    Stated(&'a OwlmakeSpec),
}

impl OdkRepo {
    /// [`load`](Self::load), with the standard build taken from owlmake's built-in
    /// rules rather than read from a generated Makefile. `path` is the repository
    /// root or its ontology directory.
    pub fn load_with_builtin_rules(path: &Path) -> Result<OdkRepo> {
        Self::load_builtin(path, Vec::new())
    }

    /// The repository at `path` as the file [`OdkRepo::spec_for`] writes for
    /// it is written from: the built-in rules, with the rules it changed in its
    /// generated build file and the rules it wrote itself, where the file keeps
    /// the standard build; its build configuration as it stands where the file
    /// states the whole build.
    pub fn load_as_its_file_is_written(path: &Path) -> Result<OdkRepo> {
        let repo = Self::load(path)?;
        let full = repo.plan(&[])?;
        match repo.builtin_rules_underlie(&full) {
            Some(underlying) => Ok(underlying.repo),
            None => Ok(repo),
        }
    }

    /// As [`load_with_builtin_rules`](Self::load_with_builtin_rules), with the
    /// rule for each of `changed` read from the repository's generated build
    /// file ([`OdkRepo::changed_in_generated`]).
    fn load_builtin(path: &Path, changed: Vec<String>) -> Result<OdkRepo> {
        let dir = resolve_ontology_dir(path)?;
        let yaml_path = find_odk_yaml(&dir)?;
        let text = std::fs::read_to_string(&yaml_path)?;
        let release = generated_by(&dir);
        let config = builtin::Config::parse_odk(&text, release)
            .with_context(|| format!("reading {}", yaml_path.display()))?;
        let (make, assumed) = past_what_stops_it(&[], &|cases| {
            let under = makefile::Under { cases, ..Default::default() };
            configuration(Some(&config), &dir, &[], under, OwnRules::File(&changed))
        })?;
        let mut yaml = parse_odk_yaml(&text, &yaml_path, release)?;
        if yaml.release_artefacts.is_empty() {
            yaml.release_artefacts = vec!["base".to_string(), "full".to_string()];
        }
        let root = project_root(&dir);
        Ok(OdkRepo {
            built: Default::default(),
            captured: Default::default(),
            claims: Default::default(),
            folders: Default::default(),
            pretended: Default::default(),
            failed: Default::default(),
            dir,
            root,
            build_files: Vec::new(),
            given_by_others: Default::default(),
            yaml,
            make,
            edit_file: None,
            seeded: false,
            seeded_vars: Vec::new(),
            assumed,
            switched: Default::default(),
            one_half: false,
            spec: None,
            builtin: Some(config),
            changed_in_generated: changed,
        })
    }

    /// Locate and load an ODK repo from a path that is either the repo root,
    /// the `src/ontology` directory, or the `-odk.yaml` file itself.
    ///
    /// The configuration is read as the repository states it: nothing a run
    /// assigns reaches the reading, so the plan is the same whoever asks for it.
    pub fn load(path: &Path) -> Result<OdkRepo> {
        // Precedence:
        //  1. a real ODK config (`Makefile` / `<id>-odk.yaml`) — regenerate the
        //     plan from it (`owlmake.json` is an output);
        //  2. else the repo's `owlmake.json` — the owlmake-native repo, built
        //     straight from that spec as the source of truth;
        //  3. else a bare edit/seed ontology — synthesize the stock release.
        // So `owlmake.json` beats the edit/seed fallback (a `seed`ed repo keeps
        // its hand-authored plan) but never overrides a real ODK build.
        let resolved = resolve_ontology_dir(path);
        let has_odk_config = resolved
            .as_ref()
            .ok()
            .map(|d| d.join("Makefile").exists() || has_odk_yaml(d))
            .unwrap_or(false);
        if !has_odk_config {
            if let Some(spec_path) = find_owlmake_json(path)? {
                return Self::load_from_spec(&spec_path);
            }
        }
        let dir = resolved?;
        if !dir.join("Makefile").exists() {
            // No Makefile: fall back to a stock release over the edit file, if
            // one is present (many repos commit only `<id>-edit.<fmt>`). The id is
            // taken from the edit filename; the release plan is synthesized in
            // `planner::build`.
            if let Some(edit) = find_edit_file(&dir) {
                // Prefer the repo's OWN `<id>-odk.yaml` when it has one, and
                // synthesize a stock config from the edit FILENAME only when
                // there is none. A repo can ship an ODK yaml without a Makefile,
                // and its declared components, imports and patterns have to reach
                // the plan rather than being dropped for a bare release.
                // A configuration that is present is the configuration: one
                // that cannot be read stops the plan rather than standing aside
                // for the stock one.
                let yaml = match find_odk_yaml(&dir) {
                    Ok(yaml_path) => read_odk_yaml(&yaml_path)?,
                    Err(_) => OdkYaml {
                        id: edit_id(&edit),
                        title: None,
                        reasoner: Some("ELK".into()),
                        release_artefacts: vec!["base".to_string(), "full".to_string()],
                        primary_release: None,
                        export_formats: vec!["owl".into(), "obo".into(), "json".into()],
                        import_group: None,
                        components: None,
                        use_dosdps: false,
                    },
                };
                let root = project_root(&dir);
                return Ok(OdkRepo {
                    built: Default::default(),
                    captured: Default::default(),
            claims: Default::default(),
            folders: Default::default(),
            pretended: Default::default(),
                    failed: Default::default(),
                    dir,
                    root,
                    build_files: Vec::new(),
            given_by_others: Default::default(),
                    yaml,
                    make: makefile::MakeModel::default(),
                    edit_file: Some(edit),
                    seeded: false,
                    seeded_vars: Vec::new(),
                    assumed: Vec::new(),
                    switched: Default::default(),
                    one_half: false,
                    spec: None,
                    builtin: None,
                    changed_in_generated: Default::default(),
                });
            }
            // No edit file either: a non-ODK repo that just ships its ontology as
            // a plain `<id>.owl`/`.obo` (Protégé/OnToology projects). Treat that
            // file as the seed and synthesize the canonical stock release over
            // it, so the ontology builds without any build files of its own.
            if let Some((id, seed)) = find_seed_file(&dir) {
                status!(
                    "plan: no ODK layout; seeding a stock release from `{seed}` \
                     (as `odk seed` would for a new `{id}` setup)"
                );
                let yaml = OdkYaml {
                    id,
                    title: None,
                    reasoner: Some("ELK".into()),
                    release_artefacts: vec!["base".to_string(), "full".to_string()],
                    primary_release: None,
                    export_formats: vec!["owl".into(), "obo".into(), "json".into()],
                    import_group: None,
                    components: None,
                    use_dosdps: false,
                };
                let root = project_root(&dir);
                return Ok(OdkRepo {
                    built: Default::default(),
                    captured: Default::default(),
            claims: Default::default(),
            folders: Default::default(),
            pretended: Default::default(),
                    failed: Default::default(),
                    dir,
                    root,
                    build_files: Vec::new(),
            given_by_others: Default::default(),
                    yaml,
                    make: makefile::MakeModel::default(),
                    edit_file: Some(seed),
                    seeded: true,
                    seeded_vars: Vec::new(),
                    assumed: Vec::new(),
                    switched: Default::default(),
                    one_half: false,
                    spec: None,
                    builtin: None,
                    changed_in_generated: Default::default(),
                });
            }
            bail!(
                "no Makefile and no `<id>-edit.{{obo,owl,ofn}}` in {}",
                dir.display()
            );
        }
        let root = project_root(&dir);
        Ok(Self::from_configuration(dir, root, Vec::new())?.saying_what_it_noted())
    }

    /// This repository, once what reading its configuration had to say of the lines is said.
    fn saying_what_it_noted(self) -> OdkRepo {
        self.make.noted().iter().for_each(|note| status!("{note}"));
        self
    }

    /// The repository whose rules are in `build_files`, where a make that runs in `dir` names
    /// any, else in the file it reads by itself. `root` is where its plan file stands. The
    /// configuration of the ODK is that of the second.
    fn from_configuration(dir: PathBuf, root: PathBuf, build_files: Vec<PathBuf>) -> Result<OdkRepo> {
        let main_mk = main_files(&dir, &build_files);
        let odk_yaml = || find_odk_yaml(&dir).ok().filter(|_| build_files.is_empty());
        let read = |under: makefile::Under| -> Result<makefile::MakeModel> {
            let mut make = parse_configuration(&main_mk, &dir, &[], under)?;
            // Without an ODK configuration, `ONT` is the ontology's id only where the
            // configuration reads it. An `ONT` nothing reads changes nothing make
            // does, so it changes nothing the plan does: the build has no id, names
            // no product after one, and a bare build is its default goal.
            if odk_yaml().is_none() && !configuration_reads_ont(&main_mk, &dir, &[], &make) {
                make.vars.remove("ONT");
            }
            Ok(make)
        };
        let (make, assumed) = past_what_stops_it(&[], &|cases| read(makefile::Under { cases, ..Default::default() }))?;

        // The ODK `<id>-odk.yaml` is the preferred config, but many repos (GO,
        // MONDO, …) commit only the generated Makefile. The ODK Makefile encodes
        // everything owlmake needs for a cached run — `$(ONT)`, `$(IMPORTS)`,
        // `$(COMPONENTS)`, `$(MAIN_PRODUCTS)`, `$(REASONER)` — so synthesize the
        // config from it when no yaml is present.
        let mut yaml: OdkYaml = match odk_yaml() {
            Some(yaml_path) => match odk_options(&std::fs::read_to_string(&yaml_path)?, generated_by(&dir)) {
                Ok(y) => y,
                // An `<id>-odk.yaml` that cannot be read doesn't block the build: the
                // generated Makefile encodes the same information, so the config is
                // synthesized from it.
                Err(e) => {
                    status!(
                        "plan: {} is malformed ({e}); using the Makefile instead",
                        yaml_path.display()
                    );
                    synthesize_yaml_from_make(&make)
                }
            },
            None => synthesize_yaml_from_make(&make),
        };
        // An omitted `release_artefacts` key means `[base, full]`, and the plan
        // has to carry that default: the primary `<id>.owl` is built *from*
        // `<id>-full.owl` (and many repos — e.g. ECTO — override the
        // `<id>-full.owl` recipe itself), so without this the full artefact is
        // never a build target and the primary is produced from a missing input.
        if yaml.release_artefacts.is_empty() {
            yaml.release_artefacts = vec!["base".to_string(), "full".to_string()];
        }

        let mut repo = OdkRepo {
            built: Default::default(),
            captured: Default::default(),
            claims: Default::default(),
            folders: Default::default(),
            pretended: Default::default(),
            failed: Default::default(),
            dir: dir.clone(),
            root,
            build_files: build_files.clone(),
            given_by_others: Default::default(),
            yaml,
            make,
            edit_file: None,
            seeded: false,
            seeded_vars: Vec::new(),
            assumed,
            switched: Default::default(),
            one_half: false,
            spec: None,
            builtin: None,
            changed_in_generated: Default::default(),
        };
        // A switch left to the run is one of the engines' where the build has any.
        if repo.make.tests_a_switch_of_the_run() && planner::makes_with_an_engine(&repo.to_plan()) {
            repo.make = read(makefile::Under { engines: true, cases: &repo.assumed, ..Default::default() })?;
        }
        Ok(repo)
    }

    /// What the repository at `path` commits as its `owlmake.yaml`: its options,
    /// and what it builds beyond the standard build for them — see
    /// [`OdkRepo::plan_file`].
    pub fn spec_for(path: &Path) -> Result<OwlmakeSpec> {
        let repo = Self::load(path)?;
        let full = repo.plan(&[])?;
        repo.plan_file(&full)
    }

    /// A repository built from its `owlmake.yaml`, with `root` the directory the
    /// file lives in and `dir` the ontology directory. The one way a file is read.
    ///
    /// The file's options resolve to the standard build, or to nothing when it
    /// says `use_builtin_rules: false`; its targets, imports and switches are
    /// threaded into those rules, and the rest of what it states is laid over
    /// the plan by [`OdkRepo::plan`]. Every stated variable, and the edit file it
    /// names, is bound before the rules are built, so the rules read them too. The
    /// variable the edit file has is `SRC`, which the standard build always has, and
    /// a build of the repository's own where its file says so (`assigned`).
    pub fn from_file(spec: OwlmakeSpec, root: PathBuf, dir: PathBuf) -> Result<OdkRepo> {
        spec.check()?;
        let config = spec
            .use_builtin_rules
            .then(|| builtin::Config::from_options(spec.options(), spec.standard_build.unwrap_or_default()))
            .transpose()?
            .map(|config| config.emulating(spec.emulated_odk_release()));
        if let Some(line) = config.as_ref().and_then(|c| makefile::including_line(&c.custom_makefile_header)) {
            bail!("`custom_makefile_header` includes a file (`{line}`), and a build is stated by this one alone: state what that file says here");
        }
        // An import stated its own way is one of the standard build's imports,
        // built differently: one the configuration does not list would be a module
        // nothing merges.
        if let Some(config) = &config {
            for import in &spec.imports {
                // A mirror made into no module is the repository's own, and the
                // products list only what is made into one.
                let mirror_only = import.output.is_empty() && import.steps.is_empty();
                if !mirror_only && !config.import_ids().contains(&import.id.as_str()) {
                    bail!(
                        "`imports` states `{}`, which `import_group` does not list: add it there, \
                         and state under `imports` only how it is built",
                        import.id
                    );
                }
            }
        }
        let mut seeded: Vec<(String, String)> =
            spec.variables.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        if let Some(edit) = &spec.edit_file {
            if config.is_some() || spec.assigned.contains_key("SRC") {
                seeded.push(("SRC".to_string(), edit.clone()));
            }
        }
        let make = configuration(config.as_ref(), &dir, &seeded, makefile::Under::default(), OwnRules::Stated(&spec))?;
        // The same options, as the parts of the planner that read the
        // configuration directly hold them.
        let mut yaml: OdkYaml = match &config {
            Some(config) => OdkYaml::of_options(spec.options(), config.standard)?,
            // A build of the repository's own lists every import itself; the
            // products enumerate them for the planner, which takes each import
            // as stated.
            None => {
                let products: Vec<ImportProduct> = spec
                    .imports
                    .iter()
                    .map(|i| {
                        i.product
                            .clone()
                            .unwrap_or_else(|| ImportProduct { id: i.id.clone(), ..Default::default() })
                    })
                    .collect();
                OdkYaml {
                    id: spec.id.clone(),
                    reasoner: None,
                    import_group: (!products.is_empty() || spec.use_base_merging).then(|| ImportGroup {
                        use_base_merging: spec.use_base_merging,
                        exclude_iri_patterns: spec.exclude_iri_patterns.clone(),
                        slme_individuals: spec.slme_individuals.clone(),
                        products,
                    }),
                    ..Default::default()
                }
            }
        };
        if config.is_some() && yaml.release_artefacts.is_empty() {
            yaml.release_artefacts = vec!["base".to_string(), "full".to_string()];
        }
        Ok(OdkRepo {
            built: Default::default(),
            captured: Default::default(),
            claims: Default::default(),
            folders: Default::default(),
            pretended: Default::default(),
            failed: Default::default(),
            dir,
            root,
            yaml,
            make,
            edit_file: None,
            seeded: false,
            seeded_vars: seeded,
            assumed: Vec::new(),
            switched: Default::default(),
            one_half: false,
            build_files: spec.build_file.clone(),
            given_by_others: Default::default(),
            spec: Some(spec),
            builtin: config,
            changed_in_generated: Default::default(),
        })
    }

    fn load_from_spec(spec_path: &Path) -> Result<OdkRepo> {
        status!(
            "make: building from the plan file {} (no ODK layout found)",
            spec_path.display()
        );
        Self::from_plan_file(spec_path)
    }

    /// The repository built from the plan file at `spec_path`, resolved from
    /// that file and nothing else: the same repository whether or not a build
    /// configuration is still in the tree beside it.
    pub fn from_plan_file(spec_path: &Path) -> Result<OdkRepo> {
        let parsed = crate::spec::load(spec_path)?;
        // `owlmake.yaml` is written at the repo ROOT, but every path inside it is
        // relative to the ONTOLOGY DIRECTORY — `src/ontology` in an ODK layout — so
        // the two are resolved separately. Taking the spec file's own directory for
        // both would make a plan-only build of an ODK repo look for `imports/…`,
        // `components/…` and the edit file at the root, find none of them, and
        // report the release uncovered.
        let (root, dir) = crate::spec::exec_dir(spec_path);
        let named = crate::spec::PlanFormat::of_path(spec_path).file_name_for(&parsed.build_file);
        if spec_path.file_name() != Some(named.as_ref()) {
            bail!(
                "{} says that it is of the build {}, and the plan file of that one is called {named}",
                spec_path.display(),
                match parsed.build_file.is_empty() {
                    false => format!("a make names by {} (`build_file`)", elsewhere::as_options(&parsed.build_file)),
                    true => "a make runs that names no file (it states no `build_file`)".to_string(),
                }
            );
        }
        Self::from_file(parsed, root, dir)
    }

    /// The targets this repository's file states, taken as written in place of
    /// planning the target of that name.
    pub(crate) fn own_targets(&self) -> &[crate::spec::ArtefactSpec] {
        self.spec.as_ref().map(|s| s.targets.as_slice()).unwrap_or(&[])
    }

    /// The pattern target its file states that `rule` stands for: the rule
    /// [`configuration`] made of it.
    pub(crate) fn own_pattern_target(&self, rule: &makefile::Rule) -> Option<&crate::spec::ArtefactSpec> {
        self.own_targets().get(rule.stated.as_ref()?.at)
    }

    /// The imports its file states, each taken as written.
    pub(crate) fn own_imports(&self) -> &[crate::spec::ImportSpec] {
        self.spec.as_ref().map(|s| s.imports.as_slice()).unwrap_or(&[])
    }

    /// Whether its file says what value it is written under for the variable `name`, which a
    /// conditional tests.
    pub(crate) fn states_what_is_tested(&self, name: &str) -> bool {
        self.spec.as_ref().is_some_and(|spec| spec.gating_flags.contains_key(name))
    }

    /// The pattern products its file states.
    pub(crate) fn own_dosdp(&self) -> Option<&crate::spec::DosdpSpec> {
        self.spec.as_ref().and_then(|s| s.dosdp.as_ref())
    }

    /// A build of the repository's own: its file states everything and no
    /// standard build underlies it, so nothing is derived from a convention —
    /// not the edit file, not the catalog, not the pattern directory.
    pub(crate) fn own_build(&self) -> bool {
        self.spec.is_some() && self.builtin.is_none()
    }

    /// What this repository commits as its `owlmake.yaml`, given `full`, the plan
    /// its build configuration resolves to: its options, and what it builds
    /// beyond the standard build for them.
    ///
    /// The standard build underlies the file when the repository has a
    /// configuration and the build file generated from it says nothing the
    /// configuration does not, so that the standard build for those options IS its
    /// build — nothing, that is, but the rules of targets the repository changed
    /// in that file or added to it ([`OdkRepo::changed_in_generated`]). Those are
    /// its own, as the rules it wrote in its `<id>.Makefile` are, and the file
    /// states the targets they make. Otherwise — no configuration, a build file
    /// generated by another release than a standard build follows, or
    /// one that differs in more than the rules of its targets — the file says
    /// `use_builtin_rules: false` and states the whole build, and why is reported.
    ///
    /// "Beyond" is measured, not declared: the build is planned from the base the
    /// file names alone, and what differs is stated ([`OwlmakeSpec::state_build`]);
    /// then the file as it stands is resolved and what that still does not derive
    /// is stated too ([`OwlmakeSpec::state_rest`]). That catches what reading the
    /// repository's own rules for targets would miss — a standard target that came
    /// out differently because the repository reassigned a variable it reads — and
    /// leaves out everything the file's own statements imply
    /// ([`OwlmakeSpec::state_what_is_not_implied`]).
    pub fn plan_file(&self, full: &crate::plan::Plan) -> Result<OwlmakeSpec> {
        let standard = self.builtin_rules_underlie(full);
        let options = match &standard {
            Some(underlying) => underlying.options.clone(),
            None => {
                let mut only_id = serde_json::Map::new();
                only_id.insert("id".into(), full.id.clone().into());
                only_id
            }
        };
        let mut spec = OwlmakeSpec::for_options(options, standard.is_some())?;
        spec.build_file = self.build_files.clone();
        // The one a file has that names none goes without saying.
        spec.standard_build = standard
            .as_ref()
            .map(|_| builtin::StandardBuild::of_release(generated_by(&self.dir)))
            .filter(|build| *build != builtin::StandardBuild::default());
        // The release whose conventions the outputs follow is the file's to
        // state, and the standard build reads it: stated before the standard
        // build is resolved, so that nothing it implies is stated a second time.
        if standard.is_some() {
            spec.emulate_odk_version = full
                .emulate_odk_version
                .map(|(major, minor, patch)| format!("{major}.{minor}.{patch}"));
        }
        // The base the file names, with nothing else stated, and the build the
        // repository has: the standard build for its options plus the rules it
        // changed in its generated build file and the rules it wrote itself, or
        // the whole of what its build file resolves to.
        // Each plan here holds a stand-in where a listed name would be: the
        // file states what is made from a pattern, never the names. A file that states what
        // another one did has the plan of that.
        let resolved: std::cell::RefCell<Vec<(String, Rc<crate::plan::Plan>)>> = Default::default();
        let resolve = |spec: &OwlmakeSpec| -> Result<Rc<crate::plan::Plan>> {
            let states = serde_json::to_string(spec).context("internal: a plan file did not serialize while it was written")?;
            if let Some((_, plan)) = resolved.borrow().iter().find(|(stated, _)| *stated == states) {
                return Ok(plan.clone());
            }
            let plan = Rc::new(OdkRepo::from_file(spec.clone(), self.root.clone(), self.dir.clone())?.symbolic_plan(&[])?);
            resolved.borrow_mut().push((states, plan.clone()));
            Ok(plan)
        };
        let mut mirrors_others_need = Default::default();
        let mut defined_again = std::collections::BTreeSet::new();
        let on_the_standard = standard.is_some();
        let mine = match standard {
            Some(Underlying { repo: own, rules, .. }) => {
                mirrors_others_need = own.to_plan().make.mirrors_others_need().clone();
                let spelled = |pattern: &String| crate::plan::percent_replaced(pattern, crate::plan::stems::STEM);
                defined_again.extend(own.make.defined_again.iter().map(spelled));
                // The reasoner is an option every rule reads as `REASONER`, so
                // rules of its own that give the variable another value state
                // the option. The recipes of the `odk-1.5` build name the reasoner.
                let reasoner = own.to_plan().make.expand("$(REASONER)").trim().to_string();
                if own.builtin.as_ref().is_some_and(|config| !config.is_1_5() && config.reasoner != reasoner) {
                    spec.options.insert("reasoner".into(), reasoner.into());
                }
                rules.plan
            }
            None => self.symbolic_plan(&[])?,
        };
        let base = match on_the_standard {
            true => resolve(&spec)?,
            false => Default::default(),
        };
        let mine = &mine;
        spec.state_build(mine, &base, &defined_again);
        let derived = resolve(&spec)?;
        spec.state_rest(mine, &derived);
        let mut whole = resolve(&spec)?;
        if spec.state_what_came_out_otherwise(mine, &whole) {
            whole = resolve(&spec)?;
        }
        // A variable the file holds to its value is held to it in the standard
        // targets too. One that is another target than the file's base gives in
        // that alone follows from the file, which does not state it. One that a
        // pattern target of the file makes is the repository's own, and stated.
        if !spec.assigned.is_empty() {
            use crate::plan::stems::{Stem, STEM};
            let (stated, base) = (builtin::comparable(&whole), builtin::comparable(&base));
            let named = |t: &crate::spec::ArtefactSpec| format!("target {}", t.target);
            let is_standard = |t: &crate::spec::ArtefactSpec| {
                let made = |by: &crate::spec::ArtefactSpec| Stem::of(&by.target, STEM, &t.target).is_some();
                !t.extends && base.contains_key(&named(t)) && !spec.targets.iter().any(made)
            };
            let mut short = spec.clone();
            short.targets.retain(|t| !is_standard(t));
            if short.targets.len() < spec.targets.len() {
                let implied = builtin::comparable(&*resolve(&short)?);
                let is_implied = |t: &crate::spec::ArtefactSpec| implied.get(&named(t)) == stated.get(&named(t));
                short.targets = spec.targets.iter().filter(|t| !is_standard(t) || !is_implied(t)).cloned().collect();
                if short.targets.len() < spec.targets.len() && builtin::comparable(&*resolve(&short)?) == stated {
                    spec = short;
                }
            }
        }
        // Of the switches a target is said to exist under, and of the variables,
        // those the file implies without saying them are left out: a module is
        // of the `imports` group because it is an import's, whatever switch the
        // repository has.
        let mut short = spec.clone();
        short.targets.iter_mut().for_each(|t| t.when.clear());
        short.variables.clear();
        let implied = resolve(&short)?;
        short.state_what_is_not_implied(&spec, &implied);
        let whole = builtin::comparable(&whole);
        let spec = match builtin::comparable(&*resolve(&short)?) == whole {
            true => short,
            false => spec,
        };
        // That a target needs `mirror-<id>` is what makes a target of that name, and
        // the import's mirror one made from it: the target that needs it says so. An
        // import that states a mirror made from the name says it of the name alone.
        let made_of: std::collections::HashSet<String> =
            spec.imports.iter().filter_map(crate::spec::ImportSpec::mirror_made_of).collect();
        let is_said = |name: &String| mirrors_others_need.contains(name) || made_of.contains(name);
        if mirrors_others_need.is_empty() && made_of.is_empty() {
            return Ok(spec);
        }
        let mut short = spec.clone();
        short.targets.retain(|t| !is_said(&t.target));
        short.imports.retain(|i| !mirrors_others_need.contains(&format!("mirror-{}", i.id)));
        match resolve(&short).is_ok_and(|plan| builtin::comparable(&plan) == whole) {
            true => Ok(short),
            false => Ok(spec),
        }
    }

    /// Whether the built-in rules underlie this repository's file, and if so how. See
    /// [`OdkRepo::plan_file`].
    fn builtin_rules_underlie(&self, full: &crate::plan::Plan) -> Option<Underlying> {
        let Some(config_file) = self.config_file_name() else {
            status!("plan: recording the build as the repository's own: it has no configuration");
            return None;
        };
        if !self.dir.join("Makefile").is_file() {
            status!(
                "plan: recording the build as the repository's own: no build file was generated \
                 from {config_file}"
            );
            return None;
        }
        let text = std::fs::read_to_string(self.dir.join(&config_file)).ok()?;
        let raw = serde_json::to_value(odk_document(&text).ok()?).ok()?;
        // The file would state the header as it stands, and with it a file that is part of
        // the configuration it takes the place of.
        if let Some(line) = raw["custom_makefile_header"].as_str().and_then(makefile::including_line) {
            status!("plan: recording the build as the repository's own: its `custom_makefile_header` includes a file (`{line}`)");
            return None;
        }
        let (repo, rules) = match Self::planned_from_builtin(&self.dir, Vec::new()) {
            Ok((repo, rules, standard)) => {
                let differences = builtin::differences_from_generated(full, &standard);
                if differences.is_empty() {
                    (repo, rules)
                } else if let Some((changed, repo, rules)) = self.changed_in_generated_file(full, &standard) {
                    status!(
                        "plan: keeping the standard build: the generated build file differs from it \
                         for this configuration only in the rules of {} target(s), which the file \
                         states as the repository's own: {}",
                        changed.len(),
                        changed.join(", ")
                    );
                    (repo, rules)
                } else {
                    let named: Vec<&str> = differences
                        .iter()
                        .filter_map(|d| d.lines().next())
                        .take(5)
                        .collect();
                    status!(
                        "plan: recording the build as the repository's own: the generated build file \
                         differs from the standard build for this configuration in {} place(s) — {}{}",
                        differences.len(),
                        named.join("; "),
                        if differences.len() > named.len() { "; …" } else { "" }
                    );
                    return None;
                }
            }
            Err(e) => {
                status!("plan: recording the build as the repository's own: {e:#}");
                return None;
            }
        };
        // The options under owlmake's names: what configures a tool owlmake does
        // not run is left out here, with a note.
        let stated = builtin::from_odk_options(raw, generated_by(&self.dir), true);
        let mut options = serde_json::Map::new();
        for (key, value) in stated.as_object().into_iter().flatten() {
            // A key that is not an option never had any effect.
            if !builtin::is_option(key) {
                status!("plan: `{key}` is not an option of the standard build; left out");
                continue;
            }
            options.insert(key.clone(), value.clone());
        }
        for key in crate::spec::leave_out_unknown_keys(&mut options) {
            status!("plan: `{key}` is not an option of the standard build; left out");
        }
        Some(Underlying { options, repo, rules })
    }

    /// The repository at `dir` with the built-in rules, but for those of the targets `changed`
    /// ([`OdkRepo::changed_in_generated`]); its rules worked out; and its plan.
    fn planned_from_builtin(dir: &Path, changed: Vec<String>) -> Result<(OdkRepo, WorkedOut, crate::plan::Plan)> {
        let repo = Self::load_builtin(dir, changed)?;
        let rules = repo.worked_out()?;
        let plan = repo.plan_from(&rules, &|_, parameter| parameter.default.clone())?;
        Ok((repo, rules, plan))
    }

    /// The targets whose rules this repository changed in its generated build
    /// file, or added to it, when those rules are all that file says beyond the
    /// built-in rules for its configuration: with the rule for each read from
    /// the generated file in place of the built-in one, the built-in rules give
    /// `full`, the plan the generated file gives. `standard` is the plan the
    /// built-in rules give as they stand. With the targets, the repository read so.
    fn changed_in_generated_file(
        &self,
        full: &crate::plan::Plan,
        standard: &crate::plan::Plan,
    ) -> Option<(Vec<String>, OdkRepo, WorkedOut)> {
        let changed = builtin::targets_changed_in_generated(full, standard);
        if changed.is_empty() {
            return None;
        }
        let (repo, rules, with_changes) = Self::planned_from_builtin(&self.dir, changed.clone()).ok()?;
        builtin::differences_from_generated(full, &with_changes).is_empty().then_some((changed, repo, rules))
    }

    /// Whether this repository is resolved from its `owlmake.yaml` rather than
    /// from its build configuration. Such a file is read and never rewritten.
    pub fn built_from_file(&self) -> bool {
        self.spec.is_some()
    }

    /// This repository's configuration resolved with each parameter named in
    /// `cases` taken to be of that case, wherever a conditional tests it.
    ///
    /// The plan is written with every parameter at its default; this is how it
    /// also records what a conditional selects for a run that gives another
    /// value. `None` as for [`OdkRepo::under`].
    fn configuration_assuming(&self, cases: &[(String, crate::plan::Case)]) -> Option<makefile::MakeModel> {
        self.resolved(makefile::Under { cases, ..Default::default() })
    }

    /// This repository, with `make` for its configuration.
    fn resolved_as(&self, make: makefile::MakeModel) -> OdkRepo {
        OdkRepo {
            built: Default::default(),
            captured: Default::default(),
            failed: Default::default(),
            claims: Default::default(),
            folders: Default::default(),
            pretended: Default::default(),
            dir: self.dir.clone(),
            root: self.root.clone(),
            build_files: self.build_files.clone(),
            given_by_others: self.given_by_others.clone(),
            yaml: self.yaml.clone(),
            make,
            edit_file: self.edit_file.clone(),
            seeded: self.seeded,
            spec: self.spec.clone(),
            builtin: self.builtin.clone(),
            changed_in_generated: self.changed_in_generated.clone(),
            seeded_vars: self.seeded_vars.clone(),
            assumed: self.assumed.clone(),
            switched: self.switched.clone(),
            one_half: self.one_half,
        }
    }

    /// This repository to plan: its configuration as it was read, for the planner to note in
    /// what it finds out. A plan is a function of the configuration, so what one planning
    /// notes is there for no other, and `self` stays as it was read.
    fn to_plan(&self) -> OdkRepo {
        self.resolved_as(self.make.clone())
    }

    /// This repository as a run that gives each parameter named in `cases` a
    /// value of that case builds it: the same files, the configuration
    /// resolved under those cases. It is another resolution of the one configuration, and
    /// the two note what they find out in common.
    pub(crate) fn assuming(&self, cases: &[(String, crate::plan::Case)]) -> Option<OdkRepo> {
        Some(OdkRepo { assumed: cases.to_vec(), ..self.resolved_as(self.configuration_assuming(cases)?) })
    }

    /// This repository as a run that gives each switch of `values` its value there
    /// builds it: the same files, the configuration resolved under those values.
    ///
    /// The plan records the rules of the half of each conditional that was taken; this is how
    /// it also records what the other half says, so that a run which gives a switch its other
    /// value has a recipe to run. `None` for a repository with no build configuration to read
    /// again, and where this is the build of one half alone. A repository built from its file
    /// resolves the file again, which for a build of the repository's own gives the same
    /// targets under either value: the file states both halves.
    pub fn under(&self, values: &std::collections::BTreeMap<String, String>) -> Option<OdkRepo> {
        self.to_plan().half(values)
    }

    /// [`OdkRepo::under`], as another resolution of the one configuration, which notes what
    /// it finds out in common with this one.
    pub(crate) fn half(&self, values: &std::collections::BTreeMap<String, String>) -> Option<OdkRepo> {
        if self.one_half {
            return None;
        }
        let flags: Vec<(&str, &str)> = values.iter().map(|(flag, value)| (flag.as_str(), value.as_str())).collect();
        let mut half = self.resolved_as(self.resolved(makefile::Under::flags(&flags))?);
        half.switched.extend(values.iter().map(|(flag, value)| (flag.clone(), value.clone())));
        Some(half)
    }

    /// [`OdkRepo::half`], for a plan to state what a run builds under those values. Where a
    /// line stops the build there under the cases this one is resolved under, it is resolved
    /// under those of a run that no line stops: such a run is the only one that builds
    /// anything there.
    pub(crate) fn half_of_a_run(&self, values: &std::collections::BTreeMap<String, String>) -> Option<OdkRepo> {
        let half = self.half(values)?;
        if half.make.stops().is_none() || self.make.stops().is_some() {
            return Some(half);
        }
        let under = |cases: &[(String, crate::plan::Case)]| match cases == self.assumed.as_slice() {
            true => self.half(values),
            false => self.assuming(cases)?.half(values),
        };
        let read = |cases: &[(String, crate::plan::Case)]| under(cases).map(|half| half.make).context("no configuration to read again");
        let cases = past_what_stops_it(&self.assumed, &read).ok()?.1;
        under(&cases)
    }

    /// `flags`, and the values of the other switches this resolution is made under.
    fn flags_with<'a>(&'a self, flags: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
        let others = self.switched.iter().filter(|(flag, _)| !flags.iter().any(|(given, _)| given == flag));
        others.map(|(flag, value)| (flag.as_str(), value.as_str())).chain(flags.iter().copied()).collect()
    }

    fn resolved(&self, under: makefile::Under) -> Option<makefile::MakeModel> {
        // Another value of a switch is read under the cases this repository
        // is itself resolved under.
        // A variable only this repository's recipes read is read as a
        // parameter by every resolution of its configuration.
        let recipe_only = self.make.recipe_only();
        let another_case = !under.cases.is_empty();
        let flags = self.flags_with(under.flags);
        let under = makefile::Under {
            flags: &flags,
            cases: if under.cases.is_empty() { &self.assumed } else { under.cases },
            recipe_only: Some(&recipe_only),
            first: Some(&self.make),
            engines: self.make.has_engines(),
            switches: Some(self.make.switches_of_the_run()),
            without_blanks: Some(&self.make.without_blanks),
            release_as_read: self.make.release_as_read,
            left_to_some: Some(&self.make.left_to_some),
            lists: makefile::Lists::Of(self.make.lists_left()),
        };
        // A parameter another resolution reads is a parameter of this build,
        // and a text one compares it with is one its values are told apart by.
        // What the other value of a switch alone was read under is that value's
        // to state ([`crate::plan::Plan::switch_variables`]).
        let before = (!self.make.lists_left().is_empty()).then(|| self.make.clone());
        let mut make = self.resolved_under(under)?;
        // A recipe that is another one here may take no names of a list. The list is then none
        // that a run fills in this resolution, which is made again without it.
        if let Some(before) = before {
            let not_taken = planner::lists_not_taken(&make.clone());
            if !not_taken.is_empty() {
                self.make.note_again_as(&before);
                let mut lists = self.make.lists_left().clone();
                lists.retain(|target, _| !not_taken.contains(target));
                make = self.resolved_under(makefile::Under { lists: makefile::Lists::Of(&lists), ..under })?;
            }
        }
        make.note_what_it_was_read_under();
        make.share_parameters(&self.make, another_case);
        make.share_run_switches(&self.make);
        make.share_recipe_variables(&self.make);
        make.hold_additions_to(&self.make);
        make.state_lines_as(&self.make);
        Some(make)
    }

    /// This repository with its recipes read knowing which variables pass from one to
    /// another ([`makefile::MakeModel::handed_over`]). `None` as for
    /// [`OdkRepo::under`].
    pub(crate) fn handing_over(&self, handed: makefile::HandedOver) -> Option<OdkRepo> {
        let mut again = self.read_again(&self.make.without_blanks)?;
        again.make.handed = handed;
        again.make.ending_blanks = self.make.ending_blanks.share();
        Some(again)
    }

    /// This repository with its configuration read again, the variables `switches`, whose
    /// value it leaves to the run, taken for switches
    /// ([`makefile::MakeModel::may_be_switches_of_the_run`]). `None` as for
    /// [`OdkRepo::under`].
    pub(crate) fn with_switches_of_the_run(&self, switches: &std::collections::BTreeSet<String>) -> Option<OdkRepo> {
        let mut again = self.read_with(&self.make.recipe_only(), &self.make.without_blanks, switches)?;
        again.make.ending_blanks = self.make.ending_blanks.share();
        Some(again)
    }

    /// This repository with its configuration read again, the variables `without_blanks`
    /// without the blank their value ends with ([`makefile::Under::without_blanks`]).
    /// `None` as for [`OdkRepo::under`].
    pub(crate) fn read_again(&self, without_blanks: &std::collections::BTreeSet<String>) -> Option<OdkRepo> {
        self.read_with(&self.make.recipe_only(), without_blanks, self.make.switches_of_the_run())
    }

    /// This repository with no list of its rules left for a run to fill
    /// ([`makefile::MakeModel::list_left_to_a_run`]): the plan is written with each
    /// empty, and a run that names a value for one is refused. `None` as for
    /// [`OdkRepo::under`].
    fn leaving_no_list(&self) -> Option<OdkRepo> {
        let make = &self.make;
        self.read_with(&make.recipe_only_but_for_lists(), &make.without_blanks, make.switches_of_the_run())
    }

    /// This repository with the variables `names`, which only recipes read, what the
    /// configuration makes them: a run that gives one another value is refused. `None` as
    /// for [`OdkRepo::under`].
    pub(crate) fn holding_to_the_configuration(&self, names: &std::collections::BTreeSet<String>) -> Option<OdkRepo> {
        let recipe_only: Vec<String> = self.make.recipe_only().into_iter().filter(|name| !names.contains(name)).collect();
        let mut again = self.read_with(&recipe_only, &self.make.without_blanks, self.make.switches_of_the_run())?;
        again.make.handed = self.make.handed.clone();
        again.make.ending_blanks = self.make.ending_blanks.share();
        Some(again)
    }

    /// This repository with its configuration read again, the variables `names` told by where a
    /// run gives each its value ([`makefile::MakeModel::left_to_some_runs`]). `None` as for
    /// [`OdkRepo::under`].
    pub(crate) fn telling_what_the_environment_gives(&self, names: &std::collections::BTreeSet<String>) -> Option<OdkRepo> {
        let recipe_only: Vec<String> = self.make.recipe_only().into_iter().filter(|name| !names.contains(name)).collect();
        let flags = self.flags_with(&[]);
        let under = makefile::Under { recipe_only: Some(&recipe_only), left_to_some: Some(names), ..self.as_it_was_read(&flags) };
        let mut again = self.resolved_as(self.resolved_under(under)?);
        again.make.handed = self.make.handed.clone();
        again.make.ending_blanks = self.make.ending_blanks.share();
        Some(again)
    }

    /// What this configuration was read under, but for the variables only recipes read; `flags`
    /// are the switches it was.
    fn as_it_was_read<'a>(&'a self, flags: &'a [(&'a str, &'a str)]) -> makefile::Under<'a> {
        makefile::Under {
            flags,
            cases: &self.assumed,
            engines: self.make.has_engines(),
            switches: Some(self.make.switches_of_the_run()),
            without_blanks: Some(&self.make.without_blanks),
            release_as_read: self.make.release_as_read,
            left_to_some: Some(&self.make.left_to_some),
            ..Default::default()
        }
    }

    fn read_with(
        &self,
        recipe_only: &[String],
        without_blanks: &std::collections::BTreeSet<String>,
        switches: &std::collections::BTreeSet<String>,
    ) -> Option<OdkRepo> {
        let flags = self.flags_with(&[]);
        let under = makefile::Under {
            recipe_only: Some(recipe_only),
            switches: Some(switches),
            without_blanks: Some(without_blanks),
            ..self.as_it_was_read(&flags)
        };
        let make = self.resolved_under(under)?;
        Some(self.resolved_as(make))
    }

    /// This repository as a make given `values` on its command line builds it
    /// (`$(MAKE) check TSV=data.tsv`): the same files, the configuration
    /// resolved with each value in place of what the configuration assigns the
    /// variable. Every later resolution of it, under another value of a switch
    /// or another case of a parameter, is made with them too. `None` as for
    /// [`OdkRepo::under`].
    pub(crate) fn given(&self, values: &[(String, String)]) -> Option<OdkRepo> {
        let mut seeded_vars = self.seeded_vars.clone();
        seeded_vars.extend(values.iter().cloned());
        let recipe_only = self.make.recipe_only();
        let engines = self.make.has_engines();
        let without_blanks = Some(&self.make.without_blanks);
        let flags = self.flags_with(&[]);
        let under = makefile::Under {
            flags: &flags,
            cases: &self.assumed,
            recipe_only: Some(&recipe_only),
            engines,
            switches: Some(self.make.switches_of_the_run()),
            without_blanks,
            left_to_some: Some(&self.make.left_to_some),
            ..Default::default()
        };
        let mut make = self.resolved_with(&seeded_vars, under)?;
        // One the configuration assigns under these values alone, and leaves to the run
        // under its own, is the run's to give here too: the value is its default.
        let assigned_here = self.make.left_unassigned().filter(|name| make.assigns(name));
        let recipe_only: Vec<String> = recipe_only.iter().cloned().chain(assigned_here).collect();
        if recipe_only.len() > self.make.recipe_only().len() {
            make = self.resolved_with(&seeded_vars, makefile::Under { recipe_only: Some(&recipe_only), ..under })?;
        }
        make.share_recipe_variables(&self.make);
        make.hold_additions_to(&self.make);
        make.state_lines_as(&self.make);
        make.ending_blanks = self.make.ending_blanks.share();
        Some(OdkRepo { seeded_vars, ..self.resolved_as(make) })
    }

    fn resolved_under(&self, under: makefile::Under) -> Option<makefile::MakeModel> {
        self.resolved_with(&self.seeded_vars, under)
    }

    /// The configuration resolved under `under`, with `seeded` bound before
    /// anything is read, as a command line binds them.
    fn resolved_with(&self, seeded: &[(String, String)], under: makefile::Under) -> Option<makefile::MakeModel> {
        #[cfg(test)]
        readings::note(seeded, &under);
        // A repository keeps its own rules in one place or the other: its
        // `owlmake.yaml` once it has one, its `<id>.Makefile` until then.
        if let Some(spec) = &self.spec {
            return configuration(self.builtin.as_ref(), &self.dir, seeded, under, OwnRules::Stated(spec)).ok();
        }
        if let Some(config) = &self.builtin {
            let own = OwnRules::File(&self.changed_in_generated);
            return configuration(Some(config), &self.dir, seeded, under, own).ok();
        }
        let main_mk = main_files(&self.dir, &self.build_files);
        if !main_mk.iter().all(|file| file.exists()) {
            return None;
        }
        parse_configuration(&main_mk, &self.dir, seeded, under).ok()
    }

    /// Build the release plan, mapping every requested artefact and import.
    /// `only` optionally restricts which release artefacts are on the path
    /// (matched by artefact name, e.g. `full`, or target filename, e.g.
    /// `oba.owl`); empty means every configured artefact.
    /// The file name of this repo's ODK configuration, when it has one.
    ///
    /// Ingest reads it; nothing downstream may. It is exposed so that a recipe
    /// condition ABOUT that file can be recognised and decided here, at plan time.
    pub(crate) fn config_file_name(&self) -> Option<String> {
        find_odk_yaml(&self.dir)
            .ok()
            .filter(|_| self.build_files.is_empty())
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
    }

    /// The plan of this repository for an invocation: every path named.
    ///
    /// The rules are worked out with one stand-in name for all the files a
    /// pattern will give ([`OdkRepo::symbolic_plan`]), and the names are read
    /// off the tree here, once, whichever way the rules were obtained — a
    /// build file, the built-in rules, the plan file alone.
    ///
    /// Each parameter has its default. The plan of a run is
    /// [`OdkRepo::plan_for`] it.
    pub fn plan(&self, only: &[String]) -> Result<crate::plan::Plan> {
        self.plan_for(only, &|_, parameter| parameter.default.clone())
    }

    /// [`OdkRepo::plan`], for a run that gives each parameter the value `given`
    /// says: a list of files the configuration leaves to a run (`TSV=`) is the
    /// names the run gives it.
    pub fn plan_for(
        &self,
        only: &[String],
        given: &dyn Fn(&str, &crate::plan::Parameter) -> String,
    ) -> Result<crate::plan::Plan> {
        resolve(&self.symbolic_plan(only)?, &self.dir, &self.root, given)
    }

    /// The rules of this repository worked out once, for more than one plan of the
    /// whole of it ([`OdkRepo::plan_from`]).
    pub fn worked_out(&self) -> Result<WorkedOut> {
        let (plan, left_out) = self.symbolic(&[])?;
        Ok(WorkedOut { plan, left_out })
    }

    /// [`OdkRepo::plan_for`] such a run, from `rules`, this repository's.
    pub fn plan_from(
        &self,
        rules: &WorkedOut,
        given: &dyn Fn(&str, &crate::plan::Parameter) -> String,
    ) -> Result<crate::plan::Plan> {
        resolve(&rules.plan, &self.dir, &self.root, given)
    }

    /// The plan with a stand-in name wherever a name of a listed pattern would
    /// be ([`crate::plan::listing`]): what a plan file is written from, and
    /// what [`OdkRepo::plan`] reads the tree for.
    pub(crate) fn symbolic_plan(&self, only: &[String]) -> Result<crate::plan::Plan> {
        Ok(self.symbolic(only)?.0)
    }

    /// [`OdkRepo::symbolic_plan`], with what there is to say of the lines of the configuration
    /// that it leaves out.
    fn symbolic(&self, only: &[String]) -> Result<(crate::plan::Plan, Vec<String>)> {
        let mut read = self.to_plan();
        let mut plan = match planner::build(&read, only) {
            // Another half of a conditional may use the names a run fills a list with
            // as no plan can state.
            Err(refused) if !self.make.lists_left().is_empty() => {
                read = self.to_plan().leaving_no_list().context("internal: the configuration was not read again")?;
                planner::build(&read, only).map_err(|_| refused)?
            }
            built => built?,
        };
        let held = |plan: &crate::plan::Plan| -> std::collections::BTreeSet<String> {
            plan.parameters.iter().filter(|(_, parameter)| parameter.fixed).map(|(name, _)| name.clone()).collect()
        };
        let before = held(&plan);
        crate::spec::hold_folders_it_cannot_leave(&mut plan, &self.dir)?;
        // One held to a default that is text is what a run that gives that text has.
        for name in held(&plan).difference(&before).filter(|name| read.make.has_text_by_default(name)) {
            plan.parameters.entry(name.clone()).or_default().computed = false;
        }
        // The rules have been resolved with the file's targets, imports and
        // switches in them; what the file states beyond those is laid over the
        // result.
        if let Some(spec) = &self.spec {
            spec.overlay(&mut plan);
            // A target the file states is a target of the plan. `only` narrows
            // the plan to what the named artefacts need, so the whole plan is
            // where every stated target has to stand.
            if only.is_empty() {
                let held: std::collections::HashSet<&str> = plan
                    .artefacts
                    .iter()
                    .chain(plan.prerequisites.iter())
                    .chain(plan.pattern_targets.iter())
                    // A target with no rule of its own may have one under
                    // another case of a parameter.
                    .filter(|a| !a.missing_rule || !a.branches.is_empty())
                    .map(|a| a.target.as_str())
                    .collect();
                let unplaced: Vec<String> = spec
                    .targets
                    .iter()
                    .filter(|t| !held.contains(t.target.as_str()))
                    .map(|t| {
                        let shown = crate::plan::listing::shown(&t.target);
                        match plan.native_targets.contains(&t.target) {
                            true => format!("`{shown}` (one of `native_targets`, which owlmake builds itself)"),
                            false => format!("`{shown}`"),
                        }
                    })
                    .collect();
                if !unplaced.is_empty() {
                    bail!(
                        "{} states {} under `targets` that the plan resolved from it does not hold: {}",
                        crate::spec::PLAN_FILE,
                        if unplaced.len() == 1 { "a target" } else { "targets" },
                        unplaced.join(", ")
                    );
                }
            }
        }
        Ok((plan, read.make.left_out()))
    }
}

/// The plan `symbolic` with every path named: each element that holds a
/// stand-in repeated for the names its pattern gives under `dir` now
/// ([`crate::plan::listing::expand`]).
///
/// A plan is also refused here for what a plan file could not state of it —
/// a text that holds a word of the file's for a name, a value that is no element
/// of a list, a pattern outside the repository — so that a build with its
/// build files in the tree and one from the plan file alone accept the same
/// configurations.
fn resolve(
    symbolic: &crate::plan::Plan,
    dir: &Path,
    root: &Path,
    given: &dyn Fn(&str, &crate::plan::Parameter) -> String,
) -> Result<crate::plan::Plan> {
    use crate::plan::listing;
    let mut document = serde_json::to_value(OwlmakeSpec::from_plan(symbolic))?;
    let mut as_a_file_states_it = document.clone();
    listing::state(&mut as_a_file_states_it)?;
    // What holds the project is the repository's too: a build in a folder of it may take
    // the files beside that folder.
    refuse_patterns_outside(&as_a_file_states_it, dir, checkout_root(root))?;
    let name_every_path = |document: &mut serde_json::Value| -> Result<()> {
        listing::give(document, Some(dir), &|name| {
            let parameter = symbolic.parameters.get(name).with_context(|| {
                format!("the plan takes the names `{name}` gives, and declares no parameter of that name")
            })?;
            Ok(given(name, parameter))
        })?;
        listing::expand(document, Some(dir))?;
        listing::holds_none(document)
    };
    name_every_path(&mut document)?;
    let spec: OwlmakeSpec = serde_json::from_value(document)?;
    let mut plan = spec.into_plan(dir);
    keep_what_a_pattern_names(symbolic, &mut plan, &name_every_path)?;
    for targets in [&mut plan.artefacts, &mut plan.prerequisites] {
        one_of_each(targets);
        planner::by_name(targets);
    }
    Ok(plan)
}

/// Leave one of the targets that say the same: two patterns may name one file, as a
/// table and the pattern it is filled in for each name the pattern's file.
fn one_of_each(targets: &mut Vec<crate::plan::ArtefactPlan>) {
    let mut said = std::collections::HashSet::new();
    targets.retain(|target| {
        serde_json::to_string(&crate::spec::ArtefactSpec::from_plan(target)).map_or(true, |text| said.insert(text))
    });
}

/// Have `plan`, what `symbolic` comes to, keep each file that `symbolic` states by its own
/// name and by a pattern (`.SECONDARY: $(wildcard *.x)`, or such names among prerequisites)
/// where it keeps the file by either. `name_every_path` puts names in the place of patterns.
fn keep_what_a_pattern_names(
    symbolic: &crate::plan::Plan,
    plan: &mut crate::plan::Plan,
    name_every_path: &dyn Fn(&mut serde_json::Value) -> Result<()>,
) -> Result<()> {
    use crate::plan::listing::{holds_stand_in, of_any_reading};
    let stated = || symbolic.artefacts.iter().chain(&symbolic.prerequisites);
    let removed: std::collections::HashSet<String> = symbolic.transient_targets.iter().map(|t| of_any_reading(t)).collect();
    // Each file stated by its own name, and whether it is on the way to a target for no
    // line naming it. One removed that is not is one a line says is (`.INTERMEDIATE: f.x`).
    let by_name: std::collections::HashMap<&str, bool> =
        stated().filter(|a| !holds_stand_in(&a.target)).map(|a| (a.target.as_str(), a.intermediate)).collect();
    let by_a_pattern: Vec<&crate::plan::ArtefactPlan> = stated().filter(|a| holds_stand_in(&a.target)).collect();
    if by_a_pattern.is_empty() || by_name.is_empty() || removed.is_empty() {
        return Ok(());
    }
    let mut names: serde_json::Value =
        by_a_pattern.iter().enumerate().map(|(of, a)| serde_json::json!({ "name": a.target, "of": of })).collect();
    name_every_path(&mut names)?;
    for named in names.as_array().into_iter().flatten() {
        let (Some(name), Some(of)) = (named["name"].as_str(), named["of"].as_u64()) else { continue };
        let by_pattern = by_a_pattern[of as usize];
        let Some(on_the_way) = by_name.get(name) else { continue };
        if !removed.contains(name) {
            plan.transient_targets.retain(|target| target != name);
            continue;
        }
        // Where a line says it is on the way, naming it among prerequisites does not keep it.
        let is_kept = !removed.contains(&of_any_reading(&by_pattern.target))
            && (*on_the_way || by_pattern.intermediate || symbolic.precious.contains(&of_any_reading(&by_pattern.target)));
        if !is_kept {
            continue;
        }
        plan.transient_targets.retain(|target| target != name);
        // Whether it is one that a target is left as it is without is for the line that
        // names it to say, where that line stands under every value of the switches.
        let is_switched = symbolic.refresh_groups.iter().any(|group| group.targets.contains(&by_pattern.target))
            || by_pattern.branches.iter().any(|branch| branch.intermediate != by_pattern.intermediate);
        if !is_switched {
            let targets = plan.artefacts.iter_mut().chain(&mut plan.prerequisites);
            targets.filter(|a| a.target == name).for_each(|a| a.intermediate = by_pattern.intermediate);
        }
    }
    Ok(())
}

/// Refuse a pattern that reads outside the repository: the plan would be made
/// from the files of the machine it is resolved on.
fn refuse_patterns_outside(document: &serde_json::Value, dir: &Path, root: &Path) -> Result<()> {
    fn patterns(value: &serde_json::Value, out: &mut Vec<crate::plan::Each>) {
        match value {
            serde_json::Value::Array(items) => {
                for item in items {
                    out.extend(crate::plan::listing::stated(item).map(|(each, _)| each));
                    patterns(item, out);
                }
            }
            serde_json::Value::Object(fields) => {
                for v in fields.values() {
                    out.extend(crate::plan::listing::stated(v).map(|(each, _)| each));
                    patterns(v, out);
                }
            }
            _ => {}
        }
    }
    let mut stated = Vec::new();
    patterns(document, &mut stated);
    let here = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut outside: Vec<String> = stated
        .iter()
        .filter(|each| each.parameter().is_none())
        .filter(|each| !crate::spec::normalize(&here.join(each.words_of().unwrap_or(&each.pattern))).starts_with(&root))
        .map(|each| each.shown())
        .collect();
    outside.sort();
    outside.dedup();
    if !outside.is_empty() {
        bail!(
            "the build configuration takes file names from outside the repository: {}. A plan is made from \
             the files a pattern names, and these would be the files of the machine it is resolved on",
            outside.join(", ")
        );
    }
    Ok(())
}

/// Scaffold a starter [`OwlmakeSpec`] for a new ontology `id`: the standard build
/// over `edit`, with its export formats and no SPARQL checks yet, so the result
/// is an immediately-buildable `owlmake.yaml` the author extends by stating
/// options. `dir` is the directory the plan will live in; the edit file need not
/// exist yet.
pub fn seed_spec(id: &str, edit: Option<&str>, _dir: &Path) -> Result<OwlmakeSpec> {
    let edit = edit.map(str::to_string).unwrap_or_else(|| format!("{id}-edit.obo"));
    let format = Path::new(&edit).extension().and_then(|e| e.to_str()).unwrap_or("owl").to_string();
    let mut options = serde_json::Map::new();
    options.insert("id".into(), id.into());
    if format != "owl" {
        options.insert("edit_format".into(), format.clone().into());
    }
    options.insert("export_formats".into(), serde_json::json!(["owl", "obo", "json"]));
    // A new ontology has no queries yet; the checks that need none still run.
    options.insert(
        "report".into(),
        serde_json::json!({ "custom_sparql_checks": [], "custom_sparql_exports": [] }),
    );
    let mut spec = OwlmakeSpec::for_options(options, true)?;
    // The standard build reads `<id>-edit.<format>`; an edit file named
    // otherwise is stated, and every rule reads it instead.
    if edit != format!("{id}-edit.{format}") {
        spec.edit_file = Some(edit);
    }
    Ok(spec)
}

/// Find the `owlmake.json` for `path`: the file itself if named so, else
/// `owlmake.json` in the directory or any ancestor (so it resolves from a
/// subdirectory): the walk climbs ancestors and stops at the first one holding a
/// plan file, which need not be the repo root.
fn find_owlmake_json(path: &Path) -> Result<Option<PathBuf>> {
    if path.is_file() {
        let name = path.file_name().unwrap_or_default();
        let is_plan = name == std::ffi::OsStr::new(crate::spec::PLAN_FILE)
            || name == std::ffi::OsStr::new(crate::spec::PLAN_FILE_JSON);
        return Ok(is_plan.then(|| path.to_path_buf()));
    }
    let start = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    for ancestor in start.ancestors() {
        if let Some(found) = crate::spec::find_in(ancestor)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Whether the configuration reads `ONT`: a conditional tests it, it names a file
/// the configuration includes, as `<ONT>.Makefile` is, or a rule, recipe or
/// variable is written with it. A variable defined from it
/// counts whether or not a rule reads that variable, because ingest reads the
/// standard ones (`SRC`, `MAIN_FILES`, …) itself.
///
/// Rule lines and `:=` assignments are expanded as the file is read, so the
/// configuration is read once more with `ONT` bound to a word nothing else
/// spells, and what came out is searched for that word. A configuration that
/// cannot be read that way is taken to read `ONT`.
fn configuration_reads_ont(
    main_mk: &[PathBuf],
    dir: &Path,
    seeded: &[(String, String)],
    make: &makefile::MakeModel,
) -> bool {
    if make.cond_vars.contains_key("ONT") {
        return true;
    }
    let id = make.expand("$(ONT)").trim().to_string();
    if !id.is_empty() && make.includes(&format!("{id}.Makefile")) {
        return true;
    }
    const PROBE: &str = "omontprobe7f3c1e";
    let mut vars: Vec<(String, String)> = seeded.iter().filter(|(k, _)| k != "ONT").cloned().collect();
    vars.push(("ONT".to_string(), PROBE.to_string()));
    let Ok(probe) = makefile::MakeModel::parse_files_with(main_mk, dir, &vars) else {
        return true;
    };
    let reads = |s: &String| s.contains(PROBE) || makefile::refers_to(s, "ONT");
    let rule_reads =
        |r: &makefile::Rule| r.targets.iter().chain(&r.prereqs).chain(&r.order_only).chain(&r.recipe).any(reads);
    probe.includes_one_whose_name_has(PROBE)
        || probe.rules.iter().any(|(t, r)| t.contains(PROBE) || rule_reads(r))
        || probe.pattern_rules.iter().any(rule_reads)
        // A simply expanded variable that read `ONT` holds what it read; the
        // text of one names no variable.
        || probe.vars.iter().any(|(k, v)| {
            k != "ONT" && if v.simple { v.value.contains(PROBE) } else { reads(&v.value) }
        })
}

/// Synthesize the [`OdkYaml`] config from the ODK-generated Makefile, for repos
/// that commit only the Makefile (no `<id>-odk.yaml`). Reads the standard ODK
/// variables: `$(ONT)` (id), `$(IMPORTS)` (import product ids),
/// `$(COMPONENTS)` (component basenames), and `$(MAIN_PRODUCTS)` (the release
/// artefacts, named `$(ONT)` and `$(ONT)-<suffix>`). Sufficient for a cached
/// run, where import modules are read in place rather than re-mirrored.
fn synthesize_yaml_from_make(make: &makefile::MakeModel) -> OdkYaml {
    let words = |var: &str| -> Vec<String> {
        make.expand(var).split_whitespace().map(|s| s.to_string()).collect()
    };
    let id = make.expand("$(ONT)").trim().to_string();
    // Every product's mirror is a custom one: its own rule says how it is made,
    // and is replayed. MONDO's `mirror-ncbitaxon` fetches
    // `ncbitaxon/subsets/taxslim.owl` and removes the external axioms, which no
    // address made from the product's name would say. Where the configuration has
    // no rule for the mirror, nothing in the build makes it: it is a file the
    // repository gets some other way, as EFO gets thirteen of its fourteen from a
    // `get_mirrors.sh` that no target runs. The plan then names the file and no
    // address, and a build reads the file where it is there and has no rule for
    // what is made from it where it is not ([`crate::plan::ImportPlan::has_no_mirror_rule`]).
    let products: Vec<ImportProduct> = words("$(IMPORTS)")
        .into_iter()
        .map(|id| ImportProduct { id, mirror_type: Some("custom".to_string()), ..Default::default() })
        .collect();
    // MONDO-style "merged import" projects squash every source into a single
    // committed `imports/merged_import.owl` (the Makefile's `IMPORT_ROOTS` /
    // `IMPORT_FILES` point at `merged_import`, not per-source modules). Flag this
    // as base-merging so a cached run reads that one file rather than demanding a
    // module per `$(IMPORTS)` entry that the repo never ships.
    let use_base_merging = make.expand("$(IMPORT_ROOTS)").contains("merged_import")
        || make.expand("$(IMPORT_FILES)").contains("merged_import")
        || make.expand("$(IMPORT_OWL_FILES)").contains("merged_import");
    let components: Vec<ComponentProduct> = words("$(COMPONENTS)")
        .into_iter()
        .map(|c| ComponentProduct { filename: format!("{c}.owl"), use_template: false })
        .collect();
    // MAIN_PRODUCTS = `$(ONT) $(ONT)-base $(ONT)-simple …` → the release artefacts
    // are the `<suffix>`s; the bare `$(ONT)` is the primary (always a candidate).
    let prefix = format!("{id}-");
    let release_artefacts: Vec<String> = words("$(MAIN_PRODUCTS)")
        .into_iter()
        .filter_map(|p| p.strip_prefix(&prefix).map(|s| s.to_string()))
        .collect();

    OdkYaml {
        id,
        title: None,
        // Each step says which reasoner it runs.
        reasoner: None,
        release_artefacts,
        primary_release: None,
        export_formats: vec!["owl".into(), "obo".into(), "json".into()],
        import_group: Some(ImportGroup { products, use_base_merging, ..Default::default() }),
        components: (!components.is_empty()).then_some(ComponentGroup { products: components }),
        use_dosdps: false,
    }
}

/// The directory of the project whose build runs in `dir`, which is where its plan file
/// stands: the parent of `src` where `dir` is an ODK layout's `src/ontology`, else `dir`
/// itself. [`OdkRepo::from_plan_file`] goes from the file to `dir` by the same two cases, so a
/// build from the file alone runs where the build it states does. What holds the project says
/// nothing about it: a repository may keep one in a folder of its own.
fn project_root(dir: &Path) -> PathBuf {
    // An absolute path first: `.`, from inside `src/ontology`, says neither.
    let abs = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    match abs.ends_with(ONTOLOGY_DIR) {
        true => abs.ancestors().nth(2).map(Path::to_path_buf).unwrap_or(abs),
        false => abs,
    }
}

/// The top of the checkout the project in `root` is kept in, where its workflows are: the
/// nearest directory above it that holds a `.git`, else `root`.
pub(crate) fn checkout_root(root: &Path) -> &Path {
    root.ancestors().find(|above| above.join(".git").exists()).unwrap_or(root)
}

/// Where a build runs in a project laid out as the ODK lays one out.
const ONTOLOGY_DIR: &str = "src/ontology";

/// The files that hold the rules of the build in `dir` that a make names by `build_files`, or
/// the one of the build it runs when it names none.
fn main_files(dir: &Path, build_files: &[PathBuf]) -> Vec<PathBuf> {
    match build_files {
        [] => vec![dir.join("Makefile")],
        files => files.iter().map(|file| dir.join(file)).collect(),
    }
}

/// Whether `file` is the build configuration of a build that runs in the directory it
/// is named from. A command line may name it (`make -f FILE`), which says nothing: it is
/// what a make reads by itself, and what the plan stands in for once it is gone.
pub(crate) fn names_the_build_configuration(file: impl AsRef<Path>) -> bool {
    crate::spec::normalize(file.as_ref()) == Path::new("Makefile")
}

/// Whether `path` (or its `src/ontology`) holds something owlmake can build — an ODK
/// Makefile/config, an edit ontology, or a seedable `<id>.owl`/`.obo`. Used so a bare
/// `om` outside such a directory can show help instead of erroring.
pub fn has_buildable_setup(path: &Path) -> bool {
    // A plan file is buildable on its own — a plan-only repo has no ODK
    // layout and may have no discoverable edit file either.
    resolve_ontology_dir(path).is_ok() || matches!(find_owlmake_json(path), Ok(Some(_)))
}

fn resolve_ontology_dir(path: &Path) -> Result<PathBuf> {
    let p = path.to_path_buf();
    if p.is_file() {
        // e.g. .../src/ontology/foo-odk.yaml
        return Ok(p.parent().unwrap_or(Path::new(".")).to_path_buf());
    }
    // A directory: it might already be src/ontology, or a repo root. Accept it
    // if it has an ODK Makefile/config, or — for the stock-release fallback — an
    // edit ontology.
    //
    // `src/ontology` is tried FIRST, because a repo that has one builds from it
    // whatever else sits at the root. uPheno keeps its retired uPheno-1 build at
    // the repo root, and that Makefile names `hp-edit.owl`, `mp-hp-kboom.owl` and
    // a `mirror/` of its own — so taking the root here plans a build the repo
    // stopped running years ago, with none of the release artefacts in it.
    for cand in [p.join("src/ontology"), p.clone()] {
        if cand.join("Makefile").exists() || has_odk_yaml(&cand) || has_edit_file(&cand) {
            return Ok(cand);
        }
    }
    // Last resort: a non-ODK repo that ships only a plain `<id>.owl`/`.obo` —
    // seedable into a stock release (see `OdkRepo::load`).
    for cand in [p.join("src/ontology"), p.clone()] {
        if find_seed_file(&cand).is_some() {
            return Ok(cand);
        }
    }
    bail!(
        "could not find an ODK `src/ontology` directory (with a Makefile, \
         <id>-odk.yaml, or <id>-edit.* file) at or under {}",
        path.display()
    )
}

/// Whether the directory carries a real ODK config (`<id>-odk.yaml`). A repo
/// that has one follows the ODK's conventions, so owlmake's native QC checks
/// apply to it; one that does not spells its own QC and must be taken at its
/// word (see `cmd::make::classify`).
pub(crate) fn has_odk_yaml(dir: &Path) -> bool {
    find_odk_yaml(dir).is_ok()
}

/// The edit ontology in `dir` (`<id>-edit.obo`/`.owl`/`.ofn`), if any. Prefers
/// `.obo`, then `.owl`, then `.ofn`. Returns the filename relative to `dir`.
fn find_edit_file(dir: &Path) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with("-edit.obo") || name.ends_with("-edit.owl") || name.ends_with("-edit.ofn") {
                found.push(name);
            }
        }
    }
    found.sort_by_key(|n| match () {
        _ if n.ends_with(".obo") => 0,
        _ if n.ends_with(".owl") => 1,
        _ => 2,
    });
    found.into_iter().next()
}

fn has_edit_file(dir: &Path) -> bool {
    find_edit_file(dir).is_some()
}

/// Discover a *seed* ontology in a non-ODK repo: an `<id>.owl`/`.obo` (or an
/// `<id>-edit`/`<id>_dev`/`<id>-src` working copy) named after the repo, possibly
/// in a common subdirectory (`src/`, `ontology/`, `current_release/`, …) and in
/// any letter-case. Returns `(id, path-relative-to-dir)`. A dev/edit/source copy
/// is preferred over the compiled product, `.owl` over `.obo`. `<id>-edit.*` at
/// the top level is handled separately upstream.
fn find_seed_file(dir: &Path) -> Option<(String, String)> {
    let id = dir.file_name()?.to_string_lossy().to_lowercase();
    if id.is_empty() {
        return None;
    }
    // Candidate basenames (lowercased), highest priority first. `<id>_owl`/
    // `<id>_obo` cover the SBO-style `SBO_OWL.owl` / `SBO_OBO.obo` convention.
    let mut cands: Vec<String> = Vec::new();
    for stem in [
        format!("{id}-edit"),
        format!("{id}-edits"),
        format!("{id}_edit"),
        format!("{id}_dev"),
        format!("{id}-dev"),
        format!("{id}-src"),
        id.clone(),
        format!("{id}_owl"),
        format!("{id}_obo"),
    ] {
        for ext in ["owl", "obo", "ofn"] {
            cands.push(format!("{stem}.{ext}"));
        }
    }
    let subdirs = ["", "src", "ontology", "src/ontology", "current_release"];
    // Index each candidate directory's files case-insensitively once.
    let present: Vec<(String, std::collections::HashMap<String, String>)> = subdirs
        .iter()
        .filter_map(|sub| {
            let d = if sub.is_empty() { dir.to_path_buf() } else { dir.join(sub) };
            let rd = std::fs::read_dir(&d).ok()?;
            let mut m = std::collections::HashMap::new();
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                let rel = if sub.is_empty() { n.clone() } else { format!("{sub}/{n}") };
                m.insert(n.to_lowercase(), rel);
            }
            Some((sub.to_string(), m))
        })
        .collect();
    // Prefer by filename priority across all directories.
    for c in &cands {
        for (_sub, files) in &present {
            if let Some(rel) = files.get(c) {
                return Some((id.clone(), rel.clone()));
            }
        }
    }
    // Bounded recursive search for an id-named file anywhere in the tree (e.g.
    // pbpko's `Robot/ontologies/pbpko.owl`), but only accept a candidate that
    // matches a *single* path — so an ambiguous repo (stato has several
    // `stato.owl` under dev/) declines rather than guessing.
    let tree = walk_ontology_files(dir, 5);
    for c in &cands {
        let mut hits = tree.iter().filter(|(name, _)| name == c);
        if let Some((_, rel)) = hits.next() {
            if hits.next().is_none() {
                return Some((id.clone(), rel.clone()));
            }
        }
    }
    // Fallback: a single dominant ontology file whose name doesn't match the id
    // (e.g. `xenopus_anatomy.owl` in the `xao` repo). Only fires when a directory
    // holds exactly one plausible ontology stem, after excluding imports,
    // components, base modules, mirrors and catalogs — so it can't pick a
    // component by mistake.
    for (_sub, files) in &present {
        if let Some(rel) = sole_ontology(files) {
            return Some((id.clone(), rel));
        }
    }
    // Content pass: identify by what each file *declares*. Read each ontology
    // file's own ontology id (OBO `ontology:` header / OWL ontology IRI) and pick
    // the one that declares this repo's id — e.g. `dicty_anatomy.obo` declares
    // `ontology: ddanat` among a dozen unrelated `dicty_*` siblings. This is
    // identification, not a filename guess.
    let ext_rank = |rel: &str| match rel.rsplit_once('.').map(|x| x.1) {
        Some("owl") => 0,
        Some("obo") => 1,
        _ => 2,
    };
    let mut declared: Vec<&String> = tree
        .iter()
        .filter(|(_, rel)| read_ontology_id(&dir.join(rel)).as_deref() == Some(id.as_str()))
        .map(|(_, rel)| rel)
        .collect();
    // Prefer `.owl`, then the shallowest path.
    declared.sort_by_key(|rel| (ext_rank(rel), rel.matches('/').count(), rel.len()));
    if let Some(rel) = declared.first() {
        return Some((id.clone(), (*rel).clone()));
    }
    None
}

/// Read a file's *declared* ontology id from its header: the OBO `ontology:`
/// stanza, or the OWL ontology IRI's last path segment (e.g.
/// `…/obo/ddanat.owl` → `ddanat`). Reads only the first 64 KiB — the header is at
/// the top — so it is cheap even for very large ontologies. Lower-cased.
fn read_ontology_id(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut buf = vec![0u8; 64 * 1024];
    let n = std::fs::File::open(path).ok()?.read(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf[..n]);
    let from_iri = |iri: &str| -> String {
        iri.trim_end_matches('>')
            .rsplit(['/', '#'])
            .next()
            .unwrap_or(iri)
            .trim_end_matches(".owl")
            .trim_end_matches(".obo")
            .to_lowercase()
    };
    for line in text.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("ontology:") {
            let v = v.trim();
            if !v.is_empty() {
                return Some(from_iri(v));
            }
        }
    }
    for marker in ["owl:Ontology rdf:about=\"", "Ontology(<"] {
        if let Some(i) = text.find(marker) {
            let s = &text[i + marker.len()..];
            if let Some(e) = s.find(['"', '>']) {
                let iri = &s[..e];
                if iri.contains("/obo/") || iri.contains("://") {
                    return Some(from_iri(iri));
                }
            }
        }
    }
    None
}

/// Collect ontology files (`.owl`/`.obo`/`.ofn`) under `root` to `max_depth`,
/// skipping VCS and import/module/mirror directories. Returns `(lowercased
/// basename, path-relative-to-root)` pairs.
fn walk_ontology_files(root: &Path, max_depth: usize) -> Vec<(String, String)> {
    fn skip_dir(name: &str) -> bool {
        matches!(
            name,
            ".git" | "imports" | "mirror" | "target" | "extracted_terms"
                | "modules" | "build" | "node_modules" | "tmp"
        )
    }
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if depth < max_depth && !skip_dir(&name) {
                    stack.push((path, depth + 1));
                }
            } else if matches!(
                path.extension().and_then(|x| x.to_str()),
                Some("owl") | Some("obo") | Some("ofn")
            ) {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push((name.to_lowercase(), rel.display().to_string()));
                }
            }
        }
    }
    out
}

/// If a directory (its lowercased `name → relpath` map) holds exactly one
/// plausible ontology — one stem, ignoring imports/components/base/mirror/etc. —
/// return its path (preferring `.owl`, then `.obo`, then `.ofn`).
fn sole_ontology(files: &std::collections::HashMap<String, String>) -> Option<String> {
    let is_noise = |stem: &str| {
        ["import", "module", "mirror", "catalog", "component", "obsolete", "annotations"]
            .iter()
            .any(|w| stem.contains(w))
            || stem.ends_with("-base")
            || stem.ends_with("_base")
    };
    // stem -> {ext -> relpath}
    let mut stems: std::collections::HashMap<String, std::collections::HashMap<String, String>> =
        std::collections::HashMap::new();
    for (name, rel) in files {
        let Some((stem, ext)) = name.rsplit_once('.') else { continue };
        if !matches!(ext, "owl" | "obo" | "ofn") || is_noise(stem) {
            continue;
        }
        stems.entry(stem.to_string()).or_default().insert(ext.to_string(), rel.clone());
    }
    if stems.is_empty() {
        return None;
    }
    let pick = |exts: &std::collections::HashMap<String, String>| -> Option<String> {
        for ext in ["owl", "obo", "ofn"] {
            if let Some(rel) = exts.get(ext) {
                return Some(rel.clone());
            }
        }
        None
    };
    if stems.len() == 1 {
        return pick(stems.values().next()?);
    }
    // More than one stem: only proceed if they are a single *version family* —
    // dated/versioned copies of one ontology (e.g. the rat-genome releases
    // `clinical_measurement_<date>_v2.273.obo`). They must all reduce to the same
    // base once version/date suffixes are stripped; then pick the newest by the
    // date embedded in the filename (tie-broken by version, then name).
    let bases: std::collections::HashSet<String> =
        stems.keys().map(|s| strip_version(s)).collect();
    if bases.len() != 1 {
        return None;
    }
    let best = stems
        .keys()
        .max_by_key(|s| (file_date(s), version_key(s), (*s).clone()))?
        .clone();
    pick(&stems[&best])
}

/// Strip trailing version/date tokens (`_v2.273`, `_20260425`, `_v2026-05-06`)
/// from a filename stem, leaving the ontology's base name.
fn strip_version(stem: &str) -> String {
    let mut s = stem.to_string();
    while let Some(pos) = s.rfind(['_', '-']) {
        let tail = &s[pos + 1..];
        let t = tail.strip_prefix('v').unwrap_or(tail);
        let numeric = !t.is_empty()
            && t.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-')
            && t.chars().any(|c| c.is_ascii_digit());
        if numeric {
            s.truncate(pos);
        } else {
            break;
        }
    }
    s
}

/// The release date embedded in a filename stem as `YYYYMMDD` (0 if none), from
/// either `YYYYMMDD` or `YYYY-MM-DD` forms.
fn file_date(stem: &str) -> u32 {
    let d: Vec<char> = stem.chars().collect();
    let mut best = 0u32;
    let digits = |s: &[char]| -> Option<u32> { s.iter().collect::<String>().parse().ok() };
    let mut i = 0;
    while i + 4 <= d.len() {
        if d[i..i + 4].iter().all(|c| c.is_ascii_digit()) {
            let y = digits(&d[i..i + 4]).unwrap_or(0);
            // optional '-' then MM, optional '-' then DD
            let mut j = i + 4;
            if d.get(j) == Some(&'-') { j += 1; }
            if j + 2 <= d.len() && d[j..j + 2].iter().all(|c| c.is_ascii_digit()) {
                let m = digits(&d[j..j + 2]).unwrap_or(0);
                let mut k = j + 2;
                if d.get(k) == Some(&'-') { k += 1; }
                if k + 2 <= d.len() && d[k..k + 2].iter().all(|c| c.is_ascii_digit()) {
                    let day = digits(&d[k..k + 2]).unwrap_or(0);
                    if (2000..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&day) {
                        best = best.max(y * 10000 + m * 100 + day);
                    }
                }
            }
        }
        i += 1;
    }
    best
}

/// A numeric version key (`v2.273` → `[2, 273]`) for tie-breaking same-date files.
fn version_key(stem: &str) -> Vec<u32> {
    if let Some(pos) = stem.rfind(['_', '-']) {
        let tail = stem[pos + 1..].strip_prefix('v').unwrap_or(&stem[pos + 1..]);
        if tail.contains('.') {
            return tail.split('.').filter_map(|p| p.parse().ok()).collect();
        }
    }
    Vec::new()
}

/// `<id>` from an edit filename (`apo-edit.obo` → `apo`).
fn edit_id(edit: &str) -> String {
    edit.rsplit_once("-edit.")
        .map(|(id, _)| id.to_string())
        .unwrap_or_else(|| edit.to_string())
}

/// Read the ODK configuration at `path`. A file that cannot be read, does not
/// parse, or names no `id` is an error naming the file: every product of the
/// build is named after the id, so there is no build to plan without one.
fn read_odk_yaml(path: &Path) -> Result<OdkYaml> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse_odk_yaml(&text, path, path.parent().and_then(generated_by))
}

/// The one YAML document of an `<id>-odk.yaml`, as ODK reads it: a key given
/// more than once takes its last value, at the top level and inside a mapping,
/// a `<<` entry merges the mapping it names, and an unquoted `yes`, `no`, `on`
/// or `off` is a boolean ([`yaml::document`]).
pub(crate) fn odk_document(text: &str) -> Result<serde_yaml::Value> {
    yaml::document(text)
}

/// The options this module reads from the text of an `<id>-odk.yaml`, as the ODK
/// `release` that generated the repository's build reads it.
fn odk_options(text: &str, release: Option<workflows::Version>) -> Result<OdkYaml> {
    let document = odk_document(text)?;
    let standard = builtin::StandardBuild::of_release(release);
    if standard < builtin::StandardBuild::Odk1_7 {
        return crate::dosdp::decode(document);
    }
    let options = builtin::from_odk_options(serde_json::to_value(document)?, release, false);
    OdkYaml::of_options(options, standard)
}

impl OdkYaml {
    /// The options this module reads of those of the `standard` build, under
    /// owlmake's names.
    fn of_options(options: serde_json::Value, standard: builtin::StandardBuild) -> Result<OdkYaml> {
        serde_json::from_value(builtin::as_planned(options, standard)).context("reading the standard build's options")
    }
}

/// [`read_odk_yaml`] over the text already read from `path`.
fn parse_odk_yaml(text: &str, path: &Path, release: Option<workflows::Version>) -> Result<OdkYaml> {
    let yaml = odk_options(text, release)
        .with_context(|| format!("{} is not a readable ODK configuration", path.display()))?;
    if yaml.id.trim().is_empty() {
        bail!("{} names no `id`", path.display());
    }
    Ok(yaml)
}

/// The ODK release that generated the build file in `dir`, as the file names
/// it, when there is one and it does: in a variable (`ODK_VERSION_MAKEFILE =
/// v1.6`), or in the line of its heading that says so (`# ODK Version: v1.7`),
/// where it has no such variable.
pub(crate) fn generated_by(dir: &Path) -> Option<workflows::Version> {
    let text = std::fs::read_to_string(dir.join("Makefile")).ok()?;
    let version = |value: &str| {
        let mut parts = value.trim().trim_start_matches('v').split('.').map(str::parse::<u32>);
        let major = parts.next()?.ok()?;
        let minor = parts.next()?.ok()?;
        let patch = parts.next().and_then(Result::ok).unwrap_or(0);
        Some((major, minor, patch))
    };
    let assigned = |line: &str| {
        let (name, value) = line.split_once('=')?;
        (name.trim_end_matches([':', '?']).trim() == "ODK_VERSION_MAKEFILE").then(|| version(value))?
    };
    let heading = || text.lines().take_while(|line| line.starts_with('#') || line.trim().is_empty());
    text.lines()
        .find_map(assigned)
        .or_else(|| heading().find_map(|line| version(line.strip_prefix("# ODK Version:")?)))
}

/// Whether the build in `dir` may follow release 1.7 of the ODK or a later one: the release
/// that generated its configuration, or that of the repository it is in, or the image either
/// names says so.
fn may_follow_odk_1_7(dir: &Path) -> bool {
    let root = project_root(dir);
    let top = checkout_root(&root);
    let of_the_repository = || generated_by(&crate::spec::build_dir_of(top));
    let release = generated_by(dir).or_else(of_the_repository).or_else(|| workflows::odk_image_version(top, dir));
    let stated = || crate::spec::load(&crate::spec::find_in(top).ok()??).ok()?.emulated_releases().0;
    let emulation = crate::emulation::Emulation::of(release.or_else(stated), None);
    emulation.reproduces(crate::emulation::Behaviour::CapturesHaveTheRecipesEnvironment)
}

fn find_odk_yaml(dir: &Path) -> Result<PathBuf> {
    let entries = std::fs::read_dir(dir).map_err(|e| anyhow::anyhow!("{}: {e}", dir.display()))?;
    let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.ends_with("-odk.yaml") || name.ends_with("-odk.yml") {
            found.insert(name, e.path());
        }
    }
    found
        .into_values()
        .next()
        .ok_or_else(|| anyhow::anyhow!("no <id>-odk.yaml found in {}", dir.display()))
}

/// How often a configuration is read again to plan a repository. Each reading takes as long
/// as the first, and a plan is written from a reading for each value of a switch under each
/// case of a parameter: one that repeats another is time spent for nothing.
#[cfg(test)]
mod readings {
    use super::{makefile, OdkRepo};
    use std::cell::RefCell;

    thread_local! {
        /// What each reading since the last count was made under.
        static MADE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    /// Note a reading with `seeded` bound, made under `under`.
    pub(super) fn note(seeded: &[(String, String)], under: &makefile::Under) {
        let of = (under.flags, under.cases, under.recipe_only, under.without_blanks, under.switches);
        MADE.with(|made| made.borrow_mut().push(format!("{seeded:?} {of:?} {} {}", under.engines, under.release_as_read)));
    }

    /// Those made while `run` runs.
    fn made_by<T>(run: impl FnOnce() -> T) -> Vec<String> {
        MADE.with(|made| made.borrow_mut().clear());
        run();
        MADE.with(|made| made.take())
    }

    /// The repository of an ODK fixture that no rule of its own is added to.
    fn repository(name: &str) -> (std::path::PathBuf, OdkRepo) {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/odk-1.6.1").join(name);
        let root = crate::scratch::dir().join(format!("readings_{name}"));
        let _ = std::fs::remove_dir_all(&root);
        let ont = root.join("src/ontology");
        std::fs::create_dir_all(&ont).unwrap();
        let config = std::fs::read_to_string(fixture.join("config.yaml")).unwrap();
        let id = config.lines().find_map(|line| line.strip_prefix("id:")).unwrap().trim();
        std::fs::write(ont.join(format!("{id}-odk.yaml")), &config).unwrap();
        std::fs::copy(fixture.join("Makefile"), ont.join("Makefile")).unwrap();
        std::fs::write(ont.join(format!("{id}.Makefile")), "").unwrap();
        let repo = OdkRepo::load(&root).unwrap();
        (root, repo)
    }

    /// Planning a repository reads its configuration once for each set of values it is read
    /// under. The standard build has a list that a run fills (`validate-tsv: $(TSV)`), whose
    /// recipe is looked at in each reading and is no reason for another.
    #[test]
    fn no_reading_of_a_configuration_is_made_twice_for_one_plan() {
        for name in ["minimal", "imports-kinds", "dosdp-default", "components-all"] {
            let (root, repo) = repository(name);
            assert!(!repo.make.lists_left().is_empty(), "{name} has no list that a run fills");
            let made = made_by(|| repo.plan(&[]).unwrap());
            let mut each = made.clone();
            each.sort();
            each.dedup();
            assert!(!made.is_empty(), "{name}");
            assert_eq!(made.len(), each.len(), "{name}: {} readings, {} of them different", made.len(), each.len());
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    /// The names a function takes one by one come out the same whatever blank ends the value
    /// that lists them (`CHECKS = a b $(EMPTY)`), so the variable the function is in has no
    /// blank of its own, and no plan is written to find that out.
    #[test]
    fn a_blank_that_ends_a_list_a_function_takes_is_none_of_what_it_makes() {
        let dir = crate::scratch::dir().join("listed_blank");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let of = |lines: &str| {
            // One that a conditional tests as well is no parameter, whose default is stated.
            let rule = "ifneq ($(MADE),)\nout.txt:\n\techo \"[$(MADE)]\" > $@\nendif\n";
            std::fs::write(dir.join("Makefile"), format!("CHECKS = a b # two\n{lines}\n{rule}")).unwrap();
            let repo = OdkRepo::load(&dir).unwrap().to_plan();
            super::planner::build(&repo, &[]).unwrap();
            let ending = repo.make.ending_blanks.borrow().iter().cloned().collect::<Vec<_>>();
            ending
        };
        let none: [&str; 0] = [];
        for made in ["$(foreach c,$(CHECKS),-s $(c))", "$(addprefix x-,$(CHECKS))", "$(strip $(CHECKS))", "$(words $(CHECKS))"] {
            assert_eq!(of(&format!("MADE = {made}")), none, "{made}");
        }
        assert_eq!(of("MADE = $(CHECKS)"), ["CHECKS", "MADE"]);
        assert_eq!(of("MADE = $(subst a,c,$(CHECKS))"), ["CHECKS", "MADE"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
