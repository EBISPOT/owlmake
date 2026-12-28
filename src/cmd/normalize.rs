//! `normalize` — declare the annotation properties an ontology's own metadata
//! uses, merge its axioms that differ only in their annotations, and say where it
//! came from.
//!
//! A run makes the normalizations it asks for and no other:
//!
//!  * `--merge-axioms true` merges the axioms that are the same but for their
//!    annotations, as `repair --merge-axiom-annotations true` does. It comes first.
//!  * `--subset-decls true`: every IRI used as a value of `oboInOwl:inSubset` gets
//!    `SubAnnotationPropertyOf(<subset>, oboInOwl:SubsetProperty)`.
//!  * `--synonym-decls true`: every IRI used as a value of `oboInOwl:hasSynonymType`
//!    gets `SubAnnotationPropertyOf(<type>, oboInOwl:SynonymTypeProperty)`.
//!  * `--add-source true` records where the ontology came from as an ontology
//!    annotation `dc:source <version IRI>` — nothing at all when it has no
//!    version IRI. Every import module carries one: `normalize --add-source true`
//!    runs on the mirror, and `extract --copy-ontology-annotations true` carries
//!    the annotation into the module.
//!
//! `--all` asks for the first three, but for one that is given `false` beside it.
//!
//! Only IRIs in the `--base-iri` namespace(s) are declared, and in the ones
//! declared whatever a run names ([`BASE_IRIS`]). What an import says is neither
//! merged nor declared.

use std::collections::BTreeSet;
use std::path::PathBuf;

use clap::Args as ClapArgs;
use horned_owl::model::{
    Annotation, AnnotationValue, Component, MutableOntology, SubAnnotationPropertyOf,
};

const IN_SUBSET: &str = "http://www.geneontology.org/formats/oboInOwl#inSubset";
const HAS_SYNONYM_TYPE: &str = "http://www.geneontology.org/formats/oboInOwl#hasSynonymType";
const SUBSET_PROPERTY: &str = "http://www.geneontology.org/formats/oboInOwl#SubsetProperty";
const SYNONYM_TYPE_PROPERTY: &str =
    "http://www.geneontology.org/formats/oboInOwl#SynonymTypeProperty";
const DC_SOURCE: &str = "http://purl.org/dc/elements/1.1/source";

/// The namespaces whose subsets and synonym types are declared whatever a run
/// names. Biolink's own IRIs begin `https://w3id.org/biolink/`, which the third is
/// not: they are declared where `--base-iri` names their namespace.
const BASE_IRIS: &[&str] = &[
    "http://purl.obolibrary.org/obo/",
    "http://www.ebi.ac.uk/efo/",
    "http://w3id/org/biolink/",
];

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(short, long)]
    pub format: Option<String>,

    /// A namespace whose properties get declarations (repeatable), as an IRI or a
    /// CURIE. Each one is ADDED to the built-in OBO and EFO namespaces rather than
    /// replacing them, so naming one namespace does not stop the others being
    /// declared.
    #[arg(long = "base-iri")]
    pub base_iri: Vec<String>,

    /// Inject `SubAnnotationPropertyOf(.., oboInOwl:SubsetProperty)` for subset
    /// properties (`<bool>`, default false).
    #[arg(long, num_args = 1, value_parser = crate::cmd::BoolParser)]
    pub subset_decls: Option<bool>,

    /// Inject `SubAnnotationPropertyOf(.., oboInOwl:SynonymTypeProperty)` for
    /// synonym-type properties (`<bool>`, default false).
    #[arg(long, num_args = 1, value_parser = crate::cmd::BoolParser)]
    pub synonym_decls: Option<bool>,

    /// Merge the axioms that are the same but for their annotations (`<bool>`,
    /// default false).
    #[arg(long, num_args = 1, value_parser = crate::cmd::BoolParser)]
    pub merge_axioms: Option<bool>,

    /// Annotate the ontology with `dc:source <its version IRI>` (`<bool>`,
    /// default false). A no-op when the ontology has no version IRI.
    #[arg(long, num_args = 1, value_parser = crate::cmd::BoolParser)]
    pub add_source: Option<bool>,

    /// Merge axioms and inject both kinds of declarations, but for any of these
    /// that is given `false`.
    #[arg(short = 'a', long)]
    pub all: bool,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

/// What `normalize` does. The defaults do nothing.
#[derive(Default, Clone)]
pub struct NormalizeOptions {
    /// The namespaces a run names beside the built-in ones, as given.
    pub base_iris: Vec<String>,
    pub merge_axioms: bool,
    pub subset_decls: bool,
    pub synonym_decls: bool,
    pub add_source: bool,
}

impl Args {
    fn options(&self) -> NormalizeOptions {
        NormalizeOptions {
            base_iris: self.base_iri.clone(),
            merge_axioms: self.merge_axioms.unwrap_or(self.all),
            subset_decls: self.subset_decls.unwrap_or(self.all),
            synonym_decls: self.synonym_decls.unwrap_or(self.all),
            add_source: self.add_source.unwrap_or(false),
        }
    }
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> anyhow::Result<Option<crate::model::Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let mut model = normalize_with(model, &args.options())?;
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// Make the normalizations `opts` asks for. The core the command and the build share.
pub fn normalize_with(
    mut model: crate::model::Model,
    opts: &NormalizeOptions,
) -> anyhow::Result<crate::model::Model> {
    let mut bases: Vec<String> = BASE_IRIS.iter().map(|b| b.to_string()).collect();
    for base in &opts.base_iris {
        bases.push(crate::cmd::select::iri(&model, base).ok_or_else(|| {
            anyhow::anyhow!("INVALID IRI ERROR base-iri \"{base}\" is not a valid CURIE or IRI")
        })?);
    }
    let in_base = |iri: &str| bases.iter().any(|b| iri.starts_with(b.as_str()));
    if opts.merge_axioms {
        crate::cmd::repair::merge_axiom_annotations(&mut model);
        model.mark_root_changed();
    }

    let mut subsets: BTreeSet<String> = BTreeSet::new();
    let mut synonym_types: BTreeSet<String> = BTreeSet::new();
    let mut consider = |ann: &Annotation<crate::model::Str>| {
        if let AnnotationValue::IRI(iri) = &ann.av {
            let v = iri.as_ref();
            if !in_base(v) {
                return;
            }
            match ann.ap.0.as_ref() {
                IN_SUBSET => {
                    subsets.insert(v.to_string());
                }
                HAS_SYNONYM_TYPE => {
                    synonym_types.insert(v.to_string());
                }
                _ => {}
            }
        }
    };

    for ac in model.ont.iter().filter(|ac| !model.imported_components.contains(*ac)) {
        // Axiom annotations (e.g. `Annotation(hasSynonymType <type>)` on a synonym
        // assertion, or `Annotation(inSubset <subset>)`).
        for a in &ac.ann {
            consider(a);
        }
        // The assertion itself (`AnnotationAssertion(inSubset <entity> <subset>)`).
        if let Component::AnnotationAssertion(aa) = &ac.component {
            consider(&aa.ann);
        }
    }

    let ap = |iri: &str| horned_owl::model::AnnotationProperty(model.build.iri(iri));
    if !opts.subset_decls {
        subsets.clear();
    }
    if !opts.synonym_decls {
        synonym_types.clear();
    }
    let declared: Vec<_> = [(&subsets, SUBSET_PROPERTY), (&synonym_types, SYNONYM_TYPE_PROPERTY)]
        .into_iter()
        .flat_map(|(properties, parent)| properties.iter().map(move |p| (p, parent)))
        .map(|(p, parent)| Component::SubAnnotationPropertyOf(SubAnnotationPropertyOf { sub: ap(p), sup: ap(parent) }))
        .collect();

    // `--add-source`: `dc:source <version IRI>` as an ontology annotation. Only a
    // version IRI counts, so an unversioned source contributes no annotation at
    // all rather than one naming its ontology IRI.
    if opts.add_source {
        let viri = model.ont.iter().find_map(|ac| match &ac.component {
            Component::OntologyID(id) => id.viri.as_ref().map(|i| i.as_ref().to_string()),
            _ => None,
        });
        if let Some(viri) = viri {
            let prop = ap(DC_SOURCE);
            model.ont.insert(Component::OntologyAnnotation(
                horned_owl::model::OntologyAnnotation(Annotation {
                    ann: Default::default(),
                    ap: prop.clone(),
                    av: AnnotationValue::IRI(model.build.iri(viri.as_str())),
                }),
            ));
            model.ont.insert(Component::DeclareAnnotationProperty(
                horned_owl::model::DeclareAnnotationProperty(prop),
            ));
        }
    }

    for axiom in declared {
        model.assert_own(axiom);
    }
    if opts.subset_decls || opts.synonym_decls {
        status!(
            "normalize: declared {} subset + {} synonym-type property(ies)",
            subsets.len(),
            synonym_types.len()
        );
    }
    Ok(model)
}
