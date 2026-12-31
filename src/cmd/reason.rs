//! `reason` — classify an ontology and assert the inferred axioms.
//!
//! By default this checks coherence (no unsatisfiable classes) and asserts the
//! transitive reduction of inferred SubClassOf axioms. The full option set is
//! available: axiom generators (subsumptions, equivalences, class assertions
//! and object property assertions), indirect inference, tautology/owl:Thing/
//! duplicate/external exclusion, equivalent-class policy, new-ontology output,
//! redundant-axiom removal, and unsatisfiable dumping.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{
    Annotation, AnnotatedComponent, AnnotationValue, ClassAssertion, ClassExpression as CE,
    Component, DataPropertyAssertion, EquivalentClasses, Individual, Literal, MutableOntology, ObjectPropertyAssertion,
    ObjectPropertyExpression as OPE, SubClassOf,
};

use crate::emulation::Behaviour;
use crate::model::Model;
use crate::reason::told::Told;
use crate::reason::{Datatypes, Reading, Reasoner};

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";
const OWL_TOP_OBJECT_PROPERTY: &str = "http://www.w3.org/2002/07/owl#topObjectProperty";
const OWL_BOTTOM_OBJECT_PROPERTY: &str = "http://www.w3.org/2002/07/owl#bottomObjectProperty";

#[derive(ClapArgs)]
pub struct Args {
    /// Input ontology path.
    #[arg(short, long)]
    pub input: Option<PathBuf>,

    /// Output ontology path.
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Output format (overrides inference from the output extension).
    #[arg(short, long)]
    pub format: Option<String>,

    /// Reasoner to use. `elk` uses the built-in EL reasoner, and is what CL,
    /// UBERON and MONDO classify their releases with. `emr` is that reasoner over
    /// superclass expressions too: with the `SubClass` axioms it asserts each
    /// class's inferred `p some C` superclasses. `owlmake` is it with sound
    /// union-elimination, which is more complete on disjunctions. `structural`
    /// takes the hierarchy as it is asserted. `whelk` uses the whelk-rs EL
    /// reasoner. `hermit`/`jfact` use the hermit-rs OWL 2 DL reasoner (full
    /// SROIQ(D), for non-EL inputs).
    #[arg(short = 'r', long, default_value = "elk")]
    pub reasoner: String,

    /// Annotate asserted inferred axioms with `is_inferred true` (`true` or
    /// `yes` in any case).
    #[arg(short = 'a', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub annotate_inferred_axioms: Option<bool>,

    /// Inference types to assert: `SubClass`, `EquivalentClass`,
    /// `ClassAssertion`, `PropertyAssertion`, separated by spaces or commas. The
    /// first list given is the one read. Default: `SubClass`.
    #[arg(short = 'A', long, value_delimiter = ',')]
    pub axiom_generators: Vec<String>,

    /// The properties whose inferred assertions the `PropertyAssertion` generator
    /// asserts, as IRIs or CURIEs. Repeatable / comma-separated. Default: every named
    /// property in the signature. `elk` and `emr` infer no assertion of a property;
    /// `owlmake`, `whelk`, `hermit` and `jfact` do.
    #[arg(long, value_delimiter = ',')]
    pub properties: Vec<String>,

    /// Assert all (indirect) subsumptions, not just the direct ones (`true` or
    /// `yes` in any case).
    #[arg(short = 'd', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub include_indirect: Option<bool>,

    /// Equivalent-class policy: `all` (allow), `none` (error on any inferred
    /// equivalence) or `asserted-only` (error only on an inferred equivalence
    /// that is not already asserted). `true`/`false` alias `all`/`none`.
    #[arg(short = 'e', long, default_value = "all")]
    pub equivalent_classes_allowed: String,

    /// Output a NEW ontology containing only the inferred axioms (`true` or
    /// `yes` in any case).
    #[arg(short = 'n', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub create_new_ontology: Option<bool>,

    /// Like --create-new-ontology, also copying entity annotations (`true` or
    /// `yes` in any case).
    #[arg(short = 'm', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub create_new_ontology_with_annotations: Option<bool>,

    /// Preserve annotated axioms when removing redundant ones (`true` or `yes`
    /// in any case).
    #[arg(short = 'p', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub preserve_annotated_axioms: Option<bool>,

    /// After asserting, remove redundant SubClassOf axioms (run reduce)
    /// (`true` or `yes` in any case).
    #[arg(short = 's', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub remove_redundant_subclass_axioms: Option<bool>,

    /// Exclude tautologies from output: `structural` or `all`.
    #[arg(short = 't', long)]
    pub exclude_tautologies: Option<String>,

    /// Do not assert subsumptions whose superclass is owl:Thing (`true` or
    /// `yes` in any case).
    #[arg(short = 'T', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub exclude_owl_thing: Option<bool>,

    /// Do not assert an axiom already present in the ontology (`true` or `yes`
    /// in any case; default false, so an inferred edge can still be annotated).
    #[arg(short = 'x', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub exclude_duplicate_axioms: Option<bool>,

    /// Do not assert axioms whose subject is an external (undeclared) entity
    /// (`true` or `yes` in any case).
    #[arg(short = 'X', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub exclude_external_entities: Option<bool>,

    /// Write the unsatisfiable classes to this file.
    #[arg(short = 'D', long, value_name = "FILE")]
    pub dump_unsatisfiable: Option<PathBuf>,

    /// Do not fail when the ontology is incoherent; report only (owlmake extension).
    #[arg(long)]
    pub allow_incoherent: bool,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

/// The `--equivalent-classes-allowed` policy.
///
/// The accepted values are `true`, `false`, `all`, `none` and `asserted-only`.
/// `asserted-only` is the value the reasoning QC of OBA, CL and UBERON all
/// choose, so it has to be recognised in its own right: collapsing it into
/// `all` would leave the check passing unconditionally.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EquivMode {
    /// Allow any inferred equivalence (`all`/`true`; the default).
    All,
    /// Fail if the reasoner infers *any* equivalent-class pair (`none`/`false`).
    None,
    /// Fail only on an inferred equivalence that is **not already asserted** in
    /// the input. OBA's three inferred pairs are all asserted in its import
    /// closure, so `none` would break its build while `asserted-only` still
    /// catches a *newly* collapsed pair — the actual logic error.
    AssertedOnly,
}

impl EquivMode {
    /// Parse an `-e/--equivalent-classes-allowed` value, erroring on anything
    /// else. An unrecognised value must not fall through to `all`: that would
    /// silently disable the equivalence check, so a typo would look like a
    /// clean run.
    pub fn parse(s: &str) -> Result<EquivMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" | "true" => Ok(EquivMode::All),
            "none" | "false" => Ok(EquivMode::None),
            "asserted-only" | "assertedonly" => Ok(EquivMode::AssertedOnly),
            other => bail!(
                "Invalid Equivalent Classes Allowed Error: '{other}' is not a valid \
                 --equivalent-classes-allowed value (must be one of: true, false, all, none, asserted-only)"
            ),
        }
    }
}

/// A `--reasoner` choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReasonerKind {
    /// `elk` — the default, served by the built-in EL engine.
    Elk,
    /// owlmake's own EL engine with sound union-elimination (an extension).
    Owlmake,
    /// `whelk` — the whelk-rs EL engine; CL classifies with it.
    Whelk,
    /// hermit-rs (full OWL 2 DL).
    Hermit,
    /// `jfact` — served by the same OWL 2 DL engine.
    JFact,
    /// `emr` — expression materialization over an EL classification.
    Emr,
    /// `structural` — the told (asserted) class hierarchy, with no reasoning.
    Structural,
}

impl ReasonerKind {
    /// Parse a `--reasoner` name, trimmed and case-insensitively, for a
    /// command that classifies with it directly (`reason`, `explain`), erroring
    /// on anything that is not one of the accepted names. Falling back to the
    /// EL engine with a `note:` line would let `--reasoner hermit` misspelled as
    /// `--reasoner hermitt` classify in EL and report success on an ontology
    /// only a DL reasoner can refute.
    pub fn parse(name: &str) -> Result<ReasonerKind> {
        let name = name.trim().to_lowercase();
        match name.as_str() {
            "elk" => Ok(ReasonerKind::Elk),
            "owlmake" => Ok(ReasonerKind::Owlmake),
            "whelk" => Ok(ReasonerKind::Whelk),
            "hermit" => Ok(ReasonerKind::Hermit),
            "jfact" => Ok(ReasonerKind::JFact),
            "emr" => Ok(ReasonerKind::Emr),
            "structural" => Ok(ReasonerKind::Structural),
            _ => bail!("INVALID REASONER ERROR unknown reasoner: {name}"),
        }
    }

    /// Parse a `--reasoner` name for a command that takes a reasoner but is no
    /// classification itself (`materialize`, `reduce`): `emr` is not one of
    /// its names.
    pub fn parse_without_emr(name: &str) -> Result<ReasonerKind> {
        match ReasonerKind::parse(name)? {
            ReasonerKind::Emr => bail!("INVALID REASONER ERROR unknown reasoner: emr"),
            kind => Ok(kind),
        }
    }

    /// Whether `model` is consistent, and its unsatisfiable classes, as this
    /// reasoner finds them.
    pub(crate) fn unsatisfiable_classes(self, model: &Model) -> Result<(bool, Vec<String>)> {
        let found = classify(
            model,
            self,
            false,
            false,
            Types::None,
            false,
            &HashSet::new(),
            PropertyCheck::None,
            self.datatypes(false),
            self.reading(),
        )?;
        Ok((found.consistent, found.unsat))
    }

    /// How this reasoner finds the unsatisfiable object properties. With
    /// `materializing`, it is wrapped for expression materialization, as
    /// `emr` is the EL reasoner wrapped: the wrapper's property hierarchy is
    /// the wrapped reasoner's, which for the EL reasoner is the told one.
    pub(crate) fn property_check(self, materializing: bool) -> PropertyCheck {
        match self {
            ReasonerKind::Elk | ReasonerKind::Owlmake if !materializing => PropertyCheck::Probe,
            ReasonerKind::Whelk => PropertyCheck::Probe,
            ReasonerKind::Elk | ReasonerKind::Owlmake | ReasonerKind::Emr | ReasonerKind::JFact => {
                PropertyCheck::Told
            }
            ReasonerKind::Hermit => PropertyCheck::BottomNode,
            ReasonerKind::Structural => PropertyCheck::None,
        }
    }

    /// What the reasoner does with a datatype outside the OWL 2 datatype map.
    /// HermiT refuses one when it is wrapped for expression materialization, and
    /// reads past it everywhere else, as its reasoner factory does; JFact always
    /// reads past it. The other reasoners read no datatypes.
    pub(crate) fn datatypes(self, materializing: bool) -> Datatypes {
        if materializing && self == ReasonerKind::Hermit {
            Datatypes::Strict
        } else {
            Datatypes::Lenient
        }
    }

    /// How the reasoner reads a SWRL rule and an anonymous individual: `jfact`
    /// reads past every rule and takes an anonymous individual anywhere, and
    /// `hermit` takes each rule as DL-safe and an anonymous individual where OWL 2
    /// DL allows one.
    pub(crate) fn reading(self) -> Reading {
        if self == ReasonerKind::JFact {
            Reading::JFact
        } else {
            Reading::Hermit
        }
    }

    /// The DL reasoner this kind names over `model`, reading datatypes as it
    /// does everywhere but materialization, and rules and anonymous individuals as
    /// it does.
    pub(crate) fn dl_reasoner(self, model: &Model) -> crate::reason::DlReasoner {
        crate::reason::DlReasoner::classify_with(model, self.datatypes(false), self.reading())
    }

    /// Whether classification runs on the built-in EL engine, which can take
    /// ownership of the model and free it before saturating.
    pub(crate) fn is_builtin_el(self) -> bool {
        matches!(self, ReasonerKind::Elk | ReasonerKind::Owlmake | ReasonerKind::Emr)
    }

    /// Whether the reasoner infers how the ontology's individuals are related and what
    /// values they have, which the `PropertyAssertion` generator asks it for.
    fn relates_individuals(self) -> bool {
        !matches!(self, ReasonerKind::Elk | ReasonerKind::Emr)
    }

    /// Whether asking this reasoner for the unsatisfiable classes of an
    /// ontology it finds inconsistent is an error: it is for every reasoner but
    /// whelk and the told hierarchy, which answer with what they derived.
    pub(crate) fn refuses_inconsistent_ontology(self) -> bool {
        !matches!(self, ReasonerKind::Whelk | ReasonerKind::Structural)
    }

    /// Whether the reasoner reads the whole ontology as it is made, before it
    /// is asked anything, and so can refuse one then: hermit checks its
    /// property restrictions and datatypes, and whelk classifies.
    pub(crate) fn reads_ontology_when_made(self) -> bool {
        matches!(self, ReasonerKind::Hermit | ReasonerKind::Whelk)
    }
}

/// Whether `kind` finds `model` consistent, and the named classes it finds
/// unsatisfiable.
pub(crate) fn coherence(model: &Model, kind: ReasonerKind) -> Result<(bool, Vec<String>)> {
    let cls = classify(
        model,
        kind,
        false,
        false,
        Types::None,
        false,
        &HashSet::new(),
        PropertyCheck::None,
        kind.datatypes(false),
        kind.reading(),
    )?;
    Ok((cls.consistent, cls.unsat))
}

/// What a reasoner finds of an ontology's named classes ([`named_superclasses`]).
pub(crate) struct NamedSuperclasses {
    pub consistent: bool,
    pub unsatisfiable: Vec<String>,
    /// Every pair of distinct named classes the first of which is a subclass of
    /// the second, equivalent classes both ways round and neither `owl:Thing`
    /// nor `owl:Nothing` in any.
    pub pairs: Vec<(String, String)>,
    /// The named classes equivalent to `owl:Thing`.
    pub top: Vec<String>,
}

/// Every named superclass `kind` finds each named class of `model` to have, as `owltools`
/// asks it.
pub(crate) fn named_superclasses(model: &Model, kind: ReasonerKind) -> Result<NamedSuperclasses> {
    let reading = match kind.reading() {
        Reading::Hermit => Reading::HermitOfOwltools,
        reading => reading,
    };
    let cls = classify(
        model,
        kind,
        true,
        false,
        Types::None,
        false,
        &HashSet::new(),
        PropertyCheck::None,
        kind.datatypes(false),
        reading,
    )?;
    Ok(NamedSuperclasses { consistent: cls.consistent, unsatisfiable: cls.unsat, pairs: cls.all, top: cls.top })
}

/// How a reasoner finds the object properties that are unsatisfiable — those
/// whose every use makes a class unsatisfiable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PropertyCheck {
    /// A probe class `P ⊑ ∃p.⊤` per object property in the signature,
    /// classified with the ontology: `p` is unsatisfiable when its probe is.
    Probe,
    /// The bottom node of the classified object-property hierarchy.
    BottomNode,
    /// The told sub-properties of `owl:bottomObjectProperty`, directly or
    /// through other properties: the bottom node of a told property hierarchy.
    Told,
    /// No property is ever unsatisfiable (`structural`).
    None,
}

/// The `--axiom-generators` names. All fourteen are recognised; the ten
/// owlmake has no inference for are a hard error, because a name that generated
/// **no** axioms and still exited 0 would turn `reason` into an expensive no-op.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AxiomGenerator {
    SubClass,
    EquivalentClass,
    DisjointClasses,
    ClassAssertion,
    PropertyAssertion,
    EquivalentObjectProperty,
    InverseObjectProperties,
    ObjectPropertyCharacteristic,
    SubObjectProperty,
    ObjectPropertyRange,
    ObjectPropertyDomain,
    EquivalentDataProperties,
    SubDataProperty,
    DataPropertyCharacteristic,
}

impl AxiomGenerator {
    /// Parse one generator name. Matching is case-insensitive and ignores `-`/`_`
    /// so `EquivalentClass`, `equivalent-class` and the plural
    /// `equivalent-classes` all land on the same generator.
    fn parse(name: &str) -> Result<AxiomGenerator> {
        let norm: String = name
            .chars()
            .filter(|c| *c != '-' && *c != '_')
            .flat_map(|c| c.to_lowercase())
            .collect();
        Ok(match norm.as_str() {
            "subclass" | "subclassof" | "subclasses" => AxiomGenerator::SubClass,
            "equivalentclass" | "equivalentclasses" => AxiomGenerator::EquivalentClass,
            "disjointclasses" | "disjointclass" => AxiomGenerator::DisjointClasses,
            "classassertion" | "classassertions" => AxiomGenerator::ClassAssertion,
            "propertyassertion" | "propertyassertions" => AxiomGenerator::PropertyAssertion,
            "equivalentobjectproperty" | "equivalentobjectproperties" => {
                AxiomGenerator::EquivalentObjectProperty
            }
            "inverseobjectproperties" | "inverseobjectproperty" => {
                AxiomGenerator::InverseObjectProperties
            }
            "objectpropertycharacteristic" | "objectpropertycharacteristics" => {
                AxiomGenerator::ObjectPropertyCharacteristic
            }
            "subobjectproperty" | "subobjectproperties" => AxiomGenerator::SubObjectProperty,
            "objectpropertyrange" | "objectpropertyranges" => AxiomGenerator::ObjectPropertyRange,
            "objectpropertydomain" | "objectpropertydomains" => AxiomGenerator::ObjectPropertyDomain,
            "equivalentdataproperties" | "equivalentdataproperty" => {
                AxiomGenerator::EquivalentDataProperties
            }
            "subdataproperty" | "subdataproperties" => AxiomGenerator::SubDataProperty,
            "datapropertycharacteristic" | "datapropertycharacteristics" => {
                AxiomGenerator::DataPropertyCharacteristic
            }
            other => bail!(
                "Invalid Axiom Generator Error: unknown --axiom-generators value '{other}' \
                 (expected one of: SubClass, EquivalentClass, DisjointClasses, ClassAssertion, \
                 PropertyAssertion, EquivalentObjectProperty, InverseObjectProperties, \
                 ObjectPropertyCharacteristic, SubObjectProperty, ObjectPropertyRange, \
                 ObjectPropertyDomain, EquivalentDataProperties, SubDataProperty, \
                 DataPropertyCharacteristic)",
                other = other
            ),
        })
    }

    /// The canonical spelling of a generator, used in the "not implemented" error.
    fn robot_name(self) -> &'static str {
        match self {
            AxiomGenerator::SubClass => "SubClass",
            AxiomGenerator::EquivalentClass => "EquivalentClass",
            AxiomGenerator::DisjointClasses => "DisjointClasses",
            AxiomGenerator::ClassAssertion => "ClassAssertion",
            AxiomGenerator::PropertyAssertion => "PropertyAssertion",
            AxiomGenerator::EquivalentObjectProperty => "EquivalentObjectProperty",
            AxiomGenerator::InverseObjectProperties => "InverseObjectProperties",
            AxiomGenerator::ObjectPropertyCharacteristic => "ObjectPropertyCharacteristic",
            AxiomGenerator::SubObjectProperty => "SubObjectProperty",
            AxiomGenerator::ObjectPropertyRange => "ObjectPropertyRange",
            AxiomGenerator::ObjectPropertyDomain => "ObjectPropertyDomain",
            AxiomGenerator::EquivalentDataProperties => "EquivalentDataProperties",
            AxiomGenerator::SubDataProperty => "SubDataProperty",
            AxiomGenerator::DataPropertyCharacteristic => "DataPropertyCharacteristic",
        }
    }
}

/// Parse and validate `--axiom-generators`; names may be space-separated inside
/// one value as well as comma-separated or repeated. An empty list means the
/// default, `SubClass`.
fn parse_generators(raw: &[String]) -> Result<Vec<AxiomGenerator>> {
    if raw.is_empty() {
        return Ok(vec![AxiomGenerator::SubClass]);
    }
    let mut out = Vec::new();
    for g in raw
        .iter()
        .flat_map(|g| g.split([',', ' ', '\t']))
        .filter(|s| !s.is_empty())
    {
        let gen = AxiomGenerator::parse(g)?;
        if !matches!(
            gen,
            AxiomGenerator::SubClass
                | AxiomGenerator::EquivalentClass
                | AxiomGenerator::ClassAssertion
                | AxiomGenerator::PropertyAssertion
        ) {
            bail!(
                "--axiom-generators {}: owlmake infers only SubClass, EquivalentClass, \
                 ClassAssertion and PropertyAssertion; refusing to silently emit nothing for '{}'",
                gen.robot_name(),
                gen.robot_name()
            );
        }
        if !out.contains(&gen) {
            out.push(gen);
        }
    }
    Ok(out)
}

/// Validate the `-t/--exclude-tautologies` value. The two real modes are
/// `structural` and `all`; `true` is accepted as a spelling of `structural`
/// because MONDO writes it that way, and the default is `false`.
fn parse_tautologies(raw: Option<&str>) -> Result<TautologyMode> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("false") => Ok(TautologyMode::Off),
        Some("structural") | Some("true") => Ok(TautologyMode::Structural),
        Some("all") => Ok(TautologyMode::All),
        Some(other) => bail!(
            "Invalid Tautology Error: '{other}' is not a valid --exclude-tautologies value \
             (expected one of: false, true, structural, all)"
        ),
    }
}

/// How `--exclude-tautologies` filters the inferred axioms.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TautologyMode {
    /// Keep everything (the default).
    Off,
    /// Structural check only: `X ⊑ X`, `X ⊑ ⊤`, `⊥ ⊑ X`.
    Structural,
    /// Ask whether an EMPTY ontology already entails the candidate axiom, which
    /// also catches the semantic tautologies the structural test cannot see.
    All,
}

/// Options controlling which inferred axioms `reason` asserts. The defaults
/// assert the direct SubClassOf inferences and then drop the asserted subclass
/// edges those inferences make redundant.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ReasonOptions {
    pub annotate_inferred_axioms: bool,
    pub allow_incoherent: bool,
    pub axiom_generators: Vec<String>,
    /// The properties the `PropertyAssertion` generator is restricted to (IRIs or
    /// CURIEs); empty means every named property.
    pub properties: Vec<String>,
    pub include_indirect: bool,
    pub equivalent_classes_allowed: String,
    pub create_new_ontology: bool,
    pub create_new_ontology_with_annotations: bool,
    pub preserve_annotated_axioms: bool,
    pub remove_redundant_subclass_axioms: bool,
    pub exclude_tautologies: Option<String>,
    pub exclude_owl_thing: bool,
    pub exclude_duplicate_axioms: bool,
    pub exclude_external_entities: bool,
    pub dump_unsatisfiable: Option<PathBuf>,
}

impl Default for ReasonOptions {
    fn default() -> Self {
        ReasonOptions {
            annotate_inferred_axioms: false,
            allow_incoherent: false,
            axiom_generators: Vec::new(),
            properties: Vec::new(),
            include_indirect: false,
            equivalent_classes_allowed: "all".to_string(),
            create_new_ontology: false,
            create_new_ontology_with_annotations: false,
            preserve_annotated_axioms: false,
            // Redundant subclass axioms are removed by default.
            remove_redundant_subclass_axioms: true,
            exclude_tautologies: None,
            // False by default: a bare `reason` asserts `X ⊑ owl:Thing` for each
            // root class. The trivial subsumptions are suppressed by any of
            // `--exclude-owl-thing`, `--exclude-duplicate-axioms` or
            // `--exclude-tautologies` (see `exclude_thing` in `reason_with`).
            exclude_owl_thing: false,
            // False by default: an inferred edge is asserted even when already
            // present, so `--annotate-inferred-axioms` can still mark it.
            exclude_duplicate_axioms: false,
            exclude_external_entities: false,
            dump_unsatisfiable: None,
        }
    }
}

impl Args {
    /// Build the validated [`ReasonOptions`]. Every enumerated value
    /// (`--reasoner`, `--equivalent-classes-allowed`, `--axiom-generators`,
    /// `--exclude-tautologies`) is parsed here, so a bad value is an error
    /// *before* the ontology is loaded or classified rather than a silent
    /// fallback discovered (or not) an hour later.
    fn options(&self) -> Result<ReasonOptions> {
        ReasonerKind::parse(&self.reasoner)?;
        EquivMode::parse(&self.equivalent_classes_allowed)?;
        parse_generators(&self.axiom_generators)?;
        parse_tautologies(self.exclude_tautologies.as_deref())?;
        Ok(ReasonOptions {
            annotate_inferred_axioms: self.annotate_inferred_axioms.unwrap_or(false),
            allow_incoherent: self.allow_incoherent,
            axiom_generators: self.axiom_generators.clone(),
            properties: self.properties.clone(),
            include_indirect: self.include_indirect.unwrap_or(false),
            equivalent_classes_allowed: self.equivalent_classes_allowed.clone(),
            create_new_ontology: self.create_new_ontology.unwrap_or(false),
            create_new_ontology_with_annotations: self
                .create_new_ontology_with_annotations
                .unwrap_or(false),
            preserve_annotated_axioms: self.preserve_annotated_axioms.unwrap_or(false),
            remove_redundant_subclass_axioms: self.remove_redundant_subclass_axioms.unwrap_or(true),
            exclude_tautologies: self.exclude_tautologies.clone(),
            // Default FALSE: a bare `reason` asserts `X ⊑ owl:Thing` for each root
            // class. The trivial subsumptions are suppressed by any of
            // `--exclude-owl-thing`, `--exclude-duplicate-axioms` or
            // `--exclude-tautologies` (see `exclude_thing` in `reason_with`).
            exclude_owl_thing: self.exclude_owl_thing.unwrap_or(false),
            exclude_duplicate_axioms: self.exclude_duplicate_axioms.unwrap_or(false),
            exclude_external_entities: self.exclude_external_entities.unwrap_or(false),
            dump_unsatisfiable: self.dump_unsatisfiable.clone(),
        })
    }
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    // Validate the option values FIRST: loading a multi-gigabyte closure only to
    // reject `--reasoner hermitt` afterwards wastes the whole load.
    let opts = args.options()?;
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let mut model = reason_with(model, &args.reasoner, &opts)?;
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// Convenience entry used by the DOSDP pipeline: classify and assert the
/// inferred direct subsumptions with the default options.
pub fn reason(
    model: Model,
    reasoner: &str,
    annotate_inferred_axioms: bool,
    allow_incoherent: bool,
) -> Result<Model> {
    reason_with(
        model,
        reasoner,
        &ReasonOptions {
            annotate_inferred_axioms,
            allow_incoherent,
            ..Default::default()
        },
    )
}

/// Classify `model` with `reasoner` and assert the inferred axioms selected by
/// `opts`, returning the augmented ontology.
pub fn reason_with(mut model: Model, reasoner: &str, opts: &ReasonOptions) -> Result<Model> {
    // Every enumerated option is parsed BEFORE any reasoning, so a bad value
    // fails fast for library callers too (the CLI validates in `Args::options`).
    let kind = ReasonerKind::parse(reasoner)?;
    let equiv_mode = EquivMode::parse(&opts.equivalent_classes_allowed)?;
    let generators = parse_generators(&opts.axiom_generators)?;
    let taut_mode = parse_tautologies(opts.exclude_tautologies.as_deref())?;
    // `emr` reads what the ontology states and imports, so no closure that outlives
    // its imports.
    if kind == ReasonerKind::Emr {
        crate::cmd::end_outliving_closure(&mut model);
    }

    let want_subclass = generators.contains(&AxiomGenerator::SubClass);
    let want_equiv = generators.contains(&AxiomGenerator::EquivalentClass);
    let want_class_assertion = generators.contains(&AxiomGenerator::ClassAssertion);
    let want_property_assertion = generators.contains(&AxiomGenerator::PropertyAssertion);
    let types = match (want_class_assertion, opts.include_indirect) {
        (false, _) => Types::None,
        (true, false) => Types::Direct,
        (true, true) => Types::All,
    };
    // The equivalence policy needs the inferred equivalence pairs, NOT the full
    // subsumption closure: each backend computes them directly (O(n·|S(c)|)).
    // `--equivalent-classes-allowed asserted-only` is on essentially every
    // reasoning QC step, so deriving the pairs from `all_subsumptions` would put
    // all of those runs on the O(n·ancestors) full-closure path.
    // The removal of redundant axioms asks which classes are equal, to keep what makes
    // them so.
    let keeps_equal = opts.remove_redundant_subclass_axioms
        && !(opts.create_new_ontology || opts.create_new_ontology_with_annotations)
        && kind != ReasonerKind::Emr
        && !Behaviour::ReasonLosesEquality.is_reproduced();
    let need_equiv = want_equiv || equiv_mode != EquivMode::All || keeps_equal;
    let need_all = opts.include_indirect;

    // Stash everything the output stage needs from the model UP FRONT, so the
    // (huge) parsed model can be freed before saturation in reasoning-only mode —
    // on phenio that drops ~12 GB held uselessly through the ~60 s saturation.
    // Under `--create-new-ontology` the output is the root with its axioms
    // removed ([`emptied_root`]); the filters below judge what it then holds.
    let fresh = opts.create_new_ontology || opts.create_new_ontology_with_annotations;
    // Every class of the signature, declared or not: the subclass generator
    // asserts each one's superclasses, `owl:Thing` for a class with no other.
    let signature_classes = signature_classes(&model);
    let mut signature_individuals = HashSet::new();
    let mut signature_properties = HashSet::new();
    if want_class_assertion || want_property_assertion {
        signature_individuals = in_signature(&model, crate::sig::kind::NAMED_INDIVIDUAL);
    }
    let mut signature_data_properties = HashSet::new();
    if want_property_assertion {
        signature_properties = in_signature(&model, crate::sig::kind::OBJECT_PROPERTY);
        signature_data_properties = in_signature(&model, crate::sig::kind::DATA_PROPERTY);
    }
    let names_a_property = !signature_properties.is_empty() || !signature_data_properties.is_empty();
    if want_property_assertion && !kind.relates_individuals() && !signature_individuals.is_empty() && names_a_property {
        status!(
            "warning: the reasoner '{}' infers no property assertion, so none is asserted; \
             'owlmake', 'whelk', 'hermit' and 'jfact' infer them",
            reasoner.trim()
        );
    }
    let want_property_assertion = want_property_assertion && kind.relates_individuals();
    // whelk reads no declaration: an `owl:Nothing` only a declaration names is
    // a class it does not hold.
    let nothing_only_declared = kind == ReasonerKind::Whelk
        && signature_classes.contains(OWL_NOTHING)
        && !model.ont.iter().any(|ac| {
            !matches!(ac.component, Component::DeclareClass(_))
                && crate::sig::typed_signature(&ac.component)
                    .iter()
                    .any(|(k, iri)| *k == crate::sig::kind::CLASS && iri == OWL_NOTHING)
        });
    // The classes the output declares, for `--exclude-external-entities`.
    let own_declared = if fresh { HashSet::new() } else { own_declared_classes(&model) };
    let mut individuals = if want_class_assertion { individuals_in_signature(&model) } else { Vec::new() };
    let unmet = if want_class_assertion { Unmet::of(&model, kind) } else { Unmet::default() };
    individuals.retain(|i| unmet.individuals.binary_search(i).is_err());
    // The properties the PropertyAssertion generator is restricted to, expanded
    // against the model's prefixes here, before the model may be released.
    let assertion_properties: HashSet<String> = opts
        .properties
        .iter()
        .flat_map(|p| p.split([',', ' ']))
        .filter(|p| !p.is_empty())
        .map(|p| crate::cmd::select::expand_with_document_prefixes(&model, p))
        .collect();
    let existing = existing_subclass_pairs(&model, fresh);
    // `--equivalent-classes-allowed asserted-only` subtracts the equivalences the
    // input ALREADY states, so the asserted set must be captured here, before the
    // model can be handed to `classify_consume_probing`. Normalised in both orders so the
    // lookup is a plain O(1) hit whichever way round the reasoner reports a pair.
    let asserted_equiv = if equiv_mode == EquivMode::AssertedOnly {
        asserted_equivalent_pairs(&model)
    } else {
        HashSet::new()
    };
    let prefixes = crate::model::clone_prefixes(&model.prefixes);
    // Snapshot document metadata (rdf_prefixes/explicit_prefixes/idspaces/…) before
    // the model may be consumed for saturation, so the reasoned result carries it
    // (owlrdf's xmlns + OBO idspaces depend on it downstream in `om make`).
    let meta_src: Model = {
        let mut m = Model::from_parts(
            horned_owl::ontology::set::SetOntology::new(),
            crate::model::clone_prefixes(&model.prefixes),
        );
        m.carry_meta_from(&model);
        m
    };
    let emptied = fresh.then(|| emptied_root(&model, opts.create_new_ontology_with_annotations));

    // The EL reasoner can release the model before saturating when the model is
    // neither the output (default merge) nor needed for its annotations
    // (`--create-new-ontology-with-annotations`). Whelk/DL/structural keep `&model`,
    // `emr` classifies it a second time with its restrictions
    // — and so does `-D/--dump-unsatisfiable`, which extracts its debug module
    // out of the input ontology after classification.
    let free_model = kind.is_builtin_el()
        && kind != ReasonerKind::Emr
        && opts.create_new_ontology
        && !opts.create_new_ontology_with_annotations
        && opts.dump_unsatisfiable.is_none();

    // The bottom node lists its members in the order the EL engine's index first
    // names them, which is read off the model; a model released before
    // saturation has its queue taken while it is still in hand.
    let released_queue = if free_model && kind.is_builtin_el() {
        Some(crate::reason::elk_order::class_queue(&model.ont, model.natural_order()))
    } else {
        None
    };
    let check = kind.property_check(false);
    let changed_to_classify = changed_to_classify(&model, check, kind == ReasonerKind::Emr);
    let mut model = Some(model);
    let cls = if free_model {
        let union_elim = kind == ReasonerKind::Owlmake;
        if union_elim {
            status!("reason: using the built-in EL reasoner with union-elimination");
        }
        let _unions = crate::reason::el::eliminate_unions(union_elim);
        // What the property check reads off the model is taken before the model
        // is released.
        let model = model.take().unwrap();
        let probes = if check == PropertyCheck::Probe { object_property_signature(&model) } else { Vec::new() };
        let told = if check == PropertyCheck::Told { told_unsatisfiable_properties(&model) } else { Vec::new() };
        // Hand ownership to the reasoner; it drops the model after normalization.
        let r = Reasoner::classify_consume_probing(model, &probes, want_property_assertion);
        if r.ignored() > 0 {
            status!("note: {} axiom(s) outside OWL 2 EL were ignored during reasoning", r.ignored());
        }
        let consistent = r.is_consistent();
        let unsat = r.unsatisfiable();
        let unsat_properties = el_unsatisfiable_properties(&r, consistent, &unsat, check, told);
        Classification {
            consistent,
            unsat,
            direct: r.direct_subsumptions(),
            all: if need_all { r.all_subsumptions() } else { Vec::new() },
            equiv: if need_equiv { r.equivalent_class_pairs() } else { Vec::new() },
            class_assertions: if want_class_assertion { r.class_assertions() } else { Vec::new() },
            top: r.top_equivalents(),
            property_assertions: if want_property_assertion {
                r.object_property_assertions()
            } else {
                Vec::new()
            },
            data_property_assertions: Vec::new(),
            unsat_properties,
            holds_thing: true,
        }
    } else {
        classify(
            model.as_ref().unwrap(),
            kind,
            need_all,
            need_equiv,
            types,
            want_property_assertion,
            &assertion_properties,
            check,
            kind.datatypes(false),
            kind.reading(),
        )?
    };
    let Classification {
        consistent,
        unsat,
        direct,
        all,
        equiv,
        class_assertions,
        top,
        mut property_assertions,
        mut data_property_assertions,
        unsat_properties,
        holds_thing,
    } = cls;
    let mut class_assertions = class_assertion_types(kind, &individuals, class_assertions, &top, &all, types);
    class_assertions.extend(unmet.class_assertions(&unsat, types));
    if !assertion_properties.is_empty() {
        property_assertions.retain(|(_, p, _)| assertion_properties.contains(p));
        data_property_assertions.retain(|(_, p, _)| assertion_properties.contains(p));
    }

    let listed = unsatisfiable_in_node_order(kind, &unsat, || match released_queue {
        Some(q) => q,
        None => {
            let model = model.as_ref().expect("model kept");
            crate::reason::elk_order::class_queue(&model.ont, model.natural_order())
        }
    });
    validate(&Validation {
        consistent,
        unsatisfiable: &listed,
        unsatisfiable_properties: &unsat_properties,
        dump: opts.dump_unsatisfiable.as_deref().map(|path| (path, model.as_ref())),
        allow_incoherent: Some(opts.allow_incoherent),
    })?;

    // `--equivalent-classes-allowed`: the inferred equivalence pairs come straight
    // from the backend (see `need_equiv` above), never from the full closure.
    let equiv_pairs = equiv;
    let violating: Vec<&(String, String)> = match equiv_mode {
        EquivMode::All => Vec::new(),
        EquivMode::None => equiv_pairs.iter().collect(),
        // `asserted-only` permits an inferred equivalence that the input already
        // asserts, and fails on any other. OBA's three inferred pairs are all
        // asserted in its import closure — treating `asserted-only` as `none`
        // would break its build, which is precisely why its QC picks this value.
        EquivMode::AssertedOnly => equiv_pairs
            .iter()
            .filter(|(a, b)| !asserted_equiv.contains(&(a.clone(), b.clone())))
            .collect(),
    };
    if !violating.is_empty() {
        // Name the offending classes: "N pairs" alone leaves a curator with no
        // way to find the collapse that broke the build.
        for (a, b) in &violating {
            status!("    equivalent: <{a}> == <{b}>");
        }
        bail!(
            "Equivalent Class Axiom Error: {} equivalent class pair(s) were inferred, but \
             --equivalent-classes-allowed is '{}'",
            violating.len(),
            opts.equivalent_classes_allowed
        );
    }

    // Base subsumption set: direct (transitive reduction) or all (indirect),
    // with the edges into the top node — `owl:Thing` and the classes the
    // reasoner finds equivalent to it. A class in the top node has no
    // superclass to assert. A class with no parent outside it has the whole
    // node as its direct superclasses (under whelk, the one member its direct
    // edges name, else `owl:Thing`), and under --include-indirect every class
    // has. The exclusion flags below remove the edges to `owl:Thing` again when
    // requested.
    let top_node: HashSet<&str> = top.iter().map(String::as_str).filter(|c| *c != OWL_THING).collect();
    // A mutual pair — each member of an equivalence node subsuming the other —
    // is no parent. An asserted ANONYMOUS superclass is no parent either: a
    // class whose only superclass is a restriction is still a child of the top
    // node.
    let pairs: HashSet<(&str, &str)> = direct.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let has_named_super: HashSet<&str> = direct
        .iter()
        .filter(|(sub, sup)| {
            sup != OWL_THING && !top_node.contains(sup.as_str()) && !pairs.contains(&(sup.as_str(), sub.as_str()))
        })
        .map(|(sub, _)| sub.as_str())
        .collect();
    // A class that can have no members is below every class, and a reasoner gives it
    // none of them for a direct superclass: its own are those it is stated to have.
    let stated_supers = match &model {
        Some(model) if !fresh && !unsat.is_empty() => stated_superclasses(model, &unsat),
        _ => HashMap::new(),
    };
    // Whether the top node holds `c`'s direct superclasses.
    let top_is_direct =
        |c: &str| !top_node.contains(c) && !has_named_super.contains(c) && !stated_supers.contains_key(c);
    // The member of the top node other than `owl:Thing` that whelk gives a class for
    // its direct superclass.
    let named_top: HashMap<&str, &str> = match kind {
        ReasonerKind::Whelk => direct
            .iter()
            .map(|(sub, sup)| (sub.as_str(), sup.as_str()))
            .filter(|(sub, sup)| top_node.contains(sup) && top_is_direct(sub))
            .collect(),
        _ => HashMap::new(),
    };
    // The structural reasoner gives the superclasses of every class itself, the top
    // node's among them.
    let structural = kind == ReasonerKind::Structural;
    let superclasses = if opts.include_indirect { &all } else { &direct };
    let mut base: Vec<(String, String)> = if structural {
        superclasses.clone()
    } else {
        // The members of a class's own node are no superclass of it.
        let pairs: HashSet<(&str, &str)> = superclasses.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        superclasses.iter().filter(|(a, b)| !pairs.contains(&(b.as_str(), a.as_str()))).cloned().collect()
    };
    base.retain(|(sub, sup)| {
        signature_classes.contains(sub)
            && !top_node.contains(sub.as_str())
    });
    // Every class in the SIGNATURE, declared or not: a merge can leave an
    // undeclared class referenced by surviving axioms, and its inferred
    // superclass is still asserted — under a bare `reason` that is the trivial
    // `⊑ owl:Thing` root edge.
    for c in &signature_classes {
        if structural || c == OWL_THING || c == OWL_NOTHING || top_node.contains(c.as_str()) {
            continue;
        }
        if opts.include_indirect || (top_is_direct(c) && !named_top.contains_key(c.as_str())) {
            base.push((c.clone(), OWL_THING.to_string()));
            if kind != ReasonerKind::Whelk {
                base.extend(top_node.iter().map(|t| (c.clone(), t.to_string())));
            }
        }
    }
    base.sort();
    base.dedup();
    let base = &base;

    // Tautology / owl:Thing filtering. `structural` and `all` share the cheap
    // structural test (`X ⊑ X`, `X ⊑ ⊤`, `⊥ ⊑ X`); `all` additionally runs the
    // real entailment check below. `--exclude-duplicate-axioms` ALSO suppresses
    // every inferred `X ⊑ owl:Thing`: with any of the three flags set a trivial
    // subsumption is dropped, and only a bare `reason` (UBERON's is
    // `--exclude-duplicate-axioms true`; EFO's passes none of the three and
    // keeps its trivial subsumptions) asserts them.
    let exclude_thing = opts.exclude_owl_thing
        || opts.exclude_duplicate_axioms
        || taut_mode != TautologyMode::Off;
    let exclude_self = taut_mode != TautologyMode::Off;
    // `--exclude-tautologies all` tests every candidate axiom against an EMPTY
    // ontology and drops the ones that empty ontology already entails — catching
    // the semantic tautologies the structural test cannot see (`C ⊑ C ⊔ D`,
    // `C ⊓ D ⊑ C`, `C ⊑ ∃r.⊤ ⊔ ¬∃r.⊤`, …). Built once.
    let taut_checker = (taut_mode == TautologyMode::All).then(|| {
        // One DL consistency check per candidate axiom. No repo's QC asks for
        // this mode (they use `structural`, or `true` in MONDO's case), so
        // announce it rather than let a hand-run command look hung.
        status!("note: --exclude-tautologies all runs a DL entailment check per inferred axiom; this is slow on a large ontology");
        TautologyChecker::new()
    });

    // `declared` (for --exclude-external-entities) and `existing` (asserted
    // SubClassOf pairs, for O(1) dedupe) were stashed up front so the model could
    // be released before saturation.

    // Beside the classes a classification finds, `emr` gives each class its
    // superclass expressions, and `owl:Nothing` its own where the ontology names
    // it. A subclass of `owl:Nothing` alone says nothing.
    let of_nothing = signature_classes.contains(OWL_NOTHING) && !exclude_self;
    let expressions = (kind == ReasonerKind::Emr && want_subclass).then(|| {
        let model = model.as_ref().expect("model kept");
        let stated: HashSet<(String, String, String)> =
            asserted(model, fresh).filter_map(crate::cmd::materialize::existential).collect();
        (crate::cmd::materialize::expression_superclasses(model, !opts.include_indirect, of_nothing), stated)
    });

    let mut target = match emptied {
        Some(emptied) => new_root(emptied, prefixes),
        // The model itself is the output (free_model is false).
        None => std::mem::take(model.as_mut().expect("model retained for merge output")),
    };
    if changed_to_classify {
        target.mark_root_changed();
    }

    let infer_prop = target
        .build
        .annotation_property("http://www.geneontology.org/formats/oboInOwl#is_inferred");

    let mut added = 0usize;
    if want_subclass {
        // `owl:Nothing` is a class of the signature when the closure names it
        // anywhere — in an expression, a rule, a declaration — and its node's
        // own edge is asserted with it. whelk holds no class that is only
        // declared, so to it an `owl:Nothing` only declared is one more class
        // below `owl:Thing`.
        let nothing_sup = if nothing_only_declared { OWL_THING } else { OWL_NOTHING };
        let filtered = if nothing_sup == OWL_THING { exclude_thing } else { exclude_self };
        if signature_classes.contains(OWL_NOTHING)
            && !filtered
            && !(opts.exclude_external_entities && !own_declared.contains(OWL_NOTHING))
        {
            let ax = Component::SubClassOf(SubClassOf {
                sub: CE::Class(target.build.class(OWL_NOTHING.to_string())),
                sup: CE::Class(target.build.class(nothing_sup.to_string())),
            });
            if insert_axiom(&mut target, ax, opts.annotate_inferred_axioms, &infer_prop)? {
                added += 1;
            }
        }
        // whelk takes a class it does not hold to be below `owl:Thing` and
        // nothing else; so with every superclass asked for, `owl:Thing`, a
        // class of the signature no axiom the reasoner reads names, is a
        // subclass of itself.
        let thing = (OWL_THING.to_string(), OWL_THING.to_string());
        if opts.include_indirect
            && !holds_thing
            && signature_classes.contains(OWL_THING)
            && !exclude_thing
            && !exclude_self
            && !(opts.exclude_external_entities && !own_declared.contains(OWL_THING))
            && !(opts.exclude_duplicate_axioms && existing.contains(&thing))
        {
            let ax = Component::SubClassOf(SubClassOf {
                sub: CE::Class(target.build.class(OWL_THING.to_string())),
                sup: CE::Class(target.build.class(OWL_THING.to_string())),
            });
            if insert_axiom(&mut target, ax, opts.annotate_inferred_axioms, &infer_prop)? {
                added += 1;
            }
        }
        for (sub, sup) in base {
            if sub == sup && exclude_self {
                continue;
            }
            if sub == sup {
                continue; // X ⊑ X is never asserted
            }
            if sup == OWL_THING && exclude_thing {
                continue;
            }
            if sub == OWL_THING || sub == OWL_NOTHING || (sup == OWL_NOTHING && !structural) {
                continue;
            }
            if opts.exclude_external_entities && !own_declared.contains(sub) && !own_declared.contains(sup) {
                continue;
            }
            if opts.exclude_duplicate_axioms && existing.contains(&(sub.clone(), sup.clone())) {
                continue;
            }
            let ax = Component::SubClassOf(SubClassOf {
                sub: CE::Class(target.build.class(sub.clone())),
                sup: CE::Class(target.build.class(sup.clone())),
            });
            if taut_checker.as_ref().is_some_and(|t| t.is_tautology(&ax)) {
                continue;
            }
            if insert_axiom(&mut target, ax, opts.annotate_inferred_axioms, &infer_prop)? {
                added += 1;
            }
        }
    }

    if let Some((found, stated)) = expressions {
        let external = |classes: &[&str]| {
            opts.exclude_external_entities && !classes.iter().any(|c| own_declared.contains(*c))
        };
        for sup in &found.above_nothing {
            let stated = opts.exclude_duplicate_axioms && existing.contains(&(OWL_NOTHING.to_string(), sup.clone()));
            if external(&[OWL_NOTHING, sup]) || stated {
                continue;
            }
            let ax = Component::SubClassOf(SubClassOf {
                sub: CE::Class(target.build.class(OWL_NOTHING.to_string())),
                sup: CE::Class(target.build.class(sup.clone())),
            });
            if insert_axiom(&mut target, ax, opts.annotate_inferred_axioms, &infer_prop)? {
                added += 1;
            }
        }
        let mut restrictions = crate::cmd::materialize::NewRestrictions::of(&target);
        for (c, r, d) in found.relations {
            if !signature_classes.contains(&c) || external(&[&c, &d]) {
                continue;
            }
            let ax = Component::SubClassOf(SubClassOf {
                sub: CE::Class(target.build.class(c.clone())),
                sup: CE::ObjectSomeValuesFrom {
                    ope: horned_owl::model::ObjectPropertyExpression::ObjectProperty(target.build.object_property(r.clone())),
                    bce: Box::new(CE::Class(target.build.class(d.clone()))),
                },
            });
            if taut_checker.as_ref().is_some_and(|t| t.is_tautology(&ax)) {
                continue;
            }
            let relation = (c, r, d);
            if opts.exclude_duplicate_axioms && stated.contains(&relation) {
                continue;
            }
            let (c, r, d) = relation;
            let plain = AnnotatedComponent { component: ax, ann: Default::default() };
            let imported = target.imported_components.contains(&plain);
            let ann = if opts.annotate_inferred_axioms {
                // The annotated copy replaces the root's own; an import's stays the
                // import's.
                if !imported {
                    target.ont.remove(&plain);
                }
                inferred(&target.build, &infer_prop)
            } else {
                // An inference the root's imports assert is asserted in the root as
                // well.
                if imported {
                    target.assert_own(plain);
                }
                Default::default()
            };
            if restrictions.assert(&mut target, &c, &r, &d, ann) || imported {
                added += 1;
                target.mark_root_changed();
            } else if opts.annotate_inferred_axioms {
                target.mark_root_changed();
            }
        }
    }

    if want_equiv {
        // The classes of one node are equivalent in one axiom, those equivalent to
        // `owl:Thing` with it.
        let stated = if opts.exclude_duplicate_axioms { stated_equivalences(&target) } else { HashSet::new() };
        for node in equivalence_nodes(&equiv_pairs, &top) {
            if !node.iter().any(|c| signature_classes.contains(*c)) {
                continue;
            }
            let holds_thing = node.contains(OWL_THING);
            let external = opts.exclude_external_entities && !node.iter().any(|c| own_declared.contains(*c));
            if external || stated.contains(&node.iter().map(|c| c.to_string()).collect::<BTreeSet<_>>()) {
                continue;
            }
            if holds_thing && (opts.exclude_owl_thing || opts.exclude_duplicate_axioms) {
                continue;
            }
            let members = node.iter().map(|c| CE::Class(target.build.class(c.to_string()))).collect();
            let ax = Component::EquivalentClasses(EquivalentClasses(members));
            if taut_checker.as_ref().is_some_and(|t| t.is_tautology(&ax)) {
                continue;
            }
            if insert_axiom(&mut target, ax, opts.annotate_inferred_axioms, &infer_prop)? {
                added += 1;
            }
        }
    }

    if want_class_assertion {
        let existing_ca = existing_class_assertions(&target);
        for (ind, class) in class_assertions.iter().filter(|(ind, _)| signature_individuals.contains(ind)) {
            // An assertion of `owl:Thing` names `owl:Thing`, which the three
            // switches drop, and is a tautology to both tests.
            if class == OWL_THING && exclude_thing {
                continue;
            }
            if opts.exclude_duplicate_axioms
                && existing_ca.contains(&(ind.clone(), class.clone()))
            {
                continue;
            }
            let ax = Component::ClassAssertion(ClassAssertion {
                ce: CE::Class(target.build.class(class.clone())),
                i: Individual::Named(target.build.named_individual(ind.clone())),
            });
            if taut_checker.as_ref().is_some_and(|t| t.is_tautology(&ax)) {
                continue;
            }
            if insert_axiom(&mut target, ax, opts.annotate_inferred_axioms, &infer_prop)? {
                added += 1;
            }
        }
    }

    if want_property_assertion {
        let mut inferred: Vec<Component<crate::model::Str>> = Vec::new();
        for (from, prop, to) in &property_assertions {
            if signature_individuals.contains(from) && signature_properties.contains(prop) {
                inferred.push(Component::ObjectPropertyAssertion(ObjectPropertyAssertion {
                    ope: OPE::ObjectProperty(target.build.object_property(prop.clone())),
                    from: Individual::Named(target.build.named_individual(from.clone())),
                    to: Individual::Named(target.build.named_individual(to.clone())),
                }));
            }
        }
        for (from, prop, to) in data_property_assertions {
            if signature_individuals.contains(&from) && signature_data_properties.contains(&prop) {
                inferred.push(Component::DataPropertyAssertion(DataPropertyAssertion {
                    dp: target.build.data_property(prop),
                    from: Individual::Named(target.build.named_individual(from)),
                    to,
                }));
            }
        }
        if opts.exclude_duplicate_axioms {
            let stated: HashSet<&Component<crate::model::Str>> = asserted(&target, false)
                .filter(|c| matches!(c, Component::ObjectPropertyAssertion(_) | Component::DataPropertyAssertion(_)))
                .collect();
            inferred.retain(|ax| !stated.contains(ax));
        }
        for ax in inferred {
            if taut_checker.as_ref().is_some_and(|t| t.is_tautology(&ax)) {
                continue;
            }
            if insert_axiom(&mut target, ax, opts.annotate_inferred_axioms, &infer_prop)? {
                added += 1;
            }
        }
    }

    status!("reason: asserted {added} inferred axiom(s)");

    // Redundant-subclass removal (on by default): drop an asserted NAMED,
    // unannotated `C ⊑ X` when X is not a *direct* inferred superclass of C.
    // `direct` is the flattened direct-superclass node set — equivalent supers are
    // all emitted, but C's OWN equivalents are excluded — so this removes both
    // transitively-redundant edges (`C ⊑ Y ⊑ X`) and edges to a class *equivalent*
    // to C, which survives as the EquivalentClasses axiom rather than as a
    // subsumption. Where no such axiom states the two equal, the edge is what says
    // so, and it stays. Anonymous superclasses are left to the explicit `reduce` step;
    // this pass is named-only. Uses the already-computed `direct` set, so it adds
    // no reasoning. What an import states stays the import's, redundant or not.
    // Under `emr` no subclass axiom is redundant.
    if opts.remove_redundant_subclass_axioms && kind != ReasonerKind::Emr {
        let equivalent: HashSet<(&str, &str)> = equiv_pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let stated_equal = if keeps_equal { StatedEqual::of(&target) } else { StatedEqual::default() };
        let makes_equal = |c: &str, x: &str| {
            let of_one_node = (top_node.contains(c) && top_node.contains(x)) || equivalent.contains(&(c.min(x), c.max(x)));
            c != x && of_one_node && !stated_equal.holds(c, x)
        };
        let to_remove: Vec<AnnotatedComponent<crate::model::Str>> = target
            .ont
            .iter()
            .filter(|ac| !target.imported_components.contains(*ac))
            .filter(|ac| {
                // An ANNOTATED asserted axiom is never removed, whatever
                // `--preserve-annotated-axioms` says: the guard immediately below
                // skips any axiom carrying annotations outright, before the
                // redundancy test is ever reached, so the flag changes nothing
                // here. MONDO leans on this: thousands of its `is_a` edges are
                // asserted, redundant AND annotated —
                // `{source="MONDO:Redundant", …}` records exactly that — and they
                // must all stay.
                if !ac.ann.is_empty() {
                    return false;
                }
                match &ac.component {
                    Component::SubClassOf(sc) => match (&sc.sub, &sc.sup) {
                        (CE::Class(c), CE::Class(x)) => {
                            let (c, x) = (c.0.as_ref(), x.0.as_ref());
                            // A superclass of `owl:Thing` or `owl:Nothing` is
                            // never redundant.
                            if c == OWL_THING || c == OWL_NOTHING {
                                return false;
                            }
                            if keeps_equal && makes_equal(c, x) {
                                return false;
                            }
                            // Nor is one that a class with no members is stated to
                            // have: the mistake is in those, and nothing else in the
                            // file says them.
                            if stated_supers.get(c).is_some_and(|stated| stated.contains(x)) {
                                return false;
                            }
                            // The structural reasoner is told every axiom there is
                            // by now, those just asserted included, and a told
                            // parent is a direct superclass. So a superclass is
                            // redundant only in the class's own node, and in the
                            // top node, which has no superclass, each one is.
                            if structural {
                                return c == x || top_node.contains(c) || equivalent.contains(&(c.min(x), c.max(x)));
                            }
                            // Nor is `owl:Nothing` as a superclass.
                            if x == OWL_NOTHING {
                                return false;
                            }
                            // The top node holds the direct superclasses of a
                            // class with no parent outside it, but under whelk
                            // only one of it is one.
                            if x == OWL_THING || top_node.contains(x) {
                                return match kind {
                                    ReasonerKind::Whelk => {
                                        !top_is_direct(c) || named_top.get(c).copied().unwrap_or(OWL_THING) != x
                                    }
                                    _ => !top_is_direct(c),
                                };
                            }
                            // A *proper* direct super: `(c, x)` is direct AND the
                            // reverse edge `(x, c)` is absent. The DL backend
                            // reports a class's own equivalence-clique siblings as
                            // direct subsumptions in both directions (deliberately
                            // — the reduction needs them, see tests/dl_reason.rs),
                            // so the reverse-edge test is what separates a genuine
                            // parent from an equivalent class: an asserted
                            // `C ⊑ D` with `C ≡ D` has both directions in the set
                            // and goes. The equivalence then rides on an
                            // EquivalentClasses axiom — one the input asserts, or
                            // one the `EquivalentClass` generator added. The EL
                            // backend already omits those pairs, so this changes
                            // nothing there.
                            let proper_direct = pairs.contains(&(c, x)) && !pairs.contains(&(x, c));
                            // A self-subsumption goes too: a class is never among
                            // its own direct superclasses, so an asserted `C ⊑ C`
                            // is never in the inferred set and is removed. EFO
                            // asserts two of them by hand; exempting `c == x` here
                            // would leave both in the released `efo.owl`.
                            !proper_direct
                        }
                        _ => false,
                    },
                    _ => false,
                }
            })
            .cloned()
            .collect();
        for ac in to_remove {
            target.ont.remove(&ac);
            target.mark_root_changed();
        }
    }

    carry_what_was_read(&mut target, &meta_src, fresh);
    // One ontology holds the inferences and another the imports closure.
    target.opened.others_are_named(2);
    Ok(target)
}

/// Give `target`, which the inferences were asserted in, what is known of `read`, the
/// document reasoned over. The axioms the imports lent are still theirs, but for those an
/// inference asserted in the root ([`insert_axiom`]). The root is as it was read unless
/// an axiom was asserted in it or removed from it, or it is `fresh` ([`emptied`]).
pub(crate) fn carry_what_was_read(target: &mut Model, read: &Model, fresh: bool) {
    let imported = std::mem::take(&mut target.imported_components);
    let asserted_as_well = std::mem::take(&mut target.also_imported);
    let root_as_read = target.root_as_read;
    target.carry_meta_from(read);
    target.root_as_read = root_as_read;
    target.imported_components = imported;
    target.also_imported.extend(asserted_as_well);
    if target.outlives_imports() {
        crate::cmd::end_outliving_closure(target);
    } else if fresh {
        // The emptied root imports nothing ([`emptied_root`]): its imports' axioms
        // stay loaded, and declare what they declare, but no import is written.
        if let Some(closure) = target.imports_closure.as_mut() {
            closure.outlives_imports = true;
        }
    }
}

/// Result of running a reasoner, normalized across the EL/whelk/DL/structural
/// backends.
#[derive(Default)]
struct Classification {
    consistent: bool,
    unsat: Vec<String>,
    direct: Vec<(String, String)>,
    all: Vec<(String, String)>,
    /// Inferred equivalent-class pairs (`a < b` by IRI). Only populated when the
    /// `EquivalentClass` generator or a non-`all` equivalence policy needs them —
    /// never derived from `all`, which is the full O(n·ancestors) closure.
    equiv: Vec<(String, String)>,
    /// The class assertions the reasoner makes, (individual, class), only for
    /// the `ClassAssertion` generator: under the EL and DL reasoners each held
    /// individual's direct named types; under whelk and the structural
    /// reasoner the types [`Types`] asks for, `owl:Thing` included.
    class_assertions: Vec<(String, String)>,
    /// The named classes equivalent to `owl:Thing`, which with it make the top
    /// node; for the structural reasoner, those a told cycle puts with it.
    top: Vec<String>,
    /// Inferred object property assertions (subject, property, object) between
    /// named individuals; only the `property-assertion` generator populates this.
    property_assertions: Vec<(String, String, String)>,
    /// The values the reasoner gives individuals by data properties (subject,
    /// property, value); only the structural reasoner gives any.
    data_property_assertions: Vec<(String, String, Literal<crate::model::Str>)>,
    /// The unsatisfiable object properties, sorted; asked only of an ontology
    /// that is consistent and has no unsatisfiable class.
    unsat_properties: Vec<String>,
    /// Whether the reasoner holds `owl:Thing` as a class of its own; only
    /// whelk can hold it not ([`WhelkClassification::holds_thing`](crate::reason::WhelkClassification::holds_thing)).
    holds_thing: bool,
}

#[allow(clippy::too_many_arguments)]
fn classify(
    model: &Model,
    kind: ReasonerKind,
    need_all: bool,
    need_equiv: bool,
    types: Types,
    need_property_assertions: bool,
    assertion_properties: &HashSet<String>,
    check: PropertyCheck,
    datatypes: Datatypes,
    reading: Reading,
) -> Result<Classification> {
    Ok(match kind {
        // hermit-rs (DL) and whelk-rs (EL) both build for wasm, so `hermit`/
        // `jfact`/`whelk` all work in the browser too (see src/reason/mod.rs).
        ReasonerKind::Hermit | ReasonerKind::JFact => {
            status!("reason: using hermit-rs, the HermiT OWL 2 DL reasoner ('{kind:?}')");
            let r = crate::reason::DlReasoner::classify_with(model, datatypes, reading);
            r.try_classify().map_err(anyhow::Error::msg)?;
            let direct = r.direct_subsumptions();
            let all = if need_all { r.all_subsumptions() } else { Vec::new() };
            // The ABox queries need a consistent ontology; `reason_with` fails
            // on inconsistency right after this, so an inconsistent one just
            // gets no assertions.
            let consistent = r.is_consistent();
            let unsat = r.unsatisfiable();
            let unsat_properties = match check {
                _ if !consistent || !unsat.is_empty() => Vec::new(),
                PropertyCheck::BottomNode => r.unsatisfiable_object_properties(),
                PropertyCheck::Told => told_unsatisfiable_properties(model),
                PropertyCheck::Probe | PropertyCheck::None => Vec::new(),
            };
            Classification {
                consistent,
                unsat,
                direct,
                all,
                equiv: if need_equiv { r.equivalent_class_pairs() } else { Vec::new() },
                class_assertions: if types != Types::None && consistent {
                    r.class_assertions()
                } else {
                    Vec::new()
                },
                top: if consistent { r.top_equivalents() } else { Vec::new() },
                property_assertions: if need_property_assertions && consistent {
                    r.object_property_assertions(assertion_properties)
                } else {
                    Vec::new()
                },
                // jfact gives an individual no value of a data property.
                data_property_assertions: if need_property_assertions && consistent && kind == ReasonerKind::Hermit {
                    r.data_property_assertions(model, assertion_properties)
                } else {
                    Vec::new()
                },
                unsat_properties,
                holds_thing: true,
            }
        }
        ReasonerKind::Whelk => {
            status!("reason: using the whelk-rs EL reasoner");
            let r = crate::reason::WhelkClassification::classify(model)?;
            let direct = r.direct_subsumptions();
            let consistent = r.is_consistent();
            let unsat = r.unsatisfiable();
            let unsat_properties = if consistent && unsat.is_empty() && check == PropertyCheck::Probe {
                r.unsatisfiable_properties(&object_property_signature(model))
            } else {
                Vec::new()
            };
            Classification {
                consistent,
                unsat,
                // Read the saturated closure, NOT `direct`: the direct list drops
                // equivalence-clique siblings, so aliasing `all` to it would make
                // every equivalence invisible to `--equivalent-classes-allowed`
                // under `--reasoner whelk`, the reasoner CL classifies with.
                all: if need_all { r.all_subsumptions() } else { Vec::new() },
                equiv: if need_equiv { r.equivalent_class_pairs() } else { Vec::new() },
                direct,
                class_assertions: match types {
                    Types::None => Vec::new(),
                    _ if !consistent => Vec::new(),
                    Types::Direct => r.class_assertions(true),
                    Types::All => r.class_assertions(false),
                },
                top: r.top_node().into_iter().filter(|c| c != OWL_THING).collect(),
                property_assertions: if need_property_assertions && consistent {
                    let mut asked: Vec<String> = if assertion_properties.is_empty() {
                        object_property_signature(model)
                            .into_iter()
                            .filter(|p| p != OWL_TOP_OBJECT_PROPERTY && p != OWL_BOTTOM_OBJECT_PROPERTY)
                            .collect()
                    } else {
                        assertion_properties.iter().cloned().collect()
                    };
                    asked.sort();
                    r.object_property_assertions(&asked)
                } else {
                    Vec::new()
                },
                data_property_assertions: Vec::new(),
                unsat_properties,
                holds_thing: r.holds_thing(),
            }
        }
        // `structural`: the TOLD hierarchy, no reasoning at all.
        ReasonerKind::Structural => {
            let mut told = classify_structural(model, need_all, types);
            if need_property_assertions {
                told.property_assertions = told_object_property_assertions(model);
                told.data_property_assertions = told_data_property_assertions(model);
            }
            told
        }
        ReasonerKind::Elk | ReasonerKind::Owlmake | ReasonerKind::Emr => {
            let union_elim = kind == ReasonerKind::Owlmake;
            if union_elim {
                status!("reason: using the built-in EL reasoner with union-elimination");
            }
            let _unions = crate::reason::el::eliminate_unions(union_elim);
            let probes = if check == PropertyCheck::Probe { object_property_signature(model) } else { Vec::new() };
            let r = Reasoner::classify_probing(model, &probes, need_property_assertions);
            if r.ignored() > 0 {
                status!("note: {} axiom(s) outside OWL 2 EL were ignored during reasoning", r.ignored());
            }
            let told = if check == PropertyCheck::Told { told_unsatisfiable_properties(model) } else { Vec::new() };
            // `all_subsumptions` is the full transitive closure — O(n·avg-supers)
            // entries, which is enormous on phenio-scale inputs; only build it when
            // indirect output actually needs it (the equivalence policy reads
            // `equivalent_class_pairs`, which scans the S-sets without a closure).
            let consistent = r.is_consistent();
            let unsat = r.unsatisfiable();
            let unsat_properties = el_unsatisfiable_properties(&r, consistent, &unsat, check, told);
            Classification {
                consistent,
                unsat,
                direct: r.direct_subsumptions(),
                all: if need_all { r.all_subsumptions() } else { Vec::new() },
                equiv: if need_equiv { r.equivalent_class_pairs() } else { Vec::new() },
                class_assertions: if types != Types::None { r.class_assertions() } else { Vec::new() },
                top: r.top_equivalents(),
                property_assertions: if need_property_assertions {
                    r.object_property_assertions()
                } else {
                    Vec::new()
                },
                data_property_assertions: Vec::new(),
                unsat_properties,
                holds_thing: true,
            }
        }
    })
}

/// The class hierarchy a reasoner infers, for a command that asks what is below a class.
pub(crate) struct Hierarchy {
    classified: Classification,
    /// The classification by the built-in EL engine, which answers for one class at a
    /// time; of the other reasoners `classified` holds every pair.
    el: Option<Reasoner>,
    pairs: HashSet<(String, String)>,
}

impl Hierarchy {
    pub(crate) fn of(model: &Model, kind: ReasonerKind) -> Result<Hierarchy> {
        let by_pairs = !kind.is_builtin_el();
        if !by_pairs {
            let _unions = crate::reason::el::eliminate_unions(kind == ReasonerKind::Owlmake);
            let el = Reasoner::classify(model);
            let classified = Classification {
                consistent: el.is_consistent(),
                unsat: el.unsatisfiable(),
                top: el.top_equivalents(),
                holds_thing: true,
                ..Default::default()
            };
            return Ok(Hierarchy { classified, el: Some(el), pairs: HashSet::new() });
        }
        let none = HashSet::new();
        let mut classified = classify(
            model,
            kind,
            true,
            false,
            Types::None,
            false,
            &none,
            PropertyCheck::None,
            kind.datatypes(false),
            kind.reading(),
        )?;
        let pairs = std::mem::take(&mut classified.all).into_iter().collect();
        Ok(Hierarchy { classified, el: None, pairs })
    }

    pub(crate) fn is_consistent(&self) -> bool {
        self.classified.consistent
    }

    /// The unsatisfiable named classes.
    pub(crate) fn unsatisfiable(&self) -> &[String] {
        &self.classified.unsat
    }

    /// The named classes equivalent to `owl:Thing`.
    pub(crate) fn top(&self) -> &[String] {
        &self.classified.top
    }

    /// The nodes of the hierarchy of `model`, which this was worked out of, as the EL
    /// reasoner numbers them; `None` of another reasoner. `numbers` is the numbering of the
    /// reasoners of one run, and `nth` which of them this is.
    pub(crate) fn nodes(
        &self,
        model: &Model,
        numbers: &mut crate::reason::elk_order::Numbers,
        nth: u32,
    ) -> Result<Option<crate::reason::elk_order::Nodes>> {
        let Some(el) = self.el.as_ref() else { return Ok(None) };
        let (root, imports) = crate::cmd::closure_documents(model)?;
        let closure: Vec<&Model> = std::iter::once(&root).chain(imports.iter().map(|(_, import)| import)).collect();
        let queue = crate::reason::elk_order::class_queue_of_closure(&closure);
        let (direct, mut equivalent) = (el.direct_subsumptions(), el.equivalent_class_pairs());
        equivalent.extend(self.top().iter().map(|class| (OWL_THING.to_string(), class.clone())));
        Ok(Some(crate::reason::elk_order::Nodes::of(&queue, &direct, &equivalent, &self.classified.unsat, numbers, nth)))
    }

    /// The named classes below `class` and not equivalent to it.
    pub(crate) fn strictly_below(&self, class: &str) -> Vec<String> {
        match &self.el {
            Some(el) => el.subclasses(class).into_iter().filter(|sub| !el.is_subsumed(class, sub)).collect(),
            None => {
                let above = |sub: &str| self.pairs.contains(&(class.to_string(), sub.to_string()));
                let below = self.pairs.iter().filter(|(_, sup)| sup == class);
                below.filter(|(sub, _)| sub != class && !above(sub)).map(|(sub, _)| sub.clone()).collect()
            }
        }
    }
}

/// The unsatisfiable object properties of an EL classification under `check`:
/// the probes [`Reasoner::classify_probing`] added, or the `told` ones.
fn el_unsatisfiable_properties(
    r: &Reasoner,
    consistent: bool,
    unsat: &[String],
    check: PropertyCheck,
    told: Vec<String>,
) -> Vec<String> {
    match check {
        _ if !consistent || !unsat.is_empty() => Vec::new(),
        PropertyCheck::Probe => r.unsatisfiable_probes(),
        PropertyCheck::Told => told,
        PropertyCheck::BottomNode | PropertyCheck::None => Vec::new(),
    }
}

/// Whether classifying the ontology changes it for as long as that takes, which counts
/// as a change of its content ([`Model::mark_root_changed`]). Probing states a probe of
/// each object property the ontology or one it imports names ([`PropertyCheck::Probe`]).
/// A reasoner that materializes expressions works on an ontology that imports this one:
/// a probe is stated in that, and this one is given an IRI to import it by where it has
/// none.
pub(crate) fn changed_to_classify(model: &Model, check: PropertyCheck, materializing: bool) -> bool {
    if materializing {
        return crate::build::model_ontology_id(model).0.is_none();
    }
    let names_object_property = |ac: &AnnotatedComponent<crate::model::Str>| {
        crate::sig::typed_signature(&ac.component).iter().any(|(k, _)| *k == crate::sig::kind::OBJECT_PROPERTY)
    };
    check == PropertyCheck::Probe && model.ont.iter().any(names_object_property)
}

/// The object properties in the ontology's signature, sorted: one probe each.
fn object_property_signature(model: &Model) -> Vec<String> {
    use horned_owl::model::{ObjectProperty, RcStr};
    use horned_owl::visitor::immutable::{Visit, Walk};

    #[derive(Default)]
    struct Properties(std::collections::BTreeSet<String>);
    impl Visit<RcStr> for Properties {
        fn visit_object_property(&mut self, p: &ObjectProperty<RcStr>) {
            if !self.0.contains(p.0.as_ref()) {
                self.0.insert(p.0.to_string());
            }
        }
    }
    let mut walk = Walk::new(Properties::default());
    for ac in model.ont.iter() {
        walk.component(&ac.component);
    }
    walk.into_visit().0.into_iter().collect()
}

/// The named object properties that are told sub-properties of
/// `owl:bottomObjectProperty` — directly, through other named properties, or
/// by a told equivalence — sorted.
pub(crate) fn told_unsatisfiable_properties(model: &Model) -> Vec<String> {
    use horned_owl::model::SubObjectPropertyExpression as SOPE;
    const BOTTOM: &str = "http://www.w3.org/2002/07/owl#bottomObjectProperty";
    // Each property's told sub-properties.
    let mut subs: HashMap<&str, Vec<&str>> = HashMap::new();
    for ac in model.ont.iter() {
        match &ac.component {
            Component::SubObjectPropertyOf(ax) => {
                if let (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(sub)), OPE::ObjectProperty(sup)) =
                    (&ax.sub, &ax.sup)
                {
                    subs.entry(sup.0.as_ref()).or_default().push(sub.0.as_ref());
                }
            }
            Component::EquivalentObjectProperties(ax) => {
                let named: Vec<&str> = ax
                    .0
                    .iter()
                    .filter_map(|ope| match ope {
                        OPE::ObjectProperty(p) => Some(p.0.as_ref()),
                        OPE::InverseObjectProperty(_) => None,
                    })
                    .collect();
                for &a in &named {
                    for &b in &named {
                        if a != b {
                            subs.entry(b).or_default().push(a);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut below: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let mut stack = vec![BOTTOM];
    while let Some(p) = stack.pop() {
        for &sub in subs.get(p).into_iter().flatten() {
            if below.insert(sub) {
                stack.push(sub);
            }
        }
    }
    below.remove(BOTTOM);
    below.into_iter().map(str::to_string).collect()
}

/// Which types of each individual the `ClassAssertion` generator asks the
/// reasoner for: none, its direct types, or under `--include-indirect` all of
/// them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Types {
    None,
    Direct,
    All,
}

/// The named individuals of the signature that the reasoner reads nothing
/// about, and the classes it holds. `jfact` reads past every SWRL rule, so it
/// never meets an individual that only rules name; it gives one the bottom node
/// as its direct types, and as all of them every class it holds, `owl:Thing`
/// and `owl:Nothing` among them. Every other reasoner meets every individual.
#[derive(Default)]
struct Unmet {
    /// Sorted.
    individuals: Vec<String>,
    classes: Vec<String>,
}

impl Unmet {
    fn of(model: &Model, kind: ReasonerKind) -> Unmet {
        if kind != ReasonerKind::JFact {
            return Unmet::default();
        }
        let reading = kind.reading();
        let mut met = HashSet::new();
        let mut named = std::collections::BTreeSet::new();
        let mut classes = std::collections::BTreeSet::from([OWL_THING.to_string(), OWL_NOTHING.to_string()]);
        for ac in model.ont.iter() {
            let reads = reading.reads(&ac.component);
            for (k, iri) in crate::sig::typed_signature(&ac.component) {
                match k {
                    crate::sig::kind::NAMED_INDIVIDUAL if reads => {
                        met.insert(iri);
                    }
                    crate::sig::kind::NAMED_INDIVIDUAL => {
                        named.insert(iri);
                    }
                    crate::sig::kind::CLASS if reads => {
                        classes.insert(iri);
                    }
                    _ => {}
                }
            }
        }
        let individuals: Vec<String> = named.into_iter().filter(|i| !met.contains(i)).collect();
        Unmet { classes: classes.into_iter().collect(), individuals }
    }

    /// The class assertions the `ClassAssertion` generator makes of the
    /// individuals the reasoner never meets, given the classes it found
    /// unsatisfiable.
    fn class_assertions(&self, unsat: &[String], types: Types) -> Vec<(String, String)> {
        let classes: Vec<&str> = match types {
            Types::None => return Vec::new(),
            Types::Direct => std::iter::once(OWL_NOTHING)
                .chain(unsat.iter().map(String::as_str).filter(|c| *c != OWL_NOTHING))
                .collect(),
            Types::All => self.classes.iter().map(String::as_str).collect(),
        };
        self.individuals
            .iter()
            .flat_map(|i| classes.iter().map(move |c| (i.clone(), c.to_string())))
            .collect()
    }
}

/// The axioms that name the terms `reason` gives inferences to: those of `model` and
/// its imports, or `model`'s own where the closure outlives its imports
/// ([`Model::outlives_imports`]), which is reasoned over all the same.
pub(crate) fn naming_axioms(model: &Model) -> impl Iterator<Item = &AnnotatedComponent<crate::model::Str>> {
    let own = model.outlives_imports();
    model.ont.iter().filter(move |ac| !own || !model.imported_components.contains(*ac))
}

/// The named individuals of the signature of `model` and its imports
/// ([`naming_axioms`]), sorted.
fn individuals_in_signature(model: &Model) -> Vec<String> {
    let mut out: Vec<String> = in_signature(model, crate::sig::kind::NAMED_INDIVIDUAL).into_iter().collect();
    out.sort();
    out
}

/// The class assertions the structural reasoner makes: each named individual
/// with the types [`Told::types`] gives it from the named classes it is told
/// ([`naming_axioms`]) it is an instance of.
fn told_class_assertions(model: &Model, told: &Told, types: Types) -> Vec<(String, String)> {
    if types == Types::None {
        return Vec::new();
    }
    let mut asserted: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    for ac in naming_axioms(model) {
        if let Component::ClassAssertion(ClassAssertion { ce: CE::Class(c), i: Individual::Named(i) }) = &ac.component {
            asserted.entry(i.0.to_string()).or_default().push(c.0.to_string());
        }
    }
    if asserted.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, classes) in asserted {
        for c in told.types(&classes, types == Types::Direct) {
            out.push((i.clone(), c));
        }
    }
    out
}

/// The object property assertions the structural reasoner makes: those it is told
/// ([`naming_axioms`]) of a named property between named individuals.
fn told_object_property_assertions(model: &Model) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for ac in naming_axioms(model) {
        if let Component::ObjectPropertyAssertion(ObjectPropertyAssertion {
            ope: OPE::ObjectProperty(p),
            from: Individual::Named(from),
            to: Individual::Named(to),
        }) = &ac.component
        {
            out.push((from.0.to_string(), p.0.to_string(), to.0.to_string()));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The data property assertions the structural reasoner makes. It gives an individual
/// the values it is told of a property as values of that property and of every property
/// told to be below it, directly or not; each property is below
/// `owl:topDataProperty`, and `owl:bottomDataProperty` below each. A told equivalence
/// puts no property below another.
fn told_data_property_assertions(model: &Model) -> Vec<(String, String, Literal<crate::model::Str>)> {
    const TOP: &str = "http://www.w3.org/2002/07/owl#topDataProperty";
    const BOTTOM: &str = "http://www.w3.org/2002/07/owl#bottomDataProperty";
    let mut subs: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut told = Vec::new();
    for ac in naming_axioms(model) {
        match &ac.component {
            Component::SubDataPropertyOf(ax) => subs.entry(ax.sup.0.as_ref()).or_default().push(ax.sub.0.as_ref()),
            Component::DataPropertyAssertion(DataPropertyAssertion { dp, from: Individual::Named(from), to }) => {
                told.push((from.0.as_ref(), dp.0.as_ref(), to))
            }
            _ => {}
        }
    }
    let properties = match told.iter().any(|(_, p, _)| *p == TOP) {
        true => in_signature(model, crate::sig::kind::DATA_PROPERTY),
        false => HashSet::new(),
    };
    let mut out = BTreeSet::new();
    for (from, property, value) in told {
        let mut below: HashSet<&str> = HashSet::from([BOTTOM]);
        let mut stack = vec![property];
        if property == TOP {
            stack.extend(properties.iter().map(String::as_str));
        }
        while let Some(p) = stack.pop() {
            if below.insert(p) {
                stack.extend(subs.get(p).into_iter().flatten().copied());
            }
        }
        out.extend(below.into_iter().map(|p| (from.to_string(), p.to_string(), value.clone())));
    }
    out.into_iter().collect()
}

/// The class assertions the `ClassAssertion` generator makes, from what the
/// reasoner reported ([`Classification::class_assertions`]): each named
/// individual of the signature with its types. The EL and DL reasoners give
/// an individual whose named types are all equivalent to `owl:Thing`, or that
/// has none, the top node, `owl:Thing` and its equivalents; asked for every
/// type, they give each individual the classes above its direct types and the
/// top node too. whelk gives an individual it does not hold `owl:Thing`. The
/// structural reasoner gives an individual the types it is told and no other.
fn class_assertion_types(
    kind: ReasonerKind,
    individuals: &[String],
    reported: Vec<(String, String)>,
    top: &[String],
    all: &[(String, String)],
    types: Types,
) -> Vec<(String, String)> {
    if types == Types::None {
        return Vec::new();
    }
    match kind {
        ReasonerKind::Structural => return reported,
        ReasonerKind::Whelk => {
            let held: HashSet<&str> = reported.iter().map(|(i, _)| i.as_str()).collect();
            let mut out: Vec<(String, String)> = individuals
                .iter()
                .filter(|i| !held.contains(i.as_str()))
                .map(|i| (i.clone(), OWL_THING.to_string()))
                .collect();
            out.extend(reported);
            return out;
        }
        _ => {}
    }
    let mut by_individual: HashMap<&str, std::collections::BTreeSet<&str>> = HashMap::new();
    for (i, c) in &reported {
        if c != OWL_THING && c != OWL_NOTHING {
            by_individual.entry(i.as_str()).or_default().insert(c.as_str());
        }
    }
    let mut out = Vec::new();
    for i in individuals {
        let mut classes = by_individual.remove(i.as_str()).unwrap_or_default();
        if types == Types::All {
            let direct: Vec<&str> = classes.iter().copied().collect();
            for d in direct {
                let from = all.partition_point(|(sub, _)| sub.as_str() < d);
                classes.extend(all[from..].iter().take_while(|(sub, _)| sub == d).map(|(_, sup)| sup.as_str()));
            }
        }
        if types == Types::All || classes.iter().all(|c| top.iter().any(|t| t == c)) {
            classes.insert(OWL_THING);
            classes.extend(top.iter().map(String::as_str));
        }
        out.extend(classes.into_iter().map(|c| (i.clone(), c.to_string())));
    }
    out
}

/// `--reasoner structural` — the told class hierarchy.
///
/// This is a *told* hierarchy ([`Told`]), not a reasoner: it is the transitive
/// closure of the told parents, with no normalisation, no ∃-role reasoning and no
/// satisfiability testing at all: no class is ever reported unsatisfiable —
/// `owl:Nothing` included — and the ontology is always consistent. It is a legal
/// `--reasoner` value, and a repo may well be configured with it, so it has to stay
/// this weak rather than quietly running the full EL engine — which would report
/// inferences a told hierarchy does not make, and unsatisfiable classes it can
/// never find.
fn classify_structural(model: &Model, need_all: bool, types: Types) -> Classification {
    status!("reason: using the structural reasoner (told class hierarchy)");
    let told = Told::to_infer(model);
    let mut all: Vec<(String, String)> = Vec::new();
    let mut equiv: Vec<(String, String)> = Vec::new();
    let mut direct: Vec<(String, String)> = Vec::new();
    for c in signature_classes(model) {
        let node = told.node(&c);
        if !told.top.contains(&c) {
            equiv.extend(node.iter().filter(|d| **d != c).map(|d| (c.clone().min(d.clone()), c.clone().max(d.clone()))));
        }
        // A class of the bottom node is below `owl:Nothing`, and nothing is said of what
        // else it is below.
        if node.iter().any(|d| d == OWL_NOTHING) {
            direct.push((c.clone(), OWL_NOTHING.to_string()));
            all.push((c, OWL_NOTHING.to_string()));
            continue;
        }
        direct.extend(told.super_nodes(&c).iter().flat_map(|n| n.iter()).map(|d| (c.clone(), d.clone())));
        if need_all {
            all.extend(told.ancestors_of(&c).iter().map(|d| (c.clone(), d.clone())));
        }
    }
    for pairs in [&mut all, &mut equiv, &mut direct] {
        pairs.sort();
        pairs.dedup();
    }
    Classification {
        // A told hierarchy has no satisfiability test: it never reports an
        // inconsistency, an unsatisfiable class or an unsatisfiable property.
        consistent: true,
        unsat: Vec::new(),
        direct,
        all,
        equiv,
        class_assertions: told_class_assertions(model, &told, types),
        top: told.top.iter().filter(|c| *c != OWL_THING).cloned().collect(),
        property_assertions: Vec::new(),
        data_property_assertions: Vec::new(),
        unsat_properties: Vec::new(),
        holds_thing: true,
    }
}

/// The parents `axioms` tell of each named class: the named superclass of a
/// `SubClassOf` it is the subclass of, or the named conjuncts of an
/// intersection there; and in an `EquivalentClasses` it is a member of, every
/// other named member and the named conjuncts of every other intersection.
/// Nothing else is told: a restriction, a union or a complement names no
/// parent.
pub(crate) fn told_parents<'a>(
    axioms: impl Iterator<Item = &'a AnnotatedComponent<crate::model::Str>>,
) -> HashMap<&'a str, Vec<&'a str>> {
    // A named class, or the named conjuncts of an intersection, nested
    // intersections included.
    fn named_conjuncts<'a>(ce: &'a CE<horned_owl::model::RcStr>, out: &mut Vec<&'a str>) {
        match ce {
            CE::Class(c) => out.push(c.0.as_ref()),
            CE::ObjectIntersectionOf(ops) => {
                for op in ops {
                    if let CE::Class(c) = op {
                        out.push(c.0.as_ref());
                    } else if matches!(op, CE::ObjectIntersectionOf(_)) {
                        named_conjuncts(op, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut told: HashMap<&str, Vec<&str>> = HashMap::new();
    for ac in axioms {
        match &ac.component {
            Component::SubClassOf(sc) => {
                if let CE::Class(sub) = &sc.sub {
                    let mut parents = Vec::new();
                    named_conjuncts(&sc.sup, &mut parents);
                    told.entry(sub.0.as_ref()).or_default().extend(parents);
                }
            }
            Component::EquivalentClasses(eq) => {
                for member in &eq.0 {
                    let CE::Class(child) = member else { continue };
                    let mut parents = Vec::new();
                    for other in eq.0.iter().filter(|&o| o != member) {
                        named_conjuncts(other, &mut parents);
                    }
                    told.entry(child.0.as_ref()).or_default().extend(parents);
                }
            }
            _ => {}
        }
    }
    told
}

/// The equivalent classes a reasoner infers.
pub(crate) struct Equivalences {
    /// The classes, in pairs.
    pub pairs: Vec<(String, String)>,
    /// The unsatisfiable classes.
    pub unsat: Vec<String>,
    /// The classification of `whelk`, whose classes are each equivalent to a set in
    /// an order of its own ([`WhelkClassification::equivalents`](crate::reason::WhelkClassification::equivalents)).
    pub whelk: Option<crate::reason::WhelkClassification>,
}

/// The classes `kind` infers to be equivalent.
pub(crate) fn equivalences(model: &Model, kind: ReasonerKind) -> Result<Equivalences> {
    if matches!(kind, ReasonerKind::Elk | ReasonerKind::Owlmake) {
        let _unions = crate::reason::el::eliminate_unions(kind == ReasonerKind::Owlmake);
        let classified = Reasoner::classify(model);
        let (pairs, unsat) = (classified.equivalent_class_pairs(), classified.unsatisfiable());
        return Ok(Equivalences { pairs, unsat, whelk: None });
    }
    if kind == ReasonerKind::Whelk {
        let classified = crate::reason::WhelkClassification::classify(model)?;
        let (pairs, unsat) = (classified.equivalent_class_pairs(), classified.unsatisfiable());
        return Ok(Equivalences { pairs, unsat, whelk: Some(classified) });
    }
    let (none, datatypes) = (HashSet::new(), kind.datatypes(false));
    let reading = kind.reading();
    let found = classify(model, kind, false, true, Types::None, false, &none, PropertyCheck::None, datatypes, reading)?;
    Ok(Equivalences { pairs: found.equiv, unsat: found.unsat, whelk: None })
}

/// Each class's direct superclasses as `kind` gives them: every class of each
/// node directly above the class's own. Under `structural` those are the told
/// parents; under any other reasoner the superclasses with none of the class's
/// other superclasses strictly below them. `whelk` takes one class of each
/// such node, the first its walk over the class's subsumers reaches.
/// `owl:Thing` is no superclass, and `owl:Nothing` is one under `structural`
/// alone, of a class told it is below it. `datatypes` is what the
/// reasoner does with a datatype outside the OWL 2 datatype map. `restrictions`
/// says that `model` has classes that stand for restrictions, which leaves the
/// told hierarchy with its ends apart ([`Told::with_ends_apart`]).
pub(crate) fn direct_superclass_nodes(
    model: &Model,
    kind: ReasonerKind,
    datatypes: Datatypes,
    restrictions: bool,
) -> Result<Vec<(String, String)>> {
    match kind {
        ReasonerKind::Structural => {
            let told = Told::of(model);
            let told = if restrictions { told.with_ends_apart() } else { told };
            let mut direct: Vec<(String, String)> = Vec::new();
            for c in signature_classes(model).into_iter().filter(|c| c != OWL_NOTHING) {
                let above = told.super_nodes(&c);
                direct.extend(
                    above.iter().flat_map(|n| n.iter()).filter(|d| *d != OWL_THING).map(|d| (c.clone(), d.clone())),
                );
            }
            direct.sort();
            return Ok(direct);
        }
        ReasonerKind::Whelk => {
            return Ok(crate::reason::WhelkClassification::classify(model)?.direct_subsumptions())
        }
        _ => {}
    }
    let (none, reading) = (HashSet::new(), kind.reading());
    let all = classify(model, kind, true, false, Types::None, false, &none, PropertyCheck::None, datatypes, reading)?.all;
    let mut supers: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (a, b) in &all {
        if a != b && ![a, b].iter().any(|c| *c == OWL_THING || *c == OWL_NOTHING) {
            supers.entry(a.as_str()).or_default().insert(b.as_str());
        }
    }
    let sub_of = |a: &str, b: &str| supers.get(a).is_some_and(|s| s.contains(b));
    let mut out: Vec<(String, String)> = Vec::new();
    for (&c, sups) in &supers {
        // The class's own node is no superclass of it.
        let strict: Vec<&str> = sups.iter().copied().filter(|&d| !sub_of(d, c)).collect();
        for &d in &strict {
            let between = strict.iter().any(|&e| e != d && sub_of(e, d) && !sub_of(d, e));
            if !between {
                out.push((c.to_string(), d.to_string()));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// What a classification says about an ontology's coherence, for [`validate`].
pub(crate) struct Validation<'a> {
    pub consistent: bool,
    /// The unsatisfiable classes, in the order the reasoner's bottom node lists
    /// them (see [`unsatisfiable_in_node_order`]).
    pub unsatisfiable: &'a [String],
    /// The unsatisfiable object properties, sorted.
    pub unsatisfiable_properties: &'a [String],
    /// `-D/--dump-unsatisfiable`, with the model the module is extracted from.
    pub dump: Option<(&'a std::path::Path, Option<&'a Model>)>,
    /// `--allow-incoherent`, for a command that has it.
    pub allow_incoherent: Option<bool>,
}

/// Check a classification before anything is inferred from it. An
/// inconsistent ontology fails; then one with an unsatisfiable class, whose
/// module is first written to the dump file; then one with an unsatisfiable
/// object property. `--allow-incoherent` reports the unsatisfiable classes or
/// properties and goes on.
///
/// Each failure is reported on the console as a logged error — a count line
/// followed by one line per class or property: CI jobs grep the log for the
/// wording, and a recipe that redirects the console (`reason … > report.txt`)
/// keeps the whole list as its report.
pub(crate) fn validate(v: &Validation) -> Result<()> {
    let hint = if v.allow_incoherent.is_some() { " Use --allow-incoherent to override." } else { "" };
    let allowed = v.allow_incoherent == Some(true);
    if !v.consistent {
        let mut lines = vec!["The ontology is inconsistent. TIP: use a tool like Protege to find explanations".to_string()];
        if v.dump.is_some() {
            // No module is written for an inconsistent ontology.
            lines.push(
                "Unfortunately, robot is not able to generate an unsatisfiable minimal model for inconsistent ontologies at this time.\n"
                    .to_string(),
            );
            lines.push("TIP: remove individuals from ontology and try again".to_string());
        }
        log_reasoner_errors(&lines);
        bail!("ontology is inconsistent (owl:Thing is unsatisfiable)");
    }
    if !v.unsatisfiable.is_empty() {
        log_unsatisfiable(v.unsatisfiable);
        if let Some((path, model)) = v.dump {
            dump_unsatisfiable_module(model, v.unsatisfiable, path)?;
        }
        if !allowed {
            bail!("ontology is incoherent: {} unsatisfiable class(es).{hint}", v.unsatisfiable.len());
        }
        return Ok(());
    }
    if !v.unsatisfiable_properties.is_empty() {
        // Listed in the hash order of the set they are gathered in.
        let names = v.unsatisfiable_properties;
        let hashes: Vec<i32> = names.iter().map(|p| crate::owlapi_hash::object_property_hash(p)).collect();
        let mut lines = vec![format!("There are {} unsatisfiable properties in the ontology.", names.len())];
        for i in crate::owlapi_hash::hashset_order(&hashes) {
            lines.push(format!("    unsatisfiable property: {}", names[i]));
        }
        log_reasoner_errors(&lines);
        if !allowed {
            bail!("ontology is incoherent: {} unsatisfiable object propert{}.{hint}", names.len(),
                if names.len() == 1 { "y" } else { "ies" });
        }
    }
    Ok(())
}

/// Classify `model` with `kind` and [`validate`] the result, for a command that
/// reasons only to check the ontology first. `materializing` selects the
/// property check and the datatypes of a reasoner wrapped for expression
/// materialization.
pub(crate) fn validate_model(model: &Model, kind: ReasonerKind, materializing: bool) -> Result<()> {
    let cls = classify(
        model,
        kind,
        false,
        false,
        Types::None,
        false,
        &HashSet::new(),
        kind.property_check(materializing),
        kind.datatypes(materializing),
        kind.reading(),
    )?;
    let listed = unsatisfiable_in_node_order(kind, &cls.unsat, || crate::reason::elk_order::class_queue(&model.ont, model.natural_order()));
    validate(&Validation {
        consistent: cls.consistent,
        unsatisfiable: &listed,
        unsatisfiable_properties: &cls.unsat_properties,
        dump: None,
        allow_incoherent: None,
    })
}

/// The unsatisfiable classes in the order the reasoner's bottom node lists its
/// members. The EL engine's node lists them in the order its index first names
/// them, which is read off the model (`queue`, asked for only when a class is
/// unsatisfiable); every other reasoner's node in its classes' hash order.
pub(crate) fn unsatisfiable_in_node_order(
    kind: ReasonerKind,
    unsat: &[String],
    queue: impl FnOnce() -> Vec<horned_owl::model::IRI<horned_owl::model::RcStr>>,
) -> Vec<String> {
    if unsat.is_empty() {
        Vec::new()
    } else if kind.is_builtin_el() {
        crate::reason::elk_order::bottom_node_order(&queue(), unsat)
    } else {
        crate::owlapi_hash::class_node_order(unsat).into_iter().map(|i| unsat[i].clone()).collect()
    }
}

/// Log a reasoner check's failure on the console as errors, one per line, all
/// under one time stamp.
fn log_reasoner_errors(lines: &[String]) {
    let stamp = log_stamp();
    for msg in lines {
        crate::build::console_line(&format!("{stamp} ERROR org.obolibrary.robot.ReasonerHelper - {msg}"));
    }
}

/// Report unsatisfiable classes on the console as a logged error: a count line,
/// then one `    unsatisfiable: <IRI>` line per class in the order given.
fn log_unsatisfiable(listed: &[String]) {
    let mut lines = vec![format!("There are {} unsatisfiable classes in the ontology.", listed.len())];
    lines.extend(listed.iter().map(|name| format!("    unsatisfiable: {name}")));
    log_reasoner_errors(&lines);
}

/// Insert an inferred axiom. Returns whether it was newly added.
///
/// Annotated with `is_inferred true`, it takes the place of the same axiom
/// asserted without annotations, which is then the inferred one.
///
/// The root counts as changed ([`Model::mark_root_changed`]) but where it states
/// the axiom already and none is annotated.
fn insert_axiom(
    model: &mut Model,
    component: Component<crate::model::Str>,
    annotate: bool,
    infer_prop: &horned_owl::model::AnnotationProperty<crate::model::Str>,
) -> Result<bool> {
    let plain = AnnotatedComponent { component, ann: Default::default() };
    if !annotate {
        // An inference the root's imports assert is asserted in the root as well.
        let added = model.assert_own(plain);
        if added {
            model.mark_root_changed();
        }
        return Ok(added);
    }
    let component = plain.component;
    if !matches!(component, Component::SubClassOf(_)) && Behaviour::ReasonMarksSubclassesAlone.is_reproduced() {
        // The axiom's type, by the class name the message gives it.
        let class = match &component {
            Component::EquivalentClasses(_) => "OWLEquivalentClassesAxiomImpl",
            Component::ClassAssertion(_) => "OWLClassAssertionAxiomImpl",
            Component::ObjectPropertyAssertion(_) => "OWLObjectPropertyAssertionAxiomImpl",
            Component::DataPropertyAssertion(_) => "OWLDataPropertyAssertionAxiomImpl",
            other => unreachable!("reason asserts no {:?}", horned_owl::model::Kinded::kind(other)),
        };
        bail!("AXIOM TYPE ERROR cannot annotate axioms of type: class uk.ac.manchester.cs.owl.owlapi.{class}");
    }
    // The annotated copy replaces the root's own; an import's stays the import's.
    let plain = AnnotatedComponent { component: component.clone(), ann: Default::default() };
    if !model.imported_components.contains(&plain) {
        model.ont.remove(&plain);
    }
    model.mark_root_changed();
    let ann = inferred(&model.build, infer_prop);
    Ok(crate::strings::insert(&mut model.ont, AnnotatedComponent { component, ann }))
}

/// The annotation that marks an inferred axiom.
fn inferred(
    build: &horned_owl::model::Build<crate::model::Str>,
    infer_prop: &horned_owl::model::AnnotationProperty<crate::model::Str>,
) -> std::collections::BTreeSet<Annotation<crate::model::Str>> {
    std::collections::BTreeSet::from([Annotation {
        ann: Default::default(),
        ap: infer_prop.clone(),
        av: AnnotationValue::Literal(crate::strings::stated(build, "true")),
    }])
}

/// The axioms `--exclude-duplicate-axioms` counts as asserted: those of the
/// root and its imports, or of its imports alone where the root is emptied
/// ([`emptied_root`]), each as stated, so an axiom asserted with annotations
/// is not one inferred without them. One of a closure that outlives the root's
/// imports ([`Model::outlives_imports`]) is not among them.
fn asserted(model: &Model, fresh: bool) -> impl Iterator<Item = &Component<crate::model::Str>> {
    naming_axioms(model)
        .filter(move |ac| {
            let imports_state = model.imported_components.contains(*ac) || model.also_imported.contains(*ac);
            ac.ann.is_empty() && (!fresh || imports_state)
        })
        .map(|ac| &ac.component)
}

fn existing_subclass_pairs(model: &Model, fresh: bool) -> HashSet<(String, String)> {
    let mut out = HashSet::new();
    for component in asserted(model, fresh) {
        if let Component::SubClassOf(sc) = component {
            if let (CE::Class(a), CE::Class(b)) = (&sc.sub, &sc.sup) {
                out.insert((a.0.as_ref().to_string(), b.0.as_ref().to_string()));
            }
        }
    }
    out
}

/// The named superclasses that the root or an import states each of the classes `of` to
/// have, but for the class itself and `owl:Thing`. A class without one is not in it.
fn stated_superclasses(model: &Model, of: &[String]) -> HashMap<String, HashSet<String>> {
    let of: HashSet<&str> = of.iter().map(String::as_str).collect();
    let mut out: HashMap<String, HashSet<String>> = HashMap::new();
    for ac in naming_axioms(model) {
        if let Component::SubClassOf(SubClassOf { sub: CE::Class(c), sup: CE::Class(x) }) = &ac.component {
            let (c, x) = (c.0.as_ref(), x.0.as_ref());
            if x != OWL_THING && x != c && of.contains(c) {
                out.entry(c.to_string()).or_default().insert(x.to_string());
            }
        }
    }
    out
}

/// Every equivalence between two NAMED classes the input already asserts,
/// normalised into **both** orders so `--equivalent-classes-allowed
/// asserted-only` can subtract them with one O(1) lookup however the reasoner
/// happened to order the inferred pair.
///
/// `EquivalentClasses` in OWL is an n-ary axiom, so `EquivalentClasses(A B C)`
/// asserts all three pairs; anonymous members (the genus-differentia definitions
/// that make up most of an OBO edit file) contribute nothing here.
fn asserted_equivalent_pairs(model: &Model) -> HashSet<(String, String)> {
    let mut out = HashSet::new();
    for ac in model.ont.iter() {
        if let Component::EquivalentClasses(eq) = &ac.component {
            let named: Vec<&str> = eq
                .0
                .iter()
                .filter_map(|ce| match ce {
                    CE::Class(c) => Some(c.0.as_ref()),
                    _ => None,
                })
                .collect();
            for &a in &named {
                for &b in &named {
                    if a != b {
                        out.insert((a.to_string(), b.to_string()));
                    }
                }
            }
        }
    }
    out
}

/// The `--exclude-tautologies all` checker: an EMPTY ontology as the premise,
/// asked whether it entails each candidate axiom.
///
/// [`crate::reason::entails`] reduces each conclusion axiom to a consistency test
/// against the premise; with an empty premise, "entailed" means "true in every
/// interpretation", i.e. a tautology. Every inferred axiom that passes the test
/// is dropped from the output.
///
/// The empty ontology says nothing of any individual, so one is in a class only
/// where everything is: `ClassAssertion(ObjectOneOf(:i :k) :i)` is no tautology.
pub(crate) struct TautologyChecker {
    empty: Model,
}

impl TautologyChecker {
    pub(crate) fn new() -> TautologyChecker {
        TautologyChecker { empty: Model::new() }
    }

    pub(crate) fn is_tautology(&self, component: &Component<crate::model::Str>) -> bool {
        let component = match component {
            Component::ClassAssertion(ax) if matches!(ax.i, horned_owl::model::Individual::Named(_)) => {
                let thing = horned_owl::model::Build::new_rc().class("http://www.w3.org/2002/07/owl#Thing");
                Component::SubClassOf(horned_owl::model::SubClassOf { sub: thing.into(), sup: ax.ce.clone() })
            }
            _ => component.clone(),
        };
        let mut ont = horned_owl::ontology::set::SetOntology::new();
        ont.insert(component);
        let conclusion =
            Model::from_parts(ont, crate::model::clone_prefixes(&self.empty.prefixes));
        crate::reason::entails(&self.empty, &conclusion)
    }
}

/// `-D/--dump-unsatisfiable`: write an **extracted debug module** for the
/// unsatisfiable classes, not a list of IRIs.
///
/// The dump seeds a BOT (⊥) module with the unsatisfiable classes and saves it,
/// each axiom annotated with the ontologies that state it where there are several
/// ([`say_where_stated`]), so the file can be opened in Protégé and the
/// contradiction traced.
/// A newline-separated IRI list cannot be loaded by anything and answers none of
/// the questions the dump exists to answer. Falls
/// back to the IRI list only if the model has already been released.
fn dump_unsatisfiable_module(
    model: Option<&Model>,
    unsat: &[String],
    path: &std::path::Path,
) -> Result<()> {
    let Some(model) = model else {
        std::fs::write(path, format!("{}\n", unsat.join("\n")))?;
        return Ok(());
    };
    let seed: HashSet<String> = unsat.iter().cloned().collect();
    let mut module = crate::extract::extract(model, &seed, crate::extract::Method::Bot);
    say_where_stated(&mut module, model)?;
    // The format comes from the path extension; default to RDF/XML when the
    // extension says nothing, rather than failing the dump.
    let fmt = crate::cmd::resolve_format(None, path).unwrap_or(crate::io::Format::RdfXml);
    crate::io::save_as(&mut module, path, fmt)?;
    status!(
        "reason: wrote the unsatisfiable-class module ({} seed class(es), {} axioms) to {}",
        unsat.len(),
        module.ont.iter().count(),
        path.display()
    );
    Ok(())
}

/// Annotate each axiom of `module` with the ID of every ontology of `model`'s
/// closure that states it (`rdfs:isDefinedBy`), whatever the annotations it
/// states it with. An ontology that imports nothing states every axiom itself.
fn say_where_stated(module: &mut Model, model: &Model) -> Result<()> {
    use horned_owl::model as m;
    let (root, imports) = crate::cmd::closure_documents(model)?;
    if imports.is_empty() {
        return Ok(());
    }
    let stated = |doc: &Model| {
        let (iri, version) = crate::build::model_ontology_id(doc);
        let unnamed = format!("Anonymous-{}", 2 + crate::cmd::diff::ids_read(doc.syntax, true));
        let id = crate::profile::ontology_id_text(iri.as_deref(), version.as_deref(), &unnamed);
        let axioms: HashSet<Component<m::RcStr>> =
            crate::profile::listed_axioms(doc).into_iter().map(|ax| ax.component).collect();
        (id, axioms)
    };
    let docs: Vec<_> = std::iter::once(&root).chain(imports.iter().map(|(_, doc)| doc)).map(stated).collect();
    let is_defined_by = module.build.annotation_property("http://www.w3.org/2000/01/rdf-schema#isDefinedBy");
    let axioms: Vec<_> = module.ont.iter().filter(|ac| !matches!(ac.component, Component::OntologyID(_))).cloned().collect();
    for ac in axioms {
        let component = crate::io::canonical_component(&ac.component);
        let component = component.as_ref().unwrap_or(&ac.component);
        let mut ann = ac.ann.clone();
        ann.extend(docs.iter().filter(|(_, axioms)| axioms.contains(component)).map(|(id, _)| m::Annotation {
            ap: is_defined_by.clone(),
            av: m::AnnotationValue::Literal(m::Literal::Simple { literal: id.clone() }),
            ann: Default::default(),
        }));
        module.ont.remove(&ac);
        module.ont.insert(AnnotatedComponent { component: ac.component, ann });
    }
    Ok(())
}

/// The named classes each axiom states equivalent, where it states nothing of
/// anything else, as `--exclude-duplicate-axioms` counts axioms ([`asserted`]).
fn stated_equivalences(model: &Model) -> HashSet<BTreeSet<String>> {
    asserted(model, false)
        .filter_map(|component| {
            let Component::EquivalentClasses(eq) = component else { return None };
            eq.0.iter()
                .map(|ce| match ce {
                    CE::Class(c) => Some(c.0.to_string()),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

/// The named classes an ontology's axioms and its imports' state equal: those one
/// `EquivalentClasses` axiom names, and those a chain of such axioms joins.
#[derive(Default)]
pub(crate) struct StatedEqual {
    node_of: HashMap<String, usize>,
}

impl StatedEqual {
    pub(crate) fn of(model: &Model) -> StatedEqual {
        let mut pairs: Vec<(String, String)> = Vec::new();
        for ac in model.ont.iter() {
            let Component::EquivalentClasses(eq) = &ac.component else { continue };
            let mut named = eq.0.iter().filter_map(|ce| match ce {
                CE::Class(c) => Some(c.0.to_string()),
                _ => None,
            });
            let Some(first) = named.next() else { continue };
            pairs.extend(named.map(|other| (first.clone(), other)));
        }
        let nodes = equivalence_nodes(&pairs, &[]);
        let members = nodes.iter().enumerate().flat_map(|(at, node)| node.iter().map(move |c| (c.to_string(), at)));
        StatedEqual { node_of: members.collect() }
    }

    pub(crate) fn holds(&self, a: &str, b: &str) -> bool {
        self.node_of.get(a).is_some_and(|node| self.node_of.get(b) == Some(node))
    }
}

/// The classes that are equivalent to each other, a node for each: those of
/// `pairs`, and `top` with `owl:Thing`.
fn equivalence_nodes<'a>(pairs: &'a [(String, String)], top: &'a [String]) -> Vec<BTreeSet<&'a str>> {
    let mut nodes: Vec<BTreeSet<&str>> = Vec::new();
    let mut node_of: HashMap<&str, usize> = HashMap::new();
    if top.iter().any(|c| c != OWL_THING) {
        let node: BTreeSet<&str> = top.iter().map(String::as_str).chain([OWL_THING]).collect();
        node_of.extend(node.iter().map(|c| (*c, 0)));
        nodes.push(node);
    }
    for (a, b) in pairs {
        let (a, b) = (a.as_str(), b.as_str());
        let at = match (node_of.get(a).copied(), node_of.get(b).copied()) {
            (Some(x), Some(y)) if x != y => {
                let moved = std::mem::take(&mut nodes[y]);
                node_of.extend(moved.iter().map(|c| (*c, x)));
                nodes[x].extend(moved);
                x
            }
            (Some(x), _) | (_, Some(x)) => x,
            (None, None) => {
                nodes.push(BTreeSet::new());
                nodes.len() - 1
            }
        };
        for c in [a, b] {
            nodes[at].insert(c);
            node_of.insert(c, at);
        }
    }
    nodes.retain(|n| !n.is_empty());
    nodes
}

fn existing_class_assertions(model: &Model) -> std::collections::HashSet<(String, String)> {
    let mut out = std::collections::HashSet::new();
    for component in asserted(model, false) {
        if let Component::ClassAssertion(ca) = component {
            if let (CE::Class(c), Individual::Named(i)) = (&ca.ce, &ca.i) {
                out.insert((i.0.as_ref().to_string(), c.0.as_ref().to_string()));
            }
        }
    }
    out
}

/// The classes the root declares, not those its imports declare.
fn own_declared_classes(model: &Model) -> HashSet<String> {
    let mut out = HashSet::new();
    for ac in model.ont.iter() {
        if let Component::DeclareClass(dc) = &ac.component {
            if !model.imported_components.contains(ac) {
                out.insert(dc.0 .0.as_ref().to_string());
            }
        }
    }
    out
}

/// The classes of the signature of `model` and its imports ([`naming_axioms`]).
pub(crate) fn signature_classes(model: &Model) -> HashSet<String> {
    in_signature(model, crate::sig::kind::CLASS)
}

/// The entities of one kind of the signature of `model` and its imports
/// ([`naming_axioms`]).
fn in_signature(model: &Model, kind: u8) -> HashSet<String> {
    naming_axioms(model)
        .flat_map(|ac| crate::sig::typed_signature(&ac.component))
        .filter(|(k, _)| *k == kind)
        .map(|(_, iri)| iri)
        .collect()
}

/// The root of `model` with its axioms removed, and the axioms its imports
/// lent, as `--create-new-ontology` leaves it to take the inferences: its
/// ontology ID and annotations stay, and so do the axioms the imports lent,
/// which still count as asserted and still declare what they declare. One that
/// it stated as well as an import is the import's from here on. Under
/// `--create-new-ontology-with-annotations` its annotation assertions stay as
/// well.
#[allow(clippy::type_complexity)]
fn emptied_root(
    model: &Model,
    annotations: bool,
) -> (Vec<AnnotatedComponent<crate::model::Str>>, crate::model::Lent) {
    let mut kept = Vec::new();
    let mut lent = model.imported_components.clone();
    for ac in model.ont.iter() {
        let own = match &ac.component {
            Component::OntologyID(_) | Component::DocIRI(_) | Component::OntologyAnnotation(_) => true,
            Component::AnnotationAssertion(_) => annotations,
            _ => false,
        };
        if !own && model.also_imported.contains(ac) {
            lent.insert(ac.clone());
        }
        if own || lent.contains(ac) {
            kept.push(ac.clone());
        }
    }
    (kept, lent)
}

/// The ontology that takes the inferences, of what [`emptied_root`] gives of a root.
fn new_root(
    (kept, imported): (Vec<AnnotatedComponent<crate::model::Str>>, crate::model::Lent),
    prefixes: horned_owl::curie::PrefixMapping,
) -> Model {
    let mut root = Model::from_parts(kept.into_iter().collect(), prefixes);
    root.imported_components = imported;
    root
}

/// An ontology with the IRI and the annotations of `model` and none of its axioms, to
/// take what is inferred of it. [`carry_what_was_read`] completes it.
pub(crate) fn emptied(model: &Model) -> Model {
    new_root(emptied_root(model, false), crate::model::clone_prefixes(&model.prefixes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use horned_owl::model::{Build, DeclareClass, DisjointClasses};
    use horned_owl::ontology::set::SetOntology;

    const NS: &str = "http://example.org/";

    fn model_of(comps: Vec<Component<crate::model::Str>>) -> Model {
        let mut ont: SetOntology<crate::model::Str> = SetOntology::new();
        for c in comps {
            ont.insert(c);
        }
        Model::from_parts(ont, crate::model::default_prefixes())
    }

    fn cls(b: &Build<crate::model::Str>, n: &str) -> CE<crate::model::Str> {
        CE::Class(b.class(format!("{NS}{n}")))
    }

    fn sub(b: &Build<crate::model::Str>, x: &str, y: &str) -> Component<crate::model::Str> {
        Component::SubClassOf(SubClassOf { sub: cls(b, x), sup: cls(b, y) })
    }

    fn decl(b: &Build<crate::model::Str>, n: &str) -> Component<crate::model::Str> {
        Component::DeclareClass(DeclareClass(b.class(format!("{NS}{n}"))))
    }

    fn equiv(b: &Build<crate::model::Str>, x: &str, y: &str) -> Component<crate::model::Str> {
        Component::EquivalentClasses(EquivalentClasses(vec![cls(b, x), cls(b, y)]))
    }

    fn opts_with(equiv_mode: &str) -> ReasonOptions {
        ReasonOptions {
            equivalent_classes_allowed: equiv_mode.to_string(),
            ..Default::default()
        }
    }

    /// `A ⊑ B` and `B ⊑ A`, so `A ≡ B` is INFERRED but never asserted.
    fn inferred_only_equivalence(b: &Build<crate::model::Str>) -> Vec<Component<crate::model::Str>> {
        vec![decl(b, "A"), decl(b, "B"), sub(b, "A", "B"), sub(b, "B", "A")]
    }

    // --- --equivalent-classes-allowed ------------------------------------

    #[test]
    fn equiv_mode_parses_every_robot_value_and_rejects_the_rest() {
        assert_eq!(EquivMode::parse("all").unwrap(), EquivMode::All);
        assert_eq!(EquivMode::parse("TRUE").unwrap(), EquivMode::All);
        assert_eq!(EquivMode::parse("none").unwrap(), EquivMode::None);
        assert_eq!(EquivMode::parse("false").unwrap(), EquivMode::None);
        assert_eq!(EquivMode::parse("asserted-only").unwrap(), EquivMode::AssertedOnly);
        assert_eq!(EquivMode::parse(" Asserted-Only ").unwrap(), EquivMode::AssertedOnly);
        // The whole point: a typo must NOT degrade to `all`.
        let err = EquivMode::parse("asserted_only").unwrap_err().to_string();
        assert!(err.contains("Invalid Equivalent Classes Allowed Error"), "{err}");
    }

    #[test]
    fn asserted_only_fails_on_a_newly_inferred_equivalence() {
        let b = Build::new_rc();
        let err = reason_with(
            model_of(inferred_only_equivalence(&b)),
            "elk",
            &opts_with("asserted-only"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("Equivalent Class Axiom Error"), "{err}");
    }

    #[test]
    fn asserted_only_permits_an_equivalence_the_input_already_states() {
        // OBA's three inferred pairs are all asserted in its import closure —
        // exactly why its reasoning QC asks for `asserted-only` over `none`.
        let b = Build::new_rc();
        let mut comps = inferred_only_equivalence(&b);
        comps.push(equiv(&b, "A", "B"));
        assert!(reason_with(model_of(comps.clone()), "elk", &opts_with("asserted-only")).is_ok());
        // …while `none` still rejects it, and `all` accepts anything.
        assert!(reason_with(model_of(comps.clone()), "elk", &opts_with("none")).is_err());
        assert!(reason_with(model_of(comps), "elk", &opts_with("all")).is_ok());
    }

    #[test]
    fn asserted_pairs_are_normalised_in_both_orders() {
        let b = Build::new_rc();
        // `EquivalentClasses` is n-ary: A≡B≡C asserts all three pairs.
        let m = model_of(vec![Component::EquivalentClasses(EquivalentClasses(vec![
            cls(&b, "A"),
            cls(&b, "B"),
            cls(&b, "C"),
        ]))]);
        let pairs = asserted_equivalent_pairs(&m);
        for (x, y) in [("A", "B"), ("B", "A"), ("A", "C"), ("C", "B")] {
            assert!(
                pairs.contains(&(format!("{NS}{x}"), format!("{NS}{y}"))),
                "missing {x}/{y}"
            );
        }
    }

    // --- the whelk backend must be able to see an equivalence ------------

    #[test]
    fn whelk_reports_inferred_equivalences_to_the_policy() {
        // CL classifies with `--reasoner whelk`. The whelk backend's "all
        // subsumptions" must not be the DIRECT list, which filters equivalence
        // pairs out and leaves the policy unable to fire.
        let b = Build::new_rc();
        let err = reason_with(
            model_of(inferred_only_equivalence(&b)),
            "whelk",
            &opts_with("asserted-only"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("Equivalent Class Axiom Error"), "{err}");

        let mut comps = inferred_only_equivalence(&b);
        comps.push(equiv(&b, "A", "B"));
        assert!(reason_with(model_of(comps), "whelk", &opts_with("asserted-only")).is_ok());
    }

    // --- --reasoner validation -------------------------------------------

    #[test]
    fn reasoner_names_are_validated() {
        for name in ["elk", "ELK", "HermiT", "jfact", "whelk", "EMR", "Structural", "owlmake"] {
            assert!(ReasonerKind::parse(name).is_ok(), "{name} should parse");
        }
        let err = ReasonerKind::parse(" Hermitt ").unwrap_err().to_string();
        assert_eq!(err, "INVALID REASONER ERROR unknown reasoner: hermitt");
        // `materialize` and `reduce` take every name but `emr`.
        assert!(ReasonerKind::parse_without_emr("WHELK").is_ok());
        let err = ReasonerKind::parse_without_emr("EMR").unwrap_err().to_string();
        assert_eq!(err, "INVALID REASONER ERROR unknown reasoner: emr");
        // …and the error surfaces from `reason_with` before any classification.
        let b = Build::new_rc();
        assert!(reason_with(model_of(vec![decl(&b, "A")]), "elkk", &ReasonOptions::default()).is_err());
    }

    // --- --axiom-generators ----------------------------------------------

    #[test]
    fn axiom_generators_are_mapped_and_unimplemented_ones_refused() {
        assert_eq!(parse_generators(&[]).unwrap(), vec![AxiomGenerator::SubClass]);
        assert_eq!(
            parse_generators(&["SubClass EquivalentClass".to_string()]).unwrap(),
            vec![AxiomGenerator::SubClass, AxiomGenerator::EquivalentClass]
        );
        // The hyphenated and plural spellings resolve to the same generators.
        assert_eq!(
            parse_generators(&["equivalent-classes".to_string(), "class-assertion".to_string()])
                .unwrap(),
            vec![AxiomGenerator::EquivalentClass, AxiomGenerator::ClassAssertion]
        );
        // A recognised name owlmake cannot infer is an error, NOT an empty
        // inference set with exit 0.
        let err = parse_generators(&["DisjointClasses".to_string()]).unwrap_err().to_string();
        assert!(err.contains("DisjointClasses"), "{err}");
        // An unknown name is an error too.
        let err = parse_generators(&["SubClassy".to_string()]).unwrap_err().to_string();
        assert!(err.contains("Invalid Axiom Generator Error"), "{err}");
    }

    // --- --reasoner structural -------------------------------------------

    #[test]
    fn structural_reasoner_is_the_told_hierarchy_only() {
        // `A ⊑ ∃r.X` with `∃r.X ⊑ D` entails `A ⊑ D` in EL, but the structural
        // backend does no reasoning, so it must not appear.
        let b = Build::new_rc();
        let r = b.object_property(format!("{NS}r"));
        let some = CE::ObjectSomeValuesFrom {
            ope: horned_owl::model::ObjectPropertyExpression::ObjectProperty(r),
            bce: Box::new(cls(&b, "X")),
        };
        let m = model_of(vec![
            decl(&b, "A"),
            decl(&b, "B"),
            decl(&b, "C"),
            decl(&b, "D"),
            sub(&b, "A", "B"),
            sub(&b, "B", "C"),
            Component::SubClassOf(SubClassOf { sub: cls(&b, "A"), sup: some.clone() }),
            Component::SubClassOf(SubClassOf { sub: some, sup: cls(&b, "D") }),
        ]);
        let c = classify_structural(&m, true, Types::None);
        let has = |sub: &str, sup: &str| {
            c.all.contains(&(format!("{NS}{sub}"), format!("{NS}{sup}")))
        };
        assert!(has("A", "B"));
        assert!(has("A", "C"), "told edges are closed transitively");
        assert!(!has("A", "D"), "structural must not do ∃-reasoning");
        // Transitive reduction keeps only the immediate told parent.
        assert!(c.direct.contains(&(format!("{NS}A"), format!("{NS}B"))));
        assert!(!c.direct.contains(&(format!("{NS}A"), format!("{NS}C"))));
        // It never reports unsatisfiability or inconsistency.
        assert!(c.consistent && c.unsat.is_empty());
    }

    #[test]
    fn structural_reasoner_sees_asserted_equivalences() {
        let b = Build::new_rc();
        let m = model_of(vec![decl(&b, "A"), decl(&b, "B"), equiv(&b, "A", "B")]);
        let c = classify_structural(&m, false, Types::None);
        assert_eq!(c.equiv, vec![(format!("{NS}A"), format!("{NS}B"))]);
    }

    // --- --exclude-tautologies all -----------------------------------------

    #[test]
    fn tautology_mode_parses() {
        assert_eq!(parse_tautologies(None).unwrap(), TautologyMode::Off);
        assert_eq!(parse_tautologies(Some("false")).unwrap(), TautologyMode::Off);
        // MONDO writes `--exclude-tautologies true`.
        assert_eq!(parse_tautologies(Some("true")).unwrap(), TautologyMode::Structural);
        assert_eq!(parse_tautologies(Some("Structural")).unwrap(), TautologyMode::Structural);
        assert_eq!(parse_tautologies(Some("ALL")).unwrap(), TautologyMode::All);
        assert!(parse_tautologies(Some("structrual")).is_err());
    }

    #[test]
    fn tautology_all_uses_real_entailment() {
        let b = Build::new_rc();
        let t = TautologyChecker::new();
        // Entailed by the EMPTY ontology, so a tautology…
        assert!(t.is_tautology(&Component::SubClassOf(SubClassOf {
            sub: cls(&b, "A"),
            sup: cls(&b, "A"),
        })));
        assert!(t.is_tautology(&Component::SubClassOf(SubClassOf {
            sub: CE::ObjectIntersectionOf(vec![cls(&b, "A"), cls(&b, "B")]),
            sup: cls(&b, "A"),
        })));
        // …and this one is not.
        assert!(!t.is_tautology(&Component::SubClassOf(SubClassOf {
            sub: cls(&b, "A"),
            sup: cls(&b, "B"),
        })));
    }

    /// An individual is in a class of an ontology that says nothing only where
    /// everything is, whatever the class says of that individual by name. An
    /// unnamed one is only said to be somewhere, which one of a list makes true.
    #[test]
    fn a_class_assertion_is_a_tautology_where_everything_is_in_the_class() {
        let b = Build::new_rc();
        let t = TautologyChecker::new();
        let named = |name: &str| Individual::Named(b.named_individual(format!("http://e.org/{name}")));
        let listed = CE::ObjectOneOf(vec![named("i"), named("k")]);
        let says = |ce: &CE<crate::model::Str>, i: Individual<crate::model::Str>| {
            t.is_tautology(&Component::ClassAssertion(ClassAssertion { ce: ce.clone(), i }))
        };
        assert!(!says(&listed, named("i")));
        assert!(!says(&CE::ObjectUnionOf(vec![cls(&b, "A"), listed.clone()]), named("i")));
        assert!(says(&CE::ObjectUnionOf(vec![listed.clone(), CE::ObjectComplementOf(Box::new(listed.clone()))]), named("i")));
        assert!(says(&CE::ObjectUnionOf(vec![cls(&b, "A"), CE::ObjectComplementOf(Box::new(cls(&b, "A")))]), named("i")));
        assert!(!says(&cls(&b, "A"), named("i")));
        assert!(says(&listed, Individual::Anonymous(b.anon("_:a"))));
    }

    // --- -D writes an extracted module -------------------------------------

    #[test]
    fn dump_unsatisfiable_writes_a_loadable_module() {
        // `A ⊑ B`, `A ⊑ C`, `B` and `C` disjoint ⟹ `A` is unsatisfiable.
        let b = Build::new_rc();
        let m = model_of(vec![
            decl(&b, "A"),
            decl(&b, "B"),
            decl(&b, "C"),
            sub(&b, "A", "B"),
            sub(&b, "A", "C"),
            Component::DisjointClasses(DisjointClasses(vec![cls(&b, "B"), cls(&b, "C")])),
        ]);
        let path = crate::scratch::dir().join("unsat.ofn");
        let opts = ReasonOptions {
            allow_incoherent: true,
            dump_unsatisfiable: Some(path.clone()),
            ..Default::default()
        };
        reason_with(m, "elk", &opts).expect("allow_incoherent");
        // The dump is an `extract`ed debug module, so it must parse as an
        // ontology and mention the unsatisfiable class — not be a bare IRI list.
        let dumped = crate::io::load(&path).expect("the dump is a loadable ontology");
        assert!(dumped.ont.iter().count() > 0);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("{NS}A")), "{text}");
        let _ = std::fs::remove_file(&path);
    }
}

/// The moment a logged error is stamped with, `YYYY-MM-DD HH:MM:SS,mmm`.
pub(crate) fn log_stamp() -> String {
    std::process::Command::new("date")
        .arg("+%Y-%m-%d %H:%M:%S,%3N")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "0000-00-00 00:00:00,000".to_string())
}

/// A warning on the console, in the log's line format, from `logger`.
pub(crate) fn log_warn(logger: &str, msg: &str) {
    let stamp = log_stamp();
    crate::build::console_line(&format!("{stamp} WARN  {logger} - {msg}"));
}

/// An error on the console, in the log's line format, from `logger`.
pub(crate) fn log_error(logger: &str, msg: &str) {
    let stamp = log_stamp();
    crate::build::console_line(&format!("{stamp} ERROR {logger} - {msg}"));
}
