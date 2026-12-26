//! Gap derivation: the one place that decides what a plan cannot build.
//!
//! A gap is a REFUSAL — [`crate::plan::Plan::blocking_gaps`] stops the build with
//! it — so it is derived rather than serialized: a refusal recorded in a file is
//! one a hand edit can delete. Deriving it, though, has to be possible from the
//! plan ALONE: "is there a rule for this path" is answered by the plan's own
//! target set, so loading a plan file never has to look outside it.
//!
//! These functions take a directory and plan data, and nothing else. Both the
//! planner and the loader call them, so the two paths cannot drift.

use std::collections::HashSet;
use std::path::Path;

use crate::build::recipe::FileOp;
use crate::plan::made::FileUse;
use crate::plan::step::Op;
use crate::plan::{ArtefactPlan, ImportPlan, Step};

/// The recipes of a plan, asked which files they may leave beside their targets.
///
/// A file no rule makes may still be there by the time a target needs it: a
/// recipe that runs before writes it on the way to its own target. So such a file
/// is a gap only where no recipe could write it, and is asked for when the turn
/// of the target that needs it comes.
pub struct Recipes {
    by_target: Vec<(String, Vec<Step>)>,
}

impl Recipes {
    /// The recipes of `targets`: what each is built by as the plan states it, and
    /// by each of its branches, since which of them runs is for a run to say.
    pub fn of<'a>(targets: impl Iterator<Item = &'a ArtefactPlan>) -> Recipes {
        let by_target = targets
            .flat_map(|a| std::iter::once(&a.steps).chain(a.branches.iter().map(|b| &b.steps)).map(move |s| (a, s)))
            .filter(|(_, steps)| !steps.is_empty())
            .map(|(a, steps)| (a.target.clone(), steps.clone()))
            .collect();
        Recipes { by_target }
    }

    /// Whether the recipe of a target other than `needing` may write `file`: a
    /// step names it as a file it writes, a command line is given its name or
    /// runs a program that writes what it likes.
    fn may_write(&self, file: &str, needing: Option<&str>) -> bool {
        self.by_target
            .iter()
            .filter(|(target, _)| Some(target.as_str()) != needing)
            .any(|(_, steps)| steps.iter().any(|s| may_write(s, file)))
    }
}

/// Whether `step`, or a step it holds, names `file` as one it writes.
pub(crate) fn names_as_written(step: &Step, file: &str) -> bool {
    match step {
        Step::Branch { then_steps, else_steps, .. } => {
            then_steps.iter().chain(else_steps).any(|s| names_as_written(s, file))
        }
        Step::MayFail(steps) => steps.iter().any(|s| names_as_written(s, file)),
        Step::OrElse { steps, command, .. } => {
            steps.iter().any(|s| names_as_written(s, file))
                || names_as_written(&crate::odk::robot::answering_step(command), file)
        }
        step => {
            FileUse::of(step, &|f| f == file).writes
                || step_outputs(std::slice::from_ref(step)).contains(file)
                || crate::build::step_built_paths(std::slice::from_ref(step)).iter().any(|f| f == file)
        }
    }
}

/// Whether `step` may write `file`.
pub(crate) fn may_write(step: &Step, file: &str) -> bool {
    match step {
        Step::Capture { commands } => commands.iter().any(|c| !c.requires.is_empty()),
        Step::Branch { then_steps, else_steps, .. } => then_steps.iter().chain(else_steps).any(|s| may_write(s, file)),
        Step::MayFail(steps) => steps.iter().any(|s| may_write(s, file)),
        Step::OrElse { steps, command, requires } => {
            !requires.is_empty()
                || steps.iter().any(|s| may_write(s, file))
                || may_write(&crate::odk::robot::answering_step(command), file)
        }
        Step::Shell { command, requires } if !requires.is_empty() || runs_a_script(command) => true,
        // A copy into a folder leaves a file of its source's name there.
        Step::File(FileOp::Copy { dst, .. } | FileOp::Move { dst, .. })
            if dst == "." || file.strip_prefix(dst.trim_end_matches('/')).is_some_and(|f| f.starts_with('/')) =>
        {
            true
        }
        step => names_as_written(step, file),
    }
}

/// Whether a command line runs an interpreter, whose script writes what it likes.
fn runs_a_script(command: &str) -> bool {
    command.split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '`')).any(|word| {
        let program = word.rsplit('/').next().unwrap_or(word);
        matches!(program, "perl" | "sh" | "bash" | "awk" | "gawk" | "xargs" | "split") || program.starts_with("python")
    })
}

/// Term files a step needs that are neither on disk nor produced by a planned
/// target, and that none of the plan's `recipes` could write.
///
/// `planned` is the plan's own answer to "is there a rule for this" — the only
/// answer there is, since the executor consults nothing outside the plan.
pub fn term_file_gaps(dir: &Path, steps: &[Step], planned: &HashSet<String>, recipes: &Recipes) -> Vec<String> {
    let mut gaps = Vec::new();
    // A rule can PRODUCE its own term file: HPO's `test.owl` opens with a
    // `query … --query hp_terms.sparql tmp/ontologyterms-test.txt` and then
    // filters over it in the same chain. Treating that as a missing dependency
    // refuses the whole target, and with it `test_obo` — the side-effect write
    // that produces the published `hp.obo`.
    let produced = step_outputs(steps);
    for tf in step_term_files(steps) {
        let there = dir.join(&tf).exists() || planned.contains(&tf) || produced.contains(&tf);
        if !there && !recipes.may_write(&tf, None) {
            gaps.push(format!(
                "requires term file `{tf}`, which is absent and has no rule to build"
            ));
        }
    }
    gaps
}

/// Paths a rule's own steps WRITE — a query's per-query output, a convert's
/// `output`, a file op's destination — so a later step in the same rule may
/// depend on one without it being an external prerequisite.
pub fn step_outputs(steps: &[Step]) -> HashSet<String> {
    let mut out = HashSet::new();
    fn walk(steps: &[Step], out: &mut HashSet<String>) {
        for s in Step::flattened(steps) {
            if let Step::Branch { then_steps, else_steps, .. } = s {
                walk(then_steps, out);
                walk(else_steps, out);
                continue;
            }
            let op = match s {
                Step::Op(op) | Step::Partial { op, .. } => op,
                _ => continue,
            };
            match op {
                Op::Query { .. } => out.extend(op.query_outputs().into_iter().filter(|o| !o.is_empty())),
                Op::Convert { output: Some(o), .. } => {
                    out.insert(o.clone());
                }
                _ => {}
            }
        }
    }
    walk(steps, &mut out);
    out
}

/// The term files remove / filter / materialize steps read — a remove's or
/// filter's include and exclude lists too — and the annotation-property file a
/// repair step reads, including inside a conditional branch (which
/// `Step::gaps` also descends).
pub fn step_term_files(steps: &[Step]) -> Vec<String> {
    let mut out = Vec::new();
    collect_term_files(steps, &mut out);
    out
}

fn collect_term_files(steps: &[Step], out: &mut Vec<String>) {
    for s in Step::flattened(steps) {
        match s {
            Step::Branch { then_steps, else_steps, .. } => {
                collect_term_files(then_steps, out);
                collect_term_files(else_steps, out);
                continue;
            }
            _ => {}
        }
        let op = match s {
            Step::Op(op) | Step::Partial { op, .. } => op,
            _ => continue,
        };
        match op {
            Op::Remove(spec) | Op::Filter(spec) => out.extend(spec.files().cloned()),
            Op::Materialize { term_files, .. } => out.extend(term_files.clone()),
            Op::Repair { annotation_properties_file: Some(f), .. } => out.push(f.clone()),
            _ => {}
        }
    }
}

/// Prerequisites a target needs that are neither on disk nor buildable by any
/// planned target, and that the recipe of no other target could write.
///
/// make refuses these with "No rule to make target", and so does owlmake. Left
/// for the steps to consume, the failure surfaces from inside whatever the recipe
/// shells out to: EFO's `check_mondo_obsoletes` needs `mirror/mondo.owl` and its
/// Makefile has no rule for it, so the build dies in a Python traceback rather
/// than naming the missing file.
/// Every file some planned recipe WRITES, besides its own target.
///
/// A prerequisite with no rule of its own is a gap only if nothing builds it —
/// and a phony's recipe builds files. MONDO's ten QC reports are written by
/// `fix-report-%`, whose target is the phony `fix-report-basic-report` and whose
/// recipe is `../utils/tidy-sparql-output.pl reports/$*.tmp.tsv > reports/$*.tsv`,
/// so `reports/basic-report.tsv` is named by no rule and produced by one. Read as
/// a gap, `all_artefacts` refuses to run at all — and only sometimes, depending on
/// whether the plan happened to be generated before or after the reports were
/// written, which is worse than either answer.
pub fn recipe_outputs(steps: &[crate::plan::step::Step]) -> Vec<String> {
    use crate::build::recipe::FileOp;
    use crate::plan::step::Step;
    let mut out = Vec::new();
    for step in Step::flattened(steps) {
        match step {
            Step::Shell { command, .. } => out.extend(redirect_targets(command)),
            Step::OrElse { command, .. } => {
                out.extend(recipe_outputs(&[crate::odk::robot::answering_step(command)]));
            }
            Step::File(FileOp::Move { dst, .. } | FileOp::Copy { dst, .. }) => out.push(dst.clone()),
            Step::File(FileOp::Print { dst: Some(dst), .. }) => out.push(dst.clone()),
            _ => {}
        }
    }
    out
}

/// The `> FILE` / `>> FILE` destinations in a command line, outside quotes.
fn redirect_targets(command: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = command.as_bytes();
    let (mut i, mut quote) = (0usize, 0u8);
    while i < bytes.len() {
        let c = bytes[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
            i += 1;
            continue;
        }
        match c {
            b'\'' | b'"' => quote = c,
            b'>' => {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] == b'>' {
                    j += 1;
                }
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let start = j;
                while j < bytes.len() && !bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j > start {
                    out.push(command[start..j].trim_matches(['"', '\'']).to_string());
                }
                i = j;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

pub fn prerequisite_gaps(
    dir: &Path,
    target: &str,
    needs: &[String],
    planned: &HashSet<String>,
    phony: &HashSet<String>,
    products: &[String],
    recipes: &Recipes,
) -> Vec<String> {
    let mut gaps = Vec::new();
    // An import product is built by its own recorded pipeline, so a prerequisite
    // naming its module is not a gap even when no rule of its own names the file.
    // Spelled either repo-relative or from the ontology directory, as the
    // executor matches them.
    let is_product = |n: &str| {
        products.iter().any(|o| o == n || Path::new(o).ends_with(n) || Path::new(n).ends_with(o))
    };
    for n in needs {
        if is_product(n) {
            continue;
        }
        // Plugin-JAR targets are deliberately not planned: owlmake implements
        // those plugin commands natively, so there are no JARs to fetch.
        if n == "all_robot_plugins" || n.ends_with(".jar") {
            continue;
        }
        // A `.PHONY` prerequisite names no file: it declares "this rule is always
        // out of date". UBERON forces a re-fetch of its three mapping sets by
        // giving each one a phony `.FORCE` prerequisite, so reading `.FORCE` as a
        // missing input would report all three release assets as uncovered.
        if phony.contains(n) {
            continue;
        }
        // A data asset owlmake serves from its own bytes is not a missing input.
        // The path is the reference image's, so it never exists here, and the
        // bytes arrive when the recipe runs — which is after this gate.
        if crate::build::recipe::is_served_image_asset(n) {
            continue;
        }
        if !planned.contains(n) && !dir.join(n).exists() && !recipes.may_write(n, Some(target)) {
            gaps.push(absent_prerequisite(n));
        }
    }
    gaps
}

/// What is said of a target that needs `name`, which is not there and which
/// nothing makes.
pub(crate) fn absent_prerequisite(name: &str) -> String {
    format!("needs `{name}`, which is absent and has no rule to build")
}

/// The steps owlmake cannot perform that this checkout has to make
/// `components` by: those of each component that is not there, and of what it is
/// made from that is not there either.
///
/// A component that is there is merged as it stands. One that is there and out
/// of date is made again, which only the run finds out, and the step it comes to
/// then fails by name.
pub fn component_gaps<'a>(dir: &Path, components: &[&str], target: &dyn Fn(&str) -> Option<&'a ArtefactPlan>) -> Vec<String> {
    let mut gaps = Vec::new();
    for component in components {
        let mut to_make = vec![component.to_string()];
        let mut at = 0;
        while let Some(name) = to_make.get(at).cloned() {
            at += 1;
            if dir.join(&name).exists() {
                continue;
            }
            let Some(target) = target(&name) else { continue };
            for gap in target.steps.iter().flat_map(Step::gaps) {
                let gap = format!("component {component}: {gap}");
                if !gaps.contains(&gap) {
                    gaps.push(gap);
                }
            }
            for need in &target.needs {
                if !to_make.contains(need) {
                    to_make.push(need.clone());
                }
            }
        }
    }
    gaps
}

/// Gaps that block building one import module, and whether its output is already
/// on disk.
///
/// A module is cut from its mirror, `<mirror_dir>/<id>.owl`, and a mirror nothing
/// makes is a file the repository holds, as any prerequisite with no rule is:
/// it is a gap only where it is absent.
pub fn import_state(dir: &Path, mirror_dir: &str, imp: &ImportPlan, merged_cached: bool) -> (bool, Vec<String>) {
    let mirror = format!("{mirror_dir}/{}.owl", imp.id);
    if imp.is_mirror_only() {
        // Nothing but the mirror itself to be on disk, and its steps say how to
        // make it.
        return (dir.join(mirror).exists(), Vec::new());
    }
    let cached = dir.join(&imp.output).exists() || merged_cached;
    let mut gaps = Vec::new();
    if imp.has_no_mirror_rule() && !cached && !dir.join(&mirror).exists() {
        gaps.push(format!(
            "no `{}`, and nothing to make it from: `{mirror}` is absent and has no rule to build",
            imp.output
        ));
    }
    (cached, gaps)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A component is a gap where this checkout has to make it by a step
    /// owlmake cannot perform: while it is not there, by its own steps and by
    /// those of what it is made from that is not there either.
    #[test]
    fn a_component_is_a_gap_only_where_it_has_to_be_made() {
        let dir = std::env::temp_dir().join(format!("owlmake_component_gaps_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("components")).unwrap();
        let target = |name: &str, needs: &[&str], command: &str| ArtefactPlan {
            target: name.into(),
            input: None,
            needs: needs.iter().map(|n| n.to_string()).collect(),
            order_only: vec![],
            steps: vec![Step::UnsupportedSubcommand(command.into())],
            gaps: vec![],
            missing_rule: false,
            side_effect_only: false,
            stdout_file: None,
            made_by: None,
            own_rule: None,
            intermediate: false,
            branches: vec![],
            always: false,
            terminal: false,
            own_variables: Default::default(),
            recipe_variables: Default::default(),
            by_pattern: None,
        };
        let targets = [target("components/a.owl", &["a.tsv", "edit.owl"], "make-a"), target("a.tsv", &[], "make-tsv")];
        let gaps = || {
            let found = |name: &str| targets.iter().find(|t| t.target == name);
            component_gaps(&dir, &["components/a.owl", "components/b.owl"], &found)
        };
        let gap = |command: &str| format!("component components/a.owl: unsupported ontology subcommand `{command}`");
        assert_eq!(gaps(), [gap("make-a"), gap("make-tsv")]);
        std::fs::write(dir.join("a.tsv"), "").unwrap();
        assert_eq!(gaps(), [gap("make-a")]);
        std::fs::remove_file(dir.join("a.tsv")).unwrap();
        std::fs::write(dir.join("components/a.owl"), "").unwrap();
        assert!(gaps().is_empty(), "{:?}", gaps());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A module cut from a custom mirror is no gap when the plan records the
    /// mirror's recipe, whatever is on disk: the build fetches the mirror and
    /// cuts the module. EFO's MONDO module is made so, from a mirror its rule
    /// fetches by `curl`, and the module is not committed. With no recipe
    /// recorded the mirror is a file the repository holds, in the directory the
    /// configuration names, and is a gap only where it is not there.
    #[test]
    fn a_custom_mirror_with_its_recipe_is_no_gap() {
        use crate::build::recipe::FileOp;
        let mut imp = ImportPlan {
            id: "mondo".into(),
            source: "<custom mirror script>".into(),
            output: "imports/mondo_import.owl".into(),
            steps: vec![],
            cached: false,
            gaps: vec![],
            product: None,
            mirror_steps: vec![Step::File(FileOp::Fetch {
                url: "{file:mondo_mirror_version.txt}".into(),
                dst: "mirror/mondo.owl".into(),
                coding: crate::io::Coding::AsSent,
                headers: Vec::new(),
                form: Vec::new(),
                server_time: false,
                create_dirs: false,
                netrc: false,
            })],
            mirror_inputs: vec!["src/ontology/mondo_mirror_version.txt".into()],
            mirror_order_only: vec![],
            mirror_intermediate: false,
        };
        let (cached, gaps) = import_state(Path::new("/nonexistent"), "mirror", &imp, false);
        assert!(!cached);
        assert!(gaps.is_empty(), "{gaps:?}");
        imp.mirror_steps.clear();
        let (_, gaps) = import_state(Path::new("/nonexistent"), "mirror", &imp, false);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert!(gaps[0].contains("`mirror/mondo.owl` is absent and has no rule to build"), "{gaps:?}");
        let dir = std::env::temp_dir().join(format!("owlmake_gaps_held_mirror_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("upstream")).unwrap();
        std::fs::write(dir.join("upstream/mondo.owl"), "").unwrap();
        let (cached, gaps) = import_state(&dir, "upstream", &imp, false);
        assert!(!cached && gaps.is_empty(), "{gaps:?}");
        let (_, gaps) = import_state(&dir, "mirror", &imp, false);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A remove's or filter's include and exclude term files are read like its
    /// term files: one that is absent with no rule to build it is a gap, and one
    /// a planned target builds is not.
    #[test]
    fn an_absent_include_or_exclude_term_file_is_a_gap() {
        use crate::plan::step::SelectionSpec;
        let steps = vec![
            Step::Op(Op::Remove(SelectionSpec {
                include_term_files: vec!["include.txt".into()],
                exclude_term_files: vec!["planned.txt".into()],
                ..Default::default()
            })),
            Step::Op(Op::Filter(SelectionSpec { exclude_term_files: vec!["exclude.txt".into()], ..Default::default() })),
        ];
        let planned: HashSet<String> = ["planned.txt".to_string()].into_iter().collect();
        let none = Recipes::of(std::iter::empty());
        let gaps = term_file_gaps(Path::new("/nonexistent"), &steps, &planned, &none);
        assert_eq!(
            gaps,
            [
                "requires term file `include.txt`, which is absent and has no rule to build",
                "requires term file `exclude.txt`, which is absent and has no rule to build",
            ]
        );
    }
}
