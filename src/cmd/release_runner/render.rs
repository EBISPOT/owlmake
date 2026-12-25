//! An axiom as the reasoner report writes it: functional syntax in which an
//! entity is its short id and its label, `WBbt:0006803 'Nucleus'`.

use std::collections::{BTreeSet, HashMap};

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationValue, ClassExpression as CE, Component, DataRange as DR, Individual,
    Literal, ObjectPropertyExpression as OPE,
};
use horned_owl::vocab::Facet;

use crate::io::natural_order::NaturalOrder;
use crate::model::{Model, Str};

const OBO: &str = "http://purl.obolibrary.org/obo/";
const OIO_ID: &str = "http://www.geneontology.org/formats/oboInOwl#id";
const RDF_PLAIN_LITERAL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// How entities are named, over the ontology and all it imports.
pub(super) struct Names {
    labels: HashMap<String, String>,
    /// The `oboInOwl:id` of each entity outside the OBO namespace that has one.
    ids: HashMap<String, String>,
    order: NaturalOrder,
}

/// The id an IRI has without any prefix a document declares: `WBbt:0006803` for
/// `…/obo/WBbt_0006803`, and the IRI itself where it is no id.
pub(super) fn obo_id(iri: &str) -> String {
    thread_local! {
        static NO_PREFIXES: crate::io::obo::IdCtx = crate::io::obo::IdCtx::new(&Model::new());
    }
    NO_PREFIXES.with(|ids| ids.id(iri))
}

/// A facet's own name.
fn facet_name(f: &Facet) -> &'static str {
    match f {
        Facet::Length => "length",
        Facet::MinLength => "minLength",
        Facet::MaxLength => "maxLength",
        Facet::Pattern => "pattern",
        Facet::MinInclusive => "minInclusive",
        Facet::MinExclusive => "minExclusive",
        Facet::MaxInclusive => "maxInclusive",
        Facet::MaxExclusive => "maxExclusive",
        Facet::TotalDigits => "totalDigits",
        Facet::FractionDigits => "fractionDigits",
        Facet::LangRange => "langRange",
    }
}

impl Names {
    pub fn of(closure: &Model) -> Names {
        let mut ids = HashMap::new();
        for ac in closure.ont.iter() {
            let Component::AnnotationAssertion(aa) = &ac.component else { continue };
            let horned_owl::model::AnnotationSubject::IRI(subject) = &aa.subject else { continue };
            if aa.ann.ap.0.as_ref() == OIO_ID && !subject.starts_with(OBO) {
                if let AnnotationValue::Literal(l) = &aa.ann.av {
                    ids.insert(subject.to_string(), l.literal().clone());
                }
            }
        }
        Names { labels: crate::cmd::owltools_ops::owltools_labels(closure), ids, order: closure.natural_order() }
    }

    pub fn label(&self, iri: &str) -> Option<&str> {
        self.labels.get(iri).map(String::as_str)
    }

    /// The entity's id: its OBO id, or outside the OBO namespace the
    /// `oboInOwl:id` it is annotated with, or its IRI.
    pub fn id(&self, iri: &str) -> String {
        if iri.starts_with(OBO) {
            obo_id(iri)
        } else {
            self.ids.get(iri).cloned().unwrap_or_else(|| iri.to_string())
        }
    }

    /// An entity as a report names it: its id, without what stands before the
    /// last `#` or `/` of one that is an IRI, then its label in quotes, or that
    /// id again.
    pub fn entity(&self, iri: &str) -> String {
        let id = self.id(iri);
        let id = id.rsplit_once('#').map_or(id.as_str(), |(_, t)| t);
        let id = id.rsplit_once('/').map_or(id, |(_, t)| t);
        match self.label(iri) {
            Some(label) => format!("{id} '{label}'"),
            None => format!("{id} {id}"),
        }
    }

    fn ope(&self, p: &OPE<Str>) -> String {
        match p {
            OPE::ObjectProperty(p) => self.entity(p.0.as_ref()),
            OPE::InverseObjectProperty(p) => format!("ObjectInverseOf({})", self.entity(p.0.as_ref())),
        }
    }

    fn individual(&self, i: &Individual<Str>) -> String {
        match i {
            Individual::Named(i) => self.entity(i.0.as_ref()),
            Individual::Anonymous(a) => crate::io::entities::node_id(a.0.as_ref()).into_owned(),
        }
    }

    fn literal(&self, l: &Literal<Str>) -> String {
        let quoted = format!("\"{}\"", l.literal().replace('\\', "\\\\").replace('"', "\\\""));
        match l {
            Literal::Language { lang, .. } => format!("{quoted}@{lang}"),
            Literal::Simple { .. } if self.order.plain_literals_typed => format!("{quoted}^^{}", self.entity(XSD_STRING)),
            Literal::Simple { .. } => quoted,
            Literal::Datatype { datatype_iri, .. } if datatype_iri.as_ref() == RDF_PLAIN_LITERAL => quoted,
            Literal::Datatype { datatype_iri, .. } => format!("{quoted}^^{}", self.entity(datatype_iri.as_ref())),
        }
    }

    /// Items joined by single spaces.
    fn list(items: impl IntoIterator<Item = String>) -> String {
        items.into_iter().collect::<Vec<_>>().join(" ")
    }

    /// A set of class expressions: in the order the object model keeps it,
    /// each once.
    fn expressions(&self, members: &[CE<Str>]) -> String {
        Names::list(crate::io::natural_order::sorted_set(members, |a, b| self.order.ce(a, b)).into_iter().map(|c| self.expression(c)))
    }

    pub fn expression(&self, ce: &CE<Str>) -> String {
        match ce {
            CE::Class(c) => self.entity(c.0.as_ref()),
            CE::ObjectIntersectionOf(v) => format!("ObjectIntersectionOf({})", self.expressions(v)),
            CE::ObjectUnionOf(v) => format!("ObjectUnionOf({})", self.expressions(v)),
            CE::ObjectComplementOf(c) => format!("ObjectComplementOf({})", self.expression(c)),
            CE::ObjectOneOf(v) => format!(
                "ObjectOneOf({})",
                Names::list(
                    crate::io::natural_order::sorted_set(v, |a, b| self.order.individual(a, b))
                        .into_iter()
                        .map(|i| self.individual(i))
                )
            ),
            CE::ObjectSomeValuesFrom { ope, bce } => {
                format!("ObjectSomeValuesFrom({} {})", self.ope(ope), self.expression(bce))
            }
            CE::ObjectAllValuesFrom { ope, bce } => {
                format!("ObjectAllValuesFrom({} {})", self.ope(ope), self.expression(bce))
            }
            CE::ObjectHasValue { ope, i } => format!("ObjectHasValue({} {})", self.ope(ope), self.individual(i)),
            CE::ObjectHasSelf(ope) => format!("ObjectHasSelf({})", self.ope(ope)),
            CE::ObjectMinCardinality { n, ope, bce } => {
                format!("ObjectMinCardinality({n} {} {})", self.ope(ope), self.expression(bce))
            }
            CE::ObjectMaxCardinality { n, ope, bce } => {
                format!("ObjectMaxCardinality({n} {} {})", self.ope(ope), self.expression(bce))
            }
            CE::ObjectExactCardinality { n, ope, bce } => {
                format!("ObjectExactCardinality({n} {} {})", self.ope(ope), self.expression(bce))
            }
            CE::DataSomeValuesFrom { dp, dr } => {
                format!("DataSomeValuesFrom({} {})", self.entity(dp.0.as_ref()), self.range(dr))
            }
            CE::DataAllValuesFrom { dp, dr } => {
                format!("DataAllValuesFrom({} {})", self.entity(dp.0.as_ref()), self.range(dr))
            }
            CE::DataHasValue { dp, l } => format!("DataHasValue({} {})", self.entity(dp.0.as_ref()), self.literal(l)),
            CE::DataMinCardinality { n, dp, dr } => {
                format!("DataMinCardinality({n} {} {})", self.entity(dp.0.as_ref()), self.range(dr))
            }
            CE::DataMaxCardinality { n, dp, dr } => {
                format!("DataMaxCardinality({n} {} {})", self.entity(dp.0.as_ref()), self.range(dr))
            }
            CE::DataExactCardinality { n, dp, dr } => {
                format!("DataExactCardinality({n} {} {})", self.entity(dp.0.as_ref()), self.range(dr))
            }
        }
    }

    fn range(&self, dr: &DR<Str>) -> String {
        let ranges = |v: &[DR<Str>]| {
            crate::io::natural_order::sorted_set(v, |a, b| self.order.dr(a, b))
                .into_iter()
                .map(|r| format!("{} ", self.range(r)))
                .collect::<String>()
        };
        match dr {
            DR::Datatype(d) => self.entity(d.0.as_ref()),
            DR::DataIntersectionOf(v) => format!("DataIntersectionOf({})", ranges(v)),
            DR::DataUnionOf(v) => format!("DataUnionOf({})", ranges(v)),
            DR::DataComplementOf(r) => format!("DataComplementOf({})", self.range(r)),
            DR::DataOneOf(v) => format!(
                "DataOneOf({} )",
                Names::list(
                    crate::io::natural_order::sorted_set(v, |a, b| self.order.literal(a, b))
                        .into_iter()
                        .map(|l| self.literal(l))
                )
            ),
            DR::DatatypeRestriction(d, facets) => format!(
                "DataRangeRestriction({}{})",
                self.entity(d.0.as_ref()),
                crate::io::natural_order::sorted_set(facets, |a, b| self.order.facet_restriction(a, b))
                    .into_iter()
                    .map(|f| {
                        format!(
                            " facetRestriction({} {})",
                            facet_name(&f.f),
                            self.literal(&f.l)
                        )
                    })
                    .collect::<String>()
            ),
        }
    }

    fn annotations(&self, anns: &BTreeSet<Annotation<Str>>) -> String {
        let mut sorted: Vec<&Annotation<Str>> = anns.iter().collect();
        sorted.sort_by(|a, b| self.order.annotation(a, b));
        sorted
            .into_iter()
            .map(|a| {
                let value = match &a.av {
                    AnnotationValue::Literal(l) => self.literal(l),
                    AnnotationValue::IRI(i) => format!("<{i}>"),
                    AnnotationValue::AnonymousIndividual(n) => crate::io::entities::node_id(n.0.as_ref()).into_owned(),
                };
                format!("Annotation({} {value}) ", self.entity(a.ap.0.as_ref()))
            })
            .collect()
    }

    /// A subclass, equivalence, disjointness or disjoint-union axiom: what is
    /// stated about a class.
    pub fn axiom(&self, ac: &AnnotatedComponent<Str>) -> String {
        let anns = self.annotations(&ac.ann);
        match &ac.component {
            Component::SubClassOf(x) => {
                format!("SubClassOf({anns}{} {})", self.expression(&x.sub), self.expression(&x.sup))
            }
            Component::EquivalentClasses(x) => format!("EquivalentClasses({anns}{} )", self.expressions(&x.0)),
            Component::DisjointClasses(x) => format!("DisjointClasses({anns}{})", self.expressions(&x.0)),
            Component::DisjointUnion(x) => {
                format!("DisjointUnion({anns}{} {} )", self.entity(x.0 .0.as_ref()), self.expressions(&x.1))
            }
            other => format!("{other:?}"),
        }
    }
}
