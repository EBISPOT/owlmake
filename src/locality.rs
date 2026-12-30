//! Syntactic locality: which axioms say nothing about a signature.
//!
//! An axiom is local to a signature when it holds whatever the signature's
//! entities mean, once every other class and property is read as empty
//! (⊥-locality) or as everything (⊤-locality). A module is what is left when the
//! local axioms go. The rules are syntactic, so they call some tautologies
//! non-local, and a module holds those too; which ones is what decides a
//! module's axioms, so each rule here is exactly as wide as it says.

use horned_owl::model::{ClassExpression as CE, Component, DataProperty, DataRange as DR, RcStr};
use horned_owl::model::{ObjectPropertyExpression as OPE, SubObjectPropertyExpression as SOPE};

use crate::extract::Sigma;
use crate::io::lone_members::is_of_one;
use crate::sig::kind;

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

/// What a class or property outside the signature is read as: nothing (⊥) or
/// everything (⊤).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Locality {
    Bot,
    Top,
}

/// The entities a module is about, and how the others are read.
#[derive(Clone, Copy)]
pub(crate) struct Reading<'a> {
    pub sigma: &'a Sigma,
    pub locality: Locality,
}

/// Whether the members of a set share nothing, whatever those that are not `empty` hold: one
/// of them at most is not. What is apart from itself is empty, so the only member of a set has
/// to be.
fn are_apart<T: PartialEq>(members: &[T], empty: impl Fn(&T) -> bool) -> bool {
    let mut others = members.iter().filter(|member| !empty(member));
    match others.next() {
        None => true,
        Some(one) => others.all(|other| other == one) && !is_of_one(members),
    }
}

impl Reading<'_> {
    fn bot(&self) -> bool {
        self.locality == Locality::Bot
    }

    /// Whether the property `ope` names, itself or by its inverse, is outside the
    /// signature.
    fn outside(&self, ope: &OPE<RcStr>) -> bool {
        let (OPE::ObjectProperty(p) | OPE::InverseObjectProperty(p)) = ope;
        !self.sigma.has(kind::OBJECT_PROPERTY, p.0.as_ref())
    }

    fn data_outside(&self, dp: &DataProperty<RcStr>) -> bool {
        !self.sigma.has(kind::DATA_PROPERTY, dp.0.as_ref())
    }

    /// Whether `comp` is local. Declarations, annotations and metadata are, and
    /// so are the axioms no rule looks into: a datatype definition, a key, and
    /// same and different individuals.
    pub fn is_local(&self, comp: &Component<RcStr>) -> bool {
        match comp {
            Component::SubClassOf(ax) => self.is_bot(&ax.sub) || self.is_top(&ax.sup),
            Component::EquivalentClasses(ax) => {
                is_of_one(&ax.0) || ax.0.iter().all(|c| self.is_bot(c)) || ax.0.iter().all(|c| self.is_top(c))
            }
            Component::DisjointClasses(ax) => are_apart(&ax.0, |c| self.is_bot(c)),
            // The class is outside the signature, and the parts are all empty, or
            // under ⊤ one of them is everything.
            Component::DisjointUnion(ax) => {
                let mut parts = ax.1.iter().filter(|part| !self.is_bot(part));
                let all_but_one = match parts.next() {
                    None => true,
                    Some(part) => !self.bot() && self.is_top(part) && parts.all(|other| other == part),
                };
                !self.sigma.has(kind::CLASS, ax.0 .0.as_ref()) && all_but_one
            }

            Component::SubObjectPropertyOf(ax) => match (&ax.sub, self.bot()) {
                (_, false) => self.outside(&ax.sup),
                (SOPE::ObjectPropertyExpression(sub), true) => self.outside(sub),
                (SOPE::ObjectPropertyChain(chain), true) => chain.iter().any(|p| self.outside(p)),
            },
            Component::EquivalentObjectProperties(ax) => is_of_one(&ax.0) || ax.0.iter().all(|p| self.outside(p)),
            Component::DisjointObjectProperties(ax) => self.bot() && are_apart(&ax.0, |p| self.outside(p)),
            Component::InverseObjectProperties(ax) => self.outside(&ax.0) && self.outside(&ax.1),
            Component::ObjectPropertyDomain(ax) => (self.bot() && self.outside(&ax.ope)) || self.is_top(&ax.ce),
            Component::ObjectPropertyRange(ax) => (self.bot() && self.outside(&ax.ope)) || self.is_top(&ax.ce),
            // The empty property and the one that relates everything are both
            // transitive and symmetric. Only the second is reflexive, and only
            // the first is any of the rest.
            Component::TransitiveObjectProperty(ax) => self.outside(&ax.0),
            Component::SymmetricObjectProperty(ax) => self.outside(&ax.0),
            Component::ReflexiveObjectProperty(ax) => !self.bot() && self.outside(&ax.0),
            Component::AsymmetricObjectProperty(ax) => self.bot() && self.outside(&ax.0),
            Component::FunctionalObjectProperty(ax) => self.bot() && self.outside(&ax.0),
            Component::InverseFunctionalObjectProperty(ax) => self.bot() && self.outside(&ax.0),
            Component::IrreflexiveObjectProperty(ax) => self.bot() && self.outside(&ax.0),

            Component::SubDataPropertyOf(ax) => self.data_outside(if self.bot() { &ax.sub } else { &ax.sup }),
            Component::EquivalentDataProperties(ax) => is_of_one(&ax.0) || ax.0.iter().all(|p| self.data_outside(p)),
            Component::DisjointDataProperties(ax) => self.bot() && are_apart(&ax.0, |p| self.data_outside(p)),
            Component::DataPropertyDomain(ax) => (self.bot() && self.data_outside(&ax.dp)) || self.is_top(&ax.ce),
            Component::DataPropertyRange(ax) => (self.bot() && self.data_outside(&ax.dp)) || is_top_datatype(&ax.dr),
            Component::FunctionalDataProperty(ax) => self.bot() && self.data_outside(&ax.0),

            // An assertion says that a property relates two things, which the
            // empty property does not, and a negative one that it does not, which
            // the one that relates everything does.
            Component::ClassAssertion(ax) => self.is_top(&ax.ce),
            Component::ObjectPropertyAssertion(ax) => !self.bot() && self.outside(&ax.ope),
            Component::DataPropertyAssertion(ax) => !self.bot() && self.data_outside(&ax.dp),
            Component::NegativeObjectPropertyAssertion(ax) => self.bot() && self.outside(&ax.ope),
            Component::NegativeDataPropertyAssertion(ax) => self.bot() && self.data_outside(&ax.dp),

            Component::Rule(_) => false,
            _ => true,
        }
    }

    /// Whether `ce` is read as empty.
    fn is_bot(&self, ce: &CE<RcStr>) -> bool {
        let bot = self.bot();
        match ce {
            CE::Class(c) => {
                let iri = c.0.as_ref();
                iri == OWL_NOTHING || (bot && iri != OWL_THING && !self.sigma.has(kind::CLASS, iri))
            }
            CE::ObjectIntersectionOf(parts) => parts.iter().any(|part| self.is_bot(part)),
            CE::ObjectUnionOf(parts) => parts.iter().all(|part| self.is_bot(part)),
            CE::ObjectComplementOf(inner) => self.is_top(inner),
            CE::ObjectOneOf(individuals) => individuals.is_empty(),
            CE::ObjectSomeValuesFrom { ope, bce } => (bot && self.outside(ope)) || self.is_bot(bce),
            CE::ObjectAllValuesFrom { ope, bce } => !bot && self.outside(ope) && self.is_bot(bce),
            CE::ObjectHasValue { ope, .. } | CE::ObjectHasSelf(ope) => bot && self.outside(ope),
            CE::ObjectMinCardinality { n, ope, bce } => *n > 0 && ((bot && self.outside(ope)) || self.is_bot(bce)),
            CE::ObjectMaxCardinality { n, ope, bce } => !bot && *n > 0 && self.outside(ope) && self.is_top(bce),
            CE::ObjectExactCardinality { n, ope, bce } => {
                *n > 0 && (self.is_bot(bce) || (self.outside(ope) && (bot || self.is_top(bce))))
            }
            CE::DataSomeValuesFrom { dp, .. } | CE::DataHasValue { dp, .. } => bot && self.data_outside(dp),
            CE::DataAllValuesFrom { dp, dr } => !bot && self.data_outside(dp) && !is_top_datatype(dr),
            CE::DataMinCardinality { n, dp, .. } => bot && *n > 0 && self.data_outside(dp),
            CE::DataMaxCardinality { n, dp, dr } => !bot && self.data_outside(dp) && is_builtin(dr, *n > 1),
            CE::DataExactCardinality { n, dp, dr } => {
                self.data_outside(dp) && if bot { *n > 0 } else { is_builtin(dr, *n > 0) }
            }
        }
    }

    /// Whether `ce` is read as everything.
    fn is_top(&self, ce: &CE<RcStr>) -> bool {
        let bot = self.bot();
        match ce {
            CE::Class(c) => {
                let iri = c.0.as_ref();
                iri == OWL_THING || (!bot && iri != OWL_NOTHING && !self.sigma.has(kind::CLASS, iri))
            }
            CE::ObjectIntersectionOf(parts) => parts.iter().all(|part| self.is_top(part)),
            CE::ObjectUnionOf(parts) => parts.iter().any(|part| self.is_top(part)),
            CE::ObjectComplementOf(inner) => self.is_bot(inner),
            CE::ObjectOneOf(_) => false,
            CE::ObjectSomeValuesFrom { ope, bce } => !bot && self.outside(ope) && self.is_top(bce),
            CE::ObjectAllValuesFrom { ope, bce } => (bot && self.outside(ope)) || self.is_top(bce),
            CE::ObjectHasValue { ope, .. } | CE::ObjectHasSelf(ope) => !bot && self.outside(ope),
            CE::ObjectMinCardinality { n, ope, bce } => {
                *n == 0 || (!bot && self.outside(ope) && self.is_top(bce))
            }
            CE::ObjectMaxCardinality { ope, bce, .. } => (bot && self.outside(ope)) || self.is_bot(bce),
            CE::ObjectExactCardinality { n, ope, bce } => {
                *n == 0 && ((bot && self.outside(ope)) || self.is_bot(bce))
            }
            CE::DataSomeValuesFrom { dp, dr } => !bot && self.data_outside(dp) && is_builtin(dr, false),
            CE::DataAllValuesFrom { dp, dr } => (bot && self.data_outside(dp)) || is_top_datatype(dr),
            CE::DataHasValue { dp, .. } => !bot && self.data_outside(dp),
            CE::DataMinCardinality { n, dp, dr } => {
                *n == 0 || (!bot && self.data_outside(dp) && is_builtin(dr, *n > 1))
            }
            CE::DataMaxCardinality { dp, .. } => bot && self.data_outside(dp),
            CE::DataExactCardinality { n, dp, .. } => bot && *n == 0 && self.data_outside(dp),
        }
    }
}

fn is_top_datatype(dr: &DR<RcStr>) -> bool {
    matches!(dr, DR::Datatype(d) if d.0.as_ref() == "http://www.w3.org/2000/01/rdf-schema#Literal")
}

/// Whether `dr` is a built-in datatype, and an infinite one if `without_end`.
fn is_builtin(dr: &DR<RcStr>, without_end: bool) -> bool {
    const FINITE: [&str; 12] = [
        "language", "long", "int", "short", "byte", "unsignedLong", "unsignedInt", "unsignedShort", "unsignedByte",
        "double", "float", "boolean",
    ];
    let DR::Datatype(d) = dr else { return false };
    let iri = d.0.as_ref();
    let finite =
        iri.strip_prefix("http://www.w3.org/2001/XMLSchema#").is_some_and(|name| FINITE.contains(&name));
    let builtin = crate::io::owlrdf::is_builtin_datatype(iri)
        || iri == "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString";
    builtin && !(without_end && finite)
}
