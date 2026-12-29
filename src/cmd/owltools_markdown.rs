//! `owltools --ontology-to-markdown [-l LEVEL] DIR`: a page of Markdown for every
//! class, object property and annotation property of an ontology, and an index.
//!
//! A page is called by what stands after the last `/` of the entity's IRI
//! (`RO_0002131.md`, `oboInOwl-hasDbXref.md`) and names every other entity by a link
//! to its page. `LEVEL` says how deep the pages lie under `DIR`: at 0 all in it, at 1
//! in a folder for each ID space, and at 2, the level of a run that names none, in a
//! folder below that for the last two characters of the ID.
//!
//! An axiom or expression with a form of its own is written with links ([`Pages::axiom`],
//! [`Pages::class`]); any other stands in functional syntax ([`functional`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use anyhow::{bail, Context, Result};
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationSubject, AnnotationValue, Class, ClassExpression as CE, Component,
    Individual, Literal, ObjectPropertyExpression as OPE, SubObjectPropertyExpression as SOPE,
};
use horned_owl::visitor::mutable::{VisitMut, WalkMut};

use crate::io::natural_order::NaturalOrder;
use crate::model::{Model, Str};
use crate::owlapi_hash::{
    annotation_assertion_hash, any_axiom_hash, entity_hash, hashset_order, hashset_order_of, iri_cmp, iri_hash,
    ope_hash, subject_assertion_order,
};
use crate::sig::kind;

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const RDFS_COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";
const IAO_DEFINITION: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const OIO: &str = "http://www.geneontology.org/formats/oboInOwl#";
const DEPICTS: &str = "http://xmlns.com/foaf/0.1/depicts";

/// The number of axioms a page's usage lists without a line that says there are more.
const MAX_REFERENCING_AXIOMS: usize = 1000;

/// Write the pages of `model` and of nothing it imports to `dir`.
pub(crate) fn write(model: &Model, dir: &Path, level: i32) -> Result<()> {
    let pages = Pages::of(model, level);
    std::fs::create_dir_all(dir).with_context(|| format!("owltools: making {}", dir.display()))?;
    let page = |iri: &str, text: String| -> Result<()> {
        let folder = dir.join(pages.folder(&id(iri))?);
        std::fs::create_dir_all(&folder).with_context(|| format!("owltools: making {}", folder.display()))?;
        let file = folder.join(format!("{}.md", id(iri)));
        std::fs::write(&file, text).with_context(|| format!("owltools: writing {}", file.display()))
    };
    for iri in &pages.classes {
        page(iri, pages.class_page(iri)?)?;
    }
    for iri in &pages.object_properties {
        page(iri, pages.object_property_page(iri)?)?;
    }
    for iri in &pages.annotation_properties {
        page(iri, pages.annotation_property_page(iri)?)?;
    }
    let index = dir.join("index.md");
    std::fs::write(&index, pages.index(model)?).with_context(|| format!("owltools: writing {}", index.display()))
}

/// The page a class, a property or an individual has: what stands after the last `/` of
/// its IRI, a `#` in it written `-`.
fn id(iri: &str) -> String {
    iri.rsplit('/').next().unwrap_or(iri).replace('#', "-")
}

/// Texts as Java orders them: by their UTF-16 code units.
fn sorted(mut texts: Vec<String>) -> Vec<String> {
    texts.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    texts
}

/// One page as it is written.
#[derive(Default)]
struct Text(String);

impl Text {
    fn line(&mut self, text: &str) {
        self.0.push_str(text);
        self.0.push('\n');
    }

    fn section(&mut self, title: &str) {
        self.line("");
        self.line(&format!("## {title}"));
        self.line("");
    }

    fn value(&mut self, tag: &str, value: &str) {
        match tag {
            "" => self.line(&format!(" * {value}")),
            tag => self.line(&format!(" * *{tag}* = {value}")),
        }
    }

    fn values(&mut self, tag: &str, values: Vec<String>) {
        for value in sorted(values) {
            self.value(tag, &value);
        }
    }
}

type Axiom = AnnotatedComponent<Str>;

/// What the pages of an ontology say, by the entity each is about.
struct Pages {
    level: i32,
    labels: HashMap<String, String>,
    order: NaturalOrder,
    classes: Vec<String>,
    object_properties: Vec<String>,
    annotation_properties: Vec<String>,
    /// The ontology's own axioms.
    axioms: Vec<Axiom>,
    /// The axioms that name an entity, by its kind and IRI.
    naming: HashMap<(u8, String), Vec<usize>>,
    /// The annotation assertions about an IRI.
    about: HashMap<String, Vec<usize>>,
}

impl Pages {
    fn of(model: &Model, level: i32) -> Pages {
        let mut pages = Pages {
            level,
            labels: HashMap::new(),
            order: NaturalOrder::new(model.plain_literals_typed).with_text_first(true),
            classes: Vec::new(),
            object_properties: Vec::new(),
            annotation_properties: Vec::new(),
            axioms: Vec::new(),
            naming: HashMap::new(),
            about: HashMap::new(),
        };
        pages.collect(model);
        pages.label();
        pages
    }

    /// Give each IRI its label: the first of them in the order of the hash table that
    /// holds what is said of it.
    fn label(&mut self) {
        let assertions = self.axioms.iter().filter(|ac| matches!(ac.component, Component::AnnotationAssertion(_)));
        let assertions = assertions.count();
        for (iri, about) in &self.about {
            let mut labels: Vec<(i32, String)> = Vec::new();
            for at in about {
                let AnnotatedComponent { component: Component::AnnotationAssertion(ax), ann } = &self.axioms[*at] else {
                    continue;
                };
                if ax.ann.ap.0.as_ref() == RDFS_LABEL {
                    let hash = annotation_assertion_hash(iri, RDFS_LABEL, &ax.ann.av, ann, self.order);
                    labels.push((hash, self.annotation_value(&ax.ann.av)));
                }
            }
            let hashes: Vec<i32> = labels.iter().map(|(hash, _)| *hash).collect();
            if let Some(first) = subject_assertion_order(&hashes, about.len(), assertions).first() {
                self.labels.insert(iri.clone(), labels.swap_remove(*first).1);
            }
        }
    }

    fn collect(&mut self, model: &Model) {
        let own = || model.ont.iter().filter(|ac| !model.imported_components.contains(*ac));
        let mut entities: HashSet<(u8, String)> = HashSet::new();
        for iri in crate::sig::annotation_properties_of(own()) {
            entities.insert((kind::ANNOTATION_PROPERTY, iri));
        }
        for ac in own() {
            if matches!(
                ac.component,
                Component::OntologyID(_) | Component::DocIRI(_) | Component::OntologyAnnotation(_) | Component::Import(_)
            ) {
                continue;
            }
            let at = self.axioms.len();
            if let Component::AnnotationAssertion(aa) = &ac.component {
                if let AnnotationSubject::IRI(subject) = &aa.subject {
                    self.about.entry(subject.to_string()).or_default().push(at);
                }
            }
            let mut named: HashSet<(u8, String)> = crate::sig::typed_signature(&ac.component)
                .into_iter()
                .filter(|(k, _)| matches!(*k, kind::CLASS | kind::OBJECT_PROPERTY))
                .collect();
            let properties = crate::sig::annotation_properties_of(std::iter::once(ac));
            named.extend(properties.into_iter().map(|p| (kind::ANNOTATION_PROPERTY, p)));
            for entity in named {
                self.naming.entry(entity.clone()).or_default().push(at);
                entities.insert(entity);
            }
            self.axioms.push(AnnotatedComponent { component: self.in_order(&ac.component), ann: ac.ann.clone() });
        }
        for (k, iri) in entities {
            match k {
                kind::CLASS => self.classes.push(iri),
                kind::OBJECT_PROPERTY => self.object_properties.push(iri),
                _ => self.annotation_properties.push(iri),
            }
        }
        for iris in [&mut self.classes, &mut self.object_properties, &mut self.annotation_properties] {
            iris.sort_by(|a, b| iri_cmp(a, b));
        }
    }

    /// `component` with the members of each set it holds in their natural order.
    fn in_order(&self, component: &Component<Str>) -> Component<Str> {
        struct Values(NaturalOrder);
        impl VisitMut<Str> for Values {
            fn visit_literal_vec(&mut self, values: &mut Vec<Literal<Str>>) {
                values.sort_by(|a, b| self.0.literal(a, b));
            }
        }
        let mut component = crate::io::canonical_component(component).unwrap_or_else(|| component.clone());
        if let Component::Rule(rule) = &mut component {
            for atoms in [&mut rule.body, &mut rule.head] {
                atoms.sort_by(|a, b| self.order.atom(a, b));
            }
        }
        WalkMut::new(Values(self.order)).component(&mut component);
        component
    }

    /// The folder the page of `id` lies in, below the one that holds the pages.
    fn folder(&self, id: &str) -> Result<String> {
        if self.level == 0 {
            return Ok(String::new());
        }
        let space = id.split_once('_').map(|(space, _)| space);
        if self.level == 1 {
            // An ID with no space of its own is filed under this word.
            return Ok(space.unwrap_or("null").to_string());
        }
        let units: Vec<char> = id.chars().collect();
        if units.len() < 2 {
            bail!("owltools: `{id}` is too short an ID to file at level {}", self.level);
        }
        let code: String = units[units.len() - 2..].iter().collect();
        Ok(space.map_or(code.clone(), |space| format!("{space}/{code}")))
    }

    /// A link to the page of `iri` from one that lies `up` below the folder of the pages.
    fn link_from(&self, iri: &str, up: &str) -> Result<String> {
        let id = id(iri);
        let path = format!("{up}{}", self.folder(&id)?);
        let label = self.labels.get(iri).unwrap_or(&id);
        Ok(if path.is_empty() { format!("[{label}]({id}.md)") } else { format!("[{label}]({path}/{id}.md)") })
    }

    /// A link from one page to that of `iri`.
    fn link(&self, iri: &str) -> Result<String> {
        self.link_from(iri, match self.level {
            0 => "",
            1 => "../",
            _ => "../../",
        })
    }

    fn property(&self, property: &OPE<Str>) -> Result<String> {
        match property {
            OPE::ObjectProperty(p) => self.link(p.0.as_ref()),
            OPE::InverseObjectProperty(_) => Ok(inverse(property)),
        }
    }

    fn individual(&self, individual: &Individual<Str>) -> Result<String> {
        match individual {
            Individual::Named(i) => self.link(i.0.as_ref()),
            Individual::Anonymous(i) => Ok(blank(&i.0)),
        }
    }

    fn annotation_value(&self, value: &AnnotationValue<Str>) -> String {
        match value {
            AnnotationValue::Literal(l) => l.literal().clone(),
            AnnotationValue::IRI(iri) => iri.to_string(),
            AnnotationValue::AnonymousIndividual(i) => blank(&i.0),
        }
    }

    fn class(&self, class: &CE<Str>) -> Result<String> {
        let members = |members: &[CE<Str>], word: &str| -> Result<String> {
            let texts: Result<Vec<String>> = members.iter().map(|m| self.class(m)).collect();
            Ok(sorted(texts?).join(word))
        };
        match class {
            CE::Class(c) => self.link(c.0.as_ref()),
            CE::ObjectIntersectionOf(of) => members(of, " and "),
            CE::ObjectUnionOf(of) => members(of, "or"),
            CE::ObjectSomeValuesFrom { ope, bce } => Ok(format!("{} some {}", self.property(ope)?, self.class(bce)?)),
            CE::ObjectAllValuesFrom { ope, bce } => Ok(format!("{} only {}", self.property(ope)?, self.class(bce)?)),
            other => Ok(functional_class(other)),
        }
    }

    fn axiom(&self, axiom: &Axiom) -> Result<String> {
        use Component as C;
        let of = |kind: &str, property: &OPE<Str>| Ok(format!("{kind} {}", self.property(property)?));
        match &axiom.component {
            C::DeclareClass(_)
            | C::DeclareObjectProperty(_)
            | C::DeclareDataProperty(_)
            | C::DeclareAnnotationProperty(_)
            | C::DeclareDatatype(_)
            | C::DeclareNamedIndividual(_) => Ok("-".to_string()),
            C::SubClassOf(ax) => Ok(format!("{} SubClassOf {}", self.class(&ax.sub)?, self.class(&ax.sup)?)),
            C::SubObjectPropertyOf(ax) => match &ax.sub {
                SOPE::ObjectPropertyExpression(sub) => {
                    Ok(format!("{} SubPropertyOf {}", self.property(sub)?, self.property(&ax.sup)?))
                }
                SOPE::ObjectPropertyChain(_) => Ok(functional(axiom)),
            },
            C::InverseObjectProperties(ax) => {
                Ok(format!("{} InverseOf {}", self.property(&ax.0)?, self.property(&ax.1)?))
            }
            C::FunctionalObjectProperty(ax) => of("FunctionalObjectProperty", &ax.0),
            C::InverseFunctionalObjectProperty(ax) => of("InverseFunctionalObjectProperty", &ax.0),
            C::ReflexiveObjectProperty(ax) => of("ReflexiveObjectProperty", &ax.0),
            // The word is written so.
            C::IrreflexiveObjectProperty(ax) => of("IrrefexiveObjectProperty", &ax.0),
            C::SymmetricObjectProperty(ax) => of("SymmetricObjectProperty", &ax.0),
            C::AsymmetricObjectProperty(ax) => of("AsymmetricObjectProperty", &ax.0),
            C::TransitiveObjectProperty(ax) => of("TransitiveObjectProperty", &ax.0),
            C::ObjectPropertyDomain(ax) => Ok(format!("{} Domain {}", self.property(&ax.ope)?, self.class(&ax.ce)?)),
            C::ObjectPropertyRange(ax) => Ok(format!("{} Range {}", self.property(&ax.ope)?, self.class(&ax.ce)?)),
            C::AnnotationAssertion(ax) => {
                let subject = match &ax.subject {
                    AnnotationSubject::IRI(iri) => iri.to_string(),
                    AnnotationSubject::AnonymousIndividual(i) => blank(&i.0),
                };
                let property = self.link(ax.ann.ap.0.as_ref())?;
                Ok(format!("{subject} {property} {}", self.annotation_value(&ax.ann.av)))
            }
            C::ClassAssertion(ax) => Ok(format!("{} InstanceOf{}", self.individual(&ax.i)?, self.class(&ax.ce)?)),
            C::EquivalentClasses(ax) => {
                let texts: Result<Vec<String>> = ax.0.iter().map(|member| self.class(member)).collect();
                Ok(texts?.join(" == "))
            }
            _ => Ok(functional(axiom)),
        }
    }

    /// The annotation assertions about `iri` whose property `is` picks.
    fn assertions<'a>(
        &'a self,
        iri: &str,
        is: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = (&'a Annotation<Str>, &'a BTreeSet<Annotation<Str>>)> + 'a {
        let about = self.about.get(iri).map(Vec::as_slice).unwrap_or_default();
        about.iter().filter_map(move |at| match &self.axioms[*at] {
            AnnotatedComponent { component: Component::AnnotationAssertion(ax), ann } if is(ax.ann.ap.0.as_ref()) => {
                Some((&ax.ann, ann))
            }
            _ => None,
        })
    }

    /// The values `property` has for `iri`, each with the annotations it carries.
    fn annotated_values(&self, text: &mut Text, tag: &str, iri: &str, property: &str) -> Result<()> {
        let property = property.to_string();
        let mut values = Vec::new();
        for (assertion, annotations) in self.assertions(iri, move |p| p == property) {
            let mut value = self.annotation_value(&assertion.av);
            if !annotations.is_empty() {
                let texts: Result<Vec<String>> = annotations
                    .iter()
                    .map(|a| Ok(format!("{} = {}", self.link(a.ap.0.as_ref())?, self.annotation_value(&a.av))))
                    .collect();
                value.push_str(&format!(" [ {} ]", sorted(texts?).join(", ")));
            }
            values.push(value);
        }
        text.values(tag, values);
        Ok(())
    }

    /// What opens every page after the entity's IRI: its label, definition and comments,
    /// synonyms, cross-references and subsets.
    fn opening(&self, text: &mut Text, iri: &str) -> Result<()> {
        for (tag, property) in [("Label", RDFS_LABEL), ("Definition", IAO_DEFINITION), ("Comment", RDFS_COMMENT)] {
            self.annotated_values(text, tag, iri, property)?;
        }
        text.section("Synonyms");
        for scope in ["hasExactSynonym", "hasBroadSynonym", "hasNarrowSynonym", "hasRelatedSynonym"] {
            self.annotated_values(text, "", iri, &format!("{OIO}{scope}"))?;
        }
        text.section("Cross-references");
        self.annotated_values(text, "", iri, &format!("{OIO}hasDbXref"))?;
        text.section("Subsets");
        self.annotated_values(text, "", iri, &format!("{OIO}inSubset"))
    }

    /// What closes every page: all that is said of the entity but its namespace and ID,
    /// and the axioms that name it.
    fn closing(&self, text: &mut Text, kind: u8, iri: &str) -> Result<()> {
        text.section("Other Annotations");
        let mut values: Vec<(&str, Vec<String>)> = Vec::new();
        for (assertion, _) in self.assertions(iri, |_| true) {
            let property: &str = assertion.ap.0.as_ref();
            let value = self.annotation_value(&assertion.av);
            match values.iter_mut().find(|(p, _)| *p == property) {
                Some((_, of)) => of.push(value),
                None => values.push((property, vec![value])),
            }
        }
        values.sort_by(|(a, _), (b, _)| iri_cmp(a, b));
        for (property, of) in values {
            if property.strip_prefix(OIO) != Some("hasOBONamespace") && crate::owlapi_hash::iri_split(property).1 != "id" {
                text.values(&self.link(property)?, of);
            }
        }
        text.section("Usage");
        let naming = self.naming.get(&(kind, iri.to_string())).map(Vec::as_slice).unwrap_or_default();
        for _ in MAX_REFERENCING_AXIOMS..naming.len() {
            text.value("", "...TRUNCATED REMAINING AXIOMS");
        }
        let axioms: Result<Vec<String>> = naming.iter().map(|at| self.axiom(&self.axioms[*at])).collect();
        text.values("", axioms?);
        text.section("External Comments");
        Ok(())
    }

    fn page_of(&self, iri: &str) -> Text {
        let mut text = Text::default();
        // An entity with no label is called this.
        text.section(&format!("Class : {}", self.labels.get(iri).map_or("null", String::as_str)));
        text.value("IRI", iri);
        text
    }

    fn naming(&self, kind: u8, iri: &str) -> impl Iterator<Item = &Axiom> {
        let naming = self.naming.get(&(kind, iri.to_string())).map(Vec::as_slice).unwrap_or_default();
        naming.iter().map(|at| &self.axioms[*at])
    }

    fn class_page(&self, iri: &str) -> Result<String> {
        let mut text = self.page_of(iri);
        let is_it = |class: &CE<Str>| matches!(class, CE::Class(c) if c.0.as_ref() == iri);

        let mut pictures: Vec<&str> = Vec::new();
        for axiom in self.naming(kind::CLASS, iri) {
            let Component::ClassAssertion(ax) = &axiom.component else { continue };
            let (Individual::Named(i), CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), .. }) = (&ax.i, &ax.ce)
            else {
                continue;
            };
            let picture: &str = i.0.as_ref();
            if p.0.as_ref() == DEPICTS && !pictures.contains(&picture) {
                pictures.push(picture);
            }
        }
        if !pictures.is_empty() {
            text.section("Depictions");
            let hashes: Vec<i32> = pictures.iter().map(|p| iri_hash(p)).collect();
            for at in hashset_order(&hashes) {
                text.line(&format!("![Depiction]({})", pictures[at]));
            }
        }
        self.opening(&mut text, iri)?;

        let mut superclasses: Vec<&Class<Str>> = Vec::new();
        let mut parents: Vec<(&OPE<Str>, &CE<Str>)> = Vec::new();
        let mut equivalent: Vec<&CE<Str>> = Vec::new();
        let mut others: Vec<String> = Vec::new();
        for axiom in self.naming(kind::CLASS, iri) {
            match &axiom.component {
                Component::SubClassOf(ax) if is_it(&ax.sub) => match &ax.sup {
                    CE::Class(sup) => superclasses.push(sup),
                    CE::ObjectSomeValuesFrom { ope, bce } => parents.push((ope, bce)),
                    _ => others.push(self.axiom(axiom)?),
                },
                Component::EquivalentClasses(ax) if ax.0.iter().any(is_it) => {
                    equivalent.extend(ax.0.iter().filter(|member| !is_it(member)));
                }
                Component::DisjointClasses(ax) if ax.0.iter().any(is_it) => others.push(self.axiom(axiom)?),
                Component::DisjointUnion(ax) if ax.0 .0.as_ref() == iri => others.push(self.axiom(axiom)?),
                _ => {}
            }
        }
        text.section("Superclasses");
        superclasses.sort_by(|a, b| iri_cmp(a.0.as_ref(), b.0.as_ref()));
        for sup in superclasses {
            text.value("", &self.link(sup.0.as_ref())?);
        }
        parents.sort_by(|(p, a), (q, b)| self.order.ope(p, q).then_with(|| self.order.ce(a, b)));
        for (property, filler) in parents {
            text.value("", &format!("{} some {}", self.property(property)?, self.class(filler)?));
        }
        text.section("Equivalencies");
        equivalent.sort_by(|a, b| self.order.ce(a, b));
        for class in equivalent {
            text.value("", &self.class(class)?);
        }
        text.section("Other Logical Axioms");
        text.values("", others);
        self.closing(&mut text, kind::CLASS, iri)?;
        Ok(text.0)
    }

    fn object_property_page(&self, iri: &str) -> Result<String> {
        use Component as C;
        let mut text = self.page_of(iri);
        self.opening(&mut text, iri)?;
        let is_it = |p: &OPE<Str>| matches!(p, OPE::ObjectProperty(p) if p.0.as_ref() == iri);
        // Each property above and below it, with the axiom that says so.
        let (mut above, mut below): (Vec<(&Axiom, &OPE<Str>)>, Vec<(&Axiom, &OPE<Str>)>) = (Vec::new(), Vec::new());
        let mut others: Vec<String> = Vec::new();
        for axiom in self.naming(kind::OBJECT_PROPERTY, iri) {
            // The axioms about a property are those it is the first of, or one of a set.
            let about = match &axiom.component {
                C::SubObjectPropertyOf(ax) => match &ax.sub {
                    SOPE::ObjectPropertyExpression(sub) if is_it(sub) => {
                        above.push((axiom, &ax.sup));
                        if is_it(&ax.sup) {
                            below.push((axiom, sub));
                        }
                        true
                    }
                    _ => false,
                },
                C::EquivalentObjectProperties(ax) => ax.0.iter().any(is_it),
                C::DisjointObjectProperties(ax) => ax.0.iter().any(is_it),
                C::InverseObjectProperties(ax) => is_it(&ax.0) || is_it(&ax.1),
                C::ObjectPropertyDomain(ax) => is_it(&ax.ope),
                C::ObjectPropertyRange(ax) => is_it(&ax.ope),
                C::FunctionalObjectProperty(ax) => is_it(&ax.0),
                C::InverseFunctionalObjectProperty(ax) => is_it(&ax.0),
                C::ReflexiveObjectProperty(ax) => is_it(&ax.0),
                C::IrreflexiveObjectProperty(ax) => is_it(&ax.0),
                C::SymmetricObjectProperty(ax) => is_it(&ax.0),
                C::AsymmetricObjectProperty(ax) => is_it(&ax.0),
                C::TransitiveObjectProperty(ax) => is_it(&ax.0),
                _ => false,
            };
            if about {
                others.push(self.axiom(axiom)?);
            }
        }
        // The table that holds a property's axioms has 64 buckets from the start, as many as
        // one of 25 axioms.
        let axioms = others.len().max(25);
        text.section("SuperProperties");
        for property in self.of_axioms(above, axioms, |p| ope_hash(p)) {
            text.value("", &self.property(property)?);
        }
        text.section("SubProperties");
        for property in self.of_axioms(below, axioms, |p| ope_hash(p)) {
            text.value("", &match property {
                OPE::ObjectProperty(p) => format!("<{}>", p.0),
                OPE::InverseObjectProperty(_) => inverse(property),
            });
        }
        text.section("Other Logical Axioms");
        text.values("", others);
        self.closing(&mut text, kind::OBJECT_PROPERTY, iri)?;
        Ok(text.0)
    }

    /// The properties that axioms name, each once, in the order of a hash table they
    /// are put in as the axioms come: in the order of the table of `total` axioms that
    /// holds those.
    fn of_axioms<'a, P: PartialEq + ?Sized>(
        &self,
        named: Vec<(&Axiom, &'a P)>,
        total: usize,
        hash: impl Fn(&P) -> i32,
    ) -> Vec<&'a P> {
        let hashes: Vec<i32> = named.iter().map(|(axiom, _)| any_axiom_hash(axiom, self.order)).collect();
        let mut properties: Vec<&P> = Vec::new();
        for at in hashset_order_of(&hashes, total) {
            if !properties.contains(&named[at].1) {
                properties.push(named[at].1);
            }
        }
        let hashes: Vec<i32> = properties.iter().map(|p| hash(p)).collect();
        hashset_order(&hashes).into_iter().map(|at| properties[at]).collect()
    }

    fn annotation_property_page(&self, iri: &str) -> Result<String> {
        let mut text = self.page_of(iri);
        self.opening(&mut text, iri)?;
        let (mut above, mut below): (Vec<(&Axiom, &str)>, Vec<(&Axiom, &str)>) = (Vec::new(), Vec::new());
        for axiom in self.naming(kind::ANNOTATION_PROPERTY, iri) {
            let Component::SubAnnotationPropertyOf(ax) = &axiom.component else { continue };
            let (sub, sup): (&str, &str) = (ax.sub.0.as_ref(), ax.sup.0.as_ref());
            if sub == iri {
                above.push((axiom, sup));
            }
            if sup == iri {
                below.push((axiom, sub));
            }
        }
        let axioms = self.axioms.iter().filter(|ac| matches!(ac.component, Component::SubAnnotationPropertyOf(_)));
        let axioms = axioms.count();
        for (title, properties) in [("SuperProperties", above), ("SubProperties", below)] {
            text.section(title);
            for property in self.of_axioms(properties, axioms, |p| entity_hash(kind::ANNOTATION_PROPERTY, p)) {
                text.value("", &self.link(property)?);
            }
        }
        text.section("Other Logical Axioms");
        self.closing(&mut text, kind::ANNOTATION_PROPERTY, iri)?;
        Ok(text.0)
    }

    fn index(&self, model: &Model) -> Result<String> {
        let mut text = Text::default();
        text.section("Ontology");
        let (iri, version) = crate::diff::ontology_id(model);
        // What an ontology without a name or a version is said to have.
        text.value("OID", iri.as_deref().unwrap_or("null"));
        text.value("Version", version.as_deref().unwrap_or("null"));
        for (title, iris) in [
            ("Classes", &self.classes),
            ("ObjectProperties", &self.object_properties),
            ("AnnotationProperties", &self.annotation_properties),
        ] {
            text.section(title);
            for iri in iris {
                text.value("", &self.link_from(iri, "")?);
            }
        }
        Ok(text.0)
    }
}

/// What an individual without an IRI is called.
fn blank(id: &str) -> String {
    format!("_:{}", id.strip_prefix("_:").unwrap_or(id))
}

fn inverse(property: &OPE<Str>) -> String {
    let (OPE::ObjectProperty(p) | OPE::InverseObjectProperty(p)) = property;
    format!("ObjectInverseOf(<{}>)", p.0)
}

/// An axiom in functional syntax, each IRI in full but those of the built-in
/// vocabularies.
fn functional(axiom: &Axiom) -> String {
    spaced(&crate::io::owlfunc::render_component_simple_in_order(axiom))
}

/// [`functional`] for a class expression.
fn functional_class(class: &CE<Str>) -> String {
    use horned_owl::model::{Build, SubClassOf};
    let thing = CE::Class(Build::new_rc().class("http://www.w3.org/2002/07/owl#Thing"));
    let text = functional(&Component::SubClassOf(SubClassOf { sub: thing, sup: class.clone() }).into());
    let text = text.strip_prefix("SubClassOf(owl:Thing ").and_then(|t| t.strip_suffix(')'));
    text.expect("a subclass axiom opens with its subclass").to_string()
}

/// `text`, an axiom in functional syntax, with a blank after each member of the lists
/// that are written so (`DataOneOf("a" "b" )`), around a property chain and before the
/// body and after the head of a rule. A restriction of a datatype is called
/// `DataRangeRestriction`.
fn spaced(text: &str) -> String {
    const EACH: &[&str] = &[
        "DisjointUnion", "DataOneOf", "DataIntersectionOf", "DataUnionOf", "EquivalentObjectProperties",
        "DisjointObjectProperties", "EquivalentDataProperties", "DisjointDataProperties", "SameIndividual",
        "DifferentIndividuals", "BuiltInAtom", "ObjectPropertyChain", "DLSafeRule",
    ];
    let mut out = String::with_capacity(text.len() + 8);
    // Whether what each open bracket closes takes a blank before it closes.
    let mut open: Vec<bool> = Vec::new();
    let mut quoted = false;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' if quoted => {
                out.push(c);
                out.extend(chars.next().map(|(_, next)| next));
                continue;
            }
            '"' => quoted = !quoted,
            '<' if !quoted => {
                // An IRI may hold a bracket.
                out.push(c);
                for (_, next) in chars.by_ref() {
                    out.push(next);
                    if next == '>' {
                        break;
                    }
                }
                continue;
            }
            '(' if !quoted => {
                let start = out.rfind(|c: char| !c.is_ascii_alphabetic()).map_or(0, |i| i + 1);
                let name = out[start..].to_string();
                if name == "DatatypeRestriction" {
                    out.replace_range(start.., "DataRangeRestriction");
                }
                // The two lists of a key have no name.
                let empty = text[at + 1..].starts_with(')');
                open.push(EACH.contains(&name.as_str()) || (name.is_empty() && !empty));
                if name == "Body" {
                    out.insert(start, ' ');
                }
                out.push(c);
                if name == "ObjectPropertyChain" {
                    out.push(' ');
                }
                continue;
            }
            ')' if !quoted => {
                if open.pop() == Some(true) {
                    out.push(' ');
                }
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_stand_in_the_order_of_their_code_units() {
        let texts = ["\u{ffff}", "\u{10000}", "a", "B"].map(String::from).to_vec();
        assert_eq!(sorted(texts), ["B", "a", "\u{10000}", "\u{ffff}"]);
    }

    #[test]
    fn a_bracket_in_a_text_or_an_iri_closes_nothing() {
        for (text, wanted) in [
            (r#"DataOneOf("a)" "\"(" "b")"#, r#"DataOneOf("a)" "\"(" "b" )"#),
            ("DisjointObjectProperties(<http://e.org/a(1)> <http://e.org/b>)", "DisjointObjectProperties(<http://e.org/a(1)> <http://e.org/b> )"),
            ("HasKey(<a> () (<b> <c>))", "HasKey(<a> () (<b> <c> ))"),
            ("DisjointClasses(<a> ObjectUnionOf(<b> <c>))", "DisjointClasses(<a> ObjectUnionOf(<b> <c>))"),
        ] {
            assert_eq!(spaced(text), wanted);
        }
    }
}
