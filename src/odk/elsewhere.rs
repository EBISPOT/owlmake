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
use super::OdkRepo;
use crate::plan::step::Tolerated;
use crate::plan::{Plan, Step};

/// `path` as the file system has it, and as it is written where nothing is there.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The directory the plan file of a build that runs in `dir` stands in, `root` being that of
/// the repository: the root for the build a plan file there is of, and otherwise the
/// directory of the build itself, or what holds its `src/ontology`.
fn plan_dir(root: &Path, dir: &Path) -> PathBuf {
    if real(&crate::spec::build_dir_of(root)) == real(dir) {
        return root.to_path_buf();
    }
    let within = dir.ends_with("src/ontology").then(|| dir.parent().and_then(Path::parent)).flatten();
    within.unwrap_or(dir).to_path_buf()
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

impl OdkRepo {
    /// The directory the plan file of this build stands in.
    pub fn plan_dir(&self) -> PathBuf {
        plan_dir(&self.root, &self.dir)
    }

    /// The releases of the ODK and of its ontology command that the repository's own build
    /// says it follows, where this is the build of another directory: the release that
    /// generated its Makefile, or what its plan file states.
    pub(super) fn releases_of_its_repository(&self) -> Option<(Option<Version>, Option<Version>)> {
        let of = crate::spec::build_dir_of(&self.root);
        if real(&of) == real(&self.dir) {
            return None;
        }
        if let Some(odk) = super::generated_by(&of) {
            return Some((Some(odk), Some(odk_robot_version(odk))));
        }
        let plan = crate::spec::load(&crate::spec::find_in(&self.root).ok()??).ok()?;
        Some(plan.emulated_releases()).filter(|(odk, robot)| odk.is_some() || robot.is_some())
    }

    /// The directories the recipes of `plan`, which is this build's, start a make in, where
    /// each has a build configuration, and so a plan file, of its own.
    pub fn builds_started(&self, plan: &Plan) -> Vec<PathBuf> {
        let mut folders = BTreeSet::new();
        for target in plan.prerequisites.iter().chain(&plan.artefacts).chain(&plan.pattern_targets) {
            folders_in(&target.steps, &mut folders);
            target.branches.iter().for_each(|branch| folders_in(&branch.steps, &mut folders));
        }
        let own = real(&self.plan_dir());
        let started = folders.iter().map(|folder| real(&self.dir.join(folder)));
        let started: BTreeSet<PathBuf> =
            started.filter(|dir| dir.join("Makefile").is_file() && real(&plan_dir(&self.root, dir)) != own).collect();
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
