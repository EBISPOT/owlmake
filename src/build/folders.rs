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

use super::dry_run::plain;
use super::Repo;

/// The names each folder held when this run read it, `None` for one that was not there.
#[derive(Default)]
pub struct Folders(Mutex<HashMap<PathBuf, Option<HashSet<OsString>>>>);

impl Folders {
    /// Whether the folder of `file` held it when the run read that folder, which it does
    /// now if it has not.
    fn held(&self, file: &Path) -> bool {
        let file = plain(file);
        let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else { return file.exists() };
        let mut read = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let names = read.entry(folder.to_path_buf()).or_insert_with(|| {
            let folder = if folder == Path::new("") { Path::new(".") } else { folder };
            Some(std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.file_name()).collect())
        });
        names.as_ref().is_some_and(|names| names.contains(name))
    }
}

impl Repo<'_> {
    /// Read the folder of `file`, a path as the plan writes it, if this run has not.
    pub(super) fn read_folder_of(&self, file: &str) {
        if self.plan.folders_read_once() {
            self.folders.held(&self.dir.join(file));
        }
    }

    /// Whether `file`, which something needs, is there as a file of its own, and so is to
    /// be brought up to date whatever needs it.
    pub(super) fn is_a_file_of_its_own(&self, file: &str) -> bool {
        let path = self.dir.join(file);
        if !self.plan.folders_read_once() || self.is_assumed_new(&path) || !self.is_named_by_patterns_alone(file) {
            return self.there(&path);
        }
        self.folders.held(&path)
    }

    /// Whether a pattern target makes `file` and nothing but patterns gives its name. The
    /// build then removes it at the end, or keeps every file of that pattern. One it keeps
    /// otherwise, or whose own name is among the precious ones, has a line that names it
    /// (`.SECONDARY: mid.txt`), as has one that is no [`ArtefactPlan::intermediate`]
    /// (`.INTERMEDIATE: mid.txt`): behind another, such a file is on the way to others even
    /// while it is there.
    ///
    /// [`ArtefactPlan::intermediate`]: crate::plan::ArtefactPlan::intermediate
    pub(super) fn is_named_by_patterns_alone(&self, file: &str) -> bool {
        let is_kept_by_name = || {
            self.plan.precious.iter().any(|name| super::names_one_file(self, name, file))
                || !self.plan.transient_targets.iter().any(|t| t == file) && !self.is_precious(file).unwrap_or(false)
        };
        self.target(file).is_some_and(|a| a.intermediate)
            && self.pattern_made().is_ok_and(|made| made.maker(file).is_some())
            && !is_kept_by_name()
    }
}
