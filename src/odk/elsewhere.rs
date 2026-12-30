//! The builds of other directories that a build's recipes start.
//!
//! `cd diffs && make all` starts a make in a directory with a build configuration of its
//! own. That is another build, and its plan file stands beside its configuration: the plan
//! at the root of a repository is that of its ontology directory alone. Writing the plan of
//! a build writes those of the builds it starts ([`OdkRepo::builds_started`]), so that none
//! of them needs its configuration any more.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::robot::{folder_named, folders_of_makes};
use super::workflows::{odk_robot_version, Version};
use super::{checkout_root, project_root, OdkRepo};
use crate::plan::step::Tolerated;
use crate::plan::{Plan, Step};

/// `path` as the file system has it, and as it is written where nothing is there.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The directories, each from the one the build runs in, that `steps` start a make in and
/// that a step says by a name.
fn folders_in(steps: &[Step], out: &mut BTreeSet<PathBuf>) {
    for step in steps {
        match step {
            Step::Shell { command, .. } => out.extend(folders_of_makes(command)),
            Step::OwlmakeCli { name, args, .. } if name == "make" => out.extend(folder_named(args)),
            Step::OrElse { steps, command, .. } => {
                folders_in(steps, out);
                out.extend(folders_of_makes(command));
            }
            Step::MayFail(Tolerated { steps, .. }) => folders_in(steps, out),
            Step::Branch { then_steps, else_steps, .. } => {
                folders_in(then_steps, out);
                folders_in(else_steps, out);
            }
            _ => {}
        }
    }
}

/// What stands for the text a pattern target's name gives, in the name of a directory.
const ANY_NAME: char = '\u{e000}';

/// `steps` of a pattern target, with [`ANY_NAME`] for the text its name gives.
fn for_any_name(steps: &[Step]) -> Vec<Step> {
    let any = ANY_NAME.to_string();
    let marked = crate::spec::rewrite_step_strings(steps, &mut |_, _, text| Ok(Some(text.replace(crate::plan::stems::STEM, &any))));
    marked.unwrap_or_else(|_| steps.to_vec())
}

/// The directories `folder` may be from `dir`: the one it names, or each there is of a name
/// that has any text for [`ANY_NAME`].
fn directories_named(dir: &Path, folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![dir.to_path_buf()];
    for part in folder.components() {
        let part = part.as_os_str().to_string_lossy();
        found = match part.split_once(ANY_NAME) {
            None => found.iter().map(|at| at.join(&*part)).collect(),
            Some((before, after)) => {
                let is_one = |name: &str| name.len() > before.len() + after.len() && name.starts_with(before) && name.ends_with(after);
                let there = found.iter().filter_map(|at| std::fs::read_dir(at).ok()).flatten().flatten();
                there.filter(|entry| entry.file_name().to_str().is_some_and(is_one)).map(|entry| entry.path()).collect()
            }
        };
    }
    found
}

impl OdkRepo {
    /// The releases of the ODK and of its ontology command that the repository's own build
    /// says it follows, where this is the build of another directory: the release that
    /// generated its Makefile, or what its plan file states.
    pub(super) fn releases_of_its_repository(&self) -> Option<(Option<Version>, Option<Version>)> {
        let top = checkout_root(&self.root);
        let of = crate::spec::build_dir_of(top);
        if real(&of) == real(&self.dir) {
            return None;
        }
        if let Some(odk) = super::generated_by(&of) {
            return Some((Some(odk), Some(odk_robot_version(odk))));
        }
        let plan = crate::spec::load(&crate::spec::find_in(top).ok()??).ok()?;
        Some(plan.emulated_releases()).filter(|(odk, robot)| odk.is_some() || robot.is_some())
    }

    /// The directories the recipes of `plan`, which is this build's, start a make in, where
    /// each has a build configuration, and so a plan file, of its own. A recipe for a pattern
    /// (`build-%`, by `cd sources/$* && make all`) starts one in each directory there is of
    /// such a name.
    pub fn builds_started(&self, plan: &Plan) -> Vec<PathBuf> {
        let mut folders = BTreeSet::new();
        for target in plan.prerequisites.iter().chain(&plan.artefacts) {
            folders_in(&target.steps, &mut folders);
            target.branches.iter().for_each(|branch| folders_in(&branch.steps, &mut folders));
        }
        for target in &plan.pattern_targets {
            folders_in(&for_any_name(&target.steps), &mut folders);
            target.branches.iter().for_each(|branch| folders_in(&for_any_name(&branch.steps), &mut folders));
        }
        let own = real(&self.root);
        let started = folders.iter().flat_map(|folder| directories_named(&self.dir, folder)).map(|dir| real(&dir));
        let started: BTreeSet<PathBuf> =
            started.filter(|dir| dir.join("Makefile").is_file() && real(&project_root(dir)) != own).collect();
        started.into_iter().collect()
    }
}

/// The directory whose build a run in `path` is, where that is another one. A person may
/// name a target from the root of a repository or from any folder of it. A make that a recipe
/// starts builds what its own directory says: a folder with no build has none, and a Makefile
/// at a root whose plan file is that of `src/ontology` is one no plan states.
pub fn builds_another_directory(path: &Path) -> anyhow::Result<Option<PathBuf>> {
    let configured = super::resolve_ontology_dir(path).ok();
    let configured = configured.filter(|dir| dir.join("Makefile").exists() || super::has_odk_yaml(dir));
    let of = match (configured, super::find_owlmake_json(path)?) {
        (Some(dir), _) => dir,
        (None, Some(plan)) => crate::spec::build_dir_of(plan.parent().unwrap_or(Path::new("."))),
        (None, None) => return Ok(None),
    };
    Ok((real(&of) != real(path)).then_some(of))
}
