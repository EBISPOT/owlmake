//! `kgcl:apply` — make the changes a KGCL patch states to an ontology ([`crate::kgcl`]).
//!
//! All the changes are worked out against the ontology as it came and made together. One
//! that cannot be made, because the ontology has no such node, label or edge, is rejected:
//! it is told of, and goes with the reason to the file `--reject-file` names, which is
//! `PATCH.rej` beside the first `--kgcl-file` where none is named. The others are made all
//! the same, unless `--no-partial-apply` is given; with `--fail-on-reject` the command
//! fails.
//!
//! A class or property that is created with a label alone gets the lowest free ID of a range:
//! the one `--auto-id-prefix` and `--auto-id-min` state, or one of an `*-idranges.owl` file,
//! which is that of the folder where there is one, and the range of `kgcl` or `ontobot` in it
//! where none is named. With `--auto-id-temp-prefix` it gets one for the time being, which
//! `kgcl:mint` replaces.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;

use crate::cmd::reason::{log_error, ReasonerKind};
use crate::cmd::CommonArgs;
use crate::kgcl::apply::Patcher;
use crate::kgcl::deprecate::Profile;
use crate::kgcl::{apply, ids, reader, write, Change, Prefixes};
use crate::model::Model;

const NAME: &str = "kgcl:apply";
/// Whose range is taken where a file of ranges is not told whose to give.
const OWNERS: [&str; 4] = ["kgcl", "KGCL", "ontobot", "Ontobot"];

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// Make a new ontology of the changes.
    #[arg(short, long)]
    pub create: bool,
    #[command(flatten)]
    pub changes: reader::Given,
    /// Make all the changes or none.
    #[arg(long)]
    pub no_partial_apply: bool,
    /// Write the changes that cannot be made to this file.
    #[arg(short = 'R', long, value_name = "FILE")]
    pub reject_file: Option<PathBuf>,
    /// Write no file of the changes that cannot be made.
    #[arg(long)]
    pub no_reject_file: bool,
    /// Fail if a change cannot be made.
    #[arg(long)]
    pub fail_on_reject: bool,
    /// The reasoner that says what is above what, for `deepen` and `shallow`.
    #[arg(short, long)]
    pub reasoner: Option<String>,
    /// The language of a new text that names none.
    #[arg(short = 'l', long, value_name = "LANG")]
    pub default_new_language: Option<String>,
    /// How to obsolete: `builtin:kgcl` (the default), `builtin:obo`, `builtin:go`,
    /// `builtin:obi`, `builtin:basic` or a YAML file.
    #[arg(long, value_name = "PROFILE")]
    pub deprecation_profile: Option<String>,
    /// The first number a new node may get.
    #[arg(long, value_name = "NUMBER")]
    pub auto_id_min: Option<i64>,
    /// The number above the last one a new node may get (default: 1000 numbers).
    #[arg(long, value_name = "NUMBER")]
    pub auto_id_max: Option<i64>,
    /// How many digits the ID of a new node has (default: 7).
    #[arg(long, value_name = "DIGITS")]
    pub auto_id_width: Option<usize>,
    /// What the IRI of a new node begins with.
    #[arg(long, value_name = "IRI")]
    pub auto_id_prefix: Option<String>,
    /// What the IRI of a new node begins with, for the time being.
    #[arg(long, value_name = "IRI")]
    pub auto_id_temp_prefix: Option<String>,
    /// The file of ID ranges to take the ID of a new node from.
    #[arg(long, value_name = "FILE")]
    pub auto_id_range_file: Option<PathBuf>,
    /// Whose range of that file to take it from.
    #[arg(long, value_name = "NAME")]
    pub auto_id_range_name: Option<String>,
    #[command(flatten)]
    pub common: CommonArgs,
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut model = match args.create {
        true => {
            args.common.activate();
            let mut model = Model::new();
            model.new_document_format();
            model.made_anew();
            model
        }
        false => crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?,
    };
    let declared = Prefixes::declared(&model);
    args.common.apply(&mut model)?;
    let prefixes = declared.beside(&model.context);
    let mut changes = args.changes.read(&model, &prefixes, NAME)?;
    let profile = args.deprecation_profile.as_ref().map(|name| Profile::named(name, &prefixes)).transpose()?;
    let reasoner = ReasonerKind::parse(args.reasoner.as_deref().unwrap_or("elk"))?;
    if let Some(lang) = &args.default_new_language {
        for change in changes.iter_mut().filter(|change| change.what.is_of_a_node()) {
            if change.new.lang.is_none() && change.new.datatype.is_none() {
                change.new.lang = Some(lang.clone());
            }
        }
    }
    if !changes.is_empty() {
        ids::allocate(&mut changes, ids(args)?.as_ref(), apply::names(&model)).map_err(anyhow::Error::msg)?;
    }

    let mut patcher = Patcher::new(&model, profile.unwrap_or_default(), reasoner);
    let edits: Vec<_> = changes.iter().flat_map(|change| patcher.edits(change)).collect();
    let rejected = std::mem::take(&mut patcher.rejected);
    drop(patcher);
    if !rejected.is_empty() {
        rejected.iter().for_each(|(_, reason)| log_error(NAME, &format!("KGCL apply error: {reason}")));
        if let Some(file) = reject_file(args) {
            std::fs::write(&file, patch_of(&rejected, &prefixes)).with_context(|| format!("writing {}", file.display()))?;
        }
        if args.fail_on_reject {
            bail!("Some changes could not be applied");
        }
    }
    if rejected.is_empty() || !args.no_partial_apply {
        crate::changes::make(&mut model, edits);
    }
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

fn reject_file(args: &Args) -> Option<PathBuf> {
    if args.no_reject_file {
        return None;
    }
    args.reject_file.clone().or_else(|| {
        let mut beside = args.changes.kgcl_file.first()?.clone().into_os_string();
        beside.push(".rej");
        Some(beside.into())
    })
}

/// The changes that were rejected, each under the reason.
fn patch_of(rejected: &[(Change, String)], prefixes: &Prefixes) -> String {
    let told = rejected.iter().map(|(change, reason)| match write::line(change, prefixes) {
        Some(line) => format!("# {reason}\n{line}\n"),
        None => format!("# {reason}\n"),
    });
    told.collect()
}

/// Where a node that is created with a label alone gets its ID, if anywhere.
fn ids(args: &Args) -> Result<Option<ids::Source>> {
    if let Some(prefix) = &args.auto_id_prefix {
        let Some(low) = args.auto_id_min else { bail!("Missing --auto-id-min option for auto-assigned IDs") };
        let range = ids::Range::stated(prefix, low, args.auto_id_max, args.auto_id_width)?;
        return Ok(Some(ids::Source::Range(range)));
    }
    if let Some(prefix) = &args.auto_id_temp_prefix {
        return Ok(Some(ids::Source::ForTheTimeBeing { prefix: prefix.clone() }));
    }
    let asked = args.auto_id_range_file.is_some() || args.auto_id_range_name.is_some();
    let Some(file) = args.auto_id_range_file.clone().or_else(ids::policy_here) else {
        if asked {
            bail!("there is no one *-idranges.owl file here: name it with --auto-id-range-file");
        }
        return Ok(None);
    };
    let range = match &args.auto_id_range_name {
        Some(name) => ids::Range::of_a_policy(&file, &[name]),
        None => ids::Range::of_a_policy(&file, &OWNERS),
    };
    match range {
        Err(e) if asked => Err(e),
        range => Ok(range.ok().map(ids::Source::Range)),
    }
}
