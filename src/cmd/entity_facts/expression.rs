//! The JSON value of an expression-valued fact. Constructors use OWL functional
//! syntax names and operand order. Each entity is an IRI leaf, including an
//! inverse property's operand and a datatype restriction's facet.

use horned_owl::model::{
    ClassExpression as CE, DataRange as DR, Individual, Literal, ObjectPropertyExpression as OPE,
    RcStr,
};
use serde::Serialize;

use crate::io::natural_order::{sorted_set, NaturalOrder};

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(untagged)]
pub(super) enum Node {
    Iri {
        iri: String,
    },
    Anonymous {
        anonymous: String,
    },
    Literal {
        literal: String,
        #[serde(skip_serializing_if = "String::is_empty")]
        lang: String,
        #[serde(skip_serializing_if = "String::is_empty")]
        datatype: String,
    },
    Cardinality {
        cardinality: u32,
    },
    Operation {
        op: &'static str,
        args: Vec<Node>,
    },
}

fn iri(value: &str) -> Node {
    Node::Iri {
        iri: value.to_owned(),
    }
}

fn op(name: &'static str, args: impl IntoIterator<Item = Node>) -> Node {
    Node::Operation {
        op: name,
        args: args.into_iter().collect(),
    }
}

fn literal(value: &Literal<RcStr>) -> Node {
    let (literal, lang, datatype) = super::literal_parts(value);
    Node::Literal {
        literal,
        lang: lang.to_owned(),
        datatype: datatype.to_owned(),
    }
}

fn individual(value: &Individual<RcStr>) -> Node {
    match value {
        Individual::Named(n) => iri(n.0.as_ref()),
        Individual::Anonymous(a) => Node::Anonymous {
            anonymous: crate::io::entities::node_id(a.0.as_ref()).into_owned(),
        },
    }
}

pub(super) fn property(ope: &OPE<RcStr>) -> Node {
    match ope {
        OPE::ObjectProperty(p) => iri(p.0.as_ref()),
        OPE::InverseObjectProperty(p) => op("ObjectInverseOf", [iri(p.0.as_ref())]),
    }
}

pub(super) fn chain(properties: &[OPE<RcStr>]) -> Node {
    op("ObjectPropertyChain", properties.iter().map(property))
}

pub(super) fn range(dr: &DR<RcStr>, order: NaturalOrder) -> Node {
    match dr {
        DR::Datatype(dt) => iri(dt.0.as_ref()),
        DR::DataIntersectionOf(ops) | DR::DataUnionOf(ops) => {
            let name = if matches!(dr, DR::DataIntersectionOf(_)) {
                "DataIntersectionOf"
            } else {
                "DataUnionOf"
            };
            op(
                name,
                sorted_set(ops, |a, b| order.dr(a, b))
                    .into_iter()
                    .map(|v| range(v, order)),
            )
        }
        DR::DataComplementOf(other) => op("DataComplementOf", [range(other, order)]),
        DR::DataOneOf(values) => op(
            "DataOneOf",
            sorted_set(values, |a, b| order.literal(a, b))
                .into_iter()
                .map(literal),
        ),
        DR::DatatypeRestriction(dt, facets) => {
            let facets = sorted_set(facets, |a, b| order.facet_restriction(a, b));
            let facets = facets
                .into_iter()
                .map(|f| op("FacetRestriction", [iri(f.f.as_ref()), literal(&f.l)]));
            op(
                "DatatypeRestriction",
                std::iter::once(iri(dt.0.as_ref())).chain(facets),
            )
        }
    }
}

pub(super) fn class(ce: &CE<RcStr>, order: NaturalOrder) -> Node {
    let cardinality =
        |name, n, prop, filler| op(name, [Node::Cardinality { cardinality: n }, prop, filler]);
    let obj_card = |name, n, ope, filler| cardinality(name, n, property(ope), class(filler, order));
    let data_card = |name, n, dp: &str, filler| cardinality(name, n, iri(dp), range(filler, order));
    match ce {
        CE::Class(c) => iri(c.0.as_ref()),
        CE::ObjectIntersectionOf(ops) | CE::ObjectUnionOf(ops) => {
            let name = if matches!(ce, CE::ObjectIntersectionOf(_)) {
                "ObjectIntersectionOf"
            } else {
                "ObjectUnionOf"
            };
            op(
                name,
                sorted_set(ops, |a, b| order.ce(a, b))
                    .into_iter()
                    .map(|v| class(v, order)),
            )
        }
        CE::ObjectComplementOf(other) => op("ObjectComplementOf", [class(other, order)]),
        CE::ObjectOneOf(values) => op(
            "ObjectOneOf",
            sorted_set(values, |a, b| order.individual(a, b))
                .into_iter()
                .map(individual),
        ),
        CE::ObjectSomeValuesFrom { ope, bce } => {
            op("ObjectSomeValuesFrom", [property(ope), class(bce, order)])
        }
        CE::ObjectAllValuesFrom { ope, bce } => {
            op("ObjectAllValuesFrom", [property(ope), class(bce, order)])
        }
        CE::ObjectHasValue { ope, i } => op("ObjectHasValue", [property(ope), individual(i)]),
        CE::ObjectHasSelf(ope) => op("ObjectHasSelf", [property(ope)]),
        CE::ObjectMinCardinality { n, ope, bce } => obj_card("ObjectMinCardinality", *n, ope, bce),
        CE::ObjectMaxCardinality { n, ope, bce } => obj_card("ObjectMaxCardinality", *n, ope, bce),
        CE::ObjectExactCardinality { n, ope, bce } => {
            obj_card("ObjectExactCardinality", *n, ope, bce)
        }
        CE::DataSomeValuesFrom { dp, dr } => {
            op("DataSomeValuesFrom", [iri(dp.0.as_ref()), range(dr, order)])
        }
        CE::DataAllValuesFrom { dp, dr } => {
            op("DataAllValuesFrom", [iri(dp.0.as_ref()), range(dr, order)])
        }
        CE::DataHasValue { dp, l } => op("DataHasValue", [iri(dp.0.as_ref()), literal(l)]),
        CE::DataMinCardinality { n, dp, dr } => {
            data_card("DataMinCardinality", *n, dp.0.as_ref(), dr)
        }
        CE::DataMaxCardinality { n, dp, dr } => {
            data_card("DataMaxCardinality", *n, dp.0.as_ref(), dr)
        }
        CE::DataExactCardinality { n, dp, dr } => {
            data_card("DataExactCardinality", *n, dp.0.as_ref(), dr)
        }
    }
}
