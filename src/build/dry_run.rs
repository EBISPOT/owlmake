//! `om make -n`: the build said and not done.
//!
//! The walk is the build's own. It asks of each target what a build asks — is it
//! there, is what it is made from newer, does the run keep it — and where a build
//! would carry out a recipe, this prints it and takes the target for made: from
//! then on it is there, and newer than anything on disk. So what is printed is what
//! a build would run, in the order it would run it, and there is no second account
//! of how a target is made for it to differ from.
//!
//! Nothing is written. A make that a recipe starts is started, to say what it would
//! do in its turn, and so is a command whose output a recipe's lines hold. Where
//! such a command cannot say, because what it reads is not made, it stands in the
//! line itself, as the shell writes one.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use anyhow::Result;

use super::*;
use crate::plan::command::{self, Recipe};
use crate::plan::ImportPlan;
use crate::spec::{DosdpPattern, DosdpSpec};

/// The files a run that builds nothing has taken for made, each with when: later
/// than any file on disk, and than whatever was made before it. And the folders that a line
/// it has printed makes, which are no targets: a rule for one of them is run all the same.
#[derive(Default)]
pub struct Pretended(Mutex<HashMap<PathBuf, SystemTime>>, Mutex<HashSet<PathBuf>>);

impl Pretended {
    fn make(&self, path: &Path) {
        let mut made = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let after_every_file = SystemTime::UNIX_EPOCH + Duration::from_secs(1 << 36);
        let when = after_every_file + Duration::from_secs(made.len() as u64 + 1);
        made.insert(plain(path), when);
    }

    /// Note the folders that `steps`, run in `dir`, make.
    fn note_folders(&self, dir: &Path, steps: &[Step]) {
        let mut noted = self.1.lock().unwrap_or_else(|e| e.into_inner());
        for step in Step::flattened(steps) {
            if let Step::File(recipe::FileOp::Mkdir { paths, .. }) = step {
                noted.extend(paths.iter().map(|path| plain(&dir.join(path))));
            }
        }
    }

    /// Whether a line the run has printed makes `folder`.
    fn has_said(&self, folder: &Path) -> bool {
        self.1.lock().unwrap_or_else(|e| e.into_inner()).contains(&plain(folder))
    }

    /// When the run took `path` for made, where it did.
    pub(crate) fn made(&self, path: &Path) -> Option<SystemTime> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(&plain(path)).copied()
    }
}

/// The date of a file the run takes as new: later than that of any other.
fn newest() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1 << 37)
}

/// `path` without the steps that lead nowhere: `src/ontology/../patterns/x` and
/// `./x` are two ways to write a path.
pub(super) fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.components().next_back(), Some(Component::Normal(_))) => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

impl Repo<'_> {
    /// Whether this run carries out what it comes to, as against saying it.
    pub(super) fn builds(&self) -> bool {
        self.dry_run.is_none()
    }

    fn pretended(&self, path: &Path) -> Option<SystemTime> {
        self.dry_run.and_then(|run| run.made(path)).or_else(|| self.is_assumed_new(path).then(newest))
    }

    /// Whether the run takes the file at `path` as new (`--assume-new`): it is then
    /// there, whatever is on disk, and newer than any other.
    pub(super) fn is_assumed_new(&self, path: &Path) -> bool {
        !self.assume_new.is_empty() && {
            let path = plain(path);
            self.assume_new.iter().any(|file| [&self.dir, &self.root].iter().any(|from| plain(&from.join(file)) == path))
        }
    }

    /// Whether there is anything at `path`, as this run stands.
    pub(super) fn there(&self, path: &Path) -> bool {
        self.pretended(path).is_some() || path.exists()
    }

    /// Whether there is a file at `path`, as this run stands.
    pub(super) fn is_file(&self, path: &Path) -> bool {
        self.pretended(path).is_some() || path.is_file()
    }

    /// When what is at `path` was last written, as this run stands, or the age the run goes by
    /// for it ([`Repo::keep_the_age_of`]).
    pub(super) fn modified(&self, path: &Path) -> Option<SystemTime> {
        self.folders
            .age_kept_of(path)
            .or_else(|| self.pretended(path))
            .or_else(|| std::fs::metadata(path).and_then(|m| m.modified()).ok())
    }

    /// The directory this run keeps its working files in, under `base`. A run that
    /// builds nothing has none, and is given a name nothing is made under.
    pub(super) fn work_dir(&self, base: &Path) -> std::io::Result<PathBuf> {
        if self.builds() { made_work_dir(base) } else { Ok(base.to_path_buf()) }
    }

    /// A stage of the build, which a run that builds nothing does not announce.
    pub(super) fn stage(&self, idx: usize, total: usize, head: &str, detail: &str) -> crate::progress::Stage {
        match self.builds() {
            true => crate::progress::Stage::start(idx, total, head, detail, None),
            false => crate::progress::Stage::unsaid(),
        }
    }

    /// What `file` holds, for a line that takes it: its text, or the command that
    /// reads it where this run would make the file first.
    pub(super) fn what_a_file_holds(&self, file: &str) -> String {
        let held = match self.pretended(&self.dir.join(file)) {
            Some(_) => None,
            None => crate::spec::read_as_text(&self.dir, file).ok(),
        };
        held.unwrap_or_else(|| command::printed_by(&format!("cat {file}")))
    }

    /// Take the target `target` for made, with the files its recipe makes beside it.
    fn pretend(&self, target: &str, out: &Path) {
        let Some(run) = self.dry_run else { return };
        run.make(&self.dir.join(target));
        run.make(out);
        for name in self.made_at_once_with(target).unwrap_or_default() {
            run.make(&self.dir.join(name));
        }
    }

    /// Take `file`, a path of the plan, for made.
    fn pretend_file(&self, file: &str) {
        self.pretend(file, &self.dir.join(file));
    }

    /// `path` as the build directory names it.
    fn named(&self, path: &Path) -> String {
        path.strip_prefix(&self.dir).unwrap_or(path).to_string_lossy().into_owned()
    }

    /// The ontology command as the build names it, and where the plan does not hold
    /// that name, by its own with the catalog every step finds its imports in.
    fn ontology_command(&self) -> String {
        let assigned = self.plan.assigned.get(crate::plan::LAUNCHER).and_then(|v| v.as_deref()).unwrap_or("").trim();
        match (self.var(crate::plan::LAUNCHER), assigned, &self.plan.catalog_file) {
            ("", "", None) => "robot".to_string(),
            ("", "", Some(catalog)) => format!("robot --catalog {}", command::word(catalog)),
            ("", launcher, _) | (launcher, ..) => launcher.to_string(),
        }
    }
}

/// Print one line of a recipe.
fn say(line: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}

fn say_all(recipe: &Recipe) {
    for line in command::lines(recipe) {
        say(&line.text);
    }
}

/// Print `lines`, those of the `steps` that make `target`, each make among them followed by
/// what it says that it would do.
fn say_with_its_makes(repo: &Repo, target: &str, steps: &[Step], lines: &[command::CommandLine]) -> Result<()> {
    // What the plan exports is made for the programs a recipe starts, and the
    // makes are the only ones started here.
    let _exports = match steps.iter().any(starts_a_make) {
        true => repo.exports_made(target, &super::exported_by(steps))?,
        false => None,
    };
    for line in lines {
        say(&line.text);
        if let Some(step) = line.step {
            start_its_makes(repo, step).with_context(|| format!("running target `{target}`"))?;
        }
    }
    if let Some(run) = repo.dry_run {
        run.note_folders(&repo.dir, steps);
    }
    Ok(())
}

/// Print the recipe of `a`, whose file goes to `out`, and take its target for made.
pub(super) fn say_recipe(repo: &Repo, a: &ArtefactPlan, out: &Path) -> Result<()> {
    repo.own_variables_hold(a)?;
    let given = repo.given_what_ran_before(a)?;
    let a = given.as_ref().unwrap_or(a);
    refuse_steps_without_a_version(repo, &a.target, &a.steps)?;
    let captured = steps_as_it_starts(repo, a)?;
    let bound = steps_with_files(repo, captured.as_deref().unwrap_or(&a.steps))?.or(captured);
    let steps = bound.as_deref().unwrap_or(&a.steps);
    let lines = lines_of(repo, a, steps);
    say_with_its_makes(repo, &a.target, steps, &lines)?;
    // A recipe that is nothing but makes started here makes what they do, and each has said
    // that it makes nothing.
    let only_makes = lines.iter().all(|line| line.step.is_some_and(is_a_make_started_here));
    if !repo.plan.is_phony(&a.target) && !(only_makes && !lines.is_empty()) {
        repo.pretend(&a.target, out);
        for target in made_by_the_same_recipe(repo, a) {
            repo.pretend(target, &repo.dir.join(target));
        }
    }
    Ok(())
}

/// The lines of the recipe of `a`, whose steps are `steps`.
fn lines_of<'a>(repo: &Repo, a: &'a ArtefactPlan, steps: &'a [Step]) -> Vec<command::CommandLine<'a>> {
    let writes_at_the_end = command::writes_at_the_end(a, steps, &|path| names_one_file(repo, path, &a.target));
    command::lines(&Recipe {
        target: &a.target,
        input: a.input.as_deref(),
        steps,
        writes_at_the_end,
        printed_to: a.stdout_file.as_deref(),
        launcher: &repo.ontology_command(),
    })
}

/// The other targets the recipe of `a` makes, where it is a pattern rule's and theirs
/// too: a pattern rule of several names has one recipe that makes them all
/// (`subsets/%-view.owl subsets/%-tags.ofn: cl-full.owl`), and a build finds the
/// others made once it has run for one of them. A rule that names several targets
/// has a recipe for each, whatever each writes.
fn made_by_the_same_recipe<'a>(repo: &'a Repo, a: &'a ArtefactPlan) -> Vec<&'a str> {
    let of_a_pattern = |target: &str| !crate::plan::stems::fits(&repo.plan.pattern_targets, target).is_empty();
    if !of_a_pattern(&a.target) {
        return Vec::new();
    }
    let text = |a: &'a ArtefactPlan| -> Vec<String> { lines_of(repo, a, &a.steps).into_iter().map(|l| l.text).collect() };
    let own = text(a);
    mirror_writes(&a.steps)
        .iter()
        .filter_map(|path| repo.target(path))
        .filter(|other| other.target != a.target && of_a_pattern(&other.target) && text(other) == own)
        .map(|other| other.target.as_str())
        .collect()
}

/// Whether `step` is a make that a run which carries out nothing starts all the same, to say
/// what it would do in its turn.
fn is_a_make_started_here(step: &Step) -> bool {
    matches!(step, Step::OwlmakeCli { name, not_started_in_dry_run: false, .. } if is_sub_make(name))
}

/// Whether `step` starts a make: it is one, or holds one.
fn starts_a_make(step: &Step) -> bool {
    match step {
        Step::OwlmakeCli { .. } => is_a_make_started_here(step),
        Step::Shell { command, not_started_in_dry_run, .. } => !not_started_in_dry_run && !crate::odk::robot::makes_in(command).is_empty(),
        Step::OrElse { steps, command, .. } => steps.iter().any(starts_a_make) || !crate::odk::robot::makes_in(command).is_empty(),
        Step::MayFail(steps) => steps.iter().any(starts_a_make),
        Step::Branch { then_steps, else_steps, .. } => then_steps.iter().chain(else_steps).any(starts_a_make),
        _ => false,
    }
}

/// Start the makes of `step`, which a recipe would. Each is given `-n` by the one
/// that starts it, and says what it would do.
///
/// One in a line that a shell runs is not started: whatever else the line does would
/// be done with it. The run says so, since what that make would do is not among what
/// it prints.
fn start_its_makes(repo: &Repo, step: &Step) -> Result<()> {
    if !starts_a_make(step) {
        return Ok(());
    }
    let not_started = |line: &str| {
        for make in crate::odk::robot::makes_in(line) {
            status!(
                "make: what `make {make}` would do is not printed: it is part of a line a shell runs, and this run \
                 runs none"
            );
        }
    };
    match step {
        Step::OwlmakeCli { .. } => run_shell_step(repo, step),
        Step::Shell { command, not_started_in_dry_run, .. } => {
            if !not_started_in_dry_run {
                not_started(command);
            }
            Ok(())
        }
        // A failure that is not the recipe's is said on standard error, and no more
        // comes of it.
        Step::MayFail(steps) => {
            let _ = steps.iter().try_for_each(|s| start_its_makes(repo, s));
            Ok(())
        }
        Step::OrElse { steps, command, .. } => {
            let _ = steps.iter().try_for_each(|s| start_its_makes(repo, s));
            not_started(command);
            Ok(())
        }
        Step::Branch { condition, then_steps, else_steps } => {
            let body = if eval_condition(repo, condition)? { then_steps } else { else_steps };
            body.iter().try_for_each(|s| start_its_makes(repo, s))
        }
        _ => Ok(()),
    }
}

/// Print how the mirror of `imp` is made at `dest`: by its recorded steps, which
/// leave it where they stage it or in its place, or by the download it is.
pub(super) fn say_mirror(repo: &Repo, imp: &ImportPlan, dest: &Path) -> Result<()> {
    say_mirror_folder(repo, imp);
    let mirror = mirror_file(repo.plan, imp);
    if imp.mirror_steps.is_empty() {
        say(&format!("curl {} -o {}", command::word(&imp.source), command::word(&mirror)));
        repo.pretend(&mirror, dest);
        return Ok(());
    }
    // Asked for `mirror-<id>` before, the run has said the steps.
    let name = mirror_name(&imp.id);
    let said = memo_has(repo, &name) && repo.target(&name).is_none();
    if said || say_mirror_steps(repo, imp, dest)? {
        let (from, to) = (command::word(&repo.named(&staged_mirror(repo, &imp.id))), command::word(&mirror));
        say(&format!("if ! cmp -s {from} {to}; then cp {from} {to}; fi"));
    }
    repo.pretend(&mirror, dest);
    Ok(())
}

/// Print the recorded steps of the mirror of `imp`, which is to be at `dest`, and say
/// whether they leave it where they stage it, for the caller to put in place.
pub(super) fn say_mirror_steps(repo: &Repo, imp: &ImportPlan, dest: &Path) -> Result<bool> {
    let mirror = mirror_file(repo.plan, imp);
    refuse_steps_without_a_version(repo, &mirror, &imp.mirror_steps)?;
    let mut stages = false;
    for recipe in crate::plan::step::recipes_of_a_mirror(&imp.mirror_steps) {
        stages |= say_mirror_recipe(repo, imp, &steps_of_an_engine(repo, &mirror, recipe)?, dest)?;
    }
    Ok(stages)
}

/// Print the `steps` of one recipe of the mirror of `imp`, as [`say_mirror_steps`] does.
fn say_mirror_recipe(repo: &Repo, imp: &ImportPlan, steps: &[Step], dest: &Path) -> Result<bool> {
    let staged = staged_mirror(repo, &imp.id);
    let stage = repo.named(&staged);
    // The ontology the steps work on, where none of them names it, is the last file
    // they fetch before the first of them that does, or else what the import's
    // address answers with ([`run_mirror_pipeline`]).
    let first = steps.iter().position(works_on_model).unwrap_or(steps.len());
    let fetched = steps[..first].iter().flat_map(fetches).filter_map(|op| match op {
        recipe::FileOp::Fetch { dst, .. } => Some(dst.as_str()),
        _ => None,
    });
    let opening = steps[first..].iter().find(|s| !matches!(s, Step::Op(Op::Prefixes { .. })));
    let opens_its_own = matches!(opening, Some(Step::Op(op)) if opens_an_ontology(op));
    let input = fetched.last().or(Some(imp.source.as_str()).filter(|from| *from != "<custom mirror script>"));
    let writes = mirror_writes(steps);
    let written = |file: &Path| writes.iter().any(|w| plain(&repo.dir.join(w)) == plain(file));
    let writes_at_the_end = threads_a_model(steps) && !written(&staged) && !written(dest);
    let launcher = repo.ontology_command();
    let lines = command::lines(&Recipe {
        target: &stage,
        input: input.filter(|_| !opens_its_own),
        steps,
        writes_at_the_end,
        printed_to: None,
        launcher: &launcher,
    });
    say_with_its_makes(repo, &mirror_file(repo.plan, imp), steps, &lines)?;
    let stages = writes_at_the_end || (written(&staged) && !written(dest));
    if stages {
        repo.pretend(&stage, &staged);
    }
    Ok(stages)
}

/// Print that a build would make the folder of the mirrors before it makes the mirror
/// of `imp`, where there is none and no line before it or step of the mirror's own makes it.
fn say_mirror_folder(repo: &Repo, imp: &ImportPlan) {
    let folder = &mirror_dir(repo);
    let Some(run) = repo.dry_run.filter(|_| !repo.there(folder)) else { return };
    run.make(folder);
    let makes_it = |step: &Step| match step {
        Step::File(recipe::FileOp::Mkdir { paths, .. }) => {
            paths.iter().any(|path| plain(&repo.dir.join(path)) == plain(folder))
        }
        _ => false,
    };
    if run.has_said(folder) || Step::flattened(&imp.mirror_steps).any(makes_it) {
        return;
    }
    say(&format!("mkdir -p {}", command::word(&plain(Path::new(&repo.named(folder))).to_string_lossy())));
}

/// The `remove` of the classes the merged import never brings in, where the build names any.
fn excluded(plan: &Plan) -> Option<Step> {
    let selects: Vec<String> =
        plan.exclude_iri_patterns.iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    (!selects.is_empty()).then(|| Step::Op(Op::Remove(SelectionSpec { selects, ..Default::default() })))
}

/// Print how the module of `imp` is made from its mirror at `mirror`.
pub(super) fn say_import_module(repo: &Repo, imp: &ImportPlan, mirror: &Path) -> Result<()> {
    let captured = steps_with_captures(repo, &imp.output, &imp.steps, &mut Default::default())?;
    let bound = steps_with_files(repo, captured.as_deref().unwrap_or(&imp.steps))?.or(captured);
    let steps: Vec<Step> = bound.unwrap_or_else(|| imp.steps.clone());
    let (launcher, mirror) = (repo.ontology_command(), repo.named(mirror));
    let lines = command::lines(&Recipe {
        target: &imp.output,
        input: Some(&mirror),
        steps: &steps,
        writes_at_the_end: crate::plan::made::closing_write_follows(&steps, &|path| {
            names_one_file(repo, path, &imp.output)
        }),
        printed_to: None,
        launcher: &launcher,
    });
    say_with_its_makes(repo, &imp.output, &steps, &lines)?;
    // A stage file that a step of the module's own removes has been said to go.
    let removed_by = |step: &Step, file: &str| match step {
        Step::File(recipe::FileOp::Remove { paths, .. }) => paths.iter().any(|path| same_path(path, file)),
        _ => false,
    };
    let staged: Vec<&String> = steps
        .iter()
        .enumerate()
        .filter_map(|(at, step)| match step {
            Step::Op(Op::Write { path }) => Some((at, path)),
            _ => None,
        })
        .filter(|(_, path)| repo.plan.transient_targets.iter().any(|t| same_path(t, path)))
        .filter(|(at, path)| !Step::flattened(&steps[*at..]).any(|step| removed_by(step, path)))
        .map(|(_, path)| path)
        .collect();
    say_removed(&staged);
    repo.pretend(&imp.output, &repo.dir.join(&imp.output));
    Ok(())
}

/// Print how the one module every import of the build is in is made: the mirrors
/// merged, the module of the seed cut from them, and what is not kept taken out of
/// it. The seed is every term list of the imports and every name the edit file and
/// what it is merged with use.
pub(super) fn say_merged_import(
    repo: &Repo,
    plan: &Plan,
    products: &[crate::odk::ImportProduct],
    refresh_mirrors: bool,
) -> Result<()> {
    let (inputs, term_files) = merged_import_inputs(repo, plan, products, refresh_mirrors)?;
    let inputs: Vec<String> = inputs.iter().map(|input| repo.named(input)).collect();
    let merged = merged_import_of(plan);
    let dir_rel = repo.dir.strip_prefix(&repo.root).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let (iri, version_iri) =
        merged_import_iris(&plan.ontology_iri, &plan.version, plan.merged_import_iri.as_deref(), merged, &dir_rel);
    let mut steps = vec![
        Step::Op(Op::plain_merge(inputs)),
        Step::Op(Op::Extract {
            method: "BOT".to_string(),
            terms: Vec::new(),
            term_files,
            copy_ontology_annotations: false,
            individuals: plan.slme_individuals.clone(),
            branch_from_terms: Vec::new(),
            branch_from_term_files: Vec::new(),
            lower_terms: Vec::new(),
            lower_term_files: Vec::new(),
            upper_terms: Vec::new(),
            upper_term_files: Vec::new(),
            intermediates: None,
            force: false,
            exclude_imports: false,
            annotate_with_source: false,
            sources: None,
            output_iri: None,
        }),
    ];
    steps.extend(excluded(plan));
    steps.extend([
        Step::Op(Op::Normalize {
            base_iris: Vec::new(),
            merge_axioms: false,
            subset_decls: true,
            synonym_decls: true,
            add_source: false,
        }),
        Step::Op(Op::Repair {
            invalid_references: false,
            merge_axiom_annotations: true,
            annotation_properties: Vec::new(),
            annotation_properties_file: None,
            output_iri: None,
        }),
        Step::Op(Op::Annotate(crate::plan::step::AnnotateSpec {
            ontology_iri: Some(iri),
            version_iri: Some(version_iri),
            annotations: vec![("owl:versionInfo".to_string(), plan.version.clone())],
            ..Default::default()
        })),
        Step::Op(Op::Convert { format: Some("ofn".to_string()), clean_obo: None, output: None, check: None }),
    ]);
    say_all(&Recipe {
        target: merged,
        input: None,
        steps: &steps,
        writes_at_the_end: false,
        printed_to: None,
        launcher: &repo.ontology_command(),
    });
    repo.pretend(merged, &repo.dir.join(merged));
    Ok(())
}

/// Print how the modules of `batch`, the patterns whose tables are in one folder, are
/// made. Those made in the same way are one command's.
pub(super) fn say_modules(repo: &Repo, batch: &[&DosdpPattern]) -> Result<()> {
    // A table without a template stops a build before it makes any module. A dry run cannot
    // tell whether a step ahead of this one would write the template, so it says so and goes on.
    for pattern in batch.iter().filter(|p| !repo.there(&repo.dir.join(&p.template))) {
        status!("make: `{}` is not there: a build stops here unless a step before this one writes it", pattern.template);
    }
    let options = |p: &DosdpPattern| -> Vec<String> {
        let mut options = Vec::new();
        options.extend(repo.plan.catalog_file.as_ref().map(|c| format!("--catalog={c}")));
        options.push(format!("--infile={}/", folder(&p.data)));
        options.push(format!("--template={}", folder(&p.template)));
        options.extend(p.ontology.as_ref().map(|o| format!("--ontology={o}")));
        if p.obo_prefixes {
            options.push("--obo-prefixes=true".to_string());
        }
        options.extend(p.prefixes.as_ref().map(|f| format!("--prefixes={f}")));
        options.extend(p.restrict_axioms.as_ref().map(|v| format!("--restrict-axioms-to={v}")));
        options.extend(p.restrict_axioms_column.as_ref().map(|v| format!("--restrict-axioms-column={v}")));
        if p.add_axiom_source_annotation {
            options.push("--add-axiom-source-annotation=true".to_string());
        }
        options.extend(
            p.axiom_source_annotation_property.as_ref().map(|v| format!("--axiom-source-annotation-property={v}")),
        );
        if p.generate_defined_class {
            options.push("--generate-defined-class=true".to_string());
        }
        options.push(format!("--outfile={}", folder(&p.data)));
        options
    };
    let mut commands: Vec<(Vec<String>, Vec<&str>)> = Vec::new();
    for pattern in batch {
        let options = options(pattern);
        match commands.last_mut().filter(|(same, _)| *same == options) {
            Some((_, names)) => names.push(&pattern.name),
            None => commands.push((options, vec![&pattern.name])),
        }
    }
    for (options, names) in commands {
        let options: Vec<String> = options.iter().map(|o| command::word(o)).collect();
        let names = command::word(&names.join(" "));
        say(&format!("dosdp-tools generate {} --batch-patterns={names}", options.join(" ")));
    }
    for pattern in batch {
        repo.pretend_file(&patterns::beside_table(pattern, "ofn"));
    }
    Ok(())
}

/// The folder `file` is in, as a command names it.
fn folder(file: &str) -> String {
    match Path::new(file).parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_string_lossy().into_owned(),
        _ => ".".to_string(),
    }
}

/// Print how the definitions are merged from `modules`.
pub(super) fn say_definitions(repo: &Repo, dosdp: &DosdpSpec, modules: &[String]) -> Result<()> {
    let merged = modules.iter().chain(&dosdp.merged_with).cloned().collect();
    let steps: Vec<Step> = std::iter::once(Step::Op(Op::plain_merge(merged)))
        .chain(dosdp.steps.iter().cloned().map(crate::spec::StepSpec::into_step))
        .collect();
    let steps = &steps_of_an_engine(repo, &dosdp.output, &steps)?;
    let out = repo.dir.join(&dosdp.output);
    let stage = staged_writes(steps).into_iter().find(|w| plain(&repo.dir.join(w)) != plain(&out));
    say_all(&Recipe {
        target: &dosdp.output,
        input: None,
        steps,
        writes_at_the_end: stage.is_none()
            && crate::plan::made::closing_write_follows(steps, &|path| names_one_file(repo, path, &dosdp.output)),
        printed_to: None,
        launcher: &repo.ontology_command(),
    });
    if let Some(stage) = stage {
        say(&format!("mv {} {}", command::word(&stage), command::word(&dosdp.output)));
    }
    repo.pretend_file(&dosdp.output);
    Ok(())
}

/// Print how `target`, the ontology of every pattern template, is made.
pub(super) fn say_prototype(repo: &Repo, dosdp: &DosdpSpec, target: &str) {
    let template = dosdp.templates.first().or(dosdp.patterns.first().map(|p| &p.template));
    let beside_the_definitions = || Path::new(target).with_file_name("dosdp-patterns").to_string_lossy().into_owned();
    let templates = template.map_or_else(beside_the_definitions, |t| folder(t));
    say(&format!(
        "dosdp-tools prototype --obo-prefixes=true --template={} --outfile={}",
        command::word(&templates),
        command::word(target)
    ));
    repo.pretend_file(target);
}

/// Print how `target`, the term file beside the table of `pattern`, is made.
pub(super) fn say_terms(repo: &Repo, pattern: &DosdpPattern, target: &str) {
    say(&format!(
        "dosdp-tools terms --infile={} --template={} --obo-prefixes=true --outfile={}",
        command::word(&pattern.data),
        command::word(&pattern.template),
        command::word(target)
    ));
    repo.pretend_file(target);
}

/// Print how `target` is made of what the query in the file `query` finds in the
/// ontology `file`.
pub(super) fn say_terms_found(repo: &Repo, file: &str, query: &str, target: &str) {
    let query = Step::Op(Op::Query {
        updates: Vec::new(),
        selects: vec![(query.to_string(), target.to_string())],
        constructs: Vec::new(),
        queries: Vec::new(),
        output_dir: None,
        format: Some("csv".to_string()),
        use_graphs: true,
        tdb: false,
    });
    say_all(&Recipe {
        target: "",
        input: Some(file),
        steps: std::slice::from_ref(&query),
        writes_at_the_end: false,
        printed_to: None,
        launcher: &repo.ontology_command(),
    });
    repo.pretend_file(target);
}

/// Print how `target`, every term of the patterns, is made of the `lists` it is
/// sorted from.
pub(super) fn say_all_terms(repo: &Repo, lists: &[String], target: &str) {
    let lists: Vec<String> = lists.iter().map(|list| command::word(list)).collect();
    say(&format!("cat {} | sort | uniq > {}", lists.join(" "), command::word(target)));
    repo.pretend_file(target);
}

/// Print that a build would remove `files`, which it made on its way to something
/// else.
pub(super) fn say_removed(files: &[&String]) {
    if !files.is_empty() {
        say(&format!("rm {}", files.iter().map(|f| command::word(f)).collect::<Vec<_>>().join(" ")));
    }
}
