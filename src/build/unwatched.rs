//! A system that does not say what the processes of a step start.

use std::path::Path;
use std::process::{Child, Command, ExitStatus};

use anyhow::Result;

pub(super) fn tells() -> bool {
    false
}

pub fn main(_: impl Iterator<Item = std::ffi::OsString>) {}

pub(super) fn held(_: &Path, _: &Path) -> Command {
    unreachable!("no process is held back")
}

pub(super) struct Watched;

impl Watched {
    pub fn wait(self, _: &mut Child) -> Result<ExitStatus> {
        unreachable!("no process is held back")
    }
}

pub(super) fn ended_first(_: &mut Child) -> std::io::Result<Option<ExitStatus>> {
    unreachable!("no process is held back")
}

pub(super) fn let_go(_: u32, _: &Path, _: &Path) -> std::io::Result<Watched> {
    Err(std::io::ErrorKind::Unsupported.into())
}
