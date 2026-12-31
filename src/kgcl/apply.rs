//! What a change does to an ontology.
//!
//! All the changes of a set are worked out against the ontology as it was before any of
//! them, but for the nodes that ones before in the set create, and are made afterwards
//! ([`crate::changes::make`]). One that cannot be made is rejected, with the reason, and
//! changes nothing.

use std::collections::{BTreeSet, HashMap, HashSet};

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationProperty, AnnotationSubject, AnnotationValue,
    Class, ClassExpression, Component, DeclareAnnotationProperty, DeclareClass, DeclareNamedIndividual,
    DeclareObjectProperty, Literal, NamedIndividual, ObjectProperty, ObjectPropertyExpression, RcStr, SubClassOf, IRI,
};

use super::deprecate::Profile;
use super::{Change, NodeKind, Text, Way, What};
use crate::changes::{in_place_of, Change as Edit};
use crate::cmd::reason::ReasonerKind;
use crate::emulation::Behaviour;
use crate::model::{Model, OWL_DEPRECATED};
use crate::sig::{described, kind, typed_signature};

type Axiom = AnnotatedComponent<RcStr>;

pub(crate) const SUBCLASS_OF: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const DEFINITION: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const IN_SUBSET: &str = "http://www.geneontology.org/formats/oboInOwl#inSubset";
const EXACT: &str = "http://www.geneontology.org/formats/oboInOwl#hasExactSynonym";
const NARROW: &str = "http://www.geneontology.org/formats/oboInOwl#hasNarrowSynonym";
const BROAD: &str = "http://www.geneontology.org/formats/oboInOwl#hasBroadSynonym";
const RELATED: &str = "http://www.geneontology.org/formats/oboInOwl#hasRelatedSynonym";
const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
const XSD_ANY_URI: &str = "http://www.w3.org/2001/XMLSchema#anyURI";
const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";

/// An ontology that changes are worked out for.
pub(crate) struct Patcher<'m> {
    model: &'m Model,
    /// What the ontology itself says of each IRI in annotations.
    assertions: HashMap<&'m str, Vec<&'m Axiom>>,
    /// How many annotation assertions the ontology has.
    assertions_total: usize,
    /// The kinds of entity each IRI is, in the ontology.
    kinds: HashMap<String, u8>,
    /// Those of what its imports have. A change may name one of these, though what the
    /// imports say of it is not the ontology's to change.
    imported: HashMap<String, u8>,
    /// The kinds of the nodes that changes have created.
    created: HashMap<String, u8>,
    profile: Profile,
    reasoner: ReasonerKind,
    /// The classes right above each, once they have been asked for.
    above: Option<Result<HashMap<String, Vec<String>>, String>>,
    /// The changes that cannot be made, each with the reason.
    pub rejected: Vec<(Change, String)>,
}

/// What an edge is between.
enum Edge {
    Subclass,
    Restriction,
    Annotation,
}

/// Why a change cannot be made: each thing that is against it.
type Refused = Vec<String>;
type Made = Result<Vec<Edit>, Refused>;

impl<'m> Patcher<'m> {
    pub(crate) fn new(model: &'m Model, profile: Profile, reasoner: ReasonerKind) -> Patcher<'m> {
        let mut assertions: HashMap<&str, Vec<&Axiom>> = HashMap::new();
        let mut assertions_total = 0;
        let mut kinds: HashMap<String, u8> = HashMap::new();
        for ac in own(model) {
            if let Component::AnnotationAssertion(ax) = &ac.component {
                assertions_total += 1;
                if let AnnotationSubject::IRI(subject) = &ax.subject {
                    assertions.entry(subject.as_ref()).or_default().push(ac);
                }
            }
            for (kind, iri) in typed_signature(&ac.component) {
                *kinds.entry(iri).or_default() |= kind;
            }
            for property in annotation_properties(&ac.ann) {
                *kinds.entry(property).or_default() |= kind::ANNOTATION_PROPERTY;
            }
        }
        let mut imported: HashMap<String, u8> = HashMap::new();
        if !Behaviour::ChangesNameOwnTermsAlone.is_reproduced() {
            let apart = model.imports_apart.iter().flat_map(|apart| &apart.components);
            for ac in model.ont.iter().filter(|ac| model.imported_components.contains(ac)).chain(apart) {
                for (kind, iri) in typed_signature(&ac.component) {
                    *imported.entry(iri).or_default() |= kind;
                }
            }
        }
        let (created, above, rejected) = Default::default();
        Patcher { model, assertions, assertions_total, kinds, imported, created, profile, reasoner, above, rejected }
    }

    /// The edits that make `change`. It is rejected where there is no making it.
    pub(crate) fn edits(&mut self, change: &Change) -> Vec<Edit> {
        match self.made(change) {
            Ok(edits) => edits,
            Err(reasons) => {
                self.rejected.extend(reasons.into_iter().map(|reason| (change.clone(), reason)));
                Vec::new()
            }
        }
    }

    fn made(&mut self, change: &Change) -> Made {
        match &change.what {
            What::Rename { node } => {
                self.exists(node)?;
                let found = self.matching(LABEL, node, change);
                let old = change.old.value.as_deref().unwrap_or_default();
                self.reworded(node, &found, change).ok_or_else(|| vec![format!("Label \"{old}\" not found on <{node}>")])
            }
            What::NewLabel { node } => self.new_text(node, LABEL, change),
            What::NewDefinition { node } => self.new_text(node, DEFINITION, change),
            What::NewSynonym { node, qualifier } => {
                let property = match qualifier.as_deref() {
                    Some("narrow") => NARROW,
                    Some("broad") => BROAD,
                    Some("related") => RELATED,
                    _ => EXACT,
                };
                self.new_text(node, property, change)
            }
            What::RemoveSynonym { node } => {
                self.exists(node)?;
                match self.synonyms(node, change) {
                    found if found.is_empty() => Err(no_synonym(node, change)),
                    found => Ok(removed(&found)),
                }
            }
            What::ChangeSynonym { node } => {
                self.exists(node)?;
                self.reworded(node, &self.synonyms(node, change), change).ok_or_else(|| no_synonym(node, change))
            }
            What::RemoveDefinition { node } => {
                self.exists(node)?;
                match self.matching(DEFINITION, node, change) {
                    found if found.is_empty() => Err(vec![format!("Definition not found on <{node}>")]),
                    found => Ok(removed(&found)),
                }
            }
            What::ChangeDefinition { node } => {
                self.exists(node)?;
                let found = self.matching(DEFINITION, node, change);
                self.reworded(node, &found, change).ok_or_else(|| vec![format!("Definition not found on <{node}>")])
            }
            What::ChangeAnnotation { node, property } => {
                self.is(node, kind::CLASS, "Class")?;
                self.is(property, kind::ANNOTATION_PROPERTY, "Property")?;
                let found = self.matching(property, node, change);
                self.reworded(node, &found, change).ok_or_else(|| {
                    vec![format!("Expected annotation value not found for property <{property}> on node <{node}>")]
                })
            }
            What::Obsolete { node, replacement, alternatives } => {
                self.is_its_own(node)?;
                Ok(self.obsoleted(node, replacement.as_deref(), alternatives))
            }
            What::Unobsolete { node } => Ok(self.revived(node)),
            What::Delete { node } if !self.has(node, kind::CLASS) => Ok(Vec::new()),
            What::Delete { node } => {
                let stays = Behaviour::DeletedTermsStayAsValues.is_reproduced();
                let goes = |ac: &&Axiom| refers_to(ac, node) || !stays && has_for_value(ac, node);
                Ok(self.model.ont.iter().filter(goes).map(|ac| Edit::Remove(ac.clone())).collect())
            }
            What::Create { kind, node } => self.create(*kind, node, change),
            What::AddToSubset { node, subset } => {
                self.exists(node)?;
                Ok(vec![Edit::Add(self.asserted(node, IN_SUBSET, self.iri_value(subset), BTreeSet::new()))])
            }
            What::RemoveFromSubset { node, subset } => {
                if !self.kinds.contains_key(node) {
                    return Err(vec![format!("Node <{node}> not found in signature")]);
                }
                match self.links(node, subset, Some(IN_SUBSET)) {
                    found if found.is_empty() => Err(vec![format!("Node <{node}> not found in subset <{subset}>")]),
                    found => Ok(removed(&found)),
                }
            }
            What::NewEdge { subject, predicate, object } => {
                self.is_class(subject)?;
                let edge = self.edge(predicate)?;
                if !matches!(edge, Edge::Annotation) && !Behaviour::EdgesGoToUnknownClasses.is_reproduced() {
                    self.is_class(object)?;
                }
                Ok(vec![Edit::Add(self.edge_axiom(&edge, subject, predicate, object, BTreeSet::new()))])
            }
            What::DeleteEdge { subject, predicate, object } => {
                self.are_classes([subject, object])?;
                match self.edges(subject, object, predicate.as_deref()) {
                    found if found.is_empty() => Err(no_edge(subject, object)),
                    found => Ok(removed(&found)),
                }
            }
            What::ChangePredicate { subject, object, old, new } => {
                self.are_classes([subject, object])?;
                let found = self.edges(subject, object, Some(old));
                if found.is_empty() {
                    return Err(vec![format!("No <{old}> edge found between <{subject}> and <{object}>")]);
                }
                let edge = self.edge(new)?;
                let changed = |ac: &Axiom| Edit::Add(self.edge_axiom(&edge, subject, new, object, ac.ann.clone()));
                Ok(found.iter().flat_map(|ac| [Edit::Remove((*ac).clone()), changed(ac)]).collect())
            }
            What::Move { way, subject, old, new } => {
                self.are_classes([subject, old, new])?;
                let found = self.edges(subject, old, None);
                let mut against = if found.is_empty() { no_edge(subject, old) } else { Vec::new() };
                against.extend(match way {
                    Way::Any => None,
                    Way::Deeper => self.is_above(old, new).err(),
                    Way::Shallower => self.is_above(new, old).err(),
                });
                if !against.is_empty() {
                    return Err(against);
                }
                let moved = |ac: &Axiom| match &ac.component {
                    Component::AnnotationAssertion(ax) => {
                        self.asserted(subject, ax.ann.ap.0.as_ref(), self.iri_value(new), ac.ann.clone())
                    }
                    Component::SubClassOf(ax) => {
                        let mut moved = in_place_of(ac, kind::CLASS, old, new, &self.model.build);
                        if let Component::SubClassOf(to) = &mut moved.component {
                            to.sub = ax.sub.clone();
                        }
                        moved
                    }
                    _ => ac.clone(),
                };
                let added: Vec<Edit> = found.iter().map(|ac| Edit::Add(moved(ac))).collect();
                Ok(removed(&found).into_iter().chain(added).collect())
            }
            What::Other { name } => Err(vec![format!("Change type not implemented: {name}")]),
        }
    }

    fn has(&self, iri: &str, kind: u8) -> bool {
        self.kinds.get(iri).is_some_and(|kinds| kinds & kind != 0)
    }

    fn has_created(&self, iri: &str, kind: u8) -> bool {
        self.created.get(iri).is_some_and(|kinds| kinds & kind != 0)
    }

    /// Whether a change may name `iri` as a `kind`: the ontology, an import or a change ahead
    /// of it has one.
    fn knows(&self, iri: &str, kind: u8) -> bool {
        self.has(iri, kind) || self.has_created(iri, kind) || self.imported.get(iri).is_some_and(|kinds| kinds & kind != 0)
    }

    fn exists(&self, node: &str) -> Result<(), Refused> {
        if self.imported.contains_key(node) { Ok(()) } else { self.is_its_own(node) }
    }

    fn is_its_own(&self, node: &str) -> Result<(), Refused> {
        match self.kinds.contains_key(node) || self.created.contains_key(node) {
            true => Ok(()),
            false => Err(vec![format!("Node <{node}> not found in signature")]),
        }
    }

    fn is(&self, iri: &str, kind: u8, called: &str) -> Result<(), Refused> {
        match self.has(iri, kind) || self.imported.get(iri).is_some_and(|kinds| kinds & kind != 0) {
            true => Ok(()),
            false => Err(vec![format!("{called} <{iri}> not found in signature")]),
        }
    }

    fn is_class(&self, iri: &str) -> Result<(), Refused> {
        match self.knows(iri, kind::CLASS) {
            true => Ok(()),
            false => Err(vec![format!("Class <{iri}> not found in signature")]),
        }
    }

    fn are_classes<const N: usize>(&self, iris: [&String; N]) -> Result<(), Refused> {
        let against: Vec<String> = iris.into_iter().filter_map(|iri| self.is_class(iri).err()).flatten().collect();
        if against.is_empty() { Ok(()) } else { Err(against) }
    }

    /// The annotations of `node` under `property` that have the text `change` takes away.
    fn matching(&self, property: &str, node: &str, change: &Change) -> Vec<&'m Axiom> {
        let takes_away = matches!(change.what, What::RemoveDefinition { .. } | What::RemoveSynonym { .. });
        self.with_text(property, node, &change.old, change.new.lang.as_deref(), takes_away)
    }

    fn synonyms(&self, node: &str, change: &Change) -> Vec<&'m Axiom> {
        [EXACT, NARROW, BROAD, RELATED].iter().flat_map(|property| self.matching(property, node, change)).collect()
    }

    /// The annotations of `node` under `property` that have `text`, or any text where it
    /// says none.
    ///
    /// One in a language is meant where `text` says that language or none, and where the text
    /// to come (`to_be`) is in that language or says none. One in no language is meant where
    /// `text` says none either, and where, if the text to come is in a language, there is
    /// none in that. Of several in no language, a change that takes them away means every one,
    /// and any other the last the node has.
    fn with_text(&self, property: &str, node: &str, text: &Text, to_be: Option<&str>, takes_away: bool) -> Vec<&'m Axiom> {
        let mut found = Vec::new();
        let mut in_no_language = Vec::new();
        for ac in self.assertions_of(node) {
            let Component::AnnotationAssertion(ax) = &ac.component else { continue };
            let AnnotationValue::Literal(literal) = &ax.ann.av else { continue };
            if ax.ann.ap.0.as_ref() != property || text.value.as_ref().is_some_and(|text| text != literal.literal()) {
                continue;
            }
            match lang_of(literal) {
                "" => in_no_language.push((ac, literal)),
                lang => {
                    let wanted = |tag: Option<&str>| tag.is_none_or(|tag| tag == lang);
                    if wanted(text.lang.as_deref()) && wanted(to_be) {
                        found.push(ac);
                    }
                }
            }
        }
        let every = to_be.is_none() && takes_away && !Behaviour::OneOfSeveralIsRemoved.is_reproduced();
        let of_no_language_alone = found.is_empty();
        let from = if every { 0 } else { in_no_language.len().saturating_sub(1) };
        for (ac, literal) in in_no_language.split_off(from) {
            let typed = text.datatype.as_deref().is_none_or(|datatype| datatype == datatype_of(self.model, literal));
            if text.lang.is_none() && (to_be.is_none() || of_no_language_alone) && typed {
                found.push(ac);
            }
        }
        found
    }

    /// What the ontology says of `node` in annotations, in the order it holds them.
    fn assertions_of(&self, node: &str) -> Vec<&'m Axiom> {
        let found = self.assertions.get(node).cloned().unwrap_or_default();
        in_the_order_held(self.model, node, found, self.assertions_total)
    }

    /// The edits that put the new text of `change` in each of `found`, annotations of `node`,
    /// or `None` where there is none. An annotation keeps its own annotations.
    fn reworded(&self, node: &str, found: &[&Axiom], change: &Change) -> Option<Vec<Edit>> {
        if found.is_empty() {
            return None;
        }
        let edits = found.iter().filter_map(|ac| {
            let Component::AnnotationAssertion(ax) = &ac.component else { return None };
            let AnnotationValue::Literal(old) = &ax.ann.av else { return None };
            let new = AnnotationValue::Literal(self.literal(&change.new, Some(lang_of(old))));
            let reworded = self.asserted(node, ax.ann.ap.0.as_ref(), new, ac.ann.clone());
            Some([Edit::Remove((*ac).clone()), Edit::Add(reworded)])
        });
        Some(edits.flatten().collect())
    }

    /// A text the node is to have under `property`, unless it has it.
    fn new_text(&self, node: &str, property: &str, change: &Change) -> Made {
        self.exists(node)?;
        if !self.with_text(property, node, &change.new, change.new.lang.as_deref(), false).is_empty() {
            return Ok(Vec::new());
        }
        let text = AnnotationValue::Literal(self.literal(&change.new, None));
        Ok(vec![Edit::Add(self.asserted(node, property, text, BTreeSet::new()))])
    }

    /// `text` as a literal: in its language, or of its datatype, else in the language of the
    /// text it replaces.
    fn literal(&self, text: &Text, replaced: Option<&str>) -> Literal<RcStr> {
        let build = &self.model.build;
        let literal = text.value.clone().unwrap_or_default();
        let in_language = |literal: String, lang: &str| match lang {
            "" => Literal::Simple { literal },
            lang => Literal::Language { literal, lang: lang.to_string() },
        };
        let made = match (&text.lang, &text.datatype, replaced) {
            (Some(lang), _, _) => in_language(literal, lang),
            (None, Some(datatype), _) => Literal::Datatype { literal, datatype_iri: build.iri(datatype.as_str()) },
            (None, None, Some(lang)) => in_language(literal, lang),
            (None, None, None) => return crate::strings::stated(build, &literal),
        };
        crate::model::literal_as_made(made)
    }

    fn iri_value(&self, iri: &str) -> AnnotationValue<RcStr> {
        AnnotationValue::IRI(self.model.build.iri(iri))
    }

    fn asserted(
        &self,
        subject: &str,
        property: &str,
        av: AnnotationValue<RcStr>,
        ann: BTreeSet<Annotation<RcStr>>,
    ) -> Axiom {
        assertion(self.model, subject, property, av, ann)
    }

    fn create(&mut self, kind: NodeKind, node: &str, change: &Change) -> Made {
        let iri: IRI<RcStr> = self.model.build.iri(node);
        let (of, called, declared): (u8, &str, Component<RcStr>) = match kind {
            NodeKind::Class => (kind::CLASS, "Class", DeclareClass(Class(iri)).into()),
            NodeKind::Relation => {
                (kind::OBJECT_PROPERTY, "Object property", DeclareObjectProperty(ObjectProperty(iri)).into())
            }
            NodeKind::Instance => {
                (kind::NAMED_INDIVIDUAL, "Invididual", DeclareNamedIndividual(NamedIndividual(iri)).into())
            }
            NodeKind::AnnotationProperty => (
                kind::ANNOTATION_PROPERTY,
                "Annotation property",
                DeclareAnnotationProperty(AnnotationProperty(iri)).into(),
            ),
        };
        if self.has(node, of) {
            return Err(vec![format!("{called} <{node}> already exists")]);
        }
        *self.created.entry(node.to_string()).or_default() |= of;
        let label = AnnotationValue::Literal(self.literal(&change.new, None));
        Ok(vec![Edit::Add(declared.into()), Edit::Add(self.asserted(node, LABEL, label, BTreeSet::new()))])
    }

    /// What an edge under `predicate` is.
    fn edge(&self, predicate: &str) -> Result<Edge, Refused> {
        let is = |kind| self.knows(predicate, kind);
        match predicate {
            SUBCLASS_OF => Ok(Edge::Subclass),
            _ if is(kind::OBJECT_PROPERTY) => Ok(Edge::Restriction),
            _ if is(kind::ANNOTATION_PROPERTY) => Ok(Edge::Annotation),
            _ => Err(vec![format!("Edge predicate <{predicate}> not found")]),
        }
    }

    fn edge_axiom(
        &self,
        edge: &Edge,
        subject: &str,
        predicate: &str,
        object: &str,
        ann: BTreeSet<Annotation<RcStr>>,
    ) -> Axiom {
        let build = &self.model.build;
        let class = |iri: &str| ClassExpression::Class(Class(build.iri(iri)));
        let sup = match edge {
            Edge::Subclass => class(object),
            Edge::Restriction => ClassExpression::ObjectSomeValuesFrom {
                ope: ObjectPropertyExpression::ObjectProperty(ObjectProperty(build.iri(predicate))),
                bce: Box::new(class(object)),
            },
            Edge::Annotation => return self.asserted(subject, predicate, self.iri_value(object), ann),
        };
        AnnotatedComponent { component: SubClassOf { sup, sub: class(subject) }.into(), ann }
    }

    /// The edges between two classes, under `predicate` or under any: what the first is said
    /// to be a subclass of, where the second is the one class in it, and the annotations of
    /// the first whose value is the second.
    fn edges(&self, subject: &str, object: &str, predicate: Option<&str>) -> Vec<&'m Axiom> {
        let is_edge = |ac: &&Axiom| {
            let Component::SubClassOf(ax) = &ac.component else { return false };
            if !matches!(&ax.sub, ClassExpression::Class(c) if c.0.as_ref() == subject) {
                return false;
            }
            let entities: HashSet<(u8, String)> = typed_signature(&ac_of(&ax.sup)).into_iter().collect();
            let mut classes = entities.iter().filter(|(kind, _)| *kind == kind::CLASS).map(|(_, iri)| iri);
            if classes.next().map(String::as_str) != Some(object) || classes.next().is_some() {
                return false;
            }
            match predicate {
                None => true,
                Some(SUBCLASS_OF) => matches!(ax.sup, ClassExpression::Class(_)),
                Some(predicate) => entities.contains(&(kind::OBJECT_PROPERTY, predicate.to_string())),
            }
        };
        let mut found: Vec<&Axiom> = self.model.ont.iter().filter(is_edge).collect();
        found.extend(self.links(subject, object, predicate));
        found
    }

    /// The annotations of `node` whose value is the IRI `to`, under `property` or any.
    fn links(&self, node: &str, to: &str, property: Option<&str>) -> Vec<&'m Axiom> {
        let is_link = |ac: &&&Axiom| match &ac.component {
            Component::AnnotationAssertion(ax) => {
                matches!(&ax.ann.av, AnnotationValue::IRI(iri) if iri.as_ref() == to)
                    && property.is_none_or(|property| ax.ann.ap.0.as_ref() == property)
            }
            _ => false,
        };
        self.assertions.get(node).into_iter().flatten().filter(is_link).copied().collect()
    }

    /// That the reasoner has `ancestor` above `base`.
    fn is_above(&mut self, ancestor: &str, base: &str) -> Result<(), String> {
        if ancestor == OWL_THING && base != OWL_THING {
            return Ok(());
        }
        let (model, reasoner) = (self.model, self.reasoner);
        let above = self.above.get_or_insert_with(|| {
            let pairs = match reasoner {
                ReasonerKind::Whelk => crate::reason::WhelkClassification::classify(model).map(|c| c.all_subsumptions()),
                _ => crate::cmd::reason::direct_superclass_nodes(model, reasoner, reasoner.datatypes(false), false),
            };
            let mut above: HashMap<String, Vec<String>> = HashMap::new();
            for (class, parent) in pairs.map_err(|e| format!("{e:#}"))? {
                above.entry(class).or_default().push(parent);
            }
            Ok(above)
        });
        let above = above
            .as_ref()
            .map_err(|e| format!("Cannot check whether <{ancestor}> is an ancestor of <{base}>: {e}"))?;
        let (mut seen, mut next) = (HashSet::new(), vec![base]);
        while let Some(class) = next.pop() {
            for parent in above.get(class).into_iter().flatten() {
                if parent == ancestor {
                    return Ok(());
                }
                if seen.insert(parent.as_str()) {
                    next.push(parent);
                }
            }
        }
        Err(format!("<{ancestor}> is not an ancestor of <{base}>"))
    }

    fn revived(&self, node: &str) -> Vec<Edit> {
        if !self.has(node, kind::CLASS) {
            return Vec::new();
        }
        let mut edits = Vec::new();
        for ac in self.assertions_of(node) {
            let Component::AnnotationAssertion(ax) = &ac.component else { continue };
            let property = ax.ann.ap.0.as_ref();
            if property == OWL_DEPRECATED && crate::model::asserts_deprecated(&ax.ann.av) {
                edits.push(Edit::Remove(ac.clone()));
            }
            if let (LABEL, AnnotationValue::Literal(label)) = (property, &ax.ann.av) {
                if let Some(value) = label.literal().strip_prefix("obsolete ") {
                    let text = Text { value: Some(value.to_string()), ..Text::default() };
                    let value = self.literal(&text, Some(lang_of(label)));
                    edits.push(Edit::Remove(ac.clone()));
                    edits.push(Edit::Add(self.asserted(node, LABEL, AnnotationValue::Literal(value), ac.ann.clone())));
                }
            }
        }
        edits
    }

    fn obsoleted(&self, node: &str, replacement: Option<&str>, alternatives: &[String]) -> Vec<Edit> {
        let profile = &self.profile;
        let (mut removed, mut added) = (Vec::new(), Vec::new());
        self.annotations_of_an_obsolete(node, &mut removed, &mut added);

        let yes = Literal::Datatype { literal: "true".to_string(), datatype_iri: self.model.build.iri(XSD_BOOLEAN) };
        added.push(self.asserted(node, OWL_DEPRECATED, AnnotationValue::Literal(yes), BTreeSet::new()));
        let said = match (replacement, &profile.replaced_by, &profile.consider) {
            (Some(replacement), Some(property), _) => vec![(property, replacement)],
            (_, _, Some(property)) => alternatives.iter().map(|iri| (property, iri.as_str())).collect(),
            _ => Vec::new(),
        };
        added.extend(said.iter().map(|(property, iri)| self.asserted(node, property, self.iri_value(iri), BTreeSet::new())));

        let mut added: Vec<Edit> = added.into_iter().map(Edit::Add).collect();
        let class = (kind::CLASS, node.to_string());
        let defines = |ac: &Axiom| described(&ac.component).is_some_and(|about| about.contains(&class));
        if profile.undefine {
            removed.extend(self.model.ont.iter().filter(|ac| defines(ac)));
        }
        if profile.rewire {
            let gone: HashSet<&Axiom> = removed.iter().copied().collect();
            let refer = self.model.ont.iter().filter(|ac| refers_to(ac, node) && !gone.contains(ac) && !defines(ac));
            match replacement.filter(|_| profile.replaced_by.is_some()) {
                Some(replacement) => {
                    for ac in refer.filter(|ac| is_of_classes(&ac.component)) {
                        removed.push(ac);
                        let is = in_place_of(ac, kind::CLASS, node, replacement, &self.model.build);
                        added.push(Edit::Become { was: ac.clone(), is });
                    }
                }
                // Which of several is meant is for a person to say.
                None if !alternatives.is_empty() && profile.consider.is_some() => {}
                None => removed.extend(refer.filter(|ac| {
                    !crate::cmd::select::is_declaration(&ac.component) && !matches!(ac.component, Component::AnnotationAssertion(_))
                })),
            }
        }
        removed.into_iter().map(|ac| Edit::Remove(ac.clone())).chain(added).collect()
    }

    /// What becomes of the annotations of a node that is obsoleted: those the profile keeps
    /// have its prefix before them, and others go.
    fn annotations_of_an_obsolete(&self, node: &str, removed: &mut Vec<&'m Axiom>, added: &mut Vec<Axiom>) {
        // By the property, those in a language that is not the profile's, and whether one of
        // them is needed for want of any other.
        let mut in_others: HashMap<&str, (Vec<&'m Axiom>, bool)> = HashMap::new();
        for ac in self.assertions_of(node) {
            let Component::AnnotationAssertion(ax) = &ac.component else { continue };
            let property = ax.ann.ap.0.as_ref();
            let kept = self.profile.kept.iter().rev().find(|(kept, _)| kept == property);
            let (Some((_, prefix)), AnnotationValue::Literal(literal)) = (kept, &ax.ann.av) else {
                if self.profile.strip {
                    removed.push(ac);
                }
                continue;
            };
            let Some(prefix) = prefix else { continue };
            let lang = lang_of(literal);
            let of_property = in_others.entry(property).or_insert_with(|| (Vec::new(), true));
            if self.profile.only.as_ref().is_some_and(|only| !lang.is_empty() && !lang.starts_with(only.as_str())) {
                of_property.0.push(ac);
                continue;
            }
            of_property.1 = false;
            let text = Text { value: Some(format!("{prefix}{}", literal.literal())), ..Text::default() };
            let value = AnnotationValue::Literal(self.literal(&text, Some(lang)));
            removed.push(ac);
            added.push(self.asserted(node, property, value, ac.ann.clone()));
        }
        removed.extend(in_others.into_values().filter(|(_, needed)| !needed).flat_map(|(others, _)| others));
    }
}

/// The assertions about `node`, all of them, in the order `model` holds them, which has
/// `total` in all.
pub(crate) fn in_the_order_held<'m>(
    model: &Model,
    node: &str,
    mut found: Vec<&'m Axiom>,
    total: usize,
) -> Vec<&'m Axiom> {
    if found.len() < 2 {
        return found;
    }
    let order = model.natural_order();
    found.sort();
    let hash = |ac: &&Axiom| match &ac.component {
        Component::AnnotationAssertion(ax) => {
            crate::owlapi_hash::annotation_assertion_hash(node, ax.ann.ap.0.as_ref(), &ax.ann.av, &ac.ann, order)
        }
        _ => 0,
    };
    let hashes: Vec<i32> = found.iter().map(hash).collect();
    let order = crate::owlapi_hash::subject_assertion_order(&hashes, found.len(), total);
    order.into_iter().map(|at| found[at]).collect()
}

/// The axioms the ontology itself states.
pub(crate) fn own(model: &Model) -> impl Iterator<Item = &Axiom> {
    model.ont.iter().filter(|ac| !model.imported_components.contains(ac))
}

pub(crate) fn assertion(
    model: &Model,
    subject: &str,
    property: &str,
    av: AnnotationValue<RcStr>,
    ann: BTreeSet<Annotation<RcStr>>,
) -> Axiom {
    let build = &model.build;
    let said = Annotation { ap: AnnotationProperty(build.iri(property)), av, ann: BTreeSet::new() };
    let subject = AnnotationSubject::IRI(build.iri(subject));
    AnnotatedComponent { component: AnnotationAssertion { subject, ann: said }.into(), ann }
}

/// Every IRI an entity of the ontology or its imports has.
pub(crate) fn names(model: &Model) -> HashSet<String> {
    names_of(model.ont.iter())
}

/// Every IRI an entity of `axioms` has.
pub(crate) fn names_of<'a>(axioms: impl Iterator<Item = &'a Axiom>) -> HashSet<String> {
    axioms.flat_map(|ac| typed_signature(&ac.component)).map(|(_, iri)| iri).collect()
}

fn removed(axioms: &[&Axiom]) -> Vec<Edit> {
    axioms.iter().map(|ac| Edit::Remove((*ac).clone())).collect()
}

fn no_synonym(node: &str, change: &Change) -> Refused {
    vec![format!("Synonym \"{}\" not found on <{node}>", change.old.value.as_deref().unwrap_or_default())]
}

fn no_edge(subject: &str, object: &str) -> Refused {
    vec![format!("No edge found between <{subject}> and <{object}>")]
}

/// A class expression as something with a signature.
fn ac_of(ce: &ClassExpression<RcStr>) -> Component<RcStr> {
    horned_owl::model::DisjointClasses(vec![ce.clone()]).into()
}

fn annotation_properties(annotations: &BTreeSet<Annotation<RcStr>>) -> Vec<String> {
    let mut found = Vec::new();
    for annotation in annotations {
        found.push(annotation.ap.0.to_string());
        found.extend(annotation_properties(&annotation.ann));
    }
    found
}

/// The language a literal is in, or nothing.
pub(crate) fn lang_of(literal: &Literal<RcStr>) -> &str {
    match literal {
        Literal::Language { lang, .. } => lang,
        _ => "",
    }
}

/// The datatype a literal without a language has in `model`.
fn datatype_of<'a>(model: &Model, literal: &'a Literal<RcStr>) -> &'a str {
    match literal {
        Literal::Datatype { datatype_iri, .. } => datatype_iri.as_ref(),
        _ if model.plain_literals_typed => "http://www.w3.org/2001/XMLSchema#string",
        _ => "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral",
    }
}

/// Whether an axiom says how classes stand to each other.
fn is_of_classes(component: &Component<RcStr>) -> bool {
    matches!(
        component,
        Component::SubClassOf(_)
            | Component::EquivalentClasses(_)
            | Component::DisjointClasses(_)
            | Component::DisjointUnion(_)
    )
}

/// Whether an axiom is an annotation whose value is the IRI.
fn has_for_value(ac: &Axiom, iri: &str) -> bool {
    matches!(&ac.component, Component::AnnotationAssertion(ax)
        if matches!(&ax.ann.av, AnnotationValue::IRI(value) if value.as_ref() == iri))
}

/// Whether an axiom has an entity of the IRI in it, or the IRI itself as what an annotation is
/// about, or as a text of the kind an IRI is.
fn refers_to(ac: &Axiom, iri: &str) -> bool {
    let is_uri = |literal: &Literal<RcStr>| {
        matches!(literal, Literal::Datatype { literal, datatype_iri }
            if literal == iri && datatype_iri.as_ref() == XSD_ANY_URI)
    };
    let named = match &ac.component {
        Component::AnnotationAssertion(ax) => {
            matches!(&ax.subject, AnnotationSubject::IRI(subject) if subject.as_ref() == iri)
                || matches!(&ax.ann.av, AnnotationValue::Literal(literal) if is_uri(literal))
        }
        Component::DataPropertyAssertion(ax) => is_uri(&ax.to),
        _ => false,
    };
    named
        || typed_signature(&ac.component).iter().any(|(_, entity)| entity == iri)
        || annotation_properties(&ac.ann).iter().any(|property| property == iri)
}
