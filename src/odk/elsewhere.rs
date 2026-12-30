//! The other builds that a build's recipes start.
//!
//! `cd diffs && make all` starts a make in a directory with a build configuration of its
//! own, and `make -f sub.mk part.txt` one that reads its rules from another file. Each is
//! another build, with a plan file of its own in the directory it runs in: `owlmake.yaml` for
//! the build a make there runs when it names no file, `sub.mk.owlmake.yaml` for the other. A
//! make that is given several files reads one after the other, and they are one build.
//! The plan at the root of a repository is that of its ontology directory alone. Writing the
//! plan of a build writes those of the builds it starts ([`OdkRepo::builds_started`]), so that
//! none of them needs its configuration any more.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};

use super::robot::{makes_started, MakeStarted};
use super::workflows::{odk_robot_version, Version};
use super::{checkout_root, main_files, names_the_build_configuration, project_root, OdkRepo};
use crate::plan::step::Tolerated;
use crate::plan::{Plan, Step};

/// `path` as the file system has it, and as it is written where nothing is there.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `files` as the options by which a make names them.
pub(super) fn as_options(files: &[PathBuf]) -> String {
    files.iter().map(|file| format!("`-f {}`", file.display())).collect::<Vec<_>>().join(" ")
}

/// A build by the directory it runs in and, where it is not the one a make there runs when
/// it names no file, the files a make names it by, in the order it reads them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Build {
    pub dir: PathBuf,
    pub files: Vec<PathBuf>,
}

impl Build {
    /// The build of a make that runs in `dir` and names `files`, or none. A `Makefile` alone is
    /// the one it reads by itself, but where `dir` is the root of a repository whose own build
    /// runs in its `src/ontology`: there it is named like any other.
    fn of(dir: &Path, files: &[PathBuf]) -> Build {
        let whole = |path: &Path| crate::spec::normalize(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
        let named = |file: &PathBuf| crate::spec::relative_to(&whole(&dir.join(file)), &whole(dir));
        let mut files: Vec<PathBuf> = files.iter().map(named).collect();
        if files.is_empty() {
            files.push(PathBuf::from("Makefile"));
        }
        let is_its_own = matches!(files.as_slice(), [file] if names_the_build_configuration(file))
            && runs_in(dir).ok().flatten().is_none_or(|of| real(&of) == real(dir));
        if is_its_own {
            files.clear();
        }
        Build { dir: dir.to_path_buf(), files }
    }

    /// The files that hold its rules, each by one spelling of its path.
    fn configuration(&self) -> Vec<PathBuf> {
        main_files(&self.dir, &self.files).iter().map(|file| crate::spec::normalize(file)).collect()
    }

    /// Whether a make given `args` by a recipe of this build is for this build too.
    pub(super) fn is_named_by(&self, args: &[String]) -> bool {
        let Some(make) = MakeStarted::of(args).filter(|make| make.folder.as_os_str().is_empty()) else { return false };
        Build { dir: self.dir.clone(), files: make.files }.configuration() == self.configuration()
    }

    /// Whether a make given `args` by a script or a workflow may be for this build: one that
    /// runs in a directory of `from`. A line may go to a directory first, so of a make that
    /// says neither a directory nor a file any build may be meant.
    pub(super) fn may_be_named_by(&self, args: &[String], from: &[&Path]) -> bool {
        let Some(make) = MakeStarted::of(args) else { return true };
        let named = |dir: &&Path| Build { dir: real(dir).join(&make.folder), files: make.files.clone() }.configuration();
        let own = self.configuration();
        from.iter().any(|dir| named(dir) == own)
    }

    /// Each file this build's rules are in, with its plan file, as paths of `dir`. The
    /// build is a make's that runs there or in a directory below it or beside it.
    pub(super) fn files_from(&self, dir: &Path) -> Vec<(String, String)> {
        let repository = match self.files.is_empty() {
            false => self.dir.clone(),
            true => project_root(&self.dir),
        };
        let plan = self.dir.join(crate::spec::plan_file_of(&repository, &self.files));
        let from = |path: &Path| Some(crate::spec::relative_to(path, &real(dir)).to_str()?.to_string());
        main_files(&self.dir, &self.files).iter().filter_map(|file| Some((from(file)?, from(&plan)?))).collect()
    }

    /// Whether the plan files of the two would have one name.
    pub fn has_the_plan_file_of(&self, other: &Build) -> bool {
        let name = |build: &Build| crate::spec::PlanFormat::Yaml.file_name_for(&build.files);
        self.dir == other.dir && name(self) == name(other)
    }

    /// Whether there is a configuration to read this build from.
    fn is_configured(&self) -> bool {
        main_files(&self.dir, &self.files).iter().all(|file| file.is_file())
    }

    /// The repository this build is of, from its configuration where it has one and from its
    /// plan file where it has none.
    pub fn load(&self) -> Result<OdkRepo> {
        if self.files.is_empty() {
            return OdkRepo::load(&self.dir);
        }
        if self.is_configured() {
            return OdkRepo::from_configuration(self.dir.clone(), self.dir.clone(), self.files.clone());
        }
        let plan = crate::spec::PlanFormat::Yaml.file_name_for(&self.files);
        let Some(found) = crate::spec::find_for(&self.dir, &self.files)? else {
            let there = main_files(&self.dir, &self.files);
            let missing = self.files.iter().zip(there).find(|(_, file)| !file.is_file()).map(|(file, _)| file.display().to_string());
            bail!(
                "{} {} a build of its own, and {} holds neither {} nor {plan}, the plan file of that build",
                as_options(&self.files),
                if self.files.len() == 1 { "names" } else { "name" },
                real(&self.dir).display(),
                missing.unwrap_or_default(),
            );
        };
        let found = real(&found);
        let repo = OdkRepo::from_plan_file(&found)?;
        if repo.build_files != self.files {
            bail!(
                "no plan file states the build that {} is named by: {} is of the one named by {}",
                as_options(&self.files),
                found.display(),
                as_options(&repo.build_files)
            );
        }
        status!("make: building from the plan file {}", found.display());
        Ok(repo)
    }
}

impl std::fmt::Display for Build {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let files: Vec<String> = self.files.iter().map(|file| file.display().to_string()).collect();
        match files.is_empty() {
            false => write!(f, "build of {} in {}", files.join(" and "), self.dir.display()),
            true => write!(f, "build of {}", self.dir.display()),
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

impl OdkRepo {
    /// The releases of the ODK and of its ontology command that the repository's own build
    /// says it follows, where this is another build than that: the release that
    /// generated its Makefile, or what its plan file states.
    pub(super) fn releases_of_its_repository(&self) -> Option<(Option<Version>, Option<Version>)> {
        let top = checkout_root(&self.root);
        let of = crate::spec::build_dir_of(top);
        if self.build_files.is_empty() && real(&of) == real(&self.dir) {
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
        Build { dir: real(&self.dir), files: self.build_files.clone() }
    }

    /// The builds that the recipes of `plan`, which is this one's, start a make for, where
    /// each has a configuration, and so a plan file, of its own.
    pub fn builds_started(&self, plan: &Plan) -> Vec<Build> {
        let mut makes = BTreeSet::new();
        plan.recipes().for_each(|steps| started_by(steps, &mut makes));
        // One that names neither a directory nor a file is for the build a make runs here.
        if self.build_files.is_empty() {
            makes.remove(&MakeStarted::default());
        }
        let own = self.as_named();
        let builds = makes.iter().map(|make| Build::of(&real(&self.dir.join(&make.folder)), &make.files));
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

/// The build of a run in `path` that is told to read its rules from `files` (`-f`). The
/// configuration of the repository's own build, where that is all of them, names that one, but
/// where a recipe starts the make in another directory than that build runs in.
///
/// A make that a recipe starts builds what its own directory says, where a person may name a
/// target from any folder of the repository: a folder with no build has none, and a
/// Makefile at a root whose own build runs in `src/ontology` is another one.
pub fn build_of_a_run(path: &Path, files: &[PathBuf], is_started_by_a_make: bool) -> Result<Build> {
    let of = runs_in(path)?;
    let of_the_repository = || Build { dir: path.to_path_buf(), files: Vec::new() };
    let whole = |file: &Path| -> Result<PathBuf> { Ok(crate::spec::normalize(&std::path::absolute(file)?)) };
    if let [file] = files {
        let is_the_repositorys = match &of {
            Some(dir) if !is_started_by_a_make || real(dir) == real(path) => {
                whole(&path.join(file))? == whole(&dir.join("Makefile"))?
            }
            _ => false,
        };
        if is_the_repositorys {
            return Ok(of_the_repository());
        }
    }
    if !files.is_empty() {
        return Ok(Build::of(path, files));
    }
    let Some(elsewhere) = of.filter(|of| is_started_by_a_make && real(of) != real(path)) else {
        return Ok(of_the_repository());
    };
    let its_own = Build::of(path, &[]);
    if its_own.is_configured() || crate::spec::find_for(path, &its_own.files)?.is_some() {
        return Ok(its_own);
    }
    bail!(
        "a make a recipe starts builds what its own directory says, and no plan states a build of {}: a run there \
         is that of {}",
        std::path::absolute(path)?.display(),
        elsewhere.display()
    )
}
