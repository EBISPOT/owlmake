//! What the rules of `sssom:inject` ask of an ontology, and the axioms they make of mappings.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};

use anyhow::{bail, Result};
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationProperty, AnnotationSubject, AnnotationValue,
    ClassExpression as CE, Component, Literal, MutableOntology, SubClassOf,
};

use super::typed::format::{Format, Names};
use super::typed::rules::{Among, Call, Making, Ontology, Rules};
use super::typed::{Kind, Mapping, Of, Prefixes, Set, Value};
use crate::cmd::select::Entities;
use crate::io::entities::labels_in_order;
use crate::model::{Model, Str};
use crate::emulation::Behaviour;

// ───────────────────────────── what rules ask ──────────────────────────────

/// The ontology mappings are injected into, each part of what rules ask of it worked out when
/// it is first asked for.
pub struct InFlight<'a> {
    model: &'a Model,
    /// Each entity of the ontology's own axioms, and the kinds of entity it is.
    kinds: OnceCell<HashMap<String, u8>>,
    /// The label each entity is named by, of those that the ontology's own axioms give it.
    labels: OnceCell<HashMap<&'a str, &'a str>>,
    deprecated: OnceCell<HashSet<String>>,
    /// The classes, and the properties, that each one stands below.
    above_class: OnceCell<HashMap<String, HashSet<String>>>,
    above_property: OnceCell<HashMap<String, HashSet<String>>>,
}

impl<'a> InFlight<'a> {
    pub fn new(model: &'a Model) -> Self {
        InFlight {
            model,
            kinds: OnceCell::new(),
            labels: OnceCell::new(),
            deprecated: OnceCell::new(),
            above_class: OnceCell::new(),
            above_property: OnceCell::new(),
        }
    }

    fn own_axioms(&self) -> impl Iterator<Item = &'a AnnotatedComponent<Str>> {
        let model = self.model;
        model.ont.iter().filter(|ac| !model.imported_components.contains(ac))
    }

    fn kinds(&self) -> &HashMap<String, u8> {
        self.kinds.get_or_init(|| {
            let mut kinds = HashMap::new();
            for (kind, iri) in self.own_axioms().flat_map(|ac| crate::sig::typed_signature(&ac.component)) {
                *kinds.entry(iri).or_default() |= kind;
            }
            kinds
        })
    }

    fn is(&self, iri: &str, kind: u8) -> bool {
        self.kinds().get(iri).is_some_and(|kinds| kinds & kind != 0)
    }
}

impl Ontology for InFlight<'_> {
    fn has(&self, iri: &str) -> bool {
        self.kinds().contains_key(iri) && !self.deprecated.get_or_init(|| deprecated(self.own_axioms())).contains(iri)
    }

    /// Whether an entity is `parent` or stands below it. One that is equivalent to
    /// `parent` stands beside it, not below. Below a name of the OWL vocabulary is every
    /// entity of the kind it names.
    fn is_a(&self, iri: &str, parent: &str, among: Option<Among>) -> bool {
        use crate::sig::kind::{ANNOTATION_PROPERTY, CLASS, DATA_PROPERTY, OBJECT_PROPERTY};
        let named = match parent.strip_prefix("http://www.w3.org/2002/07/owl#") {
            Some("Class" | "Thing") => Some(CLASS),
            Some("ObjectProperty" | "topObjectProperty") => Some(OBJECT_PROPERTY),
            Some("DataProperty" | "topDataProperty") => Some(DATA_PROPERTY),
            Some("AnnotationProperty") => Some(ANNOTATION_PROPERTY),
            _ => None,
        };
        if let Some(named) = named {
            return self.is(iri, named);
        }
        let is_property = || self.is(iri, OBJECT_PROPERTY | DATA_PROPERTY);
        let above = match among.unwrap_or_else(|| if is_property() { Among::Properties } else { Among::Classes }) {
            Among::Classes => self.above_class.get_or_init(|| {
                let mut above: HashMap<String, HashSet<String>> = HashMap::new();
                for (sub, sup) in crate::reason::el::Reasoner::classify(self.model).all_subsumptions() {
                    above.entry(sub).or_default().insert(sup);
                }
                above
            }),
            Among::Properties => self.above_property.get_or_init(|| properties_above(self.model)),
        };
        let stands_below = |sub: &str, sup: &str| above.get(sub).is_some_and(|above| above.contains(sup));
        iri == parent || (stands_below(iri, parent) && !stands_below(parent, iri))
    }

    fn label(&self, iri: &str) -> Option<&str> {
        let first = || {
            let labels = labels_in_order(self.model, self.own_axioms()).into_iter();
            labels.filter_map(|(iri, values)| Some((iri, values.into_iter().find_map(literal)?.literal().as_str()))).collect()
        };
        self.labels.get_or_init(first).get(iri).copied()
    }
}

/// The properties each property stands below, by the axioms that say so.
fn properties_above(model: &Model) -> HashMap<String, HashSet<String>> {
    use horned_owl::model::{ObjectPropertyExpression as OPE, SubObjectPropertyExpression as SOPE};
    let mut told: HashMap<String, Vec<String>> = HashMap::new();
    let mut tell = |sub: &str, sup: &str| told.entry(sub.to_string()).or_default().push(sup.to_string());
    for ac in model.ont.iter() {
        match &ac.component {
            Component::SubObjectPropertyOf(axiom) => {
                if let (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(sub)), OPE::ObjectProperty(sup)) =
                    (&axiom.sub, &axiom.sup)
                {
                    tell(sub.0.as_ref(), sup.0.as_ref());
                }
            }
            Component::SubDataPropertyOf(axiom) => tell(axiom.sub.0.as_ref(), axiom.sup.0.as_ref()),
            Component::EquivalentObjectProperties(axiom) => {
                for one in &axiom.0 {
                    for other in &axiom.0 {
                        if let (OPE::ObjectProperty(one), OPE::ObjectProperty(other)) = (one, other) {
                            tell(one.0.as_ref(), other.0.as_ref());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut above = HashMap::new();
    for property in told.keys() {
        let mut reached = HashSet::new();
        let mut next = vec![property.clone()];
        while let Some(property) = next.pop() {
            for sup in told.get(&property).into_iter().flatten() {
                if reached.insert(sup.clone()) {
                    next.push(sup.clone());
                }
            }
        }
        above.insert(property.clone(), reached);
    }
    above
}

fn literal(value: &AnnotationValue<Str>) -> Option<&Literal<Str>> {
    match value {
        AnnotationValue::Literal(literal) => Some(literal),
        _ => None,
    }
}

/// The label a mapping set has for each entity of an ontology that has one: of several, the
/// last that is in no language, or else the last.
pub fn labels_for_sets(model: &Model) -> HashMap<&str, &str> {
    fn last<'m>(values: Vec<&'m AnnotationValue<Str>>) -> Option<&'m str> {
        let labels: Vec<&'m Literal<Str>> = values.into_iter().filter_map(literal).collect();
        let plain = labels.iter().rfind(|label| !matches!(label, Literal::Language { .. }));
        plain.or(labels.last()).map(|label| label.literal().as_str())
    }
    let labels = labels_in_order(model, model.ont.iter()).into_iter();
    labels.filter_map(|(iri, values)| Some((iri, last(values)?))).collect()
}

/// The entities that axioms say are deprecated.
pub fn deprecated<'a>(axioms: impl Iterator<Item = &'a AnnotatedComponent<Str>>) -> HashSet<String> {
    let mut deprecated = HashSet::new();
    for ac in axioms {
        let Component::AnnotationAssertion(assertion) = &ac.component else { continue };
        let AnnotationSubject::IRI(entity) = &assertion.subject else { continue };
        if assertion.ann.ap.0.as_ref() == crate::model::OWL_DEPRECATED && crate::model::asserts_deprecated(&assertion.ann.av) {
            deprecated.insert(entity.to_string());
        }
    }
    deprecated
}

// ──────────────────────────── the axioms of rules ────────────────────────────

/// What a rule makes of a mapping: an axiom, or more than one.
pub enum Axiom<'a> {
    /// `annotate(entity, property, value, /type="…")`: the entity annotated.
    Annotation { entity: Format<'a>, property: Format<'a>, value: Format<'a>, kind: ValueKind, annots: Annots },
    /// `create_axiom("…")`: an axiom in the Manchester syntax.
    Written { text: Format<'a>, annots: Annots },
    /// `direct()`: the axiom the standard says a mapping is.
    Direct(Annots),
    /// `--cross-species TAXON,LABEL`: the subject is the object where it is part of a
    /// member of the taxon, and is told from the object's own name by the label.
    CrossSpecies { taxon: String, label: Option<String> },
}

/// What the value of an annotation is.
pub enum ValueKind {
    Text,
    Iri,
    Datatype(String),
}

/// What of a mapping annotates the axiom made of it.
#[derive(Default)]
pub struct Annots {
    /// The numbers of the slots `/annots="slot,…"` names: `metadata` for all but the three a
    /// mapping is made of, `mapping` for those three, `all` for every one, and a name after a
    /// `-` for one that is left out.
    slots: BTreeSet<u8>,
    /// Whether each is annotated by the property of its own name in SSSOM's namespace,
    /// `/annots_uris="direct"`, and not by the one the standard gives it, `"standard_map"`.
    by_name: bool,
}

impl Annots {
    /// The slots that the axiom the standard has for a mapping is annotated with.
    pub fn of_direct() -> Annots {
        Annots::named("metadata,-mapping_cardinality", Annots::by_name_unsaid())
    }

    /// Which of the two properties an axiom has where its rule does not say: in ODK 1.6 the one
    /// of the slot's own name.
    fn by_name_unsaid() -> bool {
        Behaviour::SssomJavaOf1_6.is_reproduced()
    }

    /// What a call says, where `unnamed` is the argument that says it in no name.
    fn of(call: &Call, unnamed: Option<&str>) -> Annots {
        let by_name = match call.named("annots_uris") {
            Some("direct") => true,
            Some("standard_map") => false,
            _ => Annots::by_name_unsaid(),
        };
        Annots::named(call.named("annots").or(unnamed).unwrap_or_default(), by_name)
    }

    fn named(list: &str, by_name: bool) -> Annots {
        let is_the_mapping = |name: &str| matches!(name, "subject_id" | "predicate_id" | "object_id");
        let named = |asked: &str| -> BTreeSet<u8> {
            let asked = |name: &str| match asked.to_ascii_lowercase().as_str() {
                "all" => true,
                "mapping" => is_the_mapping(name),
                "metadata" => !is_the_mapping(name),
                _ => name == asked,
            };
            Of::Mapping.slots().filter(|(_, slot)| asked(slot.name)).map(|(at, _)| at).collect()
        };
        let list: String = list.chars().filter(|c| !matches!(c, ' ' | '\r' | '\n' | '\t')).collect();
        let (mut slots, mut left_out) = (BTreeSet::new(), BTreeSet::new());
        for name in list.split(',') {
            match name.strip_prefix('-') {
                Some(name) => left_out.append(&mut named(name)),
                None => slots.append(&mut named(name)),
            }
        }
        Annots { slots: slots.difference(&left_out).copied().collect(), by_name }
    }

    fn on(&self, mapping: &Mapping) -> BTreeSet<Annotation<Str>> {
        let stated = mapping.slots.iter().filter(|(at, _)| self.slots.contains(at));
        stated.flat_map(|(at, value)| annotations(Of::Mapping, at, value, self.by_name)).collect()
    }
}

impl<'a> Making<'a> for Axiom<'a> {
    fn of(call: &Call, names: &Names<'a>) -> Result<Option<Axiom<'a>>> {
        let options: &[&str] = match call.name.as_str() {
            "annotate" => &["annots", "annots_uris", "type"],
            "create_axiom" | "direct" => &["annots", "annots_uris"],
            "annotate_subject" | "annotate_object" if Behaviour::SssomJavaOf1_6.is_reproduced() => &["annots", "annots_uris"],
            _ => return Ok(None),
        };
        if let Some((name, _)) = call.named.iter().find(|(name, _)| !options.contains(&name.as_str())) {
            bail!("{} has no argument `/{name}`", call.name);
        }
        Ok(Some(match call.name.as_str() {
            "annotate" => {
                let [entity, property, value] = call.arguments()?;
                let kind = match call.named("type") {
                    None => ValueKind::Text,
                    Some(kind) if kind.eq_ignore_ascii_case("iri") => ValueKind::Iri,
                    Some(datatype) => {
                        let mut undeclared = BTreeSet::new();
                        let datatype = names.prefixes.expand(datatype, &mut undeclared);
                        if let Some(prefix) = undeclared.first() {
                            bail!("Undeclared prefix: {prefix}");
                        }
                        ValueKind::Datatype(datatype)
                    }
                };
                Axiom::Annotation {
                    entity: Format::parse(&entity, names)?,
                    property: Format::parse(&property, names)?,
                    value: Format::parse(&value, names)?,
                    kind,
                    annots: Annots::of(call, None),
                }
            }
            "annotate_subject" | "annotate_object" => {
                let ([property, value], annots) = call.arguments_and_last()?;
                let entity = if call.name == "annotate_subject" { "%{subject_id}" } else { "%{object_id}" };
                Axiom::Annotation {
                    entity: Format::parse(entity, names)?,
                    property: Format::parse(&property, names)?,
                    value: Format::parse(&value, names)?,
                    kind: ValueKind::Text,
                    annots: Annots::of(call, annots),
                }
            }
            "create_axiom" => {
                let ([text], annots) = call.arguments_and_last()?;
                Axiom::Written { text: Format::parse_entities(&text, names)?, annots: Annots::of(call, annots) }
            }
            _ => {
                let ([], annots) = call.arguments_and_last()?;
                let says = call.named("annots").or(annots).is_some();
                Axiom::Direct(if says { Annots::of(call, annots) } else { Annots::of_direct() })
            }
        }))
    }
}

/// Makes the axioms of rules, whose texts name entities by CURIEs and IRIs.
pub struct Axioms<'a> {
    ontology: &'a InFlight<'a>,
    prefixes: Prefixes,
    /// The entities a text may name: those the ontology and what it imports declare, those the
    /// rules declare, and the two sides of each mapping an axiom has been made of.
    known: RefCell<Entities>,
    build: horned_owl::model::Build<Str>,
}

impl<'a> Axioms<'a> {
    pub fn new(ontology: &'a InFlight<'a>, rules: &Rules<'a, Axiom<'a>>) -> Axioms<'a> {
        let mut known = crate::cmd::select::entities(ontology.model);
        for entity in ontology.model.imports_closure.iter().flat_map(|closure| &closure.declared) {
            if let Some((kind, iri)) = entity.split_once('\0') {
                add(&mut known, kind, iri);
            }
        }
        for (kind, iri) in rules.declared() {
            add(&mut known, kind, iri);
        }
        Axioms { ontology, prefixes: rules.prefixes().clone(), known: known.into(), build: horned_owl::model::Build::new() }
    }

    /// Know the two sides of a mapping, each as what the mapping says it is. One it does not
    /// say it of is a class, unless it is known.
    fn meet(&self, mapping: &Mapping) {
        let mut known = self.known.borrow_mut();
        for side in ["subject", "object"] {
            let Some(iri) = mapping.text(&format!("{side}_id")) else { continue };
            if Behaviour::SidesAreClassesToo.is_reproduced() {
                add(&mut known, "class", iri);
            }
            match mapping.text(&format!("{side}_type")) {
                Some(kind) => add(&mut known, kind, iri),
                None if !is_known(&known, iri) => add(&mut known, "", iri),
                None => {}
            }
        }
    }

    /// The axioms a rule makes of a mapping.
    pub fn of(&self, axiom: &Axiom, mapping: &Mapping) -> Result<Vec<AnnotatedComponent<Str>>> {
        let side = |slot: &str| mapping.text(slot).unwrap_or_default();
        Ok(match axiom {
            Axiom::Direct(annots) => direct_axiom(mapping, self.ontology, annots).into_iter().collect(),
            Axiom::Annotation { entity, property, value, kind, annots } => {
                let literal = value.of(mapping);
                let value = match kind {
                    ValueKind::Text => AnnotationValue::Literal(Literal::Simple { literal }),
                    ValueKind::Iri => AnnotationValue::IRI(self.build.iri(literal)),
                    ValueKind::Datatype(iri) => {
                        AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri: self.build.iri(iri.as_str()) })
                    }
                };
                let mut axiom = self.annotation(&entity.of(mapping), &property.of(mapping), value);
                axiom.ann = annots.on(mapping);
                vec![axiom]
            }
            Axiom::Written { text, annots } => {
                self.meet(mapping);
                vec![AnnotatedComponent { component: self.written(&text.of(mapping))?, ann: annots.on(mapping) }]
            }
            Axiom::CrossSpecies { taxon, label } => {
                let class = |iri: &str| CE::Class(self.build.class(iri));
                let part_of = self.build.object_property("http://purl.obolibrary.org/obo/BFO_0000050");
                let in_taxon = CE::ObjectSomeValuesFrom {
                    ope: horned_owl::model::ObjectPropertyExpression::ObjectProperty(part_of),
                    bce: Box::new(class(taxon)),
                };
                let axiom = horned_owl::model::EquivalentClasses(vec![
                    class(side("subject_id")),
                    CE::ObjectIntersectionOf(vec![class(side("object_id")), in_taxon]),
                ]);
                let mut axioms = vec![Component::EquivalentClasses(axiom).into()];
                // A subject the set gives no label has none to tell from its namesakes.
                if let (Some(label), false) = (label, side("subject_label").is_empty()) {
                    let literal = format!("{} ({label})", side("subject_label"));
                    let value = AnnotationValue::Literal(Literal::Simple { literal });
                    axioms.push(self.annotation(side("subject_id"), "http://purl.obolibrary.org/obo/IAO_0000589", value));
                }
                axioms
            }
        })
    }

    fn annotation(&self, subject: &str, property: &str, value: AnnotationValue<Str>) -> AnnotatedComponent<Str> {
        Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(self.build.iri(subject)),
            ann: Annotation { ann: Default::default(), ap: AnnotationProperty(self.build.iri(property)), av: value },
        })
        .into()
    }

    /// The axiom `text` is in the Manchester syntax, of the entities that are known.
    pub fn written(&self, text: &str) -> Result<Component<Str>> {
        crate::io::manchester_parse::parse_axiom(&self.build, text, self).map_err(|e| {
            let may_name = if e.starts_with("could not resolve") {
                ": an axiom names what the ontology declares, what the ruleset does with declare(), and the subject \
                 and object of a mapping"
            } else {
                ""
            };
            anyhow::anyhow!("axiom `{text}`: {e}{may_name}")
        })
    }

    fn iri(&self, name: &str) -> String {
        match name.strip_prefix('<').and_then(|n| n.strip_suffix('>')) {
            Some(iri) => iri.to_string(),
            None => self.prefixes.expand(name, &mut BTreeSet::new()),
        }
    }

    fn known(&self, of: impl Fn(&Entities) -> &HashSet<String>, name: &str) -> Option<String> {
        Some(self.iri(name)).filter(|iri| of(&self.known.borrow()).contains(iri))
    }
}

/// Add an entity of the kind `kind` names, as an imports closure, a `declare(…)` or a
/// mapping's `subject_type` says it. One of no kind is a class.
fn add(known: &mut Entities, kind: &str, iri: &str) {
    let names = match kind {
        "op" | "object_property" | "owl object property" => &mut known.object_properties,
        "dp" | "data_property" | "owl data property" => &mut known.data_properties,
        "ap" | "annotation_property" | "owl annotation property" => &mut known.annotation_properties,
        "ni" | "individual" | "owl named individual" => &mut known.individuals,
        "dt" | "datatype" | "rdfs datatype" => &mut known.datatypes,
        "rdfs literal" | "rdf property" | "composed entity expression" => return,
        _ => &mut known.classes,
    };
    if !names.contains(iri) {
        names.insert(iri.to_string());
    }
}

fn is_known(known: &Entities, iri: &str) -> bool {
    [
        &known.classes,
        &known.object_properties,
        &known.data_properties,
        &known.individuals,
        &known.datatypes,
        &known.annotation_properties,
    ]
    .iter()
    .any(|names| names.contains(iri))
}

impl crate::io::manchester_parse::Lookup for Axioms<'_> {
    fn class(&self, name: &str, _create: bool) -> Option<String> {
        const BUILTIN: [&str; 2] = ["http://www.w3.org/2002/07/owl#Thing", "http://www.w3.org/2002/07/owl#Nothing"];
        self.known(|known| &known.classes, name).or_else(|| Some(self.iri(name)).filter(|iri| BUILTIN.contains(&iri.as_str())))
    }
    fn object_property(&self, name: &str) -> Option<String> {
        self.known(|known| &known.object_properties, name)
    }
    fn data_property(&self, name: &str) -> Option<String> {
        self.known(|known| &known.data_properties, name)
    }
    fn datatype(&self, name: &str) -> Option<String> {
        let builtin = |iri: &String| {
            iri.starts_with("http://www.w3.org/2001/XMLSchema#") || iri == "http://www.w3.org/2000/01/rdf-schema#Literal"
        };
        self.known(|known| &known.datatypes, name).or_else(|| Some(self.iri(name)).filter(builtin))
    }
    fn individual(&self, name: &str) -> Option<String> {
        self.known(|known| &known.individuals, name)
    }
}

// ─────────────────────── the direct translation of a mapping ───────────────────

/// Predicates a mapping asserts as an annotation on its subject, whatever the
/// ontology in flight says of them.
const ANNOTATION_PREDICATES: &[&str] = &[
    "http://www.geneontology.org/formats/oboInOwl#hasDbXref",
    "http://www.w3.org/2000/01/rdf-schema#seeAlso",
    "http://www.w3.org/2004/02/skos/core#exactMatch",
    "http://www.w3.org/2004/02/skos/core#closeMatch",
    "http://www.w3.org/2004/02/skos/core#relatedMatch",
    "http://www.w3.org/2004/02/skos/core#narrowMatch",
    "http://www.w3.org/2004/02/skos/core#broadMatch",
    "https://w3id.org/semapv/vocab/crossSpeciesExactMatch",
    "https://w3id.org/semapv/vocab/crossSpeciesCloseMatch",
    "https://w3id.org/semapv/vocab/crossSpeciesNarrowMatch",
    "https://w3id.org/semapv/vocab/crossSpeciesBroadMatch",
];

/// The namespaces the slot properties are written in.
const SLOT_PROPERTY_PREFIXES: [(&str, &str); 6] = [
    ("sssom", "https://w3id.org/sssom/"),
    ("dcterms", "http://purl.org/dc/terms/"),
    ("pav", "http://purl.org/pav/"),
    ("prov", "http://www.w3.org/ns/prov#"),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
    ("owl", "http://www.w3.org/2002/07/owl#"),
];

/// The annotation property a slot is written with.
fn slot_property(slot: &str) -> String {
    let curie = super::slot_predicate(slot);
    match curie.split_once(':') {
        Some((p, local)) => match SLOT_PROPERTY_PREFIXES.iter().find(|(prefix, _)| *prefix == p) {
            Some((_, ns)) => format!("{ns}{local}"),
            None => curie,
        },
        None => curie,
    }
}

/// What a slot says as annotations: an entity is an IRI, a URI an `xsd:anyURI`, a number an
/// `xsd:double`, a date an `xsd:date`, and anything else a plain literal. A list gives one
/// for each of its items. `by_name` has the property be the slot's own name in SSSOM's
/// namespace, in place of the one the standard gives it.
fn annotations(of: Of, at: u8, value: &Value, by_name: bool) -> Vec<Annotation<Str>> {
    let build = horned_owl::model::Build::new();
    let slot = of.at(at);
    let property = if by_name { format!("https://w3id.org/sssom/{}", slot.name) } else { slot_property(slot.name) };
    let property = build.annotation_property(property);
    let literal = |literal: &str, datatype: &str| {
        let datatype_iri = build.iri(format!("http://www.w3.org/2001/XMLSchema#{datatype}"));
        AnnotationValue::Literal(Literal::Datatype { literal: literal.to_string(), datatype_iri })
    };
    let one = |text: &str| match slot.kind {
        Kind::Entity => AnnotationValue::IRI(build.iri(text)),
        // ODK 1.6 has the name of the kind as a text.
        Kind::EntityType if !Behaviour::SssomJavaOf1_6.is_reproduced() => AnnotationValue::IRI(build.iri(super::typed::entity_type_iri(text).unwrap_or(text))),
        Kind::Modifier => AnnotationValue::IRI(build.iri("https://w3id.org/sssom/NegatedPredicate")),
        Kind::Uri => literal(text, "anyURI"),
        Kind::Date => literal(text, "date"),
        Kind::Number(..) => literal(text, "double"),
        Kind::Text | Kind::Cardinality | Kind::EntityType => AnnotationValue::Literal(Literal::Simple { literal: text.to_string() }),
    };
    let values: Vec<AnnotationValue<Str>> = match value {
        Value::List(items) => items.iter().filter(|item| !item.is_empty()).map(|item| one(item)).collect(),
        Value::Text(text) if text.is_empty() => Vec::new(),
        value => vec![one(&value.spelled())],
    };
    values.into_iter().map(|av| Annotation { ann: Default::default(), ap: property.clone(), av }).collect()
}

/// A mapping as the axiom the standard says it is, annotated with the mapping's
/// metadata.
///
/// What kind of axiom follows from the predicate: what the mapping says its
/// `predicate_type` is; else `owl:equivalentClass`, `rdfs:subClassOf`, their two
/// counterparts for properties and the [`ANNOTATION_PREDICATES`]; else what the ontology in
/// flight has the predicate as. An annotation property asserts `predicate(subject,
/// object)`, and so does a predicate that is none of these; an object property between two
/// classes says `subject ⊑ predicate some object`.
fn direct_axiom(m: &Mapping, ontology: &InFlight, annots: &Annots) -> Option<AnnotatedComponent<Str>> {
    use crate::sig::kind;
    use horned_owl::model::{
        EquivalentDataProperties, EquivalentObjectProperties, ObjectPropertyExpression as OPE,
        SubAnnotationPropertyOf, SubDataPropertyOf, SubObjectPropertyExpression, SubObjectPropertyOf,
    };
    let build = horned_owl::model::Build::new();
    let field = |slot: &str| m.text(slot).filter(|v| !v.is_empty());
    let (subject, predicate, object) = (field("subject_id")?, field("predicate_id")?, field("object_id")?);
    let asserts = || {
        Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(build.iri(subject)),
            ann: Annotation {
                ann: Default::default(),
                ap: build.annotation_property(predicate),
                av: AnnotationValue::IRI(build.iri(object)),
            },
        })
    };
    let relates = || {
        Component::SubClassOf(SubClassOf {
            sub: CE::Class(build.class(subject)),
            sup: CE::ObjectSomeValuesFrom {
                ope: OPE::ObjectProperty(build.object_property(predicate)),
                bce: Box::new(CE::Class(build.class(object))),
            },
        })
    };
    // What a side is: what the mapping says, else what the ontology has it as.
    const PROPERTIES: [(&str, u8); 3] = [
        ("owl object property", kind::OBJECT_PROPERTY),
        ("owl annotation property", kind::ANNOTATION_PROPERTY),
        ("owl data property", kind::DATA_PROPERTY),
    ];
    let property = |slot: &str, iri: &str| match field(slot) {
        Some(stated) => PROPERTIES.iter().find(|(name, _)| *name == stated).map(|(_, kind)| *kind),
        None => PROPERTIES.iter().find(|(_, kind)| ontology.is(iri, *kind)).map(|(_, kind)| *kind),
    };
    let is_class = |slot: &str, iri: &str| match field(slot) {
        Some(stated) => matches!(stated, "owl class" | "rdfs class" | "rdfs resource"),
        None => ontology.is(iri, kind::CLASS),
    };
    // The kind of property both sides are, where they are one.
    let of_properties = || {
        let subject = property("subject_type", subject)?;
        (property("object_type", object) == Some(subject)).then_some(subject)
    };
    let object_property = |iri: &str| OPE::ObjectProperty(build.object_property(iri));
    let by_vocabulary = match predicate {
        "http://www.w3.org/2002/07/owl#equivalentClass" => {
            let classes = match Behaviour::DirectEquivalenceIsLost.is_reproduced() {
                true => vec![object],
                false => vec![subject, object],
            };
            Some(Component::EquivalentClasses(horned_owl::model::EquivalentClasses(
                classes.into_iter().map(|iri| CE::Class(build.class(iri))).collect(),
            )))
        }
        "http://www.w3.org/2000/01/rdf-schema#subClassOf" => Some(Component::SubClassOf(SubClassOf {
            sub: CE::Class(build.class(subject)),
            sup: CE::Class(build.class(object)),
        })),
        "http://www.w3.org/2002/07/owl#equivalentProperty" => match of_properties() {
            Some(kind::OBJECT_PROPERTY) => Some(Component::EquivalentObjectProperties(EquivalentObjectProperties(
                [subject, object].map(|iri| object_property(iri)).to_vec(),
            ))),
            Some(kind::DATA_PROPERTY) => Some(Component::EquivalentDataProperties(EquivalentDataProperties(
                [subject, object].map(|iri| build.data_property(iri)).to_vec(),
            ))),
            _ => None,
        },
        "http://www.w3.org/2000/01/rdf-schema#subPropertyOf" => match of_properties() {
            Some(kind::OBJECT_PROPERTY) => Some(Component::SubObjectPropertyOf(SubObjectPropertyOf {
                sub: SubObjectPropertyExpression::ObjectPropertyExpression(object_property(subject)),
                sup: object_property(object),
            })),
            Some(kind::DATA_PROPERTY) => Some(Component::SubDataPropertyOf(SubDataPropertyOf {
                sub: build.data_property(subject),
                sup: build.data_property(object),
            })),
            Some(kind::ANNOTATION_PROPERTY) => Some(Component::SubAnnotationPropertyOf(SubAnnotationPropertyOf {
                sub: build.annotation_property(subject),
                sup: build.annotation_property(object),
            })),
            _ => None,
        },
        iri if ANNOTATION_PREDICATES.contains(&iri) => Some(asserts()),
        _ => None,
    };
    let component = match (field("predicate_type"), by_vocabulary) {
        (Some("owl annotation property"), _) => asserts(),
        (Some("owl object property"), _) => relates(),
        (_, Some(axiom)) => axiom,
        _ if ontology.is(predicate, kind::ANNOTATION_PROPERTY) => asserts(),
        _ if ontology.is(predicate, kind::OBJECT_PROPERTY)
            && is_class("subject_type", subject)
            && is_class("object_type", object) =>
        {
            relates()
        }
        _ => asserts(),
    };
    let mut axiom = AnnotatedComponent::from(component);
    // A declaration is not a statement the mapping's metadata could be about.
    if !matches!(axiom.component, Component::DeclareClass(_)) {
        axiom.ann = annots.on(m);
    }
    Some(axiom)
}

/// Annotate an ontology with what a mapping set says of itself, and give it the set's
/// identifier for its IRI.
pub fn describe_as(set: &Set, model: &mut Model) {
    if Behaviour::SetIsNotDescribed.is_reproduced() {
        return;
    }
    for (at, value) in set.slots.iter().filter(|(at, _)| Of::Set.at(*at).name != "mapping_set_id") {
        for annotation in annotations(Of::Set, at, value, false) {
            model.ont.insert(Component::OntologyAnnotation(horned_owl::model::OntologyAnnotation(annotation)));
        }
    }
    if let Some(id) = set.text("mapping_set_id") {
        let iri = Some(horned_owl::model::Build::new().iri(id));
        model.ont.insert(Component::OntologyID(horned_owl::model::OntologyID { iri, viri: None }));
    }
}
