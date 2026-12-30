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

use std::collections::{BTreeMap, BTreeSet};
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
            let repo = OdkRepo::from_configuration(self.dir.clone(), self.dir.clone(), self.files.clone())?;
            return Ok(repo.saying_what_it_noted());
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

/// How many makes with values of their own the recipes of other builds are read to start for one.
const MOST_GIVEN: usize = 32;

/// The words among `words`, those of a make, that give a variable a value.
fn assignments(words: &[String]) -> Vec<String> {
    words.iter().filter(|word| crate::plan::Assignment::read(word).is_some()).cloned().collect()
}

impl Build {
    /// The words of each make that the repository's scripts and workflows start for this build.
    pub(super) fn given_by_scripts(&self) -> Vec<Vec<String>> {
        let root = if self.files.is_empty() { project_root(&self.dir) } else { self.dir.clone() };
        let places = [root.as_path(), self.dir.as_path()];
        let mut makes = super::lines::started(&root, &places);
        makes.retain(|args| self.may_be_named_by(args, &places));
        makes
    }

    /// The makes that this build's recipes start for other builds, by its configuration, where
    /// the recipes of others start it with the words `given`.
    fn makes_given(&self, given: Vec<Vec<String>>) -> Result<Vec<(Build, Vec<String>)>> {
        let root = if self.files.is_empty() { project_root(&self.dir) } else { self.dir.clone() };
        let repo = OdkRepo::from_configuration(self.dir.clone(), root, self.files.clone())?;
        if !repo.make.starts_a_make {
            return Ok(Vec::new());
        }
        let _ = repo.given_by_others.set(given);
        Ok(repo.makes_of_other_builds(&repo.symbolic_plan(&[])?))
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

/// The builds that the makes `steps` start are for, where a step says them by their names,
/// each with the words of the make.
fn started_by(steps: &[Step], out: &mut Vec<(MakeStarted, Vec<String>)>) {
    for step in steps {
        match step {
            Step::Shell { command, .. } => out.extend(makes_started(command)),
            Step::OwlmakeCli { name, args, .. } if name == "make" => {
                out.extend(MakeStarted::of(args).map(|make| (make, args.clone())));
            }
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
    /// each has a configuration, and so a plan file, of its own. A recipe for a pattern
    /// (`build-%`, by `cd sources/$* && make all`) starts one in each directory there is of
    /// such a name.
    pub fn builds_started(&self, plan: &Plan) -> Vec<Build> {
        let builds: BTreeSet<Build> = self.makes_of_other_builds(plan).into_iter().map(|(build, _)| build).collect();
        builds.into_iter().filter(Build::is_configured).collect()
    }

    /// The makes that the recipes of `plan`, which is this one's, start for other builds, each
    /// by its build and its words.
    fn makes_of_other_builds(&self, plan: &Plan) -> Vec<(Build, Vec<String>)> {
        let mut makes = Vec::new();
        plan.recipes().for_each(|steps| started_by(&for_any_name(steps), &mut makes));
        let own = self.as_named();
        // One that names neither a directory nor a file is for the build a make runs here.
        let is_own = |make: &MakeStarted| self.build_files.is_empty() && *make == MakeStarted::default();
        let makes = makes.into_iter().filter(|(make, _)| !is_own(make));
        let makes = makes.flat_map(|(make, words)| {
            let words: Vec<String> = words.iter().map(|word| word.replace(ANY_NAME, crate::plan::stems::STEM)).collect();
            let of = move |dir: PathBuf| (Build::of(&real(&dir), &make.files), words.clone());
            directories_named(&self.dir, &make.folder).into_iter().map(of)
        });
        makes.filter(|(build, _)| *build != own).collect()
    }

    /// The words of each make that the recipes of the repository's other builds start for this
    /// one, with those the make that runs the recipe was given ahead of them, as a make hands
    /// them on. `plan` is this one's so far.
    ///
    /// The other builds are those that the makes of a recipe lead to, from the ones that may
    /// be started by name in the folder this one runs in or in one above it, up to the top of the
    /// checkout: the one a make there runs, and that of its `src/ontology`. A build that this one
    /// starts may start it in turn. Each is read from its configuration, so that the answer is
    /// one of the repository, whichever build of it a plan is written for.
    pub(super) fn given_by_other_builds(&self, plan: &Plan) -> &[Vec<String>] {
        self.given_by_others.get_or_init(|| {
            let own = self.as_named();
            let mut known: BTreeMap<Build, Vec<Vec<String>>> = BTreeMap::new();
            let mut left: Vec<Build> = self.builds_that_may_start_it().into_iter().filter(|build| *build != own).collect();
            left.push(own.clone());
            while let Some(build) = left.pop() {
                let given = known.entry(build.clone()).or_insert_with(|| build.given_by_scripts()).clone();
                let makes = match build == own {
                    true => self.makes_of_other_builds(plan),
                    // One that cannot be planned starts none.
                    false => build.makes_given(given.clone()).unwrap_or_default(),
                };
                for (to, words) in makes.into_iter().filter(|(to, _)| to.is_configured()) {
                    let under = std::iter::once(Vec::new()).chain(given.iter().cloned());
                    for words in under.map(|under| [assignments(&under), words.clone()].concat()) {
                        let there = known.entry(to.clone()).or_insert_with(|| to.given_by_scripts());
                        if assignments(&words).is_empty() || there.contains(&words) || there.len() >= MOST_GIVEN {
                            continue;
                        }
                        there.push(words);
                        if to != own && !left.contains(&to) {
                            left.push(to.clone());
                        }
                    }
                }
            }
            known.remove(&own).unwrap_or_default()
        })
    }

    /// The builds from which a make may be started for this one ([`OdkRepo::given_by_other_builds`]).
    fn builds_that_may_start_it(&self) -> BTreeSet<Build> {
        let dir = real(&self.dir);
        let top = dir.ancestors().find(|above| above.join(".git").exists());
        // Outside of a checkout, the folders above it that have a build of their own.
        let above = dir.ancestors().enumerate().take_while(|(n, above)| match top {
            Some(top) => above.starts_with(top),
            None => *n == 0 || above.join("Makefile").is_file(),
        });
        let builds = above.flat_map(|(_, above)| [Build::of(above, &[]), Build::of(&above.join("src/ontology"), &[])]);
        builds.filter(Build::is_configured).collect()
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
