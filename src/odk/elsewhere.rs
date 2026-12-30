//! The other builds that a build's recipes start.
//!
//! `cd diffs && make all` starts a make in a directory with a build configuration of its
//! own, and `make -f sub.mk part.txt` one that reads its rules from another file. Each is
//! another build, with a plan file of its own in the directory it runs in: `owlmake.yaml` for
//! the build a make there runs when it names no file, `sub.mk.owlmake.yaml` for the other.
//! The plan at the root of a repository is that of its ontology directory alone. Writing the
//! plan of a build writes those of the builds it starts ([`OdkRepo::builds_started`]), so that
//! none of them needs its configuration any more.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};

use super::robot::{makes_started, MakeStarted};
use super::workflows::{odk_robot_version, Version};
use super::{checkout_root, main_file, names_the_build_configuration, project_root, OdkRepo};
use crate::plan::step::Tolerated;
use crate::plan::{Plan, Step};

/// `path` as the file system has it, and as it is written where nothing is there.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A build by the directory it runs in and, where it is not the one a make there runs when
/// it names no file, the file a make names it by.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Build {
    pub dir: PathBuf,
    pub file: Option<PathBuf>,
}

impl Build {
    /// The build of a make that runs in `dir` and names `file`, or none. A `Makefile` is the
    /// one it reads by itself, but where `dir` is the root of a repository whose own build
    /// runs in its `src/ontology`: there it is named like any other.
    fn of(dir: &Path, file: Option<&Path>) -> Build {
        let whole = |path: &Path| crate::spec::normalize(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
        let file = file.unwrap_or(Path::new("Makefile"));
        let named = crate::spec::relative_to(&whole(&dir.join(file)), &whole(dir));
        let is_its_own = names_the_build_configuration(&named) && runs_in(dir).ok().flatten().is_none_or(|of| real(&of) == real(dir));
        Build { dir: dir.to_path_buf(), file: (!is_its_own).then_some(named) }
    }

    /// Whether a make given `args` by a recipe of this build is for this build too.
    pub(super) fn is_named_by(&self, args: &[String]) -> bool {
        let whole = |file: &Path| crate::spec::normalize(&self.dir.join(file));
        let Some(make) = MakeStarted::of(args).filter(|make| make.folder.as_os_str().is_empty()) else { return false };
        let named = match make.files.as_slice() {
            [] => whole(Path::new("Makefile")),
            [file] => whole(file),
            _ => return false,
        };
        named == crate::spec::normalize(&main_file(&self.dir, self.file.as_deref()))
    }

    /// Whether a make given `args` by a script or a workflow may be for this build: one that
    /// runs in a directory of `from`. A line may go to a directory first, so of a make that
    /// says neither a directory nor a file any build may be meant.
    pub(super) fn may_be_named_by(&self, args: &[String], from: &[&Path]) -> bool {
        let Some(make) = MakeStarted::of(args) else { return true };
        let file = match make.files.as_slice() {
            [] => Path::new("Makefile"),
            [file] => file,
            _ => return false,
        };
        let own = crate::spec::normalize(&main_file(&self.dir, self.file.as_deref()));
        from.iter().any(|dir| crate::spec::normalize(&real(dir).join(&make.folder).join(file)) == own)
    }

    /// The file this build's rules are in and its plan file, each as a path of `dir`. The
    /// build is a make's that runs there or in a directory below it or beside it.
    pub(super) fn files_from(&self, dir: &Path) -> Option<(String, String)> {
        let repository = match &self.file {
            Some(_) => self.dir.clone(),
            None => project_root(&self.dir),
        };
        let plan = self.dir.join(crate::spec::plan_file_of(&repository, self.file.as_deref()));
        let from = |path: &Path| Some(crate::spec::relative_to(path, &real(dir)).to_str()?.to_string());
        Some((from(&main_file(&self.dir, self.file.as_deref()))?, from(&plan)?))
    }

    /// Whether the plan files of the two would have one name.
    pub fn has_the_plan_file_of(&self, other: &Build) -> bool {
        let name = |build: &Build| crate::spec::PlanFormat::Yaml.file_name_for(build.file.as_deref());
        self.dir == other.dir && name(self) == name(other)
    }

    /// Whether there is a configuration to read this build from.
    fn is_configured(&self) -> bool {
        main_file(&self.dir, self.file.as_deref()).is_file()
    }

    /// The repository this build is of, from its configuration where it has one and from its
    /// plan file where it has none.
    pub fn load(&self) -> Result<OdkRepo> {
        let Some(file) = &self.file else { return OdkRepo::load(&self.dir) };
        if self.is_configured() {
            return OdkRepo::from_configuration(self.dir.clone(), self.dir.clone(), Some(file.clone()));
        }
        let plan = crate::spec::PlanFormat::Yaml.file_name_for(Some(file));
        let Some(found) = crate::spec::find_for(&self.dir, Some(file))? else {
            bail!(
                "`-f {0}` names a build of its own, and {1} holds neither {0} nor {plan}, the plan file of that build",
                file.display(),
                real(&self.dir).display()
            );
        };
        let found = real(&found);
        let repo = OdkRepo::from_plan_file(&found)?;
        if repo.build_file.as_ref() != Some(file) {
            bail!(
                "no plan file states the build that `-f {}` names: {} is of the one that `-f {}` does",
                file.display(),
                found.display(),
                repo.build_file.unwrap_or_default().display()
            );
        }
        status!("make: building from the plan file {}", found.display());
        Ok(repo)
    }
}

impl std::fmt::Display for Build {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.file {
            Some(file) => write!(f, "build of {} in {}", file.display(), self.dir.display()),
            None => write!(f, "build of {}", self.dir.display()),
        }
    }
}

/// The builds that the makes `steps` start are for, where a step says them by their names.
fn started_by(steps: &[Step], out: &mut BTreeSet<MakeStarted>) {
    for step in steps {
        match step {
            Step::Shell { command, .. } => out.extend(makes_started(command)),
            Step::OwlmakeCli { name, args, .. } if name == "make" => out.extend(MakeStarted::of(args)),
            Step::OrElse { steps, command, .. } => {
                started_by(steps, out);
                out.extend(makes_started(command));
            }
            Step::MayFail(Tolerated { steps, .. }) => started_by(steps, out),
            Step::Branch { then_steps, else_steps, .. } => {
                started_by(then_steps, out);
                started_by(else_steps, out);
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
    /// says it follows, where this is another build than that: the release that
    /// generated its Makefile, or what its plan file states.
    pub(super) fn releases_of_its_repository(&self) -> Option<(Option<Version>, Option<Version>)> {
        let top = checkout_root(&self.root);
        let of = crate::spec::build_dir_of(top);
        if self.build_file.is_none() && real(&of) == real(&self.dir) {
            return None;
        }
        if let Some(odk) = super::generated_by(&of) {
            return Some((Some(odk), Some(odk_robot_version(odk))));
        }
        let plan = crate::spec::load(&crate::spec::find_in(top).ok()??).ok()?;
        Some(plan.emulated_releases()).filter(|(odk, robot)| odk.is_some() || robot.is_some())
    }

    /// This build, as a make names it.
    pub fn as_named(&self) -> Build {
        Build { dir: real(&self.dir), file: self.build_file.clone() }
    }

    /// The builds that the recipes of `plan`, which is this one's, start a make for, where
    /// each has a configuration, and so a plan file, of its own. A recipe for a pattern
    /// (`build-%`, by `cd sources/$* && make all`) starts one in each directory there is of
    /// such a name.
    pub fn builds_started(&self, plan: &Plan) -> Vec<Build> {
        let mut makes = BTreeSet::new();
        plan.recipes().for_each(|steps| started_by(&for_any_name(steps), &mut makes));
        // One that names neither a directory nor a file is for the build a make runs here.
        if self.build_file.is_none() {
            makes.remove(&MakeStarted::default());
        }
        let own = self.as_named();
        let builds = makes.iter().filter(|make| make.files.len() < 2).flat_map(|make| {
            let file = make.files.first().map(PathBuf::as_path);
            directories_named(&self.dir, &make.folder).into_iter().map(move |dir| Build::of(&real(&dir), file))
        });
        let builds: BTreeSet<Build> = builds.filter(|build| build.is_configured() && *build != own).collect();
        builds.into_iter().collect()
    }
}

/// The directory that the build of a run in `path` runs in, where there is one. A person may
/// name a target from the root of a repository or from any folder of it.
fn runs_in(path: &Path) -> Result<Option<PathBuf>> {
    let configured = super::resolve_ontology_dir(path).ok();
    let configured = configured.filter(|dir| dir.join("Makefile").exists() || super::has_odk_yaml(dir));
    if configured.is_some() {
        return Ok(configured);
    }
    let plan = super::find_owlmake_json(path)?;
    Ok(plan.map(|plan| crate::spec::build_dir_of(plan.parent().unwrap_or(Path::new(".")))))
}

/// The build of a run in `path` that is told to read its rules from `files` (`-f`). One of
/// them that is the configuration of the repository's own build names that one, but where a
/// recipe starts the make in another directory than that build runs in.
///
/// A make that a recipe starts builds what its own directory says, where a person may name a
/// target from any folder of the repository: a folder with no build has none, and a
/// Makefile at a root whose own build runs in `src/ontology` is another one.
pub fn build_of_a_run(path: &Path, files: &[PathBuf], is_started_by_a_make: bool) -> Result<Build> {
    let of = runs_in(path)?;
    let of_the_repository = || Build { dir: path.to_path_buf(), file: None };
    let whole = |file: &Path| -> Result<PathBuf> { Ok(crate::spec::normalize(&std::path::absolute(file)?)) };
    let mut named: Vec<Build> = Vec::new();
    for file in files {
        let is_the_repositorys = match &of {
            Some(dir) if !is_started_by_a_make || real(dir) == real(path) => {
                whole(&path.join(file))? == whole(&dir.join("Makefile"))?
            }
            _ => false,
        };
        let build = if is_the_repositorys { of_the_repository() } else { Build::of(path, Some(file)) };
        if !named.contains(&build) {
            named.push(build);
        }
    }
    match (named.pop(), named.is_empty()) {
        (Some(build), true) => return Ok(build),
        (Some(_), false) => bail!(
            "{} name one build that is read from several files, and a plan file is of a build that is read from one: \
             name a file that includes them",
            files.iter().map(|file| format!("`-f {}`", file.display())).collect::<Vec<_>>().join(" ")
        ),
        (None, _) => {}
    }
    let Some(elsewhere) = of.filter(|of| is_started_by_a_make && real(of) != real(path)) else {
        return Ok(of_the_repository());
    };
    let its_own = Build::of(path, None);
    if its_own.is_configured() || crate::spec::find_for(path, its_own.file.as_deref())?.is_some() {
        return Ok(its_own);
    }
    bail!(
        "a make a recipe starts builds what its own directory says, and no plan states a build of {}: a run there \
         is that of {}",
        std::path::absolute(path)?.display(),
        elsewhere.display()
    )
}
