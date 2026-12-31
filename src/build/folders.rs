//! Which files on the way to others count as files of their own.
//!
//! A name only pattern rules give is on the way to another and no more while there is no
//! file of it: it is made where what needs it is made again, and removed at the end. One
//! that is there is a file like any other: it is made again where it is older than what it
//! is made from, whatever needs it, and it is kept.
//!
//! A recipe of the run may write such a file, and what it is then depends on the release a
//! build follows ([`Plan::folders_read_once`]). Up to ODK 1.6.1 a run reads each folder
//! once, the first time it looks for a file in it, and goes by those names to its end: a
//! file that a recipe writes later is still on the way and no more. The build directory is
//! read as the run starts. From ODK 1.7 on it is asked when the turn of what needs the file
//! comes.
//!
//! [`Plan::folders_read_once`]: crate::plan::Plan::folders_read_once

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use super::dry_run::plain;
use super::Repo;
use crate::plan::plain_name;

/// What this run has found of the files it looks for.
#[derive(Default)]
pub struct Folders {
    /// The names each folder held when the run read it, `None` for one that was not there.
    names: Mutex<HashMap<PathBuf, Option<HashSet<OsString>>>>,
    /// Of each file that a line of the build says is on the way to others, and that the run has
    /// looked at, whether it is a file of its own ([`Repo::look_at`]).
    said: Mutex<HashMap<String, bool>>,
    /// Of each file of `said` that has a rule of its own and that the run came to behind another
    /// on the way first, the target it came to it for.
    behind: Mutex<HashMap<String, String>>,
    /// Of each target that was there when its turn came and whose recipe did not run, when it
    /// was made as it then was ([`Repo::keep_the_age_of`]).
    aged: Mutex<HashMap<PathBuf, SystemTime>>,
}

impl Folders {
    /// Whether the folder of `file` held it when the run read that folder, which it does
    /// now if it has not.
    fn held(&self, file: &Path) -> bool {
        let file = plain(file);
        let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else { return file.exists() };
        let mut read = self.names.lock().unwrap_or_else(|e| e.into_inner());
        let names = read.entry(folder.to_path_buf()).or_insert_with(|| {
            let folder = if folder == Path::new("") { Path::new(".") } else { folder };
            Some(std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.file_name()).collect())
        });
        names.as_ref().is_some_and(|names| names.contains(name))
    }

    /// The age the run goes by for the file at `path`, where that is another than the file's own.
    pub(super) fn age_kept_of(&self, path: &Path) -> Option<SystemTime> {
        let aged = self.aged.lock().unwrap_or_else(|e| e.into_inner());
        if aged.is_empty() {
            return None;
        }
        aged.get(&plain(path)).copied()
    }

    /// Whether `file` was found to be one of its own, `None` where the run has not looked.
    pub(super) fn is_said_of(&self, file: &str) -> Option<bool> {
        self.said.lock().unwrap_or_else(|e| e.into_inner()).get(plain_name(file)).copied()
    }
}

impl Repo<'_> {
    /// Read the folder of `file`, a path as the plan writes it, if this run has not.
    pub(super) fn read_folder_of(&self, file: &str) {
        if self.plan.folders_read_once() {
            self.folders.held(&self.dir.join(file));
        }
    }

    /// Leave `target`, which is up to date, as it was: made `before`, when its turn came.
    pub(super) fn leave_as_it_was(&self, target: &str, before: Option<SystemTime>) {
        self.claims.leave(target);
        self.keep_the_age_of(target, before);
    }

    /// Have the run go by `made` for the age of `target`, which was made then when its turn
    /// came, and whose recipe did not run: it is up to date, or it has none. What it needs may
    /// write the file (`all.txt: write`), and whatever needs the target is made again in the
    /// next run and not in this one.
    pub(super) fn keep_the_age_of(&self, target: &str, made: Option<SystemTime>) {
        let Some((made, file)) = made.zip(self.target_file(target)) else { return };
        self.folders.aged.lock().unwrap_or_else(|e| e.into_inner()).insert(plain(&file), made);
    }

    /// Go by the age that the file of each of `targets` has from here on: the recipe that makes
    /// them runs, for another that it makes as well (`a.txt b.txt &: c.txt`).
    pub(super) fn forget_the_ages_of(&self, targets: &[String]) {
        let mut aged = self.folders.aged.lock().unwrap_or_else(|e| e.into_inner());
        if !aged.is_empty() {
            targets.iter().for_each(|target| drop(aged.remove(&plain(&self.dir.join(target)))));
        }
    }

    /// Look at `file`, one that a line of the build says is on the way to others
    /// (`.INTERMEDIATE: mid.txt`, `.SECONDARY: mid.txt`), as the run comes to it: for a target
    /// that needs it, or for the one, `behind`, that needs something on the way that is made
    /// from it.
    ///
    /// One that is there when a target that needs it is looked at is a file like any other, to
    /// the end of the run. One that is not is on the way, whatever writes it later. So is one
    /// that the run comes to behind another first, there or not, where a pattern target makes
    /// it; where it has a rule of its own that says so the once. What the run is done with it
    /// has looked at.
    pub(super) fn look_at(&self, file: &str, behind: Option<&str>) {
        if !self.is_said_to_be_on_the_way(file) || super::memo_has(self, file) {
            return;
        }
        let by_a_pattern = || self.pattern_made().is_ok_and(|made| made.maker(file).is_some());
        let of_its_own = match self.there(&self.dir.join(file)) {
            true => behind.is_none() || !by_a_pattern(),
            false if by_a_pattern() => false,
            false => return,
        };
        let mut said = self.folders.said.lock().unwrap_or_else(|e| e.into_inner());
        let is_first = !said.contains_key(plain_name(file));
        said.entry(plain_name(file).to_string()).or_insert(of_its_own);
        if let Some(target) = behind.filter(|_| is_first && of_its_own) {
            let mut behind = self.folders.behind.lock().unwrap_or_else(|e| e.into_inner());
            behind.insert(plain_name(file).to_string(), target.to_string());
        }
    }

    /// Whether the run came to `file` behind another on the way first, and for `target`: it is on
    /// the way to that target, and a file of its own to every other.
    pub(super) fn came_first_behind_another(&self, file: &str, target: &str) -> bool {
        let behind = self.folders.behind.lock().unwrap_or_else(|e| e.into_inner());
        behind.get(plain_name(file)).is_some_and(|first| first == target)
    }

    /// Whether `file`, which something needs, is there as a file of its own, and so is to
    /// be brought up to date whatever needs it.
    pub(super) fn is_a_file_of_its_own(&self, file: &str) -> bool {
        let path = self.dir.join(file);
        if self.is_assumed_new(&path) {
            return self.there(&path);
        }
        if self.is_said_to_be_on_the_way(file) {
            return self.folders.is_said_of(file) == Some(true) && self.there(&path);
        }
        if !self.plan.folders_read_once() || !self.is_named_by_patterns_alone(file) {
            return self.there(&path);
        }
        self.folders.held(&path)
    }

    /// Whether a line of the build says that `file` is on the way to others.
    pub(super) fn is_said_to_be_on_the_way(&self, file: &str) -> bool {
        self.target(file).is_some_and(|a| self.is_intermediate(a))
            && !self.plan.is_phony(file)
            && !self.is_named_by_patterns_alone(file)
    }

    /// Whether a line of the build says that `file` is on the way to others, and it is not there
    /// and nothing makes it: no rule, or only a pattern's that lacks a file to make it from. What
    /// needs it is up to date without it, and is not made again.
    pub(super) fn is_missed_on_the_way(&self, file: &str) -> bool {
        let is_said = match self.target(file) {
            Some(_) => self.is_said_to_be_on_the_way(file),
            None => self.plan.listed_on_the_way.iter().any(|name| super::names_one_file(self, name, file)),
        };
        is_said
            && !self.plan.is_phony(file)
            && !self.there(&self.dir.join(file))
            && super::mirror_import_for(self, file).is_none()
            && (self.target(file).is_none() || matches!(self.missing_for(file), Ok(Some(_))))
    }

    /// Whether a pattern target makes `file` and nothing but patterns gives its name. The
    /// build then removes it at the end, or keeps every file of that pattern. One it keeps
    /// otherwise, or whose own name is among the precious ones, has a line that names it
    /// (`.SECONDARY: mid.txt`), as has one that is no [`ArtefactPlan::intermediate`]
    /// (`.INTERMEDIATE: mid.txt`).
    ///
    /// Where a build keeps every file there is (`.SECONDARY:`), the pattern target itself is
    /// none whose files go. That says of each file that the build names that it is on the way
    /// to others, and nothing of the others.
    ///
    /// [`ArtefactPlan::intermediate`]: crate::plan::ArtefactPlan::intermediate
    pub(super) fn is_named_by_patterns_alone(&self, file: &str) -> bool {
        let goes = |name: &str| self.plan.transient_targets.iter().any(|t| t == name);
        let Some(rule) = self.target(file).filter(|a| a.intermediate) else { return false };
        if self.plan.listed_on_the_way.iter().any(|name| super::names_one_file(self, name, file)) {
            return false;
        }
        let Ok(made) = self.pattern_made() else { return false };
        let Some(maker) = made.maker(&rule.target) else { return false };
        let is_kept_with_the_others = || !goes(&self.plan.pattern_targets[maker].target) && !made.is_named(file);
        let is_kept_by_its_pattern = || !made.is_named_by_the_build(file) && self.is_precious(file).unwrap_or(false);
        !self.plan.precious.iter().any(|name| super::names_one_file(self, name, file))
            && (goes(file) || is_kept_by_its_pattern() || is_kept_with_the_others())
    }
}
