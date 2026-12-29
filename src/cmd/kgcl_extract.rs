//! `kgcl:extract` — take out of an ontology the changes `kgcl:store` keeps in it.
//!
//! They go from the ontology to a KGCL file, a YAML file, or into the ontology itself with
//! `--apply`; with none of these they are gone. A change that says no date stays where it
//! is, and so does one made less than `--older-than` days ago. One that cannot be applied
//! stays too, and is told of. Where there is none to take out no file is written.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Args as ClapArgs;

use crate::changes::{self, Change as Edit};
use crate::cmd::reason::{log_error, ReasonerKind};
use crate::cmd::CommonArgs;
use crate::kgcl::apply::Patcher;
use crate::kgcl::deprecate::Profile;
use crate::kgcl::{pending, write, yaml, Change, Prefixes};
use crate::model::Model;

const NAME: &str = "kgcl:extract";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// Write the changes to this file, in KGCL.
    #[arg(short = 'K', long, value_name = "FILE")]
    pub kgcl_file: Option<PathBuf>,
    /// Write the changes to this file, as a YAML list.
    #[arg(short = 'Y', long, value_name = "FILE")]
    pub yaml_file: Option<PathBuf>,
    /// Make the changes to the ontology.
    #[arg(long)]
    pub apply: bool,
    /// Take out only changes that are more than this many days old.
    #[arg(long, value_name = "DAYS")]
    pub older_than: Option<i32>,
    /// The reasoner `--apply` asks.
    #[arg(short, long)]
    pub reasoner: Option<String>,
    #[command(flatten)]
    pub common: CommonArgs,
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    let declared = Prefixes::declared(&model);
    args.common.apply(&mut model)?;
    let prefixes = declared.beside(&model.context);
    let days = jiff::Span::new().try_days(args.older_than.unwrap_or(0))?;
    let before = jiff::Zoned::now().checked_sub(days).context("--older-than goes back too far")?;
    let kept = pending::kept(&model, &before);
    if !kept.is_empty() {
        crate::status!("Extracted {} pending change(s)", kept.len());
        let extracted: Vec<Change> = kept.iter().map(|(change, _)| change.clone()).collect();
        if let Some(file) = &args.kgcl_file {
            let whole = Prefixes::default();
            let lines = extracted.iter().filter_map(|change| write::line(change, &whole)).map(|line| line + "\n");
            std::fs::write(file, lines.collect::<String>()).with_context(|| format!("writing {}", file.display()))?;
        }
        if let Some(file) = &args.yaml_file {
            let text = yaml::write(&extracted, &prefixes);
            std::fs::write(file, text).with_context(|| format!("writing {}", file.display()))?;
        }
        changes::make(&mut model, kept.iter().map(|(_, axiom)| Edit::Remove(axiom.clone())).collect());
    }
    if args.apply {
        let reasoner = ReasonerKind::parse(args.reasoner.as_deref().unwrap_or("elk"))?;
        let mut patcher = Patcher::new(&model, Profile::default(), reasoner);
        let mut edits = Vec::new();
        for (change, axiom) in &kept {
            let rejected = patcher.rejected.len();
            edits.extend(patcher.edits(change));
            if patcher.rejected.len() > rejected {
                edits.push(Edit::Add(axiom.clone()));
            }
        }
        let rejected = std::mem::take(&mut patcher.rejected);
        drop(patcher);
        for (_, reason) in &rejected {
            log_error(NAME, &format!("KGCL apply error: {reason}; the change stays pending"));
        }
        changes::make(&mut model, edits);
    }
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}
