//! Reading property chains as HermiT does, for a build that reproduces what it loses
//! ([`Behaviour::HermitLosesChains`](crate::emulation::Behaviour::HermitLosesChains)).
//!
//! What the chains say of a property is its words: the properties one after another that
//! together lead where the property does. HermiT loses some of them, and which depends on
//! the names of the properties ([`automata`]). [`reproduce`] states the words it is left
//! with in an ontology that has no chain, so that a reasoner that loses none reads them:
//! a restriction by a property with words of its own becomes a class for each state on the
//! way through a word, and an axiom for each step from one state to the next.

mod automata;

use std::collections::{BTreeSet, HashMap, HashSet};

use hermit_rs::structural::{
    BuiltInPropertyManager, ExpressionManager, OWLAxioms, OWLNormalization, ObjectPropertyInclusionManager,
};
use horned_owl::model as ho;
use horned_owl::model::{ArcStr, Build, MutableOntology};
use horned_owl::ontology::set::SetOntology;
use horned_owl::visitor::immutable::{Visit, Walk};

use automata::{Role, RoleBox, Words, TOP};

type Axioms = SetOntology<ArcStr>;
type Axiom = ho::Component<ArcStr>;
type Class = ho::ClassExpression<ArcStr>;
type Property = ho::ObjectPropertyExpression<ArcStr>;

const BOTTOM: &str = "http://www.w3.org/2002/07/owl#bottomObjectProperty";
const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

/// `ont` as HermiT reads it, without a chain and without a transitive property. An
/// ontology that has neither is as it was, and so is one HermiT refuses for the way it
/// uses a property with chains, or comes to no end with.
///
/// With it comes what says which individuals are related ([`Chains::of_individuals`]).
pub(super) fn reproduce(ont: Axioms) -> (Axioms, Option<Chains>) {
    if !ont.iter().any(|ac| is_chain(&ac.component)) || !is_taken(&ont) {
        return (ont, None);
    }
    let Some(chains) = Chains::of(&role_box(&ont)) else { return (ont, None) };
    let mut rewriter = Rewriter::new(chains);
    let mut read = SetOntology::new();
    for ac in ont {
        match rewriter.axiom(&ac.component) {
            None => {
                read.insert(ac);
            }
            Some(axioms) => axioms.into_iter().for_each(|axiom| {
                read.insert(axiom);
            }),
        }
    }
    rewriter.of_bottom();
    for axiom in rewriter.axioms {
        read.insert(axiom);
    }
    (read, Some(rewriter.chains))
}

/// The properties of a chain, or of a transitive property.
fn chained(axiom: &Axiom) -> Option<Vec<&Property>> {
    match axiom {
        Axiom::TransitiveObjectProperty(ax) => Some(vec![&ax.0]),
        Axiom::SubObjectPropertyOf(ax) => match &ax.sub {
            ho::SubObjectPropertyExpression::ObjectPropertyChain(chain) if chain.len() > 1 => {
                Some(chain.iter().chain([&ax.sup]).collect())
            }
            _ => None,
        },
        _ => None,
    }
}

fn is_chain(axiom: &Axiom) -> bool {
    chained(axiom).is_some()
}

fn named(property: &Property) -> &str {
    match property {
        ho::ObjectPropertyExpression::ObjectProperty(p) | ho::ObjectPropertyExpression::InverseObjectProperty(p) => &p.0,
    }
}

fn is_inverse(property: &Property) -> bool {
    matches!(property, ho::ObjectPropertyExpression::InverseObjectProperty(_))
}

fn is(property: &Property, iri: &str) -> bool {
    !is_inverse(property) && named(property) == iri
}

/// Whether the reasoner takes the properties as `ont` uses them: no chain leads from a
/// property back to it, and one with chains stands in no restriction by number or `Self`
/// and in no axiom that allows it none.
fn is_taken(ont: &Axioms) -> bool {
    #[derive(Default)]
    struct Counts(bool);
    impl Visit<ArcStr> for Counts {
        fn visit_class_expression(&mut self, ce: &Class) {
            self.0 |= matches!(
                ce,
                Class::ObjectMinCardinality { .. }
                    | Class::ObjectMaxCardinality { .. }
                    | Class::ObjectExactCardinality { .. }
                    | Class::ObjectHasSelf(_)
            );
        }
    }
    let concerns = |axiom: &Axiom| match axiom {
        Axiom::SubObjectPropertyOf(_)
        | Axiom::EquivalentObjectProperties(_)
        | Axiom::DisjointObjectProperties(_)
        | Axiom::InverseObjectProperties(_)
        | Axiom::FunctionalObjectProperty(_)
        | Axiom::InverseFunctionalObjectProperty(_)
        | Axiom::IrreflexiveObjectProperty(_)
        | Axiom::SymmetricObjectProperty(_)
        | Axiom::AsymmetricObjectProperty(_)
        | Axiom::TransitiveObjectProperty(_) => true,
        axiom => {
            let mut counts = Walk::new(Counts::default());
            counts.component(axiom);
            counts.into_visit().0
        }
    };
    let concerned: Axioms = ont.iter().filter(|ac| concerns(&ac.component)).cloned().collect();
    let mut normalization = OWLNormalization::new(OWLAxioms::new(), 0);
    if normalization.process_ontology(&concerned).is_err() {
        return false;
    }
    let mut axioms = normalization.into_axioms();
    BuiltInPropertyManager::new().axiomatize_built_in_properties_as_needed(&mut axioms);
    ObjectPropertyInclusionManager::new(&mut axioms).and_then(|roles| roles.rewrite_axioms(&mut axioms, 0)).is_ok()
}

/// Whether an axiom of `ont` says something of the property that relates everything.
fn uses_top(ont: &Axioms) -> bool {
    #[derive(Default)]
    struct Top(bool);
    impl Visit<ArcStr> for Top {
        fn visit_object_property(&mut self, p: &ho::ObjectProperty<ArcStr>) {
            self.0 |= &*p.0 == TOP;
        }
    }
    ont.iter().any(|ac| match &ac.component {
        Axiom::DeclareObjectProperty(_) => false,
        Axiom::SubObjectPropertyOf(ax) if is(&ax.sup, TOP) => false,
        axiom => {
            let mut top = Walk::new(Top::default());
            top.component(axiom);
            top.into_visit().0
        }
    })
}

/// What `ont` says of the properties, in the order HermiT comes to it: axiom type by axiom
/// type. Those of one type it has in no order of their own where there are more than three,
/// and here they go by the names in them.
fn role_box(ont: &Axioms) -> RoleBox {
    let mut names = HashSet::from([TOP.to_string()]);
    for ac in ont.iter() {
        let mut name = |property: &Property| {
            names.insert(named(property).to_string());
        };
        match &ac.component {
            Axiom::SubObjectPropertyOf(ax) => {
                name(&ax.sup);
                match &ax.sub {
                    ho::SubObjectPropertyExpression::ObjectPropertyExpression(sub) => name(sub),
                    ho::SubObjectPropertyExpression::ObjectPropertyChain(chain) => chain.iter().for_each(name),
                }
            }
            Axiom::EquivalentObjectProperties(ax) => ax.0.iter().for_each(name),
            Axiom::InverseObjectProperties(ax) => {
                name(&ax.0);
                name(&ax.1);
            }
            Axiom::SymmetricObjectProperty(ax) => name(&ax.0),
            Axiom::TransitiveObjectProperty(ax) => name(&ax.0),
            _ => {}
        }
    }
    let mut roles = RoleBox::of(names);
    let role = |property: &Property| roles.role(named(property), is_inverse(property)).expect("a name put in above");

    let (mut transitive, mut below, mut symmetric, mut equal) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut inverses, mut chains) = (Vec::new(), Vec::new());
    for ac in ont.iter() {
        match &ac.component {
            Axiom::TransitiveObjectProperty(ax) => transitive.push(role(&ax.0)),
            Axiom::SubObjectPropertyOf(ax) if is(&ax.sup, TOP) => {}
            Axiom::SubObjectPropertyOf(ax) => match &ax.sub {
                ho::SubObjectPropertyExpression::ObjectPropertyExpression(sub) if is(sub, BOTTOM) => {}
                ho::SubObjectPropertyExpression::ObjectPropertyExpression(sub) => below.push((role(sub), role(&ax.sup))),
                ho::SubObjectPropertyExpression::ObjectPropertyChain(chain) if chain.iter().any(|p| is(p, BOTTOM)) => {}
                ho::SubObjectPropertyExpression::ObjectPropertyChain(chain) => {
                    chains.push((chain.iter().map(role).collect::<Vec<_>>(), role(&ax.sup)))
                }
            },
            Axiom::SymmetricObjectProperty(ax) => symmetric.push(role(&ax.0)),
            Axiom::EquivalentObjectProperties(ax) => {
                let mut equivalent: Vec<Role> = ax.0.iter().map(role).collect();
                equivalent.sort_by_key(|role| role.by_name());
                equivalent.dedup();
                equal.push(equivalent);
            }
            Axiom::InverseObjectProperties(ax) => {
                let (a, b) = (role(&ax.0), role(&ax.1));
                inverses.push(if a.by_name() <= b.by_name() { (a, b) } else { (b, a) });
            }
            _ => {}
        }
    }
    transitive.sort();
    below.sort();
    symmetric.sort();
    equal.sort();
    inverses.sort();
    chains.sort();

    roles.chains = transitive.into_iter().map(|role| (vec![role, role], role)).collect();
    roles.below = below;
    roles.below.extend(symmetric.into_iter().map(|role| (role, role.inverse())));
    for equal in equal.into_iter().filter(|equal| equal.len() > 1) {
        roles.below.extend(equal.windows(2).map(|two| (two[0], two[1])));
        roles.below.push((equal[equal.len() - 1], equal[0]));
    }
    roles.below.extend(inverses.iter().flat_map(|(a, b)| [(*a, b.inverse()), (*b, a.inverse())]));
    roles.inverses = inverses;
    for (chain, sup) in chains {
        match chain.as_slice() {
            [one] => roles.below.push((*one, sup)),
            _ => roles.chains.push((chain, sup)),
        }
    }
    if uses_top(ont) {
        let top = roles.top();
        roles.chains.push((vec![top, top], top));
        roles.below.push((top, top.inverse()));
    }
    roles
}

/// The words of the properties of an ontology.
#[derive(Clone)]
pub(super) struct Chains {
    /// The words of each property that has others than itself.
    words: HashMap<Property, Words>,
    /// The property of each role.
    properties: Vec<Property>,
    /// Each role that is said to be below another, and that other.
    below: Vec<(Role, Role)>,
    /// How many classes there are for the states of them.
    classes: usize,
}

impl Chains {
    /// `None` where HermiT comes to no end.
    fn of(roles: &RoleBox) -> Option<Chains> {
        let build = Build::new_arc();
        let properties: Vec<Property> = roles
            .names()
            .iter()
            .map(|name| build.object_property(name.as_str()))
            .flat_map(|p| {
                [
                    ho::ObjectPropertyExpression::ObjectProperty(p.clone()),
                    ho::ObjectPropertyExpression::InverseObjectProperty(p),
                ]
            })
            .collect();
        // The reasoner knows itself what the property that relates everything leads to.
        let words = automata::words(roles)?
            .into_iter()
            .filter(|(role, words)| role.name() != roles.top().name() && !words.is_only(*role))
            .map(|(role, words)| (properties[role.number()].clone(), words))
            .collect();
        Some(Chains { words, properties, below: roles.below.clone(), classes: 0 })
    }

    /// The properties said to be below `of`, step by step and by way of inverses, and `of`.
    fn below(&self, of: Role) -> BTreeSet<Role> {
        let mut found = BTreeSet::from([of]);
        let mut next = vec![of];
        while let Some(role) = next.pop() {
            for (sub, sup) in &self.below {
                let sub = match role {
                    _ if *sup == role => *sub,
                    _ if sup.inverse() == role => sub.inverse(),
                    _ => continue,
                };
                if found.insert(sub) {
                    next.push(sub);
                }
            }
        }
        found.retain(|role| !is_inverse(&self.properties[role.number()]));
        found
    }

    /// `ont`, which [`reproduce`] made, with a property more for each of `properties` that
    /// has words of its own or is above one that has. It relates the named individuals that
    /// one of the words leads from and to, those of the properties below it among them:
    /// HermiT finds what one of these has lost by way of the other. The second value has the
    /// property that stands for each.
    pub(super) fn of_individuals(&self, ont: &Axioms, properties: &[String]) -> (Axioms, HashMap<String, String>) {
        #[derive(Default)]
        struct Named(BTreeSet<ho::NamedIndividual<ArcStr>>);
        impl Visit<ArcStr> for Named {
            fn visit_named_individual(&mut self, i: &ho::NamedIndividual<ArcStr>) {
                self.0.insert(i.clone());
            }
        }
        let mut individuals = Walk::new(Named::default());
        ont.iter().for_each(|ac| individuals.component(&ac.component));
        let individuals = individuals.into_visit().0;

        let mut rewriter = Rewriter::new(self.clone());
        let build = Build::new_arc();
        let new = |iri: String| ho::ObjectPropertyExpression::ObjectProperty(build.object_property(iri));
        let led_by = |role: Role| new(format!("urn:owlmake:led-by#{}", role.number()));
        let mut stand_ins = HashMap::new();
        let mut leading = BTreeSet::new();
        for (number, property) in self.properties.iter().enumerate().filter(|(_, property)| !is_inverse(property)) {
            if !properties.iter().any(|iri| iri == named(property)) {
                continue;
            }
            let role = Role::numbered(number);
            let below: Vec<Role> = self.below(role).into_iter().filter(|role| self.has_words(*role)).collect();
            if below.is_empty() {
                continue;
            }
            let stand_in = new(format!("urn:owlmake:led-to#{number}"));
            stand_ins.insert(named(property).to_string(), named(&stand_in).to_string());
            for sub in below.iter().map(|role| led_by(*role)).chain([property.clone()]) {
                let sub = ho::SubObjectPropertyExpression::ObjectPropertyExpression(sub);
                rewriter.axioms.push(ho::SubObjectPropertyOf { sub, sup: stand_in.clone() }.into());
            }
            leading.extend(below);
        }
        for role in leading {
            for i in &individuals {
                let from = ho::Individual::Named(i.clone());
                let led_to = rewriter.new_class();
                let ce = rewriter.restriction(&self.properties[role.number()], led_to.clone(), true);
                rewriter.axioms.push(ho::ClassAssertion { ce, i: from.clone() }.into());
                let to = ho::IArgument::Variable(build.variable("urn:swrl:var#to"));
                let body = vec![ho::Atom::ClassAtom { pred: led_to, arg: to.clone() }];
                let args = (ho::IArgument::Individual(from), to);
                let head = vec![ho::Atom::ObjectPropertyAtom { pred: led_by(role), args }];
                rewriter.axioms.push(ho::Rule { head, body }.into());
            }
        }
        let mut ont = ont.clone();
        for axiom in rewriter.axioms {
            ont.insert(axiom);
        }
        (ont, stand_ins)
    }

    fn has_words(&self, role: Role) -> bool {
        self.words.contains_key(&self.properties[role.number()])
    }
}

/// States what the words of the properties say of the restrictions by them.
struct Rewriter {
    chains: Chains,
    build: Build<ArcStr>,
    simple: ExpressionManager,
    /// The class of the first state of a property's words, by the property and the class of
    /// all they lead to.
    made: HashMap<(Property, Class), Class>,
    axioms: Vec<Axiom>,
}

impl Rewriter {
    fn new(chains: Chains) -> Rewriter {
        Rewriter {
            chains,
            build: Build::new_arc(),
            simple: ExpressionManager::new(),
            made: HashMap::new(),
            axioms: Vec::new(),
        }
    }

    fn thing(&self) -> Class {
        Class::Class(self.build.class(OWL_THING))
    }

    fn nothing(&self) -> Class {
        Class::Class(self.build.class(OWL_NOTHING))
    }

    fn new_class(&mut self) -> Class {
        self.chains.classes += 1;
        Class::Class(self.build.class(format!("internal:chain#{}", self.chains.classes)))
    }

    fn below(&mut self, sub: Class, sup: Class) {
        self.axioms.push(ho::SubClassOf { sub, sup }.into());
    }

    /// The axioms that say what `axiom` does, and `None` where it stands as it is.
    fn axiom(&mut self, axiom: &Axiom) -> Option<Vec<Axiom>> {
        if let Some(properties) = chained(axiom) {
            let declared = |p: &Property| {
                let p = match p {
                    ho::ObjectPropertyExpression::ObjectProperty(p) => p,
                    ho::ObjectPropertyExpression::InverseObjectProperty(p) => p,
                };
                ho::DeclareObjectProperty(p.clone()).into()
            };
            return Some(properties.into_iter().map(declared).collect());
        }
        let made: Vec<Axiom> = match axiom {
            Axiom::SubClassOf(ax) => {
                vec![ho::SubClassOf { sub: self.condition(&ax.sub), sup: self.consequence(&ax.sup) }.into()]
            }
            Axiom::EquivalentClasses(ax) => {
                let conditions: Vec<Class> = ax.0.iter().map(|ce| self.condition(ce)).collect();
                let consequences: Vec<Class> = ax.0.iter().map(|ce| self.consequence(ce)).collect();
                if conditions == ax.0 && consequences == ax.0 {
                    return None;
                }
                let next = consequences.iter().cycle().skip(1);
                let below = |(sub, sup): (Class, &Class)| ho::SubClassOf { sub, sup: sup.clone() }.into();
                conditions.into_iter().zip(next).map(below).collect()
            }
            Axiom::DisjointClasses(ax) => {
                vec![ho::DisjointClasses(ax.0.iter().map(|ce| self.condition(ce)).collect()).into()]
            }
            Axiom::DisjointUnion(ax) => {
                let conditions: Vec<Class> = ax.1.iter().map(|ce| self.condition(ce)).collect();
                let consequences: Vec<Class> = ax.1.iter().map(|ce| self.consequence(ce)).collect();
                if conditions == ax.1 && consequences == ax.1 {
                    return None;
                }
                let whole = Class::Class(ax.0.clone());
                let mut made: Vec<Axiom> =
                    vec![ho::SubClassOf { sub: whole.clone(), sup: Class::ObjectUnionOf(consequences) }.into()];
                made.extend(conditions.iter().map(|sub| ho::SubClassOf { sub: sub.clone(), sup: whole.clone() }.into()));
                made.push(ho::DisjointClasses(conditions).into());
                made
            }
            Axiom::ObjectPropertyDomain(ax) => {
                let ce = self.consequence(&ax.ce);
                if self.chains.words.contains_key(&ax.ope) {
                    let thing = self.thing();
                    vec![ho::SubClassOf { sub: self.restriction(&ax.ope, thing, false), sup: ce }.into()]
                } else {
                    vec![ho::ObjectPropertyDomain { ope: ax.ope.clone(), ce }.into()]
                }
            }
            Axiom::ObjectPropertyRange(ax) => {
                let ce = self.consequence(&ax.ce);
                if self.chains.words.contains_key(&ax.ope) {
                    vec![ho::SubClassOf { sub: self.thing(), sup: self.restriction(&ax.ope, ce, true) }.into()]
                } else {
                    vec![ho::ObjectPropertyRange { ope: ax.ope.clone(), ce }.into()]
                }
            }
            Axiom::DataPropertyDomain(ax) => {
                vec![ho::DataPropertyDomain { dp: ax.dp.clone(), ce: self.consequence(&ax.ce) }.into()]
            }
            Axiom::ClassAssertion(ax) => {
                vec![ho::ClassAssertion { ce: self.consequence(&ax.ce), i: ax.i.clone() }.into()]
            }
            Axiom::NegativeObjectPropertyAssertion(ax) if self.chains.words.contains_key(&ax.ope) => {
                // What the property leads to is not of a class the other individual is of.
                let of_the_other = self.new_class();
                let not = Class::ObjectComplementOf(Box::new(of_the_other.clone()));
                let ce = self.restriction(&ax.ope, not, true);
                vec![
                    ho::ClassAssertion { ce: of_the_other, i: ax.to.clone() }.into(),
                    ho::ClassAssertion { ce, i: ax.from.clone() }.into(),
                ]
            }
            Axiom::HasKey(ax) => vec![ho::HasKey { ce: self.condition(&ax.ce), vpe: ax.vpe.clone() }.into()],
            Axiom::Rule(ax) => {
                let mut atoms = |atoms: &[ho::Atom<ArcStr>], follows: bool| {
                    let mut read = |atom: &ho::Atom<ArcStr>| match atom {
                        ho::Atom::ClassAtom { pred, arg } => {
                            ho::Atom::ClassAtom { pred: self.class(pred, follows), arg: arg.clone() }
                        }
                        atom => atom.clone(),
                    };
                    atoms.iter().map(&mut read).collect::<Vec<_>>()
                };
                vec![ho::Rule { head: atoms(&ax.head, true), body: atoms(&ax.body, false) }.into()]
            }
            _ => return None,
        };
        (made.len() != 1 || made[0] != *axiom).then_some(made)
    }

    /// What the bottom property is, where chains lead to it: they lead nowhere.
    fn of_bottom(&mut self) {
        let bottom = ho::ObjectPropertyExpression::ObjectProperty(self.build.object_property(BOTTOM));
        if self.chains.words.contains_key(&bottom) {
            let nothing = self.nothing();
            let nowhere = self.restriction(&bottom, nothing, true);
            self.below(self.thing(), nowhere);
        }
    }

    /// `ce` as something follows from it.
    fn condition(&mut self, ce: &Class) -> Class {
        self.class(ce, false)
    }

    /// `ce` as it follows from something.
    fn consequence(&mut self, ce: &Class) -> Class {
        self.class(ce, true)
    }

    /// `ce` with a class of its own for each restriction that says something of what the
    /// words of its property lead to, and as it is where it has none.
    fn class(&mut self, ce: &Class, follows: bool) -> Class {
        if matches!(ce, Class::Class(_)) {
            return ce.clone();
        }
        let simple = self.simple.get_simplified(ce);
        let read = self.read(&simple, follows);
        if read == simple {
            ce.clone()
        } else {
            read
        }
    }

    fn read(&mut self, ce: &Class, follows: bool) -> Class {
        match ce {
            Class::ObjectIntersectionOf(of) => {
                Class::ObjectIntersectionOf(of.iter().map(|ce| self.read(ce, follows)).collect())
            }
            Class::ObjectUnionOf(of) => Class::ObjectUnionOf(of.iter().map(|ce| self.read(ce, follows)).collect()),
            Class::ObjectComplementOf(ce) => Class::ObjectComplementOf(Box::new(self.read(ce, !follows))),
            Class::ObjectSomeValuesFrom { ope, bce } => {
                let bce = self.read(bce, follows);
                if follows || !self.chains.words.contains_key(ope) {
                    Class::ObjectSomeValuesFrom { ope: ope.clone(), bce: Box::new(bce) }
                } else {
                    self.restriction(ope, bce, follows)
                }
            }
            Class::ObjectAllValuesFrom { ope, bce } => {
                let bce = self.read(bce, follows);
                if !follows || !self.chains.words.contains_key(ope) {
                    Class::ObjectAllValuesFrom { ope: ope.clone(), bce: Box::new(bce) }
                } else {
                    self.restriction(ope, bce, follows)
                }
            }
            Class::ObjectHasValue { ope, i } if !follows && self.chains.words.contains_key(ope) => {
                self.restriction(ope, Class::ObjectOneOf(vec![i.clone()]), follows)
            }
            Class::ObjectMinCardinality { n, ope, bce } => {
                Class::ObjectMinCardinality { n: *n, ope: ope.clone(), bce: Box::new(self.read(bce, follows)) }
            }
            Class::ObjectMaxCardinality { n, ope, bce } => {
                Class::ObjectMaxCardinality { n: *n, ope: ope.clone(), bce: Box::new(self.read(bce, !follows)) }
            }
            ce => ce.clone(),
        }
    }

    /// The class of what is related by a word of `property` to something in `of`, for a
    /// condition, or by no word to anything else, for a consequence.
    ///
    /// The one is what the other leaves out, so either is stated by steps that go forward
    /// from the class to what is at the end of a word, or by steps that go back from there.
    /// They go forward to a class that is named, and back from one it says nothing is in:
    /// each way the reasoner has less to choose.
    fn restriction(&mut self, property: &Property, of: Class, follows: bool) -> Class {
        let only = if follows { of } else { self.simple.get_complement_nnf(&of) };
        let forward = self.is_positive(&only);
        let restriction = (property.clone(), only);
        let made = match self.made.get(&restriction) {
            Some(made) => made.clone(),
            None => {
                let end = match forward {
                    true => restriction.1.clone(),
                    false => self.simple.get_complement_nnf(&restriction.1),
                };
                let made = self.steps(property, end, forward);
                self.made.insert(restriction, made.clone());
                made
            }
        };
        match forward == follows {
            true => made,
            false => Class::ObjectComplementOf(Box::new(made)),
        }
    }

    /// Whether `ce` says what is in it, more than what is not.
    fn is_positive(&self, ce: &Class) -> bool {
        match ce {
            Class::Class(class) => !class.is_thing() && !class.is_nothing(),
            Class::ObjectIntersectionOf(of) | Class::ObjectUnionOf(of) => of.iter().any(|ce| self.is_positive(ce)),
            Class::ObjectComplementOf(_) => false,
            Class::ObjectAllValuesFrom { bce, .. } => self.is_positive(bce),
            Class::ObjectMaxCardinality { n: 0, bce, .. } | Class::ObjectExactCardinality { n: 0, bce, .. } => {
                self.is_positive(&self.simple.get_complement_nnf(bce))
            }
            _ => true,
        }
    }

    /// State the words of `property` with a class for each state, and give that of the first.
    /// Where the steps go forward, what is in a class is in the next one step on, and in
    /// `end` at the last. Where they go back, `end` is in the last class, and what is one step
    /// before is in the class before.
    fn steps(&mut self, property: &Property, end: Class, forward: bool) -> Class {
        let words = self.chains.words[property].clone();
        // The class a last state is, where it is that already.
        let whole = if forward { self.nothing() } else { self.thing() };
        let mut states = Vec::new();
        for ends in &words.ends {
            states.push(if *ends && end == whole { whole.clone() } else { self.new_class() });
        }
        for (state, _) in states.iter().zip(&words.ends).filter(|(state, ends)| **ends && **state != end) {
            match forward {
                true => self.below(state.clone(), end.clone()),
                false => self.below(end.clone(), state.clone()),
            }
        }
        for &(from, by, to) in &words.steps {
            let (from, to) = (states[from as usize].clone(), states[to as usize].clone());
            if from == whole {
                continue;
            }
            let ope = by.map(|role| self.chains.properties[role.number()].clone());
            let bce = Box::new(to.clone());
            match (ope, forward) {
                (Some(ope), true) => self.below(from, Class::ObjectAllValuesFrom { ope, bce }),
                (Some(ope), false) => self.below(Class::ObjectSomeValuesFrom { ope, bce }, from),
                (None, true) => self.below(from, to),
                (None, false) => self.below(to, from),
            }
        }
        states.swap_remove(0)
    }
}
