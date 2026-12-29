//! `odk:check` — checks of an ontology that need no reasoner.
//!
//! `--checks deprecated-references` finds what refers to a deprecated entity: each axiom
//! about an entity that is not deprecated itself, and each general class axiom, that has a
//! deprecated one in it. The ontology is taken with all it imports, for what refers to an
//! entity as for whether it is deprecated. With `--base-iri`, only entities whose IRIs begin
//! so are asked about, and a general axiom that has one of them in it.
//!
//! Each reference is named as it is found. The command fails only with `--fail true`; the
//! ontology goes on as it came.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationSubject, AnnotationValue, Component as C, Datatype, Literal,
};

use crate::cmd::reason::{log_error, log_warn};
use crate::cmd::{CommonArgs, Switch, SwitchParser};
use crate::model::{Model, Str};
use crate::sig::{described, kind, typed_signature};

const NAME: &str = "odk:check";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// A check to make: `deprecated-references` (repeatable).
    #[arg(short, long, value_name = "CHECK", required = true)]
    pub checks: Vec<String>,
    /// Ask only about entities in this namespace (CURIE/IRI, repeatable).
    #[arg(long, value_name = "IRI")]
    pub base_iri: Vec<String>,
    /// Fail if a check finds something (`<bool>`, default false).
    #[arg(short = 'x', long, value_name = "BOOL", num_args = 1, value_parser = SwitchParser)]
    pub fail: Option<Switch>,
    #[command(flatten)]
    pub common: CommonArgs,
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let base = args
        .base_iri
        .iter()
        .map(|iri| crate::cmd::annotate::iri(&model, iri, "base-iri"))
        .collect::<Result<Vec<_>>>()?;
    let mut failed = false;
    for check in &args.checks {
        match check.as_str() {
            "deprecated-references" => {
                let found = deprecated_references(&model, &base);
                found.iter().for_each(|reference| log_warn(NAME, reference));
                if !found.is_empty() {
                    log_error(NAME, "The ontology contains references to deprecated entities");
                    failed = true;
                }
            }
            check => bail!("there is no check `{check}` (deprecated-references)"),
        }
    }
    if failed && Switch::read(args.fail.as_ref(), "fail", false)? {
        bail!("{NAME}: the ontology fails a check");
    }
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

type Entity = (u8, String);

/// What refers to a deprecated entity, each reference as it is told of.
fn deprecated_references(model: &Model, base: &[String]) -> Vec<String> {
    let deprecated: HashSet<&str> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            C::AnnotationAssertion(ax) if ax.ann.ap.0.as_ref() == crate::model::OWL_DEPRECATED => match &ax.subject {
                AnnotationSubject::IRI(iri) if crate::model::asserts_deprecated(&ax.ann.av) => Some(iri.as_ref()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let in_base = |iri: &str| base.is_empty() || base.iter().any(|base| iri.starts_with(base.as_str()));
    let mut references: BTreeMap<Entity, Vec<String>> = BTreeMap::new();
    let mut general = Vec::new();
    for ac in model.ont.iter() {
        let Some(about) = described(&ac.component) else { continue };
        let entities = entities(ac);
        let names: Vec<&str> =
            entities.iter().map(|(_, iri)| iri.as_str()).filter(|iri| deprecated.contains(iri)).collect();
        if names.is_empty() {
            continue;
        }
        if about.is_empty() && entities.iter().any(|(_, iri)| in_base(iri)) {
            general.push(format!("A general class axiom references deprecated entities: {}", names.join(", ")));
        }
        for entity in about.into_iter().filter(|(_, iri)| in_base(iri) && !deprecated.contains(iri.as_str())) {
            let told = names.iter().map(|name| format!("{} references deprecated entity {name}", entity.1));
            references.entry(entity.clone()).or_default().extend(told);
        }
    }
    general.sort();
    let mut told: Vec<String> = Vec::new();
    for mut of_one in references.into_values() {
        of_one.sort();
        told.extend(of_one);
    }
    told.extend(general);
    told
}

/// The entities of an axiom, those of its annotations and the types of its literals among
/// them.
fn entities(ac: &AnnotatedComponent<Str>) -> BTreeSet<Entity> {
    use horned_owl::visitor::immutable::{Visit, Walk};
    #[derive(Default)]
    struct Types(BTreeSet<Entity>);
    impl Visit<Str> for Types {
        fn visit_annotation_property(&mut self, p: &horned_owl::model::AnnotationProperty<Str>) {
            self.0.insert((kind::ANNOTATION_PROPERTY, p.0.to_string()));
        }
        fn visit_datatype(&mut self, d: &Datatype<Str>) {
            self.0.insert((kind::DATATYPE, d.0.to_string()));
        }
        fn visit_literal(&mut self, l: &Literal<Str>) {
            if let Literal::Datatype { datatype_iri, .. } = l {
                self.0.insert((kind::DATATYPE, datatype_iri.to_string()));
            }
        }
    }
    fn walked(annotations: &BTreeSet<Annotation<Str>>, walk: &mut Walk<Str, Types>) {
        for annotation in annotations {
            walk.annotation(annotation);
            if let AnnotationValue::Literal(l) = &annotation.av {
                walk.as_mut_visit().visit_literal(l);
            }
            walked(&annotation.ann, walk);
        }
    }
    let mut walk = Walk::new(Types::default());
    walk.component(&ac.component);
    walked(&ac.ann, &mut walk);
    let mut found = walk.into_visit().0;
    found.extend(typed_signature(&ac.component));
    found
}
