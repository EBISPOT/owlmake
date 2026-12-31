//! `odk:import` — change what an ontology says it imports.
//!
//! `--add` declares an import and `--remove` takes one out, each by the IRI as it is
//! written: a CURIE is not expanded. With `--exclusive true` the imports added are all
//! the ontology has. Everything added is added first, so an import that is added and
//! removed is not there.
//!
//! An import added is not read, so it may name an ontology that is yet to be made. A
//! command after this one that works on the imports reads it then, and fails where it
//! cannot be found.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::Result;
use clap::Args as ClapArgs;
use horned_owl::model::{AnnotatedComponent, Component, Import, MutableOntology};

use crate::cmd::{CommonArgs, Switch, SwitchParser};
use crate::model::{Model, Str};

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// Import this ontology as well (IRI, repeatable).
    #[arg(long, value_name = "IRI")]
    pub add: Vec<String>,
    /// Do not import this ontology (IRI, repeatable).
    #[arg(long, value_name = "IRI")]
    pub remove: Vec<String>,
    /// Import nothing but what `--add` names (`<bool>`, default false).
    #[arg(long, value_name = "BOOL", num_args = 1, value_parser = SwitchParser)]
    pub exclusive: Option<Switch>,
    #[command(flatten)]
    pub common: CommonArgs,
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load_no_imports(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let imported: BTreeSet<String> = model.imports().into_iter().collect();
    let mut imports = imported.clone();
    if Switch::read(args.exclusive.as_ref(), "exclusive", false)? {
        imports.clear();
    }
    imports.extend(args.add.iter().cloned());
    args.remove.iter().for_each(|iri| {
        imports.remove(iri);
    });
    if imports != imported {
        import(&mut model, &imported, &imports)?;
    }
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// Have `model`, which imports `imported`, import `imports`.
///
/// The ontology is among the ontologies it still imports: what one of them declares it
/// need not, and what only one it imported did it declares itself.
fn import(model: &mut Model, imported: &BTreeSet<String>, imports: &BTreeSet<String>) -> Result<()> {
    let declare = |model: &mut Model, iri: &String| {
        let import: AnnotatedComponent<Str> = Component::Import(Import(model.build.iri(iri.as_str()))).into();
        model.ont.insert(import)
    };
    if !imported.is_subset(imports) {
        let mut kept = Model::new();
        imported.intersection(imports).for_each(|iri| {
            declare(&mut kept, iri);
        });
        if let Some(from) = model.imports_from.clone().filter(|_| kept.len() > 0) {
            let common = CommonArgs { catalog: from.catalog, ..Default::default() };
            common.apply_catalog(&mut kept, from.input.as_deref())?;
        }
        model.imports_closure = kept.imports_closure;
        model.drop_imports();
    }
    imports.iter().for_each(|iri| {
        declare(model, iri);
    });
    if !imports.is_empty() {
        model.imports_closure.get_or_insert_with(Default::default);
    }
    model.imports_apart = None;
    Ok(())
}
