//! `validate-profile` — check an ontology against an OWL 2 profile
//! (`--profile EL|QL|RL|DL`).

use std::path::PathBuf;

use anyhow::bail;
use clap::Args as ClapArgs;

use crate::profile::{self, Profile};

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// OWL profile to validate against: DL, EL, RL, QL, or Full. `Full` accepts
    /// any OWL 2 ontology (no restrictions). Required — there is no default.
    #[arg(short = 'p', long)]
    pub profile: Option<String>,
    /// Optional report output file (defaults to stdout).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> anyhow::Result<Option<crate::model::Model>> {
    // `--profile` has no default: a recipe that lost its `--profile DL` (or a
    // hand-run command that forgot it) must fail rather than silently validate
    // against some other profile — each profile has its own check set here (DL runs
    // a global non-simple-property pass the others never run, and their per-axiom
    // checks are not a subset of DL's), so a defaulted answer would not even be
    // conservative. Checked before the input is loaded.
    let Some(profile_name) = args.profile.as_deref() else {
        bail!("MISSING PROFILE ERROR a profile is required: --profile DL, EL, QL, RL or Full");
    };
    let profile = Profile::parse(profile_name).ok_or_else(|| {
        anyhow::anyhow!("INVALID PROFILE ERROR unknown profile: {profile_name}")
    })?;
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;

    let (root, imports) = crate::cmd::closure_documents(&model)?;
    // An ontology with no IRI is named by the number of ontology IDs reading it
    // had made.
    let format = args.input.as_deref().and_then(|p| crate::io::format_of(p).ok());
    let unnamed = format!("Anonymous-{}", 2 + crate::cmd::diff::ids_read(format, true));
    let violations = profile::violations(&root, &imports, &unnamed, profile);

    // A failing profile check prints this report, so it IS the error message a
    // curator reads — the wording and layout are part of the command's contract.
    let report = profile::report(profile, &violations);
    match &args.output {
        Some(p) => std::fs::write(p, &report)?,
        None => println!("{report}"),
    }

    if !violations.is_empty() {
        let (iri, _) = crate::build::model_ontology_id(&root);
        bail!(
            "PROFILE VIOLATION ERROR {} violates profile {}",
            iri.as_deref().unwrap_or("null"),
            profile_name.to_uppercase()
        );
    }
    Ok(Some(model))
}
