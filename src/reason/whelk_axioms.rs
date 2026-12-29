//! The axioms the EL reasoner holds, in the order it goes through them.
//!
//! The reasoner reads an ontology into a set of axioms of its own: inclusions of
//! concepts, of properties and of chains of two, ranges, and rules for what an axiom
//! about properties says of the named individuals. It gathers them in a hash table
//! ([`crate::hash_trie::table_order`]) and then holds them in a persistent set
//! ([`PersistentSet`]). So the few axioms of a small ontology are in the order of the
//! table, and those of a larger one in the order of the trie. What the reasoner takes
//! out of a set, the inclusions among its axioms and the concepts those name, goes into
//! another such set in the order it is met.

use std::collections::{HashMap, HashSet};

use horned_owl::model::{
    Atom, Component, IArgument, Individual, ObjectPropertyExpression as OPE, RcStr, SubObjectPropertyExpression as SOPE,
};
use whelk::whelk::model::{ConceptData, ConceptId, Interner, TranslatedOntology};

use super::whelk_order::{concept_hash, product_hash};
use crate::hash_trie::{table_order, PersistentSet, SMALL_SET};
use crate::model::Model;
use crate::owlapi_hash::java_string_hash;

/// What the name of the property made for the first two steps of a longer chain begins
/// with; the names of the two follow.
const COMPOSITION: &str = "http://whelk.geneontology.org/composition_role/";
const SAME_AS: &str = "http://www.w3.org/2002/07/owl#sameAs";
const DIFFERENT_FROM: &str = "http://www.w3.org/2002/07/owl#differentFrom";

/// The argument of an atom of a rule.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Term {
    Variable(String),
    /// An individual, by its IRI, and its nominal.
    Individual(String, ConceptId),
}

/// An atom of a rule.
#[derive(Clone, PartialEq, Eq, Hash)]
enum RuleAtom {
    Concept(ConceptId, Term),
    Role(String, Term, Term),
    Same(Term, Term),
}

/// An axiom the reasoner holds.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Axiom {
    /// `sub ⊑ sup`.
    Inclusion(ConceptId, ConceptId),
    RoleInclusion(String, String),
    /// `first ∘ second ⊑ third`.
    Composition(String, String, String),
    Range(String, ConceptId),
    Rule { body: Vec<RuleAtom>, head: Vec<RuleAtom> },
}

/// The concept hashes known so far, by concept.
type Hashes = HashMap<ConceptId, i32>;

/// The axioms the reasoner holds, each once.
pub(super) struct HeldAxioms(Vec<Axiom>);

impl HeldAxioms {
    /// What the reasoner reads in `model`, whose concept inclusions and ranges are
    /// `translated`'s.
    pub(super) fn read(model: &Model, translated: &mut TranslatedOntology) -> HeldAxioms {
        let mut held = Reading { axioms: Vec::new(), interner: &mut translated.interner };
        held.axioms.extend(translated.concept_inclusions.iter().map(|ci| Axiom::Inclusion(ci.subclass, ci.superclass)));
        for r in &translated.role_ranges {
            let role = held.interner.role_name(r.role).to_string();
            held.rule([role_atom(&role, var("x1"), var("x2"))], [RuleAtom::Concept(r.range, var("x2"))]);
            held.axioms.push(Axiom::Range(role, r.range));
        }
        for ac in crate::reason::owl_axioms(model).iter() {
            held.property_axiom(&ac.component);
        }
        let mut seen = HashSet::new();
        held.axioms.retain(|a| seen.insert(a.clone()));
        HeldAxioms(held.axioms)
    }

    /// The inclusions among the axioms and those the reasoner adds for its rules, in
    /// the order it goes through them.
    ///
    /// For a rule it adds that each concept it tests that is an expression, and each
    /// class and individual it names, is below `owl:Thing`.
    pub(super) fn inclusions(&self, interner: &Interner, hashes: &mut Hashes) -> PersistentSet<(ConceptId, ConceptId)> {
        let few = self.0.len() <= SMALL_SET;
        let mut inclusions = Vec::new();
        let mut tested = Vec::new();
        let mut entities = Vec::new();
        for axiom in &self.0 {
            match axiom {
                Axiom::Inclusion(sub, sup) => inclusions.push((*sub, *sup)),
                Axiom::Rule { body, head } => {
                    tested.extend(body.iter().filter_map(|a| match a {
                        RuleAtom::Concept(c, _) if !super::whelk::is_class(interner, *c) => Some(*c),
                        _ => None,
                    }));
                    let named = body.iter().chain(head).flat_map(|a| atom_signature(interner, a, hashes));
                    entities.extend(named);
                }
                _ => {}
            }
        }
        let mut hashed = |(sub, sup): (ConceptId, ConceptId)| {
            let fields = [concept_hash(interner, sub, hashes), concept_hash(interner, sup, hashes)];
            ((sub, sup), product_hash("ConceptInclusion", &fields))
        };
        let mut inclusions: Vec<_> = inclusions.into_iter().map(&mut hashed).collect();
        if few {
            let hashes: HashMap<_, _> = inclusions.iter().copied().collect();
            inclusions = table_order(inclusions).into_iter().map(|i| (i, hashes[&i])).collect();
        }
        let named = PersistentSet::of(!few, entities);
        let named = named.members().iter().filter_map(|e| match e {
            Entity::Concept(c) | Entity::Individual(_, c) => Some(*c),
            Entity::Role(_) => None,
        });
        inclusions.extend(tested.into_iter().chain(named).map(|c| (c, interner.top())).map(&mut hashed));
        PersistentSet::of(!few, inclusions)
    }
}

/// The named classes and the individuals `inclusions` name, in the order the reasoner
/// goes through them, starting from each in turn.
pub(super) fn concepts(
    interner: &Interner,
    inclusions: &PersistentSet<(ConceptId, ConceptId)>,
    hashes: &mut Hashes,
) -> Vec<ConceptId> {
    let mut hashed = |c: ConceptId| (c, concept_hash(interner, c, hashes));
    let sides = inclusions.members().iter().flat_map(|&(sub, sup)| [sub, sup]).map(&mut hashed);
    let sides = PersistentSet::of(inclusions.is_trie(), sides);
    let parts = sides.members().iter().flat_map(|&c| concept_parts(interner, c)).map(&mut hashed);
    let parts = PersistentSet::of(sides.is_trie(), parts);
    let starts = parts.members().iter().copied().filter(|&c| {
        super::whelk::is_class(interner, c) || matches!(interner.concept_data(c), ConceptData::Nominal(_))
    });
    PersistentSet::of(parts.is_trie(), starts.map(&mut hashed)).into_members()
}

/// The concepts `c` is made of, itself among them, in the order the reasoner meets
/// them.
fn concept_parts(interner: &Interner, c: ConceptId) -> Vec<ConceptId> {
    let mut parts = match interner.concept_data(c) {
        ConceptData::Conjunction { left, right } => {
            [concept_parts(interner, *left), concept_parts(interner, *right)].concat()
        }
        ConceptData::Disjunction(operands) => operands.iter().flat_map(|&o| concept_parts(interner, o)).collect(),
        ConceptData::ExistentialRestriction { concept, .. }
        | ConceptData::RoleTarget { concept, .. }
        | ConceptData::Complement(concept) => concept_parts(interner, *concept),
        ConceptData::AtomicConcept(_) | ConceptData::Nominal(_) | ConceptData::SelfRestriction(_) => Vec::new(),
    };
    parts.push(c);
    parts
}

/// Something a rule names.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Entity {
    Concept(ConceptId),
    /// An individual, by the hash of its name, and its nominal.
    Individual(i32, ConceptId),
    /// A property, by its hash.
    Role(i32),
}

impl Entity {
    fn hash(self, interner: &Interner, hashes: &mut Hashes) -> i32 {
        match self {
            Entity::Concept(c) => concept_hash(interner, c, hashes),
            Entity::Individual(hash, _) | Entity::Role(hash) => hash,
        }
    }
}

/// What `atom` names, each with its hash, in the order the reasoner meets it.
fn atom_signature(interner: &Interner, atom: &RuleAtom, hashes: &mut Hashes) -> Vec<(Entity, i32)> {
    let term = |t: &Term| match t {
        Term::Variable(_) => None,
        Term::Individual(_, nominal) => Some(Entity::Individual(term_hash(t), *nominal)),
    };
    let entities: Vec<Entity> = match atom {
        RuleAtom::Concept(c, t) => concept_parts(interner, *c)
            .into_iter()
            .filter_map(|c| match interner.concept_data(c) {
                ConceptData::Nominal(i) => Some(Entity::Individual(name_hash("Individual", interner.individual_name(*i)), c)),
                ConceptData::ExistentialRestriction { role, .. } | ConceptData::SelfRestriction(role) => {
                    Some(Entity::Role(name_hash("Role", interner.role_name(*role))))
                }
                _ => super::whelk::is_class(interner, c).then_some(Entity::Concept(c)),
            })
            .chain(term(t))
            .collect(),
        RuleAtom::Role(role, from, to) => {
            term(from).into_iter().chain(term(to)).chain([Entity::Role(name_hash("Role", role))]).collect()
        }
        RuleAtom::Same(a, b) => term(a).into_iter().chain(term(b)).collect(),
    };
    entities.into_iter().map(|e| (e, e.hash(interner, hashes))).collect()
}

fn name_hash(kind: &str, name: &str) -> i32 {
    product_hash(kind, &[java_string_hash(name)])
}

fn term_hash(t: &Term) -> i32 {
    match t {
        Term::Variable(v) => name_hash("Variable", v),
        Term::Individual(i, _) => name_hash("Individual", i),
    }
}

fn var(name: &str) -> Term {
    Term::Variable(name.to_string())
}

fn role_atom(role: &str, from: Term, to: Term) -> RuleAtom {
    RuleAtom::Role(role.to_string(), from, to)
}

/// The IRI of the property `ope` names, where it is no inverse.
fn named(ope: &OPE<RcStr>) -> Option<&str> {
    match ope {
        OPE::ObjectProperty(p) => Some(p.0.as_ref()),
        OPE::InverseObjectProperty(_) => None,
    }
}

struct Reading<'a> {
    axioms: Vec<Axiom>,
    interner: &'a mut Interner,
}

impl Reading<'_> {
    fn rule(&mut self, body: impl IntoIterator<Item = RuleAtom>, head: impl IntoIterator<Item = RuleAtom>) {
        self.axioms.push(Axiom::Rule { body: body.into_iter().collect(), head: head.into_iter().collect() });
    }

    /// `steps ⊑ sup` for two steps or more: the first two compose to `sup`, or where
    /// more follow to a property of their own, which stands for them in the rest.
    fn chain(&mut self, steps: &[&str], sup: &str) {
        let [first, second, rest @ ..] = steps else { return };
        let made = format!("{COMPOSITION}{first}{second}");
        let whole = if rest.is_empty() { sup } else { made.as_str() };
        self.axioms.push(Axiom::Composition(first.to_string(), second.to_string(), whole.to_string()));
        self.rule(
            [role_atom(first, var("x"), var("x1")), role_atom(second, var("x1"), var("x2"))],
            [role_atom(whole, var("x"), var("x2"))],
        );
        if !rest.is_empty() {
            let steps: Vec<&str> = [whole].into_iter().chain(rest.iter().copied()).collect();
            self.chain(&steps, sup);
        }
    }

    /// The axioms the reasoner reads an axiom about properties, a negative assertion or
    /// a rule as, those its translation holds apart.
    fn property_axiom(&mut self, axiom: &Component<RcStr>) {
        let nothing = self.interner.bottom();
        let clash = |v: &str| RuleAtom::Concept(nothing, var(v));
        match axiom {
            Component::SubObjectPropertyOf(s) => {
                let Some(sup) = named(&s.sup) else { return };
                match &s.sub {
                    SOPE::ObjectPropertyExpression(sub) => {
                        let Some(sub) = named(sub) else { return };
                        self.axioms.push(Axiom::RoleInclusion(sub.to_string(), sup.to_string()));
                        self.rule([role_atom(sub, var("x1"), var("x2"))], [role_atom(sup, var("x1"), var("x2"))]);
                    }
                    SOPE::ObjectPropertyChain(steps) => {
                        if let Some(steps) = steps.iter().map(named).collect::<Option<Vec<_>>>() {
                            self.chain(&steps, sup);
                        }
                    }
                }
            }
            Component::EquivalentObjectProperties(e) => {
                let properties: Vec<&str> = e.0.iter().filter_map(named).collect();
                for a in &properties {
                    for b in properties.iter().filter(|b| *b != a) {
                        self.axioms.push(Axiom::RoleInclusion(a.to_string(), b.to_string()));
                        self.rule([role_atom(a, var("x"), var("y"))], [role_atom(b, var("x"), var("y"))]);
                    }
                }
            }
            Component::DisjointObjectProperties(d) => {
                let atom = |ope: &OPE<RcStr>| match ope {
                    OPE::ObjectProperty(p) => role_atom(p.0.as_ref(), var("x"), var("y")),
                    OPE::InverseObjectProperty(p) => role_atom(p.0.as_ref(), var("y"), var("x")),
                };
                for (i, first) in d.0.iter().enumerate() {
                    for second in &d.0[i + 1..] {
                        self.rule([atom(first), atom(second)], [clash("x"), clash("y")]);
                    }
                }
            }
            Component::TransitiveObjectProperty(t) => {
                let Some(p) = named(&t.0) else { return };
                self.axioms.push(Axiom::Composition(p.to_string(), p.to_string(), p.to_string()));
                self.rule(
                    [role_atom(p, var("x1"), var("x2")), role_atom(p, var("x2"), var("x3"))],
                    [role_atom(p, var("x1"), var("x3"))],
                );
            }
            Component::FunctionalObjectProperty(f) => {
                let Some(p) = named(&f.0) else { return };
                self.rule(
                    [role_atom(p, var("x"), var("y1")), role_atom(p, var("x"), var("y2"))],
                    [RuleAtom::Same(var("y1"), var("y2"))],
                );
            }
            Component::InverseFunctionalObjectProperty(f) => {
                let Some(p) = named(&f.0) else { return };
                self.rule(
                    [role_atom(p, var("x1"), var("y")), role_atom(p, var("x2"), var("y"))],
                    [RuleAtom::Same(var("x1"), var("x2"))],
                );
            }
            Component::IrreflexiveObjectProperty(i) => {
                let Some(p) = named(&i.0) else { return };
                self.rule([role_atom(p, var("x"), var("x"))], [clash("x")]);
            }
            Component::SymmetricObjectProperty(s) => {
                let Some(p) = named(&s.0) else { return };
                self.rule([role_atom(p, var("x"), var("y"))], [role_atom(p, var("y"), var("x"))]);
            }
            Component::AsymmetricObjectProperty(a) => {
                let Some(p) = named(&a.0) else { return };
                self.rule(
                    [role_atom(p, var("x"), var("y")), role_atom(p, var("y"), var("x"))],
                    [clash("x"), clash("y")],
                );
            }
            Component::InverseObjectProperties(i) => {
                let (Some(p), Some(q)) = (named(&i.0), named(&i.1)) else { return };
                for (a, b) in [(p, q), (q, p)] {
                    self.rule([role_atom(a, var("x1"), var("x2"))], [role_atom(b, var("x2"), var("x1"))]);
                }
            }
            Component::NegativeObjectPropertyAssertion(n) => {
                let (Some(p), Individual::Named(from), Individual::Named(to)) = (named(&n.ope), &n.from, &n.to) else {
                    return;
                };
                let (from, to) = (self.individual(from.0.as_ref()), self.individual(to.0.as_ref()));
                self.rule(
                    [role_atom(p, from.clone(), to.clone())],
                    [RuleAtom::Concept(nothing, from), RuleAtom::Concept(nothing, to)],
                );
            }
            Component::Rule(r) => {
                let body = r.body.iter().map(|a| self.atom(a)).collect::<Option<Vec<_>>>();
                let head = r.head.iter().map(|a| self.atom(a)).collect::<Option<Vec<_>>>();
                if let (Some(body), Some(head)) = (body, head) {
                    self.rule(body, head);
                }
            }
            _ => {}
        }
    }

    /// The individual named `iri`, which the reasoner then has a concept for.
    fn individual(&mut self, iri: &str) -> Term {
        let individual = self.interner.intern_individual(iri);
        Term::Individual(iri.to_string(), self.interner.intern_concept(ConceptData::Nominal(individual)))
    }

    /// An atom of a rule; `None` for one the reasoner does not read, which leaves the
    /// whole rule out.
    fn atom(&mut self, atom: &Atom<RcStr>) -> Option<RuleAtom> {
        let mut term = |arg: &IArgument<RcStr>| match arg {
            IArgument::Variable(v) => Some(var(v.0.as_ref())),
            IArgument::Individual(Individual::Named(n)) => Some(self.individual(n.0.as_ref())),
            IArgument::Individual(Individual::Anonymous(_)) => None,
        };
        Some(match atom {
            Atom::ClassAtom { pred, arg } => {
                let t = term(arg)?;
                RuleAtom::Concept(super::whelk::convert(pred, self.interner)?, t)
            }
            Atom::ObjectPropertyAtom { pred, args } => {
                let (from, to) = (term(&args.0)?, term(&args.1)?);
                match pred {
                    OPE::ObjectProperty(p) => role_atom(p.0.as_ref(), from, to),
                    OPE::InverseObjectProperty(p) => role_atom(p.0.as_ref(), to, from),
                }
            }
            Atom::SameIndividualAtom(a, b) => role_atom(SAME_AS, term(a)?, term(b)?),
            Atom::DifferentIndividualsAtom(a, b) => role_atom(DIFFERENT_FROM, term(a)?, term(b)?),
            _ => return None,
        })
    }
}
