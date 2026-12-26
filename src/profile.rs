//! OWL 2 profile validation (EL / QL / RL / DL / Full).
//!
//! An ontology is in a profile when it and every ontology it imports keep to the
//! profile's restrictions. The EL, QL and RL profiles are parts of DL, so each of
//! them is checked with DL's restrictions as well as its own; Full has only those
//! that no OWL 2 ontology may break.
//!
//! A check walks the ontologies in the order of their IDs. In each it walks the
//! annotations of the ontology, then its axioms, and in an axiom the axiom itself
//! and then each part of it, and reports a violation where it meets one: so a
//! class that is not declared is reported each time it is used.
//!
//! DL's restrictions are:
//!
//! 1. **Typing** — every class, object property, data property, annotation
//!    property and datatype that is used is *declared*, in the ontology or in one
//!    it imports. This is why a release has to merge its imports before it is
//!    validated: an unmerged import leaves the terms it contributes undeclared,
//!    and the ontology drops out of OWL 2 DL.
//! 2. **Punning** — no IRI is both a class and a datatype, or two of object, data
//!    and annotation property.
//! 3. **Simple roles** — a non-simple object property is not used in a number
//!    restriction or an `ObjectHasSelf`, nor is it functional, inverse-functional,
//!    irreflexive, asymmetric or disjoint with another.
//! 4. **Regularity** — the property-chain axioms admit a strict partial order on
//!    the properties they mention.
//! 5. **Vocabulary** — the `owl:`, `rdf:`, `rdfs:` and `xsd:` namespaces name no
//!    entity of the ontology's own.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use horned_owl::io::ofn::writer::{AsFunctional, Style};
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationProperty, AnnotationSubject, AnnotationValue, Atom, Class,
    ClassExpression as CE, Component, DArgument, DataProperty, DataRange as DR, Datatype, IArgument, Individual,
    Literal, NamedIndividual, ObjectProperty, ObjectPropertyExpression as OPE, PropertyExpression, RcStr,
    SubObjectPropertyExpression as SOPE, IRI,
};
use horned_owl::vocab::Facet;

use crate::io::entities::{declared, is_builtin, signature, Kind};
use crate::model::{ImportSource, Model};
use crate::owlapi_hash;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

type Ax = AnnotatedComponent<RcStr>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Profile {
    El,
    Ql,
    Rl,
    Dl,
    Full,
}

impl Profile {
    pub fn parse(s: &str) -> Option<Profile> {
        match s.to_ascii_uppercase().as_str() {
            "EL" => Some(Profile::El),
            "QL" => Some(Profile::Ql),
            "RL" => Some(Profile::Rl),
            "DL" => Some(Profile::Dl),
            "FULL" => Some(Profile::Full),
            _ => None,
        }
    }

    /// The profile's display name, used verbatim as the heading of the report
    /// `om validate-profile` writes (`"OWL 2 DL Profile Report: …"`). That report
    /// is what a curator reads when the build fails, so the name is the spelling
    /// the OWL 2 spec gives the profile.
    pub fn name(self) -> &'static str {
        match self {
            Profile::El => "OWL 2 EL",
            Profile::Ql => "OWL 2 QL",
            Profile::Rl => "OWL 2 RL",
            Profile::Dl => "OWL 2 DL",
            Profile::Full => "OWL 2 Full",
        }
    }
}

/// The report of a check: the profile's name, and either that the ontology is in
/// it or one line for each of the `violations`.
pub fn report(profile: Profile, violations: &[String]) -> String {
    let mut out = format!("{} Profile Report: ", profile.name());
    if violations.is_empty() {
        out.push_str("[Ontology and imports closure in profile]\n");
        return out;
    }
    out.push_str("Ontology and imports closure NOT in profile. The following violations are present:\n");
    for violation in violations {
        out.push_str(violation);
        out.push('\n');
    }
    out
}

/// Check `root` and the ontologies of its imports closure, `imports`, against
/// `profile`. Returns the violations, each as the report states it: none means the
/// ontology is in the profile. An ontology with no IRI is named `unnamed`.
pub fn violations(root: &Model, imports: &[(ImportSource, Model)], unnamed: &str, profile: Profile) -> Vec<String> {
    let docs: Vec<Doc> =
        std::iter::once(root).chain(imports.iter().map(|(_, m)| m)).map(|m| Doc::of(m, unnamed)).collect();
    // The documents each one reaches through its import declarations, itself
    // among them.
    let place: HashMap<&str, usize> =
        imports.iter().enumerate().map(|(i, (source, _))| (source.iri.as_str(), i + 1)).collect();
    let closure = |start: usize| -> Vec<usize> {
        if start == 0 {
            return (0..docs.len()).collect();
        }
        let mut found = vec![start];
        let mut next = 0;
        while let Some(&at) = found.get(next) {
            next += 1;
            for ac in docs[at].model.ont.iter() {
                if let Component::Import(i) = &ac.component {
                    if let Some(&import) = place.get(i.0.as_ref()) {
                        if !found.contains(&import) {
                            found.push(import);
                        }
                    }
                }
            }
        }
        found
    };
    let mut order: Vec<usize> = (0..docs.len()).collect();
    order.sort_by(|&a, &b| docs[a].id.encode_utf16().cmp(docs[b].id.encode_utf16()));
    let mut out = Vec::new();
    let mut annotation = None;
    for at in order {
        let mut walk = Walk {
            profile,
            doc: &docs[at],
            closure: closure(at).into_iter().map(|i| &docs[i]).collect(),
            roles: None,
            axiom: None,
            axiom_text: OnceCell::new(),
            annotation,
            out: &mut out,
        };
        walk.ontology();
        annotation = walk.annotation;
    }
    out
}

/// What a violation is of, from the line [`violations`] states it with.
pub fn violation_kind(line: &str) -> &'static str {
    // Two pairs begin alike, and what follows tells them apart: a literal is
    // quoted, and the axiom a violation is in is named after it.
    const DEFINED: &str = "Use of defined datatype in datatype restriction ";
    if line.strip_prefix(DEFINED).is_some_and(|what| what.starts_with('"')) {
        return "UseOfDefinedDatatypeInLiteral";
    }
    const FUNCTIONAL: &str = "Use of non-simple property in functional axiom ";
    if line.starts_with(FUNCTIONAL) && line.contains(" [InverseFunctionalObjectProperty(") {
        return "UseOfNonSimplePropertyInInverseFunctionalObjectPropertyAxiom";
    }
    const KINDS: [(&str, &str); 48] = [
        (DEFINED, "UseOfDefinedDatatypeInDatatypeRestriction"),
        (FUNCTIONAL, "UseOfNonSimplePropertyInFunctionalPropertyAxiom"),
        ("Axiom type not allowed", "UseOfIllegalAxiom"),
        ("Cannot pun between", "IllegalPunning"),
        ("Class expressions not allowed", "UseOfIllegalClassExpression"),
        ("Cycle in datatype definition", "CycleInDatatypeDefinition"),
        ("Datatype IRI also used", "DatatypeIRIAlsoUsedAsClassIRI"),
        ("Empty OneOf", "EmptyOneOfAxiom"),
        ("Facet in datatype restriction", "UseOfIllegalFacetRestriction"),
        ("IRI is relative", "UseOfNonAbsoluteIRI"),
        ("Last property in chain", "LastPropertyInChainNotInImposedRange"),
        ("Literal lexical value not", "LexicalNotInLexicalSpace"),
        ("Not enough individuals", "InsufficientIndividuals"),
        ("Not enough operands", "InsufficientOperands"),
        ("Not enough property expressions", "InsufficientPropertyExpressions"),
        ("Ontology IRI not absolute", "OntologyIRINotAbsolute"),
        ("Ontology version IRI not absolute", "OntologyVersionIRINotAbsolute"),
        ("Use of DataOneOf with multiple", "UseOfDataOneOfWithMultipleLiterals"),
        ("Use of OWL 2 builtin datatype", "UseOfBuiltInDatatypeInDatatypeDefinition"),
        ("Use of ObjectOneOf with multiple", "UseOfObjectOneOfWithMultipleIndividuals"),
        ("Use of anonymous individual", "UseOfAnonymousIndividual"),
        ("Use of data range not in profile", "UseOfIllegalDataRange"),
        ("Use of inverse property", "UseOfObjectPropertyInverse"),
        ("Use of non-atomic class", "UseOfNonAtomicClassExpression"),
        ("Use of non-equivalent class", "UseOfNonEquivalentClassExpression"),
        ("Use of non-simple property in a restriction", "UseOfNonSimplePropertyInCardinalityRestriction"),
        ("Use of non-simple property in an axiom", "UseOfNonSimplePropertyInDisjointPropertiesAxiom"),
        ("Use of non-simple property in asymmetric", "UseOfNonSimplePropertyInAsymmetricObjectPropertyAxiom"),
        ("Use of non-simple property in irreflexive", "UseOfNonSimplePropertyInIrreflexivePropertyAxiom"),
        ("Use of non-simple property in", "UseOfNonSimplePropertyInObjectHasSelf"),
        ("Use of non-subclass", "UseOfNonSubClassExpression"),
        ("Use of non-superclass", "UseOfNonSuperClassExpression"),
        ("Use of owl:topDataProperty", "UseOfTopDataPropertyAsSubPropertyInSubPropertyAxiom"),
        ("Use of property in chain", "UseOfPropertyInChainCausesCycle"),
        ("Use of reserved vocabulary for annotation property", "UseOfReservedVocabularyForAnnotationPropertyIRI"),
        ("Use of reserved vocabulary for class", "UseOfReservedVocabularyForClassIRI"),
        ("Use of reserved vocabulary for data property", "UseOfReservedVocabularyForDataPropertyIRI"),
        ("Use of reserved vocabulary for individual", "UseOfReservedVocabularyForIndividualIRI"),
        ("Use of reserved vocabulary for object property", "UseOfReservedVocabularyForObjectPropertyIRI"),
        ("Use of reserved vocabulary for ontology IRI", "UseOfReservedVocabularyForOntologyIRI"),
        ("Use of reserved vocabulary for ontology version", "UseOfReservedVocabularyForVersionIRI"),
        ("Use of undeclared annotation property", "UseOfUndeclaredAnnotationProperty"),
        ("Use of undeclared class", "UseOfUndeclaredClass"),
        ("Use of undeclared data property", "UseOfUndeclaredDataProperty"),
        ("Use of undeclared datatype", "UseOfUndeclaredDatatype"),
        ("Use of undeclared object property", "UseOfUndeclaredObjectProperty"),
        ("Use of unknown datatype", "UseOfUnknownDatatype"),
        ("", "OWLProfileViolation"),
    ];
    KINDS.iter().find(|(start, _)| line.starts_with(start)).map_or("", |(_, kind)| kind)
}

/// An IRI as an axiom names it: a CURIE in the built-in namespaces, in full in
/// any other.
pub(crate) fn iri_text(iri: &str) -> String {
    for (prefix, namespace) in [("owl", OWL), ("rdf", RDF), ("rdfs", RDFS), ("xsd", XSD)] {
        if let Some(local) = iri.strip_prefix(namespace) {
            return format!("{prefix}:{local}");
        }
    }
    format!("<{iri}>")
}

/// One ontology of the closure that is checked.
struct Doc<'m> {
    model: &'m Model,
    iri: Option<String>,
    version: Option<String>,
    /// The ontology's ID as a violation names it.
    id: String,
    signature: BTreeSet<(Kind, String)>,
    declared: HashSet<(Kind, String)>,
}

/// An ontology's ID as a report names it; one with no IRI is `unnamed`.
pub(crate) fn ontology_id_text(iri: Option<&str>, version: Option<&str>, unnamed: &str) -> String {
    match iri {
        Some(iri) => format!("OntologyID(OntologyIRI(<{iri}>) VersionIRI(<{}>))", version.unwrap_or("null")),
        None => format!("OntologyID({unnamed})"),
    }
}

impl<'m> Doc<'m> {
    fn of(model: &'m Model, unnamed: &str) -> Doc<'m> {
        let (iri, version) = crate::build::model_ontology_id(model);
        let id = ontology_id_text(iri.as_deref(), version.as_deref(), unnamed);
        Doc { model, iri, version, id, signature: signature(model), declared: declared(model) }
    }
}

/// The axioms of `model`, each once and with its set-valued operands in
/// canonical order, in the order the ontology lists them: by the buckets of a
/// hash set of them.
pub(crate) fn listed_axioms(model: &Model) -> Vec<Ax> {
    let mut seen = HashSet::new();
    let axioms: Vec<Ax> = model
        .ont
        .iter()
        .filter(|ac| {
            !matches!(
                ac.component,
                Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) | Component::OntologyAnnotation(_)
            )
        })
        .map(|ac| {
            let component = crate::io::canonical_component(&ac.component).unwrap_or_else(|| ac.component.clone());
            AnnotatedComponent { component, ann: ac.ann.clone() }
        })
        .filter(|ax| seen.insert(ax.clone()))
        .collect();
    let natural = model.natural_order();
    let hashes: Vec<i32> = axioms.iter().map(|ac| owlapi_hash::any_axiom_hash(ac, natural)).collect();
    owlapi_hash::hashset_order(&hashes).into_iter().map(|i| axioms[i].clone()).collect()
}

/// What a violation can name.
pub(crate) trait Text {
    fn text(&self) -> String;
}

macro_rules! text {
    ($($kind:ty),+) => {$(
        impl Text for $kind {
            fn text(&self) -> String {
                let prefixes = crate::io::ofn_prefix_block(&Default::default(), None);
                AsFunctional::<RcStr>::as_functional_styled(self, &prefixes, Style::Simple).to_string()
            }
        }
    )+};
}
text!(
    Class<RcStr>, ObjectProperty<RcStr>, DataProperty<RcStr>, AnnotationProperty<RcStr>, NamedIndividual<RcStr>,
    Individual<RcStr>, OPE<RcStr>, CE<RcStr>, DR<RcStr>, Literal<RcStr>, Annotation<RcStr>
);

/// `x` as a violation names it.
pub(crate) fn text(x: &impl Text) -> String {
    x.text()
}

/// Whether `iri` has a scheme: letters, digits, `.`, `+` and `-` up to a colon in
/// its namespace.
fn is_absolute(iri: &str) -> bool {
    let (namespace, _) = owlapi_hash::iri_split(iri);
    namespace
        .split_once(':')
        .is_some_and(|(scheme, _)| scheme.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '+' | '-')))
}

/// Whether `iri` is in the vocabulary OWL reserves.
pub(crate) fn is_reserved(iri: &str) -> bool {
    [OWL, RDF, RDFS, XSD].contains(&owlapi_hash::iri_split(iri).0)
}

/// What a class expression is called.
pub(crate) fn kind_of(ce: &CE<RcStr>) -> &'static str {
    match ce {
        CE::Class(_) => "Class",
        CE::ObjectIntersectionOf(_) => "ObjectIntersectionOf",
        CE::ObjectUnionOf(_) => "ObjectUnionOf",
        CE::ObjectComplementOf(_) => "ObjectComplementOf",
        CE::ObjectOneOf(_) => "ObjectOneOf",
        CE::ObjectSomeValuesFrom { .. } => "ObjectSomeValuesFrom",
        CE::ObjectAllValuesFrom { .. } => "ObjectAllValuesFrom",
        CE::ObjectHasValue { .. } => "ObjectHasValue",
        CE::ObjectHasSelf(_) => "ObjectHasSelf",
        CE::ObjectMinCardinality { .. } => "ObjectMinCardinality",
        CE::ObjectMaxCardinality { .. } => "ObjectMaxCardinality",
        CE::ObjectExactCardinality { .. } => "ObjectExactCardinality",
        CE::DataSomeValuesFrom { .. } => "DataSomeValuesFrom",
        CE::DataAllValuesFrom { .. } => "DataAllValuesFrom",
        CE::DataHasValue { .. } => "DataHasValue",
        CE::DataMinCardinality { .. } => "DataMinCardinality",
        CE::DataMaxCardinality { .. } => "DataMaxCardinality",
        CE::DataExactCardinality { .. } => "DataExactCardinality",
    }
}

fn is_thing(ce: &CE<RcStr>) -> bool {
    matches!(ce, CE::Class(c) if c.0.as_ref().strip_prefix(OWL) == Some("Thing"))
}

// --- The class expressions each profile takes in each place ---------------------

fn ql_sub(ce: &CE<RcStr>) -> bool {
    match ce {
        CE::Class(_) | CE::DataSomeValuesFrom { .. } => true,
        CE::ObjectSomeValuesFrom { bce, .. } => is_thing(bce),
        _ => false,
    }
}

fn ql_super(ce: &CE<RcStr>) -> bool {
    match ce {
        CE::Class(_) | CE::DataSomeValuesFrom { .. } => true,
        CE::ObjectComplementOf(operand) => ql_sub(operand),
        CE::ObjectIntersectionOf(operands) => operands.iter().all(ql_super),
        CE::ObjectSomeValuesFrom { bce, .. } => matches!(**bce, CE::Class(_)),
        _ => false,
    }
}

fn rl_sub(ce: &CE<RcStr>) -> bool {
    match ce {
        CE::Class(_) => !is_thing(ce),
        CE::DataHasValue { .. }
        | CE::DataSomeValuesFrom { .. }
        | CE::ObjectHasValue { .. }
        | CE::ObjectOneOf(_) => true,
        CE::ObjectIntersectionOf(operands) | CE::ObjectUnionOf(operands) => operands.iter().all(rl_sub),
        CE::ObjectSomeValuesFrom { bce, .. } => is_thing(bce) || rl_sub(bce),
        _ => false,
    }
}

fn rl_super(ce: &CE<RcStr>) -> bool {
    match ce {
        CE::Class(_) => !is_thing(ce),
        CE::DataAllValuesFrom { .. } | CE::DataHasValue { .. } | CE::ObjectHasValue { .. } => true,
        CE::DataMaxCardinality { n, .. } => *n <= 1,
        CE::ObjectAllValuesFrom { bce, .. } => rl_super(bce),
        CE::ObjectComplementOf(operand) => rl_sub(operand),
        CE::ObjectIntersectionOf(operands) => operands.iter().all(rl_super),
        CE::ObjectMaxCardinality { n, bce, .. } => *n <= 1 && (is_thing(bce) || rl_sub(bce)),
        _ => false,
    }
}

fn rl_equivalent(ce: &CE<RcStr>) -> bool {
    match ce {
        CE::Class(_) => !is_thing(ce),
        CE::DataHasValue { .. } | CE::ObjectHasValue { .. } => true,
        CE::ObjectIntersectionOf(operands) => operands.iter().all(rl_equivalent),
        _ => false,
    }
}

// --- Datatypes ------------------------------------------------------------------

/// The datatypes of EL and QL.
fn el_datatype(iri: &str) -> bool {
    match_local(iri, RDF, &["PlainLiteral", "XMLLiteral"])
        || match_local(iri, RDFS, &["Literal"])
        || match_local(iri, OWL, &["rational", "real"])
        || match_local(
            iri,
            XSD,
            &[
                "decimal", "integer", "nonNegativeInteger", "string", "normalizedString", "token", "Name", "NCName",
                "NMTOKEN", "hexBinary", "base64Binary", "anyURI", "dateTime", "dateTimeStamp",
            ],
        )
}

/// The datatypes of RL.
fn rl_datatype(iri: &str) -> bool {
    match_local(iri, RDF, &["PlainLiteral", "XMLLiteral"])
        || match_local(iri, RDFS, &["Literal"])
        || match_local(
            iri,
            XSD,
            &[
                "decimal", "integer", "nonNegativeInteger", "nonPositiveInteger", "positiveInteger",
                "negativeInteger", "long", "int", "short", "byte", "unsignedLong", "unsignedInt", "unsignedShort",
                "unsignedByte", "float", "double", "string", "normalizedString", "token", "language", "Name", "NCName", "NMTOKEN", "boolean",
                "hexBinary", "base64Binary", "anyURI", "dateTime", "dateTimeStamp",
            ],
        )
}

fn match_local(iri: &str, namespace: &str, locals: &[&str]) -> bool {
    iri.strip_prefix(namespace).is_some_and(|local| locals.contains(&local))
}

/// The facets that restrict a built-in datatype.
fn facets(datatype: &str) -> &'static [Facet] {
    use Facet as F;
    const RANGE: &[Facet] = &[F::MinInclusive, F::MaxInclusive, F::MinExclusive, F::MaxExclusive];
    match datatype.strip_prefix(XSD) {
        Some("dateTime" | "dateTimeStamp") => RANGE,
        Some("hexBinary" | "base64Binary") => &[F::MinLength, F::MaxLength, F::Length],
        Some("anyURI") => &[F::MinLength, F::MaxLength, F::Pattern],
        Some("boolean") => &[],
        Some("string" | "normalizedString" | "token" | "language" | "Name" | "NCName" | "NMTOKEN") => {
            &[F::MinLength, F::MaxLength, F::Length, F::Pattern]
        }
        Some(_) => RANGE,
        None if match_local(datatype, OWL, &["real", "rational"]) => RANGE,
        None if match_local(datatype, RDF, &["PlainLiteral"]) => {
            &[F::MinLength, F::MaxLength, F::Length, F::Pattern, F::LangRange]
        }
        None if datatype.starts_with(RDF) => &[F::MinLength, F::MaxLength, F::Length, F::Pattern],
        None => &[],
    }
}

/// Whether `value` is a lexical form of the built-in `datatype`. A datatype whose
/// forms are not checked takes any.
fn in_lexical_space(datatype: &str, value: &str) -> bool {
    use std::sync::OnceLock;
    static FORMS: OnceLock<HashMap<String, regex::Regex>> = OnceLock::new();
    let forms = FORMS.get_or_init(|| {
        const SPACE: &str = r"[ \t\n\x0B\f\r]";
        const WORD: &str = r"[^ \t\n\x0B\f\r]";
        const NAME: &str = "A-Z_a-z\u{C0}-\u{D6}\u{D8}-\u{F6}\u{F8}-\u{2FF}\u{370}-\u{37D}\u{37F}-\u{1FFF}\
            \u{200C}-\u{200D}\u{2070}-\u{218F}\u{2C00}-\u{2FEF}\u{3001}-\u{D7FF}\u{F900}-\u{FDCF}\u{FDF0}-\u{FFFD}\
            \u{10000}-\u{EFFFF}";
        let more = format!("{NAME}0-9.\\-\u{B7}\u{300}-\u{36F}\u{203F}-\u{2040}");
        let instant = r"-?([1-9][0-9]{3,}|0[0-9]{3})-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T(([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]+)?|(24:00:00(\.0+)?))";
        let zone = r"(Z|(\+|-)((0[0-9]|1[0-3]):[0-5][0-9]|14:00))";
        let signed = r"(\+|-)?([0-9]+)";
        let unsigned = r"(\+)?([0-9]+)";
        let real = r"(\+|-)?([0-9]+(\.[0-9]*)?|\.[0-9]+)([Ee](\+|-)?[0-9]+)?|(\+|-)?INF|NaN";
        [
            (OWL, "rational", format!(r"(\+|-)?([0-9]+){SPACE}*(/){SPACE}*([0-9]+)")),
            (XSD, "normalizedString", r"([^\r\n\t])*".to_string()),
            (
                XSD,
                "token",
                format!("({WORD}({SPACE}{WORD}|{WORD})*)?"),
            ),
            (XSD, "language", "[a-zA-Z]{1,8}(-[a-zA-Z0-9]{1,8})*".to_string()),
            (XSD, "Name", format!("[:{NAME}][:{more}]*")),
            (XSD, "NCName", format!("[{NAME}][{more}]*")),
            (XSD, "decimal", r"(\+|-)?([0-9]+(\.[0-9]*)?|\.[0-9]+)".to_string()),
            (XSD, "integer", signed.to_string()),
            (XSD, "nonNegativeInteger", r"((\+)?([0-9]+))|-(0+)".to_string()),
            (XSD, "nonPositiveInteger", r"-([0-9]+)|(\+?(0+))".to_string()),
            (XSD, "positiveInteger", r"(\+)?(0*[1-9][0-9]*)".to_string()),
            (XSD, "negativeInteger", r"-(0*[1-9][0-9]*)".to_string()),
            (XSD, "long", signed.to_string()),
            (XSD, "int", signed.to_string()),
            (XSD, "short", signed.to_string()),
            (XSD, "byte", signed.to_string()),
            (XSD, "unsignedLong", unsigned.to_string()),
            (XSD, "unsignedInt", unsigned.to_string()),
            (XSD, "unsignedShort", unsigned.to_string()),
            (XSD, "unsignedByte", unsigned.to_string()),
            (XSD, "double", real.to_string()),
            (XSD, "float", real.to_string()),
            (XSD, "boolean", "true|false|1|0".to_string()),
            (XSD, "hexBinary", "([0-9a-fA-F]{2})*".to_string()),
            (
                XSD,
                "base64Binary",
                "((([A-Za-z0-9+/] ?){4})*(([A-Za-z0-9+/] ?){3}[A-Za-z0-9+/]|([A-Za-z0-9+/] ?){2}[AEIMQUYcgkosw048] ?=|[A-Za-z0-9+/] ?[AQgw] ?= ?=))?"
                    .to_string(),
            ),
            (XSD, "dateTime", format!("{instant}{zone}?")),
            (XSD, "dateTimeStamp", format!("{instant}{zone}")),
        ]
        .into_iter()
        .map(|(namespace, local, form)| {
            let form = regex::Regex::new(&format!("(?s)^(?:{form})$")).expect("a datatype's lexical form");
            (format!("{namespace}{local}"), form)
        })
        .collect()
    });
    forms.get(datatype).is_none_or(|form| form.is_match(value))
}

// --- Object properties ------------------------------------------------------------

/// The other direction of a property.
fn inverse(p: &OPE<RcStr>) -> OPE<RcStr> {
    match p {
        OPE::ObjectProperty(p) => OPE::InverseObjectProperty(p.clone()),
        OPE::InverseObjectProperty(p) => OPE::ObjectProperty(p.clone()),
    }
}

type Above = HashMap<OPE<RcStr>, BTreeSet<OPE<RcStr>>>;

/// What the axioms of an ontology and those it imports say of its object
/// properties: which are above which, and which are not simple.
struct Roles {
    /// The properties the ontologies name.
    named: Vec<OPE<RcStr>>,
    /// The properties directly above each in the property hierarchy.
    direct: Above,
    /// The composite properties: transitive ones, those above a chain, and the
    /// top and bottom ones, with the inverses of each.
    composite: HashSet<OPE<RcStr>>,
    /// The members of each chain with the property above it.
    chains: Vec<(OPE<RcStr>, OPE<RcStr>)>,
    /// Every property above each named one, itself among them.
    above: OnceCell<HashMap<OPE<RcStr>, HashSet<OPE<RcStr>>>>,
    /// The same with a chain's property above each of its members.
    ordered: OnceCell<HashMap<OPE<RcStr>, HashSet<OPE<RcStr>>>>,
    non_simple: OnceCell<HashSet<OPE<RcStr>>>,
}

impl Roles {
    fn of(doc: &Doc, closure: &[&Doc]) -> Roles {
        let build = horned_owl::model::Build::new_rc();
        let mut named: BTreeSet<OPE<RcStr>> = BTreeSet::new();
        let mut direct: Above = HashMap::new();
        let mut composite: HashSet<OPE<RcStr>> = HashSet::new();
        let mut chains = Vec::new();
        for local in ["topObjectProperty", "bottomObjectProperty"] {
            composite.insert(OPE::ObjectProperty(build.object_property(format!("{OWL}{local}"))));
        }
        // The inverses the ontology itself, and not one it imports, states.
        let mut stated: HashMap<&OPE<RcStr>, Vec<&OPE<RcStr>>> = HashMap::new();
        for ac in doc.model.ont.iter() {
            if let Component::InverseObjectProperties(ax) = &ac.component {
                stated.entry(&ax.0).or_default().push(&ax.1);
                stated.entry(&ax.1).or_default().push(&ax.0);
            }
        }
        let mut mark = |p: &OPE<RcStr>| {
            for p in std::iter::once(p).chain(stated.get(p).into_iter().flatten().copied()) {
                composite.insert(p.clone());
                composite.insert(inverse(p));
            }
        };
        let mut put = |below: OPE<RcStr>, above: OPE<RcStr>| {
            direct.entry(inverse(&below)).or_default().insert(inverse(&above));
            direct.entry(below).or_default().insert(above);
        };
        for doc in closure {
            for (kind, iri) in &doc.signature {
                if *kind == Kind::ObjectProperty {
                    named.insert(OPE::ObjectProperty(build.object_property(iri.as_str())));
                }
            }
            for ac in doc.model.ont.iter() {
                match &ac.component {
                    Component::TransitiveObjectProperty(ax) => mark(&ax.0),
                    Component::SubObjectPropertyOf(ax) => match &ax.sub {
                        SOPE::ObjectPropertyChain(chain) => {
                            mark(&ax.sup);
                            chains.extend(chain.iter().map(|p| (p.clone(), ax.sup.clone())));
                        }
                        SOPE::ObjectPropertyExpression(sub) => put(sub.clone(), ax.sup.clone()),
                    },
                    Component::EquivalentObjectProperties(ax) => {
                        for a in &ax.0 {
                            for b in ax.0.iter().filter(|b| *b != a) {
                                put(a.clone(), b.clone());
                            }
                        }
                    }
                    Component::InverseObjectProperties(ax) => {
                        put(ax.0.clone(), inverse(&ax.1));
                        put(inverse(&ax.1), ax.0.clone());
                    }
                    Component::SymmetricObjectProperty(ax) => put(ax.0.clone(), inverse(&ax.0)),
                    _ => {}
                }
            }
        }
        Roles {
            named: named.into_iter().collect(),
            direct,
            composite,
            chains,
            above: OnceCell::new(),
            ordered: OnceCell::new(),
            non_simple: OnceCell::new(),
        }
    }

    /// What each named property reaches in `direct`, itself among them.
    fn reached(&self, direct: &Above) -> HashMap<OPE<RcStr>, HashSet<OPE<RcStr>>> {
        self.named
            .iter()
            .map(|p| {
                let mut found: HashSet<OPE<RcStr>> = HashSet::from([p.clone()]);
                let mut next = vec![p];
                while let Some(p) = next.pop() {
                    for above in direct.get(p).into_iter().flatten() {
                        if found.insert(above.clone()) {
                            next.push(above);
                        }
                    }
                }
                (p.clone(), found)
            })
            .collect()
    }

    fn above(&self) -> &HashMap<OPE<RcStr>, HashSet<OPE<RcStr>>> {
        self.above.get_or_init(|| self.reached(&self.direct))
    }

    /// Whether `sub` is `sup`, or below it in the property hierarchy.
    fn is_below(&self, sub: &OPE<RcStr>, sup: &OPE<RcStr>) -> bool {
        self.above().get(sub).is_some_and(|above| above.contains(sup))
    }

    /// Whether `a` comes before `b` in the order the property hierarchy and the
    /// chains put on the properties.
    fn is_less(&self, a: &OPE<RcStr>, b: &OPE<RcStr>) -> bool {
        let ordered = self.ordered.get_or_init(|| {
            let mut direct = self.direct.clone();
            for (member, above) in &self.chains {
                direct.entry(inverse(member)).or_default().insert(inverse(above));
                direct.entry(member.clone()).or_default().insert(above.clone());
            }
            self.reached(&direct)
        });
        ordered.get(a).is_some_and(|above| above.contains(b))
    }

    /// Whether `p` is composite or above a composite property, or is the inverse
    /// of one that is.
    fn is_non_simple(&self, p: &OPE<RcStr>) -> bool {
        let non_simple = self.non_simple.get_or_init(|| {
            let found: HashSet<OPE<RcStr>> = self
                .named
                .iter()
                .filter(|p| self.composite.contains(*p))
                .flat_map(|p| self.above()[p].iter().cloned())
                .collect();
            found.iter().map(inverse).chain(found.iter().cloned()).collect()
        });
        non_simple.contains(p)
    }
}

// --- The walk -----------------------------------------------------------------------

/// The walk over one ontology.
struct Walk<'d, 'm, 'o> {
    profile: Profile,
    doc: &'d Doc<'m>,
    /// The ontology and those it imports, directly or not.
    closure: Vec<&'d Doc<'m>>,
    roles: Option<Roles>,
    axiom: Option<Ax>,
    /// The axiom as a violation names it.
    axiom_text: OnceCell<String>,
    /// The last annotation walked, in any ontology.
    annotation: Option<Annotation<RcStr>>,
    out: &'o mut Vec<String>,
}

impl Walk<'_, '_, '_> {
    fn is(&self, profile: Profile) -> bool {
        self.profile == profile
    }

    /// Whether DL's restrictions are checked: they are part of every profile but
    /// Full.
    fn dl(&self) -> bool {
        self.profile != Profile::Full
    }

    fn axiom_text(&self) -> &str {
        self.axiom_text.get_or_init(|| match &self.axiom {
            Some(ac) => crate::io::owlfunc::render_component_simple(ac),
            None => "null".to_string(),
        })
    }

    fn report(&mut self, what: impl std::fmt::Display) {
        let line = format!("{what} [{} in {}]", self.axiom_text(), self.doc.id);
        self.out.push(line);
    }

    fn roles(&mut self) -> &Roles {
        let (doc, closure) = (self.doc, &self.closure);
        self.roles.get_or_insert_with(|| Roles::of(doc, closure))
    }

    fn is_declared(&self, kind: Kind, iri: &str) -> bool {
        let entity = (kind, iri.to_string());
        self.closure.iter().any(|d| d.declared.contains(&entity))
    }

    fn is_named(&self, kind: Kind, iri: &str) -> bool {
        let entity = (kind, iri.to_string());
        self.closure.iter().any(|d| d.signature.contains(&entity))
    }

    fn ontology(&mut self) {
        let doc = self.doc;
        if let Some(iri) = &doc.iri {
            if !is_absolute(iri) {
                self.report(format!("Ontology IRI not absolute: {}", doc.id));
            }
            if doc.version.as_deref().is_some_and(|version| !is_absolute(version)) {
                self.report(format!("Ontology version IRI not absolute: {}", doc.id));
            }
            if self.dl() {
                if is_reserved(iri) {
                    self.report(format!("Use of reserved vocabulary for ontology IRI: {iri}"));
                }
                if let Some(version) = doc.version.as_deref().filter(|version| is_reserved(version)) {
                    self.report(format!("Use of reserved vocabulary for ontology version IRI: {version}"));
                }
            }
        }
        let annotations: BTreeSet<Annotation<RcStr>> = doc
            .model
            .ont
            .iter()
            .filter_map(|ac| match &ac.component {
                Component::OntologyAnnotation(a) => Some(a.0.clone()),
                _ => None,
            })
            .collect();
        for annotation in &annotations {
            self.annotation(annotation);
        }
        for axiom in listed_axioms(doc.model) {
            self.axiom_text = OnceCell::new();
            self.axiom = Some(axiom.clone());
            self.axiom(&axiom.component);
        }
    }

    fn axiom(&mut self, axiom: &Component<RcStr>) {
        use Component as C;
        const NOT_ALLOWED: &str = "Axiom type not allowed in profile";
        const PROPERTIES: &str = "Not enough property expressions; at least two needed";
        const INDIVIDUALS: &str = "Not enough individuals; at least two needed";
        let (dl, el, ql, rl) = (self.dl(), self.is(Profile::El), self.is(Profile::Ql), self.is(Profile::Rl));
        // An axiom some of the profiles leave out.
        let mut not_in = |leaves_out: bool| {
            if leaves_out {
                self.report(NOT_ALLOWED);
            }
        };
        match axiom {
            C::DeclareClass(e) => {
                self.check_class(&e.0);
                self.iri(&e.0 .0);
            }
            C::DeclareObjectProperty(e) => {
                self.check_object_property(&e.0);
                self.iri(&e.0 .0);
            }
            C::DeclareDataProperty(e) => {
                self.check_data_property(&e.0);
                self.iri(&e.0 .0);
            }
            C::DeclareAnnotationProperty(e) => {
                self.check_annotation_property(&e.0);
                self.iri(&e.0 .0);
            }
            C::DeclareNamedIndividual(e) => {
                self.check_named_individual(&e.0);
                self.iri(&e.0 .0);
            }
            C::DeclareDatatype(e) => {
                self.check_datatype(e.0 .0.as_ref());
                self.iri(&e.0 .0);
            }
            C::SubClassOf(ax) => {
                if ql && !ql_sub(&ax.sub) || rl && !rl_sub(&ax.sub) {
                    self.not_subclass(&ax.sub);
                }
                if ql && !ql_super(&ax.sup) || rl && !rl_super(&ax.sup) {
                    self.not_superclass(&ax.sup);
                }
                self.class(&ax.sub);
                self.class(&ax.sup);
            }
            C::EquivalentClasses(ax) => {
                self.enough_operands(ax.0.len());
                for ce in ax.0.iter().filter(|ce| ql && !ql_sub(ce)) {
                    self.not_subclass(ce);
                }
                for ce in ax.0.iter().filter(|ce| rl && !rl_equivalent(ce)) {
                    self.report(format!(
                        "Use of non-equivalent class expression in position that requires an equivalent class expression: {}",
                        text(ce)
                    ));
                }
                ax.0.iter().for_each(|ce| self.class(ce));
            }
            C::DisjointClasses(ax) => {
                self.enough_operands(ax.0.len());
                for ce in ax.0.iter().filter(|ce| ql && !ql_sub(ce) || rl && !rl_equivalent(ce)) {
                    self.not_subclass(ce);
                }
                ax.0.iter().for_each(|ce| self.class(ce));
            }
            C::DisjointUnion(ax) => {
                self.enough_operands(ax.1.len());
                if el || ql || rl {
                    self.report(NOT_ALLOWED);
                }
                self.named_class(&ax.0);
                ax.1.iter().for_each(|ce| self.class(ce));
            }
            C::SubObjectPropertyOf(ax) => match &ax.sub {
                SOPE::ObjectPropertyExpression(sub) => {
                    self.object_property_expression(sub);
                    self.object_property_expression(&ax.sup);
                }
                SOPE::ObjectPropertyChain(chain) => {
                    if dl {
                        if chain.len() < 2 {
                            self.report(PROPERTIES);
                        }
                        self.check_chain(chain, &ax.sup);
                    }
                    if el {
                        self.check_chain_ranges(chain, &ax.sup);
                    }
                    if ql {
                        self.report(NOT_ALLOWED);
                    }
                    chain.iter().for_each(|p| self.object_property_expression(p));
                    self.object_property_expression(&ax.sup);
                }
            },
            C::EquivalentObjectProperties(ax) => {
                if dl && ax.0.len() < 2 {
                    self.report(PROPERTIES);
                }
                ax.0.iter().for_each(|p| self.object_property_expression(p));
            }
            C::DisjointObjectProperties(ax) => {
                if dl && ax.0.len() < 2 {
                    self.report(PROPERTIES);
                }
                for p in &ax.0 {
                    self.simple(p, || format!("Use of non-simple property in an axiom {}", text(p)));
                }
                if el {
                    self.report(NOT_ALLOWED);
                }
                ax.0.iter().for_each(|p| self.object_property_expression(p));
            }
            C::InverseObjectProperties(ax) => {
                not_in(el);
                self.object_property_expression(&ax.0);
                self.object_property_expression(&ax.1);
            }
            C::ObjectPropertyDomain(ax) => {
                if ql && !ql_super(&ax.ce) || rl && !rl_super(&ax.ce) {
                    self.not_superclass(&ax.ce);
                }
                self.class(&ax.ce);
                self.object_property_expression(&ax.ope);
            }
            C::ObjectPropertyRange(ax) => {
                if ql && !ql_super(&ax.ce) || rl && !rl_super(&ax.ce) {
                    self.not_superclass(&ax.ce);
                }
                self.object_property_expression(&ax.ope);
                self.class(&ax.ce);
            }
            C::FunctionalObjectProperty(ax) => {
                self.simple(&ax.0, || format!("Use of non-simple property in functional axiom {}", text(&ax.0)));
                if el || ql {
                    self.report(NOT_ALLOWED);
                }
                self.object_property_expression(&ax.0);
            }
            C::InverseFunctionalObjectProperty(ax) => {
                self.simple(&ax.0, || format!("Use of non-simple property in functional axiom {}", text(&ax.0)));
                if el || ql {
                    self.report(NOT_ALLOWED);
                }
                self.object_property_expression(&ax.0);
            }
            C::ReflexiveObjectProperty(ax) => {
                not_in(rl);
                self.object_property_expression(&ax.0);
            }
            C::IrreflexiveObjectProperty(ax) => {
                self.simple(&ax.0, || {
                    format!("Use of non-simple property in irreflexive property axiom {}", text(&ax.0))
                });
                if el {
                    self.report(NOT_ALLOWED);
                }
                self.object_property_expression(&ax.0);
            }
            C::SymmetricObjectProperty(ax) => {
                not_in(el);
                self.object_property_expression(&ax.0);
            }
            C::AsymmetricObjectProperty(ax) => {
                self.simple(&ax.0, || "Use of non-simple property in asymmetric object property axiom".to_string());
                if el {
                    self.report(NOT_ALLOWED);
                }
                self.object_property_expression(&ax.0);
            }
            C::TransitiveObjectProperty(ax) => {
                not_in(ql);
                self.object_property_expression(&ax.0);
            }
            C::SubDataPropertyOf(ax) => {
                if dl && match_local(ax.sub.0.as_ref(), OWL, &["topDataProperty"]) {
                    self.report("Use of owl:topDataProperty as sub-property in SubDataPropertyOf axiom");
                }
                self.data_property(&ax.sub);
                self.data_property(&ax.sup);
            }
            C::EquivalentDataProperties(ax) => {
                if dl && ax.0.len() < 2 {
                    self.report(PROPERTIES);
                }
                ax.0.iter().for_each(|p| self.data_property(p));
            }
            C::DisjointDataProperties(ax) => {
                if dl && ax.0.len() < 2 {
                    self.report(PROPERTIES);
                }
                if el {
                    self.report(NOT_ALLOWED);
                }
                ax.0.iter().for_each(|p| self.data_property(p));
            }
            C::DataPropertyDomain(ax) => {
                if ql && !ql_super(&ax.ce) || rl && !rl_super(&ax.ce) {
                    self.not_superclass(&ax.ce);
                }
                self.class(&ax.ce);
                self.data_property(&ax.dp);
            }
            C::DataPropertyRange(ax) => {
                self.data_range(&ax.dr);
                self.data_property(&ax.dp);
            }
            C::FunctionalDataProperty(ax) => {
                not_in(ql);
                self.data_property(&ax.0);
            }
            C::DatatypeDefinition(ax) => {
                self.check_datatype_definition(&ax.kind, &ax.range);
                if rl {
                    self.report(NOT_ALLOWED);
                }
                self.check_datatype(ax.kind.0.as_ref());
                self.data_range(&ax.range);
            }
            C::HasKey(ax) => {
                if dl && ax.vpe.is_empty() {
                    self.report(PROPERTIES);
                }
                if ql {
                    self.report(NOT_ALLOWED);
                }
                if rl && !rl_sub(&ax.ce) {
                    self.not_subclass(&ax.ce);
                }
                self.class(&ax.ce);
                for p in &ax.vpe {
                    if let PropertyExpression::ObjectPropertyExpression(p) = p {
                        self.object_property_expression(p);
                    }
                }
                for p in &ax.vpe {
                    if let PropertyExpression::DataProperty(p) = p {
                        self.data_property(p);
                    }
                }
            }
            C::SameIndividual(ax) => {
                if dl && ax.0.len() < 2 {
                    self.report(INDIVIDUALS);
                }
                if ql {
                    self.report(NOT_ALLOWED);
                }
                ax.0.iter().for_each(|i| self.individual(i));
            }
            C::DifferentIndividuals(ax) => {
                if dl && ax.0.len() < 2 {
                    self.report(INDIVIDUALS);
                }
                ax.0.iter().for_each(|i| self.individual(i));
            }
            C::ClassAssertion(ax) => {
                // The class expression is checked for EL here, and again where it
                // is walked.
                if el {
                    self.check_class_expression(&ax.ce);
                }
                if ql && !matches!(ax.ce, CE::Class(_)) {
                    self.report(format!("Use of non-atomic class expression: {}", text(&ax.ce)));
                }
                if rl && !rl_super(&ax.ce) {
                    self.not_superclass(&ax.ce);
                }
                self.individual(&ax.i);
                self.class(&ax.ce);
            }
            C::ObjectPropertyAssertion(ax) => {
                self.individual(&ax.from);
                self.object_property_expression(&ax.ope);
                self.individual(&ax.to);
            }
            C::NegativeObjectPropertyAssertion(ax) => {
                not_in(ql);
                self.individual(&ax.from);
                self.object_property_expression(&ax.ope);
                self.individual(&ax.to);
            }
            C::DataPropertyAssertion(ax) => {
                self.individual(&ax.from);
                self.data_property(&ax.dp);
                self.literal(&ax.to);
            }
            C::NegativeDataPropertyAssertion(ax) => {
                not_in(ql);
                self.individual(&ax.from);
                self.data_property(&ax.dp);
                self.literal(&ax.to);
            }
            C::AnnotationAssertion(ax) => {
                // An anonymous subject is no use of an anonymous individual.
                if let AnnotationSubject::IRI(iri) = &ax.subject {
                    self.iri(iri);
                }
                self.annotation(&ax.ann);
            }
            C::SubAnnotationPropertyOf(ax) => {
                self.annotation_property(&ax.sub);
                self.annotation_property(&ax.sup);
            }
            C::AnnotationPropertyDomain(ax) => {
                self.annotation_property(&ax.ap);
                self.iri(&ax.iri);
            }
            C::AnnotationPropertyRange(ax) => {
                self.annotation_property(&ax.ap);
                self.iri(&ax.iri);
            }
            C::Rule(rule) => {
                if el || ql || rl {
                    self.report(NOT_ALLOWED);
                }
                rule.body.iter().chain(&rule.head).for_each(|atom| self.atom(atom));
            }
            C::OntologyID(_) | C::DocIRI(_) | C::Import(_) | C::OntologyAnnotation(_) => {}
        }
    }

    fn atom(&mut self, atom: &Atom<RcStr>) {
        match atom {
            Atom::ClassAtom { pred, arg } => {
                self.individual_argument(arg);
                self.class(pred);
            }
            Atom::DataRangeAtom { pred, arg } => {
                self.data_argument(arg);
                self.data_range(pred);
            }
            Atom::ObjectPropertyAtom { pred, args } => {
                self.object_property_expression(pred);
                self.individual_argument(&args.0);
                self.individual_argument(&args.1);
            }
            Atom::DataPropertyAtom { pred, args } => {
                self.data_property(pred);
                self.individual_argument(&args.0);
                self.data_argument(&args.1);
            }
            Atom::BuiltInAtom { args, .. } => args.iter().for_each(|arg| self.data_argument(arg)),
            Atom::SameIndividualAtom(a, b) | Atom::DifferentIndividualsAtom(a, b) => {
                self.individual_argument(a);
                self.individual_argument(b);
            }
        }
    }

    fn individual_argument(&mut self, arg: &IArgument<RcStr>) {
        if let IArgument::Individual(i) = arg {
            self.individual(i);
        }
    }

    fn data_argument(&mut self, arg: &DArgument<RcStr>) {
        if let DArgument::Literal(l) = arg {
            self.literal(l);
        }
    }

    /// Walk an annotation: its property, and its value where that is an IRI.
    fn annotation(&mut self, annotation: &Annotation<RcStr>) {
        self.annotation = Some(annotation.clone());
        self.annotation_property(&annotation.ap);
        if let AnnotationValue::IRI(iri) = &annotation.av {
            self.iri(iri);
        }
    }

    fn iri(&mut self, iri: &IRI<RcStr>) {
        if !is_absolute(iri.as_ref()) {
            self.report(format!("IRI is relative: {}", iri.as_ref() as &str));
        }
    }

    fn named_class(&mut self, class: &Class<RcStr>) {
        self.check_class(class);
        self.iri(&class.0);
    }

    fn annotation_property(&mut self, p: &AnnotationProperty<RcStr>) {
        self.check_annotation_property(p);
        self.iri(&p.0);
    }

    fn data_property(&mut self, p: &DataProperty<RcStr>) {
        self.check_data_property(p);
        self.iri(&p.0);
    }

    fn object_property_expression(&mut self, p: &OPE<RcStr>) {
        let (OPE::ObjectProperty(named) | OPE::InverseObjectProperty(named)) = p;
        if matches!(p, OPE::InverseObjectProperty(_)) && self.is(Profile::El) {
            self.report(format!("Use of inverse property: {}", text(p)));
        }
        self.check_object_property(named);
        self.iri(&named.0);
    }

    fn individual(&mut self, i: &Individual<RcStr>) {
        match i {
            Individual::Named(i) => {
                self.check_named_individual(i);
                self.iri(&i.0);
            }
            Individual::Anonymous(_) => {
                if self.is(Profile::El) || self.is(Profile::Ql) {
                    self.report(format!("Use of anonymous individual: {}", text(i)));
                }
            }
        }
    }

    /// Walk a class expression: itself, its property, then its filler, or its
    /// operands.
    fn class(&mut self, ce: &CE<RcStr>) {
        self.check_class_expression(ce);
        match ce {
            CE::Class(c) => self.iri(&c.0),
            CE::ObjectIntersectionOf(operands) | CE::ObjectUnionOf(operands) => {
                operands.iter().for_each(|ce| self.class(ce))
            }
            CE::ObjectComplementOf(operand) => self.class(operand),
            CE::ObjectOneOf(individuals) => individuals.iter().for_each(|i| self.individual(i)),
            CE::ObjectSomeValuesFrom { ope, bce }
            | CE::ObjectAllValuesFrom { ope, bce }
            | CE::ObjectMinCardinality { ope, bce, .. }
            | CE::ObjectMaxCardinality { ope, bce, .. }
            | CE::ObjectExactCardinality { ope, bce, .. } => {
                self.object_property_expression(ope);
                self.class(bce);
            }
            CE::ObjectHasValue { ope, i } => {
                self.object_property_expression(ope);
                self.individual(i);
            }
            CE::ObjectHasSelf(ope) => self.object_property_expression(ope),
            CE::DataSomeValuesFrom { dp, dr }
            | CE::DataAllValuesFrom { dp, dr }
            | CE::DataMinCardinality { dp, dr, .. }
            | CE::DataMaxCardinality { dp, dr, .. }
            | CE::DataExactCardinality { dp, dr, .. } => {
                self.data_property(dp);
                self.data_range(dr);
            }
            CE::DataHasValue { dp, l } => {
                self.data_property(dp);
                self.literal(l);
            }
        }
    }

    /// Walk a data range: itself, then its parts.
    fn data_range(&mut self, dr: &DR<RcStr>) {
        let (el, ql, rl) = (self.is(Profile::El), self.is(Profile::Ql), self.is(Profile::Rl));
        let not_in = |walk: &mut Self, leaves_out: bool| {
            if leaves_out {
                walk.report(format!("Use of data range not in profile: {}", text(dr)));
            }
        };
        match dr {
            DR::Datatype(d) => self.check_datatype(d.0.as_ref()),
            DR::DataIntersectionOf(operands) => {
                self.enough_ranges(dr, operands.len());
                operands.iter().for_each(|dr| self.data_range(dr));
            }
            DR::DataUnionOf(operands) => {
                self.enough_ranges(dr, operands.len());
                not_in(self, el || ql || rl);
                operands.iter().for_each(|dr| self.data_range(dr));
            }
            DR::DataComplementOf(operand) => {
                not_in(self, el || ql || rl);
                self.data_range(operand);
            }
            DR::DataOneOf(literals) => {
                if self.dl() && literals.is_empty() {
                    self.report("Empty OneOf: at least one value needed");
                }
                if el && literals.len() != 1 {
                    self.report(format!("Use of DataOneOf with multiple literals {}", text(dr)));
                }
                not_in(self, ql || rl);
                literals.iter().for_each(|l| self.literal(l));
            }
            DR::DatatypeRestriction(datatype, restrictions) => {
                let definitions = self.definitions(datatype.0.as_ref()).count();
                for _ in 0..definitions {
                    self.report(format!("Use of defined datatype in datatype restriction {}", text(dr)));
                }
                if is_builtin(Kind::Datatype, datatype.0.as_ref()) {
                    for r in restrictions.iter().filter(|r| !facets(datatype.0.as_ref()).contains(&r.f)) {
                        let facet = r.f.as_ref();
                        self.report(format!(
                            "Facet in datatype restriction does not belong to restricted datatype: {} in {}",
                            facet.rsplit(['#', '/']).next().unwrap_or(facet),
                            text(dr)
                        ));
                    }
                }
                not_in(self, el || ql || rl);
                self.check_datatype(datatype.0.as_ref());
                restrictions.iter().for_each(|r| self.literal(&r.l));
            }
        }
    }

    fn literal(&mut self, literal: &Literal<RcStr>) {
        const PLAIN: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral";
        let (value, datatype) = match literal {
            Literal::Simple { literal } if self.doc.model.plain_literals_typed => {
                (literal, "http://www.w3.org/2001/XMLSchema#string")
            }
            Literal::Simple { literal } | Literal::Language { literal, .. } => (literal, PLAIN),
            Literal::Datatype { literal, datatype_iri } => (literal, datatype_iri.as_ref()),
        };
        if !is_builtin(Kind::Datatype, datatype) {
            self.report(format!("Use of defined datatype in datatype restriction {}", text(literal)));
        } else if !in_lexical_space(datatype, value) {
            self.report(format!("Literal lexical value not in lexical space: {}", text(literal)));
        }
        // The datatype of a boolean, or of a number that is read as one, is named
        // by its IRI in full; any other as a data range is.
        let number = value.trim();
        let read = match datatype.strip_prefix(XSD) {
            Some("boolean") => true,
            Some("double" | "float") => {
                matches!(number, "NaN" | "Infinity" | "-Infinity")
                    || number.contains(|c: char| c.is_ascii_digit()) && number.parse::<f64>().is_ok()
            }
            _ => false,
        };
        if read {
            self.check_datatype_named(datatype, datatype);
        } else {
            self.check_datatype(datatype);
        }
    }

    // --- The checks ----------------------------------------------------------------

    fn not_subclass(&mut self, ce: &CE<RcStr>) {
        self.report(format!(
            "Use of non-subclass expression in position that requires a subclass expression: {}",
            text(ce)
        ));
    }

    fn not_superclass(&mut self, ce: &CE<RcStr>) {
        self.report(format!(
            "Use of non-superclass expression in position that requires a superclass expression: {}",
            text(ce)
        ));
    }

    /// Report `what` where `p` is not simple.
    fn simple(&mut self, p: &OPE<RcStr>, what: impl Fn() -> String) {
        if self.dl() && self.roles().is_non_simple(p) {
            self.report(what());
        }
    }

    /// An axiom over classes names two or more of them.
    fn enough_operands(&mut self, n: usize) {
        if self.dl() && n < 2 {
            let axiom = self.axiom_text().to_string();
            self.report(format!("Not enough operands; at least two needed: {axiom}"));
        }
    }

    fn enough_ranges(&mut self, dr: &DR<RcStr>, n: usize) {
        if self.dl() && n < 2 {
            self.report(format!("Not enough operands; at least two needed: {}", text(dr)));
        }
    }

    fn check_class_expression(&mut self, ce: &CE<RcStr>) {
        if self.dl() {
            match ce {
                CE::Class(c) => self.check_class(c),
                CE::ObjectIntersectionOf(operands) | CE::ObjectUnionOf(operands) if operands.len() < 2 => {
                    self.report(format!("Not enough operands; at least two needed: {}", text(ce)));
                }
                CE::ObjectOneOf(individuals) if individuals.is_empty() => {
                    self.report("Empty OneOf: at least one value needed");
                }
                CE::ObjectMinCardinality { ope, .. }
                | CE::ObjectMaxCardinality { ope, .. }
                | CE::ObjectExactCardinality { ope, .. } => {
                    self.simple(ope, || format!("Use of non-simple property in a restriction: {}", text(ce)));
                }
                CE::ObjectHasSelf(ope) => {
                    self.simple(ope, || {
                        format!("Use of non-simple property in ObjectHasSelf restriction: {}", text(ce))
                    });
                }
                _ => {}
            }
        }
        if self.is(Profile::El) {
            match ce {
                CE::ObjectOneOf(individuals) if individuals.len() != 1 => {
                    self.report(format!("Use of ObjectOneOf with multiple individuals {}", text(ce)));
                }
                CE::ObjectUnionOf(_)
                | CE::ObjectComplementOf(_)
                | CE::ObjectAllValuesFrom { .. }
                | CE::ObjectMinCardinality { .. }
                | CE::ObjectMaxCardinality { .. }
                | CE::ObjectExactCardinality { .. }
                | CE::DataAllValuesFrom { .. }
                | CE::DataMinCardinality { .. }
                | CE::DataMaxCardinality { .. }
                | CE::DataExactCardinality { .. } => {
                    self.report(format!("Class expressions not allowed in profile: {}", kind_of(ce)));
                }
                _ => {}
            }
        }
    }

    fn check_class(&mut self, class: &Class<RcStr>) {
        let iri = class.0.as_ref();
        if !self.dl() {
            return;
        }
        if !is_builtin(Kind::Class, iri) {
            if is_reserved(iri) {
                self.report(format!("Use of reserved vocabulary for class IRI: {}", text(class)));
            } else if !self.is_declared(Kind::Class, iri) {
                self.report(format!("Use of undeclared class: {}", text(class)));
            }
        }
        self.check_class_and_datatype(iri);
    }

    /// No IRI is both a class and a datatype.
    fn check_class_and_datatype(&mut self, iri: &str) {
        if self.is_named(Kind::Class, iri) && self.is_named(Kind::Datatype, iri) {
            self.report(format!("Datatype IRI also used as Class IRI: {iri}"));
        }
    }

    /// `iri` names no property of either of the `other` kinds.
    fn check_punning(&mut self, iri: &str, other: [Kind; 2]) {
        for kind in other {
            if self.is_named(kind, iri) {
                self.report(format!("Cannot pun between properties: <{iri}>"));
            }
        }
    }

    fn check_object_property(&mut self, p: &ObjectProperty<RcStr>) {
        let iri = p.0.as_ref();
        if !self.dl() {
            return;
        }
        if !is_builtin(Kind::ObjectProperty, iri) {
            if is_reserved(iri) {
                self.report(format!("Use of reserved vocabulary for object property IRI: {}", text(p)));
            } else if !self.is_declared(Kind::ObjectProperty, iri) {
                self.report(format!("Use of undeclared object property: {}", text(p)));
            }
        }
        self.check_punning(iri, [Kind::DataProperty, Kind::AnnotationProperty]);
    }

    fn check_data_property(&mut self, p: &DataProperty<RcStr>) {
        let iri = p.0.as_ref();
        if !self.dl() {
            return;
        }
        if !is_builtin(Kind::DataProperty, iri) {
            if is_reserved(iri) {
                self.report(format!("Use of reserved vocabulary for data property IRI: {}", text(p)));
            } else if !self.is_declared(Kind::DataProperty, iri) {
                self.report(format!("Use of undeclared data property: {}", text(p)));
            }
        }
        self.check_punning(iri, [Kind::ObjectProperty, Kind::AnnotationProperty]);
    }

    fn check_annotation_property(&mut self, p: &AnnotationProperty<RcStr>) {
        let iri = p.0.as_ref();
        if !self.dl() {
            return;
        }
        if !is_builtin(Kind::AnnotationProperty, iri) {
            if is_reserved(iri) {
                self.report(format!("Use of reserved vocabulary for annotation property IRI: {}", text(p)));
            } else if !self.is_declared(Kind::AnnotationProperty, iri) {
                // The line names the annotation in place of the axiom, and the
                // axiom in place of the ontology.
                let annotation = self.annotation.as_ref().map_or("null".to_string(), |a| text(a));
                let line = format!(
                    "Use of undeclared annotation property: {} in annotation [{annotation} in {}]",
                    text(p),
                    self.axiom_text()
                );
                self.out.push(line);
            }
        }
        self.check_punning(iri, [Kind::ObjectProperty, Kind::DataProperty]);
    }

    fn check_named_individual(&mut self, i: &NamedIndividual<RcStr>) {
        if self.dl() && is_reserved(i.0.as_ref()) {
            self.report(format!("Use of reserved vocabulary for individual IRI: {}", text(i)));
        }
    }

    fn check_datatype(&mut self, iri: &str) {
        let datatype = DR::Datatype(horned_owl::model::Build::new_rc().datatype(iri));
        self.check_datatype_named(iri, &text(&datatype));
    }

    /// Check a datatype that a violation names `name`.
    fn check_datatype_named(&mut self, iri: &str, name: &str) {
        if self.dl() {
            if !iri.starts_with(XSD) && !is_builtin(Kind::Datatype, iri) && is_reserved(iri) {
                self.report(format!("Use of unknown datatype: {name}"));
            }
            self.check_declared_datatype(iri, name);
            self.check_class_and_datatype(iri);
        }
        let leaves_out = match self.profile {
            Profile::El | Profile::Ql => !el_datatype(iri),
            Profile::Rl => !rl_datatype(iri),
            Profile::Dl | Profile::Full => false,
        };
        if leaves_out {
            self.report(format!("Use of data range not in profile: {name}"));
        }
    }

    fn check_declared_datatype(&mut self, iri: &str, name: &str) {
        if !is_builtin(Kind::Datatype, iri) && !self.is_declared(Kind::Datatype, iri) {
            self.report(format!("Use of undeclared datatype: {name}"));
        }
    }

    /// The data ranges the closure defines `datatype` as.
    fn definitions<'a>(&'a self, datatype: &'a str) -> impl Iterator<Item = &'a DR<RcStr>> {
        self.closure.iter().flat_map(|d| d.model.ont.iter()).filter_map(move |ac| match &ac.component {
            Component::DatatypeDefinition(ax) if *ax.kind.0.as_ref() == *datatype => Some(&ax.range),
            _ => None,
        })
    }

    fn check_datatype_definition(&mut self, datatype: &Datatype<RcStr>, range: &DR<RcStr>) {
        let iri = datatype.0.as_ref();
        self.check_declared_datatype(iri, &text(&DR::Datatype(datatype.clone())));
        if !self.dl() {
            return;
        }
        if is_reserved(iri) {
            self.report("Use of OWL 2 builtin datatype in datatype definition");
        }
        let mut found: HashSet<String> = HashSet::new();
        let mut next = datatypes_of(range);
        while let Some(used) = next.pop() {
            if found.insert(used.clone()) {
                next.extend(self.definitions(&used).flat_map(datatypes_of));
            }
        }
        if found.contains(iri) {
            self.report("Cycle in datatype definition");
        }
    }

    /// The restriction on the property hierarchy: the members of a chain come
    /// before the property above it, except that the first or the last may be
    /// that property, and that a chain of two of it states that it is transitive.
    fn check_chain(&mut self, chain: &[OPE<RcStr>], sup: &OPE<RcStr>) {
        let (Some(first), Some(last)) = (chain.first(), chain.last()) else { return };
        if matches!(sup, OPE::ObjectProperty(p) if match_local(p.0.as_ref(), OWL, &["topObjectProperty"]))
            || matches!(chain, [a, b] if a == sup && b == sup)
        {
            return;
        }
        let roles = self.roles();
        let mut cycles: Vec<&OPE<RcStr>> = Vec::new();
        let middle = chain.get(1..chain.len() - 1).unwrap_or_default();
        cycles.extend(middle.iter().filter(|p| roles.is_less(sup, p)));
        for (end, other) in [(first, last), (last, first)] {
            let p = if end == sup { other } else { end };
            if roles.is_less(sup, p) {
                cycles.push(p);
            }
        }
        for p in cycles {
            self.report(format!("Use of property in chain causes cycle: {}", text(p)));
        }
    }

    /// EL's restriction on ranges: a range the property above a chain has, by
    /// itself or from one above it, is stated of the chain's last property.
    fn check_chain_ranges(&mut self, chain: &[OPE<RcStr>], sup: &OPE<RcStr>) {
        let Some(last) = chain.last() else { return };
        let mut ranges: Vec<&Ax> = self
            .closure
            .iter()
            .flat_map(|d| d.model.ont.iter())
            .filter(|ac| matches!(ac.component, Component::ObjectPropertyRange(_)))
            .collect();
        let natural = self.doc.model.natural_order();
        let hashes: Vec<i32> = ranges.iter().map(|ac| owlapi_hash::any_axiom_hash(ac, natural)).collect();
        ranges = owlapi_hash::hashset_order(&hashes).into_iter().map(|i| ranges[i]).collect();
        let range_of = |ac: &Ax| match &ac.component {
            Component::ObjectPropertyRange(ax) => (ax.ope.clone(), ax.ce.clone()),
            _ => unreachable!("a range"),
        };
        let missing: Vec<String> = ranges
            .iter()
            .filter(|ac| {
                let (p, range) = range_of(ac);
                self.roles().is_below(sup, &p)
                    && !ranges.iter().any(|other| {
                        let (p, other) = range_of(other);
                        p == *last && other == range
                    })
            })
            .map(|ac| crate::io::owlfunc::render_component_simple(ac))
            .collect();
        for range in missing {
            self.report(format!("Last property in chain not in imposed data range for data range: {range}"));
        }
    }
}

/// The datatypes a data range names.
fn datatypes_of(dr: &DR<RcStr>) -> Vec<String> {
    let of = |l: &Literal<RcStr>| match l {
        Literal::Datatype { datatype_iri, .. } => datatype_iri.as_ref().to_string(),
        _ => format!("{RDF}PlainLiteral"),
    };
    match dr {
        DR::Datatype(d) => vec![d.0.as_ref().to_string()],
        DR::DataIntersectionOf(operands) | DR::DataUnionOf(operands) => {
            operands.iter().flat_map(datatypes_of).collect()
        }
        DR::DataComplementOf(operand) => datatypes_of(operand),
        DR::DataOneOf(literals) => literals.iter().map(of).collect(),
        DR::DatatypeRestriction(d, restrictions) => {
            std::iter::once(d.0.as_ref().to_string()).chain(restrictions.iter().map(|r| of(&r.l))).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn violations_of(axioms: &str, profile: Profile) -> Vec<String> {
        let document = format!(
            "Prefix(:=<http://example.org/>)\nPrefix(owl:=<{OWL}>)\nPrefix(xsd:=<{XSD}>)\n\
             Ontology(<http://example.org/o.owl>\n{axioms}\n)\n"
        );
        let model =
            crate::io::load_from(std::io::Cursor::new(document.into_bytes()), crate::io::Format::Functional).unwrap();
        violations(&model, &[], "Anonymous-3", profile)
    }

    /// Each line a check states is of one kind, the pairs that begin alike among
    /// them.
    #[test]
    fn a_violation_says_what_it_is_of() {
        const DECLARED: &str = "Declaration(Class(:A)) Declaration(ObjectProperty(:p)) Declaration(ObjectProperty(:q))\n\
             Declaration(DataProperty(:d)) Declaration(Datatype(:T)) DatatypeDefinition(:T xsd:integer)\n\
             SubObjectPropertyOf(ObjectPropertyChain(:p :q) :p)";
        for (axiom, kind) in [
            ("SubClassOf(:A :B)", "UseOfUndeclaredClass"),
            ("SubClassOf(:A ObjectSomeValuesFrom(:r :A))", "UseOfUndeclaredObjectProperty"),
            ("FunctionalObjectProperty(:p)", "UseOfNonSimplePropertyInFunctionalPropertyAxiom"),
            ("InverseFunctionalObjectProperty(:p)", "UseOfNonSimplePropertyInInverseFunctionalObjectPropertyAxiom"),
            ("SubClassOf(:A ObjectMaxCardinality(1 :p :A))", "UseOfNonSimplePropertyInCardinalityRestriction"),
            ("SubClassOf(:A ObjectHasSelf(:p))", "UseOfNonSimplePropertyInObjectHasSelf"),
            ("SubClassOf(:A DataHasValue(:d \"1\"^^:T))", "UseOfDefinedDatatypeInLiteral"),
            (
                "DataPropertyRange(:d DatatypeRestriction(:T xsd:minInclusive \"1\"^^xsd:integer))",
                "UseOfDefinedDatatypeInDatatypeRestriction",
            ),
            ("SubClassOf(:A DataHasValue(:d \"x\"^^xsd:integer))", "LexicalNotInLexicalSpace"),
        ] {
            let lines = violations_of(&format!("{DECLARED}\n{axiom}"), Profile::Dl);
            assert!(lines.iter().any(|line| violation_kind(line) == kind), "{axiom}: {lines:?}");
            assert!(lines.iter().all(|line| violation_kind(line) != "OWLProfileViolation"), "{axiom}: {lines:?}");
        }
    }

    /// A name of the XML datatypes is one letter or more, with digits, hyphens and
    /// full stops after the first.
    #[test]
    fn an_xml_name_is_in_its_lexical_space() {
        for (datatype, value, is) in [
            ("NCName", "abc", true),
            ("NCName", "a-b.1", true),
            ("NCName", "é", true),
            ("NCName", "1a", false),
            ("NCName", "a:b", false),
            ("NCName", "", false),
            ("Name", "a:b", true),
            ("Name", "-a", false),
            ("token", "", true),
            ("token", "a  b", false),
            ("integer", "+07", true),
            ("integer", "7\n", false),
            ("dateTime", "2020-01-01T24:00:00", true),
            ("dateTimeStamp", "2020-01-01T00:00:00", false),
            ("anyURI", "any text", true),
        ] {
            assert_eq!(in_lexical_space(&format!("{XSD}{datatype}"), value), is, "{datatype} {value:?}");
        }
    }

    /// RL takes every bounded unsigned integer.
    #[test]
    fn rl_takes_the_unsigned_integers() {
        for datatype in ["unsignedLong", "unsignedInt", "unsignedShort", "unsignedByte"] {
            let axioms = format!("Declaration(DataProperty(:d))\nDataPropertyRange(:d xsd:{datatype})");
            assert!(violations_of(&axioms, Profile::Rl).is_empty(), "{datatype}");
        }
    }

    /// A range is imposed on a chain by the properties above the chain's own in
    /// the hierarchy. To stand in a chain is not to be below the property above it.
    #[test]
    fn a_chain_member_takes_no_range_from_the_property_above_the_chain() {
        let declared: String = ["p", "q", "r", "s"].map(|p| format!("Declaration(ObjectProperty(:{p}))\n")).concat();
        let axioms = format!(
            "{declared}Declaration(Class(:B))\n\
             SubObjectPropertyOf(ObjectPropertyChain(:p :p) :q)\n\
             SubObjectPropertyOf(ObjectPropertyChain(:q :s) :r)\n\
             ObjectPropertyRange(:r :B)\nObjectPropertyRange(:s :B)"
        );
        assert_eq!(violations_of(&axioms, Profile::El), Vec::<String>::new());
        let below = violations_of(&format!("{axioms}\nSubObjectPropertyOf(:q :r)"), Profile::El);
        assert_eq!(below.len(), 1, "{below:?}");
        assert!(below[0].starts_with("Last property in chain not in imposed data range for data range:"), "{below:?}");
    }
}
