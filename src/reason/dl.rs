//! OWL 2 DL reasoning — the `--reasoner hermit`/`jfact` backend.
//!
//! Delegates to [hermit-rs](https://github.com/EBISPOT/hermit-rs), an OWL 2 DL
//! reasoner (hypertableau calculus with validated blocking) built on the same
//! horned-owl object model as owlmake. It covers full SROIQ(D): nominals,
//! cardinality restrictions, role chains, datatypes — so an ontology that needs
//! more than the EL profile still classifies.
//!
//! This module is a thin adapter: it presents the [`DlReasoner`] query API used
//! by `reason`/`explain`/`measure` and the entailment checker, and answers each
//! query with the corresponding hermit-rs reasoner service. hermit-rs is
//! hardcoded to horned-owl's `ArcStr` IRI backing type (its tableau is `Send`),
//! while owlmake standardizes on `RcStr`, so [`DlReasoner::classify`] converts
//! the ontology once at the boundary, rebuilding every component through an
//! `ArcStr` build.
//!
//! Unlike a plain ALC tableau, which can only drop and count the axioms it
//! does not understand, hermit-rs *rejects* ontologies outside OWL 2 DL, e.g.
//! a Self restriction on a non-simple role, instead of silently weakening them.
//! Those errors surface as a panic with the hermit-rs message; every answer the
//! reasoner does give is sound and complete.
//!
//! A datatype outside the OWL 2 datatype map is read past, as HermiT's reasoner
//! factory reads it: a literal of one is a value of no known datatype. A
//! reasoner made [`Datatypes::Strict`] refuses it instead, with HermiT's
//! message, which [`DlReasoner::try_classify`] returns.
//!
//! A SWRL rule is DL-safe: its variables bind named individuals only. An
//! anonymous individual is a constant, and an axiom OWL 2 DL allows none in is
//! refused with HermiT's message. A reasoner made [`Reading::JFact`] reads past
//! every rule and every key, and takes an anonymous individual wherever one
//! stands, and `owl:topDataProperty` in every axiom but a disjointness
//! ([`TopData`]).
//!
//! A number is the value HermiT reads it as, whose syntax is wider than the
//! datatype's own ([`read_literal`]). One made [`Reading::JFact`] refuses an integer
//! too large for its datatype.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use horned_owl::model::{ArcStr, Build, Class, ClassExpression, RcStr};
use horned_owl::ontology::set::SetOntology;
use horned_owl::visitor::immutable::{Visit, Walk};

// The direct RcStr→ArcStr AST transform (`to_arc`) names a lot of horned-owl
// model types; alias the module rather than glob-import to keep them grouped.
use horned_owl::model as ho;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use hermit_rs::hierarchy::{ClassificationProgressMonitor, Hierarchy};
use hermit_rs::reasoner as hermit;

use crate::dosdp::java::decimal_digit;
use crate::emulation::Behaviour;
use crate::model::Model;
use crate::reason::chains::Chains;

/// Shared progress counters between the classification thread (which updates them
/// through [`ProgressMonitor`]) and a heartbeat thread (which renders them).
/// `total == 0` means the per-concept loop hasn't started yet — the classifier is
/// still in its silent setup phase (clausify + automata compile + the
/// consistency-check tableau), which on a large ontology is where most of the
/// time goes, so the heartbeat shows a plain elapsed timer there rather than a
/// frozen 0% bar.
#[derive(Default)]
struct ProgressState {
    done: AtomicUsize,
    total: AtomicUsize,
    /// Current setup phase, as a small code the heartbeat maps to a label:
    /// 0 = starting, 1 = clausify, 2 = compile, 3 = consistency, 4 = classify.
    phase: AtomicUsize,
}

/// Map a hermit-rs phase label to a [`ProgressState::phase`] code.
fn phase_code(phase: &str) -> usize {
    match phase {
        "clausify" => 1,
        "compile" => 2,
        "consistency" => 3,
        "classify" => 4,
        _ => 0,
    }
}

/// Human-readable description of a [`ProgressState::phase`] code.
fn phase_label(code: usize) -> &'static str {
    match code {
        1 => "clausifying axioms",
        2 => "compiling clauses + automata",
        3 => "consistency check",
        4 => "classifying",
        _ => "preparing",
    }
}

/// Forwards hermit-rs's `classification_progress(done, total)` callbacks into the
/// shared [`ProgressState`]. Cheap (atomic stores only) — the heartbeat thread
/// does the throttled rendering, so the per-concept loop is never slowed by I/O.
struct ProgressMonitor {
    state: Arc<ProgressState>,
}

impl ClassificationProgressMonitor<Class<ArcStr>> for ProgressMonitor {
    fn element_classified(&mut self, _element: &Class<ArcStr>) {}

    fn classification_progress(&mut self, done: usize, total: usize) {
        self.state.total.store(total, Ordering::Relaxed);
        self.state.done.store(done, Ordering::Relaxed);
    }

    fn classification_phase(&mut self, phase: &str) {
        self.state.phase.store(phase_code(phase), Ordering::Relaxed);
    }
}

/// How the reasoner treats a datatype outside the OWL 2 datatype map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Datatypes {
    /// Reasoning reads past it: a literal of such a datatype is a value of no
    /// known datatype, and a data range over one has values of its own.
    Lenient,
    /// The ontology is refused, with HermiT's message naming the datatype.
    Strict,
}

/// How the reasoner reads the axioms that not every reasoner takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// A SWRL rule is DL-safe: its variables bind named individuals only, so it
    /// adds to what holds of them and to no class. An axiom OWL 2 DL allows no
    /// anonymous individual in is refused when it has one. What a property chain says is
    /// lost where the build reproduces that ([`Behaviour::HermitLosesChains`]).
    Hermit,
    /// As [`Reading::Hermit`], with all that a chain says in every build. `owltools` has an
    /// older HermiT, and what that loses is not what the other does.
    HermitOfOwltools,
    /// Every SWRL rule and every key is read past, an anonymous individual is a
    /// constant in every axiom, `owl:topDataProperty` has the reading [`TopData`]
    /// gives it, and an integer that is no value of its datatype is refused
    /// ([`jfact_holds`]).
    JFact,
}

impl Reading {
    /// Whether a reasoner under this reading reads `component`.
    pub fn reads(self, component: &ho::Component<RcStr>) -> bool {
        self != Reading::JFact || !matches!(component, ho::Component::Rule(_) | ho::Component::HasKey(_))
    }
}

/// The hermit-rs configuration a query runs under: the defaults, with
/// `datatypes` deciding what a datatype outside the OWL 2 datatype map does.
fn configuration(datatypes: Datatypes) -> hermit_rs::configuration::Configuration {
    hermit_rs::configuration::Configuration {
        ignore_unsupported_datatypes: datatypes == Datatypes::Lenient,
        ..Default::default()
    }
}

/// [`configuration`], under which an inconsistent ontology is answered rather
/// than refused: it classifies to the collapsed hierarchy (every class in the
/// one ⊤/⊥ node). Inconsistency is an answer the callers read off that
/// hierarchy, through [`DlReasoner::is_consistent`] and
/// [`DlReasoner::unsatisfiable`], and report as they see fit; it is not a
/// failure of the reasoner.
fn answering_configuration(datatypes: Datatypes) -> hermit_rs::configuration::Configuration {
    hermit_rs::configuration::Configuration {
        throw_inconsistent_ontology_exception: false,
        ..configuration(datatypes)
    }
}

/// Classify `ont` under `configuration`, with a live terminal progress display.
/// A heartbeat thread renders elapsed time through the silent setup phase and a
/// `done/total` bar with ETA once per-concept classification begins; the final
/// summary line is printed when classification returns. Without progress it is
/// a plain classify. hermit-rs's refusal of the ontology is returned.
fn classify_with_progress(
    ont: &SetOntology<ArcStr>,
    configuration: &hermit_rs::configuration::Configuration,
) -> Result<Hierarchy<Class<ArcStr>>, String> {
    if !crate::progress::enabled() {
        return hermit::classify_with_configuration(ont, configuration);
    }

    let state = Arc::new(ProgressState::default());
    let finished = Arc::new(AtomicBool::new(false));
    let hb = {
        let (state, finished) = (state.clone(), finished.clone());
        std::thread::spawn(move || {
            let mut bar = crate::progress::Progress::new("reason", 0);
            let start = crate::time::Instant::now();
            while !finished.load(Ordering::Relaxed) {
                let el = start.elapsed().as_secs_f64();
                let total = state.total.load(Ordering::Relaxed);
                let done = state.done.load(Ordering::Relaxed);
                if total == 0 {
                    // Setup phase (no per-concept count yet): name the current
                    // step so the long, otherwise-silent clausify/compile/
                    // consistency work is visible, with a live elapsed timer.
                    let phase = phase_label(state.phase.load(Ordering::Relaxed));
                    bar.line(&format!(
                        "reason: hermit-rs {phase}…  {}",
                        crate::progress::fmt_hms(el),
                    ));
                } else {
                    let frac = (done as f64 / total as f64).min(1.0);
                    let w = 20usize;
                    let filled = (frac * w as f64).round() as usize;
                    let eta = if done > 0 {
                        el * (total as f64 - done as f64) / done as f64
                    } else {
                        0.0
                    };
                    bar.line(&format!(
                        "reason: hermit-rs  [{}{}] {:>3.0}%  {}/{} classes  {}  ~{} left",
                        "#".repeat(filled),
                        "-".repeat(w - filled),
                        frac * 100.0,
                        done,
                        total,
                        crate::progress::fmt_hms(el),
                        crate::progress::fmt_hms(eta),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            let el = crate::progress::fmt_hms(start.elapsed().as_secs_f64());
            let n = state.total.load(Ordering::Relaxed).max(state.done.load(Ordering::Relaxed));
            bar.finish_line(&format!("reason: hermit-rs classified {n} classes in {el}"));
        })
    };

    let mut monitor = ProgressMonitor { state };
    let result = hermit::classify_with_configuration_and_monitor(ont, configuration, &mut monitor);
    finished.store(true, Ordering::Relaxed);
    let _ = hb.join();
    result
}

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

/// The hermit-rs-backed DL reasoner over a snapshot of a [`Model`].
///
/// Construction ([`classify`](DlReasoner::classify)) only converts the
/// ontology; the expensive work runs lazily per query and is cached:
/// consistency and the class hierarchy each compute at most once, and
/// [`is_subsumed`](DlReasoner::is_subsumed) is answered with a single
/// satisfiability test, so it never pays for a full classification.
/// [`unsatisfiable`](DlReasoner::unsatisfiable) reads the ⊥-node off the
/// hierarchy and therefore does classify (once).
pub struct DlReasoner {
    /// The ontology, or what a jfact reasoner refuses it with ([`jfact_refuses`]).
    ont: Result<SetOntology<ArcStr>, String>,
    /// What the ontology's chains say, where [`Self::ont`] states it without them.
    chains: Option<Chains>,
    /// The named object properties in the ontology's signature, sorted, with
    /// `owl:topObjectProperty` and `owl:bottomObjectProperty` left out: the
    /// properties [`DlReasoner::object_property_assertions`] retrieves.
    object_properties: Vec<String>,
    /// What a datatype outside the OWL 2 datatype map does to every query.
    datatypes: Datatypes,
    /// HermiT's message for an anonymous individual OWL 2 DL does not allow where
    /// it stands ([`DlReasoner::worded`]).
    refusal: Option<String>,
    consistent: OnceLock<bool>,
    hierarchy: OnceLock<Hierarchy<Class<ArcStr>>>,
}

/// hermit-rs reports unsupported/out-of-DL input as `Err(String)`. The
/// `DlReasoner` API is infallible, so fail loudly here rather than return a
/// silently-unsound answer.
fn die(e: String) -> ! {
    panic!("dl (hermit-rs): {e}")
}

/// Convert owlmake's `SetOntology<RcStr>` into the `SetOntology<ArcStr>`
/// hermit-rs requires by a **direct AST transform**: walk every component and
/// rebuild it through an `ArcStr` [`Build`], re-interning each IRI/anonymous
/// individual as it goes. horned-owl has no cross-backing retyping of its own
/// (its visitors are fixed to a single backing type `A`), so this maps the
/// object model component-by-component.
///
/// The copy is structural: rebuilding the components directly yields a
/// logically identical ontology without parsing the ontology a second time,
/// which on an ontology the size of EFO would cost ~15 s of pure overhead
/// before any reasoning starts.
///
/// With it comes the message HermiT refuses the ontology with for an anonymous
/// individual OWL 2 DL does not allow where it stands, when there is one.
///
/// A jfact reasoner refuses an ontology itself ([`jfact_refuses`]).
fn to_arc(model: &Model, reading: Reading) -> (Result<SetOntology<ArcStr>, String>, Option<String>) {
    let cv = ArcConv::new(reading, false);
    let axioms = crate::reason::owl_axioms(model);
    if reading == Reading::JFact {
        if let Some(refusal) = jfact_refuses(axioms.iter().filter(|ac| reading.reads(&ac.component))) {
            return (Err(refusal), None);
        }
    }
    let top_data = (reading == Reading::JFact).then(|| TopData::of(axioms.iter()));
    let ont: SetOntology<ArcStr> = axioms
        .iter()
        // DocIRI is horned-owl bookkeeping (where the document was loaded
        // from), not an OWL axiom, and an OFN round trip drops it — so drop it
        // here too and reason over the same axiom set either way.
        .filter(|ac| !matches!(ac.component, ho::Component::DocIRI(_)) && reading.reads(&ac.component))
        .filter_map(|ac| match &top_data {
            Some(top_data) => top_data.read(ac),
            None => Some(Cow::Borrowed(ac)),
        })
        .map(|ac| cv.annotated_component(&ac))
        .collect();
    (Ok(ont), cv.refusal.into_inner())
}

/// The namespace of the constants hermit-rs makes of anonymous individuals.
const ANONYMOUS: &str = "internal:anonymous#";

/// The datatype HermiT gives the constant that stands for a literal of a datatype it
/// does not support, and so the literal it answers with.
const UNSUPPORTED: &str = "internal:anonymous-constants";

/// The values `model` states each individual to have of a data property, by property: by
/// a data property assertion, by a class assertion that comes to one (`DataHasValue`,
/// `DataSomeValuesFrom` of a single literal), and by a rule without a body. An anonymous
/// individual goes by the name of its constant ([`ANONYMOUS`]).
fn told_values(model: &Model) -> Result<HashMap<String, Vec<(String, ho::Literal<RcStr>)>>, String> {
    const LANG_STRING: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString";
    use hermit_rs::structural::{Fact, OWLAxioms, OWLNormalization};
    let cv = ArcConv::new(Reading::Hermit, true);
    let stating: SetOntology<ArcStr> = crate::reason::owl_axioms(model)
        .iter()
        .filter(|ac| {
            matches!(
                ac.component,
                ho::Component::ClassAssertion(_) | ho::Component::DataPropertyAssertion(_) | ho::Component::Rule(_)
            )
        })
        .map(|ac| cv.annotated_component(ac))
        .collect();
    let mut normalization = OWLNormalization::new(OWLAxioms::new(), 0);
    normalization.process_ontology(&stating)?;
    let build = Build::new_rc();
    let mut told: HashMap<String, Vec<(String, ho::Literal<RcStr>)>> = HashMap::new();
    for fact in normalization.into_axioms().facts {
        let Fact::DataPropertyAssertion { dp, from, to } = fact else { continue };
        let from = match from {
            ho::Individual::Named(from) => from.0.to_string(),
            ho::Individual::Anonymous(from) => format!("{ANONYMOUS}{}", &*from),
        };
        let to = match to {
            ho::Literal::Simple { literal } => ho::Literal::Simple { literal },
            ho::Literal::Language { literal, lang } => ho::Literal::Language { literal, lang },
            // HermiT reads one without a language as the plain literal.
            ho::Literal::Datatype { literal, datatype_iri } if &*datatype_iri == LANG_STRING => {
                ho::Literal::Simple { literal }
            }
            ho::Literal::Datatype { literal, datatype_iri } => {
                let supported = hermit_rs::datatype_value::is_supported_datatype(&datatype_iri);
                let datatype = if supported { &*datatype_iri } else { UNSUPPORTED };
                ho::Literal::Datatype { literal, datatype_iri: build.iri(datatype) }
            }
        };
        told.entry(dp.0.to_string()).or_default().push((from, to));
    }
    Ok(told)
}

/// The clauses and facts hermit-rs reasons over `ont` with.
fn clausified(ont: &SetOntology<ArcStr>, datatypes: Datatypes) -> Result<hermit_rs::model::DLOntology, String> {
    use hermit_rs::structural::{
        BuiltInPropertyManager, Configuration, OWLAxioms, OWLAxiomsExpressivity, OWLClausification, OWLNormalization,
        ObjectPropertyInclusionManager,
    };
    let mut normalization = OWLNormalization::new(OWLAxioms::new(), 0);
    normalization.process_ontology(ont)?;
    let definitions = normalization.definitions_count();
    let mut axioms = normalization.into_axioms();
    BuiltInPropertyManager::new().axiomatize_built_in_properties_as_needed(&mut axioms);
    let inclusions = ObjectPropertyInclusionManager::new(&mut axioms)?;
    inclusions.rewrite_negative_object_property_assertions(&mut axioms, definitions);
    inclusions.rewrite_axioms(&mut axioms, 0)?;
    let expressivity = OWLAxiomsExpressivity::new(&axioms);
    OWLClausification::new(Configuration { ignore_unsupported_datatypes: datatypes == Datatypes::Lenient }).clausify(
        "http://hermit-rs/anonymous-ontology",
        &axioms,
        &expressivity,
    )
}

/// A literal's lexical form and datatype as hermit-rs reads them, for one whose
/// value HermiT takes from a form outside the datatype's lexical space; `None` for
/// any other, which is read as it stands.
///
/// - An `xsd:decimal` may have an exponent, and digits of any script.
/// - The infinities of `xsd:float` and `xsd:double` are also spelled `Infinity`.
/// - An integer outside the range of the datatype derived from `xsd:integer` it is
///   written with is the integer.
fn read_literal(literal: &str, datatype: &str) -> Option<(String, String)> {
    let name = datatype.strip_prefix(XSD)?;
    let read = match (name, literal) {
        ("decimal", _) => plain_decimal(literal).filter(|plain| plain != literal)?,
        ("float" | "double", "Infinity") => "INF".to_string(),
        ("float" | "double", "-Infinity") => "-INF".to_string(),
        (
            "nonNegativeInteger" | "nonPositiveInteger" | "positiveInteger" | "negativeInteger" | "long" | "int"
            | "short" | "byte" | "unsignedLong" | "unsignedInt" | "unsignedShort" | "unsignedByte",
            _,
        ) => {
            let digits = literal.strip_prefix(['-', '+']).unwrap_or(literal);
            if digits.is_empty() || !digits.chars().all(|c| decimal_digit(c).is_some()) {
                return None;
            }
            return Some((literal.to_string(), format!("{XSD}integer")));
        }
        _ => return None,
    };
    Some((read, datatype.to_string()))
}

/// Whether jfact has a value for `literal`, an integer of a datatype derived from
/// `xsd:integer`: it holds each of a bounded range in a machine integer, one of an
/// unsigned datatype in the next larger one.
fn jfact_holds(literal: &str, datatype: &str) -> bool {
    let (least, most) = match datatype.strip_prefix(XSD).unwrap_or(datatype) {
        "byte" => (i8::MIN.into(), i8::MAX.into()),
        "short" => (i16::MIN.into(), i16::MAX.into()),
        "int" => (i32::MIN.into(), i32::MAX.into()),
        "long" => (i64::MIN.into(), i64::MAX.into()),
        "unsignedByte" => (0, i16::MAX.into()),
        "unsignedShort" => (0, i32::MAX.into()),
        "unsignedInt" => (0, i64::MAX.into()),
        "unsignedLong" | "nonNegativeInteger" => (0, i128::MAX),
        "positiveInteger" => (1, i128::MAX),
        "nonPositiveInteger" => (i128::MIN, 0),
        "negativeInteger" => (i128::MIN, -1),
        _ => return true,
    };
    let digits: String = literal
        .trim_start_matches(['-', '+'])
        .chars()
        .filter_map(|c| decimal_digit(c).and_then(|d| char::from_digit(d, 10)))
        .collect();
    // An integer past the ends of an `i128` is past every bound that is not one of them.
    let value = digits.parse::<i128>().unwrap_or(i128::MAX);
    let value = if literal.starts_with('-') { value.checked_neg().unwrap_or(i128::MIN) } else { value };
    (least..=most).contains(&value)
}

/// The first literal of `axioms` jfact has no value for ([`jfact_holds`]), in the words
/// it refuses the ontology with. An annotation's is no value to it, nor is one in a
/// datatype's definition.
fn jfact_refuses<'a>(axioms: impl Iterator<Item = &'a ho::AnnotatedComponent<RcStr>>) -> Option<String> {
    #[derive(Default)]
    struct Unheld(BTreeSet<(String, String)>);
    impl Visit<RcStr> for Unheld {
        fn visit_literal(&mut self, l: &ho::Literal<RcStr>) {
            if let ho::Literal::Datatype { literal, datatype_iri } = l {
                if read_literal(literal, datatype_iri).is_some() && !jfact_holds(literal, datatype_iri) {
                    self.0.insert((literal.clone(), datatype_iri.to_string()));
                }
            }
        }
    }
    let mut walk = Walk::new(Unheld::default());
    for ac in axioms {
        if !matches!(ac.component, ho::Component::AnnotationAssertion(_) | ho::Component::DatatypeDefinition(_)) {
            walk.component(&ac.component);
        }
    }
    let (literal, datatype) = walk.into_visit().0.pop_first()?;
    Some(format!("Value out of range: \"{literal}\" is no value of datatype <{datatype}>"))
}

const TOP_DATA_PROPERTY: &str = "http://www.w3.org/2002/07/owl#topDataProperty";
const BOTTOM_DATA_PROPERTY: &str = "http://www.w3.org/2002/07/owl#bottomDataProperty";

/// How jfact reads `owl:topDataProperty`, which hermit-rs takes only above another data
/// property.
///
/// Every individual has a value of it: its domain is a class of every individual, and
/// `DataSomeValuesFrom`, `DataHasValue` and `DataMinCardinality` of it are `owl:Thing`.
/// No individual has all its values in a range or a number of them:
/// `DataAllValuesFrom`, `DataMaxCardinality` and `DataExactCardinality` of it are
/// `owl:Nothing` ([`TopData::restriction`]). Nothing follows from its range, from a value
/// asserted of it, or from an axiom that puts it below another property or makes it
/// equivalent to one, but that such a property is `owl:topDataProperty` too: the ontology
/// is inconsistent where one is functional, is stated to lack a value of an individual,
/// or is `owl:bottomDataProperty`. A disjointness with it is left as it is, and
/// hermit-rs refuses it.
struct TopData {
    /// `owl:topDataProperty` and the properties it is told to be below.
    top: HashSet<String>,
}

impl TopData {
    fn of<'a>(axioms: impl Iterator<Item = &'a ho::AnnotatedComponent<RcStr>>) -> TopData {
        let mut above: HashMap<&str, Vec<&str>> = HashMap::new();
        for ac in axioms {
            match &ac.component {
                ho::Component::SubDataPropertyOf(x) => {
                    above.entry(x.sub.0.as_ref()).or_default().push(x.sup.0.as_ref());
                }
                ho::Component::EquivalentDataProperties(x) => {
                    for p in &x.0 {
                        above.entry(p.0.as_ref()).or_default().extend(x.0.iter().map(|q| -> &str { q.0.as_ref() }));
                    }
                }
                _ => {}
            }
        }
        let mut top = HashSet::from([TOP_DATA_PROPERTY.to_string()]);
        let mut pending = vec![TOP_DATA_PROPERTY];
        while let Some(p) = pending.pop() {
            for q in above.get(p).into_iter().flatten() {
                if top.insert(q.to_string()) {
                    pending.push(q);
                }
            }
        }
        TopData { top }
    }

    /// What `ac` is read as, or `None` where nothing follows from it.
    fn read<'c>(&self, ac: &'c ho::AnnotatedComponent<RcStr>) -> Option<Cow<'c, ho::AnnotatedComponent<RcStr>>> {
        use ho::Component as C;
        let is_top = |p: &ho::DataProperty<RcStr>| p.0.as_ref() == TOP_DATA_PROPERTY;
        let build = Build::new_rc();
        let every_individual = |sup: ClassExpression<RcStr>| {
            Some(C::SubClassOf(ho::SubClassOf { sub: build.class(OWL_THING).into(), sup }))
        };
        let inconsistent = || every_individual(build.class(OWL_NOTHING).into());
        let read = match &ac.component {
            C::SubDataPropertyOf(x) if is_top(&x.sub) => {
                self.top.contains(BOTTOM_DATA_PROPERTY).then(inconsistent).flatten()
            }
            C::EquivalentDataProperties(x) if x.0.iter().any(is_top) => {
                let others: Vec<_> = x.0.iter().filter(|p| !is_top(p)).cloned().collect();
                if self.top.contains(BOTTOM_DATA_PROPERTY) {
                    inconsistent()
                } else {
                    (others.len() > 1).then(|| C::EquivalentDataProperties(ho::EquivalentDataProperties(others)))
                }
            }
            C::DataPropertyDomain(x) if is_top(&x.dp) => every_individual(x.ce.clone()),
            C::DataPropertyRange(x) if is_top(&x.dp) => None,
            C::DataPropertyAssertion(x) if is_top(&x.dp) => None,
            C::FunctionalDataProperty(x) if self.top.contains(x.0 .0.as_ref()) => inconsistent(),
            C::NegativeDataPropertyAssertion(x) if self.top.contains(x.dp.0.as_ref()) => inconsistent(),
            _ => return Some(Cow::Borrowed(ac)),
        };
        read.map(|component| Cow::Owned(ho::AnnotatedComponent { component, ann: ac.ann.clone() }))
    }

    /// The class a restriction of `owl:topDataProperty` is, for a restriction of it.
    fn restriction(ce: &ClassExpression<RcStr>) -> Option<&'static str> {
        use ClassExpression as Ce;
        let (dp, class) = match ce {
            Ce::DataSomeValuesFrom { dp, .. } | Ce::DataHasValue { dp, .. } | Ce::DataMinCardinality { dp, .. } => {
                (dp, OWL_THING)
            }
            Ce::DataAllValuesFrom { dp, .. }
            | Ce::DataMaxCardinality { dp, .. }
            | Ce::DataExactCardinality { dp, .. } => (dp, OWL_NOTHING),
            _ => return None,
        };
        (dp.0.as_ref() == TOP_DATA_PROPERTY).then_some(class)
    }
}

/// The largest exponent [`plain_decimal`] writes out: the value of one has as
/// many digits.
const MAX_EXPONENT: i32 = 10_000;

/// `s` as a decimal without an exponent, in the digits 0 to 9: a sign, digits of
/// any script with a point among them, and an exponent, all but the digits
/// optional. `None` for any other text, and for an exponent past
/// [`MAX_EXPONENT`].
fn plain_decimal(s: &str) -> Option<String> {
    let (mantissa, exponent) = match s.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, crate::java_number::parse_int(exponent)?),
        None => (s, 0),
    };
    if exponent.unsigned_abs() > MAX_EXPONENT.unsigned_abs() {
        return None;
    }
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", mantissa.strip_prefix('+').unwrap_or(mantissa)),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = whole
        .chars()
        .chain(fraction.chars())
        .map(|c| decimal_digit(c).and_then(|d| char::from_digit(d, 10)))
        .collect::<Option<String>>()
        .filter(|digits| !digits.is_empty())?;
    let point = whole.chars().count() as i64 + i64::from(exponent);
    Some(if point <= 0 {
        format!("{sign}0.{}{digits}", "0".repeat(point.unsigned_abs() as usize))
    } else if point as usize >= digits.len() {
        format!("{sign}{digits}{}", "0".repeat(point as usize - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..point as usize], &digits[point as usize..])
    })
}

fn is_anonymous(i: &ho::Individual<RcStr>) -> bool {
    matches!(i, ho::Individual::Anonymous(_))
}

/// Re-interns an `RcStr`-backed object model into an `ArcStr`-backed one.
///
/// Every `IRI`/anonymous individual is rebuilt through `build`, which dedups
/// identical strings, so the result shares backing allocations exactly as a
/// freshly parsed ontology would.
struct ArcConv {
    build: Build<ArcStr>,
    reading: Reading,
    /// Whether a literal keeps the lexical form and datatype it is written with, and not
    /// those hermit-rs reads it by ([`read_literal`]).
    literals_as_written: bool,
    /// What HermiT says of the first anonymous individual it does not allow.
    refusal: RefCell<Option<String>>,
}

// The transform is exhaustively mechanical: one method per horned-owl model
// type, each reconstructing the `ArcStr` value from the `RcStr` one. Using the
// real horned-owl type names (rather than glob-importing) keeps every variant
// checked by the compiler — if horned-owl adds a component, this stops building.
impl ArcConv {
    fn new(reading: Reading, literals_as_written: bool) -> ArcConv {
        ArcConv {
            build: Build::new_arc(),
            reading,
            literals_as_written,
            refusal: RefCell::new(None),
        }
    }

    fn iri(&self, i: &ho::IRI<RcStr>) -> ho::IRI<ArcStr> {
        self.build.iri(&**i)
    }

    fn class(&self, c: &ho::Class<RcStr>) -> ho::Class<ArcStr> {
        ho::Class(self.iri(&c.0))
    }
    fn datatype(&self, d: &ho::Datatype<RcStr>) -> ho::Datatype<ArcStr> {
        ho::Datatype(self.iri(&d.0))
    }
    fn object_property(&self, p: &ho::ObjectProperty<RcStr>) -> ho::ObjectProperty<ArcStr> {
        ho::ObjectProperty(self.iri(&p.0))
    }
    fn data_property(&self, p: &ho::DataProperty<RcStr>) -> ho::DataProperty<ArcStr> {
        ho::DataProperty(self.iri(&p.0))
    }
    fn annotation_property(
        &self,
        p: &ho::AnnotationProperty<RcStr>,
    ) -> ho::AnnotationProperty<ArcStr> {
        ho::AnnotationProperty(self.iri(&p.0))
    }
    fn named_individual(&self, n: &ho::NamedIndividual<RcStr>) -> ho::NamedIndividual<ArcStr> {
        ho::NamedIndividual(self.iri(&n.0))
    }
    fn variable(&self, v: &ho::Variable<RcStr>) -> ho::Variable<ArcStr> {
        ho::Variable(self.iri(&v.0))
    }

    fn anon(&self, a: &ho::AnonymousIndividual<RcStr>) -> ho::AnonymousIndividual<ArcStr> {
        self.build.anon(&**a)
    }

    fn individual(&self, i: &ho::Individual<RcStr>) -> ho::Individual<ArcStr> {
        match i {
            ho::Individual::Anonymous(a) => ho::Individual::Anonymous(self.anon(a)),
            ho::Individual::Named(n) => ho::Individual::Named(self.named_individual(n)),
        }
    }

    /// An individual of an axiom hermit-rs takes named individuals only in. As
    /// jfact reads it, an anonymous one goes by the name of the constant hermit-rs
    /// makes of it everywhere else.
    fn identified(&self, i: &ho::Individual<RcStr>) -> ho::Individual<ArcStr> {
        match i {
            ho::Individual::Anonymous(a) if self.reading == Reading::JFact => {
                ho::Individual::Named(self.build.named_individual(format!("{ANONYMOUS}{}", &**a)))
            }
            _ => self.individual(i),
        }
    }

    /// Keep `message` as what HermiT refuses the ontology with, unless there is one.
    fn refuse(&self, message: impl FnOnce() -> String) {
        self.refusal.borrow_mut().get_or_insert_with(message);
    }

    fn literal(&self, l: &ho::Literal<RcStr>) -> ho::Literal<ArcStr> {
        match l {
            ho::Literal::Simple { literal } => ho::Literal::Simple {
                literal: literal.clone(),
            },
            ho::Literal::Language { literal, lang } => ho::Literal::Language {
                literal: literal.clone(),
                lang: lang.clone(),
            },
            ho::Literal::Datatype {
                literal,
                datatype_iri,
            } => match read_literal(literal, datatype_iri).filter(|_| !self.literals_as_written) {
                Some((literal, datatype)) => {
                    ho::Literal::Datatype { literal, datatype_iri: self.build.iri(datatype) }
                }
                None => ho::Literal::Datatype {
                    literal: literal.clone(),
                    datatype_iri: self.iri(datatype_iri),
                },
            },
        }
    }

    fn annotation_subject(&self, s: &ho::AnnotationSubject<RcStr>) -> ho::AnnotationSubject<ArcStr> {
        match s {
            ho::AnnotationSubject::IRI(i) => ho::AnnotationSubject::IRI(self.iri(i)),
            ho::AnnotationSubject::AnonymousIndividual(a) => {
                ho::AnnotationSubject::AnonymousIndividual(self.anon(a))
            }
        }
    }

    fn annotation_value(&self, v: &ho::AnnotationValue<RcStr>) -> ho::AnnotationValue<ArcStr> {
        match v {
            ho::AnnotationValue::Literal(l) => ho::AnnotationValue::Literal(self.literal(l)),
            ho::AnnotationValue::IRI(i) => ho::AnnotationValue::IRI(self.iri(i)),
            ho::AnnotationValue::AnonymousIndividual(a) => {
                ho::AnnotationValue::AnonymousIndividual(self.anon(a))
            }
        }
    }

    fn annotation(&self, a: &ho::Annotation<RcStr>) -> ho::Annotation<ArcStr> {
        ho::Annotation { ann: Default::default(),
            ap: self.annotation_property(&a.ap),
            av: self.annotation_value(&a.av),
        }
    }

    fn object_property_expression(
        &self,
        e: &ho::ObjectPropertyExpression<RcStr>,
    ) -> ho::ObjectPropertyExpression<ArcStr> {
        match e {
            ho::ObjectPropertyExpression::ObjectProperty(p) => {
                ho::ObjectPropertyExpression::ObjectProperty(self.object_property(p))
            }
            ho::ObjectPropertyExpression::InverseObjectProperty(p) => {
                ho::ObjectPropertyExpression::InverseObjectProperty(self.object_property(p))
            }
        }
    }

    fn sub_object_property_expression(
        &self,
        e: &ho::SubObjectPropertyExpression<RcStr>,
    ) -> ho::SubObjectPropertyExpression<ArcStr> {
        match e {
            ho::SubObjectPropertyExpression::ObjectPropertyChain(v) => {
                ho::SubObjectPropertyExpression::ObjectPropertyChain(
                    v.iter().map(|e| self.object_property_expression(e)).collect(),
                )
            }
            ho::SubObjectPropertyExpression::ObjectPropertyExpression(e) => {
                ho::SubObjectPropertyExpression::ObjectPropertyExpression(
                    self.object_property_expression(e),
                )
            }
        }
    }

    fn property_expression(
        &self,
        e: &ho::PropertyExpression<RcStr>,
    ) -> ho::PropertyExpression<ArcStr> {
        match e {
            ho::PropertyExpression::ObjectPropertyExpression(e) => {
                ho::PropertyExpression::ObjectPropertyExpression(
                    self.object_property_expression(e),
                )
            }
            ho::PropertyExpression::DataProperty(p) => {
                ho::PropertyExpression::DataProperty(self.data_property(p))
            }
            ho::PropertyExpression::AnnotationProperty(p) => {
                ho::PropertyExpression::AnnotationProperty(self.annotation_property(p))
            }
        }
    }

    fn facet_restriction(
        &self,
        f: &ho::FacetRestriction<RcStr>,
    ) -> ho::FacetRestriction<ArcStr> {
        ho::FacetRestriction {
            f: f.f.clone(),
            l: self.literal(&f.l),
        }
    }

    fn data_range(&self, r: &ho::DataRange<RcStr>) -> ho::DataRange<ArcStr> {
        match r {
            ho::DataRange::Datatype(d) => ho::DataRange::Datatype(self.datatype(d)),
            ho::DataRange::DataIntersectionOf(v) => {
                ho::DataRange::DataIntersectionOf(v.iter().map(|r| self.data_range(r)).collect())
            }
            ho::DataRange::DataUnionOf(v) => {
                ho::DataRange::DataUnionOf(v.iter().map(|r| self.data_range(r)).collect())
            }
            ho::DataRange::DataComplementOf(b) => {
                ho::DataRange::DataComplementOf(Box::new(self.data_range(b)))
            }
            ho::DataRange::DataOneOf(v) => {
                ho::DataRange::DataOneOf(v.iter().map(|l| self.literal(l)).collect())
            }
            ho::DataRange::DatatypeRestriction(d, v) => ho::DataRange::DatatypeRestriction(
                self.datatype(d),
                v.iter().map(|f| self.facet_restriction(f)).collect(),
            ),
        }
    }

    fn class_expression(&self, c: &ho::ClassExpression<RcStr>) -> ho::ClassExpression<ArcStr> {
        use ho::ClassExpression as Ce;
        if self.reading == Reading::JFact {
            if let Some(class) = TopData::restriction(c) {
                return Ce::Class(self.build.class(class));
            }
        }
        match c {
            Ce::Class(c) => Ce::Class(self.class(c)),
            Ce::ObjectIntersectionOf(v) => {
                Ce::ObjectIntersectionOf(v.iter().map(|c| self.class_expression(c)).collect())
            }
            Ce::ObjectUnionOf(v) => {
                Ce::ObjectUnionOf(v.iter().map(|c| self.class_expression(c)).collect())
            }
            Ce::ObjectComplementOf(b) => {
                Ce::ObjectComplementOf(Box::new(self.class_expression(b)))
            }
            Ce::ObjectOneOf(v) => {
                if v.iter().any(is_anonymous) {
                    self.refuse(|| {
                        format!(
                            "The class expression {} contains anonymous individuals, which is not allowed in OWL 2 \
                             (erratum in first OWL 2 spec, to be fixed with next publication of minor corrections).",
                            crate::profile::text(c)
                        )
                    });
                }
                Ce::ObjectOneOf(v.iter().map(|i| self.identified(i)).collect())
            }
            Ce::ObjectSomeValuesFrom { ope, bce } => Ce::ObjectSomeValuesFrom {
                ope: self.object_property_expression(ope),
                bce: Box::new(self.class_expression(bce)),
            },
            Ce::ObjectAllValuesFrom { ope, bce } => Ce::ObjectAllValuesFrom {
                ope: self.object_property_expression(ope),
                bce: Box::new(self.class_expression(bce)),
            },
            Ce::ObjectHasValue { ope, i } => Ce::ObjectHasValue {
                ope: self.object_property_expression(ope),
                i: self.individual(i),
            },
            Ce::ObjectHasSelf(e) => Ce::ObjectHasSelf(self.object_property_expression(e)),
            Ce::ObjectMinCardinality { n, ope, bce } => Ce::ObjectMinCardinality {
                n: *n,
                ope: self.object_property_expression(ope),
                bce: Box::new(self.class_expression(bce)),
            },
            Ce::ObjectMaxCardinality { n, ope, bce } => Ce::ObjectMaxCardinality {
                n: *n,
                ope: self.object_property_expression(ope),
                bce: Box::new(self.class_expression(bce)),
            },
            Ce::ObjectExactCardinality { n, ope, bce } => Ce::ObjectExactCardinality {
                n: *n,
                ope: self.object_property_expression(ope),
                bce: Box::new(self.class_expression(bce)),
            },
            Ce::DataSomeValuesFrom { dp, dr } => Ce::DataSomeValuesFrom {
                dp: self.data_property(dp),
                dr: self.data_range(dr),
            },
            Ce::DataAllValuesFrom { dp, dr } => Ce::DataAllValuesFrom {
                dp: self.data_property(dp),
                dr: self.data_range(dr),
            },
            Ce::DataHasValue { dp, l } => Ce::DataHasValue {
                dp: self.data_property(dp),
                l: self.literal(l),
            },
            Ce::DataMinCardinality { n, dp, dr } => Ce::DataMinCardinality {
                n: *n,
                dp: self.data_property(dp),
                dr: self.data_range(dr),
            },
            Ce::DataMaxCardinality { n, dp, dr } => Ce::DataMaxCardinality {
                n: *n,
                dp: self.data_property(dp),
                dr: self.data_range(dr),
            },
            Ce::DataExactCardinality { n, dp, dr } => Ce::DataExactCardinality {
                n: *n,
                dp: self.data_property(dp),
                dr: self.data_range(dr),
            },
        }
    }

    fn iarg(&self, a: &ho::IArgument<RcStr>) -> ho::IArgument<ArcStr> {
        match a {
            ho::IArgument::Individual(i) => ho::IArgument::Individual(self.individual(i)),
            ho::IArgument::Variable(v) => ho::IArgument::Variable(self.variable(v)),
        }
    }

    fn darg(&self, a: &ho::DArgument<RcStr>) -> ho::DArgument<ArcStr> {
        match a {
            ho::DArgument::Literal(l) => ho::DArgument::Literal(self.literal(l)),
            ho::DArgument::Variable(v) => ho::DArgument::Variable(self.variable(v)),
        }
    }

    fn atom(&self, a: &ho::Atom<RcStr>) -> ho::Atom<ArcStr> {
        match a {
            ho::Atom::BuiltInAtom { pred, args } => ho::Atom::BuiltInAtom {
                pred: self.iri(pred),
                args: args.iter().map(|a| self.darg(a)).collect(),
            },
            ho::Atom::ClassAtom { pred, arg } => ho::Atom::ClassAtom {
                pred: self.class_expression(pred),
                arg: self.iarg(arg),
            },
            ho::Atom::DataPropertyAtom { pred, args } => ho::Atom::DataPropertyAtom {
                pred: self.data_property(pred),
                args: (self.iarg(&args.0), self.darg(&args.1)),
            },
            ho::Atom::DataRangeAtom { pred, arg } => ho::Atom::DataRangeAtom {
                pred: self.data_range(pred),
                arg: self.darg(arg),
            },
            ho::Atom::DifferentIndividualsAtom(a, b) => {
                ho::Atom::DifferentIndividualsAtom(self.iarg(a), self.iarg(b))
            }
            ho::Atom::ObjectPropertyAtom { pred, args } => ho::Atom::ObjectPropertyAtom {
                pred: self.object_property_expression(pred),
                args: (self.iarg(&args.0), self.iarg(&args.1)),
            },
            ho::Atom::SameIndividualAtom(a, b) => {
                ho::Atom::SameIndividualAtom(self.iarg(a), self.iarg(b))
            }
        }
    }

    fn component(&self, c: &ho::Component<RcStr>) -> ho::Component<ArcStr> {
        use ho::Component as C;
        match c {
            C::OntologyID(x) => C::OntologyID(ho::OntologyID {
                iri: x.iri.as_ref().map(|i| self.iri(i)),
                viri: x.viri.as_ref().map(|i| self.iri(i)),
            }),
            C::DocIRI(x) => C::DocIRI(ho::DocIRI(self.iri(&x.0))),
            C::OntologyAnnotation(x) => C::OntologyAnnotation(ho::OntologyAnnotation(
                self.annotation(&x.0),
            )),
            C::Import(x) => C::Import(ho::Import(self.iri(&x.0))),
            C::DeclareClass(x) => C::DeclareClass(ho::DeclareClass(self.class(&x.0))),
            C::DeclareObjectProperty(x) => {
                C::DeclareObjectProperty(ho::DeclareObjectProperty(self.object_property(&x.0)))
            }
            C::DeclareAnnotationProperty(x) => C::DeclareAnnotationProperty(
                ho::DeclareAnnotationProperty(self.annotation_property(&x.0)),
            ),
            C::DeclareDataProperty(x) => {
                C::DeclareDataProperty(ho::DeclareDataProperty(self.data_property(&x.0)))
            }
            C::DeclareNamedIndividual(x) => C::DeclareNamedIndividual(
                ho::DeclareNamedIndividual(self.named_individual(&x.0)),
            ),
            C::DeclareDatatype(x) => {
                C::DeclareDatatype(ho::DeclareDatatype(self.datatype(&x.0)))
            }
            C::SubClassOf(x) => C::SubClassOf(ho::SubClassOf {
                sup: self.class_expression(&x.sup),
                sub: self.class_expression(&x.sub),
            }),
            C::EquivalentClasses(x) => C::EquivalentClasses(ho::EquivalentClasses(
                x.0.iter().map(|c| self.class_expression(c)).collect(),
            )),
            C::DisjointClasses(x) => C::DisjointClasses(ho::DisjointClasses(
                x.0.iter().map(|c| self.class_expression(c)).collect(),
            )),
            C::DisjointUnion(x) => C::DisjointUnion(ho::DisjointUnion(
                self.class(&x.0),
                x.1.iter().map(|c| self.class_expression(c)).collect(),
            )),
            C::SubObjectPropertyOf(x) => C::SubObjectPropertyOf(ho::SubObjectPropertyOf {
                sup: self.object_property_expression(&x.sup),
                sub: self.sub_object_property_expression(&x.sub),
            }),
            C::EquivalentObjectProperties(x) => {
                C::EquivalentObjectProperties(ho::EquivalentObjectProperties(
                    x.0.iter().map(|e| self.object_property_expression(e)).collect(),
                ))
            }
            C::DisjointObjectProperties(x) => {
                C::DisjointObjectProperties(ho::DisjointObjectProperties(
                    x.0.iter().map(|e| self.object_property_expression(e)).collect(),
                ))
            }
            C::InverseObjectProperties(x) => C::InverseObjectProperties(
                ho::InverseObjectProperties(
                    self.object_property_expression(&x.0),
                    self.object_property_expression(&x.1),
                ),
            ),
            C::ObjectPropertyDomain(x) => C::ObjectPropertyDomain(ho::ObjectPropertyDomain {
                ope: self.object_property_expression(&x.ope),
                ce: self.class_expression(&x.ce),
            }),
            C::ObjectPropertyRange(x) => C::ObjectPropertyRange(ho::ObjectPropertyRange {
                ope: self.object_property_expression(&x.ope),
                ce: self.class_expression(&x.ce),
            }),
            C::FunctionalObjectProperty(x) => C::FunctionalObjectProperty(
                ho::FunctionalObjectProperty(self.object_property_expression(&x.0)),
            ),
            C::InverseFunctionalObjectProperty(x) => C::InverseFunctionalObjectProperty(
                ho::InverseFunctionalObjectProperty(self.object_property_expression(&x.0)),
            ),
            C::ReflexiveObjectProperty(x) => C::ReflexiveObjectProperty(
                ho::ReflexiveObjectProperty(self.object_property_expression(&x.0)),
            ),
            C::IrreflexiveObjectProperty(x) => C::IrreflexiveObjectProperty(
                ho::IrreflexiveObjectProperty(self.object_property_expression(&x.0)),
            ),
            C::SymmetricObjectProperty(x) => C::SymmetricObjectProperty(
                ho::SymmetricObjectProperty(self.object_property_expression(&x.0)),
            ),
            C::AsymmetricObjectProperty(x) => C::AsymmetricObjectProperty(
                ho::AsymmetricObjectProperty(self.object_property_expression(&x.0)),
            ),
            C::TransitiveObjectProperty(x) => C::TransitiveObjectProperty(
                ho::TransitiveObjectProperty(self.object_property_expression(&x.0)),
            ),
            C::SubDataPropertyOf(x) => C::SubDataPropertyOf(ho::SubDataPropertyOf {
                sup: self.data_property(&x.sup),
                sub: self.data_property(&x.sub),
            }),
            C::EquivalentDataProperties(x) => {
                C::EquivalentDataProperties(ho::EquivalentDataProperties(
                    x.0.iter().map(|p| self.data_property(p)).collect(),
                ))
            }
            C::DisjointDataProperties(x) => {
                C::DisjointDataProperties(ho::DisjointDataProperties(
                    x.0.iter().map(|p| self.data_property(p)).collect(),
                ))
            }
            C::DataPropertyDomain(x) => C::DataPropertyDomain(ho::DataPropertyDomain {
                dp: self.data_property(&x.dp),
                ce: self.class_expression(&x.ce),
            }),
            C::DataPropertyRange(x) => C::DataPropertyRange(ho::DataPropertyRange {
                dp: self.data_property(&x.dp),
                dr: self.data_range(&x.dr),
            }),
            C::FunctionalDataProperty(x) => C::FunctionalDataProperty(
                ho::FunctionalDataProperty(self.data_property(&x.0)),
            ),
            C::DatatypeDefinition(x) => C::DatatypeDefinition(ho::DatatypeDefinition {
                kind: self.datatype(&x.kind),
                range: self.data_range(&x.range),
            }),
            C::HasKey(x) => C::HasKey(ho::HasKey {
                ce: self.class_expression(&x.ce),
                vpe: x.vpe.iter().map(|p| self.property_expression(p)).collect(),
            }),
            C::SameIndividual(x) => C::SameIndividual(ho::SameIndividual(
                x.0.iter().map(|i| self.identified(i)).collect(),
            )),
            C::DifferentIndividuals(x) => C::DifferentIndividuals(ho::DifferentIndividuals(
                x.0.iter().map(|i| self.identified(i)).collect(),
            )),
            C::ClassAssertion(x) => C::ClassAssertion(ho::ClassAssertion {
                ce: self.class_expression(&x.ce),
                i: self.individual(&x.i),
            }),
            C::ObjectPropertyAssertion(x) => {
                C::ObjectPropertyAssertion(ho::ObjectPropertyAssertion {
                    ope: self.object_property_expression(&x.ope),
                    from: self.individual(&x.from),
                    to: self.individual(&x.to),
                })
            }
            C::NegativeObjectPropertyAssertion(x) => {
                C::NegativeObjectPropertyAssertion(ho::NegativeObjectPropertyAssertion {
                    ope: self.object_property_expression(&x.ope),
                    from: self.identified(&x.from),
                    to: self.identified(&x.to),
                })
            }
            C::DataPropertyAssertion(x) => {
                C::DataPropertyAssertion(ho::DataPropertyAssertion {
                    dp: self.data_property(&x.dp),
                    from: self.individual(&x.from),
                    to: self.literal(&x.to),
                })
            }
            C::NegativeDataPropertyAssertion(x) => {
                C::NegativeDataPropertyAssertion(ho::NegativeDataPropertyAssertion {
                    dp: self.data_property(&x.dp),
                    from: self.identified(&x.from),
                    to: self.literal(&x.to),
                })
            }
            C::AnnotationAssertion(x) => C::AnnotationAssertion(ho::AnnotationAssertion {
                subject: self.annotation_subject(&x.subject),
                ann: self.annotation(&x.ann),
            }),
            C::SubAnnotationPropertyOf(x) => {
                C::SubAnnotationPropertyOf(ho::SubAnnotationPropertyOf {
                    sup: self.annotation_property(&x.sup),
                    sub: self.annotation_property(&x.sub),
                })
            }
            C::AnnotationPropertyDomain(x) => {
                C::AnnotationPropertyDomain(ho::AnnotationPropertyDomain {
                    ap: self.annotation_property(&x.ap),
                    iri: self.iri(&x.iri),
                })
            }
            C::AnnotationPropertyRange(x) => {
                C::AnnotationPropertyRange(ho::AnnotationPropertyRange {
                    ap: self.annotation_property(&x.ap),
                    iri: self.iri(&x.iri),
                })
            }
            C::Rule(x) => C::Rule(ho::Rule {
                head: x.head.iter().map(|a| self.atom(a)).collect(),
                body: x.body.iter().map(|a| self.atom(a)).collect(),
            }),
        }
    }

    fn annotated_component(
        &self,
        ac: &ho::AnnotatedComponent<RcStr>,
    ) -> ho::AnnotatedComponent<ArcStr> {
        use ho::Component as C;
        let not_allowed = |profile: &str| {
            self.refuse(|| {
                format!(
                    "The axiom {} contains anonymous individuals, which is not allowed in {profile}.",
                    crate::diff::describe(ac)
                )
            })
        };
        match &ac.component {
            C::SameIndividual(ho::SameIndividual(v)) | C::DifferentIndividuals(ho::DifferentIndividuals(v))
                if v.iter().any(is_anonymous) =>
            {
                not_allowed("OWL 2")
            }
            C::NegativeObjectPropertyAssertion(x) if is_anonymous(&x.from) || is_anonymous(&x.to) => {
                not_allowed("OWL 2 DL")
            }
            C::NegativeDataPropertyAssertion(x) if is_anonymous(&x.from) => not_allowed("OWL 2 DL"),
            C::Rule(x) if !x.body.is_empty() && x.body.iter().chain(&x.head).any(names_no_individual) => {
                self.refuse(|| "Internal error: Rules with anonymous individuals are not supported.".to_string())
            }
            _ => {}
        }
        ho::AnnotatedComponent {
            component: self.component(&ac.component),
            ann: ac.ann.iter().map(|a| self.annotation(a)).collect(),
        }
    }
}

/// Whether an argument of `atom` is an anonymous individual.
fn names_no_individual(atom: &ho::Atom<RcStr>) -> bool {
    let anonymous = |arg: &ho::IArgument<RcStr>| matches!(arg, ho::IArgument::Individual(i) if is_anonymous(i));
    match atom {
        ho::Atom::ClassAtom { arg, .. } => anonymous(arg),
        ho::Atom::ObjectPropertyAtom { args: (a, b), .. }
        | ho::Atom::SameIndividualAtom(a, b)
        | ho::Atom::DifferentIndividualsAtom(a, b) => anonymous(a) || anonymous(b),
        ho::Atom::DataPropertyAtom { args: (a, _), .. } => anonymous(a),
        ho::Atom::BuiltInAtom { .. } | ho::Atom::DataRangeAtom { .. } => false,
    }
}

/// A queryable IRI: a real named class, not ⊤/⊥ or a clausification helper.
fn is_named(iri: &str) -> bool {
    iri != OWL_THING && iri != OWL_NOTHING && !iri.starts_with("internal:")
}

impl DlReasoner {
    /// Snapshot `model` for DL reasoning, reading past a datatype outside the
    /// OWL 2 datatype map and taking each SWRL rule as DL-safe
    /// ([`Reading::HermitOfOwltools`]). Cheap: the classification itself runs lazily
    /// on the first query that needs it.
    pub fn classify(model: &Model) -> DlReasoner {
        DlReasoner::classify_with(model, Datatypes::Lenient, Reading::HermitOfOwltools)
    }

    /// [`DlReasoner::classify`], treating a datatype outside the OWL 2 datatype
    /// map as `datatypes` says, and rules and anonymous individuals as `reading`
    /// says.
    pub fn classify_with(model: &Model, datatypes: Datatypes, reading: Reading) -> DlReasoner {
        // The RcStr→ArcStr conversion rebuilds every component of the whole
        // ontology, which on a large input takes seconds before any reasoning
        // even starts; tick a heartbeat so it isn't a silent gap.
        let (ont, refusal) = {
            let _hb = crate::progress::Heartbeat::start("reason: hermit-rs converting model");
            to_arc(model, reading)
        };
        let (ont, chains) = match ont {
            Ok(ont) if reading == Reading::Hermit && Behaviour::HermitLosesChains.is_reproduced() => {
                let (ont, chains) = super::chains::reproduce(ont);
                (Ok(ont), chains)
            }
            ont => (ont, None),
        };
        let mut object_properties: Vec<String> = model
            .ont
            .iter()
            .flat_map(|ac| crate::sig::typed_signature(&ac.component))
            .filter(|(k, _)| *k == crate::sig::kind::OBJECT_PROPERTY)
            .map(|(_, iri)| iri)
            .filter(|iri| {
                iri != "http://www.w3.org/2002/07/owl#topObjectProperty"
                    && iri != "http://www.w3.org/2002/07/owl#bottomObjectProperty"
            })
            .collect();
        object_properties.sort();
        object_properties.dedup();
        DlReasoner {
            ont,
            chains,
            object_properties,
            datatypes,
            refusal,
            consistent: OnceLock::new(),
            hierarchy: OnceLock::new(),
        }
    }

    /// The ontology hermit-rs reasons over, where the reasoner does not refuse it itself.
    fn axioms(&self) -> &SetOntology<ArcStr> {
        self.ont.as_ref().unwrap_or_else(|e| die(e.clone()))
    }

    /// hermit-rs's refusal `e` of the ontology, in HermiT's words when it is for an
    /// anonymous individual.
    fn worded(&self, e: String) -> String {
        match &self.refusal {
            Some(refusal) if e.contains("anonymous individual") => refusal.clone(),
            _ => e,
        }
    }

    /// Classify now, unless that is done: hermit-rs's refusal of the ontology,
    /// such as the datatype a [`Datatypes::Strict`] reasoner refuses, is returned
    /// rather than raised. Every later query reads the hierarchy it computed.
    pub fn try_classify(&self) -> Result<(), String> {
        if self.hierarchy.get().is_none() {
            let h = classify_with_progress(self.ont.as_ref()?, &answering_configuration(self.datatypes))
                .map_err(|e| self.worded(e))?;
            let _ = self.hierarchy.set(h);
        }
        Ok(())
    }

    /// The direct types of every named individual, as `(individual, class)`
    /// pairs: the most specific named classes it is entailed to be an instance
    /// of. The ontology must be consistent.
    pub fn class_assertions(&self) -> Vec<(String, String)> {
        let _hb = crate::progress::Heartbeat::start("reason: hermit-rs realising individuals");
        let types = hermit::realize_with_configuration(self.axioms(), &configuration(self.datatypes))
            .unwrap_or_else(|e| die(e));
        let mut out: Vec<(String, String)> = types
            .iter()
            .filter(|(ind, _)| !ind.0.starts_with(ANONYMOUS))
            .flat_map(|(ind, classes)| {
                classes
                    .iter()
                    .map(|c| c.0.to_string())
                    .filter(|iri| is_named(iri))
                    .map(move |c| (ind.0.to_string(), c))
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Every entailed object property assertion between named individuals, as
    /// `(subject, property, object)` triples, over `properties`, or over every
    /// named object property in the signature when that is empty. One
    /// saturated model is read off for every property at once; each property's
    /// query then only confirms the pairs that model left undecided. The
    /// ontology must be consistent.
    pub fn object_property_assertions(
        &self,
        properties: &std::collections::HashSet<String>,
    ) -> Vec<(String, String, String)> {
        let _hb = crate::progress::Heartbeat::start(
            "reason: hermit-rs retrieving object property instances",
        );
        let mut asked: Vec<String> = properties.iter().cloned().collect();
        asked.sort();
        let queried = if asked.is_empty() { &self.object_properties } else { &asked };
        let with_stand_ins = self.chains.as_ref().map(|chains| chains.of_individuals(self.axioms(), queried));
        let (axioms, stand_ins) = match &with_stand_ins {
            Some((axioms, stand_ins)) => (axioms, Some(stand_ins)),
            None => (self.axioms(), None),
        };
        let mut index = hermit::ObjectPropertyInstanceIndex::with_configuration(
            axioms,
            &answering_configuration(self.datatypes),
        )
        .unwrap_or_else(|e| die(e));
        let build = Build::new_arc();
        let mut out = Vec::new();
        for p in queried {
            let stand_in = stand_ins.and_then(|stand_ins| stand_ins.get(p)).unwrap_or(p);
            let ope = ho::ObjectPropertyExpression::ObjectProperty(build.object_property(stand_in.as_str()));
            let pairs = index.object_property_instances(ope).unwrap_or_else(|e| die(e));
            for (from, to) in pairs {
                if from.0.starts_with(ANONYMOUS) || to.0.starts_with(ANONYMOUS) {
                    continue;
                }
                out.push((from.0.to_string(), p.clone(), to.0.to_string()));
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// The values HermiT gives the named individuals of data properties, as
    /// `(individual, property, value)` triples, over `properties`, or over every data
    /// property when that is empty. `model` is the ontology this reasoner was made of,
    /// which must be consistent.
    ///
    /// An individual has of a property the values that it, or an individual entailed to
    /// be the same, is stated to have ([`told_values`]) of that property or of one
    /// strictly below it. A property equivalent to it is not below it, and lends it
    /// nothing.
    pub fn data_property_assertions(
        &self,
        model: &Model,
        properties: &HashSet<String>,
    ) -> Vec<(String, String, ho::Literal<RcStr>)> {
        const BOTTOM: &str = "http://www.w3.org/2002/07/owl#bottomDataProperty";
        let told = told_values(model).unwrap_or_else(|e| die(e));
        if told.is_empty() {
            return Vec::new();
        }
        let _hb = crate::progress::Heartbeat::start("reason: hermit-rs retrieving data property values");
        let hierarchy =
            hermit::classify_data_properties_with_configuration(self.axioms(), &answering_configuration(self.datatypes))
                .unwrap_or_else(|e| die(e));
        let same = self.same_individuals(&told.values().flatten().map(|(i, _)| i.as_str()).collect());
        let asked: BTreeSet<String> = match properties.is_empty() {
            true => hierarchy.all_elements().into_iter().map(|p| p.0.to_string()).collect(),
            false => properties.iter().cloned().collect(),
        };
        let build = Build::new_arc();
        let mut out = BTreeSet::new();
        for property in asked {
            let mut lending: HashSet<String> = hierarchy
                .sub_elements(&build.data_property(property.as_str()), false)
                .into_iter()
                .map(|p| p.0.to_string())
                .collect();
            lending.insert(property.clone());
            for (individual, value) in lending.iter().filter(|p| *p != BOTTOM).filter_map(|p| told.get(p)).flatten() {
                for i in same[individual.as_str()].iter().filter(|i| !i.starts_with(ANONYMOUS)) {
                    out.insert((i.clone(), property.clone(), value.clone()));
                }
            }
        }
        out.into_iter().collect()
    }

    /// The individuals entailed to be the same as each of `individuals`, which is among
    /// them, an anonymous one by the name of its constant ([`ANONYMOUS`]). The ontology
    /// must be consistent.
    fn same_individuals<'a>(&self, individuals: &BTreeSet<&'a str>) -> HashMap<&'a str, Vec<String>> {
        use hermit_rs::model::{Atom, DLPredicate, Individual, Term};
        use hermit_rs::tableau::dependency_set::DependencySetOps;
        let dl = clausified(self.axioms(), self.datatypes).unwrap_or_else(|e| die(e));
        let reasoner = hermit::Reasoner::with_configuration(&dl, answering_configuration(self.datatypes));
        // Two that one model of the ontology keeps apart are not the same in all of them,
        // and two it takes for one without having had a choice are.
        let mut together: HashMap<_, Vec<(String, bool)>> = HashMap::new();
        if let Some((tableau, nodes)) = reasoner.saturate_for_instances() {
            for (individual, node) in nodes {
                let iri = individual.iri();
                if iri.starts_with("internal:") && !iri.starts_with(ANONYMOUS) {
                    continue;
                }
                let (mut at, mut certain) = (node, true);
                while let Some(into) = tableau.node(at).get_merged_into() {
                    certain &= tableau.node(at).get_merged_into_dependency_set().is_none_or(|d| d.is_empty());
                    at = into;
                }
                together.entry(at).or_default().push((iri.to_string(), certain));
            }
        }
        let mut manager = reasoner.new_manager();
        let mut entailed = |a: &str, b: &str| {
            let apart = [a, b].map(|i| Term::Individual(Individual::create(i)));
            !reasoner.is_consistent_with_test_atoms(&mut manager, &[Atom::create(DLPredicate::Inequality, apart.into())])
        };
        let mut same: HashMap<&str, Vec<String>> = HashMap::new();
        for mut group in together.into_values() {
            group.sort();
            // The first class is of those that are certainly one.
            let (certain, others): (Vec<_>, Vec<_>) = group.into_iter().partition(|(_, certain)| *certain);
            let mut classes: Vec<Vec<String>> = vec![certain.into_iter().map(|(i, _)| i).collect()];
            classes.retain(|class| !class.is_empty());
            for (i, _) in others {
                match classes.iter().position(|class| entailed(&class[0], &i)) {
                    Some(n) => classes[n].push(i),
                    None => classes.push(vec![i]),
                }
            }
            for class in classes {
                for i in class.iter().filter_map(|i| individuals.get(i.as_str())) {
                    same.insert(i, class.clone());
                }
            }
        }
        for i in individuals {
            same.entry(i).or_insert_with(|| vec![i.to_string()]);
        }
        same
    }

    /// The classified taxonomy (computed once). hermit-rs returns its
    /// single-node "empty" hierarchy for an inconsistent ontology, where every
    /// class sits in the collapsed ⊤/⊥ node.
    fn hierarchy(&self) -> &Hierarchy<Class<ArcStr>> {
        self.hierarchy.get_or_init(|| {
            classify_with_progress(self.axioms(), &answering_configuration(self.datatypes))
                .unwrap_or_else(|e| die(e))
        })
    }

    /// Whether `sub ⊑ sup` is entailed, for two named-class IRIs — a single
    /// tableau test (`sub ⊓ ¬sup` unsatisfiable), no classification.
    pub fn is_subsumed(&self, sub: &str, sup: &str) -> bool {
        let build = Build::new_arc();
        hermit::is_subsumed_by_with_configuration(
            self.axioms(),
            ClassExpression::Class(build.class(sub)),
            ClassExpression::Class(build.class(sup)),
            &configuration(self.datatypes),
        )
        .unwrap_or_else(|e| die(e))
    }

    /// Whether the ontology is consistent, or hermit-rs's refusal of the ontology.
    pub fn try_consistent(&self) -> Result<bool, String> {
        if let Some(consistent) = self.consistent.get() {
            return Ok(*consistent);
        }
        // If the class hierarchy has already been computed, consistency is a
        // free read-off rather than a second consistency tableau: hermit
        // collapses ⊤ and ⊥ into one node (`empty_hierarchy`) exactly when the
        // ontology is inconsistent, so `top != bottom` iff consistent. The
        // dedicated `is_ontology_consistent` check is kept for callers that
        // want consistency *without* paying for a full classification (e.g.
        // `release`, `ubergraph`, `entail`), where the hierarchy isn't cached.
        let consistent = match self.hierarchy.get() {
            Some(h) => h.top_node() != h.bottom_node(),
            None => {
                let _hb = crate::progress::Heartbeat::start("reason: hermit-rs consistency check");
                hermit::is_ontology_consistent_with_configuration(self.ont.as_ref()?, &configuration(self.datatypes))
                    .map_err(|e| self.worded(e))?
            }
        };
        Ok(*self.consistent.get_or_init(|| consistent))
    }

    /// [`DlReasoner::try_consistent`], of an ontology hermit-rs does not refuse.
    pub fn is_consistent(&self) -> bool {
        self.try_consistent().unwrap_or_else(|e| die(e))
    }

    /// IRIs of the named classes that are unsatisfiable (≡ `owl:Nothing`),
    /// sorted. Read straight off the classified taxonomy: the unsatisfiable
    /// named classes are exactly the members of the hierarchy's ⊥-node, the
    /// classes the reasoner found equivalent to `owl:Nothing` — one
    /// classification, not a per-class satisfiability test. (Asking per class
    /// instead means a full tableau consistency check each time — O(n) model
    /// builds, catastrophic on ontologies the size of EFO; the single
    /// classification already computes this set.) In an inconsistent ontology
    /// hermit-rs collapses every class into the ⊥-node, so every named class is
    /// reported — which is right, since nothing is satisfiable there.
    pub fn unsatisfiable(&self) -> Vec<String> {
        let h = self.hierarchy();
        let bottom = h.bottom_node();
        let mut out: Vec<String> = h
            .node(bottom)
            .equivalent_elements()
            .iter()
            .map(|c| c.0.to_string())
            .filter(|iri| is_named(iri))
            .collect();
        out.sort();
        out
    }

    /// The named classes equivalent to `owl:Thing`, sorted: the members of the
    /// taxonomy's top node.
    pub fn top_equivalents(&self) -> Vec<String> {
        let h = self.hierarchy();
        let mut out: Vec<String> = h
            .node(h.top_node())
            .equivalent_elements()
            .iter()
            .map(|c| c.0.to_string())
            .filter(|iri| is_named(iri))
            .collect();
        out.sort();
        out
    }

    /// The named object properties that are unsatisfiable, sorted: the members
    /// of the bottom object-property node other than `owl:bottomObjectProperty`
    /// itself, after the object properties are classified. The ontology must be
    /// consistent.
    pub fn unsatisfiable_object_properties(&self) -> Vec<String> {
        let _hb = crate::progress::Heartbeat::start("reason: hermit-rs classifying object properties");
        let hierarchy = hermit::classify_object_property_expressions_with_configuration(
            self.axioms(),
            &configuration(self.datatypes),
        )
        .unwrap_or_else(|e| die(e));
        let bottom = ho::ObjectPropertyExpression::ObjectProperty(
            Build::new_arc().object_property("http://www.w3.org/2002/07/owl#bottomObjectProperty"),
        );
        let mut out: Vec<String> = hierarchy
            .equivalent_elements_of(&bottom)
            .into_iter()
            .filter_map(|ope| match ope {
                ho::ObjectPropertyExpression::ObjectProperty(p) => Some(p.0.to_string()),
                ho::ObjectPropertyExpression::InverseObjectProperty(_) => None,
            })
            .filter(|iri| iri != "http://www.w3.org/2002/07/owl#bottomObjectProperty")
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Direct (transitively-reduced) subsumptions between satisfiable named
    /// classes, read off the classified taxonomy: for each class, the other
    /// members of its equivalence node (mutual subsumers) plus every member of
    /// its node's direct parent nodes. Edges to ⊤ and the ⊥-node (the
    /// unsatisfiable classes) are not reported.
    pub fn direct_subsumptions(&self) -> Vec<(String, String)> {
        let h = self.hierarchy();
        let bottom = h.bottom_node();
        let mut out: Vec<(String, String)> = Vec::new();
        for node_ref in h.all_nodes() {
            if node_ref == bottom {
                continue;
            }
            let node = h.node(node_ref);
            let members: Vec<String> = node
                .equivalent_elements()
                .iter()
                .map(|c| c.0.to_string())
                .filter(|iri| is_named(iri))
                .collect();
            let parent_members: Vec<String> = node
                .parent_nodes()
                .iter()
                .flat_map(|&p| h.node(p).equivalent_elements().iter())
                .map(|c| c.0.to_string())
                .filter(|iri| is_named(iri))
                .collect();
            for a in &members {
                for m in &members {
                    if m != a {
                        out.push((a.clone(), m.clone()));
                    }
                }
                for p in &parent_members {
                    out.push((a.clone(), p.clone()));
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// The inferred equivalent-class pairs (`a ≡ b`, `a < b` by IRI): the pairs
    /// drawn from each taxonomy node's equivalence set. Mirrors
    /// [`super::el::Reasoner::equivalent_class_pairs`] so `reason`'s
    /// `--equivalent-classes-allowed` policy reads the same shape from every
    /// backend, without materialising the O(n·ancestors) full closure. The
    /// ⊥-node is skipped: those classes are unsatisfiable, which `reason`
    /// reports as incoherence rather than as an equivalence.
    pub fn equivalent_class_pairs(&self) -> Vec<(String, String)> {
        let h = self.hierarchy();
        let bottom = h.bottom_node();
        let mut out: Vec<(String, String)> = Vec::new();
        for node_ref in h.all_nodes() {
            if node_ref == bottom {
                continue;
            }
            let members: Vec<String> = h
                .node(node_ref)
                .equivalent_elements()
                .iter()
                .map(|c| c.0.to_string())
                .filter(|iri| is_named(iri))
                .collect();
            for a in &members {
                for b in &members {
                    if a < b {
                        out.push((a.clone(), b.clone()));
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// The full subsumption closure over named classes (every entailed
    /// `a ⊑ b`, `a ≠ b`, excluding ⊤/⊥ themselves): equivalence-node members
    /// plus all ancestor-node members for each satisfiable class, and — since
    /// an unsatisfiable class is ≡ ⊥ — every other named class for each
    /// unsatisfiable one.
    pub fn all_subsumptions(&self) -> Vec<(String, String)> {
        let h = self.hierarchy();
        let bottom = h.bottom_node();
        let all_named: Vec<String> = h
            .all_elements()
            .map(|c| c.0.to_string())
            .filter(|iri| is_named(iri))
            .collect();
        let mut out: Vec<(String, String)> = Vec::new();
        for node_ref in h.all_nodes() {
            let node = h.node(node_ref);
            let members: Vec<String> = node
                .equivalent_elements()
                .iter()
                .map(|c| c.0.to_string())
                .filter(|iri| is_named(iri))
                .collect();
            if node_ref == bottom {
                // ⊥-node classes are subsumed by every named class.
                for a in &members {
                    for b in &all_named {
                        if b != a {
                            out.push((a.clone(), b.clone()));
                        }
                    }
                }
                continue;
            }
            let mut ancestors = h.ancestor_nodes(node_ref);
            ancestors.remove(&node_ref);
            let ancestor_members: Vec<String> = ancestors
                .iter()
                .flat_map(|&n| h.node(n).equivalent_elements().iter())
                .map(|c| c.0.to_string())
                .filter(|iri| is_named(iri))
                .collect();
            for a in &members {
                for m in &members {
                    if m != a {
                        out.push((a.clone(), m.clone()));
                    }
                }
                for s in &ancestor_members {
                    out.push((a.clone(), s.clone()));
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }
}
