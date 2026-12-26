//! Where a release is written: `--outdir`, its `staging` folder, and the move
//! from the one to the other once every file is written.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

const STAGING: &str = "staging";
const LOCK: &str = ".lock";

/// The output folder of a run, with the run's lock on its `staging` folder.
pub(super) struct Outdir {
    base: PathBuf,
    staging: PathBuf,
    allow_overwrite: bool,
}

impl Outdir {
    /// Make `base` and its `staging` folder, take the folder's lock, and empty
    /// it of what an earlier run left. A folder locked by another run is an
    /// error, unless `ignore_lock` says to use it all the same.
    pub fn open(base: &Path, allow_overwrite: bool, ignore_lock: bool) -> Result<Outdir> {
        let staging = base.join(STAGING);
        std::fs::create_dir_all(&staging).with_context(|| format!("creating {}", staging.display()))?;
        let lock = staging.join(LOCK);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if !ignore_lock {
                    bail!("{} is locked by another run ({})", staging.display(), lock.display());
                }
            }
            Err(e) => return Err(e).with_context(|| format!("creating {}", lock.display())),
        }
        let out = Outdir { base: base.to_path_buf(), staging, allow_overwrite };
        out.empty_staging(true)?;
        for folder in ["subsets", "extensions"] {
            let folder = out.staging.join(folder);
            std::fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))?;
        }
        Ok(out)
    }

    /// Delete what `staging` holds, all but the lock with `keep_lock`.
    fn empty_staging(&self, keep_lock: bool) -> Result<()> {
        for entry in std::fs::read_dir(&self.staging).with_context(|| format!("reading {}", self.staging.display()))? {
            let entry = entry?;
            if keep_lock && entry.file_name() == LOCK {
                continue;
            }
            let path = entry.path();
            let removed =
                if entry.file_type()?.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            removed.with_context(|| format!("removing {}", path.display()))?;
        }
        Ok(())
    }

    /// The path the release's file `name` is written to until the release is
    /// whole. A file of that name in the output folder is an error without
    /// `--allow-overwrite`.
    pub fn staged(&self, name: &str) -> Result<PathBuf> {
        let there = self.base.join(name);
        if !self.allow_overwrite && there.is_file() {
            bail!("{} is there already, and --allow-overwrite is not given", there.display());
        }
        let path = self.staging.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        Ok(path)
    }

    /// Write `text` to `name` in the output folder itself. A report is written
    /// so: it says why a run stopped, so it is there whether or not one did.
    pub fn report(&self, name: &str, text: &str) -> Result<()> {
        let path = self.base.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
    }

    /// Put every staged file in its place, and in the folder `releases/<version>`
    /// where one is asked for, and leave `staging` empty.
    pub fn commit(&self, version: Option<&str>) -> Result<()> {
        if let Some(version) = version {
            copy_folder(&self.staging, &self.base.join("releases").join(version))?;
        }
        copy_folder(&self.staging, &self.base)?;
        self.empty_staging(false)
    }

    /// Give the lock up.
    pub fn unlock(&self) {
        let _ = std::fs::remove_file(self.staging.join(LOCK));
    }
}

/// Copy what `from` holds, but its lock, into `to`. Each file and folder keeps
/// its time, so the output folder is as old as the newest file the release put
/// at its top, whatever was there before.
fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).with_context(|| format!("creating {}", to.display()))?;
    for entry in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let entry = entry?;
        if entry.file_name() == LOCK {
            continue;
        }
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copy_folder(&source, &target)?;
        } else {
            std::fs::copy(&source, &target)
                .with_context(|| format!("copying {} to {}", source.display(), target.display()))?;
            keep_time(&source, &target)?;
        }
    }
    keep_time(from, to)
}

/// Give `to` the modification time of `from`.
fn keep_time(from: &Path, to: &Path) -> Result<()> {
    let time = std::fs::metadata(from).and_then(|m| m.modified()).with_context(|| format!("reading {}", from.display()))?;
    std::fs::File::open(to)
        .and_then(|f| f.set_modified(time))
        .with_context(|| format!("dating {}", to.display()))
}
