//! Execute a [`Plan`] by chaining owlmake's existing commands.
//!
//! This is the ONLY path to a build. The plan is the instruction set; where it
//! came from — resolved by [`crate::odk`] from an existing repository layout, or
//! read from `owlmake.yaml` — is not visible from here and must not be. Each
//! artefact is built by threading temporary functional-syntax files through its
//! mapped steps, so every step runs the same command implementation the CLI does.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::cmd;
use crate::identity::Held;
use crate::io::spool::Spool;

mod claims;
mod dry_run;
pub mod fetch;
mod folders;
pub mod held_fetch;
pub mod image;
mod patterns;
pub mod recipe;
mod run_dirs;
pub mod schedule;
mod started;
mod terminal;
pub mod unfinished;
#[cfg_attr(
    not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))),
    path = "unwatched.rs"
)]
pub mod watch;

pub use claims::Claims;
pub use dry_run::Pretended;
use claims::{circular, claim, Claimed, OnTheWay};
pub use folders::Folders;
pub(crate) use run_dirs::{is_work_file, RunDirs};
pub use patterns::{build_pattern_product, PatternSeed};
use run_dirs::{made_work_dir, shared_file, StepFile};

use crate::plan::made::{goes_on_past, FileUse, Made};
use crate::plan::{shell, ArtefactPlan, Plan};
use crate::plan::step::{Op, SelectionSpec, Step};
use crate::odk::OdkRepo;

/// Everything the executor is allowed to read: the repository's directories and
/// the plan.
///
/// Deliberately NOT an [`OdkRepo`]. The plan is the build's only instruction
/// set — a legacy build file is an input to *planning*, never to execution — and
/// a type with no route to ingest's view of the repository enforces that at
/// compile time rather than by convention. Whatever the executor needs has to be
/// recorded in the plan at ingest ([`Plan::variables`], [`Plan::prerequisites`]);
/// if it is not there the build fails loudly, instead of quietly reading a file
/// the repository need not still have.
pub struct Repo<'a> {
    /// The `src/ontology` directory.
    pub dir: PathBuf,
    /// The repository root.
    pub root: PathBuf,
    pub plan: &'a Plan,
    /// `VAR=value` assignments given on THIS invocation's command line.
    ///
    /// A command-line assignment reaches the environment of every shelled-out
    /// recipe, which is what lets a repo's CI pass `ROBOT_ENV='…'` into a QC run.
    /// They are carried here and applied with `Command::env` at each spawn
    /// ([`Repo::environment`]) instead of being written into owlmake's own
    /// process environment with `std::env::set_var`, which would make one run's
    /// invocation visible to every later read in the process — including jq's
    /// `$ENV` — and is a bypass channel around the plan by construction.
    pub run_env: Vec<(String, String)>,
    /// The shell this run's command lines run in ([`given_shell`]).
    shell: crate::plan::RecipeShell,
    /// `-B`: run every step even when its target is up to date.
    pub always_make: bool,
    /// `-k`: go on with what does not need a target that failed, whatever it
    /// failed of.
    pub keep_going: bool,
    /// `-i`: go on past what fails in a recipe, and take its target for made.
    pub ignore_errors: bool,
    /// Whether this run refreshes the mirrors. FALSE means the mirror rules — the
    /// phony `mirror-%` and the `$(MIRRORDIR)/%.owl` copy — are not in play at all
    /// and the mirrors already on disk stand. The plan records those rules
    /// unconditionally, so execution is where the switch has to be honoured.
    pub refresh_mirrors: bool,
    /// Whether this run rebuilds the import modules, the same way. FALSE means the
    /// module rules are not in play and the committed `imports/*_import.owl` stand.
    /// The plan records those rules unconditionally, so execution is where the
    /// switch is honoured — and it must be, because MONDO's merged-import rule is
    /// one of them: a plain `om make mondo-simple.owl` would otherwise follow it
    /// into rebuilding `mirror/merged.owl` from mirrors a release build never
    /// downloads.
    pub refresh_imports: bool,
    /// The refresh groups this run was asked to REBUILD (`--rebuild GROUP`).
    /// Their switches alone (`IMP=true`, `MIR=true`) only make their rules exist,
    /// and a target of theirs is made again when a prerequisite is newer, as any
    /// target is ([`made_again_anyway`]).
    rebuilt_groups: Vec<crate::plan::RefreshGroup>,
    /// The mirrors / imports group was pinned EXPLICITLY this run (`MIR=false`,
    /// `IMP=false`, `--keep`). See [`ExecOpts::mirrors_pinned`]: it decides what
    /// a pin means for a file that is absent.
    pub mirrors_pinned: bool,
    pub imports_pinned: bool,
    /// The run keeps the mirrors by the name of the group ([`ExecOpts::mirrors_kept`]).
    pub mirrors_kept: bool,
    /// The run keeps the imports by the name of the group ([`ExecOpts::imports_kept`]).
    pub imports_kept: bool,
    /// The switch of the imports is off in this run ([`ExecOpts::imports_off`]).
    pub imports_off: bool,
    /// ODK `PAT`. FALSE means the DOSDP products are the committed ones, and the
    /// import seed's pattern half is extracted from `definitions.owl` rather than
    /// from the per-pattern term files — a different derivation, not a skipped
    /// one, so execution has to know which of the two applies.
    pub regenerate_patterns: bool,
    /// The refresh groups this run KEEPS — the plan's own groups beyond mirrors
    /// and imports, which have their own fields above. A target named by one is
    /// pinned exactly as `MIR=false` pins a mirror.
    pub kept_groups: Vec<crate::plan::RefreshGroup>,
    /// Targets whose recipe has already run in THIS invocation.
    ///
    /// A target is built at most once per run, however many paths reach it. One
    /// `seen` set per entry point — `run_target_recipe_planned` and each
    /// `ensure_built` — is not enough: a phony reached twice would then run twice,
    /// and HPO's `mirror-<id>` is reached once as a target and again as
    /// `mirror/<id>.owl`'s prerequisite, which would download all eleven mirrors
    /// TWICE (24 fetches).
    /// Borrowed from [`crate::odk::OdkRepo`], which lives for the whole run — a
    /// `Repo` is rebuilt per phase and could not carry this itself.
    pub built: &'a std::sync::Mutex<std::collections::HashSet<String>>,
    /// Targets whose build FAILED in this invocation — see [`crate::odk::OdkRepo`].
    /// A target naming one of these as a prerequisite cannot be up to date,
    /// however old the file sharing its name is.
    pub failed: &'a std::sync::Mutex<std::collections::HashSet<String>>,
    /// What the plan's captures printed when this invocation started building
    /// — see [`crate::odk::OdkRepo::captured`].
    pub captured: &'a std::sync::Mutex<Option<std::sync::Arc<Vec<(String, String)>>>>,
    /// The targets being built right now — see [`Claims`].
    pub claims: &'a Claims,
    /// The folders this run has read — see [`Folders`].
    folders: &'a Folders,
    /// Where this run only says what it would do (`-n`): what it takes for made
    /// ([`dry_run`]). Whatever asks the walk of a build whether a file is there, or
    /// how old it is, asks [`Repo::there`] and [`Repo::modified`].
    dry_run: Option<&'a Pretended>,
    /// Whether a failure has ended the run: no recipe starts then, those of the targets
    /// that others are waiting for among them.
    ended: schedule::Ended,
    /// How many targets may be built at once. One builds them in sequence on
    /// the calling thread — the goals in the order given, each after what it
    /// needs; more builds every target whose prerequisites are done, in that
    /// same order of readiness, on that many threads.
    pub jobs: usize,
    /// What the run was asked for by name (see [`ExecOpts::asked_for`]).
    asked_for: Vec<String>,
    /// This run's `--assume-new` files (see [`ExecOpts::assume_new`]).
    pub assume_new: Vec<String>,
    /// Where release artefacts are written: the build directory, or the
    /// directory a run names with `--output-dir`. An artefact written elsewhere
    /// is left in the build directory as well ([`mirror_into_ontology_dir`]),
    /// which is where the recipes that read it look.
    pub output_dir: PathBuf,
    /// Which of the plan's targets its pattern targets make, worked out when the
    /// first target is looked at ([`Repo::missing_for`]).
    pattern_made: std::sync::OnceLock<crate::plan::stems::PatternMade>,
    /// The place of each target in the order one job comes to them ([`Repo::comes_to`]).
    come_to: std::sync::OnceLock<std::collections::HashMap<String, usize>>,
}

/// The shell the command lines of a run of `plan` run in: the plan's, with what the
/// run's command line gives `SHELL` and `.SHELLFLAGS` in its place.
fn given_shell(plan: &Plan, assignments: &[(String, String)]) -> crate::plan::RecipeShell {
    let given = |of: &str| assignments.iter().rev().find(|(name, _)| name == of).map(|(_, value)| value.as_str());
    plan.shell.given(given(shell::PROGRAM_NAME), given(shell::FLAGS_NAME))
}

/// Why a run of `plan` given `assignments` cannot run its command lines as the build
/// configuration has them run: in a program that is no shell, or under options that
/// decide otherwise than the plan's what follows a command that fails.
pub fn refuse_shell(plan: &Plan, assignments: &[(String, String)]) -> Result<()> {
    let shell = given_shell(plan, assignments);
    if let Some(why) = shell.refused() {
        bail!("{why}");
    }
    if shell.stops_at_a_failure() != plan.shell.stops_at_a_failure() {
        bail!(
            "`.SHELLFLAGS={}`, from the command line, asks for a build this plan does not describe: whether a \
             recipe line goes on past a command that fails is part of what it states",
            assignments.iter().rev().find(|(name, _)| name == shell::FLAGS_NAME).map_or("", |(_, value)| value)
        );
    }
    Ok(())
}

impl<'a> Repo<'a> {
    /// The executor's view of an ingested repo: its directories, plus the plan
    /// generated from it, carrying this run's command-line variable
    /// assignments and `-B`. This constructor is the single seam between the
    /// two.
    fn of_with(repo: &'a OdkRepo, plan: &'a Plan, opts: &ExecOpts) -> Repo<'a> {
        Repo {
            dir: repo.dir.clone(),
            root: repo.root.clone(),
            plan,
            run_env: opts.run_env.clone(),
            shell: given_shell(plan, &opts.run_env),
            always_make: opts.always_make,
            keep_going: opts.keep_going,
            ignore_errors: opts.ignore_errors,
            refresh_mirrors: opts.refresh_mirrors,
            refresh_imports: matches!(opts.imports_mode, ImportsMode::Fresh),
            rebuilt_groups: plan
                .refresh_groups
                .iter()
                .filter(|g| opts.rebuild.contains(&g.name))
                .cloned()
                .collect(),
            mirrors_pinned: opts.mirrors_pinned,
            imports_pinned: opts.imports_pinned,
            mirrors_kept: opts.mirrors_kept,
            imports_kept: opts.imports_kept,
            imports_off: opts.imports_off,
            regenerate_patterns: opts.patterns_mode == PatternsMode::Regenerate,
            kept_groups: plan
                .refresh_groups
                .iter()
                .filter(|g| opts.kept_groups.iter().any(|k| *k == g.name))
                .cloned()
                .collect(),
            built: &repo.built,
            failed: &repo.failed,
            captured: &repo.captured,
            claims: &repo.claims,
            folders: &repo.folders,
            dry_run: opts.dry_run.then_some(&repo.pretended),
            ended: Default::default(),
            // What a run would do is said in the order one job does it.
            jobs: if opts.dry_run { 1 } else { opts.jobs.max(1) },
            assume_new: opts.assume_new.clone(),
            asked_for: opts.asked_for.clone(),
            output_dir: opts.output_dir.clone(),
            pattern_made: Default::default(),
            come_to: Default::default(),
        }
    }

    /// Whether this run was asked to rebuild the group called `group`.
    fn rebuilds(&self, group: &str) -> bool {
        self.rebuilt_groups.iter().any(|g| g.name == group)
    }

    /// The file for want of which the build has no rule for `target` as the tree
    /// stands now ([`PatternMade::missing_for`]): asked when the target's turn
    /// comes, so that a file an earlier target of the run wrote is there.
    ///
    /// [`PatternMade::missing_for`]: crate::plan::stems::PatternMade::missing_for
    fn missing_for(&self, target: &str) -> Result<Option<String>> {
        Ok(self.pattern_made()?.missing_for(target, &|file| self.target_file(file).is_some()))
    }

    /// Which of the plan's targets its pattern targets make.
    fn pattern_made(&self) -> Result<&crate::plan::stems::PatternMade> {
        if let Some(made) = self.pattern_made.get() {
            return Ok(made);
        }
        let kept: Vec<String> = self.kept_groups.iter().map(|g| g.name.clone()).collect();
        let ruleless = ruleless(self.plan, self.mirrors_pinned, self.mirrors_kept, self.imports_pinned, self.imports_kept, &kept);
        let made = crate::plan::stems::PatternMade::of(self.plan, ruleless, &self.asked_for)?;
        Ok(self.pattern_made.get_or_init(|| made))
    }

    /// Whether the file of `target` stays as it is when its recipe does not finish
    /// ([`Plan::precious`]). What the plan says of a pattern target it says of the
    /// targets that one makes, and of what owlmake's own engines make under such a name;
    /// a target of that shape with a rule of its own is another.
    fn is_precious(&self, target: &str) -> Result<bool> {
        let made = || self.pattern_made().map(|made| made.maker(target));
        is_precious(self.plan, target, &|name| names_one_file(self, name, target), made)
    }

    /// Run `make`, which makes `target` at `file`, and the files the plan says it makes
    /// with it. One it leaves unfinished goes: in any build when the run is interrupted,
    /// and where the plan says so ([`Plan::delete_on_error`]) when `make` fails, but for a
    /// run that goes on past what fails. A run that a failure has ended makes nothing.
    fn making<T>(&self, target: &str, file: &Path, make: impl FnOnce() -> Result<T>) -> Result<T> {
        self.ended.refuse()?;
        let running = self.begin_making(target, file)?;
        let made = make();
        if made.is_err() && self.plan.delete_on_error && !self.ignore_errors {
            running.failed();
        }
        made
    }

    /// The other targets that one run of the recipe of `target` makes: those of the pattern
    /// rule that makes it, and those the plan says are made with it
    /// ([`ArtefactPlan::made_by`], [`ArtefactPlan::made_with`]).
    fn made_at_once_with(&self, target: &str) -> Result<Vec<String>> {
        let mut with_it = self.pattern_made()?.made_with(target, &self.plan.pattern_targets);
        let of = self.target(target);
        let maker = of.map_or(target, |a| a.made_by.as_deref().unwrap_or(target));
        with_it.extend(of.into_iter().flat_map(|a| &a.made_with).cloned());
        let planned = self.plan.artefacts.iter().chain(&self.plan.prerequisites);
        let by_its_steps = planned.filter(|a| a.target == maker || a.made_by.as_deref() == Some(maker));
        with_it.extend(by_its_steps.filter(|a| a.target != target).map(|a| a.target.clone()));
        Ok(with_it)
    }

    /// The place of `target` in the order in which one job comes to run the recipes of what
    /// this run asks for: each target after what it needs, and that in the order it is
    /// listed. `None` for one that nothing asked for needs.
    fn comes_to(&self, target: &str) -> Option<usize> {
        let order = self.come_to.get_or_init(|| {
            let goals = if self.asked_for.is_empty() { &self.plan.default_targets } else { &self.asked_for };
            let mut order = std::collections::HashMap::new();
            let mut seen: std::collections::HashSet<&str> = Default::default();
            // Each target twice: to come to what it needs, and to be made after it.
            let mut next: Vec<(&str, bool)> = goals.iter().rev().map(|goal| (goal.as_str(), false)).collect();
            while let Some((name, made)) = next.pop() {
                if made {
                    let place = order.len();
                    order.insert(name.to_string(), place);
                } else if seen.insert(name) {
                    next.push((name, true));
                    let needs = self.target(name).map_or(&[][..], |a| &a.needs);
                    next.extend(needs.iter().rev().map(|need| (need.as_str(), false)));
                }
            }
            order
        });
        order.get(target).copied()
    }

    /// The target of the plan that states the steps `a` is made by: itself, or the one the
    /// plan says makes it ([`ArtefactPlan::made_by`]).
    fn stating_the_steps_of<'p>(&'p self, a: &'p ArtefactPlan) -> &'p ArtefactPlan {
        a.made_by.as_deref().and_then(|maker| self.target(maker)).unwrap_or(a)
    }

    /// Record that `target` is being made at `file`, with the files the plan says are made
    /// with it, for as long as what this gives lives. The precious ones are left out.
    fn begin_making(&self, target: &str, file: &Path) -> Result<unfinished::Running> {
        let mut files = Vec::new();
        let with_it = self.made_at_once_with(target)?;
        for name in std::iter::once(target).chain(with_it.iter().map(String::as_str)) {
            if self.plan.is_phony(name) || self.is_precious(name)? {
                continue;
            }
            // A recipe writes its target where it names it, and a run that writes its
            // products elsewhere puts it there.
            let named = self.dir.join(name);
            files.extend((name == target && !is_same_entry(&named, file)).then(|| (name.to_string(), file.to_path_buf())));
            files.push((name.to_string(), named));
        }
        Ok(unfinished::Running::begin(files))
    }

    /// Whether the build has a rule for `target` as the tree stands now. Without
    /// one, a file on disk stands and is said to, and one that is not there is
    /// an error ([`NoRule`]).
    fn has_rule(&self, target: &str) -> Result<bool> {
        let Some(missing) = self.missing_for(target)? else { return Ok(true) };
        let under = pinned_by(self, &missing).filter(|pin| pin.explicit).map(|pin| pin.to_string());
        if self.target_file(target).is_none() {
            return Err(NoRule { target: target.to_string(), needed_by: None, missing: Some(missing), under }.into());
        }
        status!("make: `{target}` stands: it would be made from {}", wanting(&missing, under.as_deref()));
        Ok(false)
    }

    /// Where `target`'s own file is, if it exists: at the path its recipe names,
    /// from the build directory, or where this run writes its products
    /// ([`Repo::output_paths`]).
    ///
    /// The repository root is no such place, though a release is published
    /// there. ZFA commits `zfa.owl` at its root, a copy of the last release, and
    /// `src/ontology/zfa.owl` is another file: one the build makes while it is
    /// absent, whatever the root holds.
    fn target_file(&self, target: &str) -> Option<PathBuf> {
        std::iter::once(self.dir.join(target))
            .chain(self.output_paths(target).into_iter().flatten())
            .find(|p| self.there(p))
    }

    /// Where this run writes the release artefact `target`: in the output
    /// directory, which is the build directory unless the run names another. A
    /// target may be named from the repository root as well as from the build
    /// directory (`src/ontology/mondo_edges.tsv`, `mondo_edges.tsv`), and the
    /// output directory holds it under the second name.
    fn output_paths(&self, target: &str) -> [Option<PathBuf>; 2] {
        let stripped = self
            .dir
            .strip_prefix(&self.root)
            .ok()
            .and_then(|d| Path::new(target).strip_prefix(d).ok())
            .map(|p| self.output_dir.join(p));
        [Some(self.output_dir.join(target)), stripped]
    }

    /// Where the build may keep `target` besides the path its recipes name: the
    /// output directory, and the repository root, where a release goes. A run that
    /// has either as its output directory leaves a hard link there, so the file at one
    /// of these paths may be the file at the recipe path under a second name.
    fn published_paths(&self, target: &str) -> impl Iterator<Item = PathBuf> {
        self.output_paths(target).into_iter().flatten().chain([self.root.join(target)])
    }

    /// Whether `to` is a name the build publishes `target` under and `from`, the
    /// target at its recipe path, is that same file under its other name. A
    /// recipe that copies one onto the other is copying between two files of
    /// equal content, which the build keeps as one.
    fn published_as(&self, target: &str, from: &Path, to: &Path) -> bool {
        recipe::same_file(from, to)
            && !is_same_entry(from, to)
            && self.published_paths(target).any(|p| is_same_entry(&p, to))
    }

    /// When `target` was last made: the time of its own file, whatever others its recipe
    /// makes with it. A target that is a directory was made at the directory's own time,
    /// which a file added to it or taken out moves and a change to a file in it does not. One
    /// whose several rules are being run was made before any of them was
    /// ([`make_by_each_rule`]).
    fn made_at(&self, target: &str) -> Option<std::time::SystemTime> {
        match self.claims.before_its_rules(target) {
            Some(made) => made,
            None => self.modified(&self.target_file(target)?),
        }
    }

    /// Whether `a` needs a target that is no file once it is made: a phony one,
    /// or one whose rule leaves nothing of its name (`FORCE:`). No file is as
    /// new as that, so what needs it is made again on every run. Asked once what
    /// `a` needs is up to date.
    ///
    /// An order-only prerequisite says when `a` may be made and never that it
    /// must be. A missing intermediate is made only for a target that is out of
    /// date without it, and a circular prerequisite is dropped.
    fn needs_what_is_no_file(&self, a: &ArtefactPlan) -> bool {
        a.needs
            .iter()
            .filter(|need| !a.order_only.contains(need))
            .any(|need| self.leaves_no_file(need) && circular(self, need).is_none())
    }

    /// Whether the target `need` is no file once it is made.
    fn leaves_no_file(&self, need: &str) -> bool {
        self.is_always_made(need)
            || (self.target(need).is_some_and(|t| !t.missing_rule && !self.is_intermediate(t))
                && self.target_file(need).is_none())
            || mirror_import_for(self, need)
                .is_some_and(|imp| mirror_made_of_nothing(self, imp) && (!mirror_goes(self, imp) || made_no_mirror(self, imp)))
    }

    /// Whether `target` is phony, and so made again on every run. One the run takes
    /// as new (`--assume-new`) counts as a file like any other it takes so.
    fn is_always_made(&self, target: &str) -> bool {
        self.plan.is_phony(target) && !assumed_new(self, target)
    }

    /// Whether `a` is a file on the way to another and no more: one whose absence
    /// is no reason to make again what needs it. A name only pattern rules give is
    /// one, and so is one the build removes when it is done with it, whatever rule
    /// makes it (`.INTERMEDIATE: mid.txt`).
    fn is_intermediate(&self, a: &ArtefactPlan) -> bool {
        a.intermediate || self.plan.transient_targets.contains(&a.target)
    }

    /// A build-time variable the plan recorded (`SRC`, `OTHER_SRC`, `ROBOT`,
    /// `OBOBASE`, …); `""` when the plan does not carry it.
    fn var(&self, name: &str) -> &str {
        self.plan.variables.get(name).map(String::as_str).unwrap_or("").trim()
    }

    /// What this run names the ontology command as, where that is another
    /// way than the plan is written under and `text`, a text of a step, spells
    /// the plan's: the step holds that text, and cannot be given the run's.
    fn renamed_launcher_in(&self, text: &str) -> Option<&str> {
        use crate::plan::LAUNCHER;
        let planned = self.plan.assigned.get(LAUNCHER).and_then(|v| v.as_deref()).unwrap_or("").trim();
        let given = self.run_env.iter().rev().find(|(name, _)| name == LAUNCHER).map(|(_, value)| value.trim())?;
        if given == planned {
            return None;
        }
        let program = |text: &str| text.split_whitespace().next().unwrap_or("").to_string();
        let spelled = [program(planned), program(self.var(LAUNCHER))];
        text.split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '=' | '`' | '\'' | '"'))
            .any(|word| !word.is_empty() && spelled.iter().any(|s| s == word))
            .then_some(given)
    }

    /// The ontology command as the plan names it, for running `command`, a
    /// step that is a command line: refused where the run names the command
    /// another way and `command` spells the plan's.
    fn launcher(&self, command: &str) -> Result<&str> {
        self.as_the_launcher_is_planned(command)?;
        Ok(self.var(crate::plan::LAUNCHER))
    }

    /// Refuse `text`, a text of a step about to run, where it spells the
    /// ontology command as the plan is written and the run names it another
    /// way.
    fn as_the_launcher_is_planned(&self, text: &str) -> Result<()> {
        if let Some(given) = self.renamed_launcher_in(text) {
            bail!(
                "`{}={given}`: this step names the ontology command as the plan is written, `{}`, \
                 and cannot be given the run's:\n  {text}",
                crate::plan::LAUNCHER,
                self.plan.assigned.get(crate::plan::LAUNCHER).and_then(|v| v.as_deref()).unwrap_or("").trim(),
            );
        }
        Ok(())
    }

    /// Refuse `a` where the run's command line gives a variable another value than
    /// the one its steps are written under for it alone
    /// ([`ArtefactPlan::own_variables`]), or a recipe this run has run gives it one that
    /// overrides what the recipe of `a` assigns.
    fn own_variables_hold(&self, a: &ArtefactPlan) -> Result<()> {
        let overriding = self.claims.given();
        for (name, value) in &a.own_variables {
            let given = overriding.get(name).filter(|given| given.overrides);
            if let Some(given) = given.filter(|given| value.is_none() || given.value != *value) {
                bail!(
                    "no plan can state how `{}` is made after `{by}`: its steps are written under a value of its own for \
                     `{name}`, and the recipe of `{by}`, which this run has run, overrides that (`$(eval override {name} …)`)",
                    a.target,
                    by = given.by,
                );
            }
            let Some((_, given)) = self.run_env.iter().rev().find(|(n, _)| n == name) else { continue };
            if value.as_deref().map(str::trim) == Some(given.trim()) {
                continue;
            }
            bail!(
                "`{name}={given}` asks for a build of `{}` this plan does not describe: the build gives it a value \
                 of its own for `{name}`, {}, and its steps are written under that",
                a.target,
                match value {
                    Some(value) => format!("`{value}`"),
                    None => "which it works out as it runs".to_string(),
                },
            );
        }
        Ok(())
    }

    /// `a` as its recipe runs now: each reference to a variable the recipes of the run
    /// give a value ([`crate::plan::RecipeVariables::takes`]) replaced by the one the
    /// last of them gave, or the one it has where none has. `None` where it refers to
    /// none.
    ///
    /// The target fails where a recipe the run has run gave a variable its steps hold
    /// another value of, or one no plan can state.
    fn given_what_ran_before(&self, a: &ArtefactPlan) -> Result<Option<ArtefactPlan>> {
        let variables = &a.recipe_variables;
        if variables.takes.is_empty() && variables.holds.is_empty() {
            return Ok(None);
        }
        let given = self.claims.given();
        let held = variables.holds.iter().filter_map(|name| Some((name, given.get(name)?)));
        // One that stands in the place of a variable the run's environment does not have is
        // referred to nowhere.
        let referred_to = crate::spec::variables_taken(a);
        let unstated = referred_to.iter().filter_map(|name| Some((name, given.get(name)?)));
        if let Some((name, given)) = held.chain(unstated.filter(|(_, given)| given.value.is_none())).next() {
            bail!(
                "no plan can state how `{}` is made after `{by}`: its recipe reads `$({name})`, and the recipe of \
                 `{by}`, which this run has run, gives that another value for every recipe after it{}. In a run that \
                 does not make `{by}`, it is made with the value the build configuration gives",
                a.target,
                match (&given.value, variables.holds.contains(name)) {
                    (Some(value), true) => format!(", `{value}`, where the plan states the steps with it written in"),
                    _ => ", one that is worked out where it is read".to_string(),
                },
                by = given.by,
            );
        }
        let overriding: Vec<&String> = given.iter().filter(|(_, given)| given.overrides).map(|(name, _)| name).collect();
        let mut a = a.clone();
        // A value that overrides a command line's does in the environment too, where one
        // that is not exported and stands in the place of none leaves no process any
        // ([`Plan::replace_only_what_the_environment_has`]).
        for step in &mut a.steps {
            let Step::Export { exported } = step else { continue };
            for (name, exported) in exported.iter_mut().filter(|(name, _)| overriding.contains(name)) {
                use crate::plan::Exported;
                match exported {
                    Exported::Made { value, .. } if *value != crate::plan::given_ref(name, false) => {}
                    Exported::Made { replaces: true, .. } => *exported = Exported::Withheld(crate::plan::Withheld),
                    Exported::Made { overrides, .. } => *overrides = true,
                    _ => {}
                }
            }
        }
        let given = given.iter().filter_map(|(name, given)| Some((name.clone(), given.value.clone()?))).collect();
        crate::spec::bind_given_variables(&a, &given).map(Some)
    }

    /// The scratch directory the plan's `TMPDIR` names, resolved under the
    /// ontology directory. `tmp` is the value assumed when the plan carries no
    /// `TMPDIR`, and it is the ONLY case in which the recorded value is not used:
    /// `all_pattern_terms.txt` and the per-pattern seed files are written here and
    /// read back by the import-seed rules, so writing them anywhere other than
    /// where the plan says would leave those rules reading a stale file or none.
    fn tmp_dir(&self) -> PathBuf {
        self.dir.join(match self.var("TMPDIR") {
            "" => "tmp",
            v => v,
        })
    }

    /// The plan entry that builds `target`, over the recorded prerequisites and
    /// then the release artefacts. This is the only rule lookup there is: the
    /// answer comes from the plan, or there is no answer.
    fn target(&self, name: &str) -> Option<&'a ArtefactPlan> {
        self.plan
            .prerequisites
            .iter()
            .chain(self.plan.artefacts.iter())
            .find(|a| a.target == name && !a.missing_rule)
    }
}

/// No rule makes a target, and it is not there.
#[derive(Debug)]
struct NoRule {
    target: String,
    /// The target that asked for it, where one did.
    needed_by: Option<String>,
    /// Where a pattern target makes a target of its name, the file that begins
    /// with, which is not there and which nothing makes.
    missing: Option<String>,
    /// The switch that leaves the run no rule for that file, where one does.
    under: Option<String>,
}

/// `missing`, a file that is not there and that nothing makes, as a message names it.
fn wanting(missing: &str, under: Option<&str>) -> String {
    let under = under.map(|switch| format!(" under {switch}")).unwrap_or_default();
    format!("`{missing}`, which is not there and which nothing makes{under}")
}

impl std::fmt::Display for NoRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no rule to make target `{}`", self.target)?;
        if let Some(by) = &self.needed_by {
            write!(f, ", needed by `{by}`")?;
        }
        match (&self.missing, image::why_no_rule(&self.target)) {
            (Some(missing), _) => write!(f, ": it would be made from {}", wanting(missing, self.under.as_deref())),
            (None, Some(why)) => write!(f, ": {why}"),
            (None, None) => Ok(()),
        }
    }
}

impl std::error::Error for NoRule {}

/// The error of `target`, which is needed by `needed_by`, is not there, and has
/// no rule.
fn no_rule(target: &str, needed_by: &str) -> anyhow::Error {
    without_a_rule(target, Some(needed_by))
}

/// [`no_rule`], for a target that a run may have asked for itself.
pub fn without_a_rule(target: &str, needed_by: Option<&str>) -> anyhow::Error {
    NoRule { target: target.to_string(), needed_by: needed_by.map(str::to_string), missing: None, under: None }.into()
}

/// `ran`, what came of the recipe of `target`, for a run that may go on past what fails
/// in one (`-i`): it says what failed, and the target counts as made. A target that
/// nothing makes is no failure of a recipe, and neither is a step that is refused. Both end
/// every run.
fn passed_over(repo: &Repo, target: &str, ran: Result<()>) -> Result<()> {
    match ran {
        Err(e) if repo.ignore_errors && e.downcast_ref::<NoRule>().is_none() && !started::is_refused(&e) => {
            status!("make: [{target}] ignored: {e:#}");
            Ok(())
        }
        ran => ran,
    }
}

/// Have `make` make each of `needs`, what a target needs, in order. The first that
/// fails ends it. Under `-k` the others are made all the same, for whatever else
/// needs them, and the target fails by the first.
fn each_need<N>(
    repo: &Repo,
    needs: impl IntoIterator<Item = N>,
    mut make: impl FnMut(N) -> Result<()>,
) -> Result<()> {
    let mut first = Ok(());
    for need in needs {
        let made = make(need);
        if made.is_err() && !repo.keep_going {
            return made;
        }
        first = first.and(made);
    }
    first
}

/// `made`, what came of making `target`. A failure is recorded (`Repo::failed`), so that
/// whatever reaches the target later in the run is told so and does not try it again. One
/// left half made is no failure to what comes to it later ([`claims::leave_half_made`]).
fn noting_a_failure<T>(repo: &Repo, target: &str, made: Result<T>) -> Result<T> {
    if made.is_err() && repo.claims.fails_with(target).is_none() {
        repo.failed.lock().unwrap().insert(target.to_string());
    }
    made
}

/// `made`, what came of making one thing a target needs, and then what comes of `next`,
/// which makes the rest: a failure ends it, or goes on under `-k`, as in [`each_need`].
fn and_the_rest(repo: &Repo, made: Result<()>, next: impl FnOnce() -> Result<()>) -> Result<()> {
    match made {
        Err(_) if !repo.keep_going => made,
        _ => made.and(next()),
    }
}

/// `built`, what came of building a prerequisite of `target`: where no rule makes
/// the prerequisite, the error says what needed it.
fn needed_by(target: &str, built: Result<()>) -> Result<()> {
    built.map_err(|mut e| {
        if let Some(no_rule) = e.downcast_mut::<NoRule>() {
            no_rule.needed_by.get_or_insert_with(|| target.to_string());
        }
        e
    })
}

/// A target that exists only while the mirrors are being refreshed — so with them
/// pinned it is not a target at all and the mirror on disk stands.
///
/// Two shapes: the phony `mirror-<id>` that fetches upstream into
/// `$(TMPDIR)/mirror-<id>.owl`, and the `$(MIRRORDIR)/%.owl` rule that copies that
/// over the pinned `mirror/<id>.owl`.
/// The plan's `mirrors` refresh group names the second but not the first, so both
/// are matched here — skipping only the copy still re-downloads. A `mirror-<id>` that
/// is a target of the plan states itself what the switch makes of it.
fn is_mirror_target(repo: &Repo, target: &str) -> bool {
    if repo.target(target).is_none() && repo.plan.imports.iter().any(|i| target == format!("mirror-{}", i.id)) {
        return true;
    }
    repo.plan
        .refresh_groups
        .iter()
        .filter(|g| g.name == "mirrors")
        .any(|g| g.targets.iter().any(|t| t == target))
}

/// Whether a run that pins the mirrors pins `target`, one of them
/// ([`is_mirror_target`]). It does where the switch decides if there is a rule for it. A
/// mirror whose rule stands whatever the switch is
/// ([`crate::plan::ImportPlan::mirror_outside_its_switch`]) is made by that rule under
/// `MIR=false`. `--keep mirrors` pins it all the same, as `--rebuild mirrors` reaches it.
fn decided_by_mir(repo: &Repo, target: &str) -> bool {
    repo.mirrors_kept || !mirror_import_for(repo, target).is_some_and(|imp| imp.mirror_outside_its_switch)
}

/// Whether the recipe of `target` runs however new its file is: under `-B`, and for
/// a target of a group this run was asked to rebuild. That asks for the recipes of
/// the group to run and not for them to be considered, so a file that is there is no
/// answer, whether the target is a goal of the run or something a goal needs.
///
/// Every place that asks whether a target is to be made again asks this first.
fn made_again_anyway(repo: &Repo, target: &str) -> bool {
    repo.always_make
        || repo.rebuilt_groups.iter().any(|group| match group.name.as_str() {
            "imports" => is_import_target(repo, target) && mirror_import_for(repo, target).is_none(),
            "mirrors" => is_mirror_target(repo, target),
            other => {
                group.targets.iter().any(|t| names_one_file(repo, t, target))
                    || (other == "patterns" && patterns::is_product(repo, target))
            }
        })
}

/// The switch that PINS `target` for this run, if any.
///
/// A pinned target's rule is not in play: under the switch the run turned off it
/// does not exist, so the file on disk is final and nothing may rebuild it or
/// fetch anything on its behalf. Every group answers the same question, so they
/// are asked here in one place and the answer names the switch, which is what a
/// message about a pinned file has to say.
fn pinned_by(repo: &Repo, target: &str) -> Option<Pin> {
    if let Some(pin) = kept_with_its_group(repo, target) {
        return Some(pin);
    }
    if mirror_import_for(repo, target).is_some_and(|imp| pinned_by_the_imports(repo, imp)) {
        return Some(Pin::of(repo.plan, "imports", true));
    }
    // Kept by default, the mirrors are the files of the imports, which owlmake
    // fetches itself. A target of the group the plan has a rule for is made by
    // that rule while the run leaves the switch on: an ordinary target, made when
    // it is absent or out of date.
    if !repo.refresh_mirrors
        && is_mirror_target(repo, target)
        && ((repo.mirrors_pinned && decided_by_mir(repo, target)) || repo.target(target).is_none())
    {
        return Some(Pin::of(repo.plan, "mirrors", repo.mirrors_pinned && decided_by_mir(repo, target)));
    }
    // Kept by default, the imports are the modules and what else is made from a
    // mirror: an ordinary build fetches no mirror to cut them from again. Any
    // other target of the group is in it because its rule stands under the
    // switch, and while the run leaves that on the rule is an ordinary one.
    let made_from_a_mirror = || {
        let mirrors = Path::new(mirror_dir_name(repo));
        repo.target(target).is_none_or(|a| a.needs.iter().any(|n| Path::new(n).parent() == Some(mirrors)))
            || repo.plan.merged_import.as_deref().is_some_and(|m| names_one_file(repo, m, target))
            || repo.plan.imports.iter().any(|i| names_one_file(repo, &i.output, target))
    };
    if !repo.refresh_imports && is_import_target(repo, target) {
        let decided = decided_by_imp(repo, target);
        if (repo.imports_off && decided) || made_from_a_mirror() {
            let explicit = repo.imports_pinned && decided;
            return Some(Pin::of(repo.plan, "imports", explicit));
        }
    }
    None
}

/// The pin of a group other than the mirrors and the imports that the run keeps and
/// `target` is in, by a switch it turned off (`IMP_LARGE=false`) or by the group's name.
///
/// Such a group is a plain list of targets, so membership is the whole test. A member is
/// matched by its path, as an import is ([`is_import_target`]): two files of one name in
/// two directories are two targets. Default and explicit are not distinguished in what a
/// run keeps; it is treated as explicit, which keeps the strict answer for absent files.
fn kept_with_its_group(repo: &Repo, target: &str) -> Option<Pin> {
    let group = repo.kept_groups.iter().find(|g| g.targets.iter().any(|t| names_one_file(repo, t, target)))?;
    Some(Pin { flag: group.flag.clone(), group: group.name.clone(), explicit: true })
}

/// The pin that keeps `target`, which the rule `a` makes, whatever its age.
///
/// A target the run keeps only because that is its group's default is still
/// the product of its own rule where the build has a rule for the mirror it
/// is made from, as an import module cut from such a mirror is
/// ([`ensure_import_module`]), and where it is a module whose mirror is not
/// there: it is an ordinary file target, made again when what it is made from
/// is newer than it. EFO's
/// `build/mondo-mirror-obsoletes.tsv` reads `mirror/mondo.owl`, which
/// `mondo_mirror_version.txt` pins, so a new MONDO release there leaves the
/// table out of date. A target the caller pinned stands whatever its age.
fn kept_by(repo: &Repo, target: &str, a: &ArtefactPlan) -> Option<Pin> {
    let follows_its_rule = made_from_a_mirror_with_a_rule(repo, a)
        || import_module_for(repo.plan, target).is_some()
        || merged_import_follows_its_rule(repo, target);
    pinned_by(repo, target).filter(|pin| pin.explicit || !follows_its_rule)
}

/// The targets of `plan` a run has no rule for: the members of each group it was
/// told to keep. The rules that make them stand under the switch the run turned
/// off, so each is a file of the repository or nothing at all, and what a pattern
/// target makes from one that is not there has no rule either. The mirrors and the
/// import modules owlmake makes by its own engines are members of their groups, a mirror
/// or a module the plan states a rule for only where the switch decides that rule or the
/// run keeps the group by its name (`mirrors_kept`, `imports_kept`). A mirror whose recipe
/// tests a switch itself has a rule under every value of that one
/// ([`crate::plan::ImportPlan::mirror_tests_imports`],
/// [`crate::plan::ImportPlan::mirror_tests_its_switch`]).
/// A `mirror-<id>` that a switch other than `MIR` takes the rule of is phony all the same:
/// what is made from it is made, of the mirror there is.
pub fn ruleless(
    plan: &Plan,
    mirrors_pinned: bool,
    mirrors_kept: bool,
    imports_pinned: bool,
    imports_kept: bool,
    kept_groups: &[String],
) -> std::collections::HashSet<String> {
    let kept = |name: &str| match name {
        "mirrors" => mirrors_pinned,
        "imports" => imports_pinned,
        _ => kept_groups.iter().any(|g| g == name),
    };
    // The files of the mirrors a run that turns `MIR` off makes all the same.
    let has_its_rule = |imp: &&crate::plan::ImportPlan| imp.mirror_outside_its_switch && !mirrors_kept;
    let made: Vec<String> = plan.imports.iter().filter(has_its_rule).map(|imp| mirror_file(plan, imp)).collect();
    let groups = plan.refresh_groups.iter().filter(|g| kept(&g.name));
    let fetches_a_mirror = |t: &&String| plan.imports.iter().any(|i| **t == mirror_name(&i.id));
    let is_out = |g: &crate::plan::RefreshGroup, t: &&String| !fetches_a_mirror(t) && !(g.name == "mirrors" && made.contains(t));
    let mut out: std::collections::HashSet<String> =
        groups.flat_map(|g| g.targets.iter().filter(|t| is_out(g, t)).cloned()).collect();
    if mirrors_pinned {
        // One that is a target of the plan goes with the switch where its own rule does, and
        // not where the mirror's does.
        let mirrors = plan.refresh_groups.iter().find(|g| g.name == "mirrors");
        let goes_by_itself = |name: &String| {
            mirrors.is_some_and(|g| g.targets.contains(name))
                && plan.artefacts.iter().chain(&plan.prerequisites).any(|a| a.target == *name)
        };
        let names = plan.imports.iter().map(|imp| (imp, mirror_name(&imp.id)));
        out.extend(names.filter(|(imp, name)| !has_its_rule(imp) || goes_by_itself(name)).map(|(_, name)| name));
    }
    if imports_pinned {
        let has_a_rule = |name: &String| plan.artefacts.iter().chain(&plan.prerequisites).any(|a| a.target == *name);
        let modules = plan.imports.iter().map(|i| i.output.clone()).chain(plan.merged_import.clone());
        out.extend(modules.filter(|name| imports_kept || !has_a_rule(name)));
    }
    for imp in &plan.imports {
        // With the mirrors off the rule of a mirror stands only where its own recipe asks.
        let stands = match mirrors_pinned && !has_its_rule(&imp) {
            true => imp.mirror_tests_its_switch,
            false => imp.mirror_tests_imports,
        };
        if stands {
            out.remove(&mirror_file(plan, imp));
        }
        if imp.mirror_tests_imports || imp.mirror_tests_its_switch {
            out.remove(&mirror_name(&imp.id));
        }
    }
    out
}

/// Why a target is pinned: the switch that turned its rules off, and the group
/// name that turns them back on.
struct Pin {
    /// The variable that switches the group; empty where none does, and only
    /// `--keep` pins it.
    flag: String,
    group: String,
    /// Stated by the caller for THIS run, as against the group's default.
    explicit: bool,
}

impl std::fmt::Display for Pin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.flag.as_str() {
            "" => write!(f, "--keep {}", self.group),
            flag => write!(f, "{flag}=false"),
        }
    }
}

impl Pin {
    /// The pin of the plan's group `group`, by the switch the plan gives it.
    fn of(plan: &Plan, group: &str, explicit: bool) -> Pin {
        let flag = plan.refresh_groups.iter().find(|g| g.name == group).map(|g| g.flag.clone());
        Pin { flag: flag.unwrap_or_default(), group: group.to_string(), explicit }
    }

    /// What a run says to have the group rebuilt.
    fn undone_by(&self) -> String {
        match self.flag.as_str() {
            "" => format!("`--rebuild {}`", self.group),
            flag => format!("{flag}=true (or `--rebuild {}`)", self.group),
        }
    }

    /// The error of a run that needs `target`, which this pin keeps, where
    /// there is no such file to keep.
    fn absent(&self, target: &str) -> anyhow::Error {
        anyhow::anyhow!(
            "`{target}` is pinned by {self} but is not present. \
             Under {self} the rules that build it do not exist, so there is nothing to \
             build it from — re-run with {} to rebuild it",
            self.undone_by(),
        )
    }

    /// What the log says of a file the pin keeps. It names the switch only where
    /// the run gave it: a run that said nothing is told whose default it is.
    fn kept(&self) -> String {
        match self.explicit {
            true => format!("pinned ({self})"),
            false => format!("kept by default ({})", self.group),
        }
    }
}

/// The import product whose module `target` names, when the plan records that
/// product's own pipeline (`ImportPlan::steps`). Both are named from the ontology
/// directory, and only the module's own path is the module: uPheno's
/// `../patterns/imports/chebi_import.owl` is another file than its
/// `imports/chebi_import.owl`, and has a rule of its own.
pub fn import_module_for<'p>(plan: &'p Plan, target: &str) -> Option<&'p crate::plan::ImportPlan> {
    use crate::plan::plain_name;
    plan.imports.iter().find(|i| !i.steps.is_empty() && plain_name(&i.output) == plain_name(target))
}

/// A target that is built only while the import modules are being rebuilt — the
/// merged import and every per-product module, in the plan's own spelling.
///
/// A member is matched by its path, written from the ontology directory or from
/// the repository root. Two files of one name in two directories are two
/// targets: EFO's `qc/uberon_terms.txt` is made from the UBERON mirror and is in
/// the group, and `imports/uberon_terms.txt` is made from a committed term list
/// and is not.
fn is_import_target(repo: &Repo, target: &str) -> bool {
    let same = |a: &str| names_one_file(repo, a, target);
    repo.plan.merged_import.as_deref().is_some_and(same)
        || repo.plan.imports.iter().any(|i| same(&i.output))
        // …and whatever else the plan's `imports` group names. `is_mirror_target`
        // already reads its group; this one did not, so a repo whose import
        // products are NOT ODK import modules had nothing pinned by `IMP=false`.
        // UBERON's `imports/local-*.owl` are built from mirrors by an ordinary
        // pattern rule, and with the mirrors pinned but the products not, they were
        // rebuilt from a mirror that is not there — 477-byte stubs in place of
        // 58 MB of FBbt.
        || repo
            .plan
            .refresh_groups
            .iter()
            .filter(|g| g.name == "imports")
            .any(|g| g.targets.iter().any(|t| same(t)))
}

/// Whether the rule of the mirror of `imp` makes nothing in this run
/// ([`mirror_rule_makes_nothing`]) where there is no such file. The mirror is made then,
/// and is no file, so what needs it is made again and fails for want of it.
fn mirror_made_of_nothing(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    mirror_rule_makes_nothing(repo, imp) && !repo.there(&repo.dir.join(mirror_file(repo.plan, imp)))
}

/// Whether the mirror of `imp` has its rule in this run and the rule makes nothing: its
/// recipe tests the switch that is off itself ([`crate::plan::ImportPlan::mirror_tests_imports`],
/// [`crate::plan::ImportPlan::mirror_tests_its_switch`]), nothing fetches what the rule puts in
/// place ([`fetch_pin`]), the recipe only says something (`@echo "Not refreshing $@"`), or it
/// has run and there is no mirror.
fn mirror_rule_makes_nothing(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    match rule_pin(repo, imp) {
        Some(_) => recipe_tests_the_switch_that_is_off(repo, imp),
        None => fetch_pin(repo, imp).is_some() || Step::say_alone(&imp.mirror_steps) || made_no_mirror(repo, imp),
    }
}

/// Whether this run has a switch off that the recipe of the mirror of `imp` tests itself
/// ([`crate::plan::ImportPlan::mirror_tests_imports`],
/// [`crate::plan::ImportPlan::mirror_tests_its_switch`]): its rule stands, and does nothing.
fn recipe_tests_the_switch_that_is_off(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    match repo.mirrors_pinned && decided_by_mir(repo, &mirror_file(repo.plan, imp)) {
        true => imp.mirror_tests_its_switch,
        false => pinned_by_the_imports(repo, imp),
    }
}

/// Whether the recipe of the mirror of `imp` has run and there is no mirror. The build came to
/// it for what is made from the mirror, which is made again.
fn made_no_mirror(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    mirror_pin(repo, imp).is_none()
        && memo_has(repo, &mirror_claim(&imp.id))
        && !repo.there(&repo.dir.join(mirror_file(repo.plan, imp)))
}

/// Whether this run keeps the mirror of `imp` because it pins the imports
/// ([`crate::plan::ImportPlan::mirror_tests_imports`]).
fn pinned_by_the_imports(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    repo.imports_pinned && imp.mirror_tests_imports
}

/// What has this run keep the mirror of `imp` as it is, there or not and whatever is newer:
/// a pin of the mirror itself, or else of the target that fetches it.
fn mirror_pin(repo: &Repo, imp: &crate::plan::ImportPlan) -> Option<Pin> {
    rule_pin(repo, imp).or_else(|| fetch_pin(repo, imp))
}

/// The pin of the mirror of `imp` itself: the run turned the mirrors off
/// ([`decided_by_mir`]), or the imports ([`pinned_by_the_imports`]), or a switch the
/// mirror's own rule stands under.
fn rule_pin(repo: &Repo, imp: &crate::plan::ImportPlan) -> Option<Pin> {
    let mirror = mirror_file(repo.plan, imp);
    match (repo.mirrors_pinned && decided_by_mir(repo, &mirror), pinned_by_the_imports(repo, imp)) {
        (true, _) => Some(Pin::of(repo.plan, "mirrors", true)),
        (false, true) => Some(Pin::of(repo.plan, "imports", true)),
        (false, false) => kept_with_its_group(repo, &mirror),
    }
}

/// The pin of the name that fetches the mirror of `imp` (`mirror-chebi`), where that
/// stands under a switch and the mirror's own rule does not. The rule stays in play then,
/// and makes nothing. A name that the mirror is made from as from any other target is none:
/// the mirror fails for want of it.
fn fetch_pin(repo: &Repo, imp: &crate::plan::ImportPlan) -> Option<Pin> {
    let name = mirror_name(&imp.id);
    let is_a_part = rule_pin(repo, imp).is_none() && !imp.mirror_inputs.contains(&name);
    is_a_part.then(|| kept_with_its_group(repo, &name))?
}

/// Whether this run keeps the mirror of `imp` as it is ([`mirror_pin`]).
fn mirror_pinned(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    mirror_pin(repo, imp).is_some()
}

/// Whether a run that pins the imports pins `target`, an import module or another target
/// of the plan's `imports` group. It does where the switch decides if there is a rule for
/// it: for what the group lists, and for a module the plan states no rule for. A module
/// whose rule stands under either value of the switch is made by that rule under
/// `IMP=false`. `--keep imports` pins it all the same, as `--rebuild imports` reaches it
/// ([`is_import_target`]).
fn decided_by_imp(repo: &Repo, target: &str) -> bool {
    let mut groups = repo.plan.refresh_groups.iter().filter(|g| g.name == "imports");
    repo.imports_kept
        || repo.target(target).is_none()
        || groups.any(|g| g.targets.iter().any(|t| names_one_file(repo, t, target)))
}

/// Run a file operation with the build's view of where artefacts live.
///
/// Release artefacts are written to the output directory as they are built, so
/// a copy whose recipe path names the build directory (`rsync -R ecto.owl …`
/// from `src/ontology`) may find its source only at the published location. A
/// source that is absent at its recipe path but is a plan target published to
/// the output directory is read from there — and when that published file IS
/// the copy's destination, the copy is already complete and does nothing.
///
/// A source at its recipe path may also be published already, as the same
/// file under the destination's name ([`Repo::published_as`]). A copy onto
/// that name is then complete too, and a move onto it has only to take away the
/// name it moves from.
fn run_file_op(repo: &Repo, op: &recipe::FileOp) -> Result<()> {
    use recipe::FileOp;
    // Where a `cp` or `mv` to `dst` puts source `s`.
    let onto = |dst: &str, s: &str| {
        let d = repo.dir.join(dst);
        if d.is_dir() {
            d.join(Path::new(s).file_name().unwrap_or_default())
        } else {
            d
        }
    };
    op.finds_its_directory(&repo.dir)?;
    match op {
        FileOp::Copy { src, dst, recursive, relative, rsync } => {
            let mut remaining: Vec<String> = Vec::new();
            for s in src {
                let dest = if *relative { repo.dir.join(dst).join(s) } else { onto(dst, s) };
                let here = repo.dir.join(s);
                if here.exists() {
                    if !repo.published_as(s, &here, &dest) {
                        remaining.push(s.clone());
                    }
                    continue;
                }
                let Some(published) = repo.target_file(s).filter(|p| p.is_file()) else {
                    // Not published either: keep it for the plain run, whose error
                    // names the missing file.
                    remaining.push(s.clone());
                    continue;
                };
                if recipe::same_file(&published, &dest) {
                    continue;
                }
                if let Some(par) = dest.parent() {
                    std::fs::create_dir_all(par)?;
                }
                std::fs::copy(&published, &dest).with_context(|| {
                    format!("cp {} {}", published.display(), dest.display())
                })?;
            }
            if remaining.is_empty() {
                return Ok(());
            }
            FileOp::Copy {
                src: remaining,
                dst: dst.clone(),
                recursive: *recursive,
                relative: *relative,
                rsync: *rsync,
            }
            .run(&repo.dir)
        }
        FileOp::Move { src, dst } => {
            let mut remaining: Vec<String> = Vec::new();
            for s in src {
                let here = repo.dir.join(s);
                let dest = onto(dst, s);
                if repo.published_as(s, &here, &dest) {
                    std::fs::remove_file(&here)
                        .with_context(|| format!("mv {} {}", here.display(), dest.display()))?;
                } else {
                    remaining.push(s.clone());
                }
            }
            if remaining.is_empty() {
                return Ok(());
            }
            FileOp::Move { src: remaining, dst: dst.clone() }.run(&repo.dir)
        }
        op if op.is_for_a_shell() => {
            recipe::echo_in_shell(op, &repo.dir, repo.var("ROBOT"), &repo.environment()?)
        }
        _ => op.run(&repo.dir),
    }
}

/// Whether a missing prerequisite is an INTERMEDIATE the requesting target does
/// not need built.
///
/// An intermediate ([`Repo::is_intermediate`]) is not created just because it is
/// absent: the chain runs only when the target that needs it is out of date with
/// respect to the intermediate's own prerequisites. ECTO's component stamps are
/// the shape —
/// `components/<x>.owl: tmp/stamp-component-<x>.owl`, with the stamp made by
/// `touch` from nothing: a build whose components are present must create no
/// stamps, and building one first would put it newer than its component and run
/// the component recipe off the back of a file the build itself invented.
/// What makes a target again whatever its age overrides this like every other
/// up-to-date rule ([`made_again_anyway`]).
fn skip_missing_intermediate(repo: &Repo, target: &str, need: &str) -> bool {
    !repo.is_a_file_of_its_own(need) && is_past_intermediate(repo, target, need)
}

/// Whether `need` is an intermediate that is no reason to make `target`: it is no newer
/// than the target, and neither is anything it is made from.
fn is_past_intermediate(repo: &Repo, target: &str, need: &str) -> bool {
    if made_again_anyway(repo, target) || made_again_anyway(repo, need) {
        return false;
    }
    // A mirror carries no rule of the plan: its import says what it is made from.
    let made_from: Vec<&str> = match (repo.target(need), mirror_import_for(repo, need)) {
        (Some(rule), _) if repo.is_intermediate(rule) => rule.dating_needs().collect(),
        (None, Some(imp)) if mirror_goes(repo, imp) && !mirror_pinned(repo, imp) && !mirror_always_made(repo, imp) => {
            imp.mirror_inputs.iter().map(String::as_str).collect()
        }
        _ => return false,
    };
    let file_at = || repo.target_file(target).filter(|p| repo.is_file(p)).and_then(|p| repo.modified(&p));
    let Some(tm) = repo.claims.before_its_rules(target).unwrap_or_else(file_at) else { return false };
    // Is the target out of date against the intermediate's own prerequisites?
    // Walked transitively through further missing intermediates; anything
    // unresolvable builds the chain rather than silently skipping it. A file that
    // is there and is to be made again is newer than the target once it is, so the
    // walk goes on through what it is made from, each file `once`.
    fn out_of_date<'r>(
        repo: &Repo<'r>,
        tm: std::time::SystemTime,
        needs: &[&str],
        depth: usize,
        once: &mut std::collections::HashSet<&'r str>,
    ) -> bool {
        if depth == 0 {
            return true;
        }
        for &p in needs {
            if repo.is_always_made(p) {
                return true;
            }
            match repo.modified(&repo.dir.join(p)) {
                Some(m) => {
                    if m > tm {
                        return true;
                    }
                    let Some(pa) = repo.target(p).filter(|pa| pa.has_a_recipe() && once.insert(&pa.target)) else {
                        continue;
                    };
                    // One that is an intermediate is made again only where what it
                    // is made from is newer than the target.
                    let than = if repo.is_intermediate(pa) && !stands_behind(repo, p) { tm } else { m };
                    let has_a_rule = pinned_by(repo, p).is_none() && matches!(repo.missing_for(p), Ok(None));
                    if has_a_rule && out_of_date(repo, than, &pa.dating_needs().collect::<Vec<_>>(), depth, once) {
                        return true;
                    }
                }
                None => match repo.target(p) {
                    Some(pa) if repo.is_intermediate(pa) => {
                        if out_of_date(repo, tm, &pa.dating_needs().collect::<Vec<_>>(), depth - 1, once) {
                            return true;
                        }
                    }
                    Some(_) => return true,
                    None => {}
                },
            }
        }
        false
    }
    let newer = repo.modified(&repo.dir.join(need)).is_some_and(|m| m > tm);
    !newer && !out_of_date(repo, tm, &made_from, 8, &mut Default::default())
}

/// Whether `need` is on the way to others and no more: one a run makes for a target only once
/// it is known that the target is made again. It may be there, where a line of the build says
/// that it is on the way ([`Repo::look_at`]).
fn is_on_the_way(repo: &Repo, need: &str) -> bool {
    !repo.is_a_file_of_its_own(need)
        && repo.target(need).is_some_and(|rule| repo.is_intermediate(rule) && !repo.plan.phony.contains(&rule.target))
}

/// Whether `need`, which something on the way to a target is made from, is there as a file
/// like any other, made again where it is older than what it is made from. One that a line
/// of the build says is on the way to others is so while it is there too.
fn stands_behind(repo: &Repo, need: &str) -> bool {
    repo.is_named_by_patterns_alone(need) && repo.is_a_file_of_its_own(need)
}

/// Something a target needs, or that something on the way to it does.
#[derive(Clone, Copy)]
struct Looked<'r> {
    need: &'r String,
    /// What needs it.
    by: &'r str,
    /// The target is made again, so it is made whatever the ages of the files say.
    needed: bool,
}

/// What is brought up to date before `target` is looked at: each of `needs`, what
/// its rule needs, in order, and in the place of an intermediate the files that
/// intermediate is made from, through any further one of its kind, there or not. Those files
/// may be made by this run, and until they
/// are nothing says whether the target is out of date by them: `a.out` needs a
/// missing `a.mid`, made from `a.src`, which is made again when `raw.txt` is newer.
///
/// With them come the intermediates among what the rule itself needs, in order.
/// They are made once all the others are, and only where the target is. So the recipe of
/// one finds what the recipes of the others left, whichever the rule lists first.
///
/// Each is looked at when its turn comes, which is once what was handed out before it is made:
/// a recipe may leave a file that another is on the way through.
///
/// Nothing is looked at behind an intermediate that is there and newer than the target, nor
/// behind one the run has no rule for: one its
/// caller pinned, or one made from a mirror this run cannot make. A mirror carries no
/// rule of the plan, and stands for what it is made from: whoever brings it up to date
/// leaves it unmade where the target does not need it ([`ensure_mirror_for`]).
struct LookedAtBefore<'r> {
    target: &'r str,
    /// What is still to be looked at, the next one last, and whether the target needs it itself.
    waiting: Vec<(Looked<'r>, bool)>,
    /// What has been handed out to be made.
    first: Vec<&'r String>,
    /// The intermediates among what the target needs itself.
    unmade: Vec<&'r String>,
    /// Those the walk has gone behind.
    behind: std::collections::HashSet<&'r str>,
}

impl<'r> LookedAtBefore<'r> {
    fn of(target: &'r str, needs: &'r [String]) -> LookedAtBefore<'r> {
        let waiting = needs.iter().rev().map(|need| (Looked { need, by: target, needed: false }, true)).collect();
        LookedAtBefore { target, waiting, first: Vec::new(), unmade: Vec::new(), behind: Default::default() }
    }

    /// The next to be brought up to date.
    fn next(&mut self, repo: &Repo<'r>) -> Option<Looked<'r>> {
        while let Some((looked, own)) = self.waiting.pop() {
            let need = looked.need;
            if own {
                repo.look_at(need, false);
            }
            let is_past = is_on_the_way(repo, need)
                || match own {
                    true => skip_missing_intermediate(repo, self.target, need),
                    false => !stands_behind(repo, need) && is_past_intermediate(repo, self.target, need),
                };
            if !own {
                repo.look_at(need, true);
            }
            if !is_past {
                if own || !self.first.contains(&need) {
                    self.first.push(need);
                    return Some(looked);
                }
                continue;
            }
            if own {
                self.unmade.push(need);
            }
            let Some(made_from) = repo.target(need).map(|rule| &rule.needs) else {
                self.first.push(need);
                return Some(looked);
            };
            // One that is there and newer than the target says by itself that the target is made
            // again, and what it is made from is looked at when it is made itself.
            if repo.made_at(need).is_some_and(|made| repo.made_at(self.target).is_none_or(|than| made > than)) {
                continue;
            }
            let no_rule = pinned_by(repo, need).is_some_and(|pin| pin.explicit)
                || made_from.iter().any(|n| mirror_import_for(repo, n).is_some_and(|imp| mirror_pinned(repo, imp)))
                || mirror_nothing_makes(repo, made_from).is_some();
            if !no_rule && self.behind.insert(need) {
                let behind = made_from.iter().rev().map(|n| (Looked { need: n, by: need, needed: false }, false));
                self.waiting.extend(behind);
            }
        }
        None
    }

    /// Each that is still to be brought up to date, in order.
    fn each<'w>(&'w mut self, repo: &'w Repo<'r>) -> impl Iterator<Item = Looked<'r>> + use<'w, 'r> {
        std::iter::from_fn(move || self.next(repo))
    }
}

/// The up-to-date test: does `target` exist and is no prerequisite newer?
///
/// A prerequisite that is absent cannot make the target stale — it is not newer
/// than anything. Absence means the file genuinely does not exist, not that it is
/// still to be built: the prerequisites passed here are source files no rule
/// produces (the plan's DOSDP templates and tables), and files the caller has
/// already brought up to date.
fn is_newer_than_all(repo: &Repo, target: &Path, prereqs: &[PathBuf]) -> bool {
    let Some(t) = repo.modified(target) else { return false };
    !prereqs.iter().any(|p| repo.modified(p).is_some_and(|pm| pm > t))
}

/// The import whose mirror this path is, if any — `<MIRRORDIR>/<id>.owl` for one
/// of the plan's import products.
fn mirror_import_for<'p>(repo: &Repo<'p>, path: &str) -> Option<&'p crate::plan::ImportPlan> {
    let dir = mirror_dir_name(repo);
    // Compared as PATHS, with a leading `./` normalized away — `components()`
    // alone keeps that one. The recorded `$(MIRRORDIR)` is the configuration's
    // own spelling — EFO writes `./mirror` — while a rule's prerequisite says
    // `mirror/mondo.owl`, and only as paths do the two meet.
    use std::path::Component;
    let parts = |p: &str| {
        std::path::Path::new(p)
            .components()
            .filter(|c| !matches!(c, Component::CurDir))
            .map(|c| c.as_os_str().to_os_string())
            .collect::<Vec<_>>()
    };
    let want = parts(path);
    repo.plan
        .imports
        .iter()
        .find(|i| parts(&format!("{dir}/{}.owl", i.id)) == want)
        .filter(|i| !has_no_mirror_rule(repo, i))
}

/// Whether nothing in this run makes the mirror of `imp`, which is then a file like any
/// other, there or not: the plan has no rule for it
/// ([`crate::plan::ImportPlan::has_no_mirror_rule`]), or has pattern rules alone and what
/// they make it from cannot be had ([`crate::plan::ImportPlan::mirror_by_pattern`]). That is
/// asked when the mirror's turn comes: a recipe before it may have written the file.
fn has_no_mirror_rule(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    let is_a_mirror = |input: &str| repo.plan.imports.iter().any(|i| names_one_file(repo, &mirror_file(repo.plan, i), input));
    let mut named = imp.mirror_inputs.iter().chain(&imp.mirror_order_only);
    imp.has_no_mirror_rule() || (imp.mirror_by_pattern && named.any(|input| !is_a_mirror(input) && !can_be_had(repo, input)))
}

/// Whether `target` is the one module every import is in, the plan states a rule for it,
/// and no mirror behind it is one the plan has only an address for. It is an ordinary
/// file target then: what it is made from is brought up to date, and it is made again
/// where any of that is newer.
fn merged_import_follows_its_rule(repo: &Repo, target: &str) -> bool {
    repo.plan.merged_import.as_deref().is_some_and(|merged| names_one_file(repo, merged, target))
        && repo.target(target).is_some()
        && repo.plan.imports.iter().all(|imp| imp.states_a_mirror_rule() || has_no_mirror_rule(repo, imp))
}

/// Whether `a` is made from a mirror the build makes by a rule of its own: the
/// mirror of an import, whose rule's steps the plan records with it (EFO's
/// `mirror/mondo.owl: mondo_mirror_version.txt`), or a target of the plan.
fn made_from_a_mirror_with_a_rule(repo: &Repo, a: &ArtefactPlan) -> bool {
    a.needs.iter().any(|n| {
        mirror_import_for(repo, n).is_some_and(|imp| imp.states_a_mirror_rule())
            || (is_mirror_target(repo, n) && repo.target(n).is_some())
    })
}

/// Split `"PROP VALUE"` annotation specs (as `rewrite-def` accepts them) on the
/// first space into `(property, value)` pairs.
fn split_pairs(specs: &[String]) -> Vec<(String, String)> {
    specs
        .iter()
        .filter_map(|s| s.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())))
        .collect()
}

#[derive(Clone, Copy)]
pub enum ImportsMode {
    Cached,
    Fresh,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PatternsMode {
    /// Regenerate `patterns/definitions.owl` from the DOSDP patterns (`PAT=true`,
    /// the default).
    Regenerate,
    /// Reuse the committed `patterns/definitions.owl` (`PAT=false`).
    Cached,
}

#[derive(Clone)]
pub struct ExecOpts {
    pub imports_mode: ImportsMode,
    pub patterns_mode: PatternsMode,
    /// `MIR`: whether to re-download each import's mirror before rebuilding the
    /// module. Independent of [`ImportsMode`] — mirror downloads and module rules
    /// are separate switches, and a repo has plenty of both (MONDO: 27 mirror
    /// rules, 32 module rules) — so `IMP=true MIR=false` means "rebuild the
    /// modules from the mirrors already on disk". Folding the two into one mode
    /// would make that combination impossible to ask for.
    pub refresh_mirrors: bool,
    /// The run PINNED the imports group explicitly (`IMP=false`, `--keep
    /// imports`). An entry point whose whole meaning is "rebuild the imports"
    /// — `all_imports`, `refresh-imports` — may upgrade a SILENT caller to a
    /// rebuild, but it must not overrule this one: GNU make resolves `make
    /// IMP=false all_imports` as nothing to do, because under `IMP=false` the
    /// module rules are not defined. Forcing the rebuild regardless re-mirrored
    /// every upstream and overwrote the committed merged import.
    pub imports_pinned: bool,
    /// The run keeps the imports by the name of their group (`--keep imports`): every
    /// module, one whose rule the switch does not decide among them. `IMP=false` keeps
    /// what stands under the switch and no other ([`decided_by_imp`]).
    pub imports_kept: bool,
    /// The switch of the imports (`IMP`) is off in this run, by whatever says so:
    /// a pin, `--imports cached`, or the value the plan is written under. A group
    /// kept by default leaves the switch on.
    pub imports_off: bool,
    /// The run pinned the MIRRORS group explicitly (`MIR=false`, `--keep
    /// mirrors`), as against the plan's `default: keep`. The two pins hold
    /// different promises for a file that is ABSENT: an explicit pin was stated
    /// about this run and an absent file under it is an error, while a group
    /// default pins the content of files that exist — a target nothing ever
    /// committed (EFO gitignores `imports/mondo_import.owl` and its mirror) has
    /// no content to pin, and every fresh clone must build it once.
    pub mirrors_pinned: bool,
    /// The run keeps the mirrors by the name of their group (`--keep mirrors`): every one,
    /// one whose rule the switch does not decide among them. `MIR=false` keeps what stands
    /// under the switch and no other ([`decided_by_mir`]).
    pub mirrors_kept: bool,
    /// The plan's OTHER refresh groups that this run keeps, by name — everything
    /// beyond `mirrors`/`imports`/`patterns`, whose own fields above carry them.
    /// A kept group's targets are not in play: their rules exist only under the
    /// switch the run turned off, so the files on disk are final.
    pub kept_groups: Vec<String>,
    pub output_dir: PathBuf,
    /// This invocation's `VAR=value` assignments (see [`Repo::run_env`]).
    pub run_env: Vec<(String, String)>,
    /// `-B`/`--always-make`.
    pub always_make: bool,
    /// `-n`: print the recipes the run would carry out, and carry out none.
    pub dry_run: bool,
    /// `-k`/`--keep-going`: when an artefact fails, carry on with the ones that do
    /// not depend on it and fail at the end. A release is not all-or-nothing —
    /// uPheno's `upheno-old-model.owl` is built from
    /// `purl.obolibrary.org/obo/upheno/metazoa.owl`, whose `releases/latest`
    /// asset is gone, so without this one dead URL costs the other 24 products.
    pub keep_going: bool,
    /// `-i`/`--ignore-errors`: go on past what fails in a recipe, and take its target
    /// for made.
    pub ignore_errors: bool,
    /// `-W`/`--assume-new`: files to treat as just modified. A target depending
    /// on one runs its recipe; the file itself is neither rebuilt nor touched.
    pub assume_new: Vec<String>,
    /// `-j`/`--jobs`: how many targets to build at once.
    pub jobs: usize,
    /// What the run was asked for by name, artefacts and other targets, on its
    /// command line: a pattern target may count on such a name
    /// ([`crate::plan::stems::PatternMade::of`]).
    pub asked_for: Vec<String>,
    /// `--rebuild GROUP`: the refresh groups whose recipes run even where their
    /// outputs are present, by name. Not implied by a group's switch, which only
    /// makes the group's rules exist.
    pub rebuild: Vec<String>,
    /// The artefacts this run was asked for, in the order asked. They are built
    /// in that order, each after what it needs; what the plan holds beyond them
    /// follows by name.
    pub goals: Vec<String>,
}

thread_local! {
    /// Where a step's console output goes while a target redirects it: the file
    /// the recipe's `> $@` names. Unset, it goes to standard output.
    static CONSOLE_FILE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    /// The target whose recipe this thread runs, with what its rule says it needs
    /// ([`as_the_recipe_of`]).
    static RECIPE_OF: std::cell::RefCell<Option<(String, Vec<String>)>> = const { std::cell::RefCell::new(None) };
}

/// Run `steps` as the recipe of `a`. What a rule says its target needs is made
/// before the recipe runs, and nothing else is: a step that reads a file which
/// is not there and which the rule does not name fails, though another rule makes
/// it ([`undeclared`]).
///
/// `None` runs them for an engine of the build's own, an import module's or the
/// pattern products', which no rule lists the files of: what its steps read is
/// made when they ask for it.
fn as_the_recipe_of<T>(a: Option<&ArtefactPlan>, steps: impl FnOnce() -> T) -> T {
    struct Before(Option<(String, Vec<String>)>);
    impl Drop for Before {
        fn drop(&mut self) {
            RECIPE_OF.with(|r| *r.borrow_mut() = self.0.take());
        }
    }
    let of = a.map(|a| (a.target.clone(), a.needs.clone()));
    let _before = Before(RECIPE_OF.with(|r| std::mem::replace(&mut *r.borrow_mut(), of)));
    steps()
}

/// Why the file `name`, which is not there, is not made for the step that reads it:
/// the recipe running is that of a target that does not say it needs it. `None`
/// where it does, and where the step is an engine's.
fn undeclared(repo: &Repo, name: &str) -> Option<String> {
    RECIPE_OF.with(|r| {
        let r = r.borrow();
        let (target, needs) = r.as_ref()?;
        let declared = needs.iter().any(|need| need == name || names_one_file(repo, need, name));
        (!declared && target != name)
            .then(|| format!("`{target}` does not say it needs it, so nothing makes it first"))
    })
}

/// Print one line of a step's console output — to the file the target
/// redirects to, or to standard output.
pub fn console_line(line: &str) {
    use std::io::Write;
    CONSOLE_FILE.with(|c| match &*c.borrow() {
        Some(path) => {
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
                let _ = writeln!(f, "{line}");
            }
        }
        None => println!("{line}"),
    });
}

/// The file a target redirects its console output to, for the process of an
/// ontology command to print to.
fn console_file() -> Option<PathBuf> {
    CONSOLE_FILE.with(|c| c.borrow().clone()).map(|path| std::path::absolute(&path).unwrap_or(path))
}

/// Redirects console output to `path` for as long as it lives.
struct ConsoleRedirect;

impl Drop for ConsoleRedirect {
    fn drop(&mut self) {
        CONSOLE_FILE.with(|c| *c.borrow_mut() = None);
    }
}

fn redirect_console(path: PathBuf) -> ConsoleRedirect {
    CONSOLE_FILE.with(|c| *c.borrow_mut() = Some(path));
    ConsoleRedirect
}

/// Build the plan. The ingested repo supplies its directories and nothing else —
/// from here down, [`Repo`] is the whole world.
pub fn execute(repo: &OdkRepo, plan: &Plan, opts: &ExecOpts) -> Result<()> {
    // The run's options have to reach the executor: without them `-B` would be
    // inert and `MIR=false` unable to pin the mirrors — a `MIR=false` build would
    // then re-download every mirror and overwrite the pinned copies with the
    // result.
    let repo = started(repo, plan, opts)?;
    execute_plan(&repo, plan, opts)
}

// Every entry point below takes the run's `ExecOpts` for the same reason
// `execute` does: `-B` and `MIR=false` are this run's inputs, and an entry point
// that builds its `Repo` with `of` silently discards them — `om make -B <target>`
// would go through `run_target_recipe` and report the target up to date.

/// Bring every individual import module up to date by its recorded pipeline
/// ([`build_named_module`]).
pub fn build_all_imports(repo: &OdkRepo, plan: &Plan, opts: &ExecOpts) -> Result<()> {
    // Naming `all_imports` is asking for the modules, so a group the plan keeps
    // by default is looked at — unless the same command line pinned it, which
    // outranks the request.
    let mut r = started(repo, plan, opts)?;
    r.refresh_imports = !opts.imports_pinned;
    build_all_imports_planned(&r, plan)
}

/// Bring the import module `name`, which the run asked for by name, through
/// `all_imports` or as part of a release, up to date.
///
/// It is made as any file target is: where it is absent, or older than what it is
/// made from ([`ensure_import_module`]). A run that asks for the group to be
/// rebuilt makes it again whatever its age, and one that pins the imports makes
/// nothing.
fn build_named_module(
    repo: &Repo,
    imp: &crate::plan::ImportPlan,
    name: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Result<()> {
    if repo.imports_pinned || !repo.rebuilds("imports") {
        if !ensure_import_module(repo, imp, name, seen)? && !memo_has(repo, name) {
            let taken = assumed_new(repo, name) && !made_again_anyway(repo, name);
            status!("make: `{name}` is {}", if taken { "taken as new" } else { "up to date" });
        }
        return Ok(());
    }
    if failed_has(repo, name) {
        return Err(Claimed::failed(name));
    }
    if !seen.insert(name.to_string()) || memo_has(repo, name) {
        return Ok(());
    }
    let catalog = load_catalog_planned(repo);
    let work = repo.work_dir(&repo.output_dir)?;
    let made = build_one_import(repo, repo.plan, imp, &catalog, &work);
    noting_a_failure(repo, name, made).with_context(|| format!("rebuilding import module `{}`", imp.id))?;
    repo.built.lock().unwrap().insert(name.to_string());
    Ok(())
}

/// Refresh ONE mirror, named either as its file (`mirror/<id>.owl`) or as the
/// phony that fetches it (`mirror-<id>`).
///
/// The mirrors carry no plan RULE — the executor builds each from its import's
/// own `source` and `mirror_steps` — so without this the only way to ask for one
/// is to ask for everything that reads it. The phony runs the mirror's steps, which
/// leave a copy for the file to be made from, and does not put that in place.
pub fn refresh_one_mirror(repo: &OdkRepo, plan: &Plan, target: &str, id: &str, opts: &ExecOpts) -> Result<()> {
    let r = started(repo, plan, opts)?;
    let Some(imp) = plan.imports.iter().find(|i| i.id == id) else {
        bail!("no import `{id}` in the plan");
    };
    let fetched_by_name = target == mirror_name(id);
    // The name is phony still, with no rule under the switch that keeps its group, so there
    // is nothing to do.
    if let Some(pin) = fetch_pin(&r, imp).filter(|_| fetched_by_name) {
        status!("make: nothing to be done for `{target}` ({pin})");
        return Ok(());
    }
    if !fetched_by_name || imp.mirror_steps.is_empty() || mirror_pinned(&r, imp) {
        return ensure_mirror(&r, imp, r.refresh_mirrors).map(|_| ());
    }
    if failed_has(&r, &mirror_claim(id)) {
        return Err(Claimed::failed(&mirror_file(plan, imp)));
    }
    if memo_has(&r, &mirror_claim(id)) {
        return Ok(());
    }
    let mut held = match claim(&r, target) {
        Claimed::Held(held) => held,
        Claimed::Built => return Ok(()),
        Claimed::Failed => return Err(Claimed::failed(target)),
        Claimed::Circular(c) => {
            status!("make: {}", c.dropped());
            return Ok(());
        }
    };
    held.succeed();
    let dest = mirror_dir(&r).join(format!("{id}.owl"));
    let made = update_mirror_inputs(&r, imp).and_then(|()| match r.builds() {
        true => {
            let ran = as_the_recipe_of(None, || run_mirror_pipeline(&r, imp, &dest)).map(|_| ());
            passed_over(&r, target, ran)
        }
        false => dry_run::say_mirror_steps(&r, imp, &dest).map(|_| ()),
    });
    held.settle(made)
}

/// Bring one import module up to date by its product's recorded pipeline — `om
/// make imports/<id>_import.owl` ([`build_named_module`]). The plan may also carry
/// the replayed rule for the same file; the product's steps are the plan's
/// statement of how the module is built, so they are what runs (see
/// `replay_import_rules`).
pub fn build_import_module(repo: &OdkRepo, plan: &Plan, id: &str, opts: &ExecOpts) -> Result<()> {
    let mut r = started(repo, plan, opts)?;
    let Some(imp) = plan.imports.iter().find(|i| i.id == id) else {
        bail!("no import `{id}` in the plan");
    };
    if imp.is_mirror_only() {
        bail!("`{id}` is a mirror and is made into no module: `om make mirror/{id}.owl` builds it");
    }
    if let Some(pin) = pinned_by(&r, &imp.output).filter(|pin| pin.explicit) {
        if !r.there(&r.dir.join(&imp.output)) {
            return Err(pin.absent(&imp.output));
        }
        status!("make: `{}` {}", imp.output, pin.kept());
        return Ok(());
    }
    // A run that turns the imports off makes a module whose rule stands all the same, and has no
    // rule for what the switch takes that of.
    r.refresh_imports |= !r.imports_pinned;
    build_named_module(&r, imp, &imp.output, &mut Default::default())
}

/// Run a target the plan defines. A target the plan does not define is an error:
/// there is nothing else to fall back to.
pub fn run_target_recipe(
    repo: &OdkRepo,
    plan: &Plan,
    target: &str,
    opts: &ExecOpts,
) -> Result<()> {
    let repo = started(repo, plan, opts)?;
    run_target_recipe_planned(&repo, target)
}

/// The `emulate_robot_version` boundary at which both version-dependent byte behaviours
/// flip: axiom annotations start nesting in OBO Graphs JSON, and a SPARQL update
/// starts inheriting the document's prefixes.
const ROBOT_1_9_9: (u32, u32, u32) = (1, 9, 9);

/// The release from which a Markdown or HTML diff lists the changes of a frame by the
/// axioms as they are written, and not by their types alone.
const ROBOT_1_9_8: (u32, u32, u32) = (1, 9, 8);

/// Apply the byte-level output conventions a repo's existing releases were made
/// under, from the one plan field that records which side of the boundary it is
/// on.
///
/// All three flip at the same boundary, so all three read the same recorded fact.
/// Deciding them separately would give a repo the older JSON nesting together with
/// the newer prefix handling — a combination no release carries, and one that puts
/// an `xmlns:doap`/`xmlns:protege` into `subsets/mondo-clingen.owl` that MONDO's own
/// releases do not have.
///
/// The third is the OBO extended prefix map. It is a data asset rather than a
/// behaviour, but it belongs here for the same reason: which map is in hand decides
/// how every CURIE in every SSSOM artefact resolves, and the two differ by 388
/// prefixes. A version emulated with the other version's map is not approximately
/// right, it is a different answer.
///
/// The built-in prefix map, `obo_context.jsonld`, is a data asset of the same
/// kind with boundaries of its own, at 1.9.9 and at 1.9.11: it decides the CURIE
/// every report, export and term expansion writes or reads, so it is selected from
/// the same recorded version.
///
/// Two conventions ask only whether a version is stated at all, a tool version
/// or a release, because every version answers alike. A build that emulates one
/// neither writes nor reads OBO `[Instance]` frames, and its OBO Graphs JSON
/// leaves out an individual's existential; a build that states none does both.
///
/// Every owlmake process the build starts runs under the same emulation
/// ([`emulation_args`]), so a step writes the same bytes whether it runs in this
/// process or in one of its own.
///
/// What the plan says of every ontology command, that it reads strictly and that
/// it writes XML with its namespaces as entities, holds from here too, whichever
/// target is built.
pub fn set_robot_behaviours(plan: &Plan) {
    crate::io::set_run_options(crate::io::RunOptions {
        strict: plan.strict,
        xml_entities: plan.xml_entities,
    });
    set_emulation(Some(Emulation {
        robot: plan.emulate_robot_version,
        odk: plan.emulate_odk_version,
    }));
}

/// The releases a run writes as: a plan's `emulate_robot_version` and
/// `emulate_odk_version`, each where the plan states it. A plan that states
/// neither is written under owlmake's own conventions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Emulation {
    pub robot: Option<(u32, u32, u32)>,
    pub odk: Option<(u32, u32, u32)>,
}

impl Emulation {
    /// Whether the plan states a version to write as.
    fn is_stated(&self) -> bool {
        self.robot.is_some() || self.odk.is_some()
    }
}

/// The emulation this process runs under: `None` while no plan governs the run.
/// [`set_emulation`] is its only writer, and sets it together with the switches
/// it decides.
static EMULATION: std::sync::Mutex<Option<Emulation>> = std::sync::Mutex::new(None);

/// Put this process under `emulation`, setting every byte behaviour it decides
/// (see [`set_robot_behaviours`]). `None`, a run no plan governs, and a plan that
/// states no version both have owlmake's own conventions, so a step writes what
/// its command writes when it is run by hand.
pub fn set_emulation(emulation: Option<Emulation>) {
    let robot = emulation.and_then(|e| e.robot);
    let post_1_9_9 = robot.map(|v| v >= ROBOT_1_9_9);
    let own_conventions = !emulation.is_some_and(|e| e.is_stated());
    crate::io::obograph::set_nest_axiom_anns(post_1_9_9.unwrap_or(true));
    crate::cmd::query::set_update_keeps_prefixes(post_1_9_9.unwrap_or(true));
    crate::cmd::diff::set_early(robot.is_some_and(|v| v < ROBOT_1_9_8));
    crate::sssom::release::Release::stated(emulation.and_then(|e| e.odk), robot).set();
    crate::report::set_obo_context(robot);
    crate::io::obo::set_instance_frames(own_conventions);
    crate::io::obograph::set_individual_restrictions(own_conventions);
    *EMULATION.lock().unwrap_or_else(|e| e.into_inner()) = emulation;
}

/// The emulation this process runs under — see [`set_emulation`].
pub fn emulation() -> Option<Emulation> {
    *EMULATION.lock().unwrap_or_else(|e| e.into_inner())
}

/// The arguments naming this process's emulation: `__emulate-robot-version=`,
/// with nothing after it where the plan states no version, and, when it emulates
/// an ODK release, `__emulate-odk-version=`. Every owlmake
/// process a build starts is given them ahead of its command, and takes them
/// ([`take_emulation_args`]) before anything else. Empty while no plan governs
/// the run.
pub fn emulation_args() -> Vec<String> {
    let Some(e) = emulation() else { return Vec::new() };
    let version = |(a, b, c): (u32, u32, u32)| format!("{a}.{b}.{c}");
    let mut args = vec![format!("{EMULATE_ROBOT_ARG}{}", e.robot.map(version).unwrap_or_default())];
    if let Some(odk) = e.odk {
        args.push(format!("{EMULATE_ODK_ARG}{}", version(odk)));
    }
    args
}

const EMULATE_ROBOT_ARG: &str = "__emulate-robot-version=";
const EMULATE_ODK_ARG: &str = "__emulate-odk-version=";

/// Take the [`emulation_args`] that lead `argv` off it, and put this process
/// under the emulation they name. An argv without them is left as it is.
pub fn take_emulation_args(argv: &mut Vec<String>) -> Result<()> {
    let version = |s: &str| -> Result<(u32, u32, u32)> {
        let parts: Result<Vec<u32>, _> = s.split('.').map(str::parse).collect();
        match parts.as_deref() {
            Ok(&[a, b, c]) => Ok((a, b, c)),
            _ => bail!("`{s}` is not a version"),
        }
    };
    let (mut robot, mut odk, mut taken) = (None, None, 0);
    for arg in argv.iter() {
        if let Some(v) = arg.strip_prefix(EMULATE_ROBOT_ARG) {
            robot = Some(if v.is_empty() { None } else { Some(version(v)?) });
        } else if let Some(v) = arg.strip_prefix(EMULATE_ODK_ARG) {
            odk = Some(version(v)?);
        } else {
            break;
        }
        taken += 1;
    }
    if taken == 0 {
        return Ok(());
    }
    let Some(robot) = robot else {
        bail!("`{EMULATE_ODK_ARG}` names an ODK release without `{EMULATE_ROBOT_ARG}`")
    };
    argv.drain(..taken);
    set_emulation(Some(Emulation { robot, odk }));
    Ok(())
}

fn execute_plan(repo: &Repo, plan: &Plan, opts: &ExecOpts) -> Result<()> {
    // The byte-affecting global switches are set ONCE, here, from the plan.
    // The plan is their only writer on the build path: reachable from the
    // environment or from whichever subcommand ran last, they would let the same
    // plan produce different bytes depending on ambient state.
    set_robot_behaviours(plan);

    if repo.builds() {
        std::fs::create_dir_all(&opts.output_dir)?;
    }
    let work = repo.work_dir(&opts.output_dir)?;
    let catalog = load_catalog_planned(repo);

    // Build artefacts source-fed first, then those fed by another artefact (e.g.
    // `<id>.owl` ⟵ `<id>-full.owl`), so inputs exist when needed.
    // A target of a kept group is not made, so its prerequisites order nothing.
    let stands = |t: &str| pinned_by(repo, t).is_some_and(|pin| pin.explicit || repo.is_file(&repo.dir.join(t)));
    let makers = artefact_makers(plan, &stands);
    let order = artefact_order(plan, &makers, &opts.goals);
    let buildable: Vec<usize> = order
        .iter()
        .copied()
        .filter(|&i| {
            let a = &plan.artefacts[i];
            !a.missing_rule && a.gaps.is_empty()
        })
        .collect();

    // A release that is to stop for want of a file says so before it starts. It
    // starts all the same: a recipe may write the file before it is needed.
    for a in crate::plan::release_path(&plan.artefacts, &plan.prerequisites) {
        if let Some(need) = unmade(repo, a).filter(|_| !a.missing_rule && !stands(&a.target)) {
            status!(
                "make: `{}` needs `{need}`, which is not there and which no rule makes: \
                 it is not made unless a recipe before it writes that file",
                a.target
            );
        }
    }

    // --- Patterns (DOSDP → definitions.owl) --------------------------------
    // With patterns generated (`PAT=true`, the default) the definitions are brought up
    // to date with the templates and the tables, so a bare build has a curator's edits
    // to them. `--patterns cached` (`PAT=false`) takes the committed file. They come
    // before the imports, whose seed is made from the merged edit file they are part of.
    // A release artefact that nothing on its way needs them for, a mapping set asked for
    // by name, is made without them.
    patterns::ensure_definitions(repo, plan).with_context(|| "building the pattern definitions")?;

    // The modules something this release builds is made from by name
    // ([`named_by`]), in the order the plan lists them, each made where a target that
    // needs it is ([`Release::module`]). A module only the edit file declares is no
    // target's to make: it is read as it stands, and a step that opens the edit file
    // fails where it is not there. So is a merged import ([`Release::merged_import`]).
    // Modules made of the products' options alone are made together, ahead of every target.
    let named = named_by(repo, buildable.iter().map(|&i| &plan.artefacts[i]));
    let names = |module: &str| named.iter().any(|need| names_one_file(repo, need, module));
    let stated = plan.imports.iter().any(|i| !i.steps.is_empty());
    let merged = plan.merged_import.as_deref().filter(|merged| names(merged));
    let modules = match opts.imports_mode {
        _ if plan.merged_import.is_some() => Vec::new(),
        ImportsMode::Fresh if !stated => {
            // Their seed is made from the merged edit file, which the pattern definitions
            // are part of. Everything else has them made where it needs them
            // ([`patterns::ensure_product`]).
            patterns::ensure_definitions_read_unnamed(repo).with_context(|| "building the pattern definitions")?;
            prepare_imports(repo, plan, opts)?;
            Vec::new()
        }
        _ => plan.imports.iter().filter(|i| !i.is_mirror_only() && names(&i.output)).collect(),
    };

    // Artefacts first, so a same-named prerequisite entry overwrites it, keeping the
    // precedence `Repo::target` uses (prerequisites, then artefacts).
    let by_target = plan
        .artefacts
        .iter()
        .chain(plan.prerequisites.iter())
        .filter(|a| !a.missing_rule)
        .map(|p| (p.target.as_str(), p))
        .collect();
    let release = Release {
        repo,
        opts,
        catalog,
        work,
        by_target,
        written_by: written_by_artefacts(plan),
        stages: buildable.len() + modules.len(),
        modules,
        merged,
        made_of_all: Default::default(),
        buildable: &buildable,
        come_to: Default::default(),
        cut: Default::default(),
        opened: Default::default(),
        failed: Default::default(),
    };
    // One at a time, the goals are made in the order given, each making what it needs
    // as it comes to it, and then what no goal reaches. Several at once start where what
    // they need is built.
    let one_by_one = repo.jobs == 1;
    let outcomes = if one_by_one {
        let queue = goals_first(plan, &opts.goals, &buildable);
        let mut graph = artefact_graph(plan, &makers, &queue);
        graph.deps.iter_mut().for_each(Vec::clear);
        schedule::run(&graph, 1, opts.keep_going, &repo.ended, |at| release.artefact(queue[at]))
    } else {
        let (stages, graph) = release.side_by_side(artefact_graph(plan, &makers, &buildable), &stands);
        crate::progress::set_parallel(true);
        let outcomes = schedule::run(&graph, repo.jobs, opts.keep_going, &repo.ended, |at| release.make_stage(stages[at]));
        crate::progress::set_parallel(false);
        outcomes
    };
    let first_error = outcomes.into_iter().find_map(|outcome| match outcome {
        schedule::Outcome::Failed(e) => Some(e),
        schedule::Outcome::Done | schedule::Outcome::Unstarted => None,
    });
    if let (Some(e), false) = (first_error, opts.keep_going) {
        return Err(e);
    }
    release.say_what_came_of_the_modules();
    let failed = release.failed.into_inner().unwrap();
    if !failed.is_empty() {
        bail!("{} target(s) failed: {}", failed.len(), failed.join(", "));
    }

    // Note any artefacts the plan couldn't cover (already reported as gaps).
    for &i in &order {
        let a = &plan.artefacts[i];
        if a.missing_rule || !a.gaps.is_empty() {
            status!("make: skipping {} (not fully covered)", a.target);
        }
    }
    Ok(())
}

/// One of the things several builders make side by side for a release.
#[derive(Clone, Copy)]
enum ReleaseStage<'r> {
    /// The artefact at this place in the plan.
    Artefact(usize),
    Module(&'r crate::plan::ImportPlan),
    /// The one module every import is in.
    Merged(&'r str),
    /// What the artefact `by` needs, which is neither.
    Need { need: &'r str, by: &'r str },
}

impl<'r> ReleaseStage<'r> {
    fn name(self, plan: &'r Plan) -> &'r str {
        match self {
            ReleaseStage::Artefact(i) => &plan.artefacts[i].target,
            ReleaseStage::Module(imp) => &imp.output,
            ReleaseStage::Merged(name) | ReleaseStage::Need { need: name, .. } => name,
        }
    }
}

/// What of a release is made from its modules, by what each target the run makes needs.
struct Ways<'r> {
    repo: &'r Repo<'r>,
    modules: Vec<ReleaseStage<'r>>,
    /// What each target the run makes needs, but for those whose file it takes as it is.
    needs: std::collections::HashMap<&'r str, &'r [String]>,
    /// The targets that a module is on the way to.
    come_to_a_module: std::collections::HashSet<&'r str>,
    /// Those that an ontology command opens the edit file for, or for one on the way to them,
    /// and which so read the modules that file imports.
    open_the_edit_file: std::collections::HashSet<&'r str>,
}

impl<'r> Ways<'r> {
    fn of(release: &Release<'r>, stands: &dyn Fn(&str) -> bool) -> Ways<'r> {
        let repo = release.repo;
        let modules = release.modules.iter().map(|imp| ReleaseStage::Module(imp));
        let modules = modules.chain(release.merged.map(ReleaseStage::Merged)).collect();
        let targets = || release.by_target.iter().filter(|(name, _)| !stands(name));
        let mut ways = Ways {
            repo,
            modules,
            needs: targets().map(|(name, target)| (*name, target.needs.as_slice())).collect(),
            come_to_a_module: Default::default(),
            open_the_edit_file: Default::default(),
        };
        let mut needed_by: std::collections::HashMap<&str, Vec<&str>> = Default::default();
        for (name, needs) in &ways.needs {
            needs.iter().for_each(|need| needed_by.entry(need).or_default().push(name));
        }
        // `from`, and each target one of them is on the way to. The way goes past none that
        // `ends` it.
        let on_from = |from: Vec<&'r str>, ends: &dyn Fn(&str) -> bool| {
            let mut found: std::collections::HashSet<&str> = from.iter().copied().collect();
            let mut todo = from;
            while let Some(name) = todo.pop() {
                if !ends(name) {
                    let next = needed_by.get(name).into_iter().flatten().filter(|name| found.insert(name));
                    todo.extend(next);
                }
            }
            found
        };
        let is_module = |name: &str| ways.module(name).is_some();
        let edit = repo.plan.edit_file.as_deref();
        let opens = |target: &ArtefactPlan| {
            let is_it = |need: &String| edit.is_some_and(|edit| names_one_file(repo, need, edit));
            let of_a_module = repo.plan.imports.iter().filter(|imp| imp.output == target.target).flat_map(|imp| &imp.steps);
            target.needs.iter().any(is_it) && target.steps.iter().chain(of_a_module).any(Step::runs_an_ontology_command)
        };
        let named = needed_by.keys().copied().filter(|need| is_module(need)).collect();
        let come_to_a_module = on_from(named, &|_| false);
        let open = targets().filter(|(_, target)| opens(target)).map(|(name, _)| *name).collect();
        let open_the_edit_file = on_from(open, &is_module);
        (ways.come_to_a_module, ways.open_the_edit_file) = (come_to_a_module, open_the_edit_file);
        ways
    }

    /// The module `need` names.
    fn module(&self, need: &str) -> Option<usize> {
        self.modules.iter().position(|module| names_one_file(self.repo, need, module.name(self.repo.plan)))
    }

    /// Whether `name` is a module, or one is on the way to it.
    fn comes_to_a_module(&self, name: &str) -> bool {
        self.come_to_a_module.contains(name)
    }

    /// The modules a build comes to on the way to `name`, itself among them where it is one, each
    /// behind those it is made from.
    fn modules_ahead_of(&self, name: &'r str) -> Vec<usize> {
        let mut found = Vec::new();
        let mut seen: std::collections::HashSet<&str> = Default::default();
        // What is still to be looked at, the next one last, and whether what it needs has been.
        let mut todo = vec![(name, false)];
        while let Some((name, its_own_stand)) = todo.pop().filter(|_| found.len() < self.modules.len()) {
            if its_own_stand {
                found.extend(self.module(name).filter(|module| !found.contains(module)));
            } else if self.comes_to_a_module(name) && seen.insert(name) {
                todo.push((name, true));
                let needs = self.needs.get(name).copied().unwrap_or_default();
                todo.extend(needs.iter().rev().map(|need| (need.as_str(), false)));
            }
        }
        found
    }

    /// Whether what makes `stage` opens the edit file. A module no rule of the plan makes is
    /// made over the terms of that file.
    fn opens_the_edit_file(&self, stage: ReleaseStage) -> bool {
        let name = stage.name(self.repo.plan);
        let is_module = matches!(stage, ReleaseStage::Module(_) | ReleaseStage::Merged(_));
        self.open_the_edit_file.contains(name) || (is_module && self.repo.target(name).is_none())
    }
}

/// The release artefacts of a run being made, and what the walk through what each of
/// them needs is given.
///
/// An artefact makes what it needs in the order it lists it: a file no artefact is, an
/// import module, and an artefact that is made then, where it is not made yet. So the
/// first of them that fails leaves what stands after it unmade.
struct Release<'r> {
    repo: &'r Repo<'r>,
    opts: &'r ExecOpts,
    catalog: BTreeMap<String, PathBuf>,
    work: PathBuf,
    /// Every target of the plan with a rule, artefacts among them, by name.
    by_target: std::collections::HashMap<&'r str, &'r ArtefactPlan>,
    /// The artefacts that write each file ([`written_by_artefacts`]).
    written_by: std::collections::HashMap<String, Vec<usize>>,
    /// The artefacts this run makes, as places in the plan.
    buildable: &'r [usize],
    /// The import modules the artefacts are made from by name ([`named_by`]).
    modules: Vec<&'r crate::plan::ImportPlan>,
    /// The one module every import is in, where an artefact is made from it by name, and,
    /// once it was come to, whether it could be had.
    merged: Option<&'r str>,
    made_of_all: std::sync::Mutex<Option<bool>>,
    /// The artefacts come to so far, each with whether what came of it is known. One
    /// that is not is being made.
    come_to: std::sync::Mutex<std::collections::HashMap<usize, bool>>,
    /// Each module come to so far, with whether it was cut again. `None` is one that
    /// failed.
    cut: std::sync::Mutex<std::collections::HashMap<&'r str, Option<bool>>>,
    /// How many stages the run has, and how many of them it has opened.
    stages: usize,
    opened: std::sync::atomic::AtomicUsize,
    failed: std::sync::Mutex<Vec<String>>,
}

impl<'r> Release<'r> {
    fn stage(&self, head: &str, detail: &str) -> crate::progress::Stage {
        let at = self.opened.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        self.repo.stage(at, self.stages, head, detail)
    }

    /// The stage of the artefact `a`.
    fn stage_of(&self, a: &ArtefactPlan) -> crate::progress::Stage {
        let (head, detail) = crate::plan::describe_artefact(a);
        self.stage(&head, &detail)
    }

    /// Record that `target` failed. That is recorded whatever `-k` says, so what needs
    /// it finds a prerequisite that failed and not one that is merely absent; `-k`
    /// decides only whether the run goes on.
    fn has_failed(&self, target: &str) {
        if self.repo.claims.fails_with(target).is_none() {
            self.repo.failed.lock().unwrap().insert(target.to_string());
        }
        self.failed.lock().unwrap().push(target.to_string());
    }

    /// What several builders make, in the order they start where nothing stands in the way,
    /// and what each waits for. The artefacts are those of `buildable`, which wait for one
    /// another as `graph` has it. Each module stands once, ahead of the first artefact that
    /// comes to it, and every one that does waits for it: what needs no module starts beside
    /// it. What else an artefact needs stands once ahead of it as well, if no module is on the
    /// way to that.
    /// `stands` says of a target that the run takes its file as it is.
    ///
    /// An ontology command that opens the edit file reads the modules that file imports, and
    /// no rule says so. Of two of which one makes a module and the other opens the edit file,
    /// the later in the order waits for the earlier, so that a run reads the same module
    /// however many builders it has.
    fn side_by_side(
        &self,
        graph: schedule::Graph,
        stands: &dyn Fn(&str) -> bool,
    ) -> (Vec<ReleaseStage<'r>>, schedule::Graph) {
        let repo = self.repo;
        let ways = Ways::of(self, stands);
        let mut order: Vec<ReleaseStage> = Vec::new();
        // Where each stands in it, by name, and what each needs of what stands ahead of it.
        let mut at: std::collections::HashMap<&str, usize> = Default::default();
        let mut waits_for: Vec<Vec<usize>> = Vec::new();
        for (pos, &i) in self.buildable.iter().enumerate() {
            let a = &repo.plan.artefacts[i];
            let artefacts: Vec<usize> =
                graph.deps[pos].iter().filter_map(|&dep| at.get(graph.names[dep].as_str()).copied()).collect();
            let mut its_own = artefacts.clone();
            // What each of several rules needs is made between them.
            let beside = a.rules().is_none();
            for need in &a.needs {
                if !can_be_had(repo, need) {
                    break;
                }
                for module in ways.modules_ahead_of(need) {
                    let name = ways.modules[module].name(repo.plan);
                    let placed = *at.entry(name).or_insert_with(|| {
                        order.push(ways.modules[module]);
                        order.len() - 1
                    });
                    if placed == waits_for.len() {
                        let of_it = ways.modules_ahead_of(name);
                        waits_for.push(of_it.into_iter().filter_map(|m| at.get(ways.modules[m].name(repo.plan)).copied()).collect());
                    }
                    its_own.push(placed);
                }
                if beside && !ways.comes_to_a_module(need) && self.is_made_ahead(need, stands) {
                    let placed = *at.entry(need).or_insert_with(|| {
                        order.push(ReleaseStage::Need { need, by: &a.target });
                        order.len() - 1
                    });
                    if placed == waits_for.len() {
                        waits_for.push(artefacts.clone());
                    }
                    its_own.push(placed);
                }
            }
            at.insert(&a.target, order.len());
            order.push(ReleaseStage::Artefact(i));
            waits_for.push(its_own);
        }
        let opens: Vec<bool> = order.iter().map(|stage| ways.opens_the_edit_file(*stage)).collect();
        let is_module = |at: usize| matches!(order[at], ReleaseStage::Module(_) | ReleaseStage::Merged(_));
        let deps = waits_for.into_iter().enumerate().map(|(at, needs)| -> Vec<usize> {
            let read_or_written = (0..at).filter(|&other| (is_module(other) && opens[at]) || (is_module(at) && opens[other]));
            let ahead: std::collections::BTreeSet<usize> =
                needs.into_iter().filter(|&need| need < at).chain(read_or_written).collect();
            ahead.into_iter().collect()
        });
        let deps = deps.collect();
        let names = order.iter().map(|stage| stage.name(repo.plan).to_string()).collect();
        (order, schedule::Graph { names, deps })
    }

    /// Whether `need`, to which no module is on the way, is something a run makes whenever it
    /// comes to what needs it, and no artefact makes.
    fn is_made_ahead(&self, need: &str, stands: &dyn Fn(&str) -> bool) -> bool {
        if stands(need) || !self.makers(need).is_empty() {
            return false;
        }
        match self.by_target.get(need) {
            Some(rule) => !self.repo.is_intermediate(rule),
            None => mirror_import_for(self.repo, need).is_some_and(|imp| !mirror_goes(self.repo, imp)),
        }
    }

    /// Make one of the things several builders make side by side.
    fn make_stage(&self, stage: ReleaseStage<'r>) -> Result<()> {
        let made = match stage {
            ReleaseStage::Artefact(i) => return self.artefact(i),
            ReleaseStage::Module(imp) => self.module(imp),
            ReleaseStage::Merged(merged) => self.merged_import(merged),
            ReleaseStage::Need { need, by } => {
                needed_by(by, self.prerequisite(need, by)).with_context(|| format!("building {by}"))
            }
        };
        if let (Err(e), true) = (&made, self.opts.keep_going) {
            status!("make: *** {e:#}");
        }
        made
    }

    /// Make the artefact at `i` in the plan, once.
    fn artefact(&self, i: usize) -> Result<()> {
        let a = &self.repo.plan.artefacts[i];
        let before = self.come_to.lock().unwrap().get(&i).copied();
        match before {
            Some(true) if self.repo.failed.lock().unwrap().contains(&a.target) => {
                return Err(not_remade(&a.target));
            }
            // One left half made is a failure to the first that comes to it alone.
            Some(true) => match self.repo.claims.fails_with(&a.target) {
                Some(with_it) if with_it == claims::asking_for(self.repo, &a.target) => return Err(not_remade(&a.target)),
                _ => return Ok(()),
            },
            // It is being made: what the claim on it says.
            Some(false) => return self.make(a),
            None => self.come_to.lock().unwrap().insert(i, false),
        };
        let made = self.make(a);
        self.come_to.lock().unwrap().insert(i, true);
        made.map_err(|e| {
            self.has_failed(&a.target);
            if self.opts.keep_going {
                status!("make: *** [{}] {e:#}", a.target);
            }
            e.context(format!("building {}", a.target))
        })
    }

    fn make(&self, a: &'r ArtefactPlan) -> Result<()> {
        let repo = self.repo;
        let out = self.opts.output_dir.join(&a.target);
        // A pin outranks everything below, the prerequisite walk included:
        // under `MIR=false` the rule that would rebuild this artefact
        // does not exist, so the file on disk stands however stale its
        // prerequisites look — and nothing may fetch those prerequisites on its
        // behalf. UBERON's `../mappings/biomappings.sssom.tsv` is a release
        // artefact whose recipe (a live re-fetch and filter) is defined inside
        // `ifeq ($(strip $(MIR)),true)`; unpinned, every `MIR=false` build
        // shipped a fresh fetch of a mapping set the reference left committed.
        // A pinned file that is absent is an error naming the switch.
        let pinned = pinned_by(repo, &a.target).filter(|p| {
            // A DEFAULT pin holds only for a file that exists — see
            // `run_target_recipe_inner`, which decides the same question for a
            // recipe target. An explicit pin holds either way.
            p.explicit || repo.is_file(&repo.dir.join(&a.target))
        });
        // The release did not write the target at `out` itself: its file, where
        // there is one, is left there too.
        let stands = || -> Result<()> {
            let stage = self.stage_of(a);
            let left = leave_in_output_dir(repo, &a.target, &out);
            match &left {
                Ok(()) => stage.finish_ok(),
                Err(_) => stage.finish_err(),
            }
            left
        };
        if let Some(switch) = pinned {
            if repo.is_file(&repo.dir.join(&a.target)) {
                status!("make: `{}` {}", a.target, switch.kept());
            } else {
                // An absent pinned INTERMEDIATE is simply never visited: under
                // the switch its rule does not exist, and nothing here demands
                // it — a consumer that does reaches `Release::file`,
                // which raises the error naming the switch. Failing this stage
                // instead turned a fetch nothing needed into a failed release.
                status!("make: `{}` pinned ({switch}), absent — nothing demands it", a.target);
            }
            return stands();
        }
        // What each of several rules needs is made between them, and a recipe that makes
        // several targets runs for one of them.
        if a.rules().is_some() || !repo.made_at_once_with(&a.target)?.is_empty() {
            run_target_recipe_inner(repo, &a.target, &mut Default::default())?;
            return stands();
        }
        // A target's recipe runs at most ONCE per invocation, however many goals
        // reach it. HPO's `test` phase gets there first for two targets:
        // `test_obo` writes `hp.obo` as a side effect (`grep -v ^owl-axioms
        // test.tmp.obo > hp.obo`) and the OWL2 DL profile check builds `hp.owl`.
        // The build then arrives at `all_assets` with both already made, finds
        // `hp.obo` NEWER than `hp.owl`, and ships the `test_obo` product as the
        // release `hp.obo`.
        //
        // Rebuilding `hp.owl` here would invert that mtime pair, firing the
        // ordinary `$(ONT).obo: $(ONT).owl` rule over it — the release would then
        // carry `ontology: hp.obo` instead of `ontology: test_obo`, a stray
        // `owl:versionInfo`, and 16 Typedef stanzas `test.owl`'s filtered term
        // list excludes.
        let mut held = match claim(repo, &a.target) {
            Claimed::Held(held) => held,
            Claimed::Built => return stands(),
            Claimed::Failed => return Err(Claimed::failed(&a.target)),
            Claimed::Circular(c) => {
                status!("make: {}", c.dropped());
                return Ok(());
            }
        };
        let made = self.make_what_is_claimed(a, &out, &mut held);
        held.settle(made)
    }

    /// Make the artefact `a` at `out`, which this builder has claimed as `held`.
    fn make_what_is_claimed(&self, a: &'r ArtefactPlan, out: &Path, held: &mut claims::Claim) -> Result<()> {
        let repo = self.repo;
        // The target is as old as it was when its turn came, whatever a prerequisite wrote
        // under its name on the way.
        let before = match repo.claims.before_its_rules(&a.target) {
            Some(made) => made,
            None => repo.modified(out),
        };
        let mut looked_at = LookedAtBefore::of(&a.target, &a.needs);
        let mut on_the_way = OnTheWay::to(&a.needs);
        each_need(repo, looked_at.each(repo), |Looked { need, by, .. }| {
            on_the_way.look(repo);
            if !can_be_had(repo, need) {
                return Err(cannot_be_had(repo, need, by));
            }
            needed_by(by, self.prerequisite(need, &a.target))
        })?;
        let unmade_intermediates = looked_at.unmade;
        refuse_but_for(repo, a, &unmade_intermediates)?;
        // A prerequisite that FAILED is not a prerequisite that is merely absent.
        // Both look identical to the staleness test below — no file to stat — and
        // reading the failure as "not newer" declares the target up to date, so
        // whatever bytes happen to be on disk are published as this run's output.
        // EFO's `components/legal_diseases.txt` is the case: its input
        // `disease_to_phenotype_merged.owl` cannot be built (its own upstream
        // serves a 404 page where an ontology should be), and om reported the
        // target up to date and kept a file from a previous run. GNU make says
        // `Target 'x' not remade because of errors`, and P5 says the same: a
        // declared file that is missing is an error, not a filter.
        if let Some(bad) = a.needs.iter().find(|n| repo.failed.lock().unwrap().contains(*n)) {
            bail!("not remade because of errors: prerequisite `{bad}` failed in this run");
        }
        // The staleness rule: a target that already exists and is NEWER than
        // every one of its prerequisites is up to date, and its recipe is not run.
        //
        // On a fresh clone this changes nothing — every generated prerequisite is
        // rebuilt first and so is newer. It matters for a COMMITTED artefact whose
        // prerequisite arrives older, which is exactly MONDO's
        // `reports/mondo_base_last_release-report.tsv`: its input
        // `tmp/mondo-lastbase.owl` is downloaded and `wget` stamps the server's
        // `Last-Modified` (months ago) onto it, so the committed report stands and
        // the release ships that. Rebuilding it produces a different report, and
        // with it two different release-diff TSVs.
        //
        // A phony target is out of date however new the file of its name is. `-B` and
        // a rebuild of its group run the recipe regardless, here as on the
        // target-recipe path.
        if !made_again_anyway(repo, &a.target)
            && !a.always
            && !repo.plan.is_phony(&a.target)
            && !repo.needs_what_is_no_file(a)
            && is_up_to_date(repo, before, &a.needs, &a.order_only)
            && unmade_intermediates
                .iter()
                .all(|need| a.order_only.contains(need) || skip_missing_intermediate(repo, &a.target, need))
        {
            status!("make: `{}` is up to date", a.target);
            repo.claims.leave(&a.target);
            self.stage_of(a).finish_ok();
            return Ok(());
        }
        // What it needs that is on the way to others is made once it is known to be made again.
        refuse_without_its_prerequisites(repo, a)?;
        on_the_way.look(repo);
        self.make_the_rest(&unmade_intermediates, &a.target)?;
        // Every artefact goes through the one step pipeline. A shell step
        // (perl/grep/sed, an `if`/`for` construct, a `jq`/`sssom` call, …) runs
        // where it sits, so an otherwise-native artefact keeps the in-memory path
        // for every step around it.
        repo.ended.refuse()?;
        let stage = self.stage_of(a);
        match run_artefact(repo, a, &self.catalog, &self.work, &self.opts.output_dir, out) {
            Ok(()) => {
                if repo.builds() {
                    mirror_into_ontology_dir(repo, &a.target, out);
                }
                held.succeed();
                stage.finish_ok();
                Ok(())
            }
            Err(e) => {
                stage.finish_err();
                Err(e)
            }
        }
    }

    /// Make each of `needs`, the files on the way that `target` needs, which is made again.
    fn make_the_rest(&self, needs: &[&String], target: &str) -> Result<()> {
        let repo = self.repo;
        each_need(repo, needs, |need| match mirror_import_for(repo, need).filter(|_| repo.target(need).is_none()) {
            Some(imp) => ensure_mirror(repo, imp, repo.refresh_mirrors).map(|_| ()),
            None => self.prerequisite(need, target),
        })
    }

    /// Bring `need`, which `by`, something this release makes, needs, up to date.
    fn prerequisite(&self, need: &str, by: &str) -> Result<()> {
        noting_a_failure(self.repo, need, self.visit(need, by))
    }

    /// The artefacts that make `need`: the one of that name, where the plan has a target
    /// of it, and otherwise those that write that file beside their own, or a file `need`
    /// ends with, `need` spelled from another directory.
    fn makers(&self, need: &str) -> Vec<usize> {
        let makers = match (self.by_target.get(need), self.written_by.get(need)) {
            (Some(own), _) => self.repo.plan.artefacts.iter().position(|a| std::ptr::eq(a, *own)).into_iter().collect(),
            (None, Some(beside)) => beside.clone(),
            (None, None) => from_another_directory(&self.written_by, need),
        };
        makers.into_iter().filter(|i| self.buildable.contains(i)).collect()
    }

    fn visit(&self, need: &str, by: &str) -> Result<()> {
        // A pin leaves the file on disk as it is, an artefact's like any other's.
        if pinned_by(self.repo, need).is_none() {
            for i in self.makers(need) {
                let target = &self.repo.plan.artefacts[i].target;
                // One that only writes `need` beside its own file makes it when it is
                // made, and it may be on its way to that here.
                if target != need && self.come_to.lock().unwrap().contains_key(&i) {
                    continue;
                }
                self.artefact(i).map_err(|e| if self.opts.keep_going { not_remade(target) } else { e })?;
                if target == need {
                    return Ok(());
                }
            }
        }
        if let Some(imp) = self.modules.iter().find(|imp| names_one_file(self.repo, need, &imp.output)) {
            return self.module(imp);
        }
        if let Some(merged) = self.merged.filter(|merged| names_one_file(self.repo, need, merged)) {
            return self.merged_import(merged);
        }
        // A mirror carries no rule of the plan: its import's source and steps are what
        // makes it, or say that it stands.
        if let Some(imp) = mirror_import_for(self.repo, need).filter(|_| self.repo.target(need).is_none()) {
            return ensure_mirror_for(self.repo, imp, by);
        }
        self.file(need)
    }

    /// Bring up to date an import module something this release makes is made from by
    /// name. It is kept or built as its age, the run's switches and what the run asks to
    /// have rebuilt say (see [`ensure_import_module`]). Its stage closes on which of the
    /// two it did.
    fn module(&self, imp: &'r crate::plan::ImportPlan) -> Result<()> {
        match self.cut.lock().unwrap().get(imp.output.as_str()) {
            Some(Some(_)) => return Ok(()),
            Some(None) => return Err(not_remade(&imp.output)),
            None => {}
        }
        let (head, detail) = imp.describe(&self.repo.dir);
        let stage = self.stage(&head, &detail);
        let made = ensure_import_module(self.repo, imp, &imp.output, &mut Default::default());
        // One that another builder cut meanwhile stays cut.
        let mut cut = self.cut.lock().unwrap();
        let was_cut = cut.get(imp.output.as_str()) == Some(&Some(true));
        cut.insert(&imp.output, made.as_ref().ok().map(|cut| *cut || was_cut));
        drop(cut);
        match made {
            Ok(false) => stage.finish_ok_as("kept"),
            Ok(true) => stage.finish_ok_as("rebuilt"),
            Err(e) => {
                stage.finish_err();
                return Err(e).with_context(|| format!("import `{}`", imp.id));
            }
        }
        Ok(())
    }

    /// Bring up to date the one module every import is in, once.
    fn merged_import(&self, merged: &str) -> Result<()> {
        let made = *self.made_of_all.lock().unwrap();
        match made {
            Some(true) => return Ok(()),
            Some(false) => return Err(not_remade(merged)),
            None => {}
        }
        let brought = noting_a_failure(self.repo, merged, prepare_imports(self.repo, self.repo.plan, self.opts));
        *self.made_of_all.lock().unwrap() = Some(brought.is_ok());
        brought
    }

    /// Say in one line how many modules this release kept and how many it cut again, so
    /// that its log says whether any changed.
    fn say_what_came_of_the_modules(&self) {
        let cut = self.cut.lock().unwrap();
        let of = |rebuilt: bool| cut.values().filter(|c| **c == Some(rebuilt)).count();
        if !cut.is_empty() && self.repo.builds() {
            status!("imports: {} kept, {} rebuilt", of(false), of(true));
        }
    }

    /// Bring up to date the file `target`, which no artefact and no module of this
    /// release is.
    fn file(&self, target: &str) -> Result<()> {
        let repo = self.repo;
        // What each of several rules needs is made between them, and a recipe that makes
        // several targets runs for one of them.
        if self.by_target.get(target).is_some_and(|p| p.rules().is_some()) || !repo.made_at_once_with(target)?.is_empty() {
            return run_target_recipe_inner(repo, target, &mut Default::default());
        }
        // A target whose recipe already ran — or was already judged up to date — earlier
        // in THIS invocation is settled and is never revisited. HPO reaches `hp.obo`
        // three times in one build: `test_obo` writes it as a redirect side effect,
        // `fastobo: hp.obo` finds it up to date, and
        // `translations/hp-fr-preprocessed.babelon.tsv` names it as a prerequisite.
        // Unmemoised, that third visit re-runs the `$(ONT).obo` rule and replaces the
        // file the release ships — a different ontology id and 16 extra Typedef
        // stanzas. The artefact loop already skips its own targets on this memo;
        // prerequisites need the same rule.
        let mut held = match claim(repo, target) {
            Claimed::Held(held) => held,
            Claimed::Built => return Ok(()),
            Claimed::Failed => return Err(Claimed::failed(target)),
            Claimed::Circular(c) => {
                status!("make: {}", c.dropped());
                return Ok(());
            }
        };
        held.succeed();
        held.settle(self.claimed_file(target))
    }

    /// Bring up to date the file `target`, which this builder has claimed.
    fn claimed_file(&self, target: &str) -> Result<()> {
        let repo = self.repo;
        // A pinned target's rules are not in play, so the file on disk is final and
        // the walk must not descend through it. It has to be
        // decided HERE, before the recursion below — `imports/merged_import.owl` is
        // committed and up to date, but its own prerequisite `mirror/merged.owl` is
        // not, so recursing first sends a plain release build off to rebuild the
        // merged mirror from 23 mirrors it never downloads.
        let merged = repo.plan.merged_import.as_deref().is_some_and(|m| names_one_file(repo, m, target));
        let pin = match self.by_target.get(target).filter(|_| !merged) {
            Some(a) => kept_by(repo, target, a),
            None => pinned_by(repo, target),
        };
        if repo.target_file(target).is_some() && pin.is_some() {
            repo.claims.leave(target);
            return Ok(());
        }
        if let Some(pin) = pin.filter(|pin| pin.explicit) {
            return Err(pin.absent(target));
        }
        let Some(p) = self.by_target.get(target) else {
            if patterns::is_product(repo, target) {
                return patterns::ensure_product(repo, target);
            }
            // Not a generated file (a committed source, or a target with no recipe).
            return Ok(());
        };
        if !repo.has_rule(target)? {
            return Ok(());
        }
        // Every prerequisite is brought up to date FIRST, and only then are mtimes
        // compared. Testing the target before its prerequisites exist reads a rule that
        // has not run as a rule that need not run.
        //
        // MP commits `src/translations/mp-ja.babelon.owl`, and the file it is built
        // from — `mp-ja-preprocessed.babelon.tsv` — is generated. On a fresh clone the
        // committed copy is present and the tsv is not, so comparing first finds nothing
        // newer and skips the rule; `mp-international.owl` then merges a translation
        // set eight months stale, with 893 obsolete terms labelled `"OBSOLETE"@ja` that
        // the release must not carry. Building the tsv first makes it newer, so the
        // translation is regenerated every run.
        let before = repo.made_at(target);
        let mut looked_at = LookedAtBefore::of(target, &p.needs);
        let mut on_the_way = OnTheWay::to(&p.needs);
        each_need(repo, looked_at.each(repo), |Looked { need, by, .. }| {
            on_the_way.look(repo);
            // A prerequisite nothing makes fails the target however new its own file
            // is.
            if !can_be_had(repo, need) {
                return Err(cannot_be_had(repo, need, by));
            }
            needed_by(by, self.prerequisite(need, target))
        })?;
        let unmade_intermediates = looked_at.unmade;
        refuse_but_for(repo, p, &unmade_intermediates)?;
        if !made_again_anyway(repo, target)
            && !p.always
            && !repo.is_always_made(target)
            && before.is_some_and(|made| !prereq_is_newer(repo, p, made))
            && unmade_intermediates
                .iter()
                .all(|need| p.order_only.contains(need) || skip_missing_intermediate(repo, target, need))
        {
            repo.claims.leave(target);
            return Ok(());
        }
        // The target is made again, so the missing intermediates it depends on are
        // made first, as in `run_target_recipe_inner`.
        refuse_without_its_prerequisites(repo, p)?;
        on_the_way.look(repo);
        self.make_the_rest(&unmade_intermediates, target)?;
        build_prerequisite(repo, p, &self.catalog, &self.work, &self.opts.output_dir)
            .with_context(|| format!("building prerequisite {target}"))?;
        if !p.has_a_recipe() && !repo.plan.is_phony(target) {
            repo.keep_the_age_of(target, before);
        }
        Ok(())
    }
}

/// What is said of a target that is not made because `need`, which it needs, failed.
fn not_remade(need: &str) -> anyhow::Error {
    anyhow::anyhow!("not remade because of errors: `{need}` failed in this run")
}

/// The artefacts of `plan` that write each file: an artefact writes its target and every
/// file its recipe writes beside it. Several of one file stand by name.
fn written_by_artefacts(plan: &Plan) -> std::collections::HashMap<String, Vec<usize>> {
    let mut by_name: Vec<usize> = (0..plan.artefacts.len()).collect();
    by_name.sort_by(|&a, &b| plan.artefacts[a].target.cmp(&plan.artefacts[b].target));
    let mut writes: std::collections::HashMap<String, Vec<usize>> = Default::default();
    for i in by_name {
        let a = &plan.artefacts[i];
        let beside = crate::plan::gaps::recipe_outputs(&a.steps);
        for file in std::iter::once(a.target.clone()).chain(beside) {
            let writers = writes.entry(file).or_default();
            if !writers.contains(&i) {
                writers.push(i);
            }
        }
    }
    writes
}

/// The artefacts writing a file `need` ends with after a separator, `need` spelled from
/// another directory (`writes` from [`written_by_artefacts`]).
fn from_another_directory(writes: &std::collections::HashMap<String, Vec<usize>>, need: &str) -> Vec<usize> {
    let mut found: Vec<usize> = Vec::new();
    for i in need.match_indices('/').filter_map(|(at, _)| writes.get(&need[at + 1..])).flatten() {
        if !found.contains(i) {
            found.push(*i);
        }
    }
    found
}

/// `buildable`, places in the plan, as a run that makes one target at a time takes them:
/// the goals in the order given, then the others by name.
fn goals_first(plan: &Plan, goals: &[String], buildable: &[usize]) -> Vec<usize> {
    let name = |i: usize| &plan.artefacts[i].target;
    let mut queue: Vec<usize> =
        goals.iter().filter_map(|goal| buildable.iter().copied().find(|&i| name(i) == goal)).collect();
    let mut others: Vec<usize> = buildable.iter().copied().filter(|i| !queue.contains(i)).collect();
    others.sort_by_key(|&i| name(i));
    queue.extend(others);
    queue
}

/// For each artefact of `plan`, the artefacts that make what it needs, in the
/// order it lists its needs.
///
/// An artefact makes its target and every file its recipe writes beside it. A
/// need is made by the artefacts that make exactly that path. One another target
/// of the plan makes stands for what that target needs, in the order it lists
/// them: MONDO's `mondo.obo` is made from `tmp/mondo.owl.ofn`, which is no
/// artefact and is made from `mondo.owl`, which is one. Where nothing makes the
/// need, it is made by the artefacts making a path the need ends with after a
/// separator — a need spelled from another directory — and never on a bare
/// suffix, which would tie `imports/x.owl` to an unrelated `x.owl`. Several
/// makers of one need stand by name. Nothing here reads where an artefact stands
/// in the plan.
///
/// EVERY prerequisite counts, not just the pipeline input: MONDO's
/// `reports/mondo_release_diff_changed_terms.tsv` takes
/// `reports/mondo_base_last_release-report.tsv` as its `$<` and
/// `reports/mondo_obsoletioncandidates.tsv` — an artefact in its own right —
/// only as a further prerequisite, so following `input` alone leaves the python
/// script reading a file that does not exist yet.
///
/// `stands` says of a target that this run takes its file as it is: nothing
/// makes it, so what it would be made from is not looked at.
fn artefact_makers(plan: &Plan, stands: &dyn Fn(&str) -> bool) -> Vec<Vec<usize>> {
    use std::collections::{HashMap, HashSet};
    let n = plan.artefacts.len();
    let writes = written_by_artefacts(plan);
    let others: HashMap<&str, &ArtefactPlan> =
        plan.prerequisites.iter().filter(|p| !p.missing_rule).map(|p| (p.target.as_str(), p)).collect();
    let stands: HashSet<&str> = others.keys().copied().filter(|t| stands(t)).collect();
    (0..n)
        .map(|i| {
            let mut makers: Vec<usize> = Vec::new();
            let mut seen: HashSet<&str> = HashSet::new();
            // What is still to be looked at, the next one last.
            let mut todo: Vec<&str> = needed(&plan.artefacts[i]).rev().collect();
            while let Some(need) = todo.pop() {
                if !seen.insert(need) {
                    continue;
                }
                let found = match (writes.get(need), others.get(need)) {
                    (Some(exactly), _) if exactly.iter().any(|b| *b != i) => exactly.clone(),
                    (_, Some(other)) => {
                        if !stands.contains(need) {
                            todo.extend(needed(other).rev());
                        }
                        continue;
                    }
                    _ => from_another_directory(&writes, need),
                };
                for b in found {
                    if b != i && !makers.contains(&b) {
                        makers.push(b);
                    }
                }
            }
            makers
        })
        .collect()
}

/// What `a` needs, in the order it lists it. The file its first step reads is among
/// them where its rule says so, and is otherwise read as it stands.
fn needed(a: &ArtefactPlan) -> impl DoubleEndedIterator<Item = &str> {
    a.needs.iter().map(String::as_str)
}

/// The build order among `buildable` artefacts (plan indices, in build order)
/// as a graph for the scheduler: an artefact depends on every other one that
/// makes something it needs (`makers`, from [`artefact_makers`]), so the two are never built
/// side by side. Neither are two of which one writes the other's file, or a file made on
/// the way to it, as each target of `a.owl b.ofn: src.owl` does: the one that comes first
/// in the sequence is built first, and the other then finds the file as it left it.
fn artefact_graph(plan: &Plan, makers: &[Vec<usize>], buildable: &[usize]) -> schedule::Graph {
    use std::collections::HashMap;
    let mut deps: Vec<Vec<usize>> = buildable
        .iter()
        .map(|&i| {
            let mut v: Vec<usize> = makers[i]
                .iter()
                .filter_map(|maker| buildable.iter().position(|b| b == maker))
                .collect();
            v.sort_unstable();
            v
        })
        .collect();
    let written: Vec<Vec<String>> = buildable.iter().map(|&i| files_written(&plan.artefacts[i].steps)).collect();
    if written.iter().any(|files| !files.is_empty()) {
        let on_the_way: HashMap<&str, &ArtefactPlan> =
            plan.prerequisites.iter().filter(|p| !p.missing_rule).map(|p| (p.target.as_str(), p)).collect();
        let made: Vec<_> = buildable.iter().map(|&i| made_for(&plan.artefacts[i], &on_the_way)).collect();
        let writes_for = |a: usize, b: usize| written[a].iter().any(|file| made[b].contains(file.as_str()));
        for later in 1..buildable.len() {
            for earlier in 0..later {
                let joined = deps[later].contains(&earlier) || deps[earlier].contains(&later);
                if !joined && (writes_for(earlier, later) || writes_for(later, earlier)) {
                    deps[later].push(earlier);
                }
            }
        }
    }
    schedule::Graph { names: buildable.iter().map(|&i| plan.artefacts[i].target.clone()).collect(), deps }
}

/// What the steps write, whether by building it or by copying or moving it there.
fn files_written(steps: &[Step]) -> Vec<String> {
    let converted = Step::flattened(steps).filter_map(|step| match step {
        Step::Op(Op::Convert { output: Some(path), .. }) | Step::Partial { op: Op::Convert { output: Some(path), .. }, .. } => {
            Some(path.clone())
        }
        _ => None,
    });
    converted.chain(step_built_paths(steps)).chain(crate::plan::gaps::recipe_outputs(steps)).collect()
}

/// The targets made for the artefact `a`: its own, and each on the way to it that is no
/// artefact itself (`others`, by name).
fn made_for<'p>(
    a: &'p ArtefactPlan,
    others: &std::collections::HashMap<&'p str, &'p ArtefactPlan>,
) -> std::collections::HashSet<&'p str> {
    use std::collections::HashSet;
    let mut made: HashSet<&str> = std::iter::once(a.target.as_str()).collect();
    let mut todo = vec![a];
    while let Some(next) = todo.pop() {
        for rule in next.needs.iter().filter_map(|need| others.get(need.as_str())) {
            if made.insert(&rule.target) {
                todo.push(rule);
            }
        }
    }
    made
}

/// The sequence the artefacts of `plan` are built in, one at a time, for
/// `goals`, by name: the goals in the order given, each after the artefacts
/// that make what it needs, those in the order it lists them; then what no
/// goal reaches, by name. It follows from the goals and from what each target
/// says it needs, and from nothing else — two plans that list the same targets
/// in another order build in the same sequence.
pub fn artefact_sequence(plan: &Plan, goals: &[String]) -> Vec<String> {
    let makers = artefact_makers(plan, &|_| false);
    let buildable: Vec<usize> = artefact_order(plan, &makers, goals)
        .into_iter()
        .filter(|&i| {
            let a = &plan.artefacts[i];
            !a.missing_rule && a.gaps.is_empty()
        })
        .collect();
    let graph = artefact_graph(plan, &makers, &buildable);
    schedule::one_at_a_time(&graph).into_iter().map(|pos| graph.names[pos].clone()).collect()
}

/// Order artefact indices so every artefact is built after the artefacts that
/// make what it needs (`deps`, from [`artefact_makers`]): the goals in the order given, then
/// what no goal reaches, by name. Handles chains deeper than one (e.g.
/// `mondo-international.owl ⟵ mondo.owl ⟵ reasoned.owl`) and inputs shared by
/// several artefacts (`reasoned.owl` feeds both `mondo.owl` and
/// `mondo-base.owl`).
fn artefact_order(plan: &Plan, deps: &[Vec<usize>], goals: &[String]) -> Vec<usize> {
    let n = plan.artefacts.len();

    // The goals come first, in the order they were asked for: a target that
    // reads a file the plan builds without declaring it — an import module
    // reached through an edit file's closure — sees what an earlier goal
    // produced, exactly as a sequence of goals does.
    let goal_positions: Vec<usize> = goals
        .iter()
        .filter_map(|g| plan.artefacts.iter().position(|a| &a.target == g))
        .collect();
    // What no goal reaches follows by name. Where a target stands in the plan
    // decides nothing: the sequence is the goals', and each target's needs.
    let mut by_name: Vec<usize> = (0..n).collect();
    by_name.sort_by(|&a, &b| plan.artefacts[a].target.cmp(&plan.artefacts[b].target));
    let mut state = vec![0u8; n]; // 0=unvisited, 1=on-stack, 2=done
    let mut order = Vec::with_capacity(n);
    for s in goal_positions.into_iter().chain(by_name) {
        if state[s] == 2 {
            continue;
        }
        state[s] = 1;
        // (artefact, how many of its dependencies have been pushed)
        let mut stack: Vec<(usize, usize)> = vec![(s, 0)];
        while let Some((i, k)) = stack.pop() {
            if let Some(&d) = deps[i].get(k) {
                stack.push((i, k + 1));
                // state[d]==1 → dependency cycle; leave it to be emitted by the
                // frame already on the stack rather than looping.
                if state[d] == 0 {
                    state[d] = 1;
                    stack.push((d, 0));
                }
                continue;
            }
            state[i] = 2;
            order.push(i);
        }
    }
    order
}

/// The names `targets` are made from, each reached through what a target needs.
fn named_by<'p>(repo: &Repo<'p>, targets: impl Iterator<Item = &'p ArtefactPlan>) -> std::collections::HashSet<&'p str> {
    let mut seen: std::collections::HashSet<&str> = Default::default();
    let mut queue: Vec<&ArtefactPlan> = targets.collect();
    while let Some(a) = queue.pop() {
        for need in &a.needs {
            if seen.insert(need) {
                queue.extend(repo.target(need));
            }
        }
    }
    seen
}

fn prepare_imports(repo: &Repo, plan: &Plan, opts: &ExecOpts) -> Result<()> {
    match opts.imports_mode {
        // Only a MERGED import reaches here cached: with one, the modules of the products
        // are inputs to nothing, and it is the one module the release reads. There, it is
        // kept, or follows its rule where that says what it is made from
        // ([`merged_import_follows_its_rule`]). One that is not there is made this once.
        // A run that pins it keeps the one there is, and fails without one. So it goes
        // for any module ([`ensure_import_module`]).
        ImportsMode::Cached => {
            let Some(merged) = &plan.merged_import else { return Ok(()) };
            let pinned = pinned_by(repo, merged).filter(|pin| pin.explicit);
            if repo.there(&repo.dir.join(merged)) {
                if pinned.is_none() && merged_import_follows_its_rule(repo, merged) {
                    return refresh_merged_import(repo, plan, opts);
                }
                if repo.builds() {
                    status!("imports: `{merged}` kept");
                }
                return Ok(());
            }
            if let Some(pin) = pinned {
                return Err(pin.absent(merged));
            }
            status!("make: `{merged}` is kept by default (imports) but absent — building it this once");
            refresh_merged_import(repo, plan, opts)
        }
        // `Fresh` is a FRESHNESS REQUEST over the `imports` group, not a choice
        // of builder. The plan's own targets come first, where it states the merged
        // import as one. `build_imports_fresh` synthesizes the module from each
        // product's options, for a plan that has no rule for it.
        ImportsMode::Fresh => refresh_merged_import(repo, plan, opts),
    }
}

/// Bring the one module every import is in up to date for a release: by the plan's rules
/// for it, or from the products' options where the plan states no rule
/// ([`build_imports_fresh`]).
///
/// The modules of the products are inputs to nothing then. HPO says so directly
/// (`IMPORT_ROOTS = $(IMPORTDIR)/merged_import`), and its rule for
/// `imports/nbo_import.owl` needs `imports/nbo_terms_combined.txt`, which is not there
/// and which nothing makes, because nothing reads that module.
fn refresh_merged_import(repo: &Repo, plan: &Plan, opts: &ExecOpts) -> Result<()> {
    if has_import_rules(repo) {
        return replay_import_rules(repo, plan);
    }
    let stated = plan.imports.iter().any(|i| !i.steps.is_empty());
    let in_group = |merged: &str| {
        let mut groups = plan.refresh_groups.iter().filter(|g| g.name == "imports");
        groups.any(|g| g.targets.iter().any(|t| names_one_file(repo, t, merged)))
    };
    if !stated || plan.merged_import.as_deref().is_some_and(in_group) {
        return ensure_merged_import(repo, plan, opts.refresh_mirrors);
    }
    Ok(())
}

/// Bring the modules of a plan that records the import chain as targets
/// ([`has_import_rules`]) up to date, each by its recorded pipeline. owlmake mirrors and
/// extracts in-process, so nothing but a repo's own scripts ever leaves the process.
fn replay_import_rules(repo: &Repo, plan: &Plan) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    each_need(repo, &repo.target("all_imports").expect("checked by has_import_rules").needs, |sub| {
        // A module the plan records as an import PRODUCT is built by the
        // product's own pipeline (`ImportPlan::steps`): that is the pipeline
        // `--plan-only` shows and the one a curator edits. The plan may also
        // carry the replayed Makefile rule for the same file. The two agree on
        // the day the plan is generated and diverge the moment the product is
        // edited: with the OBA filter of EFO's product set to `trim: false`, the
        // recorded rule still trims.
        if let Some(imp) = import_module_for(plan, sub) {
            return needed_by("all_imports", build_named_module(repo, imp, sub, &mut seen));
        }
        run_target_recipe_inner(repo, sub, &mut seen)
    })
}

/// Does the plan record the import chain as buildable targets? Rebuilding
/// `all_imports` is only meaningful when the aggregate has prerequisites and the
/// plan knows how to build each of them.
fn has_import_rules(repo: &Repo) -> bool {
    let Some(agg) = repo.target("all_imports") else { return false };
    !agg.needs.is_empty() && agg.needs.iter().all(|p| repo.target(p).is_some())
}

/// Every path a step stages the model through, branches included.
fn staged_writes(steps: &[crate::plan::step::Step]) -> Vec<String> {
    use crate::plan::step::{Op, Step};
    let mut out = Vec::new();
    for step in Step::flattened(steps) {
        match step {
            Step::Branch { then_steps, else_steps, .. } => {
                out.extend(staged_writes(then_steps));
                out.extend(staged_writes(else_steps));
            }
            Step::Op(Op::Write { path, .. })
            | Step::Partial { op: Op::Write { path, .. }, .. } => {
                out.push(path.clone())
            }
            _ => {}
        }
    }
    out
}

/// `all_imports`: (re)build every individual `imports/<id>_import.owl` module the
/// release declares, from upstream mirrors.
fn build_all_imports_planned(repo: &Repo, plan: &Plan) -> Result<()> {
    // Of a repo with rules of its own, each module the plan records as an import
    // PRODUCT runs the product's
    // pipeline, and anything else `all_imports` needs is replayed as the rule the
    // plan recorded. Replaying the `all_imports` target itself would walk its
    // prerequisites through the recorded rules alone and never run a product's
    // steps — so an edit to the product (EFO's `trim: false` on the OBA filter)
    // changed nothing. The synthesized builder below derives the standard
    // mirror -> module pipeline from the products' flags, which is right for a
    // repo with no explicit rules and wrong for one that spells its own out: EFO
    // extracts a BOT module and then filters it, and synthesizing that instead
    // yields a different module under the source ontology's IRI.
    if has_import_rules(repo) {
        return replay_import_rules(repo, plan);
    }
    // A module that is not there and that nothing makes in this run, as where the rule for it
    // stands under a switch that is off, fails `all_imports` as it does any target.
    let nothing_makes = |need: &&String| {
        let is_merged = || plan.merged_import.as_deref().is_some_and(|merged| names_one_file(repo, merged, need));
        !can_be_had(repo, need) && import_module_for(plan, need).is_none() && !is_merged()
    };
    if let Some(need) = repo.target("all_imports").and_then(|all| all.needs.iter().find(nothing_makes)) {
        return Err(no_rule(need, "all_imports"));
    }
    if plan.imports.is_empty() {
        status!("make: no import products configured");
    }
    // Under base merging there are no per-product modules: `IMPORT_ROOTS` is
    // `merged_import` alone, and `$(IMPORT_FILES)` — the release asset — is that
    // one file. Building each product's `imports/<id>_import.owl` instead writes
    // eighteen files nothing reads and leaves the one file the release does read
    // untouched, so `all_imports` refreshes nothing.
    if plan.merged_import.is_some() {
        return ensure_merged_import(repo, plan, repo.refresh_mirrors);
    }
    // With a MERGED import configured, it is the only product — the same rule
    // `refresh_imports` applies. HPO says so directly (`IMPORT_ROOTS =
    // $(IMPORTDIR)/merged_import`), and its `all_imports` resolves to exactly one
    // file. Building the per-import modules anyway reaches HPO's bespoke
    // `imports/nbo_import.owl` rule, whose `imports/nbo_terms_combined.txt`
    // prerequisite does not exist and has no rule — nothing builds that module,
    // so `all_imports` would fail on a file the repo has no reason to possess.
    // It is NOT one of `plan.imports` — those are the ten per-import modules — so it
    // is built by its own rule, like any other target.
    if let Some(merged) = plan.merged_import.as_deref() {
        run_target_recipe_planned(repo, merged)
            .with_context(|| format!("building the merged import `{merged}`"))?;
        // P5: the product has to exist. Filtering the per-import modules out and
        // then finding no plan entry for the merged one would return Ok having
        // built nothing at all — `all_imports` exiting 0 with no imports.
        let out = repo.dir.join(merged);
        let out = if repo.there(&out) { out } else { repo.root.join(merged) };
        if !repo.there(&out) {
            bail!("`all_imports` produced no `{merged}`");
        }
        return Ok(());
    }
    let mut seen = std::collections::HashSet::new();
    for imp in plan.imports.iter().filter(|i| !i.is_mirror_only()) {
        build_named_module(repo, imp, &imp.output, &mut seen)?;
    }
    Ok(())
}

/// Run an arbitrary target the plan names, from its recorded steps (the dynamic
/// dispatch path for phony targets like `test`/`sparql_test` and any custom
/// target). Recursively builds prerequisites that have their own rules first,
/// then runs this target's steps one by one through owlmake's native
/// decomposition. Uncovered steps surface as the same errors the release path
/// raises.
fn run_target_recipe_planned(repo: &Repo, target: &str) -> Result<()> {
    repo.look_at(target, false);
    let mut seen = std::collections::HashSet::new();
    run_target_recipe_inner(repo, target, &mut seen)
}

/// Whether the per-run memo already holds `target`, allowing for the two SPELLINGS
/// the same file has: from the repository's root (`src/ontology/hp.owl`), and from the
/// build directory, as the plan has it (`hp.owl`). Matching the strings verbatim would
/// make the two different keys, so the recipe would run twice — putting `hp.owl` NEWER
/// than the `hp.obo` that `test_obo` wrote, so the release rule replaces the file the
/// release ships.
///
/// Suffix equality rather than file-name equality, so `subsets/hp.obo` and `hp.obo`
/// stay distinct.
fn memo_has(repo: &Repo, target: &str) -> bool {
    // The only spelling difference a memo entry may have is the REPO-DIR prefix
    // (`src/ontology/mondo_edges.tsv` vs `mondo_edges.tsv` — the same file named
    // two ways).
    let dir_rel = repo
        .dir
        .strip_prefix(&repo.root)
        .ok()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    repo.built.lock().unwrap().iter().any(|m| same_target(m, target, &dir_rel))
}

/// Whether the build of `target` failed earlier in this run, however the two
/// spell it ([`memo_has`]).
fn failed_has(repo: &Repo, target: &str) -> bool {
    let dir_rel = repo
        .dir
        .strip_prefix(&repo.root)
        .ok()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    repo.failed.lock().unwrap().iter().any(|m| same_target(m, target, &dir_rel))
}

/// Say that the prerequisite `target` is dropped where its build waits for this
/// one: a walk that reaches it again is going round a cycle.
fn report_circular(repo: &Repo, target: &str) {
    if let Some(c) = circular(repo, target) {
        status!("make: {}", c.dropped());
    }
}

/// Whether two target spellings name the same file.
///
/// Matching on ANY trailing path segment made `tmp/composite-metazoan.owl` and
/// `composite-metazoan.owl` the same target — and they are two different files,
/// the second built FROM the first. Every UBERON artefact of that shape
/// (`uberon.owl`, `collected-*`, `composite-*`) was therefore reported
/// `✓ done (0:00)` the moment its `tmp/` input had been made, and never written:
/// 18 of the 133 release artefacts went missing with the build reporting success.
pub(crate) fn same_target(a: &str, b: &str, dir_rel: &str) -> bool {
    if a == b {
        return true;
    }
    if dir_rel.is_empty() {
        return false;
    }
    a == format!("{dir_rel}/{b}") || b == format!("{dir_rel}/{a}")
}

/// Whether `a` and `b` name one file of this repository, each written from the
/// ontology directory or from the repository root ([`same_target`]).
fn names_one_file(repo: &Repo, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if a.rsplit('/').next() != b.rsplit('/').next() {
        return false;
    }
    // The ontology directory may be given as `.`, and the root is found from
    // where it really is, so the one is located in the other by their real paths.
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let dir_rel = real(&repo.dir)
        .strip_prefix(real(&repo.root))
        .ok()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    same_target(a, b, &dir_rel)
}

/// Whether `need` is a reason to make `target`, whose recipe is about to run: it is
/// newer, or names no file, or the target is made whatever its age.
fn is_newer_than(repo: &Repo, need: &str, target: &str) -> bool {
    let written = |name: &str| repo.target_file(name).and_then(|file| repo.modified(&file));
    let made = repo.claims.before_its_rules(target).unwrap_or_else(|| written(target));
    let (Some(made), Some(need_made)) = (made, written(need)) else { return true };
    made_again_anyway(repo, target) || repo.is_always_made(need) || need_made > made
}

/// Take a file the run is told is new (`--assume-new`) for one that is there, in
/// what `plan` says of the files its targets lack. `dir` is the directory the build runs in, under
/// `root`.
pub(crate) fn assume_new(plan: &mut Plan, files: &[String], dir: &Path, root: &Path) {
    let dir_rel = dir_within(dir, root);
    let is_new = |name: &str| files.iter().any(|file| same_target(file, name, &dir_rel));
    for a in plan.artefacts.iter_mut().chain(&mut plan.prerequisites) {
        let there: Vec<String> =
            a.needs.iter().filter(|n| is_new(n)).map(|n| crate::plan::gaps::absent_prerequisite(n)).collect();
        a.absent.retain(|absent| !there.contains(absent));
    }
}

/// The directory a build runs in, from the repository's root: empty where it is
/// the root or not under it.
fn dir_within(dir: &Path, root: &Path) -> String {
    dir.strip_prefix(root).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Whether this run `--assume-new`s the file `name` names (either spelling —
/// plan-relative or build-directory-relative).
fn assumed_new(repo: &Repo, name: &str) -> bool {
    if repo.assume_new.is_empty() {
        return false;
    }
    let dir_rel = dir_within(&repo.dir, &repo.root);
    repo.assume_new.iter().any(|w| same_target(w, name, &dir_rel))
}

/// The mirror among `needs`, what a file on disk is made from, that this run does
/// not make: it is not there, the plan states its address and no rule for it, and
/// the run was not asked to fetch it. A file made from such a mirror stands
/// rather than be made again from whatever upstream publishes that day.
fn mirror_nothing_makes(repo: &Repo, needs: &[String]) -> Option<String> {
    if repo.refresh_mirrors || repo.rebuilds("imports") {
        return None;
    }
    needs
        .iter()
        .find(|n| {
            mirror_import_for(repo, n).is_some_and(|imp| !imp.states_a_mirror_rule())
                && repo.target(n).is_none()
                && !repo.there(&repo.dir.join(n))
        })
        .cloned()
}

/// Say that `target` stands because `mirror` is missing ([`mirror_nothing_makes`]).
fn report_standing(target: &str, mirror: &str) {
    status!(
        "make: `{target}` stands: it is made from `{mirror}`, which is not there and which no rule of the \
         build makes (`--rebuild mirrors` fetches it)"
    );
}

/// Whether an import module on disk is older than one of its pipeline's
/// inputs — what its rule is made from ([`module_made_from`]), and the term
/// files its steps read — or an input is not there yet, which the module's own
/// build makes. An intermediate that is not there makes no module stale
/// ([`skip_missing_intermediate`]).
fn import_module_is_stale(repo: &Repo, imp: &crate::plan::ImportPlan, name: &str) -> bool {
    let Some(out) = repo.modified(&repo.dir.join(name)) else {
        return true;
    };
    let mut inputs = module_made_from(repo, imp, name, Prerequisites::Normal);
    inputs.extend(crate::plan::gaps::step_term_files(&imp.steps));
    inputs.iter().any(|p| {
        if repo.is_always_made(p) {
            return true;
        }
        let file = repo.target_file(p).unwrap_or_else(|| repo.dir.join(p));
        repo.modified(&file).map_or_else(|| !skip_missing_intermediate(repo, name, p), |t| t > out)
    })
}

/// Whether `name` is a file the import's own pipeline writes on its way to the
/// module: EFO's `imports/uberon_bot.owl`, the ⊥-module the pipeline extracts
/// from the mirror and then filters into `imports/uberon_import.owl`.
fn written_by_pipeline(repo: &Repo, imp: &crate::plan::ImportPlan, name: &str) -> bool {
    Step::flattened(&imp.steps).any(|s| matches!(s, Step::Op(Op::Write { path }) if names_one_file(repo, path, name)))
}

/// Which prerequisites of a rule a question is about.
#[derive(Clone, Copy, PartialEq)]
enum Prerequisites {
    /// Every one: each is there before the rule runs.
    All,
    /// All but the order-only ones: the age of each of these says whether what
    /// the rule makes is out of date.
    Normal,
}

/// What the import module `name` is made from, as its rule names it, in the
/// order the rule names it. A file the module's own pipeline writes
/// ([`written_by_pipeline`]) is part of the module's build rather than an input
/// to it, and stands for what its own rule is made from: EFO's
/// `imports/uberon_import.owl` is made from `imports/uberon_bot.owl`, which the
/// pipeline extracts from `mirror/uberon.owl` and `imports/uberon_terms.txt`, so
/// the module is made from those two and the edit file. A module the plan has no rule
/// for is made from its mirror.
fn module_made_from(repo: &Repo, imp: &crate::plan::ImportPlan, name: &str, which: Prerequisites) -> Vec<String> {
    fn walk(
        repo: &Repo,
        imp: &crate::plan::ImportPlan,
        target: &str,
        which: Prerequisites,
        seen: &mut std::collections::HashSet<String>,
        out: &mut Vec<String>,
    ) {
        let Some(rule) = repo.target(target) else { return };
        let counts = |pre: &&String| which == Prerequisites::All || !rule.order_only.contains(pre);
        for pre in rule.needs.iter().filter(counts) {
            if !seen.insert(pre.clone()) {
                continue;
            }
            if written_by_pipeline(repo, imp, pre) {
                walk(repo, imp, pre, which, seen, out);
            } else {
                out.push(pre.clone());
            }
        }
    }
    if repo.target(name).is_none() {
        return vec![mirror_file(repo.plan, imp)];
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::from([name.to_string()]);
    walk(repo, imp, name, which, &mut seen, &mut out);
    out
}

/// The mirror of `imp`, as a rule names it.
fn mirror_file(plan: &Plan, imp: &crate::plan::ImportPlan) -> String {
    let dir = mirror_dir_of(plan);
    format!("{}/{}.owl", dir.strip_prefix("./").unwrap_or(dir), imp.id)
}

/// The mirror the module of `imp` is cut from, where it is not there and nothing
/// in this run makes it: no rule does ([`has_no_mirror_rule`]),
/// or the run has turned the mirror's rule off ([`rule_pin`]). Where only the fetch is off
/// ([`fetch_pin`]), the mirror has its rule still, and a build that comes to it fails for
/// want of the mirror.
fn mirror_not_there(repo: &Repo, imp: &crate::plan::ImportPlan) -> Option<String> {
    let mirror = mirror_file(repo.plan, imp);
    let unmade = has_no_mirror_rule(repo, imp) || rule_pin(repo, imp).is_some();
    (unmade && !repo.there(&repo.dir.join(&mirror))).then_some(mirror)
}

/// Whether the import module `name` is made as any other target of the plan is,
/// by the rule the plan states for it, and not by its product's pipeline. The
/// pipeline begins with the mirror, so this is so where its first command opens
/// another file ([`crate::plan::ImportPlan::opens`]), and where the mirror is not
/// there and nothing makes it, or any other file the pattern rule of the module needs
/// (`imports/%_import.owl: mirror/%.owl imports/%_terms.txt`). It is so too where the switches
/// of the run select another
/// recipe ([`crate::plan::ImportPlan::by_its_rule`]), and with `IMP` off where the rule
/// stands all the same: its recipe may test the switch, and the pipeline is what it does
/// with the switch on. The rule then says what comes of the module: EFO's
/// `imports/hp_import.owl` is made by a pattern rule, for which there is no such
/// module without `mirror/hp.owl`, and stands where it is on disk; its
/// `imports/pr_import.owl` has a rule of its own that names `mirror/pr.owl`, and
/// fails for want of it.
fn made_by_its_rule(repo: &Repo, imp: &crate::plan::ImportPlan, name: &str) -> Result<bool> {
    let whatever_imp_is = repo.imports_off && !decided_by_imp(repo, name);
    let opens_another = || imp.opens().is_some_and(|file| !names_one_file(repo, file, &mirror_file(repo.plan, imp)));
    if repo.target(name).is_none() || imp.by_its_rule || whatever_imp_is || opens_another() || mirror_not_there(repo, imp).is_some() {
        return Ok(repo.target(name).is_some());
    }
    Ok(repo.missing_for(name)?.is_some_and(|missing| !can_be_had(repo, &missing)))
}

/// Bring the import module `name` into being for a build that reads it, and say
/// whether this call built it.
///
/// An import PRODUCT has no rule of its own: the product's recorded pipeline
/// builds it. A module on disk stands, as any kept (`IMP`) target does; an
/// absent one is built this once — unless the run pinned the imports
/// explicitly, in which case there is nothing to build it from. EFO gitignores
/// `imports/mondo_import.owl`, so on a fresh checkout `build/efo.owl` needs a
/// module nothing has written yet.
///
/// The release's import stages and a target's prerequisite walk both ask this
/// one question, so both give the same answer for an absent module.
fn ensure_import_module(
    repo: &Repo,
    imp: &crate::plan::ImportPlan,
    name: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Result<bool> {
    noting_a_failure(repo, name, visit_import_module(repo, imp, name, seen))
}

fn visit_import_module(
    repo: &Repo,
    imp: &crate::plan::ImportPlan,
    name: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Result<bool> {
    if made_by_its_rule(repo, imp, name)? {
        let before = repo.made_at(name);
        run_target_recipe_inner(repo, name, seen)?;
        return Ok(repo.made_at(name) != before);
    }
    if !seen.insert(name.to_string()) {
        if repo.failed.lock().unwrap().contains(name) {
            return Err(Claimed::failed(name));
        }
        report_circular(repo, name);
        return Ok(false);
    }
    let mut held = match claim(repo, name) {
        Claimed::Held(held) => held,
        Claimed::Built => return Ok(false),
        Claimed::Failed => return Err(Claimed::failed(name)),
        Claimed::Circular(c) => {
            status!("make: {}", c.dropped());
            return Ok(false);
        }
    };
    let made = make_the_claimed_module(repo, imp, name, seen, &mut held);
    held.settle(made)
}

/// Bring the import module `name`, which this builder has claimed as `held`, up to date.
/// Whether it was made again.
fn make_the_claimed_module(
    repo: &Repo,
    imp: &crate::plan::ImportPlan,
    name: &str,
    seen: &mut std::collections::HashSet<String>,
    held: &mut claims::Claim,
) -> Result<bool> {
    // A module the run keeps only because that is the group's default is still
    // the product of its own rule: it is rebuilt when what it is made from is
    // newer than it, as any file target is. EFO fetches one mirror by rule,
    // MONDO's, and the module cut from it follows the mirror; the others follow
    // the mirrors a script put there. A module whose mirror the plan has an
    // address for and no rule stands, and so does one the caller pinned,
    // whatever its age.
    let pin = pinned_by(repo, name).filter(|pin| pin.explicit);
    let refresh = repo.refresh_imports && pin.is_none();
    let follows_its_rule = !refresh
        && pin.is_none()
        && (imp.states_a_mirror_rule() || has_no_mirror_rule(repo, imp));
    // A module the run takes as new is newer than what it is made from, and is left
    // as it is, there or not. What its rule makes it from is brought up to date, as
    // it is for any file. A missing mirror that is an intermediate is left unmade
    // ([`crate::plan::ImportPlan::mirror_intermediate`]), unless it is out of date
    // whenever a run looks at it: it is made then, and the module again from it.
    if assumed_new(repo, name) && !made_again_anyway(repo, name) {
        let looked_at = refresh || follows_its_rule;
        let mirror = repo.dir.join(mirror_file(repo.plan, imp));
        let unmade = mirror_goes(repo, imp) && !mirror_pinned(repo, imp) && !repo.there(&mirror);
        if looked_at {
            let mirror = match unmade {
                true => update_mirror_inputs(repo, imp),
                false => ensure_mirror(repo, imp, repo.refresh_mirrors).map(|_| ()),
            };
            // Whether what it is made from leaves a file is known once that is made.
            if mirror.is_ok() && unmade && mirror_always_made(repo, imp) {
                make_module(repo, imp)?;
                held.succeed();
                return Ok(true);
            }
            let mirror = mirror.with_context(|| format!("building what `{name}` is made from"));
            and_the_rest(repo, mirror, || import_rule_prerequisites(repo, imp, name, seen, false))?;
        }
        held.succeed();
        return Ok(false);
    }
    // Under the build directory, however the caller names it. A release puts a
    // copy of each module it ships under the repository root, and that is
    // another file ([`Repo::target_file`]).
    let present = repo.there(&repo.dir.join(name)) || repo.there(&repo.dir.join(&imp.output));
    if present && refresh {
        if let Some(mirror) = mirror_nothing_makes(repo, &module_made_from(repo, imp, name, Prerequisites::All)) {
            report_standing(name, &mirror);
            held.succeed();
            return Ok(false);
        }
    }
    // A module the plan states by its pipeline alone, and whose mirror is a file
    // that is not there, cannot be cut again.
    if let (true, Some(mirror)) = (present, mirror_not_there(repo, imp)) {
        status!("make: `{name}` stands: it is made from `{mirror}`, which is not there and which nothing makes");
        held.succeed();
        return Ok(false);
    }
    // What the module's rule names is brought up to date before the module is
    // looked at, where it is looked at: a module that stands whatever its age
    // is made from nothing this run. Its mirror is the first of these where a
    // rule makes it: a pin moved to another release leaves the mirror on disk
    // out of date, and the module with it. A run that fetches the mirrors again
    // fetches this one here, and the module is cut again where what came differs
    // from the mirror there was.
    let looked_at = refresh || follows_its_rule || (!present && pin.is_none());
    if looked_at {
        let has_one = (repo.refresh_mirrors || imp.states_a_mirror_rule()) && !mirror_pinned(repo, imp);
        let mirror = match has_one {
            true => ensure_mirror_for(repo, imp, name).with_context(|| format!("building import module `{}`", imp.id)),
            false => Ok(()),
        };
        and_the_rest(repo, mirror, || import_rule_prerequisites(repo, imp, name, seen, false))?;
    }
    // A module on disk is rebuilt when an input of its pipeline — its mirror,
    // a seed — is newer than it, as any target is; only `-B` and `--rebuild
    // imports` rebuild one that is current.
    let anyway = made_again_anyway(repo, name);
    if present && !(looked_at && (anyway || import_module_is_stale(repo, imp, name))) {
        return Ok(false);
    }
    if present && !refresh && !anyway {
        status!("make: `{name}` is kept by default (imports) but older than what it is made from — rebuilding it");
    }
    if let Some(pin) = pin.filter(|_| !present) {
        bail!(
            "`{name}` is an import module pinned by {pin} but is not present. \
             Under {pin} nothing builds it — re-run with {}",
            pin.undone_by()
        );
    }
    if !present && !refresh {
        status!("make: `{name}` is kept by default (imports) but absent — building it from its pipeline this once");
    }
    make_module(repo, imp)?;
    held.succeed();
    Ok(true)
}

/// Make the module of `imp`, whatever is there.
fn make_module(repo: &Repo, imp: &crate::plan::ImportPlan) -> Result<()> {
    let catalog = load_catalog_planned(repo);
    let work = repo.work_dir(&repo.output_dir)?;
    build_one_import(repo, repo.plan, imp, &catalog, &work)
        .with_context(|| format!("building import module `{}`", imp.id))
}

/// Bring up to date what the import module `target` is made from
/// ([`module_made_from`]) and the plan builds by a recipe of its own, before the
/// module is looked at: a seed list the rule is made from is made again when its
/// sources are newer, whether or not the module's pipeline reads that list
/// itself. Another module among them is made as any module is. The module's mirror is its own
/// pipeline's to make, a file the module's own pipeline writes is made by that pipeline, once,
/// and a run that pins the module makes none of this. An intermediate among them
/// that is not there is made only where the module is, which `made_again` says
/// ([`looked_at_before`]).
fn import_rule_prerequisites(
    repo: &Repo,
    imp: &crate::plan::ImportPlan,
    target: &str,
    seen: &mut std::collections::HashSet<String>,
    made_again: bool,
) -> Result<()> {
    if pinned_by(repo, target).is_some_and(|pin| pin.explicit) {
        return Ok(());
    }
    let made_from = module_made_from(repo, imp, target, Prerequisites::All);
    let mut make = |pre: &String| {
        if let Some(module) = import_module_for(repo.plan, pre) {
            let is_it = names_one_file(repo, &module.output, &imp.output);
            return if is_it { Ok(()) } else { ensure_import_module(repo, module, pre, seen).map(|_| ()) };
        }
        if !can_be_had(repo, pre) {
            return Err(cannot_be_had(repo, pre, target));
        }
        let built_by_recipe = repo.target(pre).is_some_and(|a| a.has_a_recipe() && !a.missing_rule);
        if !built_by_recipe || mirror_import_for(repo, pre).is_some() {
            return Ok(());
        }
        run_target_recipe_inner(repo, pre, seen)
            .with_context(|| format!("building prerequisite `{pre}` of `{target}`"))
    };
    if made_again {
        return each_need(repo, &made_from, make);
    }
    let mut before = LookedAtBefore::of(target, &made_from);
    let made = each_need(repo, before.each(repo), |looked| make(looked.need));
    and_the_rest(repo, made, || {
        let needed = before.unmade.into_iter().filter(|pre| !skip_missing_intermediate(repo, target, pre));
        each_need(repo, needed, make)
    })
}

/// Whether `need`, a prerequisite, is there or something makes it. What owlmake
/// makes by its own engines and serves from its own bytes is made, a phony name
/// needs no file, and one the run takes as given (`--assume-new`) counts as there. So does
/// the plan's own file: a run that writes nothing may hold a plan that is in none.
///
/// What the run turned the switch of off is not made, and is there or cannot be had.
fn can_be_had(repo: &Repo, need: &str) -> bool {
    repo.there(&repo.dir.join(need))
        || crate::spec::is_a_plan_file(Path::new(need))
        || (repo.target(need).is_some() && pinned_by(repo, need).is_none_or(|pin| !pin.explicit))
        || repo.plan.is_phony(need)
        || image::is_served(need)
        || patterns::is_product(repo, need)
        || mirror_import_for(repo, need).is_some()
}

/// The error of `need`, which `by` needs and which cannot be had ([`can_be_had`]): it names
/// the switch that leaves the run no rule for it, where one does.
fn cannot_be_had(repo: &Repo, need: &str, by: &str) -> anyhow::Error {
    match pinned_by(repo, need).filter(|pin| pin.explicit && repo.target(need).is_some()) {
        Some(pin) => pin.absent(need).context(format!("what `{by}` needs")),
        None => no_rule(need, by),
    }
}

/// The first of what `a` needs, order-only or not, that is not there and that
/// nothing makes.
fn unmade<'a>(repo: &Repo, a: &'a ArtefactPlan) -> Option<&'a String> {
    a.needs.iter().find(|need| !can_be_had(repo, need))
}

/// Refuse `a` where something it needs is [`unmade`]. Asked when the turn of `a`
/// comes: a recipe that ran before it may have written the file on the way to a
/// target of its own.
fn refuse_without_its_prerequisites(repo: &Repo, a: &ArtefactPlan) -> Result<()> {
    refuse_but_for(repo, a, &[])
}

/// Refuse `a` where something it needs is [`unmade`] that is none of `on_the_way`: the files on
/// the way to it, which one that is up to date does without.
fn refuse_but_for(repo: &Repo, a: &ArtefactPlan, on_the_way: &[&String]) -> Result<()> {
    match a.needs.iter().find(|need| !on_the_way.contains(need) && !can_be_had(repo, need)) {
        Some(need) => Err(cannot_be_had(repo, need, &a.target)),
        None => Ok(()),
    }
}

/// Build `target` by its recipe, once per run. A build that fails is recorded
/// as failed (`Repo::failed`), so a later path that reaches the target is told
/// it failed rather than finding it built. One left half made fails the first
/// that comes to it alone ([`claims::leave_half_made`]).
fn run_target_recipe_inner(
    repo: &Repo,
    target: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Result<()> {
    let made = visit_target_recipe(repo, target, seen);
    let Some(fails_with_it) = repo.claims.fails_with(target) else { return noting_a_failure(repo, target, made) };
    match (made, fails_with_it == claims::asking_for(repo, target)) {
        (Ok(()), true) => Err(Claimed::failed(target)),
        (Err(e), false) => {
            status!("make: *** [{target}] {e:#}");
            Ok(())
        }
        (made, _) => made,
    }
}

fn visit_target_recipe(
    repo: &Repo,
    target: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Result<()> {
    // Per-run, not per-entry-point: see `Repo::built`. `seen` still guards the
    // local recursion, but the run-wide set is what makes a target's recipe run
    // once however many callers reach it.
    // An import module is built by its own pipeline, whichever path reaches it,
    // while there is a mirror for the pipeline to begin with.
    if let Some(imp) = import_module_for(repo.plan, target) {
        if !made_by_its_rule(repo, imp, target)? {
            return ensure_import_module(repo, imp, target, seen).map(|_| ());
        }
    }
    if !seen.insert(target.to_string()) {
        // Under `-k` a target that failed may be needed again by one made after it.
        if repo.failed.lock().unwrap().contains(target) {
            return Err(Claimed::failed(target));
        }
        report_circular(repo, target);
        return Ok(());
    }
    // A target whose build waits for this one is circular: it is not waited
    // for, and the target it is asked for goes on without it.
    let mut held = match claim(repo, target) {
        Claimed::Held(held) => held,
        Claimed::Built => return Ok(()),
        Claimed::Failed => return Err(Claimed::failed(target)),
        Claimed::Circular(c) => {
            status!("make: {}", c.dropped());
            return Ok(());
        }
    };
    // Visited is settled, whatever comes of it: a target that failed is recorded
    // failed, and the next path that reaches it is told so rather than trying it
    // again.
    held.succeed();
    held.settle(make_what_is_claimed(repo, target, seen))
}

/// Make `target`, which this builder has claimed, by its rule or each of its rules.
fn make_what_is_claimed(
    repo: &Repo,
    target: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Result<()> {
    let a = repo.target(target).ok_or_else(|| {
        anyhow::anyhow!(
            "no rule to make target `{target}`: the plan defines no such target. \
             A target the build makes is an entry under `targets:` in {}",
            crate::spec::PLAN_FILE
        )
    })?;
    // A switch the run turned off — `MIR=false`, `IMP=false`, `BRI=false` —
    // deletes the rules of its group, so the files of that group on disk are
    // final.
    //
    // DECIDED HERE, before the prerequisite walk below — not after it. A pinned
    // target still drags its whole prerequisite closure if the pin is checked
    // late, and for UBERON that closure is `mirror/merged.owl` and the fifteen
    // upstream mirrors under it: `om make IMP=false MIR=false all_assets`
    // downloaded 124 MB of `pr_slim.owl` before ever reaching a pin that would
    // have said "pinned". A release decides it in the same place ([`Release::file`]).
    //
    // The file need NOT already exist. Under `MIR=false` GNU make has no rule for
    // an absent mirror and stops with "No rule to make target"; downloading it
    // instead is a silent substitution of a different input (P5), and it is how a
    // `MIR=false` run came to overwrite pinned copies with today's upstream.
    if let Some(pin) = kept_by(repo, target, a) {
        if repo.there(&repo.dir.join(target)) {
            status!("make: `{target}` {}", pin.kept());
            repo.claims.leave(target);
            return Ok(());
        }
        if pin.explicit {
            return Err(pin.absent(target));
        }
        // Kept only by the group's DEFAULT, and absent. The default pins the
        // content of a file that exists; a target nothing committed (EFO
        // gitignores `imports/mondo_import.owl`) has no content to pin, and
        // refusing it would leave every fresh clone — CI first among them —
        // unable to build at all. Said out loud, so the run reads as what it
        // did; an explicit `{flag}=false` still refuses above.
        status!(
            "make: `{target}` is {} but absent — building it this once",
            pin.kept()
        );
    }

    // A target the build has no rule for is looked at no further, nor is one that the recipe
    // of another has made in this run.
    if !repo.has_rule(target)? {
        return Ok(());
    }
    if let Some(ran) = repo.claims.ran_for_another(target) {
        return made_with_another(target, ran);
    }

    // A file made from a mirror this run does not make stands, before anything
    // else it is made from is looked at.
    if repo.is_file(&repo.dir.join(target)) {
        if let Some(mirror) = mirror_nothing_makes(repo, &a.needs) {
            report_standing(target, &mirror);
            repo.claims.leave(target);
            return Ok(());
        }
    }

    match a.rules() {
        Some(rules) => make_by_each_rule(repo, target, &rules, seen),
        None => make_by_a_rule(repo, target, a, seen),
    }
}

/// Make `target` by each of its `rules` ([`ArtefactPlan::rules`]), in order: what one of
/// them needs is looked at once the one before it has run, and its steps run where the
/// target, as it was before any of them ran, is out of date by that rule. The first that
/// fails ends it; under `-k` the others are run, and the target has failed, or is left half
/// made where the first of its rules did not fail ([`claims::leave_half_made`]).
fn make_by_each_rule(
    repo: &Repo,
    target: &str,
    rules: &[ArtefactPlan],
    seen: &mut std::collections::HashSet<String>,
) -> Result<()> {
    let _making = repo.builds().then(|| repo.begin_making(target, &repo.dir.join(target))).transpose()?;
    repo.claims.begin_its_rules(target, repo.made_at(target));
    let mut outcome = Ok(());
    for (at, rule) in rules.iter().enumerate() {
        match (make_by_a_rule(repo, target, rule, seen), &outcome) {
            (Ok(()), _) => continue,
            (failed, Ok(())) => {
                outcome = failed;
                if at > 0 && repo.keep_going {
                    claims::leave_half_made(repo, target);
                }
            }
            (Err(e), Err(_)) => status!("make: *** [{target}] {e:#}"),
        }
        if !repo.keep_going {
            break;
        }
    }
    repo.claims.end_its_rules(target);
    outcome
}

/// Make `target` by the rule `a`: bring what it needs up to date, and run its steps
/// where the target is out of date.
fn make_by_a_rule(
    repo: &Repo,
    target: &str,
    a: &ArtefactPlan,
    seen: &mut std::collections::HashSet<String>,
) -> Result<()> {
    // An AGGREGATE target — prerequisites plus nothing but bookkeeping (EFO's
    // `qc: sparql_test all_reports label_synonym_dup_check check_mondo_obsoletes`,
    // a `test:` roll-up and its `echo "Finished…"`) — says of each member whether it
    // passed, and at its end how many did not. As with every target, the first that
    // fails ends the run, and `-k` goes on: with it a roll-up runs all its checks.
    let aggregate = !a.needs.is_empty()
        && a.steps.iter().all(|s| {
            crate::odk::robot::prints_alone(s) || matches!(s, Step::File(op) if matches!(op, recipe::FileOp::Print { .. }))
        });

    // What the target needs is brought up to date in the order it lists it: a target of
    // the plan (a phony one like `sparql_test`, or a file), and what owlmake makes by its
    // own engines, which carries no rule of the plan: an import module, a pattern product
    // and a mirror. A source file is left for the steps to consume.
    //
    // With more than one job they are made side by side: each is a job of its own, and
    // what two of them share is built once, by whichever claims it first, while the
    // other waits.
    //
    // What is looked at first is made first, and the missing intermediates among them
    // only if the target is made again.
    let before = repo.made_at(target);
    let mut looked_at = LookedAtBefore::of(target, &a.needs);
    let make = |Looked { need: pre, by, needed }: Looked, seen: &mut std::collections::HashSet<String>| -> Result<()> {
        if repo.target(pre).is_some() {
            needed_by(by, run_target_recipe_inner(repo, pre, seen))?;
        } else if let Some(imp) = import_module_for(repo.plan, pre) {
            ensure_import_module(repo, imp, pre, seen)?;
        } else if patterns::is_product(repo, pre) {
            patterns::ensure_product(repo, pre)
                .with_context(|| format!("building prerequisite `{pre}` of `{target}`"))?;
        } else {
            // Whether a file with no rule has one after all is looked up in its folder.
            repo.read_folder_of(pre);
        }
        // `imports/<id>_import.owl: mirror/<id>.owl` is what an import rule looks like,
        // and the import's own `source` and `mirror_steps` ARE that mirror.
        if let Some(imp) = mirror_import_for(repo, pre) {
            let made = match needed && repo.target(pre).is_none() {
                true => ensure_mirror(repo, imp, repo.refresh_mirrors).map(|_| ()),
                false => ensure_mirror_for(repo, imp, target),
            };
            made.with_context(|| format!("building prerequisite `{pre}` of `{target}`"))?;
        }
        // A file nothing makes fails the target where it stands among the prerequisites,
        // so what stands after it is not made: EFO's `imports/hancestro_import.owl` needs
        // `mirror/hancestro.owl` and then its term list, and without the mirror neither
        // is written. One before it may have left the file.
        if !can_be_had(repo, pre) {
            return Err(cannot_be_had(repo, pre, by));
        }
        Ok(())
    };
    // A roll-up says of each of its checks whether it passed.
    let says = |pre: &String| aggregate && repo.target(pre).is_some();
    let mut failures: Vec<(String, anyhow::Error)> = Vec::new();
    let mut on_the_way = OnTheWay::to(&a.needs);
    on_the_way.look(repo);
    type ToBuild<'t, 'r> = &'t mut dyn Iterator<Item = Looked<'r>>;
    let mut make_each = |next: ToBuild, seen: &mut std::collections::HashSet<String>, failures: &mut Vec<(String, anyhow::Error)>| {
        // One job looks at each once those before it are made, and several at all of them.
        let to_build: Vec<Looked> = if repo.jobs > 1 { (&mut *next).collect() } else { Vec::new() };
        if to_build.len() > 1 {
            let graph = schedule::Graph {
                names: to_build.iter().map(|looked| looked.need.to_string()).collect(),
                deps: vec![Vec::new(); to_build.len()],
            };
            let job = |i: usize| -> Result<()> {
                let pre = to_build[i].need;
                // Already built via another path: it ran, and reporting it twice
                // would be a lie about how much work this target did. One that failed
                // there fails this target too.
                if says(pre) && memo_has(repo, pre) && !failed_has(repo, pre) {
                    status!("[ ok ] {pre} (already run)");
                    return Ok(());
                }
                let mut seen = std::collections::HashSet::new();
                let r = make(to_build[i], &mut seen);
                if says(pre) {
                    match &r {
                        Ok(()) => status!("[PASS] {pre}"),
                        Err(e) => status!("[FAIL] {pre}: {e:#}"),
                    }
                }
                r
            };
            let outcomes = schedule::run(&graph, repo.jobs, repo.keep_going, &repo.ended, &job);
            let mut not_started = None;
            for (i, outcome) in outcomes.into_iter().enumerate() {
                let pre = to_build[i].need;
                seen.insert(pre.clone());
                match outcome {
                    schedule::Outcome::Failed(e) => failures.push((pre.clone(), e)),
                    schedule::Outcome::Unstarted => not_started = not_started.or(Some(pre)),
                    schedule::Outcome::Done => {}
                }
            }
            // What failed is another builder's to say, where it is none of these.
            if let (Some(pre), true) = (not_started, failures.is_empty()) {
                failures.push((pre.clone(), schedule::NotStarted.into()));
            }
            return;
        }
        let mut to_build = to_build.into_iter().chain(next);
        while repo.keep_going || failures.is_empty() {
            let Some(looked) = to_build.next() else { break };
            let pre = looked.need;
            // Already visited via another path: it ran, and reporting it twice
            // would be a lie about how much work this target did. One that failed
            // there fails this target too.
            if says(pre) && seen.contains(pre) && !failed_has(repo, pre) {
                if repo.builds() {
                    status!("[ ok ] {pre} (already run)");
                }
                continue;
            }
            on_the_way.look(repo);
            match make(looked, seen) {
                Ok(()) if says(pre) && repo.builds() => status!("[PASS] {pre}"),
                Ok(()) => {}
                Err(e) => {
                    if says(pre) {
                        status!("[FAIL] {pre}: {e:#}");
                    }
                    failures.push((pre.clone(), e));
                }
            }
        }
    };
    make_each(&mut looked_at.each(repo), seen, &mut failures);
    let unmade_intermediates = looked_at.unmade;
    // A missing intermediate is left unmade only while the target that needs it
    // is otherwise up to date. Once the target is to be made again, every
    // intermediate it depends on is made first: EFO's committed
    // `qc/diff_efo.owl_entities.txt` is made again from a newer
    // `qc/current_efo.owl_entities.txt`, and reads `qc/latest_efo.owl_entities.txt`,
    // which depends on nothing and so never made the diff out of date itself.
    //
    // What one is made from is up to date by now, and it is by those files that
    // the target may be out of date: it is then made again whatever age the
    // intermediate made from them turns out to have.
    //
    // The target is as old as it was when its turn came, whatever a prerequisite wrote
    // under its name on the way.
    let is_out_of_date = || {
        let dating = unmade_intermediates.iter().filter(|pre| !a.order_only.contains(pre));
        remade(repo, target, a, before) || dating.into_iter().any(|pre| !skip_missing_intermediate(repo, target, pre))
    };
    let mut out_of_date = false;
    if failures.is_empty() || repo.keep_going {
        out_of_date = is_out_of_date();
        if out_of_date {
            let mut needed = unmade_intermediates.iter().map(|need| Looked { need, by: target, needed: true });
            make_each(&mut needed, seen, &mut failures);
        }
    }
    // The target is not made: without `-k` the first prerequisite that fails ends the
    // run, and with it the others are made for whatever else needs them.
    if !failures.is_empty() && !(aggregate && repo.keep_going) {
        return Err(failures.remove(0).1);
    }
    if !failures.is_empty() {
        let names: Vec<&str> = failures.iter().map(|(n, _)| n.as_str()).collect();
        status!("─────────────────────────────────────────────");
        bail!(
            "`{target}`: {} of {} check(s) failed: {}",
            failures.len(),
            a.needs.len(),
            names.join(", ")
        );
    }
    // A prerequisite that neither exists nor has a rule refuses the target
    // BEFORE its recipe runs — running it anyway would litter the recipe's
    // redirect and staging files on a build that can only fail. ECTO's
    // `old_modules/%.omn` needs `syns.json`, which is absent and has no rule:
    // the target fails here, with the missing file named, and writes nothing.
    refuse_but_for(repo, a, if out_of_date { &[] } else { &unmade_intermediates })?;

    let made = run_own_steps(repo, target, a, out_of_date);
    if !a.has_a_recipe() && a.made_by.is_none() && !repo.plan.is_phony(target) {
        repo.keep_the_age_of(target, before);
    }
    made
}

/// Run the steps of `target` alone, its prerequisites being made: the part of
/// its rule that runs after them. A target the run reaches as what it needs
/// followed by its steps (`prepare_release`, a repository's own `all`) has those
/// prerequisites built where they stand in the run, so its steps are all that is
/// left of it, and they run once, as any target's do.
pub fn run_target_steps(repo: &OdkRepo, plan: &Plan, target: &str, opts: &ExecOpts) -> Result<()> {
    let repo = started(repo, plan, opts)?;
    let mut held = match claim(&repo, target) {
        Claimed::Held(held) => held,
        Claimed::Built => return Ok(()),
        Claimed::Failed => return Err(Claimed::failed(target)),
        Claimed::Circular(c) => {
            status!("make: {}", c.dropped());
            return Ok(());
        }
    };
    held.succeed();
    let a = repo.target(target).ok_or_else(|| {
        anyhow::anyhow!(
            "no rule to make target `{target}`: the plan defines no such target. \
             A target the build makes is an entry under `targets:` in {}",
            crate::spec::PLAN_FILE
        )
    })?;
    noting_a_failure(&repo, target, run_own_steps(&repo, target, a, false))
}

/// Whether `target` is made again, once what it needs is up to date: a phony
/// target, one `-B` or a rebuild of its group forces, a file target that does
/// not exist, one that needs a target that is no file, and one older than a
/// prerequisite that exists or is assumed new. The age of an order-only
/// prerequisite says nothing. `made` is when it was last made ([`Repo::made_at`]).
fn remade(repo: &Repo, target: &str, a: &ArtefactPlan, made: Option<std::time::SystemTime>) -> bool {
    if made_again_anyway(repo, target) || repo.is_always_made(target) {
        return true;
    }
    let Some(made) = made else { return true };
    a.always
        || repo.needs_what_is_no_file(a)
        || a.needs
            .iter()
            .any(|pre| !a.order_only.contains(pre) && newer_than(repo, pre, made))
}

/// What comes of `target` where the one run of the recipe that makes it with others `ran` for
/// another of them. The target is made then, whether or not the recipe wrote its file.
fn made_with_another(target: &str, ran: claims::ForAnother) -> Result<()> {
    ran.map_err(|by| {
        anyhow::anyhow!("one run of a recipe makes `{target}` with `{by}`, and it failed for `{by}` earlier in this run")
    })
}

/// What a target's rule does once its prerequisites are made: leave a file
/// target that is up to date, refuse a step owlmake cannot perform, and
/// otherwise run its steps. `out_of_date` says that the target is to be made
/// again whatever its file and theirs say of each other.
fn run_own_steps(repo: &Repo, target: &str, a: &ArtefactPlan, out_of_date: bool) -> Result<()> {
    let with_it = repo.made_at_once_with(target)?;
    if let Some(ran) = (!with_it.is_empty()).then(|| repo.claims.ran_for_another(target)).flatten() {
        return made_with_another(target, ran);
    }
    // The up-to-date rule, on the step-replay path. The artefact loop uses
    // `is_up_to_date` and the prerequisite walk uses `prereq_is_newer`; without the
    // same check here a replayed target runs its recipe unconditionally, and a
    // repo's own CI invocation (`om make test IMP=false PAT=false MIR=false`)
    // rebuilds the entire release path on every QC run.
    //
    // A phony target is always out of date; any other is skipped when it exists
    // and is newer than every prerequisite that is itself a file.
    // `-B`/`--always-make` overrides that ([`remade`]).
    let has_a_recipe = a.has_a_recipe() || a.made_by.is_some();
    if has_a_recipe && !out_of_date && !remade(repo, target, a, repo.made_at(target)) {
        status!("make: `{target}` is up to date");
        repo.claims.leave(target);
        return Ok(());
    }
    // Several jobs may come to two of the targets one run makes at once. The recipe runs for
    // the one that one job comes to first, as far as that is out of date.
    if repo.jobs > 1 && !with_it.is_empty() {
        let place = repo.comes_to(target);
        let mut before: Vec<(usize, &String)> =
            with_it.iter().filter_map(|other| Some((repo.comes_to(other)?, other))).collect();
        before.retain(|(at, _)| place.is_none_or(|place| *at < place));
        before.sort_unstable();
        for (_, other) in before {
            // What came of it is said to whatever needs it, and here only what came of a
            // recipe that ran.
            let _ = run_target_recipe_inner(repo, other, &mut Default::default());
            if let Some(ran) = repo.claims.ran_for_another(target) {
                return made_with_another(target, ran);
            }
        }
    }
    let mut for_all = None;
    if !with_it.is_empty() {
        match repo.claims.run_for_all(std::iter::once(target.to_string()).chain(with_it).collect()) {
            Ok(run) => for_all = Some(run),
            Err(ran) => return made_with_another(target, ran),
        }
    }
    let a = repo.stating_the_steps_of(a);

    // A step owlmake cannot perform is known before anything runs: say so with
    // the gaps the plan has. (The release path refuses the same way, via
    // `Plan::blocking_gaps`.) A file that is there and up to date needs none of
    // its steps.
    if !a.gaps.is_empty() {
        bail!(
            "cannot run target `{target}`: {}",
            a.gaps.join("; ")
        );
    }

    // Run this target's own steps (a no-op for pure aggregate targets that only
    // declare prerequisites). The steps were expanded at ingest — `$@`/`$<`/`$^`
    // and any `$(eval)` are already resolved — so running them needs no further
    // variable expansion; what a command of theirs prints is put in when the
    // target's capture step has run (`steps_with_captures`).
    if a.has_a_recipe() {
        repo.ended.refuse()?;
        if repo.builds() {
            status!("make: running target `{target}`");
        }
        for (_, _, text) in crate::spec::step_texts(&a.steps) {
            repo.as_the_launcher_is_planned(&text).with_context(|| format!("running target `{target}`"))?;
        }
        let catalog = load_catalog_planned(repo);
        let work = repo.work_dir(&repo.dir)?;
        let out = repo.dir.join(&a.target);
        run_artefact(repo, a, &catalog, &work, &repo.dir, &out)
            .with_context(|| format!("running target `{target}`"))?;
        for_all.iter_mut().for_each(claims::RunForAll::succeed);
    } else if a.needs.is_empty() {
        // A plan may legitimately name an empty target, but it must SAY so: a
        // silent success here is indistinguishable from a check that ran.
        status!("make: target `{target}` has nothing to do (no recipe, no prerequisites)");
    }
    Ok(())
}

/// The ontology IRI and version IRI to stamp on the merged import module.
///
/// A plan may name the IRI outright (`merged_import_iri`): EFO's modules live
/// under `http://www.ebi.ac.uk/efo/imports/` while its plan carries the OBO PURL
/// as `ontology_iri`. Otherwise it is derived from `ontology_iri` and the
/// module's path — the path of the *document*: without the compression suffix a
/// gzipped module carries, and relative to the ontology directory even when the
/// plan spells it from the repository root.
fn merged_import_iris(
    ontology_iri: &str,
    version: &str,
    explicit: Option<&str>,
    rel: &str,
    dir_rel: &str,
) -> (String, String) {
    let ontbase = ontology_iri.strip_suffix(".owl").unwrap_or(ontology_iri);
    let doc = rel.strip_suffix(".gz").unwrap_or(rel);
    let doc = if dir_rel.is_empty() { doc } else { doc.strip_prefix(&format!("{dir_rel}/")).unwrap_or(doc) };
    let iri = explicit.map(str::to_string).unwrap_or_else(|| format!("{ontbase}/{doc}"));
    let ver = format!("{ontbase}/releases/{version}/{doc}");
    (iri, ver)
}

/// The module of the import `id` that the repository holds in `import_dir`, plain
/// or gzipped.
fn cached_module(import_dir: &Path, id: &str) -> Option<PathBuf> {
    [format!("{id}_import.owl"), format!("{id}_import.owl.gz")].into_iter().map(|f| import_dir.join(f)).find(|c| c.exists())
}

/// Make the one module every import of the build is in, unless the run takes it as
/// new. It is then left as it is, there or not, and what it is made from is brought up
/// to date, as it is for any file. A run that pins the imports makes none of that, and
/// keeps the module there is; without one, and without the run taking it as new, it
/// fails, since the switch turned off what would make it.
fn ensure_merged_import(repo: &Repo, plan: &Plan, refresh_mirrors: bool) -> Result<()> {
    let merged = merged_import_of(plan);
    let new = assumed_new(repo, merged);
    if repo.imports_pinned && !plan.imports.is_empty() && decided_by_imp(repo, merged) {
        let pin = Pin::of(repo.plan, "imports", true);
        if !new && !repo.there(&repo.dir.join(merged)) {
            return Err(pin.absent(merged));
        }
        status!("make: `{merged}` {}", if new { "is taken as new".to_string() } else { pin.kept() });
        return Ok(());
    }
    if !new || made_again_anyway(repo, merged) {
        return build_imports_fresh(repo, plan, refresh_mirrors);
    }
    merged_import_inputs(repo, plan, &import_products(plan), refresh_mirrors)
        .with_context(|| format!("building what `{merged}` is made from"))?;
    status!("make: `{merged}` is taken as new");
    Ok(())
}

/// The one module every import of the build is in, where imports are merged.
fn merged_import_of(plan: &Plan) -> &str {
    plan.merged_import.as_deref().unwrap_or("imports/merged_import.owl")
}

/// The import products, as the plan recorded them (`ImportPlan::product`): the
/// repository's import-group configuration is an input of the plan and not of a build.
fn import_products(plan: &Plan) -> Vec<crate::odk::ImportProduct> {
    plan.imports.iter().filter_map(|i| i.product.clone()).collect()
}

/// Bring up to date what the merged import is made from, and name it: the mirror of
/// each of `products`, or the module the repository holds of one nothing fetches, and
/// the term list of each import.
fn merged_import_inputs(
    repo: &Repo,
    plan: &Plan,
    products: &[crate::odk::ImportProduct],
    refresh_mirrors: bool,
) -> Result<(Vec<PathBuf>, Vec<String>)> {
    let import_dir = repo.dir.join("imports");
    let mut inputs = Vec::new();
    for product in products {
        let custom = product.mirror_type.as_deref() == Some("custom");
        if let Some(module) = custom.then(|| cached_module(&import_dir, &product.id)).flatten() {
            inputs.push(module);
        } else if let Some(imp) = plan.imports.iter().find(|i| i.id == product.id) {
            inputs.push(ensure_mirror(repo, imp, refresh_mirrors)?);
        }
    }
    let mut term_files = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for imp in &plan.imports {
        for file in imp.seed_term_files() {
            seed_list(repo, plan, imp, &file, &mut seen)?;
            term_files.push(file);
        }
    }
    Ok((inputs, term_files))
}

/// Rebuild `imports/merged_import.owl` from upstream: download each product's
/// mirror, reduce make-base/base-iris products to their base module, merge, drop
/// excluded IRIs, then extract a ⊥-locality module over the seed signature
/// (the committed `imports/*_terms.txt` plus the edit ontology's own signature).
/// Mirrors are cached under `mirror/`.
fn build_imports_fresh(repo: &Repo, plan: &Plan, refresh_mirrors: bool) -> Result<()> {
    let made = make_imports_fresh(repo, plan, refresh_mirrors);
    passed_over(repo, merged_import_of(plan), made)
}

fn make_imports_fresh(repo: &Repo, plan: &Plan, refresh_mirrors: bool) -> Result<()> {
    use crate::extract::{self, Method};

    // The module is synthesized from the plan's import products. A plan that
    // lists none has no module: there is nothing to mirror, nothing to extract
    // from, and no file under `imports/` for any target to read.
    if plan.imports.is_empty() {
        return Ok(());
    }
    // It is stamped with the release version.
    refuse_without_a_version(repo, merged_import_of(plan))?;

    // The plan's `$(MIRRORDIR)` when the repo sets one; the conventional
    // `mirror/` otherwise.
    let mirror_dir = {
        let d = repo.var("MIRRORDIR");
        repo.dir.join(if d.is_empty() { "mirror" } else { d })
    };
    let import_dir = repo.dir.join("imports");
    if repo.builds() {
        std::fs::create_dir_all(&mirror_dir)?;
        std::fs::create_dir_all(&import_dir)?;
    }
    let obobase = {
        let b = repo.var("OBOBASE");
        if b.is_empty() { "http://purl.obolibrary.org/obo".to_string() } else { b.to_string() }
    };

    let products = import_products(plan);

    if !repo.builds() {
        return dry_run::say_merged_import(repo, plan, &products, refresh_mirrors);
    }

    let mut merged = empty_model();
    let mut held = Held::default();
    // Classes declared by cached custom modules; joined to the seed below.
    let mut cached_seed: std::collections::HashSet<String> = std::collections::HashSet::new();
    for p in &products {
        // Custom mirrors have no plain download URL — the project supplies a
        // `mirror-<id>` recipe instead. A cached import module short-circuits it,
        // which matters because the project script that would rebuild it is
        // exactly what owlmake cannot synthesize; otherwise run that recipe (with
        // `$(ROBOT)` resolving to the owlmake binary) to produce
        // mirror/<id>.owl, then process it like any other mirror.
        if p.mirror_type.as_deref() == Some("custom") {
            // The module may be committed gzipped (`<id>_import.owl.gz`: EFO's PR
            // module is over GitHub's file-size limit as plain RDF/XML), and
            // `io::load` reads either form. Missing the `.gz` here silently fell
            // through to the raw mirror, skipping the custom recipe's own steps
            // (PR's `rename-terms`/`remove-terms`) for the merged import.
            if let Some(cached) = cached_module(&import_dir, &p.id) {
                status!("import: {} (custom) — using cached {}", p.id, cached.display());
                // The recipe that wrote this module already chose its contents,
                // and the ⊥-extraction below must not shrink that choice. It
                // would: the seed is the recipe's `*_terms.txt`, and a class the
                // recipe's OWN extraction kept only because an axiom tied it to a
                // seed term can have lost that axiom to a later recipe step.
                // EFO's MONDO module keeps 1,077 gene-defined disease subtypes
                // (`retinitis pigmentosa 59 ≡ retinitis pigmentosa ⊓ ∃ has
                // material basis in.HGNC:20603`) because BOT locality keeps an
                // equivalence that mentions a seed, then strips the HGNC IRIs —
                // leaving plain subclasses that a second BOT pass over the same
                // seed drops. Seeding every class the module declares keeps the
                // merged import a superset of what the recipe produced.
                let other = crate::io::load(&cached)?;
                let before = cached_seed.len();
                for ac in other.ont.iter() {
                    if let horned_owl::model::Component::DeclareClass(d) = &ac.component {
                        cached_seed.insert(d.0 .0.as_ref().to_string());
                    }
                }
                status!(
                    "import: {} (custom) — seeding its {} declared classes",
                    p.id,
                    cached_seed.len() - before
                );
                merge_loaded_into(&mut merged, &mut held, &other);
                continue;
            }
        }
        // One mirror builder for every path: `ensure_mirror` runs the import's own
        // `source` + `mirror_steps`, which is what a mirror IS.
        let imp = plan
            .imports
            .iter()
            .find(|i| i.id == p.id)
            .ok_or_else(|| anyhow::anyhow!("import product `{}` has no plan entry", p.id))?;
        let dest = ensure_mirror(repo, imp, refresh_mirrors)?;
        let mut m = crate::io::load(&dest)?;
        // Base extraction (`remove --axioms external --base-iri …`) happens at
        // mirror time for `make_base` products ONLY, which is what each source's
        // own `mirror-<id>` rule asks for: a `make_base` source (e.g. PR's slim,
        // STATO) is reduced to its base, while a source that is already a
        // `-base.owl` (go-base, uberon-base, …) is fetched and converted
        // verbatim. Stripping external axioms from an already-base file drops the
        // cross-ontology bridge axioms it legitimately keeps (e.g.
        // `SubClassOf(GO_x, ∃RO.CHEBI_y)`), which then fail to pull those external
        // terms into the ⊥-module — so gate on `make_base`, not on `base_iris`
        // (which non-`make_base` imports like `go` also set, purely as metadata).
        if p.make_base {
            let bases: Vec<String> = if p.base_iris.is_empty() {
                vec![format!("{obobase}/{}_", p.id.to_uppercase())]
            } else {
                p.base_iris.clone()
            };
            m = crate::cmd::remove::remove(m, &[], &[], &[], &["external".into()], &bases)?;
        }
        merge_model_into(&mut merged, &mut held, &m);
    }

    // Seed: committed *_terms.txt plus the edit ontology's signature.
    let mut seed = import_seed(repo, plan)?;
    seed.extend(cached_seed);
    status!("import: extracting ⊥-module over {} seed terms", seed.len());
    // Honour the plan's `slme_individuals` policy (`extract --individuals`).
    // ECTO sets `exclude`, so imported individuals — and any now-degenerate
    // Same/DifferentIndividuals axioms left when their peers fall outside the
    // module — are dropped rather than emitted as invalid single-arg axioms.
    let mut opts = extract::ExtractOptions::default();
    if let Some(spec) = &plan.slme_individuals {
        match extract::Individuals::parse(spec) {
            Some(ind) => opts.individuals = ind,
            None => status!("import: warning: unknown slme_individuals `{spec}`, using include"),
        }
    }
    let mut module = extract::extract_with(&merged, &seed, Method::Bot, &opts)?;
    drop(merged);

    // Drop excluded IRIs (the plan's `exclude_iri_patterns`, e.g. `<…/GOCHE_*>`)
    // from the MODULE, which is where the ODK recipe runs its `remove` chain
    // (`merge … extract … $(foreach x,$(EXCLUDE_IRIS),remove --select "$(x)")`).
    // Removing from the merged mirror instead — six million axioms for EFO,
    // one structure-preserving pass per pattern — took nine minutes for sixteen
    // patterns; on the module it is a few seconds.
    module = drop_excluded(module, plan)?;

    // The merged-import rule post-processes the ⊥-module before writing it:
    //
    // 1. `remove --term <ANNOTATION_PROPERTIES> --term-file <seed> --select
    //    complement --select annotation-properties` — strip every annotation
    //    property NOT in the keep set (the four configured `ANNOTATION_PROPERTIES`
    //    plus every seed term). Import-only properties (`created_by`,
    //    `hasAlternativeId`, …) are not declared in the edit/components, so they
    //    are absent from the seed and get removed here — otherwise they leak onto
    //    imported GO/UBERON/PR terms downstream. Properties the edit *does* declare
    //    (hasDbXref, the synonym properties, comment) are in the seed and stay.
    let mut keep: std::collections::HashSet<String> =
        ["rdfs:label", "IAO:0000115", "oboInOwl:is_metadata_tag", "OMO:0002000"]
            .iter()
            .map(|s| crate::cmd::babelon::expand_curie(s))
            .collect();
    keep.extend(seed.iter().cloned());
    module = strip_import_annotation_properties(module, &keep);
    // 2. `normalize --subset-decls true --synonym-decls true`.
    module = crate::cmd::normalize::normalize_with(
        module,
        &crate::cmd::normalize::NormalizeOptions {
            subset_decls: true,
            synonym_decls: true,
            ..Default::default()
        },
    )?;
    // 3. `repair --merge-axiom-annotations true` — and nothing else: given the
    //    merge to make, repair migrates no reference.
    module = crate::cmd::repair::repair_with(
        module,
        &crate::cmd::repair::RepairOptions::from_switches(None, Some(true)),
    );

    // The plan NAMES the merged import; `imports/merged_import.owl` is only the
    // conventional spelling. A repo that sets `$(IMPORTDIR)` or renames the product
    // keeps its module somewhere else, and writing to the default would leave that
    // one stale.
    let rel = merged_import_of(plan);
    let out = repo.dir.join(rel);
    let dir_rel = repo
        .dir
        .strip_prefix(&repo.root)
        .ok()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (mi_iri, mi_ver) =
        merged_import_iris(&plan.ontology_iri, &plan.version, plan.merged_import_iri.as_deref(), rel, &dir_rel);
    let annos =
        vec!["http://www.w3.org/2002/07/owl#versionInfo".to_string(), plan.version.clone()];
    let mut module =
        crate::cmd::annotate::annotate(module, Some(&mi_iri), Some(&mi_ver), &annos, &[], false)?;
    // `extract` builds a NEW ontology whose document format declares nothing — the
    // rule `extract::run` applies on the CLI path has to be applied on this
    // synthesized one too, or the module keeps the merged mirror's prefix map and
    // abbreviates every OBO IRI (`obo:CHEBI_10545`) an extracted module spells out
    // in full. Such a module opens with `:` bound to the ontology IRI plus
    // owl/rdf/xml/xsd/rdfs, and nothing else.
    module.new_document_format();
    module.prefixes = crate::io::robot_ofn_prefixes(&module);
    if let Some(shards_rel) = plan.merged_import_shards.as_deref() {
        return write_sharded_merged_import(repo, plan, module, &out, &dir_rel, shards_rel, &mi_iri);
    }
    crate::io::save_as(&mut module, &out, crate::io::Format::Functional)?;
    status!("import: wrote {} ({} components)", out.display(), module.ont.iter().count());
    Ok(())
}

/// Default cap on a shard file, in bytes of functional syntax: above it the
/// shard is split on its local ids (see [`write_sharded_merged_import`]).
/// `merged_import_shard_bytes` in the plan overrides it.
const DEFAULT_SHARD_BYTES: usize = 10 * 1024 * 1024;

/// The entity an axiom is *about*, for sharding: the declared entity, the
/// subclass, the first operand, the annotated subject, the property, the
/// individual. Ontology-level components (`Ontology`, `Import`, annotations on
/// the ontology) have none and go to the index.
fn shard_owner(c: &horned_owl::model::Component<horned_owl::model::RcStr>) -> Option<String> {
    use horned_owl::model::*;
    fn ce(e: &ClassExpression<horned_owl::model::RcStr>) -> Option<String> {
        match e {
            ClassExpression::Class(c) => Some(c.0.to_string()),
            _ => None,
        }
    }
    fn ope(e: &ObjectPropertyExpression<horned_owl::model::RcStr>) -> String {
        match e {
            ObjectPropertyExpression::ObjectProperty(p) | ObjectPropertyExpression::InverseObjectProperty(p) => {
                p.0.to_string()
            }
        }
    }
    fn ind(i: &Individual<horned_owl::model::RcStr>) -> Option<String> {
        match i {
            Individual::Named(n) => Some(n.0.to_string()),
            Individual::Anonymous(_) => None,
        }
    }
    match c {
        Component::DeclareClass(d) => Some(d.0 .0.to_string()),
        Component::DeclareObjectProperty(d) => Some(d.0 .0.to_string()),
        Component::DeclareAnnotationProperty(d) => Some(d.0 .0.to_string()),
        Component::DeclareDataProperty(d) => Some(d.0 .0.to_string()),
        Component::DeclareNamedIndividual(d) => Some(d.0 .0.to_string()),
        Component::DeclareDatatype(d) => Some(d.0 .0.to_string()),
        Component::SubClassOf(a) => ce(&a.sub),
        Component::EquivalentClasses(a) => a.0.iter().find_map(ce),
        Component::DisjointClasses(a) => a.0.iter().find_map(ce),
        Component::DisjointUnion(a) => Some(a.0 .0.to_string()),
        Component::SubObjectPropertyOf(a) => Some(match &a.sub {
            SubObjectPropertyExpression::ObjectPropertyExpression(e) => ope(e),
            SubObjectPropertyExpression::ObjectPropertyChain(_) => ope(&a.sup),
        }),
        Component::EquivalentObjectProperties(a) => a.0.first().map(ope),
        Component::DisjointObjectProperties(a) => a.0.first().map(ope),
        Component::InverseObjectProperties(a) => Some(ope(&a.0)),
        Component::ObjectPropertyDomain(a) => Some(ope(&a.ope)),
        Component::ObjectPropertyRange(a) => Some(ope(&a.ope)),
        Component::FunctionalObjectProperty(a) => Some(ope(&a.0)),
        Component::InverseFunctionalObjectProperty(a) => Some(ope(&a.0)),
        Component::ReflexiveObjectProperty(a) => Some(ope(&a.0)),
        Component::IrreflexiveObjectProperty(a) => Some(ope(&a.0)),
        Component::SymmetricObjectProperty(a) => Some(ope(&a.0)),
        Component::AsymmetricObjectProperty(a) => Some(ope(&a.0)),
        Component::TransitiveObjectProperty(a) => Some(ope(&a.0)),
        Component::SubDataPropertyOf(a) => Some(a.sub.0.to_string()),
        Component::EquivalentDataProperties(a) => a.0.first().map(|d| d.0.to_string()),
        Component::DisjointDataProperties(a) => a.0.first().map(|d| d.0.to_string()),
        Component::DataPropertyDomain(a) => Some(a.dp.0.to_string()),
        Component::DataPropertyRange(a) => Some(a.dp.0.to_string()),
        Component::FunctionalDataProperty(a) => Some(a.0 .0.to_string()),
        Component::DatatypeDefinition(a) => Some(a.kind.0.to_string()),
        Component::HasKey(a) => ce(&a.ce),
        Component::SameIndividual(a) => a.0.iter().find_map(ind),
        Component::DifferentIndividuals(a) => a.0.iter().find_map(ind),
        Component::ClassAssertion(a) => ind(&a.i),
        Component::ObjectPropertyAssertion(a) => ind(&a.from),
        Component::NegativeObjectPropertyAssertion(a) => ind(&a.from),
        Component::DataPropertyAssertion(a) => ind(&a.from),
        Component::NegativeDataPropertyAssertion(a) => ind(&a.from),
        Component::AnnotationAssertion(a) => match &a.subject {
            AnnotationSubject::IRI(i) => Some(i.to_string()),
            AnnotationSubject::AnonymousIndividual(_) => None,
        },
        Component::SubAnnotationPropertyOf(a) => Some(a.sub.0.to_string()),
        Component::AnnotationPropertyDomain(a) => Some(a.ap.0.to_string()),
        Component::AnnotationPropertyRange(a) => Some(a.ap.0.to_string()),
        Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) | Component::OntologyAnnotation(_) => None,
        _ => None,
    }
}

/// The shard an entity IRI belongs to: its OBO id space under the OBO PURL base,
/// by the same OBO 1.4 rule the OBO writer translates IRIs with
/// (`…/obo/MONDO_0005267` → `mondo`, `…/obo/OBA_VT0010487` → `oba`,
/// `…/obo/NCBITaxon_Union_0000030` → `ncbitaxon_union`). An IRI that is not an
/// OBO PURL — a dbpedia country, an HGNC gene page, a SwissLipids id — goes to
/// `other`.
fn shard_key(iri: &str) -> String {
    const OBO: &str = "http://purl.obolibrary.org/obo/";
    iri.strip_prefix(OBO)
        .filter(|id| !id.contains(['/', '#']))
        .and_then(crate::io::obo::canonical_prefixed_id)
        .map(|(pre, _)| pre.to_ascii_lowercase())
        .unwrap_or_else(|| "other".to_string())
}

/// One entity's axioms within a shard, keyed for splitting by its local id.
struct ShardEntry {
    local: String,
    size: usize,
    comps: Vec<horned_owl::model::AnnotatedComponent<horned_owl::model::RcStr>>,
}

/// The local id an entity is split on: the part of the IRI after the last
/// `/` or `#`, after its OBO id space prefix (`MONDO_0005267` → `0005267`),
/// lower-cased, with anything but ASCII letters and digits folded to `_` so it
/// can name a file.
fn local_id_key(iri: &str) -> String {
    let local = iri.rsplit(['/', '#']).next().unwrap_or(iri);
    let local = crate::io::obo::canonical_prefixed_id(local).map(|(_, l)| l).unwrap_or(local);
    local
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect()
}

/// Split a shard's entries into files of at most `cap` bytes, hierarchically on
/// the local id: a shard that fits is one file `<key>.owl`; one that does not is
/// grouped on the next character of its local ids (`mondo-000`, `mondo-001`, …),
/// and a group still over the cap is split again on the character after
/// (`mondo-0010`, …). Membership is fixed by the id, so a new entity lands in
/// exactly one file, and a split only ever renames the bucket that overflowed.
/// A run of characters every id shares (MONDO's leading `00`) is skipped over
/// rather than made a level of its own.
///
/// Splits are sticky. `existing` is the layout already on disk (the suffixes of
/// this key's files from the previous build, committed with the repo), and a
/// bucket that was split stays split however small it has become — otherwise
/// removing an import could merge a bucket back and rename every file under it.
/// A bucket that empties is simply not written, and the stale file is removed.
fn split_shard(
    key: &str,
    suffix: String,
    entries: Vec<ShardEntry>,
    depth: usize,
    cap: usize,
    existing: &std::collections::BTreeSet<String>,
    out: &mut Vec<(String, Vec<horned_owl::model::AnnotatedComponent<horned_owl::model::RcStr>>)>,
) {
    let total: usize = entries.iter().map(|e| e.size).sum();
    let exhausted = entries.iter().all(|e| e.local.len() <= depth);
    let split_before = existing.iter().any(|s| s.len() > suffix.len() && s.starts_with(suffix.as_str()));
    // One entity cannot be split (its axioms stay together), unless the layout
    // on disk already goes deeper, in which case it is placed where it was.
    if exhausted || (entries.len() <= 1 && !split_before) || !(total > cap || split_before) {
        let stem = if suffix.is_empty() { key.to_string() } else { format!("{key}-{suffix}") };
        out.push((stem, entries.into_iter().flat_map(|e| e.comps).collect()));
        return;
    }
    let mut groups: std::collections::BTreeMap<char, Vec<ShardEntry>> = std::collections::BTreeMap::new();
    for e in entries {
        let c = e.local.chars().nth(depth).unwrap_or('_');
        groups.entry(c).or_default().push(e);
    }
    for (c, g) in groups {
        split_shard(key, format!("{suffix}{c}"), g, depth + 1, cap, existing, out);
    }
}

/// The shard layout already in `dir`: for each key, the suffixes of its files
/// (`mondo.owl` → `""`, `mondo-0012.owl` → `"0012"`).
fn existing_shard_layout(dir: &Path) -> std::collections::BTreeMap<String, std::collections::BTreeSet<String>> {
    let mut out: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> = std::collections::BTreeMap::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(stem) = name.strip_suffix(".owl") else { continue };
            let (key, suffix) = match stem.rsplit_once('-') {
                Some((k, s)) => (k.to_string(), s.to_string()),
                None => (stem.to_string(), String::new()),
            };
            out.entry(key).or_default().insert(suffix);
        }
    }
    out
}

/// Replace (or add, before `</catalog>`) the `<group id="…">` of an XML catalog
/// with one `<uri name=IRI uri=PATH/>` per entry. The group is the build's:
/// everything else in the catalog — the curators' and Protégé's own entries —
/// is left byte-for-byte. Paths are catalog-relative, as Protégé writes them.
fn write_catalog_group(catalog: &Path, id: &str, entries: &[(String, String)]) -> Result<()> {
    let text = std::fs::read_to_string(catalog)?;
    let open = format!("<group id=\"{id}\"");
    let mut block = String::new();
    block.push_str(&format!("    {open} prefer=\"public\" xml:base=\"\">\n"));
    for (iri, path) in entries {
        block.push_str(&format!("        <uri name=\"{iri}\" uri=\"{path}\"/>\n"));
    }
    block.push_str("    </group>\n");
    let out = if let Some(start) = text.find(&open) {
        // From the start of that line to the end of the line holding `</group>`.
        let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
        let close = text[start..].find("</group>").map(|i| start + i + "</group>".len())
            .ok_or_else(|| anyhow::anyhow!("catalog {}: group `{id}` is not closed", catalog.display()))?;
        let line_end = text[close..].find('\n').map_or(text.len(), |i| close + i + 1);
        format!("{}{}{}", &text[..line_start], block, &text[line_end..])
    } else if let Some(end) = text.rfind("</catalog>") {
        format!("{}{}{}", &text[..end], block, &text[end..])
    } else {
        anyhow::bail!("catalog {} has no </catalog>", catalog.display());
    };
    if out != text {
        std::fs::write(catalog, out)?;
    }
    Ok(())
}

/// Write the merged import as one functional-syntax document per source
/// ontology under `shards_rel`, and `out` as the index that `owl:imports` them.
///
/// Every shard is a complete ontology document with its own IRI, derived from
/// the index's (`…/imports/merged_import.owl` → `…/imports/merged/<key>.owl`),
/// so any OWL tool loads the closure through the catalog — one `rewriteURI`
/// line for the shard directory. Files the previous build wrote and this one
/// did not are removed, so a shard that emptied or split leaves nothing stale.
fn write_sharded_merged_import(
    repo: &Repo,
    plan: &Plan,
    module: crate::model::Model,
    out: &Path,
    dir_rel: &str,
    shards_rel: &str,
    mi_iri: &str,
) -> Result<()> {
    use horned_owl::model::{Component, Import, MutableOntology};
    let shards_dir = repo.dir.join(shards_rel);
    std::fs::create_dir_all(&shards_dir)?;
    // Partition. Ontology-level components stay with the index.
    let mut shards: std::collections::BTreeMap<String, Vec<(String, horned_owl::model::AnnotatedComponent<horned_owl::model::RcStr>)>> =
        std::collections::BTreeMap::new();
    let mut index_level = Vec::new();
    for ac in module.ont.iter() {
        match shard_owner(&ac.component) {
            Some(iri) => shards.entry(shard_key(&iri)).or_default().push((iri, ac.clone())),
            None => index_level.push(ac.clone()),
        }
    }
    // The IRI directory the shards hang off: the index's, plus the shard
    // directory's own name (`imports/merged` under `imports/merged_import.owl`).
    let dir_name = Path::new(shards_rel)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "merged".into());
    let iri_dir = mi_iri.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_else(|| mi_iri.to_string());
    let mut written: std::collections::BTreeSet<PathBuf> = std::collections::BTreeSet::new();
    let mut shard_iris: Vec<String> = Vec::new();
    let mut total = 0usize;
    let cap = plan.merged_import_shard_bytes.unwrap_or(DEFAULT_SHARD_BYTES).max(1);
    let layout = existing_shard_layout(&shards_dir);
    let no_files = std::collections::BTreeSet::new();
    for (key, entries) in shards {
        // Group by owner, measure, and split hierarchically on the local id.
        let mut by_owner: std::collections::BTreeMap<String, ShardEntry> = std::collections::BTreeMap::new();
        for (owner, ac) in entries {
            let e = by_owner.entry(owner.clone()).or_insert_with(|| ShardEntry {
                local: local_id_key(&owner),
                size: 0,
                comps: Vec::new(),
            });
            e.size += crate::io::owlfunc::render_component_line(&ac).len() + 1;
            e.comps.push(ac);
        }
        let mut files: Vec<(String, Vec<horned_owl::model::AnnotatedComponent<horned_owl::model::RcStr>>)> = Vec::new();
        split_shard(&key, String::new(), by_owner.into_values().collect(), 0, cap, layout.get(&key).unwrap_or(&no_files), &mut files);
        for (stem, mut comps) in files {
            comps.sort_by(|a, b| crate::io::owlfunc::cmp_component(&a.component, &b.component));
            let file = format!("{stem}.owl");
            let shard_rel = format!("{shards_rel}/{file}");
            let shard_iri = format!("{iri_dir}/{dir_name}/{file}");
            let (iri, ver) = merged_import_iris(&plan.ontology_iri, &plan.version, Some(&shard_iri), &shard_rel, dir_rel);
            let mut m = empty_model();
            for ac in comps {
                total += 1;
                m.ont.insert(ac);
            }
            let mut m = crate::cmd::annotate::annotate(m, Some(&iri), Some(&ver), &[], &[], false)?;
            m.new_document_format();
            m.prefixes = crate::io::robot_ofn_prefixes(&m);
            let path = shards_dir.join(&file);
            crate::io::save_as(&mut m, &path, crate::io::Format::Functional)?;
            written.insert(path);
            shard_iris.push(iri);
        }
    }
    // Stale shards from an earlier layout.
    if let Ok(rd) = std::fs::read_dir(&shards_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "owl") && !written.contains(&p) {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    // Protégé's catalog library resolves `<uri>` entries and not `rewriteURI`,
    // so the catalog carries one entry per shard, in a group this build owns.
    if let Some(rel) = plan.catalog_file.as_deref() {
        let catalog = repo.dir.join(rel);
        if catalog.exists() {
            let entries: Vec<(String, String)> = shard_iris
                .iter()
                .map(|iri| {
                    let file = iri.rsplit('/').next().unwrap_or(iri);
                    (iri.clone(), format!("{shards_rel}/{file}"))
                })
                .collect();
            write_catalog_group(&catalog, "merged import shards", &entries)?;
        }
    }
    // The index: the module's own header, annotations and an import per shard.
    let mut index = empty_model();
    for ac in index_level {
        index.ont.insert(ac);
    }
    for iri in &shard_iris {
        index.ont.insert(Component::Import(Import(index.build.iri(iri.as_str()))));
    }
    index.new_document_format();
    index.prefixes = crate::io::robot_ofn_prefixes(&index);
    crate::io::save_as(&mut index, out, crate::io::Format::Functional)?;
    status!(
        "import: wrote {} ({} components in {} shard(s) under {})",
        out.display(),
        total,
        shard_iris.len(),
        shards_dir.display()
    );
    Ok(())
}

/// Build a single import module on demand by running its declared pipeline
/// (`imp.steps`): download/cache the source mirror, then apply the recorded
/// operations — `extract` over the recorded seed term file(s), then any
/// `filter`/`remove`/`rename` the repo's import recipe specifies (per-import
/// excludes, the PR→EFO rename, oba's extra seed term, …).
///
/// Shell steps (e.g. MONDO's dynamic HGNC auto-exclude) run in place, between
/// the native ops around them, with `$(ROBOT)` resolving to the owlmake binary —
/// so the dynamic step runs without the rest of the pipeline giving up on being
/// native.
fn build_one_import(
    repo: &Repo,
    plan: &Plan,
    imp: &crate::plan::ImportPlan,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
) -> Result<()> {
    passed_over(repo, &imp.output, cut_one_import(repo, plan, imp, catalog, work))
}

fn cut_one_import(
    repo: &Repo,
    plan: &Plan,
    imp: &crate::plan::ImportPlan,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
) -> Result<()> {
    if made_by_its_rule(repo, imp, &imp.output)? {
        return run_target_recipe_inner(repo, &imp.output, &mut Default::default());
    }
    crate::io::imports::through(planned_places(repo, catalog), || {
        as_the_recipe_of(None, || build_import_module_steps(repo, plan, imp, catalog, work))
    })
}

/// Where the documents a step reads find their imports: in the plan's catalog, or
/// the one its invocation names, and on the network, in the file the run keeps of
/// each it fetches from there ([`fetch_import_iri`]).
fn planned_places(repo: &Repo, catalog: &BTreeMap<String, PathBuf>) -> crate::io::imports::Places {
    let dir = repo.dir.clone();
    let kept = move |iri: &str| fetch_import_iri(iri, &dir).ok();
    crate::io::imports::Places { catalog: catalog.clone(), web: crate::io::imports::Web::Kept(Box::new(kept)) }
}

fn build_import_module_steps(
    repo: &Repo,
    plan: &Plan,
    imp: &crate::plan::ImportPlan,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
) -> Result<()> {
    refuse_steps_without_a_version(repo, &imp.output, &imp.steps)?;
    let out = repo.dir.join(&imp.output);
    if let Some(parent) = out.parent().filter(|_| repo.builds()) {
        std::fs::create_dir_all(parent)?;
    }

    let src_path = ensure_mirror(repo, imp, repo.refresh_mirrors)?;
    // With no mirror there is nothing for the pipeline to begin with, and the module's own rule
    // says what is made without one.
    if let Some(rule) = repo.target(&imp.output).filter(|_| !repo.there(&src_path)) {
        return make_by_a_rule(repo, &imp.output, rule, &mut Default::default());
    }

    // What the module is made from comes before it, after its mirror, however
    // the module is reached: EFO's absent `imports/hancestro_terms.txt` is made
    // before `imports/hancestro_import.owl`, though the module's pipeline reads
    // the lists that term list is made from.
    let mut seen = std::collections::HashSet::new();
    import_rule_prerequisites(repo, imp, &imp.output, &mut seen, true)
        .with_context(|| format!("import `{}`: building what it is made from", imp.id))?;

    // A term file the pipeline reads may be one the plan builds — the seed queried
    // from the merged edit file — rather than a committed list. Bring each of
    // those up to date before anything is extracted against it.
    // One nothing makes has to be there, unless a step of the pipeline writes it.
    let written = mirror_writes(&imp.steps);
    for term_file in imp.seed_term_files() {
        if repo.target(&term_file).is_some() {
            run_target_recipe_inner(repo, &term_file, &mut seen)
                .with_context(|| format!("import `{}`: building its seed {term_file}", imp.id))?;
        } else if !can_be_had(repo, &term_file) && !written.iter().any(|w| names_one_file(repo, w, &term_file)) {
            return Err(no_rule(&term_file, &imp.output));
        }
    }

    if !repo.builds() {
        return dry_run::say_import_module(repo, imp, &src_path);
    }

    repo.making(&imp.output, &out, || cut_import_module(repo, imp, catalog, work, &src_path, &out))
}

/// Cut the module of `imp` from its mirror at `src_path`, and write it at `out`.
fn cut_import_module(
    repo: &Repo,
    imp: &crate::plan::ImportPlan,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
    src_path: &Path,
    out: &Path,
) -> Result<()> {
    use crate::plan::step::{Op, Step};
    // The commands whose output the module's steps take run now, and the files
    // they refer to are read, the mirror being there to read.
    let captured = steps_with_captures(repo, &imp.output, &imp.steps, &mut Default::default())?;
    let captured = steps_with_files(repo, captured.as_deref().unwrap_or(&imp.steps))?.or(captured);
    // The terms of an extract or a filter are the ones the step names, and none
    // come from anywhere else: a step that names none is judged as the command
    // is, which refuses an `extract` without terms.
    let steps: &[Step] = captured.as_deref().unwrap_or(&imp.steps);
    let steps: &[Step] = &past_the_leading_tests(repo, steps)?;
    if steps.is_empty() {
        status!("import: the recipe of `{}` tests what this run turns off, and does nothing", imp.output);
        return Ok(());
    }

    // A pipeline whose first command opens the mirror by a catalog of its own says so: the
    // mirror is opened once, by that.
    let (steps, opened_by) = match steps {
        [Step::Boundary { input: Some(file), catalog: Some(named) }, rest @ ..] if names_one_file(repo, file, &mirror_file(repo.plan, imp)) => {
            (rest, Some(OpenedBy::for_file(repo, named, Some(src_path))))
        }
        _ => (steps, None),
    };
    let catalog = opened_by.as_ref().map_or(catalog, |by| &by.catalog);

    // What the module is made of is what its steps make of the source. The plan's
    // `exclude_iri_patterns` are what the MERGED import leaves out.
    // A module none of whose steps is an ontology command is whatever they leave of it, and
    // its mirror is opened by none of them.
    let has_a_pipeline = steps.iter().any(works_on_model);
    let mut model = crate::model::Model::new();
    if has_a_pipeline {
        model = crate::io::load(src_path)?;
        let read_from = crate::model::ReadFrom::File(src_path.to_path_buf());
        model.opened_from(read_from.clone());
        model.read_from = Some(read_from);
    }
    let mut made = Made::Nowhere;
    model = run_steps(repo, steps, model, catalog, work, Some(&imp.output), true, false, true, Some(src_path), &mut made)
        .with_context(|| format!("building import {}", imp.id))?;

    // The module is written in the format its pipeline converts to; one that
    // names none is RDF/XML. A module a command of the pipeline worked on, or put
    // there, is the file it left, and one that no command came to make in this run,
    // as where a test turned them all away, is left as it was.
    if made == Made::InModel {
        let format = steps_format(repo, &imp.output, steps).unwrap_or(crate::io::Format::RdfXml);
        crate::io::save_as(&mut model, out, format)?;
    }
    clear_staging_of(repo, &imp.output, steps);
    // The stage files this pipeline threaded the model through carried it from
    // one step to the next and nothing reads them again; the built tree holds the
    // module, not the ⊥-module it was filtered from.
    for step in steps {
        if let Step::Op(Op::Write { path }) = step {
            remove_transient(repo, path);
        }
    }
    if has_a_pipeline && !crate::progress::stage_active() {
        status!(
            "import: built {} → {} ({} components)",
            imp.id,
            out.display(),
            model.ont.iter().count()
        );
    }
    Ok(())
}


/// `steps` with the tests they open with answered: the steps of the half a test selects
/// stand in its place, and none where that half is empty. A recipe that begins by asking
/// whether to do anything (`if [ $(IMP_LARGE) = true ]; then …; fi`) is asked before the
/// ontology it works on is opened, which need not be there where the answer is no.
fn past_the_leading_tests<'s>(repo: &Repo, steps: &'s [Step]) -> Result<std::borrow::Cow<'s, [Step]>> {
    let mut left = std::borrow::Cow::Borrowed(steps);
    while let Some(Step::Branch { condition, then_steps, else_steps }) = left.first() {
        let half = if eval_condition(repo, condition)? { then_steps } else { else_steps };
        let mut next: Vec<Step> = half.iter().chain(&left[1..]).cloned().collect();
        if half.is_empty() && matches!(next.first(), Some(Step::NextLine)) {
            next.remove(0);
        }
        left = std::borrow::Cow::Owned(next);
    }
    Ok(left)
}

/// Do two paths name the same file, one written from the repository root and one
/// from the build directory?
pub(crate) fn same_path(a: &str, b: &str) -> bool {
    a == b
        || a.strip_suffix(b).is_some_and(|p| p.ends_with('/'))
        || b.strip_suffix(a).is_some_and(|p| p.ends_with('/'))
}

/// Remove a stage file the plan lists as transient, if this is one.
///
/// The build writes it on its way to something else and does not keep it: it is
/// reached only through a pattern, so nothing names it and nothing reads it once
/// the chain is done. A path the plan does not list is left alone.
fn remove_transient(repo: &Repo, path: &str) {
    if !repo.plan.transient_targets.iter().any(|t| same_path(t, path)) {
        return;
    }
    let file = repo.target_file(path).unwrap_or_else(|| repo.dir.join(path));
    let _ = std::fs::remove_file(file);
}

/// Whether `target` is among the names and patterns of `plan` that are precious
/// ([`Plan::precious`]): `is_it` tells its own name, and `maker` the place of the pattern
/// target that makes it.
fn is_precious(
    plan: &Plan,
    target: &str,
    is_it: &dyn Fn(&str) -> bool,
    maker: impl Fn() -> Result<Option<usize>>,
) -> Result<bool> {
    use crate::plan::stems::{holds_stem, Stem, STEM};
    let has_a_target = || plan.artefacts.iter().chain(&plan.prerequisites).any(|a| a.target == target);
    for name in &plan.precious {
        let is_one = match holds_stem(name) {
            false => is_it(name),
            true if Stem::of(name, STEM, target).is_none() => false,
            true => maker()?.map_or(!has_a_target(), |at| plan.pattern_targets[at].target == *name),
        };
        if is_one {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Remove the transient targets that this run came to and has done with, once every target
/// that needed them is done. One that a line names among others of a listing and that is precious
/// ([`Plan::precious`]) stays.
///
/// One that is a file of its own stays, whether the run made it again or left it as it was: a
/// name only patterns give that was there when the run looked for it, and a file that a line
/// says is on the way to others and that was there when a target that needs it was looked at
/// ([`Repo::look_at`]). Any other goes, also where it was there before the run or a recipe of
/// another left it, and whether or not the run made it again. In a build that follows ODK 1.7
/// one that the run left as it was stays.
///
/// What owlmake makes by its own engines, a mirror or the stage of an import, stays where it
/// was there before the run (`there_before`).
pub fn sweep_transients(
    repo: &crate::odk::OdkRepo,
    plan: &Plan,
    goals: &[String],
    there_before: &[String],
    dry_run: bool,
) {
    let mut removed: Vec<&String> = Vec::new();
    let built = repo.built.lock().unwrap();
    let targets: std::collections::HashSet<&str> =
        plan.prerequisites.iter().chain(&plan.artefacts).filter(|a| !a.missing_rule).map(|a| a.target.as_str()).collect();
    let stays = |target: &String| {
        if !targets.contains(target.as_str()) {
            return there_before.contains(target);
        }
        let is_its_own = match only_patterns_name(plan, target) {
            true => repo.claims.found(target),
            false => repo.folders.is_said_of(target) == Some(true),
        };
        is_its_own || (plan.follows_odk_1_7() && repo.claims.has_left(target))
    };
    // A mirror is claimed as its import's, under a name no file has.
    let mirrors: Vec<String> = plan
        .imports
        .iter()
        .filter(|imp| built.contains(&mirror_claim(&imp.id)))
        .map(|imp| mirror_file(plan, imp))
        .collect();
    for target in &plan.transient_targets {
        if !built.iter().chain(&mirrors).any(|b| same_path(b, target)) {
            continue;
        }
        // An intermediate the CALLER ASKED FOR is not an intermediate. GNU make
        // deletes the files it made only on its way to something else; a file
        // named on the command line is a goal, and a goal is never swept. Without
        // this, `om make imports/chebi_bot.owl` wrote the 39 MB file, deleted it,
        // and exited 0 — nine of EFO's targets producing nothing while reporting
        // success, and no way to inspect an intermediate at all.
        if goals.iter().any(|g| same_path(g, target)) || stays(target) {
            continue;
        }
        let maker = || Ok(crate::plan::stems::PatternMade::of(plan, Default::default(), goals)?.maker(target));
        if is_precious(plan, target, &|name| crate::plan::plain_name(name) == crate::plan::plain_name(target), maker).unwrap_or(false) {
            continue;
        }
        let p = repo.dir.join(target);
        if dry_run {
            // A file may be named by itself and among those of a listing.
            let is_said = removed.iter().any(|said| crate::plan::plain_name(said) == crate::plan::plain_name(target));
            let would_be_there = repo.pretended.made(&p).is_some() || p.is_file();
            removed.extend((would_be_there && !is_said).then_some(target));
        } else if p.is_file() {
            let _ = std::fs::remove_file(&p);
        }
    }
    dry_run::say_removed(&removed);
}

/// Whether nothing but patterns gives the name of `file`, one the build does not keep.
fn only_patterns_name(plan: &Plan, file: &str) -> bool {
    plan.prerequisites.iter().chain(&plan.artefacts).any(|a| a.intermediate && same_path(&a.target, file))
}

/// Whether a step runs outside the in-memory op pipeline — the command-line
/// launchers and raw shell. Such a step is executed **where it sits** by
/// [`run_shell_step`] and does not disqualify the rule around it, so a pipeline
/// that is native apart from one `sed` keeps every other step native.
fn is_shell_step(s: &crate::plan::step::Step) -> bool {
    use crate::plan::step::Step;
    matches!(
        s,
        Step::Shell { .. }
            | Step::Jq(_)
            | Step::Sssom(_)
            | Step::OwlmakeCli { .. }
    )
}

/// Execute one out-of-pipeline step. `RunShell`/`UnsupportedShell` recorded a
/// command line, decomposed here exactly as a recipe line would be (the
/// `robot`/`jq`/`sssom` command words resolving to the owlmake binary, file ops
/// run natively, only genuine text processors reaching `sh`). `Jq`/`Sssom`/
/// `OwlmakeCli` recorded argv tokens, so they invoke the binary directly.
///
/// `UnsupportedShell` is "unsupported" only in the sense that owlmake has no
/// native engine for the command word and does not probe the PATH at plan time —
/// the line is still there and the shell can still run it, which is why a plan
/// needs no `recipe` fallback to be executable.
/// Point a command's plan-named paths at where the build actually published them.
///
/// A release artefact is written to the OUTPUT directory, so the location the
/// plan names for it — `oba-base.owl` — no longer holds the file by
/// the time a later target reads it. That is what `Repo::target_file` is for, and
/// a model-threading step already gets it; a recorded command line did not, so
/// `check_rdfxml_%: %` — a check whose whole recipe is `check-rdfxml <the
/// artefact>` — could not run at all on the two artefacts published before it.
///
/// Only a token the plan names as a TARGET is rewritten, and only when the
/// plan-named location is empty: a path that resolves where the recipe says is
/// left exactly as written, and a name the plan does not build is not a path this
/// may move.
///
/// A DESTINATION is never rewritten — the token after `>`/`>>`/`2>` or after
/// `-o`/`--output`. Resolution exists so a command can READ a file the build
/// published elsewhere; where a command WRITES is the recipe's choice, and a
/// repository that commits a previous release beside the build has the same name
/// standing for two different files. `grep -v ^owl-axioms: … > subsets/x.obo`
/// must land on the artefact the plan names, not on the committed copy.
fn resolve_published_targets(repo: &Repo, cmd: &str) -> String {
    // Rebuilt with the ORIGINAL separators: a command line's whitespace is part of
    // it, and runs of spaces inside a quoted argument carry meaning. MONDO's
    // release-diff step is `sed -i 's/  */ /g' …` — collapse each run of spaces to
    // one — and a pattern respelled with a single space is ` *`, which matches the
    // empty string everywhere and spaces out the whole file instead.
    let mut out = String::with_capacity(cmd.len());
    let mut rest = cmd;
    let mut next_is_destination = false;
    while !rest.is_empty() {
        let ws = rest.find(|c: char| !c.is_whitespace()).unwrap_or(rest.len());
        out.push_str(&rest[..ws]);
        rest = &rest[ws..];
        if rest.is_empty() {
            break;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let tok = &rest[..end];
        rest = &rest[end..];
        let is_destination = std::mem::replace(
            &mut next_is_destination,
            matches!(tok, ">" | ">>" | "2>") || is_output_flag(tok),
        );
        if is_destination
            || tok.starts_with('>')
            || tok.starts_with('-')
            || repo.target(tok).is_none()
            || repo.dir.join(tok).exists()
        {
            out.push_str(tok);
        } else {
            match repo.target_file(tok).filter(|p| p.exists()) {
                Some(p) => out.push_str(&p.display().to_string()),
                None => out.push_str(tok),
            }
        }
    }
    out
}

/// One token of a recorded command line, resolved as `resolve_published_targets`
/// resolves a whole line — for the recorded argv of a `robot` step, where the same
/// artefact appears as an argument. OBA's `release-diff.md` rule is
/// `diff --left tmp/current-release.owl --right oba.owl`, and its `oba.owl` is a
/// released artefact: with nothing at the plan-named location the diff cannot open
/// it, and the whole check fails on a release that is otherwise complete.
fn resolve_published_token(repo: &Repo, tok: &str) -> String {
    if tok.starts_with('-') || repo.target(tok).is_none() || repo.dir.join(tok).exists() {
        return tok.to_string();
    }
    match repo.target_file(tok).filter(|p| p.exists()) {
        Some(p) => p.display().to_string(),
        None => tok.to_string(),
    }
}

/// Resolve a recorded argv, leaving every OUTPUT path alone.
///
/// Following an artefact to where it was published is about reading it. An
/// output argument says where this step WRITES, and the file it names is the one
/// the step is here to make — so a copy of it somewhere else is not a better
/// answer, it is a different file. MP commits `reports/mp-edit.owl-obo-report.tsv`
/// at the repository root as well as building it under `src/ontology`, and
/// redirecting the `-o` onto the committed copy left the target it was asked for
/// unwritten.
fn resolve_published_argv(repo: &Repo, args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(args.len());
    let mut writes_next = false;
    for a in args {
        out.push(if writes_next { a.clone() } else { resolve_published_token(repo, a) });
        writes_next = is_output_flag(a);
    }
    out
}

/// The flags whose value is a path this step writes rather than reads.
fn is_output_flag(tok: &str) -> bool {
    matches!(tok, "-o" | "--output" | "-O" | "--output-dir" | "--outfile")
}

fn run_shell_step(repo: &Repo, step: &Step) -> Result<()> {
    let robot_prefix = repo.var("ROBOT").to_string();
    let args_run = |args: &[String], given: &[String]| {
        recipe::run_owlmake_args(args, &repo.dir, &repo.environment_with(given)?)
    };
    match step {
        Step::Shell { command: cmd, .. } => {
            let cmd = &resolve_published_targets(repo, cmd);
            repo.launcher(cmd)?;
            recipe::run_step_command(cmd, &repo.dir, &robot_prefix, &repo.environment()?)
                .with_context(|| format!("step: {cmd}"))
        }
        Step::Jq(args) => {
            let mut argv = vec!["jq".to_string()];
            argv.extend_from_slice(args);
            args_run(&argv, &[]).with_context(|| format!("step: jq {}", args.join(" ")))
        }
        // `Sssom` records its own launcher token (`sssom` / `sssom:<cmd>`).
        Step::Sssom(args) => {
            args_run(args, &[]).with_context(|| format!("step: {}", args.join(" ")))
        }
        // A `OwlmakeCli` outside a model pipeline (no ontology to thread) just runs.
        Step::OwlmakeCli { name, args, environment, .. } => {
            let mut argv = vec![name.clone()];
            // What a make is given are the names of targets, wherever their files are.
            argv.extend(match is_sub_make(name) {
                true => args.clone(),
                false => resolve_published_argv(repo, args),
            });
            args_run(&argv, environment).with_context(|| format!("step: robot {name}"))
        }
        other => bail!("internal: {} is not an out-of-pipeline step", other.label()),
    }
}

/// [`run_shell_step`] for a step of `target`'s recipe. A command line that
/// fetches and fails leaves no target it had begun: `( curl URL | sort ) > $@`
/// opens the file before the fetch, and an empty file is one a later run takes
/// for the download. A target the line did not touch is left as it was.
fn run_shell_step_of(repo: &Repo, step: &Step, target: Option<&str>) -> Result<()> {
    let fetches = matches!(step, Step::Shell { command, .. } if held_fetch::fetches(command));
    let Some(file) = target.filter(|_| fetches).map(|t| repo.dir.join(t)) else {
        return run_shell_step(repo, step);
    };
    let state = || std::fs::symlink_metadata(&file).ok().filter(|m| m.is_file()).map(|m| (m.len(), m.modified().ok()));
    let before = state();
    run_shell_step(repo, step).inspect_err(|_| {
        if state().is_some_and(|now| before != Some(now)) {
            let _ = std::fs::remove_file(&file);
        }
    })
}

/// Fail `target` where this run has no release version to give it: the plan
/// names the file the version is read from, that file gave none when the build
/// started, and the run named none itself. So does one that takes the version as one word,
/// where the run named one with a blank in it ([`crate::spec::bind_version`]).
fn refuse_without_a_version(repo: &Repo, target: &str) -> Result<()> {
    if crate::plan::file_refs(&repo.plan.version).is_empty() && repo.plan.version.contains(char::is_whitespace) {
        bail!(
            "target `{target}` takes the release version as one word, and `VERSION={}` holds a blank, where a shell \
             reads several",
            repo.plan.version
        );
    }
    // A version made of what a file holds stays a reference to it where the file
    // cannot be read.
    let of_a_file = crate::plan::file_refs(&repo.plan.version).first().map(|file| file.to_string());
    if of_a_file.is_none() && !repo.plan.version.is_empty() {
        return Ok(());
    }
    let Some(file) = &of_a_file.or_else(|| repo.plan.version_file.clone()) else { return Ok(()) };
    let path = repo.dir.join(file);
    let why = match std::fs::read_to_string(&path) {
        Ok(_) => "holds nothing".to_string(),
        Err(e) => format!("cannot be read: {e}"),
    };
    bail!(
        "target `{target}` uses the release version, which the plan takes from what {} holds, and that file \
         {why}. A run can name the version itself, with VERSION=",
        path.display()
    )
}

/// [`refuse_without_a_version`], where one of `steps` refers to the version.
fn refuse_steps_without_a_version(repo: &Repo, target: &str, steps: &[Step]) -> Result<()> {
    let (mut refers, mut to_the_day) = (false, false);
    crate::spec::rewrite_step_strings(steps, &mut |_, _, text| {
        refers |= text.contains(crate::plan::VERSION_REF);
        to_the_day |= text.contains(crate::plan::VERSION_TODAY);
        Ok(None)
    })?;
    if to_the_day {
        bail!("target `{target}` takes the day as one word, and the `TODAY` this run gives holds a blank, where a shell reads several");
    }
    if refers { refuse_without_a_version(repo, target) } else { refuse_a_version_made_since(repo, target, steps) }
}

/// Fail `target` where `steps` stamp the version this run started with and the file it is
/// read from holds another now, which a pattern target of the plan has made: a recipe reads
/// the file as it is about to run, and the run read it once, as it started.
fn refuse_a_version_made_since(repo: &Repo, target: &str, steps: &[Step]) -> Result<()> {
    let version = &repo.plan.version;
    let Some(file) = repo.plan.version_file.as_ref().filter(|_| !version.is_empty()) else { return Ok(()) };
    let made = !crate::plan::stems::fits(&repo.plan.pattern_targets, file).is_empty();
    let holds = || std::fs::read_to_string(repo.dir.join(file)).map(|text| crate::plan::file_contents(&text)).ok();
    if !made || holds().as_ref() == Some(version) {
        return Ok(());
    }
    let mut stamps = false;
    crate::spec::rewrite_step_strings(steps, &mut |_, _, text| {
        stamps |= text.contains(version.as_str());
        Ok(None)
    })?;
    if stamps {
        bail!(
            "target `{target}` uses the release version, which this run read from `{file}` as it started (`{version}`), \
             and the run has made that file again since. Run it once more, or name the version with VERSION="
        );
    }
    Ok(())
}

/// What the plan's own captures printed for this run, each by its name: run
/// in the order the plan lists them when the invocation starts building,
/// whatever it builds, and held for the rest of it.
fn plan_captures(repo: &Repo) -> Result<std::sync::Arc<Vec<(String, String)>>> {
    let mut held = repo.captured.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(values) = held.as_ref() {
        return Ok(values.clone());
    }
    let captures: Vec<(String, &crate::plan::step::Capture)> =
        repo.plan.captures.iter().map(|(name, capture)| (name.clone(), capture)).collect();
    let place = |name: &str| captures.iter().position(|(there, _)| there == name);
    let run = |name: &str, capture: &crate::plan::step::Capture, command: &str, printed: &mut Printed| {
        if !capture.words.is_empty() {
            return capture.listed(&repo.dir, &|_| true).with_context(|| format!("capture `{name}`"));
        }
        // A variable made of what a command below this one prints is not there yet.
        let mut printed = |other: &str| if place(other) < place(name) { printed(other) } else { Ok(None) };
        repo.captured("", Exports { of_the_plan: &repo.plan.exported, own: &Default::default() }, capture, command, &mut printed)
            .with_context(|| format!("capture `{name}`"))
    };
    let values = std::sync::Arc::new(Running { captures: &captures, named: &[], run: &run, read: &|_, text| Ok(text), once: true }.printed()?);
    *held = Some(values.clone());
    Ok(values)
}

/// What the capture of a name printed, which runs now where it has not run yet. `None` where
/// it is running, or there is none of the name.
type Printed<'a> = dyn FnMut(&str) -> Result<Option<String>> + 'a;

/// How far one of the captures that run together has come.
#[derive(Clone)]
enum Come {
    NotYet,
    Running,
    Printed(String),
}

/// Captures that run together: a target's, or the plan's own.
struct Running<'a> {
    /// Each by the name a text refers to it with, in the order they run.
    captures: &'a [(String, &'a crate::plan::step::Capture)],
    /// What the captures that ran before all of these printed, each by its name.
    named: &'a [(String, String)],
    /// What one gives, by its name and its command as it runs, or the words it lists. It is
    /// told what the others print where its environment has that.
    run: &'a dyn Fn(&str, &crate::plan::step::Capture, &str, &mut Printed) -> Result<String>,
    /// The text one gives, as the steps are given it.
    read: &'a dyn Fn(&crate::plan::step::Capture, String) -> Result<String>,
    /// Each runs once in a build, and what it printed is what the environment of another has.
    /// Otherwise one runs again for each environment it is part of.
    once: bool,
}

impl Running<'_> {
    /// What each of the captures that ran printed, by its name. One that runs on demand
    /// ([`crate::plan::step::Capture::on_demand`]) and that nothing asked for is none
    /// of them.
    fn printed(&self) -> Result<Vec<(String, String)>> {
        let mut printed = vec![Come::NotYet; self.captures.len()];
        for n in (0..self.captures.len()).filter(|n| !self.captures[*n].1.on_demand) {
            self.print(n, &mut printed)?;
        }
        let names = self.captures.iter().map(|(name, _)| name.clone());
        let ran = names.zip(printed).filter_map(|(name, come)| match come {
            Come::Printed(text) => Some((name, text)),
            Come::NotYet | Come::Running => None,
        });
        Ok(ran.collect())
    }

    /// What the capture `name` printed ([`Printed`]).
    fn asked(&self, name: &str, printed: &mut Vec<Come>) -> Result<Option<String>> {
        let Some(n) = self.captures.iter().position(|(there, _)| there == name) else {
            return Ok(self.named.iter().find(|(there, _)| there == name).map(|(_, text)| text.clone()));
        };
        if matches!(printed[n], Come::Running) {
            return Ok(None);
        }
        let again = |come: &Come| if matches!(come, Come::Running) { Come::Running } else { Come::NotYet };
        let mut anew: Vec<Come>;
        let printed = match self.once {
            true => printed,
            false => {
                anew = printed.iter().map(again).collect();
                &mut anew
            }
        };
        self.print(n, printed)?;
        Ok(match &printed[n] {
            Come::Printed(text) => Some(text.clone()),
            Come::NotYet | Come::Running => None,
        })
    }

    /// Run the `nth` capture, unless it has run. Of the two texts of a choice only the
    /// one it takes is made, so the commands of the other do not run.
    fn print(&self, nth: usize, printed: &mut Vec<Come>) -> Result<()> {
        if matches!(printed[nth], Come::Printed(_)) {
            return Ok(());
        }
        printed[nth] = Come::Running;
        let (name, capture) = &self.captures[nth];
        if let Some(message) = &capture.message {
            let text = self.bound(message.text(), nth, printed)?;
            let text = crate::plan::text::read(&text);
            match message {
                crate::plan::step::Message::Info(_) => println!("{text}"),
                crate::plan::step::Message::Warning(_) => status!("warning: {text}"),
            }
            printed[nth] = Come::Printed(String::new());
            return Ok(());
        }
        let text = match capture.choice() {
            Some(choice) => {
                let holds = !self.bound(&choice.r#if, nth, printed)?.is_empty();
                self.bound(if holds { &choice.then } else { &choice.r#else }, nth, printed)?
            }
            None => {
                let command = self.bound(&capture.command, nth, printed)?;
                (self.run)(name, capture, &crate::plan::text::read(&command), &mut |other| self.asked(other, printed))?
            }
        };
        let text = capture.given(text)?;
        printed[nth] = Come::Printed((self.read)(capture, text)?);
        Ok(())
    }

    /// `text`, of the `nth` capture, with what each capture before it printed where the
    /// text refers to it.
    fn bound(&self, text: &str, nth: usize, printed: &mut Vec<Come>) -> Result<String> {
        let before = |name: &str| self.captures[..nth].iter().position(|(n, _)| n == name);
        for name in crate::plan::step::capture_refs(text) {
            if let Some(n) = before(name) {
                self.print(n, printed)?;
            }
        }
        let named = |name: &str| self.named.iter().find(|(n, _)| n == name).map(|(_, text)| text.clone());
        Ok(crate::plan::step::bind_captures(text, &|name| match before(name) {
            Some(n) => match &printed[n] {
                Come::Printed(text) => Some(text.clone()),
                Come::NotYet | Come::Running => None,
            },
            None => named(name),
        }))
    }
}

/// The characters a shell reads as more than text inside double quotes.
const QUOTED_SPECIALS: [char; 4] = ['"', '$', '`', '\\'];

/// Whether a shell would read `text`, unquoted, as exactly one word and as
/// nothing but that word.
fn is_one_shell_word(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(|c| c.is_whitespace() || "\"'$`\\;&|<>(){}*?[]#~!".contains(c))
}

/// What each of the captures `own`, which `target` makes as its recipe is about
/// to run, prints, by its number: run in order, each given what those before it
/// printed and what the plan's own captures (`named`) did. `exports` is what their
/// environment is made of. Where `own` make the value of an exported variable and are none of the
/// target's captures, `others` says what those print that are part of their environment.
fn run_captures(
    repo: &Repo,
    target: &str,
    own: &[&crate::plan::step::Capture],
    named: &[(String, String)],
    exports: Exports,
    others: Option<&std::cell::RefCell<&mut Printed>>,
) -> Result<Vec<(String, String)>> {
    let printed_for = |capture: &crate::plan::step::Capture, command: &str, printed: &mut Printed| match others {
        Some(others) => repo.captured(target, exports, capture, command, &mut **others.borrow_mut()),
        None => repo.captured(target, exports, capture, command, printed),
    };
    let run = |_: &str, capture: &crate::plan::step::Capture, command: &str, printed: &mut Printed| match capture.words.is_empty() {
        true => match printed_for(capture, command, printed) {
            Ok(text) => Ok(text),
            // What it reads may be what a recipe before this one makes, and in a
            // dry run made nothing.
            Err(_) if !repo.builds() => Ok(crate::plan::command::printed_by(command)),
            Err(e) => Err(e).with_context(|| format!("target `{target}`: capturing what `{command}` prints")),
        },
        // The files a pattern names and those that are newer, read now: the recipe
        // is about to run.
        false => capture
            .listed(&repo.dir, &|need| is_newer_than(repo, need, target))
            .with_context(|| format!("target `{target}`")),
    };
    let captures: Vec<(String, &crate::plan::step::Capture)> =
        own.iter().enumerate().map(|(n, capture)| ((n + 1).to_string(), *capture)).collect();
    let read = |capture: &crate::plan::step::Capture, text: String| match capture.as_assignment.map(|assigned| assigned.read(&text)) {
        None => Ok(text),
        Some(Ok(read)) => Ok(read),
        Some(Err(_)) if !repo.builds() => Ok(text),
        Some(Err(what)) => bail!(
            "target `{target}`: `{}` printed `{text}`, which is read as the text of a variable assignment \
             before the steps use it, and holds {what}",
            capture.shown()
        ),
    };
    Running { captures: &captures, named, run: &run, read: &read, once: false }.printed()
}

thread_local! {
    /// What the plan exports while a target's recipe runs, where a command makes
    /// part of it ([`Repo::exports_made`]).
    static EXPORTS: std::cell::RefCell<Option<TargetExports>> = const { std::cell::RefCell::new(None) };
}

/// Variables a plan or one of its targets exports.
type ExportedVariables = BTreeMap<String, crate::plan::Exported>;

/// What a build exports to the recipe of a target.
#[derive(Clone, Copy)]
struct Exports<'a> {
    of_the_plan: &'a ExportedVariables,
    /// What the target exports itself, in the place of the plan's.
    own: &'a ExportedVariables,
}

/// The variables the recipe of `steps` exports itself ([`Step::Export`]).
fn exported_by(steps: &[Step]) -> ExportedVariables {
    let exported = steps.iter().filter_map(|step| match step {
        Step::Export { exported } => Some(exported.clone()),
        _ => None,
    });
    exported.flatten().collect()
}

/// The environment of one target's recipe, and the variables the target exports itself, each
/// with whether what it says of it stands over what the run's command line gives.
type TargetExports = (Vec<(String, Option<String>)>, BTreeMap<String, bool>);

thread_local! {
    /// The exported variables whose value is being made, the outermost first.
    static BEING_MADE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Holds one of [`BEING_MADE`] for as long as it lives.
struct BeingMade;

impl BeingMade {
    /// `None` where the variable `name` is being made already.
    fn begin(name: &str) -> Option<BeingMade> {
        BEING_MADE.with(|all| {
            let mut all = all.borrow_mut();
            (!all.iter().any(|there| there == name)).then(|| {
                all.push(name.to_string());
                BeingMade
            })
        })
    }
}

impl Drop for BeingMade {
    fn drop(&mut self) {
        BEING_MADE.with(|all| all.borrow_mut().pop());
    }
}

/// Whether what `exported` says of a variable stands over what a run's command line gives it.
fn stands_over_a_run(exported: &crate::plan::Exported) -> bool {
    exported.overrides() || exported.is_withheld()
}

/// Holds what is exported to one target's recipe for as long as it lives.
struct ExportsHeld(Option<TargetExports>);

impl Drop for ExportsHeld {
    fn drop(&mut self) {
        EXPORTS.with(|held| *held.borrow_mut() = self.0.take());
    }
}

impl Repo<'_> {
    /// The environment every process a step starts is given beside owlmake's
    /// own: the variables the plan exports and the run's assignments, which
    /// stand in the place of an exported variable they name unless its value
    /// overrides them; and, with no value, the variables no step has.
    fn environment(&self) -> Result<recipe::Environment> {
        let (environment, own) = match EXPORTS.with(|held| held.borrow().clone()) {
            Some(made) => made,
            None => (self.exports("", self.exported_to_all(), &mut self.printed_at_the_start())?, Default::default()),
        };
        Ok(self.with_what_the_run_gives(environment, &self.plan.exported, &own))
    }

    /// The environment with `exported` in it and the assignments of the run, for a process
    /// that is given what `of_the_plan` says and what a target exports itself: `own` says of
    /// each variable of that whether it stands over what the run's command line gives.
    fn with_what_the_run_gives(
        &self,
        mut exported: Vec<(String, Option<String>)>,
        of_the_plan: &ExportedVariables,
        own: &BTreeMap<String, bool>,
    ) -> recipe::Environment {
        // What the plan leaves out of every process is in those of a target that exports it.
        let stands = |name: &String| {
            let of_the_target = own.get(name);
            of_the_target == Some(&true)
                || of_the_plan.get(name).is_some_and(|e| e.overrides() || (e.is_withheld() && of_the_target.is_none()))
        };
        let given = self.run_env.iter().filter(|(name, _)| !stands(name));
        exported.extend(given.map(|(name, value)| (name.clone(), Some(value.clone()))));
        recipe::Environment { variables: exported, shell: self.shell.clone() }
    }

    /// What the plan's own captures printed, each by its name.
    fn printed_at_the_start(&self) -> impl FnMut(&str) -> Result<Option<String>> + '_ {
        |name| Ok(plan_captures(self)?.iter().find(|(there, _)| there == name).map(|(_, text)| text.clone()))
    }

    /// What the plan exports to a target that exports nothing itself.
    fn exported_to_all(&self) -> Exports<'_> {
        static NONE: ExportedVariables = BTreeMap::new();
        Exports { of_the_plan: &self.plan.exported, own: &NONE }
    }

    /// What `command` prints, that of `capture`, which the build takes (`$(shell …)`, `!=`):
    /// one of `target`, or one of the plan's own.
    ///
    /// It runs in the shell of the recipes. Where the build has it so
    /// ([`Plan::exports_to_captures`]), its environment is that of the target's recipe, which
    /// has what the target `exports`, but for what the capture says of it
    /// ([`crate::plan::step::Capture::environment`]). Else it is the one the run itself was
    /// started with: nothing the plan exports is in it, and nothing the run's command line
    /// assigns, unless the run was started with that in its environment, as a make a recipe
    /// starts is. A command between backticks is part of a recipe line, whose shell runs it
    /// under [`Repo::environment`].
    ///
    /// `printed` says what the captures print that the values of exported variables are made
    /// of.
    fn captured(
        &self,
        target: &str,
        exports: Exports,
        capture: &crate::plan::step::Capture,
        command: &str,
        printed: &mut Printed,
    ) -> Result<String> {
        let to_captures = self.plan.exports_to_captures();
        let (mut exported, mut own) = match to_captures {
            true => (exports.of_the_plan.clone(), exports.own.clone()),
            false => Default::default(),
        };
        for (name, value) in &capture.environment {
            match value {
                Some(value) => drop(exported.insert(name.clone(), value.clone())),
                None => {
                    exported.remove(name);
                    own.remove(name);
                }
            }
        }
        let variables = self.exports(target, Exports { of_the_plan: &exported, own: &own }, printed)?;
        let environment = match to_captures {
            true => {
                let own = own.iter().map(|(name, exported)| (name.clone(), stands_over_a_run(exported))).collect();
                self.with_what_the_run_gives(variables, &exported, &own)
            }
            false => recipe::Environment { variables, shell: self.shell.clone() },
        };
        recipe::capture_command(command, capture.expanded, &self.dir, self.launcher(command)?, &environment)
    }

    /// [`Repo::environment`], with each `NAME=value` of `given` over it, which a step
    /// gives the command it starts itself.
    fn environment_with(&self, given: &[String]) -> Result<recipe::Environment> {
        let mut environment = self.environment()?;
        let given = given.iter().filter_map(|given| given.split_once('='));
        environment.variables.extend(given.map(|(name, value)| (name.to_string(), Some(value.to_string()))));
        Ok(environment)
    }

    /// The variables that are exported, with their values as the recipe of
    /// `target` is about to run: the commands that make one run now. One the run
    /// assigns is left out, and its commands do not run. `printed` says what the captures
    /// print that the values refer to.
    ///
    /// One that is being made of what a command prints has, for that command, the value the
    /// run's own environment has, or none.
    ///
    /// In a run that has no release version, a value made of it has nothing in its
    /// place. Which programs read a variable of their environment is not known, so
    /// no target is refused for one, as a target whose steps use the version is
    /// ([`refuse_without_a_version`]).
    fn exports(
        &self,
        target: &str,
        exports: Exports,
        printed: &mut Printed,
    ) -> Result<Vec<(String, Option<String>)>> {
        let mut out = Vec::new();
        let Exports { of_the_plan, own } = exports;
        let of_the_plan = of_the_plan.iter().filter(|(name, _)| !own.contains_key(*name));
        for (name, exported) in of_the_plan.chain(own) {
            if exported.is_withheld() {
                out.push((name.clone(), None));
                continue;
            }
            if !exported.overrides() && self.run_env.iter().any(|(given, _)| given == name) {
                continue;
            }
            if exported.is_the_command_lines() {
                out.push((name.clone(), None));
                continue;
            }
            if let Some(value) = self.exported_value(target, name, exported, exports, printed)? {
                out.push((name.clone(), Some(value)));
            }
        }
        Ok(out)
    }

    /// The value of `exported`, what is said of the variable `name`, for the recipe of
    /// `target`. `None` while it is being made.
    fn exported_value(
        &self,
        target: &str,
        name: &str,
        exported: &crate::plan::Exported,
        exports: Exports,
        printed: &mut Printed,
    ) -> Result<Option<String>> {
        use crate::plan::step::{bind_captures, capture_refs};
        let Some(_being_made) = BeingMade::begin(name) else { return Ok(None) };
        let versioned = |text: &str| match self.plan.version.is_empty() {
            true => text.replace(crate::plan::VERSION_REF, ""),
            false => text.to_string(),
        };
        let exported = exported.rewritten(&|text| Ok(versioned(text)))?;
        // What the captures print that it refers to, beside its own commands.
        let is_its_own = |name: &&str| name.parse::<usize>().is_ok_and(|n| (1..=exported.commands().len()).contains(&n));
        let mut named: Vec<(String, String)> = Vec::new();
        for other in exported.texts().flat_map(|text| capture_refs(text)).filter(|name| !is_its_own(name)) {
            if named.iter().any(|(there, _)| there == other) {
                continue;
            }
            let Some(text) = printed(other)? else { return Ok(None) };
            named.push((other.to_string(), text));
        }
        let commands: Vec<&crate::plan::step::Capture> = exported.commands().iter().collect();
        let made = run_captures(self, target, &commands, &named, exports, Some(&std::cell::RefCell::new(printed)))?;
        let value = bind_captures(exported.value(), &|n| {
            made.iter().chain(&named).find(|(there, _)| there == n).map(|(_, text)| text.clone())
        });
        Ok(Some(crate::plan::text::read(&value).into_owned()))
    }

    /// Run the commands that make what the plan exports, for the recipe of
    /// `target`, and hold what they gave for every process it starts, with what
    /// the target exports itself (`own`). `None` where every target has the same
    /// environment.
    fn exports_made(&self, target: &str, own: &ExportedVariables) -> Result<Option<ExportsHeld>> {
        if own.is_empty() && self.plan.exported.values().all(|exported| exported.commands().is_empty()) {
            return Ok(None);
        }
        let exports = Exports { own, ..self.exported_to_all() };
        let made = self.exports(target, exports, &mut self.printed_at_the_start())?;
        let own = own.iter().map(|(name, exported)| (name.clone(), stands_over_a_run(exported))).collect();
        let held = ExportsHeld(EXPORTS.with(|held| held.borrow_mut().replace((made, own))));
        crate::io::net::set_run_assignments(&self.environment()?.variables);
        Ok(Some(held))
    }
}

/// The executor's view of `repo` for this invocation ([`Repo::of_with`]), its
/// build started: the plan's captures have run, and the proxies a download goes
/// through are the ones a process a step starts would find in its environment.
fn started<'a>(repo: &'a OdkRepo, plan: &'a Plan, opts: &ExecOpts) -> Result<Repo<'a>> {
    let repo = Repo::of_with(repo, plan, opts);
    repo.read_folder_of(crate::spec::PLAN_FILE);
    plan_captures(&repo)?;
    if plan.exported.values().all(|exported| exported.commands().is_empty()) {
        crate::io::net::set_run_assignments(&repo.environment()?.variables);
    }
    Ok(repo)
}

/// The steps of `target` as they run, once the commands its capture step
/// names have run: `None` when it has no capture step and refers to no
/// capture of the plan.
///
/// The commands run here, in order, before any step of the target: what a
/// later step of the same target writes cannot change what they print. A
/// shell's command line takes the text as part of the line, to read as it
/// reads the rest. Any other step takes it as the text of one word, so a
/// command that printed what a shell would have read otherwise — nothing, or
/// several words where the capture stands unquoted, a quote or a `$` anywhere
/// — fails the target and is named.
///
/// What the recipe `gives` to the recipes run after it takes what the commands printed
/// as a command line does.
fn steps_with_captures(
    repo: &Repo,
    target: &str,
    steps: &[Step],
    gives: &mut BTreeMap<String, Option<String>>,
) -> Result<Option<Vec<Step>>> {
    use crate::plan::step::{bind_captures, capture_refs, Capture};
    let own: Vec<&Capture> = steps
        .iter()
        .filter_map(|s| match s {
            Step::Capture { commands } => Some(commands.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    let rest: Vec<Step> = steps.iter().filter(|s| !matches!(s, Step::Capture { .. })).cloned().collect();
    let mut refers = gives.values().flatten().any(|text| !capture_refs(text).is_empty());
    crate::spec::rewrite_step_strings(&rest, &mut |_, _, text| {
        refers |= !capture_refs(text).is_empty();
        Ok(None)
    })?;
    if own.is_empty() && !refers {
        return Ok(None);
    }
    let named = plan_captures(repo)?;
    let exported = exported_by(steps);
    let printed = run_captures(repo, target, &own, &named, Exports { own: &exported, ..repo.exported_to_all() }, None)?;
    let lookup = |n: &str| -> Option<(String, Option<&Capture>)> {
        match n.parse::<usize>() {
            Ok(i) => printed.iter().find(|(k, _)| k == n).map(|(_, v)| (v.clone(), own.get(i.wrapping_sub(1)).copied())),
            Err(_) => named.iter().find(|(k, _)| k == n).map(|(_, v)| {
                (v.clone(), repo.plan.captures.iter().find(|(k, _)| k == n).map(|(_, c)| c))
            }),
        }
    };
    let no_such = |name: &str| {
        anyhow::anyhow!(
            "target `{target}`: a step refers to `{}`, and the plan names no such capture",
            crate::plan::step::capture_ref(name)
        )
    };
    for text in gives.values_mut().flatten() {
        if let Some(name) = capture_refs(text).into_iter().find(|name| lookup(name).is_none()) {
            return Err(no_such(name));
        }
        *text = bind_captures(text, &|n| lookup(n).map(|(v, _)| v));
    }
    let exports = |step: &Step| matches!(step, Step::Export { .. });
    let (leading, rest): (Vec<Step>, Vec<Step>) = rest.into_iter().partition(exports);
    // The value of a variable is whatever text the command printed. One that states commands of
    // its own refers to those by their numbers, and they run for each environment it is part of
    // ([`Repo::exported_value`]).
    let as_printed = |exported: &crate::plan::Exported| {
        let its_own = |n: &str| n.parse::<usize>().is_ok() && !exported.commands().is_empty();
        exported.rewritten(&|text| Ok(bind_captures(text, &|n| lookup(n).filter(|_| !its_own(n)).map(|(v, _)| v))))
    };
    let leading = leading.into_iter().map(|step| match step {
        Step::Export { exported } => {
            let exported = exported.iter().map(|(name, exported)| Ok((name.clone(), as_printed(exported)?)));
            Ok(Step::Export { exported: exported.collect::<Result<_>>()? })
        }
        step => Ok(step),
    });
    let mut leading = leading.collect::<Result<Vec<Step>>>()?;
    let bound = crate::spec::rewrite_step_strings(&rest, &mut |position, field, text| {
        let names = capture_refs(text);
        if names.is_empty() {
            return Ok(None);
        }
        for name in names {
            let Some((value, capture)) = lookup(name) else { return Err(no_such(name)) };
            // A recipe line ends where the text of a file put in it has a newline.
            if value.contains('\n') && repo.builds() {
                bail!(
                    "target `{target}`: {} is several lines, and stands in one line of the recipe",
                    capture.map_or_else(|| format!("`{name}`"), Capture::shown)
                );
            }
            if position == crate::spec::StepText::ShellLine || !repo.builds() {
                continue;
            }
            let command = capture.map_or(name.to_string(), |c| c.shown());
            let ends_its_quotes = |c: char| match capture.is_some_and(|c| c.single_quoted) {
                true => c == '\'',
                false => QUOTED_SPECIALS.contains(&c),
            };
            if value.contains(ends_its_quotes) || (capture.is_some_and(|c| c.word) && !is_one_shell_word(&value)) {
                bail!(
                    "target `{target}`: `{command}` printed `{value}`, which a shell would not have read as \
                     the plain text of one word; the step takes it as that in its `{field}`"
                );
            }
        }
        Ok(Some(bind_captures(text, &|n| lookup(n).map(|(v, _)| v))))
    })?;
    leading.extend(bound);
    Ok(Some(leading))
}

/// The steps of `a` as its recipe starts ([`steps_with_captures`]), and what it gives to
/// the recipes run after it recorded ([`crate::plan::RecipeVariables::gives`]): it gives
/// that whatever comes of its steps. A variable the command line names stays what it
/// names it.
fn steps_as_it_starts(repo: &Repo, a: &ArtefactPlan) -> Result<Option<Vec<Step>>> {
    let mut gives = a.recipe_variables.gives.clone();
    let captured = steps_with_captures(repo, &a.target, &a.steps, &mut gives)?;
    let overrides = &a.recipe_variables.overrides;
    gives.retain(|name, _| overrides.contains(name) || !repo.run_env.iter().any(|(named, _)| named == name));
    repo.claims.give(&a.target, gives, overrides);
    Ok(captured)
}

/// The steps of a recipe as they run, once each file whose contents they refer to
/// ([`crate::plan::file_ref`]), or whose words they are made of
/// ([`crate::plan::Each::of_words`]), is read, and each text that only reads as a reference
/// ([`crate::plan::text`]) is as the recipe writes it: `None` when they have none of these.
///
/// The files are read here, as the recipe is about to run and what its target
/// needs is made. A step that refers to one that is not there, or that holds no
/// text the step can take, is refused in its place: that step fails, for want of
/// the file, and with it a command the recipe lets fail or a target nothing else
/// waits for.
fn steps_with_files(repo: &Repo, steps: &[Step]) -> Result<Option<Vec<Step>>> {
    let (mut refers, mut is_stated) = (false, false);
    crate::spec::rewrite_step_strings(steps, &mut |_, _, text| {
        refers |= crate::plan::reads_a_file(text);
        is_stated |= matches!(crate::plan::text::read(text), std::borrow::Cow::Owned(_));
        Ok(None)
    })?;
    let as_text = |steps: &[Step]| {
        crate::spec::rewrite_step_strings(steps, &mut |_, _, text| Ok(Some(crate::plan::text::read(text).into_owned())))
    };
    if !refers {
        return is_stated.then(|| as_text(steps)).transpose();
    }
    fn read(repo: &Repo, steps: &[Step]) -> Vec<Step> {
        steps.iter().flat_map(|step| with_words(repo, step)).map(|step| read_one(repo, &step)).collect()
    }
    // A step that holds others is read with nothing of theirs in it.
    fn with_words(repo: &Repo, step: &Step) -> Vec<Step> {
        if matches!(step, Step::MayFail(_) | Step::OrElse { .. } | Step::Branch { .. }) {
            return vec![step.clone()];
        }
        let is_plain = |word: &str| {
            let read = |c: &char| "$`\"'\\&;|<>()".contains(*c);
            match word.chars().find(read) {
                Some(c) => Some(format!("hold a `{c}` (`{word}`)")),
                None => no_plain_word(word, word, false).map(|why| why.replacen("holds", "hold", 1)),
            }
        };
        match crate::spec::step_with_words(step, &repo.dir, &is_plain) {
            Ok(steps) => steps,
            Err(e) => vec![Step::Refused { message: format!("{e:#}") }],
        }
    }
    fn read_one(repo: &Repo, step: &Step) -> Step {
        // The steps a step holds are each read, and refused, by themselves.
        let (alone, held) = match step {
            Step::MayFail(steps) => return Step::MayFail(steps.with(read(repo, steps))),
            Step::OrElse { steps, command, requires } => {
                let alone = Step::OrElse { steps: Vec::new(), command: command.clone(), requires: requires.clone() };
                (alone, (read(repo, steps), Vec::new()))
            }
            Step::Branch { condition, then_steps, else_steps } => {
                let alone = Step::Branch { condition: condition.clone(), then_steps: Vec::new(), else_steps: Vec::new() };
                (alone, (read(repo, then_steps), read(repo, else_steps)))
            }
            step => (step.clone(), Default::default()),
        };
        let bound = crate::spec::rewrite_step_strings(std::slice::from_ref(&alone), &mut |position, _, text| {
            if crate::plan::file_refs(text).is_empty() {
                return Ok(None);
            }
            if !repo.builds() {
                return Ok(Some(crate::plan::bind_files(text, &mut |file| Ok(repo.what_a_file_holds(file)))?));
            }
            let bound = crate::plan::bind_files(text, &mut |file| crate::spec::read_as_text(&repo.dir, file))?;
            // The reference is to the one word the file holds. A command line reads
            // it as it reads the rest of the line, and any other step as it stands.
            for file in crate::plan::file_refs(text) {
                let holds = crate::spec::read_as_text(&repo.dir, file)?;
                if let Some(why) = no_plain_word(&holds, &bound, position == crate::spec::StepText::ShellLine) {
                    bail!(
                        "{} {why}, and the step that refers to it as `{}` takes one plain word there",
                        repo.dir.join(file).display(),
                        crate::plan::file_ref(file)
                    );
                }
            }
            Ok(Some(bound))
        });
        match bound.map(|mut steps| steps.pop()) {
            Err(e) => Step::Refused { message: format!("{e:#}") },
            Ok(Some(Step::OrElse { command, requires, .. })) => Step::OrElse { steps: held.0, command, requires },
            Ok(Some(Step::Branch { condition, .. })) => {
                Step::Branch { condition, then_steps: held.0, else_steps: held.1 }
            }
            Ok(Some(step)) => step,
            Ok(None) => step.clone(),
        }
    }
    let with_files = read(repo, steps);
    Ok(Some(if is_stated { as_text(&with_files)? } else { with_files }))
}

/// Why `text`, which stands in the word `word`, is no single word that is taken as
/// it is, where it is none. A shell makes several words of one that holds a blank,
/// and file names of a pattern, except in an address: no file has such a name. In
/// the text of a command line (`in_a_line`) the pattern is the shell's to read.
fn no_plain_word(text: &str, word: &str, in_a_line: bool) -> Option<String> {
    if text.is_empty() {
        return Some("holds nothing".to_string());
    }
    if text.contains(char::is_whitespace) {
        return Some(format!("holds several words (`{text}`)"));
    }
    (!in_a_line && text.contains(['*', '?', '[']) && !word.contains("://"))
        .then(|| format!("holds a pattern of file names (`{text}`)"))
}

/// Whether a chained command hands on the ontology it was given as it was.
///
/// Terminality is a property of the COMMAND, not of a flag scan. These write
/// their own non-ontology output (a report, a diff, a directory of query
/// results) and pass the model through untouched; several have no `--output`
/// at all, so scanning for `-o` mis-classifies them and appends one. `verify`
/// is the case that matters: a `sparql_test` rule is `verify -i <src>
/// --queries … -O $(REPORTDIR)`, and `-O` does not match the scan, so
/// `--output <tmp>` would be appended to a command that has no such option and
/// clap would exit 2 — the QC check could not run at all.
/// `explain` is NOT terminal: the model it hands the next command is the
/// ontology of its justification axioms (empty when nothing needed
/// explaining), so the chain file it writes through the appended `--output`
/// is exactly that ontology and the pass-through would be wrong.
pub(crate) fn is_terminal_command(name: &str, args: &[String]) -> bool {
    const TERMINAL_COMMANDS: &[&str] = &[
        "report",
        "verify",
        "measure",
        "validate-profile",
        "diff",
        "export",
        "export-prefixes",
        "mirror",
        "check-rdfxml",
        "validate-id-ranges",
        "validate-patterns",
        // The queries of a dataset in a folder. Every other `query` is an op.
        "query",
        // A sub-make runs targets for their side effects; it threads no model
        // and takes no `--input`/`--output` of its own.
        "make",
    ];
    // `explain` is never terminal, whatever it names: its own `--output` saves
    // the ontology it was given, and the next command still receives its
    // justifications.
    TERMINAL_COMMANDS.contains(&name)
        || (name != "explain" && args.iter().any(|a| a == "-o" || a == "--output"))
}

/// Run a `OwlmakeCli` step *inside* a model pipeline.
///
/// owlmake exposes these as chained CLI commands that thread a model — UBERON's
/// `create-species-subset` prunes the ontology and the recipe's `reason … relax …
/// convert` continue from its result — so firing it for its side effects alone
/// would silently drop it out of the chain. Instead the in-flight model is written
/// to a temp file the command reads via `--input`, and its `--output` is captured
/// back into the pipeline.
///
/// A step that already names its own `--output` is terminal (`report`, `verify`
/// and `measure` write a report file, not an ontology): its options are left
/// exactly as recorded and the model passes through unchanged.
///
/// The command reads the ontology into a process of its own. The model is held
/// beside it only where the command hands none on and a later step goes on from
/// this one (`kept`).
#[allow(clippy::too_many_arguments)]
fn run_cli_robot_step(
    repo: &Repo,
    name: &str,
    args: &[String],
    environment: &[String],
    model: crate::model::Model,
    work: &Path,
    // The file the threaded model was loaded from, if any. A recorded `-i` that
    // names it is the rule's own `$<` and is served from memory; one that names
    // anything else is a command line reading its OWN input, and must read it.
    pipeline_input: Option<&Path>,
    // Whether the model this returns is used after the step.
    kept: bool,
) -> Result<crate::model::Model> {
    // A command that takes no ontology is given none and leaves none: to a make the recipe
    // starts, `-i` says something else. What a make is given are the names of targets,
    // wherever their files are.
    if !takes_an_ontology(name) {
        let mut argv = vec![name.to_string()];
        argv.extend(match is_sub_make(name) {
            true => args.to_vec(),
            false => resolve_published_argv(repo, args),
        });
        recipe::run_owlmake_args_printing_to(&argv, &repo.dir, &repo.environment_with(environment)?, console_file())
            .with_context(|| format!("step: {name}"))?;
        return Ok(model);
    }
    let mut model = model;
    let terminal = is_terminal_command(name, args);

    let unopened = model.unopened;
    let piped_in = StepFile::new(work, &format!("{name}-chain-in.ofn"));

    // The chain files are named relative to OWLMAKE's working directory (`work`
    // is a directory of the run's under `output_dir` or `repo.dir`), but the command runs
    // with `repo.dir` as ITS working directory — so a relative path handed over
    // as an argument is resolved against a different base and does not exist.
    // EFO's `sparql_test` is the case: owlmake wrote 162 MB to
    // `./src/ontology/<work>/verify-chain-in.ofn` and then told a child
    // running in `src/ontology` to open that same string, which resolves to
    // `src/ontology/src/ontology/…`. The QC gate could not run at all.
    //
    // Absolute paths cross the boundary unambiguously, whatever either base is.
    let arg_path = |p: &Path| -> String {
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir().map(|c| c.join(p)).unwrap_or_else(|_| p.to_path_buf())
        };
        abs.display().to_string()
    };

    // Point `--input` at the in-flight model (replacing the recipe's own `$<`,
    // which is only correct for the first step of a rule).
    let mut argv = vec![name.to_string()];
    let mut i = 0;
    let mut saw_input = false;
    // Whether a recorded `-i <path>` is the rule's own pipeline input. A rule with
    // more than one command line can name a different one — CL's `sparql_test` is
    // `verify -i $(SRCMERGED) …` followed by `verify -i cl-full.owl …` — and
    // serving that from the threaded model runs the first check twice and never
    // runs the second. With no pipeline input at all, the model IS the input,
    // unless there is no ontology either: then the command reads what it names,
    // and one that names nothing is given nothing.
    let threaded = pipeline_input.and_then(|p| p.canonicalize().ok());
    let is_threaded = |tok: &str| match &threaded {
        _ if unopened => false,
        None => true,
        Some(t) => repo.dir.join(tok).canonicalize().ok().as_ref() == Some(t),
    };
    while i < args.len() {
        if args[i] == "-i" || args[i] == "--input" {
            let recorded = args.get(i + 1).cloned().unwrap_or_default();
            if is_threaded(&recorded) {
                argv.push("--input".to_string());
                argv.push(arg_path(&piped_in));
            } else {
                argv.push("--input".to_string());
                argv.push(resolve_published_token(repo, &recorded));
            }
            saw_input = true;
            i += 2; // drop the recorded path
            continue;
        }
        // An output path names what this step writes; it is not resolved to a
        // copy of the artefact somewhere else.
        argv.push(if i > 0 && is_output_flag(&args[i - 1]) {
            args[i].clone()
        } else {
            resolve_published_token(repo, &args[i])
        });
        i += 1;
    }
    if !saw_input && !unopened {
        argv.push("--input".to_string());
        argv.push(arg_path(&piped_in));
    }

    let piped_out = StepFile::new(work, &format!("{name}-chain-out.ofn"));

    // The handed-over model is written as the root document alone: its
    // `Import(…)` declarations survive, the axioms they stand for do not. The
    // child therefore has to resolve the same closure the parent did, and the
    // repo's catalog is what resolves it — the chain file sits in owlmake's own
    // working directory, so there is no importing-file neighbour to fall back on.
    // What the steps have added to an import is in no file of the repository, so the
    // command is given those imports, and the catalog that leads to them.
    let gained = ChangedImports::written(repo, &model, &argv, work)?;
    // No import says what a closure that outlives the ontology's imports is of: the
    // file of the ontology names its documents, those with what the steps added among
    // them.
    let named = gained.as_ref().and_then(|gained| gained.stand_in(&mut model));
    if !unopened {
        crate::io::hand_on(&mut model, &piped_in)?;
    }
    if let (Some(named), Some(closure)) = (named, &mut model.imports_closure) {
        closure.documents = named;
    }
    if let Some(gained) = &gained {
        match argv.iter().position(|a| a == "--catalog") {
            Some(named) if named + 1 < argv.len() => argv[named + 1] = arg_path(&gained.catalog),
            _ => argv.extend(["--catalog".to_string(), arg_path(&gained.catalog)]),
        }
    }
    if let Some(at) = argv.windows(2).position(|w| w[0] == "--catalog" && w[1] == crate::plan::CATALOG_BESIDE_EACH) {
        // The file the line names is in a folder of the repository, wherever the command is
        // given its ontology from.
        argv.drain(at..at + 2);
        let file = args.windows(2).find(|w| matches!(w[0].as_str(), "--input" | "-i")).map(|w| w[1].as_str());
        let beside = file.and_then(crate::plan::catalog_beside).map(|beside| repo.dir.join(beside));
        argv.extend(beside.filter(|b| repo.is_file(b)).into_iter().flat_map(|b| ["--catalog".to_string(), arg_path(&b)]));
    } else if !argv.iter().any(|a| a == "--catalog") {
        if let Some(cat) = repo.plan.catalog_file.as_deref() {
            let p = repo.dir.join(cat);
            if p.exists() {
                argv.push("--catalog".to_string());
                argv.push(arg_path(&p));
            }
        }
    }

    // The model the command hands on is captured as its `--output` — except
    // `explain`'s, which saves the ontology it was given: a `convert` after it
    // writes what it hands on instead. Nothing is captured of one whose
    // justifications no step goes on from.
    if !terminal && (kept || name != "explain") {
        if name == "explain" {
            argv.push("convert".to_string());
        }
        argv.push("--output".to_string());
        argv.push(arg_path(&piped_out));
    }

    let imports_changed = match terminal {
        true => Default::default(),
        false => std::mem::take(&mut model.imports_changed),
    };
    if !terminal || !kept {
        let_go(&mut model);
    }

    recipe::run_owlmake_args_printing_to(&argv, &repo.dir, &repo.environment_with(environment)?, console_file())
        .with_context(|| format!("step: robot {name}"))?;

    if terminal || !kept {
        return Ok(model);
    }
    // A command that wrote nothing to go on from leaves the ontology it was given.
    let mut handed_on = crate::io::take_back(if piped_out.exists() { &piped_out } else { &piped_in })?;
    crate::cmd::read_outliving_closure(&mut handed_on)?;
    cmd::set_imports_apart(&mut handed_on);
    // The next step that needs the closure is given it anew.
    handed_on.imports_apart = None;
    handed_on.imports_changed = imports_changed;
    Ok(handed_on)
}

/// The imports of a pipeline's model that its steps have changed
/// ([`crate::model::ImportsChanged`]), written with them for a command that reads the
/// model's imports closure from files.
struct ChangedImports {
    /// The catalog the command finds the imports by: these, and every other import where
    /// it was.
    catalog: StepFile,
    /// Each with the file that holds it.
    documents: Vec<(crate::model::ImportSource, StepFile)>,
}

impl ChangedImports {
    /// Those of `model`, for the command line `argv`; none where its imports are as
    /// their files state them.
    fn written(repo: &Repo, model: &crate::model::Model, argv: &[String], work: &Path) -> Result<Option<ChangedImports>> {
        let sources = model.imports_changed.sources();
        if sources.is_empty() {
            return Ok(None);
        }
        let named = argv.iter().position(|a| a == "--catalog").and_then(|i| argv.get(i + 1)).map(|c| repo.dir.join(c));
        let mut catalog = match &named {
            Some(file) => read_catalog(file.parent().unwrap_or(&repo.dir), file),
            None => load_catalog_planned(repo),
        };
        let mut documents = Vec::new();
        for source in sources {
            let mut import = match &source.path {
                Some(path) => crate::io::load_import(path)?,
                None => crate::io::load_import_iri(&source.iri)?,
            };
            model.imports_changed.give(source, &mut import);
            let file = StepFile::new(work, "import.ofn");
            crate::io::save_as(&mut import, &file, crate::io::Format::Functional)?;
            for path in catalog.values_mut().filter(|path| crate::model::ImportSource::file(path).is_of(source)) {
                *path = file.to_path_buf();
            }
            let (iri, version) = crate::cmd::annotate::ontology_iris(&import);
            for iri in iri.into_iter().chain(version).chain([source.iri.clone()]) {
                catalog.insert(iri, file.to_path_buf());
            }
            documents.push((source.clone(), file));
        }
        let file = StepFile::new(work, "catalog.xml");
        std::fs::write(&*file, crate::cmd::catalog_text(&catalog)?)?;
        Ok(Some(ChangedImports { catalog: file, documents }))
    }

    /// Have the closure of `model` that outlives its imports
    /// ([`crate::model::ImportsClosure::outlives_imports`]) name these files for the
    /// documents they hold, and give back what it named; `None` where it has none.
    fn stand_in(&self, model: &mut crate::model::Model) -> Option<Vec<crate::model::ImportSource>> {
        let closure = model.imports_closure.as_mut().filter(|closure| closure.outlives_imports)?;
        let named = closure.documents.clone();
        for document in &mut closure.documents {
            if let Some((_, file)) = self.documents.iter().find(|(source, _)| source.is_of(document)) {
                document.path = Some(file.to_path_buf());
            }
        }
        Some(named)
    }
}

/// The command text a step would run, for deciding whether it touches a given
/// file. `Op`/`File`/`Branch` steps have no command line of their own.
fn step_command_text(step: &Step) -> Option<String> {
    match step {
        Step::Shell { command: c, .. } => Some(c.clone()),
        Step::Jq(args) | Step::Sssom(args) => Some(args.join(" ")),
        Step::OwlmakeCli { name, args, .. } => Some(format!("{name} {}", args.join(" "))),
        _ => None,
    }
}

/// Whether a path `step` spells is `target`. A command line that changes folder
/// may name the target by its file name alone.
fn names_target<'r>(repo: &'r Repo, step: &Step, target: &'r str) -> impl Fn(&str) -> bool + 'r {
    let elsewhere = matches!(step, Step::Shell { command, .. } if command.split_whitespace().any(|w| w == "cd"));
    let base = Path::new(target).file_name().and_then(|s| s.to_str()).filter(|_| elsewhere);
    move |path| names_one_file(repo, path, target) || base == Some(path)
}

/// What `step`, which is no ontology command, does with the file of `target`.
fn use_of_target(repo: &Repo, step: &Step, target: &str) -> FileUse {
    FileUse::of(step, &names_target(repo, step, target))
}

/// Whether what a step writes of `target` is left to the write at the end of the
/// steps, given that there is one: no step of `later` goes on past it.
fn left_to_the_end(repo: &Repo, later: &[Step], target: &str) -> bool {
    !goes_on_past(later, &|path| names_one_file(repo, path, target))
}

/// Whether `steps` read the model they are handed: an op, a command step that
/// threads it, or a branch or tolerated command holding one, before the next
/// invocation boundary (whose steps start from a model of their own). A
/// tolerated command that opens an invocation of its own reads nothing it is
/// handed, but the steps after it may: a failed command leaves the model as it
/// was before it.
fn model_read_by(steps: &[Step]) -> bool {
    for step in steps {
        match step {
            Step::Boundary { .. } => return false,
            Step::Op(_) | Step::Partial { .. } => return true,
            Step::OwlmakeCli { name, .. } if !takes_an_ontology(name) => {}
            Step::OwlmakeCli { .. } => return true,
            Step::Branch { then_steps, else_steps, .. } => {
                if model_read_by(then_steps) || model_read_by(else_steps) {
                    return true;
                }
            }
            Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => {
                if model_read_by(steps) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Whether `steps` have a use for the model they are handed: one of them reads it
/// ([`model_read_by`]), or a command among them works on the target, which is the
/// model until it is written.
fn model_used_by(repo: &Repo, steps: &[Step], target: Option<&str>) -> bool {
    let of_this_invocation = steps.iter().take_while(|s| !matches!(s, Step::Boundary { .. }));
    model_read_by(steps)
        || target.is_some_and(|t| of_this_invocation.into_iter().any(|s| use_of_target(repo, s, t).needs))
}

/// Whether the model a step leaves is used after it: by the steps that follow
/// (`later`), or, where none of them starts a new invocation, by the caller of a
/// pipeline that uses the model it returns (`by_caller`).
fn goes_on_from(repo: &Repo, later: &[Step], target: Option<&str>, by_caller: bool) -> bool {
    model_used_by(repo, later, target)
        || (by_caller && !later.iter().any(|s| matches!(s, Step::Boundary { .. })))
}

/// Whether the commands of an invocation read `input`, the file it opens, themselves:
/// each of `steps`, up to the next invocation, that works on an ontology is a command
/// that names the file as its own input, and nothing after them goes on from it
/// (`by_caller`, as in [`goes_on_from`]). The file is then not read here, written again
/// for the command and read a second time.
fn read_by_the_commands(repo: &Repo, steps: &[Step], target: Option<&str>, by_caller: bool, input: &Path) -> bool {
    fn commands_of<'s>(steps: &'s [Step], out: &mut Vec<&'s Step>) {
        for step in steps {
            match step {
                Step::MayFail(list) => commands_of(list, out),
                step => out.push(step),
            }
        }
    }
    let next = steps.iter().position(|s| matches!(s, Step::Boundary { .. }));
    if by_caller && next.is_none() {
        return false;
    }
    let mut commands = Vec::new();
    commands_of(&steps[..next.unwrap_or(steps.len())], &mut commands);
    let names_it = |args: &[String]| {
        let mut inputs = args.windows(2).filter(|two| two[0] == "-i" || two[0] == "--input").map(|two| &two[1]);
        let (Some(one), None) = (inputs.next(), inputs.next()) else { return false };
        recipe::same_file(&repo.dir.join(resolve_published_token(repo, one)), input)
    };
    let mut reads = false;
    // Whether a command has handed on an ontology, which is then the target until a
    // step puts that on disk.
    let mut in_hand = false;
    commands.into_iter().all(|step| match step {
        Step::OwlmakeCli { name, args, .. } if takes_an_ontology(name) => {
            reads = true;
            in_hand |= !is_terminal_command(name, args);
            names_it(args)
        }
        step => !model_used_by(repo, std::slice::from_ref(step), target.filter(|_| in_hand)),
    }) && reads
}

/// Let go of a model that nothing reads again, and give its memory back: a command
/// the build starts next reads an ontology into a process of its own, beside what
/// this one holds.
fn let_go(model: &mut crate::model::Model) {
    if model.unopened {
        return;
    }
    drop(std::mem::replace(model, crate::model::Model::unopened()));
    crate::give_memory_back();
}

/// Run a file operation from *inside* a model pipeline, as
/// [`run_shell_step_in_pipeline`] runs a command: one that works on the target
/// finds it on disk, and a later ontology command that goes on from the model is
/// given the file the operation left there. With nothing left to hand it to, a
/// target whose extension merely looks like an ontology must not be parsed as
/// one: `tmp/obo.epm.json` is a prefix map that a `.json` reader rejects, and the
/// recipe that copies it has no later op.
#[allow(clippy::too_many_arguments)]
fn run_file_step_in_pipeline(
    repo: &Repo,
    step: &Step,
    op: &recipe::FileOp,
    model: crate::model::Model,
    target: Option<&str>,
    target_in_model: bool,
    format: Option<crate::io::Format>,
    read_back: bool,
) -> Result<crate::model::Model> {
    let mut model = model;
    let used = target.map(|t| (t, use_of_target(repo, step, t)));
    if let Some((t, _)) = used.filter(|(_, used)| used.needs && target_in_model) {
        write_part_way(repo, &mut model, t, format)?;
    }
    run_file_op(repo, op)?;
    match used {
        Some((t, used)) if used.writes && read_back && crate::io::Format::from_path(Path::new(t)).is_ok() => {
            crate::io::load(&repo.dir.join(t)).with_context(|| format!("re-reading {t} after a file was put there"))
        }
        _ => Ok(model),
    }
}

/// Run an out-of-pipeline step from *inside* a model pipeline.
///
/// The pipeline holds the ontology in memory while a shell command works on
/// files. When the command works on the rule's own target and the steps before it
/// left the target in the model ([`Made::InModel`]), the model is written there
/// first, as the document the closing write would make of it. What the command
/// leaves there is the target from then on, whatever it is: a line added to it
/// that no ontology holds, or another date. Where an ontology command after it
/// goes on from the model, the target is read back for it, so a `perl`/`sed` pass
/// can sit between two native ops instead of forcing the whole rule out to a
/// recipe replay. When the command only touches side files — which is the common
/// case, e.g. EFO's mondo import deriving its HGNC exclusion list — nothing is
/// serialized and the model passes through untouched.
#[allow(clippy::too_many_arguments)]
fn run_shell_step_in_pipeline(
    repo: &Repo,
    step: &Step,
    model: crate::model::Model,
    target: Option<&str>,
    work: &Path,
    // Whether the target is in the model rather than on disk. Where it is on disk
    // the command is given the bytes the steps before it left there: MONDO's second
    // `filtered.obo` perl reads `$@`, and rendering the model over it would hand
    // that perl owlmake's OBO output instead of the first perl's.
    target_in_model: bool,
    pipeline_input: Option<&Path>,
    // The format the recipe writes its target in. A command that edits the target
    // in place was written against THAT text — `sed` over functional syntax finds
    // nothing in RDF/XML — so the target is put on disk for it in that format, not
    // in whichever one its file name suggests.
    format: Option<crate::io::Format>,
    // Whether an ontology command after this step goes on from the model. Only
    // then is a target the command worked on read back: a file whose extension
    // merely looks like an ontology (a `.json` data product) is not parsed as one.
    read_back: bool,
    // Whether the model this returns is used after the step.
    kept: bool,
) -> Result<crate::model::Model> {
    let mut model = model;
    // A chained command step threads the model rather than touching files.
    if let Step::OwlmakeCli { name, args, environment, .. } = step {
        return run_cli_robot_step(repo, name, args, environment, model, work, pipeline_input, kept);
    }
    // A `test`/`[` command asks whether the target is there; handing it the
    // pipeline's model would answer by writing the file it asks about, and the
    // `|| touch $@` that follows a stamped component's test would never run.
    let status_test = step_command_text(step).is_some_and(|c| recipe::is_status_test(&c));
    // Only an ontology target can be round-tripped; a rule writing a `.tsv` has no
    // model on disk for the command to read or rewrite. And the command must work
    // on the target, not merely write it anew: MONDO's `mondo.obo` step is
    // `grep -v ^owl-axioms $@.tmp.obo > $@`, a text filter over a file the
    // preceding convert already finished writing, and nothing re-parses there.
    let worked_on = target
        .filter(|t| !status_test && crate::io::Format::from_path(Path::new(t)).is_ok())
        .map(|t| (t, use_of_target(repo, step, t)))
        .filter(|(_, used)| used.needs);
    let Some((target, used)) = worked_on else {
        run_shell_step_of(repo, step, target)?;
        return Ok(model);
    };
    let path = repo.dir.join(target);
    // The command gets the ontology the steps before it made. With none made, the
    // target is as those steps left it on disk, or the command's own to write
    // (UBERON's `… && ln -f -s ../mirror/ncbitaxondisjoints.owl $@`).
    let handed_over = target_in_model && !model.is_empty();
    if handed_over {
        write_part_way(repo, &mut model, target, format)?;
    } else if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if !kept {
        let_go(&mut model);
    }
    if let Err(e) = run_shell_step_of(repo, step, Some(target)) {
        // What was handed to the command is not the target, and left in place it
        // would count as one built.
        if handed_over {
            let _ = std::fs::remove_file(&path);
        }
        return Err(e);
    }
    // One that only shows the target (`cat $@`) left it as it was, and the model
    // stays as the steps before it made it, which holds more than a reading of the
    // file does.
    if !read_back || (handed_over && !used.writes) || !path.exists() {
        return Ok(model);
    }
    crate::io::load(&path)
}

/// Whether the condition of a branch holds. A file test reads the file system
/// (paths relative to the ontology dir); any other test is a command line,
/// run as a step's command lines are and decided by whether it succeeds.
fn eval_condition(repo: &Repo, cond: &crate::plan::step::Condition) -> Result<bool> {
    use crate::plan::step::Condition;
    let p = |f: &str| repo.dir.join(f);
    Ok(match cond {
        Condition::FileExists(f) => p(f).exists(),
        Condition::FileNonEmpty(f) => std::fs::metadata(p(f)).map(|m| m.len() > 0).unwrap_or(false),
        Condition::FileMissing(f) => !p(f).exists(),
        Condition::DirExists(f) => p(f).is_dir(),
        Condition::Shell(c) => recipe::shell_test(c, &repo.dir, repo.launcher(c)?, &repo.environment()?)?,
    })
}

/// Run a step pipeline over `model`, threading the model through each `Op` and
/// recursing into `Branch` steps (the condition is evaluated natively; the
/// matching body runs in the same pipeline). Out-of-pipeline steps run in place
/// via [`run_shell_step_in_pipeline`], so one shell line does not cost the rule
/// its native execution. `target` is the rule's output path (relative to the
/// ontology dir), needed only so a shell step that rewrites it round-trips.
/// `OM_DUMP_STEPS=<substring>`: write the PIPED model after each step of a
/// matching target, as `<OM_DUMP_DIR>/<n>-<file>`. A step can be byte-perfect on a
/// FILE and behave differently on a piped model — re-reading an RDF/XML
/// intermediate creates declarations the piped model never had (242 object
/// properties in the `-basic` chain) — so a stepwise reproduction from disk does
/// not prove the pipeline.
fn dump_step(target: &str, model: &crate::model::Model) {
    let Ok(want) = std::env::var("OM_DUMP_STEPS") else { return };
    if !target.contains(want.trim()) {
        return;
    }
    let dir = std::env::var("OM_DUMP_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let base = Path::new(target)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "target".to_string());
    let n = DUMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = Path::new(&dir).join(format!("{n:02}-{base}"));
    let mut m = model.clone();
    let _ = crate::io::save(&mut m, &path);
    crate::status!("step dump: {}", path.display());
}

/// The catalog an invocation that names one finds its documents' imports by, as
/// long as the invocation lasts.
struct OpenedBy {
    catalog: BTreeMap<String, PathBuf>,
    _through: crate::io::imports::Given,
}

impl OpenedBy {
    /// The catalog `file`. One that is not there names nothing.
    fn catalog(repo: &Repo, file: &str) -> OpenedBy {
        let path = repo.dir.join(file);
        if !repo.is_file(&path) {
            status!("catalog {file} is not a file: imports are read without a catalog");
        }
        let catalog = read_catalog(path.parent().unwrap_or(&repo.dir), &path);
        let _through = crate::io::imports::read_through(planned_places(repo, &catalog));
        OpenedBy { catalog, _through }
    }

    /// The catalog a step names, for the document it opens at `file`: the file it names, or
    /// the one beside the document ([`crate::plan::CATALOG_BESIDE_EACH`]), which a folder
    /// may well be without.
    fn for_file(repo: &Repo, named: &str, file: Option<&Path>) -> OpenedBy {
        if named != crate::plan::CATALOG_BESIDE_EACH {
            return OpenedBy::catalog(repo, named);
        }
        let folder = file.and_then(Path::parent).filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(&repo.dir);
        let path = folder.join(crate::plan::CONVENTIONAL_CATALOG);
        let catalog = match repo.is_file(&path) {
            true => read_catalog(folder, &path),
            false => BTreeMap::new(),
        };
        let _through = crate::io::imports::read_through(planned_places(repo, &catalog));
        OpenedBy { catalog, _through }
    }
}

/// The imports closure of the ontology a pipeline works on, read when a step or
/// the write of the target first needs it, and once.
#[derive(Default)]
struct Closure {
    read: Option<Option<crate::model::Model>>,
    /// How much of what the steps have done to the imports it holds
    /// ([`crate::model::ImportsChanged`]).
    changed: usize,
}

impl Closure {
    /// What `model` imports, in one model, as the steps so far have left it;
    /// `None` when it imports nothing.
    fn of(
        &mut self,
        repo: &Repo,
        model: &crate::model::Model,
        catalog: &BTreeMap<String, PathBuf>,
    ) -> Result<Option<&crate::model::Model>> {
        match &mut self.read {
            None => self.read = Some(load_closure(repo, model, catalog)?),
            Some(None) => {}
            Some(Some(closure)) => model.imports_changed.give_closure(self.changed, closure),
        }
        self.changed = model.imports_changed.len();
        Ok(self.read.as_ref().and_then(Option::as_ref))
    }

    /// What `op` works over besides `model`: the closure, for an op that reasons
    /// or that looks for the replacements of deprecated entities, and a model that
    /// has one.
    fn for_op(
        &mut self,
        repo: &Repo,
        op: &Op,
        model: &crate::model::Model,
        catalog: &BTreeMap<String, PathBuf>,
    ) -> Result<Option<&crate::model::Model>> {
        match op {
            Op::Reason { .. } | Op::Reduce { .. } | Op::Materialize { .. } | Op::Repair { invalid_references: true, .. }
            | Op::MergeEquivalentSets { .. }
                if model_has_closure(model) =>
            {
                self.of(repo, model, catalog)
            }
            _ => Ok(None),
        }
    }
}

/// Sequence number for `OM_DUMP_STEPS` dumps.
static DUMP_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

fn run_steps(
    repo: &Repo,
    steps: &[Step],
    model: crate::model::Model,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
    target: Option<&str>,
    // Whether the caller serializes the returned model to the target afterwards,
    // where these steps leave the target to it. When it does, a command's closing
    // `-o $@` is that write; when it does not, the step writes the file itself.
    writes_model_after: bool,
    // Whether steps that follow these go on from the model they return. A target
    // a step works on is read back as an ontology only for such a reader (see
    // `run_shell_step_in_pipeline`).
    model_read_after: bool,
    // Whether the caller uses the model they return at all: goes on from it, or
    // writes it.
    model_kept: bool,
    // The file the model handed in was loaded from, if any — see `apply_op`.
    pipeline_input: Option<&Path>,
    // Where the target stands, as the steps before these left it and then as
    // these leave it.
    made: &mut Made,
) -> Result<crate::model::Model> {
    let mut model = model;
    if let Some(t) = target {
        prime_banner_docs(repo, &mut model, catalog, t, steps)?;
    }
    // The file the CURRENT invocation's model was loaded from. It changes at every
    // `Boundary`, so it is state rather than a parameter: the ops after a boundary
    // must see the new invocation's input, not the one the caller opened with.
    let mut pipe: Option<PathBuf> = pipeline_input.map(|p| p.to_path_buf());
    // So does the catalog the invocation's documents find their imports by.
    let planned = catalog;
    let mut opened_by: Option<OpenedBy> = None;
    let mut closure = Closure::default();
    for (step_ix, step) in steps.iter().enumerate() {
        let catalog = opened_by.as_ref().map_or(planned, |by| &by.catalog);
        let before = *made;
        // Whether the caller's write stands in for this step's own write of the
        // target. It does unless a later step goes on past it.
        let later = &steps[step_ix + 1..];
        let closing_write_follows = writes_model_after && target.is_some_and(|t| left_to_the_end(repo, later, t));
        let read_back = model_read_after || model_read_by(later);
        // What was put at the target is what it stays, whatever ontology is in hand.
        let in_model = target.filter(|_| *made != Made::Put);
        let kept = goes_on_from(repo, later, in_model, model_kept);
        if !kept && !model_used_by(repo, std::slice::from_ref(step), in_model) {
            let_go(&mut model);
        }
        match step {
            // A new invocation. It shares nothing with the last but files, so the
            // model it starts from is its OWN `--input` — never what the previous
            // command line happened to leave in memory.
            Step::Boundary { input, catalog: named } => {
                // Its input may be a file this run is still to make, by whatever
                // commands that takes.
                let_go(&mut model);
                // A new command line is a new run, so its blank nodes number from
                // the start again.
                crate::io::reset_anon_counter();
                // The one before is put back first.
                drop(opened_by.take());
                let opens = input.as_deref().filter(|input| !is_url(input)).map(|input| repo.dir.join(input));
                opened_by = named.as_deref().map(|named| OpenedBy::for_file(repo, named, opens.as_deref()));
                let catalog = opened_by.as_ref().map_or(planned, |by| &by.catalog);
                match input.as_deref() {
                    Some(first) => {
                        pipe = match is_url(first) {
                            true => None,
                            false => step_input(repo, first, "invocation input")?,
                        };
                        model = match pipe.as_deref() {
                            Some(file) if read_by_the_commands(repo, later, target, model_kept, file) => {
                                crate::model::Model::unopened()
                            }
                            file => open_invocation(repo, first, file, later, catalog)?,
                        };
                    }
                    // An invocation that names no input of its own starts from
                    // nothing; its steps build the model themselves.
                    None => {
                        model = crate::model::Model::unopened();
                        pipe = None;
                    }
                }
                // Another document has a closure of its own.
                closure = Closure::default();
                if let Some(t) = target {
                    prime_banner_docs(repo, &mut model, catalog, t, steps)?;
                }
            }
            Step::Op(op) | Step::Partial { op, .. } => {
                // The documents the banners draw on survive a step that builds
                // its result afresh.
                let before = BannerDocs::of(&model);
                let cl = closure.for_op(repo, op, &model, catalog)?;
                let written = convert_format(repo, op, target, steps);
                model = apply_op(repo, op, model, catalog, work, cl, pipe.as_deref(), written)?;
                before.hand_on(repo, &mut model, catalog, target, steps)?;
                if let Some(t) = target {
                    dump_step(t, &model);
                }
                write_step_output(repo, op, &mut model, target, closing_write_follows)?;
            }
            Step::Branch { condition, then_steps, else_steps } => {
                let body = if eval_condition(repo, condition)? { then_steps } else { else_steps };
                model = run_steps(
                    repo,
                    body,
                    model,
                    catalog,
                    work,
                    target,
                    closing_write_follows,
                    read_back,
                    kept,
                    pipe.as_deref(),
                    made,
                )?;
                continue;
            }
            // `cmd || true`: one command, which the first of its steps to fail
            // ends. The model is kept aside so a failed command leaves the
            // pipeline exactly as it was rather than half-applied, and the failure
            // is REPORTED: the recipe tolerates it, which is not a reason for the
            // build to be quiet about having done less than it says.
            //
            // The command writes each file it names itself, its target included:
            // no closing write stands in for its own (see `step_writes_target`),
            // so a file the command did not reach is not written. A target it
            // names is then absent, as the recipe allows.
            Step::MayFail(cmd) => {
                let spare = kept.then(|| model.clone()).unwrap_or_else(crate::model::Model::unopened);
                model = match run_steps(
                    repo,
                    cmd,
                    model,
                    catalog,
                    work,
                    target,
                    false,
                    read_back,
                    kept,
                    pipe.as_deref(),
                    made,
                ) {
                    Ok(m) => m,
                    Err(e) if started::is_refused(&e) => return Err(e),
                    Err(e) => {
                        let what: Vec<String> = cmd.iter().map(Step::label).collect();
                        status!("(tolerated) {}: {e:#}", what.join(", "));
                        *made = before;
                        spare
                    }
                };
                continue;
            }
            // `LIST || command`: the list is one command, as a tolerated one is,
            // and where one of its steps fails `command` runs in its place. That
            // IS the error path, so its own exit status decides the outcome: a
            // `|| { cat $@ && exit 1; }` re-raises, while a `|| <recovery>` that
            // succeeds means the recipe line succeeded.
            Step::OrElse { steps: list, command, .. } => {
                let answer = [crate::odk::robot::answering_step(command)];
                let spare = (kept || model_used_by(repo, &answer, in_model))
                    .then(|| model.clone())
                    .unwrap_or_else(crate::model::Model::unopened);
                model = match run_steps(
                    repo,
                    list,
                    model,
                    catalog,
                    work,
                    target,
                    false,
                    read_back,
                    kept,
                    pipe.as_deref(),
                    made,
                ) {
                    Ok(m) => m,
                    Err(e) if started::is_refused(&e) => return Err(e),
                    Err(failed) => {
                        if list.iter().any(works_on_model) {
                            let what: Vec<String> = list.iter().map(Step::label).collect();
                            status!("(answered by `{command}`) {}: {failed:#}", what.join(", "));
                        }
                        *made = before;
                        match run_steps(
                            repo,
                            &answer,
                            spare,
                            catalog,
                            work,
                            target,
                            false,
                            read_back,
                            kept,
                            pipe.as_deref(),
                            made,
                        ) {
                            Ok(m) => m,
                            Err(e) => return Err(failed.context(format!("`{command}`, which answers for it, failed too ({e:#})"))),
                        }
                    }
                };
                continue;
            }
            // A file operation runs where it stands, a `cp`/`mv` onto this target
            // among them: MONDO's `filtered.obo` recipe runs two perl filters,
            // each `… > $@.tmp && mv $@.tmp $@`, and only then an op pipeline
            // reading `$@`, which works on what the two moves left there.
            Step::File(op) => {
                model = run_file_step_in_pipeline(
                    repo,
                    step,
                    op,
                    model,
                    target,
                    before == Made::InModel,
                    target.and_then(|t| steps_format(repo, t, steps)),
                    read_back,
                )?;
            }
            // A run comes this far only past a line that did not fail.
            Step::NextLine => {}
            Step::UnsupportedSubcommand(name) => {
                bail!("recipe names the ontology subcommand `{name}`, which owlmake does not implement")
            }
            Step::UnsupportedOptions { command, options } => {
                bail!("recipe gives `{command}` options owlmake does not read: {}", options.join(", "))
            }
            Step::Refused { message } => bail!("{message}"),
            // The commands a target captures have run, and its steps been
            // rewritten with what they printed, before any step is reached.
            Step::Capture { .. } | Step::Export { .. } | Step::Rule { .. } => {
                bail!("internal: a step that leads a recipe reached the steps it is run ahead of")
            }
            s if is_shell_step(s) => {
                model = run_shell_step_in_pipeline(
                    repo,
                    s,
                    model,
                    target,
                    work,
                    before == Made::InModel,
                    pipeline_input,
                    target.and_then(|t| steps_format(repo, t, steps)),
                    read_back,
                    kept,
                )?;
            }
            // A recorded subcommand owlmake cannot run fails by NAME, not as an
            // "internal" error: the plan says exactly which command the recipe
            // wanted, and that is the message the failure has to carry.
            Step::UnsupportedSubcommand(name) => {
                bail!("unsupported ontology subcommand `{name}`: this step has no owlmake implementation")
            }
            other => bail!("internal: uncovered step reached executor: {}", other.label()),
        }
        if let Some(t) = target {
            *made = before.after(step, &names_target(repo, step, t), closing_write_follows);
        }
    }
    Ok(model)
}

/// The directory mirrors live in — the plan's `$(MIRRORDIR)` when the repo sets
/// one, the conventional `mirror/` otherwise.
fn mirror_dir(repo: &Repo) -> PathBuf {
    repo.dir.join(mirror_dir_name(repo))
}

/// The mirror directory as the build configuration names it.
fn mirror_dir_name<'r>(repo: &'r Repo) -> &'r str {
    mirror_dir_of(repo.plan)
}

/// The mirror directory `plan` names.
fn mirror_dir_of(plan: &Plan) -> &str {
    let d = plan.variables.get("MIRRORDIR").map_or("", |d| d.trim());
    if d.is_empty() { "mirror" } else { d }
}

/// The phony target that fetches the mirror of the import `id`.
fn mirror_name(id: &str) -> String {
    format!("mirror-{id}")
}

/// The name the mirror of the import `id` is claimed under while it is made.
fn mirror_claim(id: &str) -> String {
    format!("\u{1}mirror:{id}")
}

/// Produce `mirror/<id>.owl` for one import, and return its path.
///
/// This is the ONLY thing that makes a mirror. `mirror/<id>.owl` carries no plan
/// rule of its own (see `native_mirror_targets`); what a mirror IS lives on the
/// import: `source` says where the bytes come from and `mirror_steps` says what
/// the repo does to them before they become the mirror. A mirror is not a plain
/// download — the mirror rule runs the file through a `convert`, and a
/// `make_base` product through `remove --axioms external --base-iri <base>` —
/// so writing the wire bytes straight to `mirror/<id>.owl` builds the module from
/// the wrong ontology.
///
/// `refresh` is this run's `MIR`: false pins whatever is on disk, true re-runs the
/// pipeline. Each mirror is built at most once per run.
///
/// One that fails is recorded as failed, so that whatever else is made from it in the run
/// fails with it, and is not made from the mirror an earlier run left.
fn ensure_mirror(repo: &Repo, imp: &crate::plan::ImportPlan, refresh: bool) -> Result<PathBuf> {
    // One a rule of the plan makes is made again under `-B`, as any file is. One the
    // plan has only an address for is fetched where the run asks for the mirrors.
    let mirror = mirror_file(repo.plan, imp);
    let has_a_rule = !imp.mirror_steps.is_empty() || imp.source == "<custom mirror script>";
    let pin = mirror_pin(repo, imp);
    let anyway = has_a_rule && made_again_anyway(repo, &mirror);
    // A run that fetches the mirrors makes one of a plain rule as it makes any file:
    // where it is absent, or older than a file the rule is made from. OBA's
    // `mirror/obi.owl: tmp/obi_mireot_terms.txt` is such a rule, and a build that finds
    // the mirror up to date leaves it. `--rebuild mirrors` asks for each to be made.
    let by_its_age = made_by_a_plain_rule(repo, imp) && !repo.rebuilds("mirrors");
    // One made from what is no file is made again in every run that does not keep it, also
    // where a run without its switches fetches none.
    let refresh = refresh || (has_a_rule && mirror_always_made(repo, imp));
    let refresh = pin.is_none() && ((refresh && !by_its_age) || anyway);
    let mirror_dir = mirror_dir(repo);
    let dest = mirror_dir.join(format!("{}.owl", imp.id));
    // A mirror nothing in the build makes is a file the repository holds, read as
    // it stands. A run that refreshes its mirrors has no rule to refresh this one
    // by.
    if has_no_mirror_rule(repo, imp)
        && repo.target(&format!("mirror/{}.owl", imp.id)).is_none()
        && repo.target(&format!("mirror-{}", imp.id)).is_none()
    {
        if !repo.there(&dest) {
            return Err(no_rule(&mirror, &imp.output));
        }
        if refresh {
            status!("mirror: {} has no rule to make it, reading {} as it stands", imp.id, dest.display());
        }
        return Ok(dest);
    }
    // Already made this run, or pinned by `MIR=false` — either way it is final.
    let once = mirror_claim(&imp.id);
    // Claimed for the whole of the build below: a second builder of the same
    // mirror waits here and then finds it on disk, or is told that it failed.
    let mut held = match claim(repo, &once) {
        Claimed::Held(held) => held,
        Claimed::Built => return Ok(dest),
        Claimed::Failed => return Err(Claimed::failed(&mirror)),
        // Made by a build that waits for this one: the mirror is read as it
        // stands.
        Claimed::Circular(c) => {
            if repo.there(&dest) {
                return Ok(dest);
            }
            let unmade = anyhow::anyhow!("mirror `{}` ({}) does not exist: {}", imp.id, dest.display(), c.unmade());
            return passed_over(repo, &mirror, Err(unmade)).map(|()| dest);
        }
    };
    let made = make_the_claimed_mirror(repo, imp, &mirror, &dest, pin, refresh, &mut held);
    held.settle(passed_over(repo, &mirror, made)).map(|()| dest)
}

/// Bring the mirror of `imp`, which this builder has claimed as `held`, up to date at
/// `dest`: where `refresh` has it made again, or it is absent or older than what its rule
/// is made from, unless `pin` keeps it.
fn make_the_claimed_mirror(
    repo: &Repo,
    imp: &crate::plan::ImportPlan,
    mirror: &str,
    dest: &Path,
    pin: Option<Pin>,
    refresh: bool,
    held: &mut claims::Claim,
) -> Result<()> {
    // Where the mirror's rule is in play, the files it is made from come first,
    // as the prerequisites of any target do: the mirror is then dated against,
    // and built from, inputs that are themselves up to date. A rule whose recipe
    // tests the switches is in play under either value of them: with one off the
    // recipe does nothing, and what the rule needs is made all the same.
    let before = repo.modified(dest);
    if pin.is_none() || recipe_tests_the_switch_that_is_off(repo, imp) {
        update_mirror_inputs(repo, imp)?;
    }
    if pin.is_none() && imp.mirror_has_no_recipe() {
        if !repo.there(dest) {
            status!("mirror: the rule for {mirror} has no recipe, and the file is not there");
        }
        repo.keep_the_age_of(mirror, before);
        held.succeed();
        return Ok(());
    }
    // A mirror the run takes as new is newer than what it is made from, and is left
    // as it is. One that a phony rule fetches and stages is made from no file, so a
    // run that refreshes the mirrors makes it again all the same.
    if assumed_new(repo, mirror) && !(refresh && mirror_always_made(repo, imp)) {
        held.succeed();
        return Ok(());
    }
    // A mirror the run keeps only because that is the group's default is still
    // the product of its own rule: made again when a file the rule is made from
    // is newer than it. EFO's `mirror/mondo.owl` is fetched from the address
    // `mondo_mirror_version.txt` holds, so moving that pin leaves the mirror on
    // disk out of date. A mirror the caller pinned stands whatever its age.
    let outdated = if refresh || pin.is_some() || !repo.there(dest) {
        None
    } else {
        mirror_input_newer_than(repo, imp, dest)
    };
    if repo.there(dest) && !refresh && outdated.is_none() {
        if !crate::progress::stage_active() {
            let why = pin.as_ref().map_or("is up to date".to_string(), Pin::kept);
            status!("mirror: {} {why}, reusing {}", imp.id, dest.display());
        }
        return Ok(());
    }
    // `MIR=false` pins the mirrors whether or not they are on disk. Gating the pin
    // above on `dest.exists()` meant a repo that commits NO mirrors — UBERON —
    // fell straight through to the download, so `MIR=false` fetched every upstream
    // while the ODK, whose mirror rules do not exist under that flag, fetched
    // nothing. A pinned input that is absent is an error, not a licence to go and
    // get a different one (P5).
    if !refresh {
        if let Some(pin) = pin {
            if mirror_rule_makes_nothing(repo, imp) {
                let id = &imp.id;
                match fetch_pin(repo, imp).is_some() {
                    true => status!(
                        "mirror: {id} is not there, and nothing fetches it ({pin}): there is nothing to cut its \
                         import from — re-run with {} to download it",
                        pin.undone_by()
                    ),
                    false => status!("mirror: {id} is not there, and the recipe that makes it does nothing ({pin})"),
                }
                held.succeed();
                return Ok(());
            }
            bail!(
                "mirror `{}` is pinned by {pin} but {} is not present. \
                 Under {pin} the mirror rules do not exist, so there is nothing to fetch it \
                 with — re-run with {} to download it",
                imp.id,
                dest.display(),
                pin.undone_by(),
            );
        }
        // Kept by the group's default and absent: there is no pinned copy to
        // build against, so the fetch is the only way any consumer proceeds.
        // The explicit `MIR=false` above still refuses — that pin was stated
        // about this run (P5) — and the fetch announces itself.
        match &outdated {
            Some(input) => status!("make: mirror `{}` is older than {input} — making it again", imp.id),
            None => status!("make: mirror `{}` is absent — making it", imp.id),
        }
    }
    held.succeed();
    // A `<custom mirror script>` source means only "there is no single URL to
    // GET" — it says nothing about whether the plan recorded the recipe. When it
    // did, those steps are an ordinary model pipeline and belong on the common
    // path below: MONDO's `mirror-uberon` is `fetch` → `convert` → `remove` →
    // `round-trip` → `mv` → `cp`, and running that list as if every entry were a
    // shell command dies on `internal: convert[owl] is not an out-of-pipeline
    // step`. Short-circuiting here would also skip the `refresh` check, so
    // `MIR=true` would silently keep whatever `mirror/<id>.owl` is already on disk.
    let custom = imp.source == "<custom mirror script>";
    if !repo.builds() && (!imp.mirror_steps.is_empty() || !custom) {
        return dry_run::say_mirror(repo, imp, dest);
    }
    let mirror_dir = mirror_dir(repo);
    let folder_was_there = repo.there(&mirror_dir);
    std::fs::create_dir_all(&mirror_dir)?;
    let made = repo.making(mirror, dest, || make_mirror(repo, imp, dest, custom, refresh));
    // Where no rule makes the folder of the mirrors, one with nothing in it was made for a
    // mirror that there is not.
    if made.is_err() && !folder_was_there && repo.target(mirror_dir_name(repo)).is_none() {
        let _ = std::fs::remove_dir(&mirror_dir);
    }
    made
}

/// Make the mirror of `imp` at `dest`: by the steps the plan states for it, by the
/// targets it has, or by fetching the document it is a copy of.
fn make_mirror(repo: &Repo, imp: &crate::plan::ImportPlan, dest: &Path, custom: bool, refresh: bool) -> Result<()> {
    if !imp.mirror_steps.is_empty() {
        // A run asked for `mirror-<id>` before has run the steps.
        let name = mirror_name(&imp.id);
        let of_its_own = repo.target(&name).is_none();
        if of_its_own && failed_has(repo, &name) {
            return Err(Claimed::failed(&name));
        }
        let staged = of_its_own && memo_has(repo, &name);
        if staged || as_the_recipe_of(None, || run_mirror_pipeline(repo, imp, dest))? {
            install_staged_mirror(repo, &imp.id, dest)?;
        }
        // The recipe of a mirror promises no more than that of another target
        // ([`surface_produced`]): it may ask a switch of the run first, and leave no file
        // where that is off. What reads the mirror then fails for want of it.
        if !repo.there(dest) {
            status!("mirror: the steps of `{}` were run and left no {}", imp.id, mirror_file(repo.plan, imp));
            return Ok(());
        }
        // A mirror the run keeps by default is dated against the files it is
        // made from, so one just made from them is no older than they are. A
        // fetch dates the file it writes as the server dates the document,
        // which can be long before the file naming its address was written:
        // left so, the mirror would be made again by every build, and a module
        // newer than that date would not follow it.
        if !refresh && mirror_input_newer_than(repo, imp, dest).is_some() {
            recipe::date_now(dest).with_context(|| format!("dating {}", dest.display()))?;
        }
        return Ok(());
    }
    if custom {
        // No recorded steps: the recipe may still be reachable as planned
        // targets (`mirror/<id>.owl` and its phony `mirror-<id>`).
        run_custom_mirror(repo, &imp.id, &imp.mirror_steps)?;
        if !repo.there(dest) {
            bail!(
                "import `{}` custom mirror recipe produced no mirror/{}.owl (and no cached {})",
                imp.id, imp.id, imp.output
            );
        }
        return Ok(());
    }
    if !crate::progress::stage_active() {
        status!("mirror: downloading {} ← {}", imp.id, imp.source);
    }
    // A download to a file: the mirror holds the bytes as the server sent them.
    let mut fetched = Spool::new(&repo.dir);
    crate::io::http_get_into(&imp.source, crate::io::Coding::AsSent, &mut fetched)?;
    fetched.copy_to(&mut std::fs::File::create(dest)?)?;
    Ok(())
}

/// The first of the files a mirror's rule is made from that is newer than the
/// mirror at `dest`, for a mirror the plan records a rule for. A mirror with no
/// steps of its own is made by no rule of the build, so nothing dates it.
fn mirror_input_newer_than(repo: &Repo, imp: &crate::plan::ImportPlan, dest: &Path) -> Option<String> {
    if imp.mirror_steps.is_empty() {
        return None;
    }
    let made = repo.modified(dest)?;
    imp.mirror_inputs.iter().find(|input| newer_than(repo, input, made)).cloned()
}

/// Whether the mirror is made again whenever a run looks at it: one the run rebuilds
/// whatever its age, and one made of what leaves no file, as a phony rule that fetches
/// and stages it does.
fn mirror_always_made(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    made_again_anyway(repo, &mirror_file(repo.plan, imp))
        || stages_its_mirror(repo, imp)
        || fetched_by_its_name(repo, imp)
        || imp.mirror_inputs.iter().any(|input| repo.leaves_no_file(input))
}

/// Whether the mirror of `imp` is made by a rule like any file's: its steps write the
/// mirror itself, or the plan says that they do
/// ([`crate::plan::ImportPlan::mirror_by_its_age`]), and nothing has it made by every run.
/// Other steps are taken for ones that fetch, so that a run never keeps a mirror it was
/// to refresh.
fn made_by_a_plain_rule(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    let mirror = mirror_file(repo.plan, imp);
    let names_it = || mirror_writes(&imp.mirror_steps).iter().any(|p| names_one_file(repo, p, &mirror));
    (imp.mirror_by_its_age || names_it()) && !mirror_always_made(repo, imp)
}

/// Whether the mirror of `imp` is an intermediate, as [`Repo::is_intermediate`] says of a
/// target: a file only pattern rules name, or one the build removes when it is done.
fn mirror_goes(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    let mirror = mirror_file(repo.plan, imp);
    imp.mirror_intermediate || repo.plan.transient_targets.iter().any(|t| same_path(t, &mirror))
}

/// Bring the mirror of `imp` up to date for `target`, which is made from it. One that is
/// not there and that `target` does not need built ([`skip_missing_intermediate`]) is left
/// so: what it is made from is brought up to date, and says whether it is needed.
fn ensure_mirror_for(repo: &Repo, imp: &crate::plan::ImportPlan, target: &str) -> Result<()> {
    let mirror = mirror_file(repo.plan, imp);
    if skip_missing_intermediate(repo, target, &mirror) {
        update_mirror_inputs(repo, imp)?;
        if skip_missing_intermediate(repo, target, &mirror) {
            return Ok(());
        }
    }
    ensure_mirror(repo, imp, repo.refresh_mirrors).map(|_| ())
}

/// Whether the mirror's steps are those of a rule that fetches it and leaves it
/// staged ([`staged_mirror`]), which another rule puts in place.
fn stages_its_mirror(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    let staged = staged_mirror(repo, &imp.id);
    mirror_writes(&imp.mirror_steps).iter().any(|p| repo.dir.join(p) == staged)
}

/// Whether the mirror's steps are those of the name that fetches it (`mirror-<id>`), which is
/// made in every run: they put the staged copy in place ([`staged_mirror`]), or neither they
/// nor the plan say that they are those of the mirror's own rule
/// ([`crate::plan::ImportPlan::mirror_by_its_age`]). A switch may have them fetch nothing.
fn fetched_by_its_name(repo: &Repo, imp: &crate::plan::ImportPlan) -> bool {
    let staged = staged_mirror(repo, &imp.id);
    let installs = |step: &Step| match step {
        Step::File(recipe::FileOp::Copy { src, .. }) => src.iter().any(|from| repo.dir.join(from) == staged),
        _ => false,
    };
    let is_said_to_be_its_own = || {
        let mirror = mirror_file(repo.plan, imp);
        imp.mirror_by_its_age || mirror_writes(&imp.mirror_steps).iter().any(|path| names_one_file(repo, path, &mirror))
    };
    !imp.mirror_steps.is_empty()
        && !imp.mirror_inputs.contains(&mirror_name(&imp.id))
        && (Step::flattened(&imp.mirror_steps).any(installs) || !is_said_to_be_its_own())
}

/// Bring up to date each file a mirror's rule is made from that the build makes: by a rule
/// of the plan, its own prerequisites first, then its steps where it is absent or older
/// than one of them, or by the engine it is a product of, as the mirror of another import
/// is. OBA's `mirror/swisslipids.owl` merges five `tmp/sl_*.ttl`, each the answer to a
/// query file a rule writes from the import's term list, so a new term reaches the mirror
/// through both rules.
/// A file nothing makes is a source, read as it stands. It has to be there, whether
/// or not the mirror is made again, as has what the rule needs besides
/// (`mirror_order_only`), which is made after the files where a rule makes it.
fn update_mirror_inputs(repo: &Repo, imp: &crate::plan::ImportPlan) -> Result<()> {
    if !imp.states_a_mirror_rule() {
        return Ok(());
    }
    let mut held = std::collections::BTreeSet::new();
    crate::spec::rewrite_step_strings(&imp.mirror_steps, &mut |_, _, text| {
        held.extend(crate::plan::file_refs(text).into_iter().map(str::to_string));
        Ok(None)
    })?;
    each_need(repo, imp.mirror_inputs.iter().chain(&imp.mirror_order_only), |input| {
        if !can_be_had(repo, input) {
            // Needed by the rule that fetches the mirror, where it stages it, or by
            // the mirror's own.
            let by = match stages_its_mirror(repo, imp) {
                true => format!("mirror-{}", imp.id),
                false => mirror_file(repo.plan, imp),
            };
            return Err(cannot_be_had(repo, input, &by));
        }
        let mut seen = std::collections::HashSet::new();
        let made = if repo.target(input).is_some() {
            run_target_recipe_inner(repo, input, &mut seen)
        } else if let Some(module) = import_module_for(repo.plan, input) {
            ensure_import_module(repo, module, input, &mut seen).map(|_| ())
        } else if patterns::is_product(repo, input) {
            patterns::ensure_product(repo, input)
        } else if let Some(other) = mirror_import_for(repo, input).filter(|other| other.id != imp.id) {
            ensure_mirror(repo, other, repo.refresh_mirrors).map(|_| ())
        } else if held.contains(input) {
            let read = crate::spec::read_as_text(&repo.dir, input);
            return read.map(|_| ()).with_context(|| format!("import `{}`: what its mirror is made from", imp.id));
        } else {
            Ok(())
        };
        made.with_context(|| format!("import `{}`: building mirror input {input}", imp.id))
    })
}

/// Run an import's recorded `mirror_steps` — the repo's own mirror recipe — to
/// produce `mirror/<id>.owl`, and say whether they staged it ([`staged_mirror`])
/// for the caller to install.
///
/// The steps are an ordinary model pipeline. A command that names a file as its
/// input opens it itself ([`Step::Boundary`]), whether the repository holds the
/// file or one of the `mirror_inputs` `ensure_mirror` brought up to date wrote
/// it, so such a pipeline starts from no ontology. One that opens with the file
/// ops that fetch what it then reads (`curl … -o tmp/<id>-download.owl`) names
/// no input again: it starts from the last file they fetched. One that does
/// neither read the IRI directly (`convert -I <url>`), which the plan records as
/// the import's `source`.
fn run_mirror_pipeline(repo: &Repo, imp: &crate::plan::ImportPlan, dest: &Path) -> Result<bool> {
    use crate::build::recipe::FileOp;

    refuse_steps_without_a_version(repo, &format!("mirror/{}.owl", imp.id), &imp.mirror_steps)?;
    let catalog = load_catalog_planned(repo);
    let work = repo.work_dir(&repo.dir)?;

    // A staged file or a mirror left by an earlier run is not what this run's
    // steps make, so each is told from one they write by when it was last
    // written.
    let staged = staged_mirror(repo, &imp.id);
    let written = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let (staged_before, dest_before) = (written(&staged), written(dest));
    let taken = steps_with_files(repo, &imp.mirror_steps)?;
    let steps = taken.as_deref().unwrap_or(&imp.mirror_steps);
    let writes = mirror_writes(steps);
    let stages = || written(&staged) != staged_before || writes.iter().any(|w| repo.dir.join(w) == staged);

    let opened = past_the_leading_tests(repo, steps)?;
    let mut rest: &[Step] = &opened;
    let mut fetched: Option<PathBuf> = None;
    let on_its_own = |s: &&Step| {
        matches!(s, Step::File(_) | Step::MayFail(_) | Step::OrElse { .. } | Step::Refused { .. }) && !works_on_model(s)
    };
    while let Some(step) = rest.first().filter(on_its_own) {
        run_on_its_own(repo, step, &catalog, &work)?;
        for op in fetches(step) {
            if let FileOp::Fetch { dst, .. } = op {
                fetched = Some(repo.dir.join(dst));
            }
        }
        rest = &rest[1..];
    }

    // A recipe that threads no model at all — MONDO's `mirror-ncbigene` is one
    // SPARQL line over the raw triples and one `cp` — has no pipeline input to
    // resolve. Run it as it stands rather than inventing one.
    if rest.iter().all(|s| matches!(s, Step::Shell { .. } | Step::File(_) | Step::MayFail(_) | Step::OrElse { .. }) && !works_on_model(s)) {
        rest.iter().try_for_each(|step| run_on_its_own(repo, step, &catalog, &work))?;
        return Ok(stages());
    }

    // A recipe whose first model step is a template that merges into nothing
    // reads no ontology: the template's rows are the mirror. OBA's
    // `mirror/lipidmaps.owl` is `template --template ../templates/lipidmaps.tsv`,
    // annotated and converted.
    let opening = rest.iter().find(|s| !matches!(s, Step::Op(Op::Prefixes { .. })));
    // Nor does one whose commands each open a file of their own:
    // `if [ -f tmp/download.owl ]; then robot convert -i tmp/download.owl …; fi`.
    let reads_no_ontology =
        matches!(opening, Some(Step::Op(Op::Template { merge: false, .. }))) || !model_read_by(rest);
    // The ontology the pipeline starts from, and the file it was read from
    // where it was read from one.
    let (model, src) = match fetched {
        _ if reads_no_ontology => (crate::model::Model::unopened(), None),
        Some(p) => open_file(&p).map(|model| (model, Some(p)))?,
        None if matches!(opening, Some(Step::Op(op)) if opens_an_ontology(op)) => {
            (crate::model::Model::unopened(), None)
        }
        None if imp.source == "<custom mirror script>" => bail!(
            "import `{}`: its mirror steps fetch nothing and name no input, and it has no source IRI, \
             so there is nothing to build mirror/{}.owl from",
            imp.id,
            imp.id
        ),
        None => {
            if !crate::progress::stage_active() {
                status!("mirror: {} \u{2190} {}", imp.id, imp.source);
            }
            // The recipe reads the IRI as the ontology it names (`convert
            // -I`), and it is read here as that command reads one: the IRI's
            // name decides whether what it answers with is a gzip file.
            let mut model = crate::io::load_iri(&imp.source, None)?;
            let read_from = crate::model::ReadFrom::Iri(imp.source.clone());
            model.opened_from(read_from.clone());
            model.read_from = Some(read_from);
            (model, None)
        }
    };
    let rel = dest.strip_prefix(&repo.dir).unwrap_or(dest).to_string_lossy().to_string();
    // The steps write the mirror by their own outputs, at `tmp/mirror-<id>.owl`
    // for `install_staged_mirror` to put in place or in place themselves, and
    // the model is saved below only where they wrote neither in this run, and
    // where they opened an ontology: those of a branch not taken leave the mirror
    // as it is.
    let mut model = run_steps(repo, rest, model, &catalog, &work, Some(&rel), false, false, true, src.as_deref(), &mut Made::Nowhere)
        .with_context(|| format!("building mirror for import `{}`", imp.id))?;
    if !model.unopened && written(&staged) == staged_before && written(dest) == dest_before {
        if let Some(parent) = staged.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::io::save(&mut model, &staged)?;
        return Ok(true);
    }
    Ok(stages())
}

/// The files a mirror's steps name as ones they write, whether or not a run
/// reaches the step that does.
pub fn mirror_writes(steps: &[Step]) -> Vec<String> {
    let mut out = step_built_paths(steps);
    out.extend(crate::plan::gaps::recipe_outputs(steps));
    for step in Step::flattened(steps) {
        match step {
            Step::Op(Op::Convert { output: Some(o), .. })
            | Step::Partial { op: Op::Convert { output: Some(o), .. }, .. } => out.push(o.clone()),
            Step::File(recipe::FileOp::Concat { dst, .. }) => out.push(dst.clone()),
            Step::Branch { then_steps, else_steps, .. } => {
                out.extend(mirror_writes(then_steps));
                out.extend(mirror_writes(else_steps));
            }
            _ => {}
        }
    }
    out
}

/// Run a step that works on no ontology, outside any pipeline.
fn run_on_its_own(repo: &Repo, step: &Step, catalog: &BTreeMap<String, PathBuf>, work: &Path) -> Result<()> {
    match step {
        Step::File(op) => run_file_op(repo, op),
        Step::MayFail(_) | Step::OrElse { .. } => {
            let none = crate::model::Model::unopened();
            run_steps(repo, std::slice::from_ref(step), none, catalog, work, None, false, false, false, None, &mut Made::Nowhere)?;
            Ok(())
        }
        Step::Refused { message } => bail!("{message}"),
        s => run_shell_step(repo, s),
    }
}

/// The downloads `step` makes, on its own or in a list another command answers
/// for.
fn fetches(step: &Step) -> impl Iterator<Item = &recipe::FileOp> {
    Step::flattened(std::slice::from_ref(step)).filter_map(|s| match s {
        Step::File(op @ recipe::FileOp::Fetch { .. }) => Some(op),
        _ => None,
    })
}

/// Where a mirror's steps stage their result before it is installed.
fn staged_mirror(repo: &Repo, id: &str) -> PathBuf {
    repo.tmp_dir().join(format!("mirror-{id}.owl"))
}

/// Put the staged mirror in place: `mirror/<id>.owl` becomes the staged file
/// when the two differ, and is left untouched — timestamp included — when they
/// are the same, so nothing built from an unchanged mirror is rebuilt. No staged
/// file means the steps wrote the mirror themselves, or nothing; the caller
/// checks that it exists.
fn install_staged_mirror(repo: &Repo, id: &str, dest: &Path) -> Result<()> {
    let staged = staged_mirror(repo, id);
    if !staged.is_file() {
        return Ok(());
    }
    let same = dest.is_file() && {
        let a = std::fs::read(&staged)?;
        let b = std::fs::read(dest)?;
        a == b
    };
    if same {
        status!("mirror: {id} unchanged");
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(&staged, dest)
        .with_context(|| format!("installing {} as {}", staged.display(), dest.display()))?;
    status!("mirror: {id} updated");
    Ok(())
}

/// Produce `mirror/<id>.owl` for a `mirror_type: custom` import by running the
/// project's own mirror recipe (with `$(ROBOT)` resolving to the owlmake binary),
/// exactly as `om make MIR=true mirror/<id>.owl` would. Such a rule is
/// conventionally named `$(MIRRORDIR)/<id>.owl` (ingest records it
/// unconditionally, flattening the `ifeq ($(MIR),true)` guard), typically with a
/// phony `mirror-<id>` prerequisite that does the download and processing;
/// `ensure_built` builds that prereq first, then runs the copy rule.
fn run_custom_mirror(repo: &Repo, id: &str, recorded: &[Step]) -> Result<()> {
    let target = format!("mirror/{id}.owl");
    // The steps the plan recorded for this mirror, which is the whole point of
    // `imports[].mirror_steps`: a custom mirror is a project script owlmake
    // cannot synthesize from the product's flags. It threads no model (its
    // commands name their own `-i`/`-o`), so every step carries a full command
    // line and is run as one.
    if !recorded.is_empty() {
        refuse_steps_without_a_version(repo, &target, recorded)?;
        let taken = steps_with_files(repo, recorded)?;
        let recorded = taken.as_deref().unwrap_or(recorded);
        status!("mirror: {id} (custom) — running the recorded mirror steps");
        for step in recorded {
            match step {
                Step::Shell { command: _, .. } | Step::File(_) => {
                    if let Step::File(op) = step {
                        run_file_op(repo, op)?;
                    }
                }
                s => run_shell_step(repo, s)?,
            }
        }
        return Ok(());
    }
    // Otherwise the plan may carry the mirror as ordinary targets: the rule is
    // conventionally named `$(MIRRORDIR)/<id>.owl` with a phony `mirror-<id>`
    // prerequisite doing the download and processing.
    let phony = format!("mirror-{id}");
    if repo.target(&target).is_some() || repo.target(&phony).is_some() {
        status!("mirror: {id} (custom) — running planned mirror target `{target}`");
        ensure_built(repo, &target, 8)?;
        // Some projects only define the phony rule (which writes the mirror
        // itself); run it directly if the file target didn't materialize one.
        if !repo.there(&repo.dir.join(&target)) && repo.target(&phony).is_some() {
            run_target_recipe_planned(repo, &phony)?;
        }
        return Ok(());
    }
    bail!(
        "import `{id}` uses a custom mirror but the plan records no steps for it and no `{target}` / `{phony}` target; provide a cached mirror/{id}.owl"
    )
}

pub(crate) fn empty_model() -> crate::model::Model {
    crate::model::Model::from_parts(
        horned_owl::ontology::set::SetOntology::new(),
        crate::model::default_prefixes(),
    )
}

/// Merge the axioms and the imports of `other` into `model`, whose axioms `held` is
/// of, and which keeps its own identity and is written with its own prefixes.
fn merge_model_into(model: &mut crate::model::Model, held: &mut Held, other: &crate::model::Model) {
    use horned_owl::model::{Component, MutableOntology};
    for ac in other.ont.iter().filter(|ac| matches!(ac.component, Component::Import(_))) {
        model.ont.insert(ac.clone());
    }
    crate::cmd::merge::add_axioms(model, held, other);
}

/// Apply the plan's `exclude_iri_patterns` — the `remove --select "<…/GOCHE_*>"`
/// chain the recipe of the merged import runs, one `remove` per pattern, with the command's own
/// defaults (`--trim true --preserve-structure true`).
///
/// This is `remove`, not a prefix filter over every IRI a component mentions, and
/// the two differ in both directions:
///
///  * `remove` resolves the pattern against the ontology's SIGNATURE, so an IRI
///    that names no entity selects nothing. FoodOn's `hasDbXref` values point at
///    DRON IRIs the merged mirror never declares, and a textual prefix match
///    would take 32 assertions the module has to keep.
///  * `--preserve-structure` is on by default, so removing a class BRIDGES the
///    hierarchy across it (`spanGaps`): every FoodOn class under the excluded
///    `PO_`/`CL_`/`OBI_` scaffolding is re-attached to the surviving superclasses
///    of what was removed. That is 168 `SubClassOf` axioms in ECTO's merged
///    import that a filter cannot produce at all, because they are in no input.
fn drop_excluded(model: crate::model::Model, plan: &Plan) -> Result<crate::model::Model> {
    // One `remove` over the union of the patterns: every pattern selects
    // against the same signature, and `--preserve-structure` bridges each
    // removed class to its surviving superclasses whether the set is removed
    // in one pass or sixteen, so the result is the chain's result at a
    // sixteenth of the cost.
    let patterns: Vec<String> = plan
        .exclude_iri_patterns
        .iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if patterns.is_empty() {
        return Ok(model);
    }
    crate::cmd::remove::remove(model, &[], &[], &patterns, &[], &[])
}

/// Bring the seed list `file` of `imp` up to date where the plan makes it, and refuse
/// the merged import where it is neither made nor there.
fn seed_list(
    repo: &Repo,
    plan: &Plan,
    imp: &crate::plan::ImportPlan,
    file: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Result<()> {
    if repo.target(file).is_some() {
        return run_target_recipe_inner(repo, file, seen)
            .with_context(|| format!("import `{}`: building its seed {file}", imp.id));
    }
    if !repo.there(&repo.dir.join(file)) {
        bail!("no rule to make target `{file}`, needed by `{}`", merged_import_of(plan));
    }
    Ok(())
}

/// The merged-import seed: the union of every import's declared seed term file
/// plus the signature of the edit ontology (what the release actually imports).
/// Driven by the plan rather than a directory glob, so a stale `*_terms.txt` for
/// a product no longer configured can't leak into the seed. A seed list the plan
/// makes by a rule of its own (EFO's `imports/<id>_terms.txt`, a `cat` of its
/// `iri_dependencies/` lists) is brought up to date before it is read, as it is
/// before a module's own pipeline reads it. One the plan does not make is read
/// as it stands, and one that is not there stops the build, naming the list and
/// the merged import that needs it.
fn import_seed(repo: &Repo, plan: &Plan) -> Result<std::collections::HashSet<String>> {
    let mut seed = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    for imp in &plan.imports {
        for tf in imp.seed_term_files() {
            seed_list(repo, plan, imp, &tf, &mut seen)?;
            let text = std::fs::read_to_string(repo.dir.join(&tf))
                .with_context(|| format!("import `{}`: reading its seed {tf}", imp.id))?;
            for line in text.lines() {
                // A `*_terms.txt` lists seed terms as OBO CURIEs (`GO:0000279`),
                // not IRIs — `extract --term-file` expands them via the prefix
                // map. Accepting only `http…` here silently drops every committed
                // seed term, so whole branches (and their transitive ⊥-module
                // closure) are never pulled in.
                let Some(t) = crate::cmd::select::term_line(line) else { continue };
                let t = t.trim_start_matches('<').trim_end_matches('>');
                seed.insert(crate::cmd::babelon::expand_curie(t));
            }
        }
    }
    // The import ⊥-module is seeded from `pre_seed.txt`, the signature of
    // `SRCMERGED` = the edit ontology **plus every `$(OTHER_SRC)` component**
    // (patterns/definitions.owl, mappings.owl, the *_upper_slim / subset
    // components, …). Those components reference external UBERON/GO/PR/… terms
    // (e.g. mappings.owl's xref targets, definitions.owl's DOSDP fillers) that
    // must be pulled into the module — seeding from the edit file alone leaves
    // whole branches (and everything they transitively pull) out.
    let mut sources: Vec<PathBuf> = Vec::new();
    if let Some(src) = edit_file(repo) {
        sources.push(src);
    }
    sources.extend(other_src(repo)?);
    for (i, src) in sources.iter().enumerate() {
        // A merge keeps the first input and folds every later one INTO it, so with
        // `--include-annotations false` (the default) the FIRST input keeps its
        // own ontology annotations and every later one loses them. `SRCMERGED`
        // puts the edit file first, so `terms.sparql` sees the
        // edit's header — and seeds `dc:creator`, `dc:title`, `dcterms:license`,
        // `oboInOwl:default-namespace`, `IAO_0000700` … which is what keeps their
        // declarations in `merged_import.owl` through the annotation-property
        // strip. A merged COMPONENT's header (definitions.owl's `dc:type
        // IAO_8000001` base-module tag) is dropped and must not be seeded.
        let is_primary = i == 0;
        if let Ok(m) = crate::io::load(src) {
            for ac in m.ont.iter() {
                if matches!(
                    ac.component,
                    horned_owl::model::Component::OntologyID(_)
                        | horned_owl::model::Component::DocIRI(_)
                ) {
                    continue;
                }
                if matches!(ac.component, horned_owl::model::Component::OntologyAnnotation(_))
                    && !is_primary
                {
                    continue;
                }
                // `all_iris`, not `signature`: `terms.sparql` seeds every
                // referenced IRI, including annotation-value targets (xrefs,
                // mappings) the logical signature omits.
                seed.extend(crate::sig::all_iris(&ac.component));
                // `all_iris` walks the bare component, not the axiom annotations
                // on the wrapper. srcmerged carries a declaration for every used
                // annotation property (so `terms.sparql` seeds it), which keeps a
                // property used only as an axiom annotation in the edit —
                // `oboInOwl:source` on xrefs/synonyms — out of the import strip.
                for a in ac.ann.iter() {
                    seed.insert(a.ap.0.as_ref().to_string());
                    if let horned_owl::model::AnnotationValue::IRI(i) = &a.av {
                        seed.insert(i.as_ref().to_string());
                    }
                }
            }
        }
    }
    seed.extend(pattern_seed_terms(repo)?);
    // `terms.sparql` selects TRIPLE SUBJECTS and OBJECTS, never predicates, so an
    // annotation property reaches the seed through its DECLARATION's `rdf:type`
    // triple — and `$(SRCMERGED)` is written with a synthesized declaration for
    // every signature entity EXCEPT a built-in one. So a built-in property used
    // only as a predicate, and not declared by hand, is in no triple's subject or
    // object position and is NOT seeded: ECTO's `components/obsoletes.owl` uses
    // `owl:deprecated` that way, and seeding it would keep
    // `AnnotationAssertion(owl:deprecated ONS_0000094 "true")` that the
    // annotation-property strip removes. `rdfs:label` and `rdfs:comment` are
    // built-in too and DO stay — `ecto-edit.owl` declares them.
    let declared = declared_in_sources(&sources);
    seed.retain(|t| !BUILT_IN_ANNOTATION_PROPERTIES.contains(&t.as_str()) || declared.contains(t));
    if let Ok(path) = std::env::var("OM_DUMP_SEED") {
        let mut sorted: Vec<&String> = seed.iter().collect();
        sorted.sort();
        let body: String = sorted.iter().map(|s| format!("{s}\n")).collect();
        let _ = std::fs::write(path, body);
    }
    Ok(seed)
}

/// The OWL 2 built-in annotation properties: part of the reserved vocabulary, so
/// no declaration is ever synthesized for them on write.
const BUILT_IN_ANNOTATION_PROPERTIES: &[&str] = &[
    "http://www.w3.org/2000/01/rdf-schema#label",
    "http://www.w3.org/2000/01/rdf-schema#comment",
    "http://www.w3.org/2000/01/rdf-schema#seeAlso",
    "http://www.w3.org/2000/01/rdf-schema#isDefinedBy",
    "http://www.w3.org/2002/07/owl#versionInfo",
    "http://www.w3.org/2002/07/owl#backwardCompatibleWith",
    "http://www.w3.org/2002/07/owl#priorVersion",
    "http://www.w3.org/2002/07/owl#incompatibleWith",
    "http://www.w3.org/2002/07/owl#deprecated",
];

/// Every entity these sources DECLARE outright (as against merely reference).
fn declared_in_sources(sources: &[PathBuf]) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for src in sources {
        let Ok(m) = crate::io::load(src) else { continue };
        for ac in m.ont.iter() {
            if let horned_owl::model::Component::DeclareAnnotationProperty(d) = &ac.component {
                out.insert(d.0 .0.as_ref().to_string());
            }
        }
    }
    out
}

/// The DOSDP half of the import seed. `$(IMPORTSEED)` is `$(PRESEED)` **plus
/// `$(TMPDIR)/all_pattern_terms.txt`**, and under the default `PAT = true` that
/// second file is
///
/// ```text
/// cat $(DOSDP_TERM_FILES_DEFAULT) $(DOSDP_TERM_FILES_FULL) $(TMPDIR)/pattern_owl_seed.txt
/// ```
///
/// `pattern_owl_seed.txt` is `terms.sparql` run over `$(PATTERNDIR)/pattern.owl`,
/// the DOSDP prototype rendered from the whole `dosdp-patterns/`
/// directory. So the seed carries every class and relation the *patterns
/// themselves* name — the PATO qualities, the BFO/RO relations, the GO/UBERON
/// ranges — whether or not any data row has instantiated them yet.
///
/// Seeding from the edit file alone leaves all of that out. On HPO that is 313
/// terms, and their absence both drops `BFO_0000001` from `merged_import.owl`
/// and leaves stray CHEBI branches in it, because a ⊥-module over a different
/// signature is a different module — not a subset of the right one.
fn pattern_seed_terms(repo: &Repo) -> Result<std::collections::HashSet<String>> {
    let mut out = std::collections::HashSet::new();
    // The template set and the (template, table) pairs are the PLAN's: a repo
    // whose plan builds no patterns seeds none.
    let Some(dosdp) = repo.plan.dosdp.as_ref() else { return Ok(out) };
    // `prototype --template=<dir>` renders every pattern in the directory into
    // one ontology; the seed only wants that ontology's signature, so render
    // them one at a time and union the IRIs rather than building pattern.owl.
    let labels = std::collections::HashMap::new();
    let mut yamls: Vec<PathBuf> = dosdp.templates.iter().map(|t| repo.dir.join(t)).collect();
    yamls.sort();
    for y in &yamls {
        let text = std::fs::read_to_string(y).with_context(|| format!("reading {}", y.display()))?;
        let m = crate::dosdp::prototype(&text, &labels)
            .with_context(|| format!("prototyping dosdp pattern {}", y.display()))?;
        for ac in m.ont.iter() {
            if matches!(
                ac.component,
                horned_owl::model::Component::OntologyAnnotation(_)
                    | horned_owl::model::Component::OntologyID(_)
                    | horned_owl::model::Component::DocIRI(_)
            ) {
                continue;
            }
            out.extend(crate::sig::all_iris(&ac.component));
        }
    }
    // `$(DOSDP_TERM_FILES_*)` — the term list of each data table, which adds the
    // fillers the rows actually reference (and the minted classes). One pair per
    // module the plan names, across every data directory the generator runs over.
    // A table or template that cannot be read, or whose terms cannot be
    // listed, fails the seed: the import would otherwise be extracted over a
    // signature short of that pattern's terms.
    for pattern in &dosdp.patterns {
        let yaml = std::fs::read_to_string(repo.dir.join(&pattern.template))
            .with_context(|| format!("reading DOSDP template {}", pattern.template))?;
        let tsv = std::fs::read(repo.dir.join(&pattern.data))
            .with_context(|| format!("reading DOSDP data {}", pattern.data))?;
        let terms = crate::dosdp::terms(&yaml, &String::from_utf8_lossy(&tsv))
            .with_context(|| format!("dosdp terms for `{}`", pattern.name))?;
        out.extend(terms);
    }
    Ok(out)
}

/// The import rule's `remove --select complement --select annotation-properties`
/// over the ⊥-module: drop every annotation property NOT in `keep` — its
/// declaration and its annotation assertions — while leaving every other axiom
/// (and its axiom annotations) intact.
///
/// Applies the `--trim true --preserve-structure true` defaults:
///
/// - An annotation property's declaration is dropped.
/// - An `AnnotationAssertion` is dropped when its own property is removed OR it
///   carries a removed axiom annotation — the whole assertion goes (an
///   annotation has no logical structure to preserve).
/// - A *logical* axiom carrying a removed axiom annotation keeps its bare form
///   but loses ALL its annotations: the annotated axiom is removed, then
///   `--preserve-structure` re-adds the unannotated one. So a `{notes=…,
///   source=…}` on a `relationship`/`is_a` (notes removed) collapses to the
///   plain clause — not `{source=…}`.
/// - A logical axiom whose annotations are all kept is left untouched.
///
/// Hand-rolled rather than routed through `cmd::remove`: the removal set is fixed
/// by the explicit `keep` set of entity IRIs the caller hands in (the configured
/// `ANNOTATION_PROPERTIES` plus every seed term) rather than resolved from
/// `--select` groups, and the rules above — together with the subject-side rule
/// below — are the whole specification of what an import module may carry.
/// Folding this into the general selector machinery has to reproduce every one of
/// them.
fn strip_import_annotation_properties(
    model: crate::model::Model,
    keep: &std::collections::HashSet<String>,
) -> crate::model::Model {
    use horned_owl::model::{AnnotationValue, ClassExpression, Component, MutableOntology};
    let prefixes = crate::model::clone_prefixes(&model.prefixes);
    // The annotation properties being removed — every one in the signature that is
    // not kept. `--select complement --select annotation-properties` removes the
    // ENTITY, so an axiom is taken whenever the property appears anywhere in its
    // signature, not only as an assertion's own property: a
    // `SubAnnotationPropertyOf(uberon/core#HOMOLOGY, SynonymTypeProperty)` goes, and
    // so does a synonym whose `hasSynonymType` VALUE names it. Matching on the
    // property alone would leave all sixteen `uberon/core#HOMOLOGY` occurrences in
    // `merged_import.owl`, and they would reach hp-full/hp/hp-international.
    let removed: std::collections::HashSet<String> = crate::cmd::select::signature_entities(&model)
        .annotation_properties
        .into_iter()
        .filter(|p| !keep.contains(p))
        .collect();
    let ann_hits_removed = |a: &horned_owl::model::Annotation<crate::model::Str>| {
        removed.contains(a.ap.0.as_ref())
            || matches!(&a.av, AnnotationValue::IRI(i) if removed.contains(i.as_ref()))
    };
    let mut out = horned_owl::ontology::set::SetOntology::new();
    for ac in model.ont.iter() {
        let has_removed_ann =
            ac.ann.iter().any(|a| !keep.contains(a.ap.0.as_ref()) || ann_hits_removed(a));
        match &ac.component {
            Component::DeclareAnnotationProperty(d) => {
                if keep.contains(d.0 .0.as_ref()) {
                    out.insert(ac.clone());
                }
            }
            // Annotation assertions have no logical structure to preserve — a
            // removed own-property, a removed axiom annotation, OR a SUBJECT that
            // is itself one of the removed properties drops the whole assertion.
            // The SUBJECT is tested first, so `IAO_0000116`'s own label and
            // definition go with the property; keying on the assertion's property
            // alone would leave seven such assertions about `IAO_0000116`,
            // `RO_0002581` and `RO_0002582` in the module.
            Component::AnnotationAssertion(aa) => {
                let subject_removed = matches!(
                    &aa.subject,
                    horned_owl::model::AnnotationSubject::IRI(i) if removed.contains(i.as_ref())
                );
                if keep.contains(aa.ann.ap.0.as_ref()) && !has_removed_ann && !subject_removed {
                    out.insert(ac.clone());
                }
            }
            // A named-subclass `SubClassOf` is the one shape `--preserve-structure`
            // keeps: the annotated axiom is removed and re-added bare. A GCI
            // (anonymous subclass), property chain, equivalence, disjointness, … has
            // no named subclass link to preserve, so with a removed annotation it is
            // dropped whole.
            Component::SubClassOf(sc) if has_removed_ann => {
                if matches!(sc.sub, ClassExpression::Class(_)) {
                    let mut ac2 = ac.clone();
                    ac2.ann.clear();
                    out.insert(ac2);
                }
            }
            // A sub/super-property axiom naming a removed property goes with it.
            Component::SubAnnotationPropertyOf(sp)
                if removed.contains(sp.sub.0.as_ref()) || removed.contains(sp.sup.0.as_ref()) => {}
            _ if has_removed_ann => {}
            _ => {
                out.insert(ac.clone());
            }
        }
    }
    crate::model::Model::from_parts(out, prefixes)
}

/// Whether one of the steps writes the artefact's own target file.
///
/// `query -c <query> $@` is the shape: a CONSTRUCT writes its OUTPUT and leaves
/// the threaded ontology untouched, so the rule's product IS the constructed
/// graph and the recipe has no `-o` at all. Serializing the model
/// afterwards would overwrite EFO's `components/gwas_template.owl` with the
/// template output it was built from, losing all 20,047 constructed triples and
/// with them every `gwas_trait` assertion in `components/gwas_import.owl`.
fn step_writes_target(steps: &[Step], target: &str) -> bool {
    // A command the recipe lets fail (`cmd || true`), or has another answer for
    // (`cmd || other`), writes each file it names itself, so that a command that
    // fails writes none it did not reach (see `Step::MayFail`). Where it is the
    // recipe's last command to work on an
    // ontology and it names the target, the target is its own write; a closing
    // write in its place would make the target from the model as it was before
    // the command, when the command fails.
    if let Some(Step::MayFail(crate::plan::step::Tolerated { steps: cmd, .. }) | Step::OrElse { steps: cmd, .. }) = steps.iter().rev().find(|s| works_on_model(s)) {
        if command_writes(cmd, target) {
            return true;
        }
    }
    let written = step_built_paths(steps);
    steps.iter().enumerate().any(|(at, s)| match s {
        Step::Op(op) | Step::Partial { op, .. } if op.side_outputs().iter().any(|out| out == target) => true,
        // `babelon convert` writes its own output: the babelon PROFILE, a table and not
        // an ontology, or an ontology in Turtle, whatever the name of the output says. A
        // model written in its place would be another file. Where a command after it works
        // on the ontology, the target is that command's.
        Step::Op(Op::Babelon { output, .. }) | Step::Partial { op: Op::Babelon { output, .. }, .. } => {
            output.as_deref() == Some(target) && !steps[at + 1..].iter().any(works_on_model)
        }
        // A plugin command that names the target as one of its OWN output files
        // has already written it, so the model write must not go over the top.
        //
        // UBERON's `subsets/%-view.owl subsets/%-tags.ofn:` is one multi-target
        // rule whose recipe writes the second file with
        // `--write-tags-to subsets/human-tags.ofn`. Planned as two artefacts, the
        // `-tags.ofn` one ran the recipe (correctly writing 13k lines of
        // `oboInOwl:inSubset` assertions) and then serialized the in-flight SUBSET
        // over it: 267,196 lines of full ontology — Declarations, SubClassOf,
        // DisjointClasses — where ROBOT writes tags alone. `uberon.owl` merges
        // both tags files, so the 10x bloat reached every subset built from it.
        Step::OwlmakeCli { args, .. } => args
            .windows(2)
            .any(|w| matches!(w[0].as_str(), "--write-tags-to" | "--bridge-file" | "-o" | "--output")
                && w[1] == target),
        // A fetch straight to `$@` IS the artefact — the bytes off the wire are
        // what the rule produces, and there is no model behind them to serialize.
        // MONDO's `tmp/mondo-lastbase.owl` is a bare
        // `mkdir -p tmp && wget <the last release> -O $@`, and the release-diff
        // reports are read out of it: written over with an empty ontology, the
        // diff sees no previous release and calls all 22,000 terms new.
        Step::File(crate::build::recipe::FileOp::Fetch { dst, .. }) => dst == target,
        Step::OrElse { steps, command, .. } => {
            step_writes_target(steps, target)
                || step_writes_target(&[crate::odk::robot::answering_step(command)], target)
        }
        // A `mv`/`cp` onto the target whose SOURCE an earlier step of this same
        // recipe wrote is a real move: the file it names exists because the recipe
        // put it there, and moving it is how the target gets its content.
        //
        // That is what separates it from output bookkeeping. The common shape,
        // `--output $@.tmp.owl && mv $@.tmp.owl $@`, has its `-o` elided at ingest
        // because the temp file and the target want the same serialization — no
        // step writes `$@.tmp.owl`, the model write puts the bytes straight on the
        // target, and the move is a no-op standing in for it. But where the two
        // want DIFFERENT serializations, ingest keeps the write: ECTO's
        // `merge -i $(SRC) reason -o $@.owl && mv $@.owl $@` builds
        // `tmp/ecto-quick.obo` out of a genuine RDF/XML round trip through
        // `tmp/ecto-quick.obo.owl`. Read as bookkeeping, that produced 27 MB of
        // correct RDF/XML and then replaced it with OBO inferred from the target's
        // extension.
        Step::File(
            crate::build::recipe::FileOp::Move { src, dst }
            | crate::build::recipe::FileOp::Copy { src, dst, .. },
        ) => {
            same_path(dst, target) && src.iter().any(|s| written.iter().any(|w| same_path(w, s)))
        }
        _ => false,
    })
}

/// Whether `steps`, a recipe's, end with the ontology in hand written to `target`: it
/// makes one, and none of its steps puts the file there.
pub(crate) fn writes_its_model(steps: &[Step], target: &str) -> bool {
    threads_a_model(steps)
        && !step_writes_target(steps, target)
        && crate::plan::made::closing_write_follows(steps, &|path| same_path(path, target))
}

/// Whether the steps of one command write `target`: a write or a convert that
/// names it, or a step [`step_writes_target`] reads the target off.
fn command_writes(cmd: &[Step], target: &str) -> bool {
    step_writes_target(cmd, target)
        || cmd.iter().any(|s| match s {
            Step::Op(Op::Write { path }) | Step::Partial { op: Op::Write { path }, .. } => same_path(path, target),
            Step::Op(Op::Convert { output: Some(path), .. })
            | Step::Partial { op: Op::Convert { output: Some(path), .. }, .. } => same_path(path, target),
            _ => false,
        })
}

/// Whether a step works on an ontology in memory: an op, a command that threads
/// the model, the start of a new invocation, or a branch or a command the recipe
/// lets fail that holds one of them.
pub(crate) fn works_on_model(step: &Step) -> bool {
    match step {
        Step::Op(_) | Step::Partial { .. } | Step::Boundary { .. } => true,
        Step::OwlmakeCli { name, .. } => takes_an_ontology(name),
        Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter().any(works_on_model),
        Step::Branch { then_steps, else_steps, .. } => then_steps.iter().chain(else_steps).any(works_on_model),
        _ => false,
    }
}

/// Whether the ontology one of `steps` works on is the pipeline's own, handed
/// from step to step: an op or a command on its own, outside any branch and any
/// command the recipe lets fail.
fn threads_a_model(steps: &[Step]) -> bool {
    steps.iter().any(|s| match s {
        Step::Op(_) | Step::Partial { .. } => true,
        Step::OwlmakeCli { name, .. } => takes_an_ontology(name),
        _ => false,
    })
}

/// Whether the command `name` is a sub-make: it runs targets, and neither reads
/// the ontology in memory nor leaves one.
fn is_sub_make(name: &str) -> bool {
    name == "make"
}

/// Whether the command `name` works on an ontology: every one does but a sub-make
/// and `export-prefixes`, which writes the prefixes of its own command line and has
/// no option that names an ontology. The commands around it work on theirs as if it
/// did not stand there.
pub(crate) fn takes_an_ontology(name: &str) -> bool {
    !is_sub_make(name) && name != "export-prefixes"
}

/// The paths this recipe's steps write by building something, as against by
/// moving or copying a file that already exists. What a later `mv`/`cp` onto the
/// target would be moving, if the recipe made it.
pub(crate) fn step_built_paths(steps: &[Step]) -> Vec<String> {
    let mut out = Vec::new();
    for s in Step::flattened(steps) {
        match s {
            Step::Op(Op::Write { path, .. }) | Step::Partial { op: Op::Write { path, .. }, .. } => {
                out.push(path.clone());
            }
            Step::Op(Op::Babelon { output: Some(o), .. })
            | Step::Partial { op: Op::Babelon { output: Some(o), .. }, .. } => out.push(o.clone()),
            Step::OwlmakeCli { name, args, .. } => {
                if name == "query" {
                    let pairs = args.windows(3).filter(|w| matches!(w[0].as_str(), "--query" | "--select" | "--construct"));
                    out.extend(pairs.map(|w| w[2].clone()));
                }
                for w in args.windows(2) {
                    let written = match name.as_str() {
                        "kgcl:extract" => matches!(w[0].as_str(), "--kgcl-file" | "--yaml-file"),
                        "kgcl:apply" => w[0] == "--reject-file",
                        _ => false,
                    };
                    if written
                        || matches!(
                            w[0].as_str(),
                            "-o" | "--output" | "--write-tags-to" | "--bridge-file" | "--export" | "--explanation"
                        )
                    {
                        out.push(w[1].clone());
                    }
                }
            }
            Step::Op(op) | Step::Partial { op, .. } => out.extend(op.side_outputs()),
            Step::File(crate::build::recipe::FileOp::Fetch { dst, .. }) => out.push(dst.clone()),
            // A shell line's `> FILE` redirect is the file that line builds.
            Step::Shell { .. } | Step::OrElse { .. } => {
                out.extend(crate::plan::gaps::recipe_outputs(std::slice::from_ref(s)));
            }
            _ => {}
        }
    }
    out
}

/// Whether a recipe's first step reads the pipeline input `input`: an op that
/// works on the ontology handed to it, or a subcommand whose arguments name the
/// file. A template that merges into nothing builds its ontology from its rows,
/// and a source op from a table, so neither reads one.
pub(crate) fn opens_on_input(steps: &[Step], input: &str) -> bool {
    match steps.iter().find(|s| !matches!(s, Step::Op(Op::Prefixes { .. }))) {
        Some(Step::Op(op) | Step::Partial { op, .. }) => {
            !matches!(op, Op::Template { merge: false, .. } | Op::Babelon { .. })
        }
        Some(Step::OwlmakeCli { args, .. }) => args.iter().any(|a| a == input),
        _ => false,
    }
}

/// Whether the first of a recipe's ontology commands works on the target's
/// input `input`, which is then an ontology whatever its name says: `robot
/// convert -i terms.src` reads the ontology `terms.src` holds. A command that
/// opens a file of its own, makes its ontology of a table or stands in a branch
/// says nothing of the input.
fn works_on_the_input(steps: &[Step], input: &str) -> bool {
    let first = steps.iter().find(|s| works_on_model(s) && !matches!(s, Step::Op(Op::Prefixes { .. })));
    match first {
        Some(Step::Op(Op::Merge { inputs, .. }) | Step::Partial { op: Op::Merge { inputs, .. }, .. }) => {
            inputs.first().is_some_and(|i| i == input)
        }
        Some(Step::Op(op) | Step::Partial { op, .. }) => !opens_an_ontology(op),
        Some(Step::MayFail(cmd)) => works_on_the_input(cmd, input),
        _ => false,
    }
}

fn run_artefact(
    repo: &Repo,
    a: &crate::plan::ArtefactPlan,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
    out_dir: &Path,
    out: &Path,
) -> Result<()> {
    if !repo.builds() {
        return dry_run::say_recipe(repo, a, out);
    }
    // The plan's catalog is where every document these steps read finds its
    // imports, when it names them as much as when they are read.
    repo.making(&a.target, out, || {
        crate::io::imports::through(planned_places(repo, catalog), || {
            as_the_recipe_of(Some(a), || run_artefact_steps(repo, a, catalog, work, out_dir, out))
        })
    })
}

fn run_artefact_steps(
    repo: &Repo,
    a: &crate::plan::ArtefactPlan,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
    out_dir: &Path,
    out: &Path,
) -> Result<()> {
    repo.own_variables_hold(a)?;
    let given = repo.given_what_ran_before(a)?;
    let a = given.as_ref().unwrap_or(a);
    refuse_steps_without_a_version(repo, &a.target, &a.steps)?;
    // The commands whose output this target's steps take run first, now that
    // its prerequisites are made, and the files they refer to are read; the steps
    // run as they read with both.
    let captured = steps_as_it_starts(repo, a)?;
    // A recipe that does no more than give a variable has no steps left.
    if !a.recipe_variables.gives.is_empty() && captured.as_ref().unwrap_or(&a.steps).is_empty() {
        return Ok(());
    }
    let taken = steps_with_files(repo, captured.as_deref().unwrap_or(&a.steps))?.or(captured);
    let captured;
    let a = match taken {
        Some(steps) => {
            captured = crate::plan::ArtefactPlan { steps, ..a.clone() };
            &captured
        }
        None => a,
    };
    // What is exported is made for this target's recipe as it starts.
    let own = exported_by(&a.steps);
    let _exports = repo.exports_made(&a.target, &own)?;
    let without;
    let a = match own.is_empty() {
        true => a,
        false => {
            let steps = a.steps.iter().filter(|step| !matches!(step, Step::Export { .. })).cloned().collect();
            without = crate::plan::ArtefactPlan { steps, ..a.clone() };
            &without
        }
    };
    let ran = run_read_steps(repo, a, catalog, work, out_dir, out);
    // The steps of a recipe of several lines are each line's own to fail
    // ([`crate::plan::lines`]). What fails here is the one line there is, which leaves
    // the rest of itself undone.
    match crate::plan::lines::may_be_passed_over(&a.steps) {
        true => passed_over(repo, &a.target, ran),
        false => ran,
    }
}

/// Run the steps of `a` as they read once what they take from commands and files is in
/// them.
fn run_read_steps(
    repo: &Repo,
    a: &crate::plan::ArtefactPlan,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
    out_dir: &Path,
    out: &Path,
) -> Result<()> {
    // A rule that threads no ontology runs its steps for their side effects alone.
    // Four shapes qualify, and none of them has a model to serialize at the end:
    //  * no input at all (`$<` empty) — MONDO's `tmp/mondo-lastbase.owl` is a bare
    //    `mkdir -p tmp && wget <the last release> -O $@`;
    //  * a non-ontology input — MONDO's `reports/mondo_release_diff_changed_terms.tsv`
    //    hands `reports/mondo_base_last_release-report.tsv` to a python script;
    //  * a target that is no ontology — `query -f tsv --query … $@`, where the query step
    //    writes the file itself (the input, if it is OWL, is still loaded for it);
    //  * no step that threads a model, whatever the two file types say. MONDO's
    //    `skos.ttl: filtered.obo` is `../utils/mk-skos.pl $< > $@`: OBO in, Turtle
    //    out, both formats owlmake reads and writes, so the first three tests all
    //    pass; on the model path the perl script runs and the threaded model is then
    //    serialized straight over its 15 MB of output — 267 MB of Turtle the next
    //    step cannot parse. Built alone it looks correct, because `filtered.obo`
    //    does not exist yet and the missing input takes this branch.
    // A recipe that redirects its console output builds its target out of what it
    // prints, so the file exists from the moment the command starts — empty when
    // nothing is printed, which is the ordinary outcome of a check that passes.
    // owlmake's ops report on stderr, so the file records the same thing the
    // redirect does: that the recipe ran to the end.
    let _console = match a.stdout_file.as_deref() {
        Some(dst) => {
            let dst = repo.dir.join(dst);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).ok();
            }
            std::fs::write(&dst, b"")
                .with_context(|| format!("creating {} for `{}`", dst.display(), a.target))?;
            Some(redirect_console(dst))
        }
        None => None,
    };
    //
    // Where every ontology command of the recipe stands in a branch or a list
    // that may fail and opens a file of its own, there is no input to look for:
    // each command asks for its file where it stands, and one that is not
    // reached needs none.
    let each_opens_its_own =
        a.steps.iter().any(works_on_model) && !threads_a_model(&a.steps) && !model_read_by(&a.steps);
    let input = a.input.as_deref().filter(|_| !each_opens_its_own);
    let input_path = input.and_then(|i| resolve_input(repo, Some(i), out_dir, work, &a.target).ok());
    // …but an input the plan can BUILD and that is still missing is a failed
    // prerequisite, not "this rule has no input". The cases above are all rules
    // whose input the plan never claims to make; discarding the error for those
    // too meant a target whose prerequisite had just failed carried on from an
    // EMPTY model and reported success.
    //
    // EFO under `-k`: `build/efo.owl` failed on an unresolvable catalog import,
    // and `build/efo.json` then wrote 202 bytes of `"nodes": [], "edges": []`
    // and `build/efo-base.owl` a 995-byte header, both logged `✓ done`. A
    // release that ships a well-formed empty product is worse than one that
    // stops, and `make` does not build a target whose prerequisite failed.
    let is_an_ontology =
        |i: &str| crate::io::Format::from_path(Path::new(i)).is_ok() || works_on_the_input(&a.steps, i);
    let mut first_command_fails = false;
    if input_path.is_none() {
        if let Some(i) = input {
            // …unless the input IS the target, which is not a prerequisite at all
            // but a file this recipe's own earlier step writes (`wget … -O $@` /
            // `git show … > $@`, then `merge -i $@`). Nothing has built it yet
            // because nothing was supposed to.
            let self_input = i == a.target;
            let not_built_this_run =
                assumed_new(repo, i) || skip_missing_intermediate(repo, &a.target, i);
            // A mirror is as buildable as a planned target — `resolve_input`
            // fetches it — so reaching here with one means that fetch FAILED,
            // and carrying on from an empty model would bury the failure. What the
            // target does not say it needs is made for it by neither.
            let undeclared = undeclared(repo, i);
            let mirror = mirror_import_for(repo, i).is_some();
            let buildable = undeclared.is_none() && (repo.target(i).is_some() || mirror);
            // Any other target the input names, and a mirror whose recipe has run and
            // written none, has been brought up to date and is no file: a grouping of other targets, which has no recipe, or a check
            // whose recipe writes none. Only a recipe whose first ontology command
            // works on the input wants the file. One that stamps, copies or starts a
            // make goes on, and so does one that lets that command fail (`|| true`).
            let wanted = if mirror && !repo.leaves_no_file(i) {
                is_an_ontology(i)
            } else {
                let tolerated = matches!(a.steps.iter().find(|s| works_on_model(s)), Some(Step::MayFail(_)));
                works_on_the_input(&a.steps, i) && !tolerated
            };
            // An input whose build waits for this one, a target this one is
            // built on the way to, is read as it stands: nothing makes it before
            // the recipe reads it.
            let circular = circular(repo, i).filter(|_| !self_input);
            // A run that goes on past what fails (`-i`) runs the recipe all the same,
            // and it is the command that opens the file which fails.
            let goes_on = wanted && repo.ignore_errors;
            if wanted && !self_input && !not_built_this_run && buildable && circular.is_none() && !goes_on {
                bail!(
                    "input `{i}` of `{}` was not built — its rule failed, was skipped or writes no file \
                     of that name, so there is nothing to build `{}` from",
                    a.target,
                    a.target
                );
            }
            // An input no rule builds is a file the recipe expects to find. A
            // recipe that opens by reading it has nothing to read, so the target
            // fails with the file named and nothing is written. A phony name is
            // not a file, and a recipe that makes the input itself reads it at
            // the invocation boundary after the step that writes it.
            let absent = !self_input
                && !not_built_this_run
                && (!buildable || circular.is_some() || goes_on)
                && !repo.plan.is_phony(i);
            let why = match (&circular, &undeclared) {
                (Some(c), _) => format!(": {}", c.unmade()),
                (None, Some(why)) if repo.target(i).is_some() => format!(", and {why}"),
                (None, _) if buildable => ": its rule left none".to_string(),
                (None, _) => ", and no rule builds it".to_string(),
            };
            if absent && opens_on_input(&a.steps, i) {
                bail!("input `{i}` of `{}` does not exist{why}", a.target);
            }
            // Where the command that opens on it is one the recipe lets fail
            // (`cmd || true`), it is that command that fails, for want of the
            // file, and the recipe goes on without it: nothing the command
            // would have done is done, and a target it would have written is
            // not written.
            if let Some(Step::MayFail(cmd)) = a.steps.first().filter(|_| absent) {
                if opens_on_input(cmd, i) {
                    let what: Vec<String> = cmd.iter().map(Step::label).collect();
                    status!("(tolerated) {}: input `{i}` of `{}` does not exist{why}", what.join(", "), a.target);
                    first_command_fails = true;
                }
            }
        }
    }
    // The file read is the input itself, or the mirror the input stands for,
    // whose own name says what it holds.
    let input_is_ontology = input_path.as_deref().is_some_and(|p| {
        crate::io::Format::from_path(p).is_ok() || a.input.as_deref().is_some_and(is_an_ontology)
    });
    let after_first;
    let a = if first_command_fails {
        after_first = crate::plan::ArtefactPlan { steps: a.steps[1..].to_vec(), ..a.clone() };
        &after_first
    } else {
        a
    };
    // Whether this rule has an ontology of its own to serialize at the end.
    //
    // Only an ontology command makes one. A file operation, a `cp` or `mv` of the
    // target among them, makes a file: `cp x.owl $@` is the whole of the target
    // until a line after it edits it, and serializing a model over that, or over
    // what `touch $@` or `wget … -O $@` made, replaces what the recipe built with
    // an ontology it never asked for.
    //
    // This target's recipe is its own run, so its blank nodes number from the
    // start: the ids an artefact carries are the same whether it is built alone
    // or after twenty others. Reset HERE, before either branch and past the
    // prerequisite walk — a prerequisite built on the way in is a run of its own
    // and leaves the counter wherever its last parse did.
    crate::io::reset_anon_counter();
    let threads_model = threads_a_model(&a.steps);
    // The target is an ontology where its name is one's, and where the closing write of
    // the recipe makes it, whatever its name: `convert -f ofn -o o.txt` writes functional
    // syntax to `o.txt`. A closing write that neither the name nor the recipe gives a
    // format fails, as the command it stands for does.
    let target_is_ontology = crate::io::Format::from_path(Path::new(&a.target)).is_ok()
        || (threads_model
            && !a.side_effect_only
            && crate::plan::made::closing_write_follows(&a.steps, &|path| names_one_file(repo, path, &a.target)));
    // A recipe none of whose steps works on an ontology — file operations, shell
    // lines, `jq` — opens none and builds none, so no write stands in for
    // anything. Its files are data to its commands, whatever their names say they
    // hold: `cp $< $@` is a byte copy of a file that is never parsed, and the
    // `in.json` of `jq . $< > $@` is any JSON at all. Nor is the input read where
    // each of the recipe's ontology commands opens a file of its own.
    let needs_model = model_read_by(&a.steps);
    // A template that merges into nothing takes names from the input, and no label
    // of it heads an entity of what it hands on.
    let for_a_template = opens_with_a_template(&a.steps);
    // A *source* op (`babelon convert`) reads a non-OWL input — `$<` is a TSV — and
    // builds the model itself, so `!input_is_ontology` must NOT divert it into the
    // branch below. That branch writes the target only when it does not already
    // exist, and every `translations/%.babelon.owl` IS committed — so taking it
    // would keep the checked-in copy and publish a stale translation, leaving
    // HPO's `hp-fr.babelon.owl` on its committed `versionInfo` and pre-refresh
    // `source_value`s after a build that reports making it.
    // …but a `babelon convert --output-format json` step is NOT a model source:
    // it writes the babelon table and threads nothing, so it belongs in the
    // side-effect branch with `step_writes_target`. So does one that writes the
    // target itself and is the last to work on the ontology.
    let starts_from_source = matches!(
        a.steps.iter().find(|s| !matches!(s, Step::Op(Op::Prefixes { .. }))),
        Some(Step::Op(Op::Babelon { format, .. })) if format.as_deref() != Some("json")
    ) && !step_writes_target(&a.steps, &a.target);
    if !starts_from_source
        && (!input_is_ontology
            || !target_is_ontology
            || !threads_model
            || step_writes_target(&a.steps, &a.target))
    {
        // Whether this rule ends by serialising its own model over the target —
        // decided before the steps run, because it is what tells `run_steps` that a
        // command's closing `-o $@` is that write.
        //
        // Usually the steps wrote `$@` themselves. But a rule can reach here for
        // want of an INPUT while still building a model of its own: a target whose
        // prerequisite is commented out (`#$(SRC)`) gets its ontology from
        // `merge -i $(SRC)`, so `$<` is empty and the pipeline nonetheless has
        // something to serialize. Write it rather than reporting a rule that
        // produced nothing.
        //
        // Only when the STEPS built it. A rule whose recipe threads no model has
        // nothing of its own to write — the model here is just its input, and
        // saving that copies the input under the target's name. `check_rdfxml_%:
        // %` is `check-rdfxml $<`: a check that creates no file, and whose target
        // ends in `.owl`, so it would leave a 41 MB copy of `<id>-full.owl` at
        // `check_rdfxml_<id>-full.owl` in the repository every build.
        //
        // What decides it is whether a STEP already wrote the target, not whether
        // the target happens to be on disk: `translations/%.synonyms.owl` is
        // `template --template %.synonyms.tsv … convert -f owl --output $@`, a
        // model built from a TSV, and every one of those files is committed — so
        // a presence test skips the write and the release ships the previous
        // release's translation under this release's version IRI.
        // …and only when there is a model to write. A recipe with no ontology
        // command in it threads nothing, so the model here is the empty one, and
        // serializing it over the target replaces whatever the recipe produced.
        //
        // …and never where a `cp` or `mv` of the recipe puts a file at the target:
        // the target is that file, and a command that writes it again after that
        // has a write of its own among the steps.
        //
        // …and never where the steps end with the target on disk, because one of
        // them wrote it part way through or a command worked on it: that is known
        // when they have run ([`Made`]).
        //
        // …and never where no command of the recipe writes its ontology there
        // ([`crate::plan::ArtefactPlan::side_effect_only`]).
        let writes_model_after = target_is_ontology
            && threads_model
            && !a.side_effect_only
            && !step_writes_target(&a.steps, &a.target)
            && !a.steps.iter().any(|s| matches!(s, Step::File(op) if copied_onto(repo, op, &a.target).is_some()));
        let mut model = match &input_path {
            Some(p) if read_by_the_commands(repo, &a.steps, Some(&a.target), writes_model_after, p) => {
                crate::model::Model::unopened()
            }
            Some(p) if input_is_ontology && for_a_template => names_for_a_template(repo, catalog, || open_file(p)),
            Some(p) if input_is_ontology && needs_model => crate::io::load(p)?,
            _ => crate::model::Model::unopened(),
        };
        // Same closure-label rule as the artefact path: a functional write
        // banners each entity with the label it carries ANYWHERE in the closure
        // (`normalize_src` re-serialises the edit file, whose pattern classes
        // are labelled only by the imported definitions module). The read spends
        // no blank-node ids — see the artefact path.
        if !for_a_template && model.banner_labels.is_empty() && writes_functional_syntax(repo, &a.target, &a.steps) {
            let mark = crate::io::anon_counter();
            // The document's identity at write time: the last version IRI a step
            // of this pipeline sets, if any.
            let write_version = a.steps.iter().rev().find_map(|s| match s {
                Step::Op(Op::Annotate(sp))
                | Step::Partial { op: Op::Annotate(sp), .. } => sp.version_iri.clone(),
                _ => None,
            });
            model.banner_docs = closure_banner_docs(&model, &repo.dir, catalog)?;
            let mut root = crate::cmd::banner_doc_of(&model, true);
            root.version = write_version.or(root.version);
            model.banner_labels = crate::cmd::fold_banner_docs(&model.banner_docs, &root);
            crate::io::set_anon_counter(mark);
        }
        // Named the way `Op::Merge` will name it, so `merge -i $<` recognises the
        // file the model already holds however either side spelled the token.
        let threaded_from = input_path
            .as_ref()
            .filter(|_| input_is_ontology)
            .and(a.input.as_deref())
            .and_then(|t| repo.target_file(t));
        let mut made = Made::at_the_start(a.side_effect_only);
        model.read_from = threaded_from.clone().map(crate::model::ReadFrom::File);
        if let Some(read_from) = model.read_from.clone() {
            model.opened_from(read_from);
        }
        // A file a step writes in functional syntax on the way is bannered from
        // the same documents.
        prime_banner_docs(repo, &mut model, catalog, &a.target, &a.steps)?;
        let mut model = run_steps(
            repo,
            &a.steps,
            model,
            catalog,
            work,
            Some(&a.target),
            writes_model_after,
            false,
            writes_model_after,
            threaded_from.as_deref(),
            &mut made,
        )
        .with_context(|| format!("building {}", a.target))?;
        if writes_model_after && made.is_left_to_the_end() {
            let dest = repo.dir.join(&a.target);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).ok();
            }
            match recipe_format(repo, a) {
                Some(f) => crate::io::save_as(&mut model, &dest, f),
                None => crate::io::save(&mut model, &dest),
            }
            .with_context(|| format!("building {}", a.target))?;
            clear_staging(repo, a);
        }
        return surface_produced(repo, a, out);
    }
    // Whether the model is written over the target at the end (see below), where
    // the steps leave it to that write.
    let hands_one_on = |s: &Step| match s {
        Step::Op(_) | Step::Partial { .. } => true,
        Step::OwlmakeCli { name, args, .. } => takes_an_ontology(name) && !is_terminal_command(name, args),
        _ => false,
    };
    let no_model_op = !a.steps.is_empty() && !a.steps.iter().any(hands_one_on);
    let model_written = !no_model_op && !a.side_effect_only;
    // A *source* op (e.g. `babelon convert`) reads a non-OWL input (`$<` is a
    // TSV) and produces the model itself — so skip the OWL load and start empty.
    let mut threaded_from: Option<PathBuf> = None;
    // Nor is the input read where the first command line opens a file of its own.
    let mut model = if starts_from_source || !needs_model {
        crate::model::Model::unopened()
    } else {
        // Load the pipeline input (`$<`) once, then thread the model through every
        // step in memory — no temp-file re-parsing between steps.
        let input = resolve_input(repo, a.input.as_deref(), out_dir, work, &a.target)?;
        let mut m = match for_a_template {
            true => names_for_a_template(repo, catalog, || open_file(&input)),
            false if read_by_the_commands(repo, &a.steps, Some(&a.target), model_written, &input) => {
                crate::model::Model::unopened()
            }
            false => crate::io::load(&input)?,
        };
        // A functional document banners each entity with the label it carries
        // ANYWHERE in the closure — an edit file that only DECLARES a class still
        // names it by the label its imported pattern module asserts. The closure is
        // read for its labels alone and dropped; nothing here changes an axiom.
        //
        // Only for a rule that writes functional syntax: reading the closure costs
        // a load of every imported document, and no other serialization has these
        // banners to fill in.
        if !for_a_template && m.banner_labels.is_empty() && writes_functional_syntax(repo, &a.target, &a.steps) {
            // …and it spends no blank-node ids either. The documents are read for
            // their labels and dropped, so the ids their anonymous individuals
            // would take are ids this artefact never writes; leaving the count
            // where the read pushed it numbers the artefact's OWN nodes from after
            // a whole closure that is not in it.
            let mark = crate::io::anon_counter();
            // The document's identity at write time: the last version IRI a step
            // of this pipeline sets, if any.
            let write_version = a.steps.iter().rev().find_map(|s| match s {
                Step::Op(Op::Annotate(sp))
                | Step::Partial { op: Op::Annotate(sp), .. } => sp.version_iri.clone(),
                _ => None,
            });
            m.banner_docs = closure_banner_docs(&m, &repo.dir, catalog)?;
            let mut root = crate::cmd::banner_doc_of(&m, true);
            root.version = write_version.or(root.version);
            m.banner_labels = crate::cmd::fold_banner_docs(&m.banner_docs, &root);
            crate::io::set_anon_counter(mark);
        }
        threaded_from = a.input.as_deref().and_then(|t| repo.target_file(t)).or(Some(input));
        m.read_from = threaded_from.clone().map(crate::model::ReadFrom::File);
        if let Some(read_from) = m.read_from.clone() {
            m.opened_from(read_from);
        }
        // A file a step writes in functional syntax on the way is bannered from
        // the same documents.
        prime_banner_docs(repo, &mut m, catalog, &a.target, &a.steps)?;
        m
    };

    // Import closure as a read-only reasoning context. MONDO's `reasoned.owl` is
    // built from `filtered.owl`, whose `owl:imports` are kept as declarations
    // (`merge --collapse-import-closure false`): reason/relax/reduce run over the
    // root ontology with the imports loaded only for *entailment*, and the
    // imported axioms are merged in *verbatim* only at the later collapsing merge
    // (`mondo.owl`). So while the model still declares (uncollapsed) imports,
    // reason/reduce treat them as a closure rather than folding them into — and
    // reducing — the root. Loaded lazily and cached.
    let mut closure = Closure::default();

    // Where the target stands between the steps. One that a step leaves on disk —
    // written part way through, edited by a command, or put there by a `cp`, an
    // `mv` or a shell step's REDIRECT — is the artefact, and the model write below
    // would clobber it. MONDO's `mondo.obo` ends `grep -v ^owl-axioms $@.tmp.obo >
    // $@`, whose whole job is to drop a line the model still holds — serialising
    // the model over it would put `owl-axioms:` straight back.
    let mut made = Made::at_the_start(a.side_effect_only);
    // The catalog the invocation's documents find their imports by, as in
    // `run_steps`.
    let planned = catalog;
    let mut opened_by: Option<OpenedBy> = None;
    for (ix, step) in a.steps.iter().enumerate() {
        let catalog = opened_by.as_ref().map_or(planned, |by| &by.catalog);
        let later = &a.steps[ix + 1..];
        let read_back = model_read_by(later);
        // As in `run_steps`.
        let in_model = Some(&*a.target).filter(|_| made != Made::Put);
        let kept = goes_on_from(repo, later, in_model, model_written);
        if !kept && !model_used_by(repo, std::slice::from_ref(step), in_model) {
            let_go(&mut model);
        }
        // Whether the write at the end stands in for this step's own write of
        // the target, as in `run_steps`.
        let closing_write_follows = model_written && left_to_the_end(repo, later, &a.target);
        let after = |made: Made| made.after(step, &names_target(repo, step, &a.target), closing_write_follows);
        // A write of the target part way through: a command's `-o $@` that a
        // later step goes on past. The target holds the document as it stands
        // here, or as a step after this one leaves the file.
        let written_here = match step {
            Step::Op(Op::Write { path }) => Some((path, None)),
            Step::Op(Op::Convert { output: Some(path), format, .. }) if !closing_write_follows => {
                Some((path, format.as_deref().and_then(|f| crate::io::Format::from_option(f).ok())))
            }
            _ => None,
        }
        .filter(|(path, _)| names_one_file(repo, path, &a.target));
        if let Some((_, format)) = written_here {
            if let Step::Op(op @ Op::Convert { .. }) = step {
                let written = convert_format(repo, op, Some(&a.target), &a.steps);
                model = apply_op(repo, op, model, catalog, work, None, threaded_from.as_deref(), written)?;
            }
            let here = repo.dir.join(&a.target);
            let format = format.or_else(|| crate::io::Format::of_output(&here).ok());
            // The steps after it go on with the model the command wrote, so the
            // write that declares what the document needs takes a copy when one
            // of them reads it.
            let mut doc = match read_back {
                true => model.clone(),
                false => std::mem::replace(&mut model, crate::model::Model::new()),
            };
            complete_document(repo, a, &mut doc, format, &mut closure, catalog)?;
            save_target(&mut doc, &here, format)?;
            made = after(made);
            continue;
        }
        let op = match step {
            Step::Op(op) => op,
            // A new tool invocation: it shares nothing with the last but files, so
            // the model it works on is its OWN input, re-read from disk. The
            // artefact pipeline reaches the same boundaries the prerequisite
            // pipeline does — MONDO's `mondo-international.owl` builds
            // `../translations/mondo-jp.babelon.owl`, whose recipe has one — and
            // without this arm the step fell through to the catch-all and failed
            // the target outright.
            Step::Boundary { input, catalog: named } => {
                let_go(&mut model);
                crate::io::reset_anon_counter();
                // The one before is put back first.
                drop(opened_by.take());
                let opens = input.as_deref().filter(|input| !is_url(input)).map(|input| repo.dir.join(input));
                opened_by = named.as_deref().map(|named| OpenedBy::for_file(repo, named, opens.as_deref()));
                let catalog = opened_by.as_ref().map_or(planned, |by| &by.catalog);
                match input.as_deref() {
                    Some(first) => {
                        threaded_from = match is_url(first) {
                            true => None,
                            false => repo.target_file(first),
                        };
                        model = match threaded_from.as_deref() {
                            Some(file) if read_by_the_commands(repo, later, Some(&a.target), model_written, file) => {
                                crate::model::Model::unopened()
                            }
                            file => open_invocation(repo, first, file, later, catalog)?,
                        };
                    }
                    None => {
                        model = crate::model::Model::unopened();
                        threaded_from = None;
                    }
                }
                // Another document has a closure of its own.
                closure = Closure::default();
                prime_banner_docs(repo, &mut model, catalog, &a.target, &a.steps)?;
                made = after(made);
                continue;
            }
            Step::NextLine => continue,
            // A file operation runs where it stands, as in `run_steps`. A `cp` or
            // `mv` onto the target puts the file there that is the target: the
            // steps after it work on that file, and no closing write goes over it.
            Step::File(op) => {
                model = run_file_step_in_pipeline(
                    repo,
                    step,
                    op,
                    model,
                    Some(&a.target),
                    made == Made::InModel,
                    recipe_format(repo, a),
                    read_back,
                )?;
                made = after(made);
                continue;
            }
            // A branch: decide on the (natively-evaluated) condition and run the
            // matching body in the same model pipeline.
            Step::Branch { condition, then_steps, else_steps } => {
                let body = if eval_condition(repo, condition)? { then_steps } else { else_steps };
                model = run_steps(
                    repo,
                    body,
                    model,
                    catalog,
                    work,
                    Some(&a.target),
                    closing_write_follows,
                    read_back,
                    kept,
                    threaded_from.as_deref(),
                    &mut made,
                )?;
                continue;
            }
            // `cmd || true` and `cmd || other` — handed to `run_steps`, which owns
            // the one implementation of going on from a failure.
            Step::MayFail(_) | Step::OrElse { .. } => {
                model = run_steps(
                    repo,
                    std::slice::from_ref(step),
                    model,
                    catalog,
                    work,
                    Some(&a.target),
                    closing_write_follows,
                    read_back,
                    kept,
                    threaded_from.as_deref(),
                    &mut made,
                )?;
                continue;
            }
            // An out-of-pipeline step (perl/sed/jq/`report`/…) runs where it
            // sits, so the ops around it stay native.
            s if is_shell_step(s) => {
                model = run_shell_step_in_pipeline(
                    repo,
                    s,
                    model,
                    Some(&a.target),
                    work,
                    made == Made::InModel,
                    threaded_from.as_deref(),
                    recipe_format(repo, a),
                    read_back,
                    kept,
                )?;
                made = after(made);
                continue;
            }
            Step::UnsupportedSubcommand(name) => {
                bail!("recipe names the ontology subcommand `{name}`, which owlmake does not implement")
            }
            Step::UnsupportedOptions { command, options } => {
                bail!("recipe gives `{command}` options owlmake does not read: {}", options.join(", "))
            }
            Step::Refused { message } => bail!("{message}"),
            // The commands a target captures have run, and its steps been
            // rewritten with what they printed, before any step is reached.
            Step::Capture { .. } | Step::Export { .. } | Step::Rule { .. } => {
                bail!("internal: a step that leads a recipe reached the steps it is run ahead of")
            }
            _ => bail!("internal: uncovered step reached executor: {}", step.label()),
        };
        let cl = closure.for_op(repo, op, &model, catalog)?;
        let before = BannerDocs::of(&model);
        let written = convert_format(repo, op, Some(&a.target), &a.steps);
        model = apply_op(repo, op, model, catalog, work, cl, threaded_from.as_deref(), written)?;
        before.hand_on(repo, &mut model, catalog, Some(&a.target), &a.steps)?;
        dump_step(&a.target, &model);
        write_step_output(repo, op, &mut model, Some(&a.target), closing_write_follows)?;
        made = after(made);
    }
    let catalog = opened_by.as_ref().map_or(planned, |by| &by.catalog);
    write_artefact(repo, a, model, &mut closure, catalog, out, made, no_model_op)
}

/// Give `model` what the document written of `a`'s target in `format` states
/// besides the model's own axioms: what its import closure decides, and the
/// declaration of each annotation property it uses.
fn complete_document(
    repo: &Repo,
    a: &crate::plan::ArtefactPlan,
    model: &mut crate::model::Model,
    format: Option<crate::io::Format>,
    closure: &mut Closure,
    catalog: &BTreeMap<String, PathBuf>,
) -> Result<()> {
    // Resolve the import closure before writing: the writer needs the closure's
    // entities to decide what a document that imports states of an entity it only
    // names, so a property the closure declares gets no declaration of its own.
    if model_has_imports(model) && writes_among_imports(format) {
        if let Some(cl) = closure.of(repo, model, catalog)? {
            model.imports_closure = cl.imports_closure.clone();
            // A functional document names each entity's section after its label,
            // and an entity the root only REFERENCES is labelled by the ontology
            // that declares it. `oba-edit.obo` gives `OBA:0000003` no `name:` at
            // all — the label is in the `patterns/definitions.owl` it imports — so
            // without the closure every such section falls back to the IRI.
            model.banner_labels = closure_labels(cl);
        }
    }
    // An OBO document comments every clause target that has a label — and a
    // target the root only references (a GO process in a `relationship:`, a
    // BFO class in an `is_a:`) is labelled by the ontology that declares it.
    // MONDO's `filtered.obo` keeps its four imports, so its 34,000 clause
    // comments come from the closure.
    if format == Some(crate::io::Format::Obo) && model_has_imports(model) {
        if let Some(cl) = closure.of(repo, model, catalog)? {
            model.imports_closure = cl.imports_closure.clone();
        }
    }

    Ok(())
}

/// Write `model` to `path`, a target of the build, in `format`. Targets can name
/// a subdirectory (e.g. `tmp/<id>-preprocess.owl`), which is made where it is not
/// there.
fn save_target(model: &mut crate::model::Model, path: &Path, format: Option<crate::io::Format>) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let format = format.map_or_else(|| crate::io::Format::of_output(path), Ok)?;
    crate::io::save_as(model, path, format)
}

/// Write an artefact's target from `model`, as the closing write of its steps:
/// in the format the recipe writes it in, declaring what the document needs. A
/// target the steps left on disk (`made`), or a rule with no pipeline op
/// (`no_model_op`), keeps what its steps produced. A later step that names the
/// target reads the file.
#[allow(clippy::too_many_arguments)]
fn write_artefact(
    repo: &Repo,
    a: &crate::plan::ArtefactPlan,
    mut model: crate::model::Model,
    closure: &mut Closure,
    catalog: &BTreeMap<String, PathBuf>,
    out: &Path,
    made: Made,
    no_model_op: bool,
) -> Result<()> {
    // A step already produced the artefact, by a write of its own, a copy, a move
    // or a redirection, or a command worked on it — that file IS the output, and
    // re-serialising the model would undo whatever the step did. Nor is there
    // anything to write where no command of the recipe writes its ontology here.
    if !made.is_left_to_the_end() {
        return surface_produced(repo, a, out);
    }
    // Write the final result in the artefact's format (from its extension).
    // (Set-valued operand lists are canonicalised by `save_as` itself, the one
    // boundary every serialization passes through.)
    // Use the release RDF/XML writer (owlrdf.rs) for EVERY `.owl` target, release
    // products AND intermediates. An intermediate's prefix set propagates
    // downstream (filtered.owl → reasoned.owl → mondo.owl, each read from the file
    // before it), so using the default writer for intermediates leaks a
    // different prefix choice (`dcterms` where the released files carry `terms`)
    // into the release artefacts. Non-`.owl` targets (`.obo`, `.json`, `.ofn`) are
    // unaffected.
    // That writer's namespace manager collects the entities that need a namespace
    // across the import closure as well as the root, so an ontology whose imports
    // are kept uncollapsed still declares its closure's annotation-property
    // prefixes. That is the whole reason MONDO's `filtered.owl` carries
    // `xmlns:doap` (from `merged_import.owl`) and `xmlns:protege` (from
    // `omo_import.owl`) without a single triple using either — and, since each step
    // re-reads the previous file's prefix map, why every downstream artefact
    // carries them too. The closure's entities are recorded above.
    let format = recipe_format(repo, a).or_else(|| crate::io::Format::of_output(out).ok());
    // Same for a recipe with NO PIPELINE OP in it at all — only file operations
    // and shell commands. Those produce the target themselves and leave no model
    // to serialise, so writing one replaces whatever they wrote. A stamped
    // component's rule is `test -f $@ || touch $@`, and writing the (empty) pipeline
    // model here REPLACED `components/bridge.owl` and `components/ecto-xrefs.owl`
    // with an ontology carrying neither their IRI nor their version IRI — repo
    // content destroyed by a build that only meant to touch a file.
    // This holds whether or not the target already exists. A rule with no
    // pipeline op owns its own output, and where it deliberately writes NOTHING
    // there is no model to put there. A checking rule of the shape
    // `check_rdfxml_%: %`, whose recipe reads the PREREQUISITE and creates no
    // file, is always out of date and simply runs again; writing the threaded
    // model would leave a copy of the artefact it had just checked at every such
    // target.
    if no_model_op {
        return surface_produced(repo, a, out);
    }
    complete_document(repo, a, &mut model, format, closure, catalog)?;
    save_target(&mut model, out, format)?;
    clear_staging(repo, a);
    Ok(())
}

/// Surface a target a rule wrote itself. Steps run in the ontology directory (so
/// their relative `$<`/`$@` paths resolve), which is not necessarily where the
/// build wants the artefact: copy it to `out`. The file is not read: the rule
/// holds no model of it, and its extension does not make it an ontology — a
/// `.json` a recipe writes may be any JSON at all. Used by rules that thread no
/// model of their own.
///
/// A recipe carries no post-condition: what it promises is that its commands ran,
/// and one that fails has stopped the build before this. So a target that is not
/// there afterwards is no failure. The rule writes some other file
/// (`diffr-%: … ; robot diff … -o reports/diff-$*.txt`), or none, and it is out
/// of date and runs again the next time it is asked for. MONDO's
/// `report-base-query-obsoletioncandidates-withcomment` is a pattern target whose
/// recipe writes `reports/report-base-$*.tsv`, and the rule that consumes it
/// (`reports/mondo_obsoletioncandidates.tsv`) copies that file, not the target.
///
/// Where the target's name is a file's and its steps write files, the build says
/// that none of them was this one: a recipe that was meant to make it and did not
/// shows there, and not only in whatever reads the file next.
fn surface_produced(repo: &Repo, a: &crate::plan::ArtefactPlan, out: &Path) -> Result<()> {
    let produced = repo.dir.join(&a.target);
    if !produced.exists() {
        if repo.plan.writes_target(a) {
            status!("make: `{}` was run and left no file of that name", a.target);
        }
        return Ok(());
    }
    // An output directory holds a target as a hard link to the file here
    // ([`mirror_into_ontology_dir`]), so what a step wrote in place is there
    // already, and copying the file onto itself would empty it.
    if !recipe::same_file(&produced, out) {
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        std::fs::copy(&produced, out)
            .with_context(|| format!("copying {} to {}", produced.display(), out.display()))?;
    }
    Ok(())
}

/// Build a target on demand from its plan rule when the file is missing,
/// recursively building any prerequisites that have their own rules first, then
/// running the rule's own steps (so `robot`/`jq`/`sssom`/`python3` recipe lines
/// all run). Returns whether the file exists afterwards. A no-op when the file is
/// already present or there is no rule for it; bounded by `depth`.
///
/// This is what lets owlmake produce *generated* prerequisites — e.g. uPheno's
/// SSSOM mapping components, built by `sssom`/`python3` rules — rather than
/// assuming every component ships pre-built.
fn ensure_built(repo: &Repo, rel: &str, depth: usize) -> Result<bool> {
    if repo.there(&repo.dir.join(rel)) {
        return Ok(true);
    }
    if depth == 0 {
        return Ok(false);
    }
    let Some(a) = repo.target(rel) else {
        return Ok(false); // the plan cannot build it
    };
    for pre in &a.needs {
        if !repo.there(&repo.dir.join(pre)) && repo.target(pre).is_some() {
            ensure_built(repo, pre, depth - 1)?;
        }
    }
    if repo.builds() {
        status!("make:   building prerequisite {rel}");
    }
    let mut seen = std::collections::HashSet::new();
    run_target_recipe_inner(repo, rel, &mut seen)?;
    Ok(repo.there(&repo.dir.join(rel)))
}

/// Does any EXISTING prerequisite of `target` post-date it? The other rebuild
/// condition, alongside the target being absent.
///
/// Existence alone is not enough: MONDO COMMITS
/// `reports/mondo_base_current_release-report.tsv`, so on a fresh clone it is
/// always present; without this test it is never regenerated and the release-diff
/// reports are computed from a stale copy (`MONDO:0001315` still labelled
/// "neurocirculatory asthenia" where the `mondo-base.owl` built moments earlier
/// says "orthostatic intolerance").
///
/// A prerequisite whose rule made no file of its name is one no file is as new
/// as ([`Repo::needs_what_is_no_file`]). Any other that does not exist contributes
/// nothing here — but only because [`Release::file`] has already built every
/// prerequisite that has a rule, so it is one nothing can build. Absence is not
/// a licence to skip the rule: read that way, MP's committed `mp-ja.babelon.owl`
/// never gets rebuilt.
fn prereq_is_newer(repo: &Repo, p: &ArtefactPlan, made: std::time::SystemTime) -> bool {
    repo.needs_what_is_no_file(p)
        || p.needs.iter().any(|need| !p.order_only.contains(need) && newer_than(repo, need, made))
}

/// Whether the file `need` names exists and is newer than `made`. A release
/// artefact is looked for where this run writes it too ([`Repo::target_file`]).
fn newer_than(repo: &Repo, need: &str, made: std::time::SystemTime) -> bool {
    let Some(file) = repo.target_file(need) else { return false };
    repo.modified(&file).is_some_and(|m| m > made)
}

/// Build one planned prerequisite, from its recorded steps alone.
///
/// The step list is the plan's: shell lines were expanded (`$@`/`$<`/`$^`/`$*`
/// resolved, variables substituted) when the plan was built, so they run
/// verbatim. A prerequisite made entirely of native operations goes
/// through the same in-memory pipeline as an artefact; one containing a genuine
/// shell step (a `curl` plugin install, a perl/grep pass) has its recorded lines
/// executed directly.
fn build_prerequisite(
    repo: &Repo,
    p: &crate::plan::ArtefactPlan,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
    output_dir: &Path,
) -> Result<()> {
    if let Some(rules) = p.rules() {
        return make_by_each_rule(repo, &p.target, &rules, &mut Default::default());
    }
    // The same refusal as the recipe path: a prerequisite that neither exists
    // nor has a rule fails the target BEFORE its recipe runs, so a doomed
    // recipe's redirect and staging files are never created.
    for pre in &p.needs {
        if repo.there(&repo.dir.join(pre))
            || repo.target(pre).is_some()
            || repo.plan.is_phony(pre)
            || image::is_served(pre)
            || patterns::is_product(repo, pre)
            || mirror_import_for(repo, pre).is_some()
        {
            continue;
        }
        return Err(no_rule(pre, &p.target));
    }
    if repo.builds() {
        status!("make:   building prerequisite {}", p.target);
    }
    // A target's directory is not created for it, and recipes usually don't
    // create it either — they rely on some earlier rule having made it. That
    // earlier rule is often conditional on what is already on disk: a
    // `$(ROBOT_PLUGINS_DIRECTORY)/%.jar` pattern rule does the `mkdir -p`, but it
    // only fires for a jar already sitting under `/tools/robot-plugins`, which an
    // ordinary checkout does not have — so the explicit `flybase.jar`/`uberon.jar`
    // rules run `curl -o tmp/plugins/…` into a directory nothing created. Make the
    // target's parent first; it is always safe and removes a whole class of
    // failures where one rule assumed another had already made the directory.
    if let Some(parent) = Path::new(&p.target).parent() {
        if !parent.as_os_str().is_empty() && repo.builds() {
            std::fs::create_dir_all(repo.dir.join(parent)).ok();
        }
    }
    // A prerequisite is built by the same step pipeline as an artefact, which
    // already handles the shapes that thread no model: no resolvable input (CL's
    // `component-download-%.owl` rules pull the ontology straight from a URL), a
    // non-ontology input, or a non-ontology target (`tmp/simple_seed.txt` is a
    // `query -f csv … out.txt` whose query step writes the file itself).
    // A grouping target has no steps: its prerequisites were built by the caller
    // and there is nothing else to do. Handing it to the artefact pipeline would
    // ask that pipeline to write a file named after a target that names no file.
    if !p.has_a_recipe() {
        return Ok(());
    }
    let out = repo.dir.join(&p.target);
    run_artefact(repo, p, catalog, work, output_dir, &out)
}

/// Whether two paths name the same directory entry, however each is spelled:
/// `./x` and `x`, a relative and an absolute path, a path through a symlinked
/// directory. Replacing one by a link to the other starts by unlinking it, which
/// for a single entry removes the only name the file has.
///
/// Two hard links to one file are two entries and answer `false`: either can be
/// unlinked and made again from the other.
pub(crate) fn is_same_entry(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Leave a release artefact in `src/ontology` as well as in the output dir.
///
/// A release conventionally builds each artefact in `src/ontology` and copies it
/// to the repo root, so both copies exist for the rest of the run. Writing
/// straight to the output dir leaves the `src/ontology` one absent, and every
/// later recipe naming the artefact by its plain name resolves it relative to
/// `src/ontology` and finds nothing: MONDO's `test_nomerge` is
/// `owltools … mondo.owl …` and its `mondo_edges.tsv` is
/// `kgx transform … mondo.json`, and both fail on a file they just built.
///
/// A hard link, so the second copy costs an inode and not a gigabyte; a copy
/// where the filesystem refuses one. Best-effort: failing to mirror is not a
/// build failure, the artefact itself is written either way.
fn mirror_into_ontology_dir(repo: &Repo, target: &str, out: &Path) {
    let _ = leave_also_at(out, &repo.dir.join(target));
}

/// Leave in the output directory a release artefact the release did not write
/// there itself: one a target before it made in `src/ontology` (a test that reads
/// the release), one another target's steps made, or one a switch keeps as it
/// stands. The output directory then holds the release, whichever of its targets
/// came first. One that cannot be left there is an error, since the directory is
/// what the run was asked for. A run that builds nothing leaves nothing there.
fn leave_in_output_dir(repo: &Repo, target: &str, out: &Path) -> Result<()> {
    if !repo.builds() {
        return Ok(());
    }
    leave_also_at(&repo.dir.join(target), out).with_context(|| format!("leaving `{target}` at {}", out.display()))
}

/// Have `to` be the file `from` is, where there is one and it is not so already:
/// a hard link, or a copy where the filesystem refuses one.
fn leave_also_at(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.is_file() || recipe::same_file(from, to) {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if to.symlink_metadata().is_ok() {
        std::fs::remove_file(to)?;
    }
    if std::fs::hard_link(from, to).is_err() {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

/// make's up-to-date test: the target exists and its mtime, `made`, is at least that of
/// every prerequisite that exists. A rule with NO prerequisites is up to date as soon as
/// its file exists — make remakes such a target only when the file is absent, and
/// that absence is the `metadata` miss below, so a bare `wget` rule still runs on a
/// tree that lacks the file. Requiring a prerequisite instead re-ran every one of
/// them: MONDO commits `reports/source-versions.tsv`, a release artefact that is
/// nothing but `wget` of a live upstream file, and re-fetching it replaced the
/// committed revision with whatever upstream published today — the ODK's own run
/// says `'reports/source-versions.tsv' is up to date`.
///
/// A prerequisite that does not exist yet will be built, and is newer than
/// nothing.
fn is_up_to_date(
    repo: &Repo,
    made: Option<std::time::SystemTime>,
    needs: &[String],
    order_only: &[String],
) -> bool {
    let Some(t) = made else { return false };
    for need in needs {
        // An order-only prerequisite decides WHEN a rule may run, never whether it
        // must: it is built first if it is missing, and its age says nothing about
        // the target's. `tmp/stamp-component-<x>.owl: | $(TMPDIR)` is the shape,
        // and `tmp/` is touched by every file written into it — so comparing it
        // would leave the stamp forever older than its own directory.
        if order_only.iter().any(|o| o == need) {
            continue;
        }
        if newer_than(repo, need, t) {
            return false;
        }
    }
    true
}

/// Whether a document written in `fmt` (`None`: RDF/XML, the default) depends
/// on the ontologies it imports: RDF/XML and Turtle state an entity's type, and
/// functional syntax and OWL/XML its declaration, according to them, and OBO
/// Graphs JSON writes a graph of each.
fn writes_among_imports(fmt: Option<crate::io::Format>) -> bool {
    use crate::io::Format;
    matches!(
        fmt,
        None | Some(Format::RdfXml | Format::Turtle | Format::Functional | Format::OwlXml | Format::OboGraph)
    )
}

/// Whether the model imports ontologies whose content is read with it
/// ([`crate::cmd::imports_of`]).
fn model_has_imports(model: &crate::model::Model) -> bool {
    !crate::cmd::imports_of(model).is_empty()
}

/// Whether the model has an imports closure for a step to work on: it declares
/// imports, or its closure outlives them.
fn model_has_closure(model: &crate::model::Model) -> bool {
    model_has_imports(model) || model.outlives_imports()
}

/// A query reads the model's RDF rendering, which types an entity the ontology
/// only names unless an ontology it imports has it: the closure of a model that
/// imports is read before it is queried, as before it is written. `closure` is
/// the pipeline input's, when the build has already read it.
fn closure_for_rendering(
    repo: &Repo,
    model: &mut crate::model::Model,
    catalog: &BTreeMap<String, PathBuf>,
    closure: Option<&crate::model::Model>,
) -> Result<()> {
    if model.imports_closure.is_some() || !model_has_imports(model) {
        return Ok(());
    }
    if let Some(cl) = closure {
        model.imports_closure = cl.imports_closure.clone();
    } else if let Some(cl) = load_closure(repo, model, catalog)? {
        model.imports_closure = cl.imports_closure.clone();
    }
    model.imports_are_read();
    Ok(())
}

/// `entity IRI → rdfs:label` across a resolved import closure, for the banner
/// comment a functional document heads each entity's section with.
///
/// The FIRST label an entity carries wins, which is how a subject with several
/// is settled everywhere else here.
fn closure_labels(
    model: &crate::model::Model,
) -> std::collections::HashMap<String, crate::model::DocLabel> {
    use horned_owl::model::{AnnotationSubject, AnnotationValue, Component, Literal};
    const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
    let mut labels = std::collections::HashMap::new();
    for ac in model.ont.iter() {
        if let Component::AnnotationAssertion(aa) = &ac.component {
            if aa.ann.ap.0.as_ref() != RDFS_LABEL {
                continue;
            }
            if let (AnnotationSubject::IRI(subj), AnnotationValue::Literal(lit)) =
                (&aa.subject, &aa.ann.av)
            {
                let text = match lit {
                    Literal::Simple { literal }
                    | Literal::Language { literal, .. }
                    | Literal::Datatype { literal, .. } => literal.clone(),
                };
                labels.entry(subj.as_ref().to_string()).or_insert(crate::model::DocLabel::Literal(text));
            }
        }
    }
    labels
}

/// Load the model's import closure (resolved via the catalog) into one model,
/// to be used as a read-only reasoning context, whose `imports_closure` is what a
/// document that has these imports is written by. None when no imports are declared.
pub(crate) fn load_closure(
    repo: &Repo,
    model: &crate::model::Model,
    catalog: &BTreeMap<String, PathBuf>,
) -> Result<Option<crate::model::Model>> {
    let dir = &repo.dir;
    // The build reaches the closure here rather than through
    // `resolve_import_closure`, so it reports itself here too — otherwise
    // `OM_IMPORT_DEBUG` is silent on this path while the closure IS loaded, and
    // that silence reads as proof it is not.
    let debug = std::env::var("OM_IMPORT_DEBUG").is_ok();
    if !model_has_closure(model) {
        if debug {
            eprintln!("[import] load_closure: model declares no imports, no closure loaded");
        }
        return Ok(None);
    }
    if debug {
        eprintln!("[import] load_closure: building the closure for entity typing");
    }
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut closure = empty_model();
    let mut held = Held::default();
    let mut entities = crate::model::ImportsClosure::default();
    for (iri, f) in import_closure_of_model(model, dir, catalog, &mut seen)? {
        let mut imported = crate::io::load_import(&f)?;
        // Where each document was read from, for a writer that renders each
        // ontology of the closure on its own.
        let source = crate::model::ImportSource { iri, path: Some(f), direct: false };
        model.imports_changed.give(&source, &mut imported);
        let labels = crate::cmd::banner_doc_of_import(&imported, &source.iri);
        closure.import_sources.push(source.clone());
        closure.banner_docs.push(labels.clone());
        merge_loaded_into(&mut closure, &mut held, &imported);
        // The entities are each document's own: those its annotations of itself
        // name are of its signature, and the merged model has no such annotation.
        entities.add(source, &imported);
        entities.labels.push(labels);
    }
    closure.imports_closure = Some(entities);
    Ok(Some(closure))
}

/// Lend `model` the content of everything it imports, resolved via the catalog,
/// for a command that works on the closure as a whole.
fn lend_closure(repo: &Repo, model: &mut crate::model::Model, catalog: &BTreeMap<String, PathBuf>) -> Result<()> {
    if model.closure_lent || !model_has_closure(model) {
        return Ok(());
    }
    let mut held = Held::of(model.ont.iter());
    for (iri, file) in import_closure_of_model(model, &repo.dir, catalog, &mut std::collections::HashSet::new())? {
        let mut imported = crate::io::load_import(&file)?;
        let source = crate::model::ImportSource { iri, path: Some(file), direct: false };
        model.imports_changed.give(&source, &mut imported);
        cmd::lend_import(model, &mut held, source, &imported);
    }
    cmd::finish_lending(model);
    Ok(())
}

/// Run `op` over `root` and what it imports, `closure`, as over
/// one ontology, and hand on the root alone: its own axioms, as `op` left them,
/// and those `op` gave it.
fn over_closure(
    root: crate::model::Model,
    closure: &crate::model::Model,
    op: impl FnOnce(crate::model::Model) -> Result<crate::model::Model>,
) -> Result<crate::model::Model> {
    let mut model = root;
    let outlives_imports = model.outlives_imports();
    if !model.closure_lent {
        let whole = crate::model::ImportSource { iri: String::new(), path: None, direct: false };
        let mut held = Held::of(model.ont.iter());
        cmd::lend_import(&mut model, &mut held, whole, closure);
        model.import_sources = closure.import_sources.clone();
        model.imports_closure = closure.imports_closure.clone();
        if let Some(closure) = &mut model.imports_closure {
            closure.outlives_imports = outlives_imports;
        }
        model.closure_lent = true;
    }
    let mut out = op(model)?;
    cmd::set_imports_apart(&mut out);
    // The next step that needs the closure is given it anew.
    out.imports_apart = None;
    Ok(out)
}

/// The path a `cp` or `mv` names, when that is the rule's own target: the file
/// it puts there is then the target, for the steps after it to work on. `None`
/// for every other operation, and for a copy to any other file, which is work
/// the rule asks for and nothing else does: EFO's
/// `release: … ; cp $^ $(RELEASEDIR)` publishes the four artefacts to the
/// repository root, and a rule that keeps a copy of a file as it goes
/// (`cp x.owl tmp/side.owl`) leaves it for the steps after it and for the next
/// build.
fn copied_onto<'a>(repo: &Repo, op: &'a recipe::FileOp, target: &str) -> Option<&'a str> {
    match op {
        recipe::FileOp::Copy { dst, .. } | recipe::FileOp::Move { dst, .. } => {
            names_one_file(repo, dst, target).then_some(dst.as_str())
        }
        _ => None,
    }
}

/// The format the recipe states for the file it is building, which WINS over the
/// target's extension exactly as it does for the `convert` command itself. A rule
/// may write functional syntax to a `.owl` name — `convert --input $< --format ofn
/// --output $@` — and writing RDF/XML there would make the next step fail to
/// re-read it.
///
/// Only a `convert` producing THIS file counts. A recipe can build two outputs at
/// once — one rule writing the artefact with `annotate … -o $@` and a second file
/// with `convert -f ofn -o tmp/<id>.owl.ofn` — and taking the last explicit format
/// would write the artefact in functional syntax.
///
/// "The file being built" includes the STAGING file a closing `mv`/`cp` renames
/// onto the target: a rule ending `convert -f ofn --output $@.tmp.owl && mv
/// $@.tmp.owl $@` states functional syntax for its target even though the convert
/// never names it. A side file of the target's name in another folder is not it.
fn recipe_format(repo: &Repo, a: &crate::plan::ArtefactPlan) -> Option<crate::io::Format> {
    steps_format(repo, &a.target, &a.steps)
}

/// [`recipe_format`] for any recorded pipeline: the format `steps` write `target`
/// in.
fn steps_format(repo: &Repo, target: &str, steps: &[Step]) -> Option<crate::io::Format> {
    let mut built: Vec<&str> = vec![target];
    for s in steps {
        let Step::File(recipe::FileOp::Copy { src, dst, .. } | recipe::FileOp::Move { src, dst }) =
            s
        else {
            continue;
        };
        if names_one_file(repo, dst, target) {
            built.extend(src.iter().map(String::as_str));
        }
    }
    let is_built = |path: &str| built.iter().any(|b| names_one_file(repo, path, b));
    steps
        .iter()
        .rev()
        .find_map(|s| match s {
            Step::Op(Op::Convert { format: Some(f), output, .. })
                if output.as_deref().is_none_or(is_built) =>
            {
                crate::io::Format::from_option(f).ok()
            }
            _ => None,
        })
        // No conversion names the format, so the file a `mv` brought to the
        // target is in the format its own name says: `reason -o $@.owl && mv
        // $@.owl $@` leaves RDF/XML under a `.obo` name.
        .or_else(|| {
            built.iter().skip(1).last().and_then(|name| crate::io::Format::from_path(Path::new(name)).ok())
        })
}

/// Delete the staging file a closing `mv $@.tmp $@` would have consumed.
///
/// The model write puts the content at the destination, but a `mv` also leaves
/// NOTHING at the source, and the staging file is still there from the step's own
/// `-o`. Removing it is what the recipe asks for.
fn clear_staging(repo: &Repo, a: &crate::plan::ArtefactPlan) {
    clear_staging_of(repo, &a.target, &a.steps)
}

/// [`clear_staging`] for any recorded pipeline that builds `target`.
fn clear_staging_of(repo: &Repo, target: &str, steps: &[Step]) {
    for step in steps {
        let Step::File(recipe::FileOp::Move { src, dst }) = step else { continue };
        if Path::new(target).file_name() != Path::new(dst).file_name() {
            continue;
        }
        for s in src {
            let _ = std::fs::remove_file(repo.dir.join(s));
        }
    }
}

/// The format `op`, a step of `steps`, writes its ontology in, where it is a `convert`: the
/// one it states, or else the one the name of its output gives. One that names neither is
/// the write of `target`, in the format that is written in.
fn convert_format(repo: &Repo, op: &Op, target: Option<&str>, steps: &[Step]) -> Option<crate::io::Format> {
    use crate::io::Format;
    let Op::Convert { format, output, .. } = op else { return None };
    match (format, output) {
        (Some(name), _) => Format::from_option(name).ok(),
        (None, Some(path)) => Format::of_output(Path::new(path)).ok(),
        (None, None) => {
            target.and_then(|target| steps_format(repo, target, steps).or_else(|| Format::of_output(Path::new(target)).ok()))
        }
    }
}

/// Write a step's own `-o/--output` when it names a file OTHER than the artefact.
///
/// A rule can produce more than one file. MONDO's `mondo.obo` recipe is
/// `annotate … convert -f obo -o $@.tmp.obo && grep -v ^owl-axioms $@.tmp.obo > $@`
/// — the `convert` writes a temp file and the shell filters it into the target —
/// and its `$(ONT).owl tmp/mondo.owl.ofn` rule writes two targets outright. So a
/// step's recorded `output` names a file to WRITE, not merely a hint about the
/// artefact's FORMAT: nothing else creates it, and without this write the `grep`
/// exits 2 on a file that was never written, failing the release build at
/// `mondo.obo` and again at `subsets/mondo-rare.obo`. Where the file is another
/// target of the plan, it is up to date when that target's turn comes, and the
/// recipe that made both has run once ([`artefact_graph`]).
///
/// Where the artefact's own write happens at the end of the pipeline
/// (`closing_write_follows`), a step naming the target itself is left to it —
/// writing here as well would serialize the model twice, and the pipeline's final
/// write is the one that carries the artefact's format and its `write_owlrdf`
/// handling. Where none follows, the step is the target's write: a command the
/// recipe lets fail writes its target itself (see [`Step::MayFail`]).
fn write_step_output(
    repo: &Repo,
    op: &Op,
    model: &mut crate::model::Model,
    target: Option<&str>,
    closing_write_follows: bool,
) -> Result<()> {
    let Op::Convert { format, output: Some(path), .. } = op else {
        return Ok(());
    };
    if closing_write_follows && target.is_some_and(|t| names_one_file(repo, path, t)) {
        return Ok(());
    }
    let format = format.as_deref().and_then(|f| crate::io::Format::from_option(f).ok());
    write_part_way(repo, model, path, format)
}

/// Write the model to `path`, part way through a pipeline that goes on with
/// it, as the document a closing write would make of it there.
///
/// `format` names the format; without one the path's extension does, as it
/// does for the `convert` command: OBA writes functional syntax to a `.owl`
/// path.
fn write_part_way(
    repo: &Repo,
    model: &mut crate::model::Model,
    path: &str,
    format: Option<crate::io::Format>,
) -> Result<()> {
    let out = repo.dir.join(path);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let fmt = format.or_else(|| crate::io::Format::of_output(&out).ok());
    // What the closure declares decides what this document must stub, exactly as
    // it does for a target's own closing write. A mirror recipe is the case:
    // `convert -I …/taxslim-disjoint-over-in-taxon.owl -o tmp/mirror-<id>.owl`
    // states nothing but disjointness over taxa that `taxslim.owl` declares, and
    // every one of them belongs to the import rather than to this document.
    if writes_among_imports(fmt) && model_has_imports(model) {
        let catalog = load_catalog_planned(repo);
        if let Some(cl) = load_closure(repo, model, &catalog)? {
            model.imports_closure = cl.imports_closure.clone();
        }
    }
    // An OBO write comments every clause target that has a label, and a target
    // the root only references is labelled by the ontology that declares it —
    // the closure's labels fill the map exactly as they do for a target's own
    // closing write.
    if matches!(fmt, Some(crate::io::Format::Obo)) && model_has_imports(model) {
        let catalog = load_catalog_planned(repo);
        if let Some(cl) = load_closure(repo, model, &catalog)? {
            model.imports_closure = cl.imports_closure.clone();
        }
    }
    fmt.map_or_else(|| crate::io::Format::of_output(&out), Ok)
        .and_then(|format| crate::io::save_as(model, &out, format))
        .with_context(|| format!("writing {}", out.display()))
}

/// Read the file a pipeline opens on.
fn open_file(path: &Path) -> Result<crate::model::Model> {
    let mut model = crate::io::load(path)?;
    let read_from = crate::model::ReadFrom::File(path.to_path_buf());
    model.opened_from(read_from.clone());
    model.read_from = Some(read_from);
    Ok(model)
}

/// Read the IRI a pipeline opens on, where the plan's catalog finds it.
fn open_iri(iri: &str, catalog: &BTreeMap<String, PathBuf>) -> Result<crate::model::Model> {
    let mut model = crate::cmd::load_iri_via_catalog(iri, None, catalog)?;
    let read_from = crate::model::ReadFrom::Iri(iri.to_string());
    model.opened_from(read_from.clone());
    model.read_from = Some(read_from);
    Ok(model)
}

fn is_url(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

/// Open the ontology a new command line names as its input: the IRI `named`, or
/// the file `found` for it. `steps` are the ones after the line's start.
fn open_invocation(
    repo: &Repo,
    named: &str,
    found: Option<&Path>,
    steps: &[Step],
    catalog: &BTreeMap<String, PathBuf>,
) -> Result<crate::model::Model> {
    let open = || match found {
        _ if is_url(named) => open_iri(named, catalog),
        Some(file) => open_file(file),
        None => bail!("invocation input `{named}` does not exist and cannot be built"),
    };
    match opens_with_a_template(steps) {
        true => Ok(names_for_a_template(repo, catalog, open)),
        false => open(),
    }
}

/// Whether the first ontology command of `steps`, before another invocation
/// starts, is a `template` that merges into nothing. The ontology it opens names
/// what the table's cells can use, and nothing of it is handed on.
fn opens_with_a_template(steps: &[Step]) -> bool {
    for step in steps {
        match step {
            Step::Op(Op::Template { merge, .. }) | Step::Partial { op: Op::Template { merge, .. }, .. } => return !merge,
            Step::Boundary { .. } => return false,
            Step::MayFail(crate::plan::step::Tolerated { steps: list, .. }) | Step::OrElse { steps: list, .. } if works_on_model(step) => return opens_with_a_template(list),
            Step::Op(Op::Prefixes { .. }) => {}
            step if works_on_model(step) => return false,
            _ => {}
        }
    }
    false
}

/// The ontology a `template` that merges into nothing opens ([`opens_with_a_template`]),
/// read with everything it imports. One that cannot be read, or that imports an
/// ontology that cannot, is no ontology at all: the template is built without it.
fn names_for_a_template(
    repo: &Repo,
    catalog: &BTreeMap<String, PathBuf>,
    read: impl FnOnce() -> Result<crate::model::Model>,
) -> crate::model::Model {
    let read = || -> Result<_> {
        let mut model = read()?;
        lend_closure(repo, &mut model, catalog)?;
        Ok(model)
    };
    read().unwrap_or_else(|e| {
        status!("template: its input is not read ({e:#}); the template is built without it");
        crate::model::Model::unopened()
    })
}

/// Run `op` on `model`. The prefixes a command reads its CURIEs with, and the
/// ones what it writes declares, are the command line's, not the document's: an
/// op that builds a document afresh hands them on as they were, and only a
/// `prefixes` step changes them.
///
/// An op that works on an ontology fails where there is none
/// ([`Model::unopened`](crate::model::Model::unopened)): what it would make of
/// nothing is an empty ontology that looks built.
///
/// `written` is the format the op writes the ontology in, for one that does
/// ([`convert_format`]).
#[allow(clippy::too_many_arguments)]
fn apply_op(
    repo: &Repo,
    op: &Op,
    model: crate::model::Model,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
    closure: Option<&crate::model::Model>,
    pipeline_input: Option<&Path>,
    written: Option<crate::io::Format>,
) -> Result<crate::model::Model> {
    if matches!(op, Op::Prefixes { .. }) {
        return run_op(repo, op, model, catalog, work, closure, pipeline_input, written);
    }
    let mut model = model;
    // A command's own `-o` is a step of its own, after the command's.
    if !matches!(op, Op::Write { .. }) {
        model.begin_command();
    }
    let context = model.context.clone();
    let added = model.added_prefixes.clone();
    if model.unopened && !opens_an_ontology(op) {
        bail!(
            "MISSING INPUT ERROR `{}` has no ontology to work on: neither the target's input \
             nor a step before this one gives it one",
            Step::Op(op.clone()).label()
        );
    }
    let mut out = run_op(repo, op, model, catalog, work, closure, pipeline_input, written)?;
    out.unopened = false;
    out.read_from = None;
    out.context = context;
    out.added_prefixes = added;
    Ok(out)
}

/// Whether an op makes or reads the ontology it hands on, and so needs none to
/// be handed to it.
fn opens_an_ontology(op: &Op) -> bool {
    match op {
        Op::Template { merge, .. } => !merge,
        Op::Merge { inputs, inputs_matching, .. } => !inputs.is_empty() || !inputs_matching.is_empty(),
        Op::Unmerge { matching, .. } => matching.is_some(),
        Op::Babelon { .. } => true,
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_op(
    repo: &Repo,
    op: &Op,
    model: crate::model::Model,
    catalog: &BTreeMap<String, PathBuf>,
    work: &Path,
    closure: Option<&crate::model::Model>,
    // The file the threaded model was loaded from, if any.
    pipeline_input: Option<&Path>,
    // The format the op writes the ontology in, for one that does.
    written: Option<crate::io::Format>,
) -> Result<crate::model::Model> {
    let mut model = model;
    if std::env::var_os("OM_PIPE_DEBUG").is_some() {
        eprintln!("[pipe] {:?} in: shared_anon={} owners", std::mem::discriminant(op), model.shared_anon.len());
    }
    Ok(match op {
        Op::Merge {
            inputs,
            inputs_matching,
            collapse_import_closure,
            include_annotations,
            annotate_defined_by,
            annotate_derived_from,
            catalog: own_catalog,
        } => {
            // What the merge opens itself is read by the catalog it names, from where
            // the model's own imports have been read by the pipeline's.
            let by_its_own =
                |(path, _): &(Option<PathBuf>, &String)| own_catalog.as_deref().map(|named| OpenedBy::for_file(repo, named, path.as_deref()));
            let opts = crate::cmd::merge::MergeOptions::of(
                *include_annotations,
                *collapse_import_closure != Some(false),
                *annotate_defined_by,
                *annotate_derived_from,
            );
            // Each input in turn, as a file to read or an IRI to fetch.
            let mut sources: Vec<(Option<PathBuf>, &String)> = Vec::new();
            for inp in inputs {
                // `-I/--input-iri`: the input is fetched, not opened. It reaches
                // here in the same list because it is an input like any other, and
                // the plan has to NAME it either way.
                if inp.starts_with("http://") || inp.starts_with("https://") {
                    sources.push((None, inp));
                    continue;
                }
                // A missing input that has a rule of its own (e.g. MONDO's
                // `skos.ttl`, built by a perl script) is built now, before it is
                // read. One that cannot be resolved is a HARD error. Skipping
                // it would drop a whole branch of the ontology and still exit 0 —
                // the artefact would look built and be silently incomplete.
                let Some(p) = step_input(repo, inp, "merge input")? else {
                    bail!(
                        "merge input `{inp}` does not exist and cannot be built \
                         (it is not a prerequisite of this target and has no rule)"
                    );
                };
                sources.push((Some(p), inp));
            }
            // The files a pattern names are the ones there are now.
            for pattern in inputs_matching {
                let files = crate::cmd::merge::expand_glob(pattern, &repo.dir)?;
                sources.extend(files.into_iter().map(|file| (Some(file), pattern)));
            }
            let read = |(path, inp): &(Option<PathBuf>, &String), catalog: &BTreeMap<String, PathBuf>| match path {
                Some(p) => open_file(p),
                None => open_iri(inp, catalog),
            };
            // One input may BE this model: the pipeline read it to open the
            // command, and no command has worked on it since. `merge -i $<` is one
            // read of one file. Every other mention is a read of its own, so an
            // ontology named twice brings its anonymous individuals twice, each
            // time numbered afresh. Files are compared canonically: the pipeline
            // resolves `$<` through `resolve_input` (which may hand back a file of
            // the output directory) and this op through `step_input`, so the
            // two spellings of one file need not match.
            let mut opened_first: Option<OpenedBy> = None;
            let opened = match model.read_from.take() {
                // With no ontology to merge into, the first input is the one the
                // others are merged into.
                _ if model.unopened => {
                    let Some(first) = sources.first() else {
                        bail!("MISSING INPUT ERROR at least one --input is required")
                    };
                    opened_first = by_its_own(first);
                    model = read(first, opened_first.as_ref().map_or(catalog, |by| &by.catalog))?;
                    Some(0)
                }
                Some(crate::model::ReadFrom::File(from)) => from.canonicalize().ok().and_then(|from| {
                    sources.iter().position(|(p, _)| p.as_ref().is_some_and(|p| p.canonicalize().is_ok_and(|p| p == from)))
                }),
                Some(crate::model::ReadFrom::Iri(from)) => {
                    sources.iter().position(|(p, inp)| p.is_none() && **inp == from)
                }
                None => None,
            };
            if let Some(opened) = opened {
                let first = sources.remove(opened);
                // The file the pipeline opened finds its imports as the others do.
                if own_catalog.as_deref() == Some(crate::plan::CATALOG_BESIDE_EACH) && opened_first.is_none() {
                    opened_first = by_its_own(&first);
                }
            }
            let catalog = opened_first.as_ref().map_or(catalog, |by| &by.catalog);
            // The files `doc` imports, at every depth, each with the IRI that names it.
            let closure_of = |doc: &crate::model::Model, catalog: &BTreeMap<String, PathBuf>| {
                import_closure_of_model(doc, &repo.dir, catalog, &mut std::collections::HashSet::new())
            };
            let plain = opts.collapse_import_closure
                && !opts.include_annotations
                && !opts.annotate_defined_by
                && !opts.annotate_derived_from;
            let mut merged = if plain {
                // Each input's own axioms, and those of every ontology it imports,
                // go into the model; then the import declarations go.
                //
                // Inputs may import one ontology between them. Reading it again
                // adds nothing but its anonymous individuals, so one without any is
                // read once.
                let named = |m: &crate::model::Model| (m.syntax, model_ontology_id(m).0.is_none());
                let mut settled: BTreeMap<PathBuf, (Option<crate::io::Format>, bool)> = BTreeMap::new();
                // The ontology each file is read for counts it among its imports,
                // read once or not.
                let mut read_closure = |mut opened_with: Option<&mut crate::model::Model>,
                                        opened: &mut crate::model::Opened,
                                        files: Vec<(String, PathBuf)>,
                                        changed: &crate::model::ImportsChanged|
                 -> Result<Vec<crate::model::Model>> {
                    let mut closure = Vec::new();
                    let mut read = Vec::new();
                    for (iri, f) in files {
                        if let Some(before) = settled.get(&f) {
                            read.push(*before);
                            continue;
                        }
                        let mut import = crate::io::load_import(&f)?;
                        read.push(named(&import));
                        let source = crate::model::ImportSource { iri, path: Some(f.clone()), direct: false };
                        changed.give(&source, &mut import);
                        // An import of the model is opened with it, and is one more the
                        // banners draw from. Another input is opened on its own.
                        if let Some(model) = opened_with.as_deref_mut().filter(|model| !model.banner_docs.is_empty()) {
                            model.banner_docs.push(crate::cmd::banner_doc_of_import(&import, &source.iri));
                        }
                        if import.ont.iter().all(|ac| crate::io::genid::referenced_anonymous(ac).is_empty()) {
                            settled.insert(f, named(&import));
                        }
                        closure.push(import);
                    }
                    opened.read_imports(read.into_iter());
                    Ok(closure)
                };
                let mut held = Held::of(model.ont.iter());
                let files = closure_of(&model, catalog)?;
                // What the steps before did to the model's imports is of those
                // alone: another input is read with its imports as they are written.
                let changed = std::mem::take(&mut model.imports_changed);
                let mut opened = std::mem::take(&mut model.opened);
                let imports = read_closure(Some(&mut model), &mut opened, files, &changed)?;
                crate::cmd::merge::merge_imports(&mut model, &mut held, imports);
                for source in &sources {
                    let own = by_its_own(source);
                    let catalog = own.as_ref().map_or(catalog, |by| &by.catalog);
                    let mut other = read(source, catalog)?;
                    let files = closure_of(&other, catalog)?;
                    let imports = read_closure(None, &mut other.opened, files, &Default::default())?;
                    opened.others_are_named(other.opened.named);
                    let mut closure = vec![other];
                    closure.extend(imports);
                    crate::cmd::merge::merge_closure(&mut model, &mut held, closure);
                }
                model.opened = opened;
                drop_imports(model)
            } else {
                // Every input is read with its own imports closure, and the
                // model's own closure is read too, as the merge attributes and
                // collapses them input by input.
                let read_closure = |doc: &crate::model::Model,
                                    catalog: &BTreeMap<String, PathBuf>|
                 -> Result<Vec<(crate::model::ImportSource, crate::model::Model)>> {
                    closure_of(doc, catalog)?
                        .into_iter()
                        .map(|(iri, f)| {
                            let mut m = crate::io::load_import(&f)?;
                            let source = crate::model::ImportSource { iri, path: Some(f), direct: false };
                            doc.imports_changed.give(&source, &mut m);
                            Ok((source, m))
                        })
                        .collect()
                };
                let imports = match model.outlives_imports() {
                    true => Vec::new(),
                    false => read_closure(&model, catalog)?,
                };
                let named = |imports: &[(crate::model::ImportSource, crate::model::Model)]| -> Vec<_> {
                    imports.iter().map(|(_, m)| (m.syntax, model_ontology_id(m).0.is_none())).collect()
                };
                model.opened.read_imports(named(&imports).into_iter());
                // Nothing is attributed to the ontologies of a closure that outlives the
                // model's imports: they are merged in as the axioms they lend.
                if model.outlives_imports() && opts.collapse_import_closure {
                    lend_closure(repo, &mut model, catalog)?;
                }
                let mut rest = Vec::new();
                for source in &sources {
                    let own = by_its_own(source);
                    let catalog = own.as_ref().map_or(catalog, |by| &by.catalog);
                    let mut doc = read(source, catalog)?;
                    let imports = read_closure(&doc, catalog)?;
                    doc.opened.read_imports(named(&imports).into_iter());
                    model.opened.others_are_named(doc.opened.named);
                    rest.push(crate::cmd::merge::Input::new(doc, imports, true));
                }
                let target = crate::cmd::merge::Input::new(model, imports, opened.is_some());
                crate::cmd::merge::merge_inputs(target, rest, &opts)?.0
            };
            if opts.collapse_import_closure {
                // The model is one document now, with the axioms of its imports: what a
                // step before knew them by says nothing of it.
                merged.detach_import_closure();
            }
            merged.mark_root_changed();
            merged
        }
        Op::Unmerge { catalog: Some(own), second_input: Some(input), matching: None } => {
            let file = step_input(repo, input, "unmerge input")?;
            let by = OpenedBy::for_file(repo, own, file.as_deref());
            let op = Op::Unmerge { second_input: Some(input.clone()), matching: None, catalog: None };
            run_op(repo, &op, model, &by.catalog, work, closure, pipeline_input, written)?
        }
        Op::Unmerge { matching: Some(pattern), catalog: own, .. } => {
            // The files a pattern names are the ones there are now.
            let mut files = crate::cmd::merge::expand_glob(pattern, &repo.dir)?.into_iter();
            if model.unopened {
                let Some(first) = files.next() else { bail!("MISSING INPUT ERROR at least one --input is required") };
                model = open_file(&first)?;
            }
            files.try_fold(model, |model, file| {
                let by = own.as_deref().map(|named| OpenedBy::for_file(repo, named, Some(&file)));
                let catalog = by.as_ref().map_or(catalog, |by| &by.catalog);
                unmerge_model(repo, catalog, model, open_file(&file)?)
            })?
        }
        Op::Unmerge { second_input, matching: None, .. } => {
            match second_input.as_deref() {
                None => model,
                // `-I/--input-iri`: the ontology to subtract is fetched, not
                // opened — CL removes the taxon disjointness axioms this way.
                Some(si) if si.starts_with("http://") || si.starts_with("https://") => {
                    unmerge_model(repo, catalog, model, open_iri(si, catalog)?)?
                }
                Some(si) => {
                    // An input that cannot be resolved is a HARD error, as for
                    // `merge`: subtracting nothing leaves every axiom the step
                    // exists to remove, and exits 0.
                    let Some(p) = step_input(repo, si, "unmerge input")? else {
                        bail!("unmerge input `{si}` does not exist");
                    };
                    unmerge_model(repo, catalog, model, open_file(&p)?)?
                }
            }
        }
        Op::Reason {
            reasoner,
            equivalent_classes_allowed,
            exclude_tautologies,
            annotate_inferred_axioms,
            allow_incoherent,
            exclude_external_entities,
            exclude_owl_thing,
            remove_redundant_subclass_axioms,
            create_new_ontology,
            create_new_ontology_with_annotations,
            exclude_duplicate_axioms,
            include_indirect,
            dump_unsatisfiable,
            axiom_generators,
            properties,
        } => {
            let reasoner = reasoner.as_deref().unwrap_or("elk");
            // Honour the recipe's reason flags rather than hardcoding them. A
            // standard release target reasons with `--exclude-tautologies
            // structural --equivalent-classes-allowed asserted-only`, but custom
            // builds differ (EFO sets `asserted-only` and NO `--exclude-tautologies`,
            // so its release keeps `X ⊑ owl:Thing` axioms that a forced `structural`
            // would strip). An absent flag falls back to the command's own default
            // (true for remove-redundant, false for the rest, none for
            // exclude-tautologies, all for equivalent-classes-allowed).
            let ropts = cmd::reason::ReasonOptions {
                annotate_inferred_axioms: annotate_inferred_axioms.unwrap_or(false),
                // Default false: a release built over an incoherent ontology is
                // silently wrong, not obviously wrong. Everything under
                // an unsatisfiable class is redundant, so the pipeline's `reduce`
                // deletes its hierarchy and the run still reports success.
                allow_incoherent: allow_incoherent.unwrap_or(false),
                equivalent_classes_allowed: equivalent_classes_allowed
                    .clone()
                    .unwrap_or_else(|| "all".to_string()),
                exclude_tautologies: exclude_tautologies.clone(),
                remove_redundant_subclass_axioms: remove_redundant_subclass_axioms.unwrap_or(true),
                create_new_ontology: create_new_ontology.unwrap_or(false),
                create_new_ontology_with_annotations: create_new_ontology_with_annotations
                    .unwrap_or(false),
                exclude_duplicate_axioms: exclude_duplicate_axioms.unwrap_or(false),
                include_indirect: include_indirect.unwrap_or(false),
                dump_unsatisfiable: dump_unsatisfiable.as_ref().map(|file| repo.dir.join(file)),
                exclude_external_entities: exclude_external_entities.unwrap_or(false),
                exclude_owl_thing: exclude_owl_thing.unwrap_or(false),
                axiom_generators: axiom_generators.clone(),
                properties: properties.clone(),
                ..Default::default()
            };
            let reason = |model| cmd::reason::reason_with(model, reasoner, &ropts);
            match closure {
                None => reason(model)?,
                Some(c) => over_closure(model, c, reason)?,
            }
        }
        Op::Relax { include_subclass_of } => cmd::relax::relax_with(
            model,
            &cmd::relax::RelaxOptions {
                include_subclass_of: *include_subclass_of,
                ..Default::default()
            },
        ),
        Op::Reduce { reasoner, include_subproperties, preserve_annotated_axioms, named_classes_only } => {
            let opts = cmd::reduce::ReduceOptions {
                reasoner: cmd::reason::ReasonerKind::parse_without_emr(reasoner.as_deref().unwrap_or("elk"))?,
                preserve_annotated: *preserve_annotated_axioms,
                named_classes_only: *named_classes_only,
                // `reduce` defaults --include-subproperties to false; honour an
                // explicit recipe value (e.g. UBERON's `--include-subproperties true`).
                include_subproperties: include_subproperties.unwrap_or(false),
            };
            let reduce = |model: crate::model::Model| cmd::reduce::reduce_with_options(&model, &opts);
            match closure {
                None => reduce(model)?,
                Some(c) => over_closure(model, c, reduce)?,
            }
        }
        Op::Materialize { reasoner, create_new_ontology, properties, term_files } => {
            let kind = cmd::reason::ReasonerKind::parse_without_emr(reasoner.as_deref().unwrap_or("elk"))?;
            let files: Vec<PathBuf> = term_files.iter().map(|file| repo.dir.join(file)).collect();
            let props = cmd::materialize::properties(&model, properties, &files)?;
            let materialize =
                |model| cmd::materialize::materialize_with(model, &props, kind, create_new_ontology.unwrap_or(false));
            match closure {
                None => materialize(model)?,
                Some(c) => over_closure(model, c, materialize)?,
            }
        }
        Op::Remove(spec) => cmd::remove::remove_with(
            model,
            &spec.terms,
            &resolve_term_files(repo, &spec.term_files, work)?,
            &spec.selects,
            &spec.axioms,
            &spec.base_iri,
            &selection_options(repo, spec, work)?,
        )?,
        Op::Filter(spec) => cmd::filter::filter_with(
            model,
            &spec.terms,
            &resolve_term_files(repo, &spec.term_files, work)?,
            &spec.selects,
            &spec.axioms,
            &spec.base_iri,
            &selection_options(repo, spec, work)?,
        )?,
        Op::Annotate(spec) => {
            let pairs = |v: &[(String, String)]| -> Vec<String> {
                v.iter().flat_map(|(p, x)| [p.clone(), x.clone()]).collect()
            };
            let triples = |v: &[(String, String, String)]| -> Vec<String> {
                v.iter().flat_map(|(p, x, y)| [p.clone(), x.clone(), y.clone()]).collect()
            };
            cmd::annotate::annotate_with(
                model,
                &cmd::annotate::AnnotateOptions {
                    ontology_iri: spec.ontology_iri.clone(),
                    version_iri: spec.version_iri.clone(),
                    annotation: pairs(&spec.annotations),
                    link_annotation: pairs(&spec.link_annotations),
                    language_annotation: triples(&spec.language_annotations),
                    typed_annotation: triples(&spec.typed_annotations),
                    axiom_annotation: spec.axiom_annotations.clone(),
                    annotation_file: spec.annotation_files.iter().map(|f| repo.dir.join(f)).collect(),
                    annotate_defined_by: spec.annotate_defined_by,
                    annotate_derived_from: spec.annotate_derived_from,
                    remove_annotations: spec.remove_annotations,
                    interpolate: spec.interpolate,
                },
            )?
        }
        Op::Repair {
            invalid_references,
            merge_axiom_annotations,
            annotation_properties,
            annotation_properties_file,
            output_iri,
        } => {
            let mut properties = annotation_properties.clone();
            for file in resolve_term_files(repo, annotation_properties_file.as_slice(), work)? {
                properties.extend(cmd::repair::read_annotation_properties(&file)?);
            }
            let options = cmd::repair::RepairOptions {
                invalid_references: *invalid_references,
                merge_axiom_annotations: *merge_axiom_annotations,
                annotation_properties: properties,
                output_iri: output_iri.clone(),
            };
            let repair = |m| Ok(cmd::repair::repair_with(m, &options));
            match closure {
                Some(c) => over_closure(model, c, repair)?,
                None => repair(model)?,
            }
        }
        Op::Template { templates, external_template, merge, collapse_import_closure, ancestors, force, errors } => {
            // The names a cell can use, and the ancestors of the generated terms,
            // are those of the input's imports closure too.
            let mut model = model;
            lend_closure(repo, &mut model, catalog)?;
            let rp = |s: &str| repo.dir.join(s);
            let targs = cmd::template::Args {
                template: templates.iter().map(|t| rp(t)).collect(),
                names_from: repo.dir.clone(),
                input: None,
                output: vec![],
                format: None,
                force: Some(*force),
                errors: errors.as_ref().map(|file| rp(file)),
                external_template: external_template.iter().map(|t| rp(t)).collect(),
                ontology_iri: None,
                version_iri: None,
                merge_before: *merge,
                merge_after: false,
                ancestors: *ancestors,
                include_annotations: None,
                collapse_import_closure: Some(*collapse_import_closure),
                common: Default::default(),
            };
            cmd::template::step(Some(model), &targs)?.unwrap_or_else(crate::model::Model::new)
        }
        Op::Rename { mappings, mapping, prefix_mappings, allow_missing, allow_duplicates } => {
            let rp = |s: &String| repo.dir.join(s);
            let rargs = cmd::rename::Args {
                input: None,
                output: None,
                format: None,
                mapping: mapping.iter().flat_map(|(old, new)| [old.clone(), new.clone()]).collect(),
                mappings: mappings.as_ref().map(rp),
                allow_missing_entities: Some(*allow_missing),
                allow_duplicates: Some(*allow_duplicates),
                prefix_mappings: prefix_mappings.as_ref().map(rp),
                common: Default::default(),
            };
            cmd::rename::step(Some(model), &rargs)?.unwrap_or_else(crate::model::Model::new)
        }
        Op::Extract {
            method, terms, term_files, copy_ontology_annotations, individuals,
            branch_from_terms, branch_from_term_files, lower_terms, lower_term_files,
            upper_terms, upper_term_files, intermediates, force, exclude_imports, annotate_with_source,
            sources, output_iri,
        } => {
            // A MIREOT climbs the input's imports closure, and every other method
            // takes the module from the closure as a whole.
            let mut model = model;
            if method.eq_ignore_ascii_case("MIREOT") {
                closure_for_rendering(repo, &mut model, catalog, closure)?;
            } else {
                lend_closure(repo, &mut model, catalog)?;
            }
            let rp = |s: &String| repo.dir.join(s);
            let eargs = cmd::extract::Args {
                input: None,
                output: None,
                format: None,
                method: method.clone(),
                term: terms.clone(),
                term_file: term_files.iter().map(rp).collect(),
                upper_term: upper_terms.clone(),
                upper_terms: upper_term_files.iter().map(rp).collect(),
                lower_term: lower_terms.clone(),
                lower_terms: lower_term_files.iter().map(rp).collect(),
                branch_from_term: branch_from_terms.clone(),
                branch_from_terms: branch_from_term_files.iter().map(rp).collect(),
                copy_ontology_annotations: Some(*copy_ontology_annotations),
                annotate_with_source: Some(*annotate_with_source),
                individuals: individuals.clone().unwrap_or_else(|| "include".into()),
                imports: if *exclude_imports { "exclude".into() } else { "include".into() },
                intermediates: intermediates.clone().unwrap_or_else(|| "all".into()),
                sources: sources.as_ref().map(rp),
                force: Some(*force),
                output_iri: output_iri.clone(),
                common: Default::default(),
            };
            cmd::extract::step(Some(model), &eargs)?.unwrap_or_else(crate::model::Model::new)
        }
        Op::ExtractUphenoRelations { relations, terms, term_files, roots, root_files } => {
            crate::cmd::extract_upheno_relations::apply(
                &mut model,
                &repo.dir,
                relations,
                terms,
                term_files,
                roots,
                root_files,
            )?;
            model
        }
        Op::Mint {
            temp_id_prefix,
            minted_id_prefix,
            min_id,
            max_id,
            pad_width,
            id_range_name,
            id_ranges,
            minted_from_property,
            keep_deprecated,
        } => {
            // The writer must not materialise declaration stubs for classes the
            // imports already declare, so hand it the closure signature — the
            // standalone command does the same from its own `-i`, which a threaded
            // model does not have.
            if let Some(cl) = closure {
                model.imports_closure = cl.imports_closure.clone();
            } else if let Some(cl) = load_closure(repo, &model, catalog)? {
                model.imports_closure = cl.imports_closure.clone();
            }
            // The plan NAMES the ID-range file, and execution never looks for
            // one: a plan that names none, or several, does not say which IDs to
            // draw.
            let ranges = match id_ranges.as_slice() {
                _ if minted_id_prefix.is_some() => None,
                [one] => Some(repo.dir.join(one)),
                [] => bail!(
                    "mint: there is no ID-range file to draw from: the command names none with \
                     `--id-range-file`, and no file beside the edit file is named `*-idranges.owl`"
                ),
                several => bail!(
                    "mint: more than one ID-range file to draw from: {}; name one with `--id-range-file`",
                    several.join(", ")
                ),
            };
            let number = |option: &str, value: &Option<String>| -> Result<Option<i64>> {
                let Some(value) = value else { return Ok(None) };
                value.parse().map(Some).with_context(|| format!("mint: {option} {value} is no number"))
            };
            let args = cmd::mint::Args {
                input: None,
                output: None,
                format: None,
                temp_id_prefix: temp_id_prefix.clone(),
                minted_id_prefix: minted_id_prefix.clone(),
                min_id: number("--min-id", min_id)?,
                max_id: number("--max-id", max_id)?,
                pad_width: number("--pad-width", pad_width)?.map(|digits| usize::try_from(digits).unwrap_or(0)),
                id_range_file: ranges,
                id_range_name: id_range_name.clone(),
                minted_from_property: minted_from_property.clone(),
                keep_deprecated: *keep_deprecated,
                common: Default::default(),
            };
            cmd::mint::step(Some(model), &args)?
                .expect("mint returns the model it was piped")
        }
        Op::Prefixes { prefixes, noprefixes, add_prefixes, prefix, add_prefix } => {
            // The context is made afresh, and what the options add replaces what
            // the ones before them added, as each command of a chain is given its
            // own; the options then apply as a command line's do.
            let mut model = model;
            model.context = Default::default();
            model.added_prefixes.clear();
            let in_repo = |file: &String| repo.dir.join(file);
            cmd::CommonArgs {
                prefixes: prefixes.as_ref().map(in_repo),
                noprefixes: *noprefixes,
                add_prefixes: add_prefixes.iter().map(in_repo).collect(),
                prefix: prefix.clone(),
                add_prefix: add_prefix.clone(),
                ..Default::default()
            }
            .apply(&mut model)?;
            model
        }
        Op::Normalize { base_iris, merge_axioms, subset_decls, synonym_decls, add_source } => {
            let opts = cmd::normalize::NormalizeOptions {
                base_iris: base_iris.clone(),
                merge_axioms: *merge_axioms,
                subset_decls: *subset_decls,
                synonym_decls: *synonym_decls,
                add_source: *add_source,
            };
            cmd::normalize::normalize_with(model, &opts)?
        }
        Op::Babelon { input, output, format } => {
            // Source op: read the translation TSV (relative to the ontology dir)
            // and emit OWL annotation axioms, discarding any piped model.
            let path = repo.dir.join(input);
            let table = cmd::babelon::read_profile(&path, true)?;
            // …unless the recipe asked for the babelon JSON profile, which is the
            // TABLE, not an ontology, and threads no model.
            let json = format.as_deref() == Some("json");
            // The step writes its `-o` itself, as well as threading the model: babelon runs
            // as a process of its own in a recipe, so a following `merge -i` reads that file
            // rather than continuing a pipeline.
            if let Some(out) = output {
                let dst = repo.dir.join(out);
                if let Some(d) = dst.parent() {
                    std::fs::create_dir_all(d).ok();
                }
                let text = if json { cmd::babelon::babelon_json(&table) } else { cmd::babelon::turtle(&table)? };
                std::fs::write(&dst, text).with_context(|| format!("writing {}", dst.display()))?;
            }
            if json {
                return Ok(model);
            }
            cmd::babelon::model(&table)?
        }
        Op::Collapse { precious, precious_files, threshold } => {
            let cargs = cmd::collapse::Args {
                input: None,
                output: None,
                format: None,
                term: vec![],
                term_file: vec![],
                precious: precious.clone(),
                precious_terms: precious_files.iter().map(PathBuf::from).collect(),
                threshold: threshold.clone(),
                common: Default::default(),
            };
            cmd::collapse::step(Some(model), &cargs)?.unwrap_or_else(crate::model::Model::new)
        }
        Op::Expand {
            expand_terms,
            expand_term_files,
            no_expand_terms,
            no_expand_term_files,
            create_new_ontology,
            annotate_expansion_axioms,
        } => {
            let rp = |s: &String| repo.dir.join(s).to_string_lossy().into_owned();
            let eargs = cmd::expand::Args {
                input: None,
                output: None,
                format: None,
                expand_term: expand_terms.clone(),
                expand_term_file: expand_term_files.iter().map(|f| rp(f).into()).collect(),
                no_expand_term: no_expand_terms.clone(),
                no_expand_term_file: no_expand_term_files.iter().map(|f| rp(f).into()).collect(),
                create_new_ontology: *create_new_ontology,
                annotate_expansion_axioms: *annotate_expansion_axioms,
                common: Default::default(),
            };
            let mut model = model;
            closure_for_rendering(repo, &mut model, catalog, closure)?;
            cmd::expand::step(Some(model), &eargs)?.unwrap_or_else(crate::model::Model::new)
        }
        // `cmd::subset::step` picks the mode: query mode when any of
        // `queries`/`terms`/`term_files` is present, inSubset mode otherwise. The
        // old call went straight to the inSubset entry point, so a recorded query
        // could not have run even once it was in the plan.
        Op::Subset { subset, queries, terms, term_files, reasoner, ancestors, fill_gaps } => {
            let rp = |s: &String| repo.dir.join(s);
            let sargs = cmd::subset::Args {
                input: None,
                output: None,
                format: None,
                subset: (!subset.is_empty()).then(|| subset.clone()),
                query: queries.clone(),
                ancestors: *ancestors,
                reasoner: reasoner.clone(),
                term: terms.clone(),
                term_file: term_files.iter().map(rp).collect(),
                fill_gaps: *fill_gaps,
                common: Default::default(),
            };
            cmd::subset::step(Some(model), &sargs)?.unwrap_or_else(crate::model::Model::new)
        }
        Op::ExtractOntologySubset { subset, fill_gaps } => {
            use cmd::owltools_subset::{extract_ontology_subset, Gaps, Subset};
            let gaps = if *fill_gaps { Gaps::Filled } else { Gaps::Spanned };
            extract_ontology_subset(model, &[], &Subset { name: Some(subset.clone()), ..Default::default() }, gaps)
        }
        Op::ExtractMingraph => cmd::owltools_ops::extract_mingraph(model, None, false)?,
        Op::RemoveAxiomAnnotations => cmd::owltools_ops::remove_axiom_annotations(model),
        Op::MakeSubsetByProperties { properties } => {
            use cmd::owltools_subset::{make_subset_by_properties, ByProperties, Dangling};
            make_subset_by_properties(model, &ByProperties { names: properties, dangling: Dangling::Removed })?
        }
        Op::MergeSpecies {
            batch_file, extended, gca_translate, gca_delete, remove_declarations,
            taxon, suffix, properties, included,
        } => {
            use cmd::merge_species as ms;
            let ops = if let Some(bf) = batch_file {
                // The plan names ONE source of merge operations and execution
                // reads that one. A batch file the plan names and cannot find is
                // a hard error, not a cue to derive the table a different way
                // from `config/taxa.yaml` — a file's presence must not pick
                // between two derivations.
                let p = repo.dir.join(bf);
                ms::parse_batch(&std::fs::read_to_string(&p).with_context(|| {
                    format!("merge-species batch file {} is missing", p.display())
                })?)
            } else if let Some(t) = taxon {
                let props = if properties.is_empty() {
                    vec![cmd::babelon::expand_curie("BFO:0000050")]
                } else {
                    properties.clone()
                };
                vec![ms::MergeOp {
                    taxon: cmd::babelon::expand_curie(t),
                    label: suffix.clone().unwrap_or_else(|| "species specific".into()),
                    link_properties: props,
                    included_properties: included.clone(),
                }]
            } else {
                vec![]
            };
            let gca_mode = if *gca_translate {
                ms::GcaMode::Translate
            } else if *gca_delete {
                ms::GcaMode::Delete
            } else {
                ms::GcaMode::Original
            };
            ms::merge_species(
                model,
                &ops,
                &ms::Options {
                    extended_translation: *extended,
                    gca_mode,
                    remove_declarations: *remove_declarations,
                },
            )?
        }
        Op::SimpleSubset { ont_id } => {
            let id_space = match ont_id {
                Some(id) => id.clone(),
                None => cmd::oort::own_id_space(&model).ok_or_else(|| {
                    anyhow::anyhow!(
                        "the simple subset keeps the classes of the ontology's own ID space: \
                         the plan names no ontology id, and the ontology's IRI is not an \
                         OBO PURL (`http://purl.obolibrary.org/obo/<idspace>.owl`) to read one from"
                    )
                })?,
            };
            cmd::oort::simple_subset(model, &id_space)
        }
        Op::RewriteDef(spec) => {
            // Build label/definition lookup tables from the edit ontology plus its
            // import closure (a SUB placeholder's target, or a differentia filler's
            // label, usually lives in an import) — but rewrite (and output) only the
            // edit ontology itself; imports stay declared, not merged.
            let mut maps = cmd::rewrite_def::Maps::default();
            maps.collect(&model);
            let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
            for (_, f) in import_closure_of_model(&model, &repo.dir, catalog, &mut seen)? {
                if let Ok(imp) = crate::io::load_import(&f) {
                    maps.collect(&imp);
                }
            }
            let opts = cmd::rewrite_def::RewriteOptions {
                sub: spec.sub,
                dot: spec.dot,
                null_definitions: spec.null_definitions,
                include_ids: !spec.no_ids,
                include_obsolete: spec.include_obsolete,
                filter_prefix: spec.filter_prefix.clone(),
                add_annotation: split_pairs(&spec.add_annotation),
                add_annotation_iri: split_pairs(&spec.add_annotation_iri),
            };
            cmd::rewrite_def::rewrite_with_maps(model, &maps, &opts)
        }
        Op::MergeEquivalentSets {
            iri_priority,
            label_priority,
            comment_priority,
            definition_priority,
            preserve,
            reasoner,
        } => {
            use crate::cmd::merge_equivalent_sets::{merge_equivalent_sets, Options, Scores};
            let options = Options {
                iri: Scores::read(iri_priority)?,
                label: Scores::read(label_priority)?,
                comment: Scores::read(comment_priority)?,
                definition: Scores::read(definition_priority)?,
                preserve: preserve.clone(),
                reasoner: cmd::reason::ReasonerKind::parse_without_emr(reasoner.as_deref().unwrap_or("elk"))?,
                drop_xrefs: false,
                imports_annotate: false,
            };
            let merge = |model| merge_equivalent_sets(model, &options);
            match closure {
                None => merge(model)?,
                Some(c) => over_closure(model, c, merge)?,
            }
        }
        Op::Query { updates, selects, constructs, queries, output_dir, format, use_graphs, tdb } => {
            // Recipe paths are relative to the ontology dir.
            let rp = |s: &str| repo.dir.join(s);
            let mut m = model;
            closure_for_rendering(repo, &mut m, catalog, closure)?;
            // `--use-graphs true` loads the root and each ontology it imports as
            // named graphs and makes the default graph their union. The pipeline
            // hands over the root ontology alone: its closure is resolved here,
            // each import as every import of a build is (`resolve_import`),
            // recording where each came from so the query can open it as a graph
            // of its own.
            if *use_graphs {
                crate::cmd::resolve_import_closure(&mut m, &|iri: &str| {
                    resolve_import(iri, &repo.dir, catalog).map(Some)
                })?;
            }
            // Under `--tdb` the queries are of the document the pipeline read, and not of
            // the ontology it hands over. An update is of the ontology in hand, on disk or not.
            let document = pipeline_input.filter(|_| *tdb && updates.is_empty()).map(Path::to_path_buf);
            // Updates (transform the model), SELECTs (write result tables) and
            // the queries that name no output in one pass; owlmake's query engine
            // handles them all.
            if !updates.is_empty() || !selects.is_empty() || !queries.is_empty() {
                let qargs = cmd::query::Args {
                    input: document.clone(),
                    query: vec![],
                    query_string: None,
                    construct: vec![],
                    select: vec![],
                    query_pairs: selects.iter().flat_map(|(f, o)| [rp(f), rp(o)]).collect(),
                    queries: queries.iter().map(|q| rp(q)).collect(),
                    update: updates.iter().map(|u| rp(u)).collect(),
                    output: None,
                    output_dir: (!queries.is_empty()).then(|| rp(output_dir.as_deref().unwrap_or_default())),
                    // A recipe that names no `--format` leaves the choice to the
                    // OUTPUT PATH: an empty format is "not given", and resolution
                    // falls through to the output's extension. A recipe whose
                    // whole query step is `query --select $*.sparql $@` therefore
                    // writes TSV to a `.tsv` and CSV to a `.csv`. An extension that
                    // is not a result-format name — `$@.tmp` — resolves to CSV.
                    format: format.clone().unwrap_or_default(),
                    use_graphs: Some((*use_graphs).into()),
                    tdb: Some((*tdb).into()),
                    keep_tdb_mappings: None,
                    tdb_directory: None,
                    create_tdb: None,
                    temporary_file: None,
                    common: Default::default(),
                };
                m = cmd::query::step(Some(m), &qargs)?.unwrap_or_else(crate::model::Model::new);
            }
            // CONSTRUCTs (write an RDF graph each); model is unchanged.
            for (f, o) in constructs {
                let qargs = cmd::query::Args {
                    input: document.clone(),
                    query: vec![],
                    query_string: None,
                    construct: vec![rp(f)],
                    select: vec![],
                    query_pairs: vec![],
                    queries: vec![],
                    update: vec![],
                    output: Some(rp(o)),
                    output_dir: None,
                    format: format.clone().unwrap_or_else(|| "ttl".into()),
                    use_graphs: Some((*use_graphs).into()),
                    tdb: Some((*tdb).into()),
                    keep_tdb_mappings: None,
                    tdb_directory: None,
                    create_tdb: None,
                    temporary_file: None,
                    common: Default::default(),
                };
                m = cmd::query::step(Some(m), &qargs)?.unwrap_or_else(crate::model::Model::new);
            }
            // The imports were the query's to read. The ontology goes on without them,
            // and the next step that needs them is given them anew.
            if *use_graphs {
                crate::cmd::set_imports_apart(&mut m);
                m.imports_apart = None;
            }
            m
        }
        // A command's `-o` part way through a chain writes the ontology there,
        // and the chain goes on with the ontology it wrote: nothing the next
        // command sees comes from the file.
        Op::Write { path, .. } => {
            let mut model = model;
            write_part_way(repo, &mut model, path, None)?;
            model
        }
        // Format is applied by the write, here or at the end; a name that is none
        // fails the step where it stands. `--clean-obo` transforms the
        // model up-front (drop GCI axioms, merge comments) where the
        // step writes OBO, whether it says so or the name of its output
        // does — CL's cl.obo uses `--clean-obo 'simple merge-comments'`.
        Op::Convert { clean_obo, format, check, .. } => {
            if let Some(name) = format {
                crate::io::Format::from_option(name)?;
            }
            let mut model = model;
            // `--check false` writes the OBO document however its frames repeat
            // a single-valued tag; by default such a document is refused.
            if *check == Some(false) {
                model.obo_structure_check = false;
            }
            if let Some(spec) = clean_obo.as_ref().filter(|_| written == Some(crate::io::Format::Obo)) {
                cmd::convert::apply_clean_obo(&mut model, spec);
            }
            model
        }
    })
}

/// The file a step reads as `name` (a `what`, for messages): made first where it
/// is absent and a rule of the plan makes it, and `None` where it is absent and
/// no rule does. A recipe reads one that its target does not say it needs as it
/// stands, and fails naming it where it is absent ([`undeclared`]).
///
/// A file whose build waits for this step is not made first: the target the
/// step builds, or a target it is built on the way to. Nothing makes such a
/// file before the step reads it, so the step reads it as it stands, and fails
/// naming it where it is absent.
fn step_input(repo: &Repo, name: &str, what: &str) -> Result<Option<PathBuf>> {
    if repo.target_file(name).is_none() && repo.target(name).is_some() && circular(repo, name).is_none() {
        if let Some(why) = undeclared(repo, name) {
            bail!("{what} `{name}` does not exist, and {why}");
        }
        let mut seen = std::collections::HashSet::new();
        run_target_recipe_inner(repo, name, &mut seen).with_context(|| format!("building {what} {name}"))?;
    }
    if let Some(p) = repo.target_file(name) {
        return Ok(Some(p));
    }
    match circular(repo, name) {
        Some(c) => bail!("{what} `{name}` does not exist: {}", c.unmade()),
        None => Ok(None),
    }
}

/// Fetch an `owl:imports` IRI the catalog does not cover into the run's working
/// directory, and return the local path. A run fetches each IRI once, and every
/// run fetches it. Announced, because resolving an import off the network rather
/// than out of the repo is worth seeing in a log. The file holds the ontology the
/// import names, so a coded answer is decoded.
fn fetch_import_iri(iri: &str, dir: &Path) -> Result<PathBuf> {
    // Each IRI has a name of its own: what stands for a character a file name
    // cannot hold says which character it is.
    let name: String = iri
        .chars()
        .map(|c| match c {
            '.' | '-' => c.to_string(),
            c if c.is_ascii_alphanumeric() => c.to_string(),
            c => format!("_{:x}_", u32::from(c)),
        })
        .collect();
    shared_file(dir, &name, |file| {
        status!("import: owl:imports <{iri}> (network — not in the catalog)");
        let bytes = crate::io::http_get(iri, crate::io::Coding::Decoded)?;
        Ok(std::fs::write(file, &bytes)?)
    })
}

/// Files imported (`owl:imports`) by the current model, resolved via the catalog.
/// Does this recipe write OWL functional syntax — the one serialization whose
/// per-entity banners carry labels?
fn writes_functional_syntax(repo: &Repo, target: &str, steps: &[Step]) -> bool {
    let format = steps_format(repo, target, steps)
        .or_else(|| crate::io::Format::from_path(Path::new(target)).ok());
    matches!(format, Some(crate::io::Format::Functional))
}

/// Does a step of this recipe write functional syntax on the way to its target:
/// a command's `-o` part way through a chain, or a convert step's own output?
fn stages_functional_syntax(steps: &[Step]) -> bool {
    use crate::io::Format;
    Step::flattened(steps).any(|step| match step {
        Step::Branch { then_steps, else_steps, .. } => {
            stages_functional_syntax(then_steps) || stages_functional_syntax(else_steps)
        }
        Step::Op(Op::Write { path }) | Step::Partial { op: Op::Write { path }, .. } => {
            matches!(Format::from_path(Path::new(path)), Ok(Format::Functional))
        }
        Step::Op(Op::Convert { format, output: Some(path), .. })
        | Step::Partial { op: Op::Convert { format, output: Some(path), .. }, .. } => matches!(
            format.as_deref().and_then(|f| Format::from_option(f).ok()).or_else(|| Format::of_output(Path::new(path)).ok()),
            Some(Format::Functional)
        ),
        _ => false,
    })
}

/// Does a step of this recipe name entities by their labels: an `export`, an `explain`, or
/// a `report --labels`?
fn names_by_labels(steps: &[Step]) -> bool {
    Step::flattened(steps).any(|step| match step {
        Step::Branch { then_steps, else_steps, .. } => names_by_labels(then_steps) || names_by_labels(else_steps),
        Step::OwlmakeCli { name, args, .. } => {
            name == "export" || name == "explain" || name == "report" && args.iter().any(|arg| ["-l", "--labels"].contains(&arg.as_str()))
        }
        _ => false,
    })
}

/// Does a step of this recipe compare the ontology it is handed with another?
fn compares(steps: &[Step]) -> bool {
    Step::flattened(steps).any(|step| match step {
        Step::Branch { then_steps, else_steps, .. } => compares(then_steps) || compares(else_steps),
        Step::OwlmakeCli { name, args, .. } => {
            let named = |side: &str| args.iter().any(|arg| *arg == format!("--{side}") || *arg == format!("--{side}-iri"));
            name == "diff" && !(named("left") && named("right"))
        }
        _ => false,
    })
}

/// Give a model the documents its banners draw on — itself and its import
/// closure — when the recipe writes functional syntax, at its target or on the
/// way, or names entities by their labels, and it does not have them yet.
fn prime_banner_docs(
    repo: &Repo,
    model: &mut crate::model::Model,
    catalog: &BTreeMap<String, PathBuf>,
    target: &str,
    steps: &[Step],
) -> Result<()> {
    let read = writes_functional_syntax(repo, target, steps) || stages_functional_syntax(steps) || names_by_labels(steps);
    if model.banner_docs.is_empty() && read {
        let mark = crate::io::anon_counter();
        model.banner_docs = closure_banner_docs(model, &repo.dir, catalog)?;
        crate::io::set_anon_counter(mark);
    }
    count_imports(repo, model, catalog, steps)
}

/// Count the documents of a model's import closure among those that were read, where a
/// step of the recipe compares it: a report calls an ontology without an IRI by how many
/// were read before it.
fn count_imports(
    repo: &Repo,
    model: &mut crate::model::Model,
    catalog: &BTreeMap<String, PathBuf>,
    steps: &[Step],
) -> Result<()> {
    if model.opened == Default::default() || model.opened.imports_named || !compares(steps) {
        return Ok(());
    }
    let mark = crate::io::anon_counter();
    let docs = closure_banner_docs(model, &repo.dir, catalog)?;
    crate::io::set_anon_counter(mark);
    model.opened.read_imports(docs.iter().filter(|d| !d.root).map(|d| (d.syntax, d.iri.is_none())));
    Ok(())
}

/// The documents a model's banners draw on before a step, for the model the step makes.
struct BannerDocs {
    docs: Vec<crate::model::BannerDoc>,
    /// What the model says it imports is not read with it
    /// ([`crate::model::Model::imports_unread`]).
    imports_unread: bool,
}

impl BannerDocs {
    fn of(model: &crate::model::Model) -> Self {
        BannerDocs { docs: model.banner_docs.clone(), imports_unread: model.imports_unread }
    }

    /// Give them to `model`, which a step has made and which holds none of its own. One
    /// whose imports are read from this step on draws on those too.
    fn hand_on(
        self,
        repo: &Repo,
        model: &mut crate::model::Model,
        catalog: &BTreeMap<String, PathBuf>,
        target: Option<&str>,
        steps: &[Step],
    ) -> Result<()> {
        // What an update wrote is read back with the imports it names.
        count_imports(repo, model, catalog, steps)?;
        if !model.banner_docs.is_empty() {
            return Ok(());
        }
        if !self.imports_unread || model.imports_unread {
            model.banner_docs = self.docs;
            return Ok(());
        }
        target.map_or(Ok(()), |target| prime_banner_docs(repo, model, catalog, target, steps))
    }
}

/// The documents a functional write's banners are drawn from, as the pipeline
/// opens: the document itself and every document its import closure names. A
/// secondary input the pipeline merges in later was opened on its own, so it
/// joins no list: only its axioms arrive, and the document being written
/// labels them as its own. An import that resolves nowhere, or a document of
/// the closure that cannot be read, fails, as it fails any load of the document.
fn closure_banner_docs(
    model: &crate::model::Model,
    dir: &Path,
    catalog: &BTreeMap<String, PathBuf>,
) -> Result<Vec<crate::model::BannerDoc>> {
    let mut docs = vec![crate::cmd::banner_doc_of(model, true)];
    let mut seen = std::collections::HashSet::new();
    // Read for their labels, the documents spend no number of the run's.
    let made = crate::io::made_entities();
    for (iri, f) in &import_closure_of_model(model, dir, catalog, &mut seen)? {
        let m = crate::io::load_import(f).with_context(|| format!("loading import {}", f.display()))?;
        docs.push(crate::cmd::banner_doc_of_import(&m, iri));
    }
    crate::io::set_made_entities(made);
    Ok(docs)
}

/// The ontology IRI and version IRI a model's document identifies itself by.
pub(crate) fn model_ontology_id(model: &crate::model::Model) -> (Option<String>, Option<String>) {
    use horned_owl::model::Component;
    for ac in model.ont.iter() {
        if let Component::OntologyID(id) = &ac.component {
            return (
                id.iri.as_ref().map(|i| i.to_string()),
                id.viri.as_ref().map(|v| v.to_string()),
            );
        }
    }
    (None, None)
}

/// The local path of each ontology `model` imports, at any depth, with the IRI it is
/// imported under where it is first reached.
fn import_closure_of_model(
    model: &crate::model::Model,
    dir: &Path,
    catalog: &BTreeMap<String, PathBuf>,
    seen: &mut std::collections::HashSet<PathBuf>,
) -> Result<Vec<(String, PathBuf)>> {
    // Its import declarations no longer say what the closure is of.
    if let Some(closure) = model.imports_closure.as_ref().filter(|closure| closure.outlives_imports) {
        let files = closure.documents.iter().filter_map(|source| Some((source.iri.clone(), source.path.clone()?)));
        return Ok(files.filter(|(_, file)| seen.insert(file.clone())).collect());
    }
    let mut out = Vec::new();
    for iri in crate::cmd::imports_of(model) {
        let p = resolve_import(&iri, dir, catalog)?;
        if seen.insert(p.clone()) {
            out.push((iri, p.clone()));
            out.extend(import_closure(&p, dir, catalog, seen)?);
        }
    }
    Ok(out)
}

/// Where the build reads the ontology an `owl:imports` IRI names, at any depth
/// of a closure.
///
/// The plan's catalog map is the answer. A catalog entry whose file is missing fails.
///
/// Not in the catalog, the next move is the IRI itself: the file a `file:` IRI
/// names, else the IRI fetched. A fetch is not hypothetical: `mirror/mfomd.owl`
/// is the one MONDO mirror carrying `owl:imports`, and merging the mirrors means
/// fetching `MF.owl`, `ogms.owl` and two `MF/internal/*.owl` over the network.
/// Refusing them leaves `mirror/merged.owl` unbuildable and the whole MFOMD
/// closure missing from the import module.
///
/// Still never SILENT: an import skipped without a word would leave the reasoner
/// and every QC check running over a smaller ontology than the repo declares —
/// the one difference no downstream check can detect. A fetch is announced, and a
/// fetch that fails is fatal.
fn resolve_import(iri: &str, dir: &Path, catalog: &BTreeMap<String, PathBuf>) -> Result<PathBuf> {
    match crate::cmd::catalog_resolve(catalog, iri) {
        Some(p) if p.exists() => Ok(p),
        Some(p) => bail!(
            "`owl:imports <{iri}>` maps to {} in the catalog, which does not exist",
            p.display()
        ),
        None => match crate::io::file_iri_path(iri) {
            Some(p) if p.exists() => Ok(p),
            Some(p) => bail!("`owl:imports <{iri}>` names {}, which does not exist", p.display()),
            None => fetch_import_iri(iri, dir).with_context(|| {
                format!(
                    "`owl:imports <{iri}>` has no entry in the catalog the plan names \
                     (`catalog_file`) and could not be fetched"
                )
            }),
        },
    }
}

/// Drop `owl:imports` declarations (collapsed by the merge that read them).
fn drop_imports(model: crate::model::Model) -> crate::model::Model {
    use horned_owl::model::Component;
    crate::cmd::select::retain(model, |c| !matches!(c, Component::Import(_)))
}

/// Remove from `model` every axiom of `other` and of what `other` imports (`unmerge`).
///
/// Defers to [`crate::cmd::unmerge::subtract`], so a plan step and `om unmerge` cannot
/// drift apart.
fn unmerge_model(
    repo: &Repo,
    catalog: &BTreeMap<String, PathBuf>,
    model: crate::model::Model,
    mut other: crate::model::Model,
) -> Result<crate::model::Model> {
    let closure = load_closure(repo, &other, catalog)?;
    other.imports_closure = closure.as_ref().and_then(|closure| closure.imports_closure.clone());
    other.imports_are_read();
    let mut to_remove = crate::cmd::unmerge::Subtrahends::default();
    to_remove.add(other, closure);
    Ok(crate::cmd::unmerge::subtract(model, &to_remove).0)
}

/// Merge an ontology the caller has loaded into `model`, as [`merge_model_into`] does,
/// with its record of which expressions are one node.
fn merge_loaded_into(model: &mut crate::model::Model, held: &mut Held, other: &crate::model::Model) {
    merge_model_into(model, held, other);
    crate::cmd::merge::carry_shared_anon(model, other);
}

/// Resolve a recipe input token to a concrete file, building it by its rule where
/// it is absent.
fn resolve_input(
    repo: &Repo,
    input: Option<&str>,
    out_dir: &Path,
    work: &Path,
    target: &str,
) -> Result<PathBuf> {
    let inp = input.ok_or_else(|| anyhow::anyhow!("recipe has no input ($<)"))?;
    // The input is the file itself, read as the command that names it reads it:
    // a step sees what the format it was written in preserved, and nothing the
    // model that wrote it held besides.
    let found = || repo.target_file(inp);
    if let Some(p) = found() {
        return Ok(p);
    }
    // A recipe whose input IS its own target names a file the recipe itself
    // creates, not a prerequisite: EFO's
    //
    // ```text
    // tmp/efo-master.owl:
    //     git show master:src/ontology/efo-edit.owl > $@
    //     robot --catalog catalog-v001.xml merge -i $@ -o $@.owl && mv $@.owl $@
    // ```
    //
    // has no prerequisites at all — the first line writes `$@` and the second
    // reads it back. The file is absent at this point only because the step
    // that writes it has not run yet, so there is nothing to resolve and the
    // caller's own steps must produce it.
    if inp == target {
        bail!(
            "`{target}` names itself as its recipe input, and the step that writes it has not run yet"
        );
    }
    // An input whose build waits for this recipe, a target this one is built on
    // the way to, is read as it stands: nothing makes it first.
    if let Some(c) = circular(repo, inp) {
        bail!("input `{inp}` of `{target}` does not exist: {}", c.unmade());
    }
    if let Some(why) = undeclared(repo, inp) {
        bail!("input `{inp}` does not exist, and {why}");
    }
    if let Some(planned) = repo.target(inp) {
        // An `--assume-new` input is treated as just modified and is never
        // rebuilt; a pattern-chain intermediate the target does not need stays
        // uncreated. Either way the recipe runs without the file.
        if assumed_new(repo, inp) || skip_missing_intermediate(repo, target, inp) {
            bail!("input `{inp}` is not built for this run (assume-new or unneeded intermediate)");
        }
        // Only the target's own steps write a file of its name. One that has none,
        // a grouping of other targets (`all_assets: $(ASSETS)`), is its
        // prerequisites and no file.
        if !planned.steps.is_empty() {
            // A target's recipe runs at most once in an invocation, and one
            // another builder is running is waited for. One that has run and
            // left no file of this name (a phony target never does) is nothing
            // this recipe can read.
            let mut held = match claim(repo, inp) {
                Claimed::Held(held) => held,
                Claimed::Built => {
                    return found().ok_or_else(|| {
                        anyhow::anyhow!("input `{inp}` was built in this run and is no file to read")
                    })
                }
                Claimed::Failed => return Err(Claimed::failed(inp)),
                Claimed::Circular(c) => bail!("input `{inp}` of `{target}` does not exist: {}", c.unmade()),
            };
            held.succeed();
            let catalog = load_catalog(&repo.dir);
            held.settle(build_prerequisite(repo, planned, &catalog, work, out_dir))
                .with_context(|| format!("building pipeline input `{inp}`"))?;
            if let Some(p) = found() {
                return Ok(p);
            }
        }
    }
    // A mirror carries no plan rule of its own — the import's `source` and
    // `mirror_steps` ARE the mirror — so it resolves through the mirror
    // machinery, which fetches an absent one or refuses under an explicit
    // `MIR=false`, exactly as it does for the import pipeline.
    if let Some(imp) = mirror_import_for(repo, inp) {
        return ensure_mirror(repo, imp, repo.refresh_mirrors);
    }
    bail!(
        "could not resolve pipeline input `{inp}` (no file in {} or {}, and no buildable rule)",
        repo.dir.display(),
        out_dir.display()
    )
}

/// The edit ontology file (`<id>-edit.<fmt>`), used to recover the import
/// closure when the pipeline input is a preprocessed copy.
/// The plan names the edit ontology or there is none. Execution never tries
/// `<id>-edit.{obo,owl,ofn,ttl}` in extension order: that is a filename
/// convention, and resolving conventions is ingest's job.
///
/// `is_file`, not `exists`: a plan recording an empty path would otherwise
/// resolve to the ontology DIRECTORY, which exists, and hand `io::load` a
/// directory to parse.
fn edit_file(repo: &Repo) -> Option<PathBuf> {
    let rel = repo.plan.edit_file.as_deref()?;
    let p = repo.dir.join(rel);
    p.is_file().then_some(p)
}

/// The `$(OTHER_SRC)` components the plan declares, as concrete paths.
///
/// A declared component that is absent is BUILT when the plan knows how, and is
/// an error by name when it does not. It is never silently skipped: filtering on
/// existence at the call sites would let a component the repo declared drop out
/// of a merge, and the artefact would come out quietly short.
fn other_src(repo: &Repo) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for other in repo.var("OTHER_SRC").split_whitespace() {
        let p = repo.dir.join(other);
        if p.exists() {
            out.push(p);
            continue;
        }
        if repo.target(other).is_some() {
            // A component whose build waits for this one is read as it stands.
            if let Some(c) = circular(repo, other) {
                bail!("component `{other}` does not exist: {}", c.unmade());
            }
            ensure_built(repo, other, 8)?;
            if p.exists() {
                out.push(p);
                continue;
            }
        }
        bail!(
            "component `{other}` is declared in OTHER_SRC but is absent and the plan has no rule to build it ({})",
            p.display()
        );
    }
    Ok(out)
}

/// The options a planned `remove` or `filter` runs with: every one its step
/// records, with its include and exclude term files at the plan's paths.
fn selection_options(repo: &Repo, spec: &SelectionSpec, work: &Path) -> Result<cmd::remove::TermOptions> {
    Ok(cmd::remove::TermOptions {
        annotation_values: None,
        exclude_term: spec.exclude_terms.clone(),
        exclude_terms: resolve_term_files(repo, &spec.exclude_term_files, work)?,
        include_term: spec.include_terms.clone(),
        include_terms: resolve_term_files(repo, &spec.include_term_files, work)?,
        drop_axiom_annotations: spec.drop_axiom_annotations.clone(),
        signature: spec.signature.clone(),
        trim: spec.trim.clone(),
        allow_punning: spec.allow_punning.clone(),
        preserve_structure: spec.preserve_structure.clone(),
        whole_ontology_without_terms: true,
        ontology_iri: spec.ontology_iri.clone(),
    })
}

/// Resolve `--term-file` arguments to concrete paths, building a generated
/// SPARQL seed (e.g. `simple_seed.txt`) from its rule when it isn't present and is
/// not one the recipe reads without its target saying so ([`undeclared`]).
fn resolve_term_files(repo: &Repo, files: &[String], work: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for f in files {
        let p = repo.dir.join(f);
        if p.exists() {
            out.push(p);
        } else if let Some(why) = undeclared(repo, f).filter(|_| repo.target(f).is_some()) {
            bail!("term file `{f}` does not exist, and {why}");
        } else if repo.target(f).is_some() {
            out.push(build_seed(repo, f, work)?);
        } else {
            bail!("term file `{f}` does not exist ({}) and has no rule to build it", p.display());
        }
    }
    Ok(out)
}

/// Build a generated term seed (the `SIMPLESEED`/`ONTOLOGYTERMS` pattern):
/// run every SPARQL query referenced by the seed's rule (and its query-bearing
/// prerequisites) over the merged source, union the results with any literal
/// IRIs the recipe appends (`echo "<iri>" >> $@`), and write one IRI per line.
fn build_seed(repo: &Repo, seed_rel: &str, work: &Path) -> Result<PathBuf> {
    use crate::sparql::Queryable;
    use std::collections::BTreeSet;

    let planned = repo.target(seed_rel).expect("checked by the caller");

    // The query input is the merged source (`SRCMERGED`): the edit ontology
    // (imports dropped) plus the components/patterns in `$(OTHER_SRC)`.
    let model = crate::io::load(&build_srcmerged(repo, work)?)?;
    let q = Queryable::from_model(&model)?;

    // Gather query files from this target's recorded steps and those of any
    // planned prerequisite that runs one. The steps were expanded at ingest, so
    // the paths here are concrete.
    let mut query_files: Vec<PathBuf> = Vec::new();
    let mut scan = |a: &ArtefactPlan, query_files: &mut Vec<PathBuf>| {
        for qf in a.steps.iter().flat_map(step_query_files) {
            let p = repo.dir.join(&qf);
            if p.exists() && !query_files.contains(&p) {
                query_files.push(p);
            }
        }
    };
    scan(planned, &mut query_files);
    for prereq in &planned.needs {
        if let Some(pr) = repo.target(prereq) {
            scan(pr, &mut query_files);
        }
    }

    // Literal IRIs appended by the recipe (e.g. SubsetProperty/SynonymTypeProperty).
    let echoed: Vec<String> = planned
        .steps
        .iter()
        .flat_map(step_shell_text)
        .flat_map(|l| extract_echo_iris(&l))
        .collect();

    // A seed is DERIVED from what its rule runs. A rule with no recipe runs
    // nothing, and there is nothing to derive it from: ECTO's `tmp/mre_seed.txt:`
    // is an empty rule, which make treats as made without creating a file. Writing
    // an empty seed here would answer a missing term file with one that selects
    // nothing, filtering the artefact down to nothing instead of saying the file
    // is absent — a declared file that is missing is an error, not a filter.
    if query_files.is_empty() && echoed.is_empty() {
        bail!(
            "term file `{seed_rel}` does not exist and nothing derives it: its rule runs no \
             query and names no terms, so no file is produced"
        );
    }

    let mut terms: BTreeSet<String> = BTreeSet::new();
    for qf in &query_files {
        let sparql = std::fs::read_to_string(qf).with_context(|| format!("reading {}", qf.display()))?;
        let table = q.query_table(&sparql).with_context(|| format!("running {}", qf.display()))?;
        for row in &table.rows {
            for cell in row {
                let t = cell.trim().trim_start_matches('<').trim_end_matches('>').trim();
                if t.starts_with("http") {
                    terms.insert(t.to_string());
                }
            }
        }
    }
    for iri in echoed {
        terms.insert(iri);
    }

    let name = Path::new(seed_rel).file_name().unwrap_or(std::ffi::OsStr::new("seed.txt"));
    let out = StepFile::new(work, &name.to_string_lossy()).kept();
    std::fs::write(&out, terms.into_iter().collect::<Vec<_>>().join("\n") + "\n")?;
    status!("import:   built seed {} ({} terms)", out.display(), std::fs::read_to_string(&out)?.lines().count());
    Ok(out)
}

/// Build the merged source used for seeding: the edit ontology plus
/// `$(OTHER_SRC)`. The OBO edit loader drops `import:` lines, so the result is
/// already import-free — the same ontology a `remove --select imports` + `merge`
/// produces.
fn build_srcmerged(repo: &Repo, work: &Path) -> Result<StepFile> {
    let mut inputs = Vec::new();
    if let Some(src) = edit_file(repo) {
        inputs.push(src);
    }
    inputs.extend(other_src(repo)?);
    let out = StepFile::new(work, "srcmerged.ofn");
    cmd::merge::run(cmd::merge::Args {
        inputs,
        input_globs: Vec::new(),
        output: Some(out.to_path_buf()),
        format: None,
        include_annotations: None,
        collapse_import_closure: None,
        annotate_defined_by: None,
        annotate_derived_from: None,
        common: Default::default(),
    })?;
    Ok(out)
}

/// The shell command text a recorded step carries, if any. The plan stores these
/// already expanded — every variable and automatic variable was resolved at
/// ingest — which is why the seed builder reads the plan and nothing else.
fn step_shell_text(step: &Step) -> Option<String> {
    match step {
        Step::Shell { command: c, .. } => Some(c.clone()),
        Step::OwlmakeCli { name, args, .. } => Some(format!("{name} {}", args.join(" "))),
        _ => None,
    }
}

/// The SPARQL query files a recorded step runs: named outright by a mapped
/// `query` op, or spelled out in a shell step's command text.
fn step_query_files(step: &Step) -> Vec<String> {
    match step {
        Step::Op(Op::Query { updates, selects, constructs, queries, .. })
        | Step::Partial { op: Op::Query { updates, selects, constructs, queries, .. }, .. } => updates
            .iter()
            .cloned()
            .chain(selects.iter().map(|(q, _)| q.clone()))
            .chain(constructs.iter().map(|(q, _)| q.clone()))
            .chain(queries.iter().cloned())
            .collect(),
        other => step_shell_text(other).map(|l| extract_query_files(&l)).unwrap_or_default(),
    }
}

/// Extract `--query <file>` arguments from an (expanded) recipe line.
fn extract_query_files(line: &str) -> Vec<String> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if (*t == "--query" || *t == "-q") && i + 1 < toks.len() {
            out.push(toks[i + 1].to_string());
        }
    }
    out
}

/// Extract IRIs from `echo "<iri>" >> ...` recipe lines.
fn extract_echo_iris(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let trimmed = line.trim_start();
    if trimmed.starts_with("echo ") {
        // Pull the first quoted or bare token that looks like an IRI.
        for piece in trimmed.split(['"', '\'', ' ']) {
            let p = piece.trim();
            if p.starts_with("http://") || p.starts_with("https://") {
                out.push(p.to_string());
            }
        }
    }
    out
}

/// The `owl:imports` resolution map for this build.
///
/// The PLAN names the catalog file; this reads its contents. Naming it in the
/// plan makes this the only catalog reader on the build path — rather than a
/// hard-coded `catalog-v001.xml` with a fallback policy of its own — while
/// leaving the file itself where Protégé and curators maintain it: adding an
/// `owl:imports` and its catalog line is ordinary curation and must not require
/// regenerating the plan.
///
/// The plan's own import products are overlaid afterwards, so a seeded repo with
/// no catalog at all still resolves the modules it builds — but only where it
/// really builds them. Under a merged import (`merged_import`) the per-product
/// modules are not written at all, so their `output` paths name files that never
/// exist; overlaying those would answer `owl:imports <source>` with a missing
/// file and stop the build, where the source IRI's own resolution is the answer.
pub(crate) fn load_catalog_planned(repo: &Repo) -> BTreeMap<String, PathBuf> {
    let mut map = match repo.plan.catalog_file.as_deref() {
        Some(rel) => read_catalog(&repo.dir, &repo.dir.join(rel)),
        None => BTreeMap::new(),
    };
    if repo.plan.merged_import.is_none() {
        for imp in &repo.plan.imports {
            if !imp.output.is_empty() {
                map.entry(imp.source.clone()).or_insert_with(|| repo.dir.join(&imp.output));
            }
        }
    }
    map
}

pub(crate) fn load_catalog(dir: &Path) -> BTreeMap<String, PathBuf> {
    read_catalog(dir, &dir.join("catalog-v001.xml"))
}

fn read_catalog(dir: &Path, path: &Path) -> BTreeMap<String, PathBuf> {
    let mut map: BTreeMap<String, PathBuf> = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else { return map };
    for (iri, path) in crate::cmd::catalog_entries(&text) {
        let path = dir.join(path);
        // A messy catalog (Protégé's "Imports Wizard") can map the same IRI to
        // several files; prefer one that actually exists on disk.
        if path.exists() || !map.get(&iri).is_some_and(|p| p.exists()) {
            map.insert(iri, path);
        }
    }
    map
}

/// Decode `%XX` percent-escapes in a URI path — a catalog's, a `file:` URL's — to
/// the path it names: the escapes are bytes of UTF-8, and other bytes are left
/// untouched.
pub(crate) fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let hex = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolve the import closure of `file` to local paths, each import as
/// [`resolve_import`] resolves it, and each with the IRI it is imported under where
/// it is first reached.
fn import_closure(
    file: &Path,
    dir: &Path,
    catalog: &BTreeMap<String, PathBuf>,
    seen: &mut std::collections::HashSet<PathBuf>,
) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    let mut stack = vec![file.to_path_buf()];
    while let Some(f) = stack.pop() {
        for iri in crate::io::imports_named_in(&f)? {
            // A relative reference names a document beside the one importing it.
            let p = if crate::io::owx::has_scheme(&iri) {
                resolve_import(&iri, dir, catalog)?
            } else {
                let p = f.parent().unwrap_or(Path::new(".")).join(percent_decode(&iri));
                if !p.is_file() {
                    bail!("{} imports <{iri}>, which names no file beside it", f.display());
                }
                p
            };
            if seen.insert(p.clone()) {
                out.push((iri, p.clone()));
                stack.push(p);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod capture_tests {
    use super::Running;
    use crate::plan::step::{Capture, CaptureWord, Choice};

    fn command(command: &str, on_demand: bool) -> Capture {
        Capture {
            command: command.to_string(),
            words: Vec::new(),
            on_demand,
            requires: Vec::new(),
            as_assignment: None,
            expanded: false,
            strip: false,
            word: false,
            single_quoted: false,
            prints_nothing: false,
            given_by_command_line: false,
            message: None,
            under: Default::default(),
            given: Vec::new(),
            environment: Default::default(),
        }
    }

    fn choice(r#if: &str, then: &str, r#else: &str, on_demand: bool) -> Capture {
        let choice = Choice { r#if: r#if.into(), then: then.into(), r#else: r#else.into() };
        Capture { words: vec![CaptureWord::Choice(choice)], ..command("", on_demand) }
    }

    /// A choice makes one of its two texts, and a command that only a text refers to runs
    /// where that text is taken.
    #[test]
    fn a_choice_runs_the_commands_of_the_text_it_takes() {
        let captures = [
            command("asked", false),
            command("one", true),
            command("other {capture:2}", true),
            choice("{capture:P}", "of {capture:3}", "never", true),
            choice("{capture:1}", "<{capture:2}>", "<{capture:4}>", false),
        ];
        let numbered: Vec<(String, &Capture)> =
            captures.iter().enumerate().map(|(n, capture)| ((n + 1).to_string(), capture)).collect();
        // The fifth, how many there are, and what ran.
        let made = |asked: &str| {
            let ran = std::cell::RefCell::new(Vec::new());
            let run = |_: &str, _: &Capture, command: &str, _: &mut super::Printed| {
                ran.borrow_mut().push(command.to_string());
                Ok(if command == "asked" { asked.to_string() } else { command.to_uppercase() })
            };
            // A blank is a text.
            let named = [("P".to_string(), " ".to_string())];
            let running = Running { captures: &numbered, named: &named, run: &run, read: &|_, text| Ok(text), once: false };
            let printed = running.printed().unwrap();
            let fifth = printed.iter().find(|(name, _)| name == "5").unwrap().1.clone();
            (fifth, printed.len(), ran.into_inner().join("; "))
        };
        assert_eq!(made("text"), ("<ONE>".to_string(), 3, "asked; one".to_string()));
        assert_eq!(made(""), ("<of OTHER ONE>".to_string(), 5, "asked; one; other ONE".to_string()));
    }

    /// What a command prints for a variable that is expanded where it is read is its value
    /// but where a `$` would open a reference in it.
    #[test]
    fn a_variables_value_holds_no_reference() {
        let captures = [("V".to_string(), &Capture { expanded: true, ..command("say", false) })];
        let printed = |text: &str| {
            let run = |_: &str, _: &Capture, _: &str, _: &mut super::Printed| Ok(text.to_string());
            Running { captures: &captures, named: &[], run: &run, read: &|_, text| Ok(text), once: true }.printed()
        };
        assert_eq!(printed("a # $$b").unwrap(), [("V".to_string(), "a # $b".to_string())]);
        for text in ["a$(N)b", "$$$"] {
            let refused = printed(text).unwrap_err().to_string();
            assert!(refused.contains(&format!("`say` printed `{text}`")), "{refused}");
        }
    }

    /// One of two texts is all a capture gives.
    #[test]
    fn a_choice_is_no_word_among_others() {
        let mut several = choice("a", "b", "c", false);
        several.words.push(CaptureWord::Plain("d".into()));
        let refused = several.listed(std::path::Path::new("."), &|_| true).unwrap_err().to_string();
        assert!(refused.contains("it is all a capture gives"), "{refused}");
    }
}

#[cfg(test)]
mod aggregate_tests {
    use super::*;
    use crate::plan::step::Op;

    fn target(needs: &[&str], steps: Vec<Step>) -> ArtefactPlan {
        ArtefactPlan {
            target: "qc".into(),
            input: None,
            needs: needs.iter().map(|s| s.to_string()).collect(),
            order_only: vec![],
            steps,
            gaps: vec![],
            absent: Vec::new(),
            missing_rule: false,
            side_effect_only: false,
            stdout_file: None,
            made_by: None,
            own_rule: None,
            by_pattern: None,
            always: false,
            phony: false,
            terminal: false,
            not_for: Vec::new(),
            made_with: Vec::new(),
            only_for: None,
            own_variables: Default::default(),
            not_written_as: Default::default(),
            stem_values: Vec::new(),
            recipe_variables: Default::default(),
            intermediate: false,
            branches: vec![],
        }
    }

    /// The predicate `run_target_recipe_inner` tells a roll-up by, which says of each
    /// member how it went. If the rule there changes, this must too.
    fn is_aggregate(a: &ArtefactPlan) -> bool {
        !a.needs.is_empty()
            && a.steps.iter().all(|s| {
                crate::odk::robot::prints_alone(s)
                    || matches!(s, Step::File(op) if matches!(op, recipe::FileOp::Print { .. }))
            })
    }

    /// EFO's `qc: sparql_test all_reports label_synonym_dup_check
    /// check_mondo_obsoletes` — prerequisites, no recipe of its own.
    #[test]
    fn a_bare_roll_up_is_an_aggregate() {
        assert!(is_aggregate(&target(
            &["sparql_test", "all_reports", "label_synonym_dup_check"],
            vec![]
        )));
    }

    /// A `test:` roll-up ends with `echo "Finished running all tests
    /// successfully."`, which ingest records as a `FileOp::Print`, so a roll-up may
    /// have steps.
    #[test]
    fn a_roll_up_whose_only_step_is_a_banner_is_still_an_aggregate() {
        let banner = Step::File(recipe::FileOp::Print {
            message: "Finished running all tests successfully.".into(),
            dst: None,
            append: false,
            newline: true,
        });
        assert!(is_aggregate(&target(&["reason_test", "sparql_test"], vec![banner])));
    }

    /// A target that does real work is NOT an aggregate: what it needs is what it is
    /// made from.
    #[test]
    fn a_target_with_real_steps_is_no_aggregate() {
        let work = Step::Op(Op::Relax { include_subclass_of: false });
        assert!(!is_aggregate(&target(&["a.owl"], vec![work])));
    }

    /// No prerequisites means nothing to roll up.
    #[test]
    fn a_leaf_target_is_not_an_aggregate() {
        assert!(!is_aggregate(&target(&[], vec![])));
    }
}

#[cfg(test)]
mod merged_import_iri_tests {
    use super::merged_import_iris;

    #[test]
    fn merged_import_iri_names_the_document_not_the_file() {
        let (iri, ver) = merged_import_iris(
            "http://purl.obolibrary.org/obo/efo.owl",
            "4.0.0",
            None,
            "src/ontology/imports/merged_import.owl.gz",
            "src/ontology",
        );
        assert_eq!(iri, "http://purl.obolibrary.org/obo/efo/imports/merged_import.owl");
        assert_eq!(ver, "http://purl.obolibrary.org/obo/efo/releases/4.0.0/imports/merged_import.owl");
        let (iri, _) = merged_import_iris(
            "http://purl.obolibrary.org/obo/efo.owl",
            "4.0.0",
            Some("http://www.ebi.ac.uk/efo/imports/merged_import.owl"),
            "src/ontology/imports/merged_import.owl.gz",
            "src/ontology",
        );
        assert_eq!(iri, "http://www.ebi.ac.uk/efo/imports/merged_import.owl");
        let (iri, _) = merged_import_iris("http://purl.obolibrary.org/obo/x.owl", "1", None, "imports/merged_import.owl", "");
        assert_eq!(iri, "http://purl.obolibrary.org/obo/x/imports/merged_import.owl");
    }
}

#[cfg(test)]
mod sequence_tests {
    use super::artefact_sequence;
    use crate::plan::{ArtefactPlan, Plan};

    fn target(name: &str, needs: &[&str]) -> ArtefactPlan {
        ArtefactPlan {
            target: name.to_string(),
            input: needs.first().map(|n| n.to_string()),
            needs: needs.iter().map(|n| n.to_string()).collect(),
            order_only: Vec::new(),
            steps: Vec::new(),
            gaps: Vec::new(),
            absent: Vec::new(),
            missing_rule: false,
            intermediate: false,
            side_effect_only: false,
            stdout_file: None,
            made_by: None,
            own_rule: None,
            by_pattern: None,
            always: false,
            phony: false,
            terminal: false,
            not_for: Vec::new(),
            made_with: Vec::new(),
            only_for: None,
            own_variables: Default::default(),
            not_written_as: Default::default(),
            stem_values: Vec::new(),
            recipe_variables: Default::default(),
            branches: Vec::new(),
        }
    }

    /// The sequence a build runs in follows from the goals and from what each
    /// target needs, in the order it lists them. The same targets listed in
    /// any other order build in the same sequence.
    #[test]
    fn the_sequence_follows_from_goals_and_needs_not_from_position() {
        let targets = vec![
            target("x.owl", &["x-full.owl"]),
            target("x-full.owl", &["tmp/pre.owl", "tmp/extra.owl"]),
            target("x-base.owl", &["tmp/pre.owl"]),
            target("x.obo", &["x.owl"]),
            // `tmp/x.ofn` is no artefact, and is made from one.
            target("x.json", &["tmp/x.ofn"]),
            // `zeta` lists `late` before `early`, so `late` is made first.
            target("zeta.owl", &["tmp/late.owl", "tmp/early.owl"]),
            target("tmp/pre.owl", &[]),
            target("tmp/extra.owl", &[]),
            target("tmp/early.owl", &[]),
            target("tmp/late.owl", &[]),
            // `tmp/pre.owl` is made by the target of that name, not by `pre.owl`,
            // which a need spelled from another directory would mean.
            target("pre.owl", &[]),
            // Reached by no goal: follows the goals, by name.
            target("unasked-b.owl", &[]),
            target("unasked-a.owl", &["tmp/early.owl"]),
        ];
        let goals: Vec<String> =
            ["x-base.owl", "x.json", "zeta.owl", "x.obo"].iter().map(|g| g.to_string()).collect();
        let expected = [
            "tmp/pre.owl",
            "x-base.owl",
            "tmp/extra.owl",
            "x-full.owl",
            "x.owl",
            "x.json",
            "tmp/late.owl",
            "tmp/early.owl",
            "zeta.owl",
            "x.obo",
            "pre.owl",
            "unasked-a.owl",
            "unasked-b.owl",
        ];
        let n = targets.len();
        // Every rotation of the list, forwards and reversed.
        for reversed in [false, true] {
            for shift in 0..n {
                let mut listed = targets.clone();
                listed.rotate_left(shift);
                if reversed {
                    listed.reverse();
                }
                let prerequisites = vec![target("tmp/x.ofn", &["x.owl"])];
                let plan = Plan { artefacts: listed, prerequisites, ..Plan::default() };
                assert_eq!(
                    artefact_sequence(&plan, &goals),
                    expected,
                    "listed from position {shift}{}",
                    if reversed { ", reversed" } else { "" }
                );
            }
        }
    }
}
