//! `kgcl:store` — keep the changes of a KGCL patch in an ontology, to be made later.
//!
//! Each is an annotation of the node it is of ([`crate::kgcl::pending`]), dated by the
//! change where it says when it was made and else by the clock. `kgcl:extract` takes them out
//! again. A new synonym, an obsoletion and a new edge can be kept; the command fails for
//! another change, and for one of a node the ontology does not name, and says which.

use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::Args as ClapArgs;

use crate::cmd::reason::{log_error, ReasonerKind};
use crate::cmd::CommonArgs;
use crate::emulation::Behaviour;
use crate::kgcl::{apply, pending, reader, Prefixes};
use crate::model::Model;

const NAME: &str = "kgcl:store";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    #[command(flatten)]
    pub changes: reader::Given,
    /// A reasoner by its name; keeping a change asks it nothing.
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
    let changes = args.changes.read(&model, &prefixes, NAME)?;
    ReasonerKind::parse(args.reasoner.as_deref().unwrap_or("elk"))?;
    let names = match Behaviour::ChangesNameOwnTermsAlone.is_reproduced() {
        true => apply::names_of(apply::own(&model)),
        false => apply::names(&model),
    };
    let now = jiff::Zoned::now();
    let (mut edits, mut refused) = (Vec::new(), false);
    for change in &changes {
        match pending::keep(&model, &names, change, &now, &prefixes) {
            Ok(edit) => edits.push(edit),
            Err(reason) => {
                log_error(NAME, &reason);
                refused = true;
            }
        }
    }
    if refused {
        bail!("Some changes could not be stored");
    }
    crate::changes::make(&mut model, edits);
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}
