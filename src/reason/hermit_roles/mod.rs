//! What `--reasoner hermit` derives through transitive properties and property
//! chains under a plan that states the ROBOT release it emulates. Under any
//! other, and with no plan, it derives all that the ontology entails, and
//! nothing here is asked.
//!
//! A DL reasoner does not materialise the edges a chain entails. It propagates
//! each universal restriction `∀R.C` along the role words `R` holds over, which
//! an automaton per role accepts. HermiT's automata do not always accept every
//! word the ontology entails: where a property has a declared inverse, it can
//! lose the words of its complex sub-properties ([`automata`] says how), and
//! what follows only through one of those words is not derived. With
//!
//! ```text
//! SubObjectPropertyOf(:a :u)
//! SubObjectPropertyOf(ObjectPropertyChain(:a :b) :a)
//! InverseObjectProperties(:u :v)
//! EquivalentClasses(:C ObjectSomeValuesFrom(:u :Z))
//! SubClassOf(:M ObjectSomeValuesFrom(:a :Y))
//! SubClassOf(:Y ObjectSomeValuesFrom(:b :Z))
//! ```
//!
//! `:M ⊑ :C` is entailed, and is or is not in HermiT's hierarchy according to
//! the IRIs of `:a`, `:b`, `:u` and `:v`.
//!
//! [`compile`] states an ontology's complex roles through HermiT's automata, so
//! that the DL engine, which is complete, derives from the result what HermiT
//! derives from the ontology. The chain and transitivity axioms go. Each
//! restriction they bear on becomes a class of its own, defined over the edges
//! of the automaton by plain restrictions. `∃R.C` on the left of an inclusion is
//! the class at the initial state of
//!
//! ```text
//! C ⊑ T       for the terminal state T
//! ∃L.Q ⊑ P    for a transition P -L-> Q
//! ```
//!
//! and `∀R.C` on the right is its dual, `P ⊑ ∀L.Q` and `T ⊑ C`. The classes are
//! named `internal:role#N`, a name no hierarchy lists.

mod automata;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use horned_owl::model::{
    AnnotatedComponent, ArcStr, Atom, Build, ClassAssertion, ClassExpression, Component, DeclareObjectProperty,
    DisjointClasses, HasKey, Individual, ObjectProperty, ObjectPropertyDomain, ObjectPropertyExpression, ObjectPropertyRange, RcStr,
    Rule, SubClassOf, SubObjectPropertyExpression, SubObjectPropertyOf,
};
use horned_owl::ontology::set::SetOntology;
use horned_owl::visitor::immutable::{Visit, Walk};

use crate::io::natural_order::sorted_set;
use crate::model::Model;
use automata::{role_automata, Automaton, Role, RoleAutomata, RoleInclusions, MOST_STATES};

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";
const TOP_PROPERTY: &str = "http://www.w3.org/2002/07/owl#topObjectProperty";
const BOTTOM_PROPERTY: &str = "http://www.w3.org/2002/07/owl#bottomObjectProperty";

type Ce = ClassExpression<ArcStr>;
type Ope = ObjectPropertyExpression<ArcStr>;

/// The logical axioms of `ont`, the axioms of `model`, with its complex roles
/// stated through HermiT's automata. `None` where it has no complex role, or
/// uses one in a way the DL engine refuses: `ont` is then what to ask.
pub(super) fn compile(model: &Model, ont: &SetOntology<ArcStr>) -> Option<SetOntology<ArcStr>> {
    compile_within(model, ont, MOST_STATES)
}

fn compile_within(model: &Model, ont: &SetOntology<ArcStr>, limit: usize) -> Option<SetOntology<ArcStr>> {
    let mut names = RoleNames::default();
    let inclusions = role_axioms(model, &mut names)?;
    if inclusions.chains.is_empty() {
        return None;
    }
    let top = names.role(TOP_PROPERTY);
    let automata = role_automata(&inclusions, top).ok()?;
    let build = Build::new_arc();
    let mut compiler = Compiler {
        thing: Ce::Class(build.class(OWL_THING)),
        nothing: Ce::Class(build.class(OWL_NOTHING)),
        above: roles_above(&inclusions),
        states: HashMap::new(),
        words: HashMap::new(),
        axioms: Vec::new(),
        fresh: 0,
        refused: false,
        limit,
        names,
        automata,
        build,
    };
    let mut axioms: Vec<&AnnotatedComponent<ArcStr>> = ont.iter().filter(|ac| is_reasoned_over(&ac.component)).collect();
    axioms.sort();
    for axiom in axioms {
        compiler.axiom(axiom);
    }
    (!compiler.refused).then(|| compiler.axioms.into_iter().collect())
}

/// Whether an axiom says anything to a reasoner: a logical axiom, or the
/// declaration of an entity one could name.
fn is_reasoned_over(c: &Component<ArcStr>) -> bool {
    !matches!(
        c,
        Component::OntologyID(_)
            | Component::DocIRI(_)
            | Component::Import(_)
            | Component::OntologyAnnotation(_)
            | Component::DeclareAnnotationProperty(_)
            | Component::AnnotationAssertion(_)
            | Component::SubAnnotationPropertyOf(_)
            | Component::AnnotationPropertyDomain(_)
            | Component::AnnotationPropertyRange(_)
    )
}

/// The object properties by IRI, numbered as they are first asked for.
#[derive(Default)]
struct RoleNames {
    numbers: HashMap<String, usize>,
    iris: Vec<String>,
}

impl RoleNames {
    fn role(&mut self, iri: &str) -> Role {
        let number = match self.numbers.get(iri) {
            Some(&number) => number,
            None => {
                self.iris.push(iri.to_string());
                self.numbers.insert(iri.to_string(), self.iris.len() - 1);
                self.iris.len() - 1
            }
        };
        Role::named(number, iri)
    }

    fn expression<A: horned_owl::model::ForIRI>(&mut self, ope: &ObjectPropertyExpression<A>) -> Role {
        match ope {
            ObjectPropertyExpression::ObjectProperty(p) => self.role(p.0.as_ref()),
            ObjectPropertyExpression::InverseObjectProperty(p) => self.role(p.0.as_ref()).inverse(),
        }
    }
}

/// The role inclusions of `model`, or `None` where one has an empty chain,
/// which the DL engine refuses.
///
/// The axioms are taken by kind, in the order HermiT meets the kinds:
/// transitivity, sub-property, symmetry, equivalence, inverses, chains. Within
/// a kind they are in their natural order. HermiT meets two or three of a kind
/// in the order of the document, which a model does not keep, and four or more
/// in an order it draws anew in each run; where that decides, its automata can
/// be others than these.
fn role_axioms(model: &Model, names: &mut RoleNames) -> Option<RoleInclusions> {
    type C = Component<RcStr>;
    type Ope = ObjectPropertyExpression<RcStr>;
    use SubObjectPropertyExpression as Sub;

    let owl = crate::reason::owl_axioms(model);
    let order = model.natural_order();
    let kind = |c: &C| match c {
        C::TransitiveObjectProperty(_) => Some(0),
        C::SubObjectPropertyOf(ax) => match ax.sub {
            Sub::ObjectPropertyExpression(_) => Some(1),
            Sub::ObjectPropertyChain(_) => Some(5),
        },
        C::SymmetricObjectProperty(_) => Some(2),
        C::EquivalentObjectProperties(_) => Some(3),
        C::InverseObjectProperties(_) => Some(4),
        _ => None,
    };
    let mut axioms: Vec<(i32, &AnnotatedComponent<RcStr>)> =
        owl.iter().filter_map(|ac| Some((kind(&ac.component)?, ac))).collect();
    axioms.sort_by(|(ka, a), (kb, b)| ka.cmp(kb).then_with(|| order.axiom(a, b)));

    let is = |ope: &Ope, iri: &str| matches!(ope, ObjectPropertyExpression::ObjectProperty(p) if &*p.0 == iri);
    let mut out = RoleInclusions::default();
    for (_, ac) in axioms {
        match &ac.component {
            C::TransitiveObjectProperty(ax) => {
                let role = names.expression(&ax.0);
                out.chains.push((vec![role, role], role));
            }
            C::SubObjectPropertyOf(ax) if is(&ax.sup, TOP_PROPERTY) => {}
            C::SubObjectPropertyOf(ax) => match &ax.sub {
                Sub::ObjectPropertyExpression(sub) if is(sub, BOTTOM_PROPERTY) => {}
                Sub::ObjectPropertyExpression(sub) => {
                    out.simple.push((names.expression(sub), names.expression(&ax.sup)))
                }
                Sub::ObjectPropertyChain(chain) if chain.iter().any(|r| is(r, BOTTOM_PROPERTY)) => {}
                Sub::ObjectPropertyChain(chain) => {
                    let sup = names.expression(&ax.sup);
                    let chain: Vec<Role> = chain.iter().map(|r| names.expression(r)).collect();
                    match chain.as_slice() {
                        [] => return None,
                        [sub] => out.simple.push((*sub, sup)),
                        _ => out.chains.push((chain, sup)),
                    }
                }
            },
            C::SymmetricObjectProperty(ax) => {
                let role = names.expression(&ax.0);
                out.simple.push((role, role.inverse()));
            }
            C::EquivalentObjectProperties(ax) => {
                let members: Vec<Role> =
                    sorted_set(&ax.0, |a, b| order.ope(a, b)).into_iter().map(|r| names.expression(r)).collect();
                if members.len() > 1 {
                    let next = members.iter().cycle().skip(1);
                    out.simple.extend(members.iter().zip(next).map(|(a, b)| (*a, *b)));
                }
            }
            C::InverseObjectProperties(ax) => {
                let (first, second) =
                    if order.ope(&ax.0, &ax.1).is_gt() { (&ax.1, &ax.0) } else { (&ax.0, &ax.1) };
                let (first, second) = (names.expression(first), names.expression(second));
                out.inverses.push((first, second));
                out.simple.push((first, second.inverse()));
                out.simple.push((second, first.inverse()));
            }
            _ => {}
        }
    }
    // The top property is transitive and symmetric wherever an axiom uses it.
    let mut uses_top = Walk::new(UsesTop(false));
    for ac in owl.iter() {
        match &ac.component {
            C::SubObjectPropertyOf(ax) if is(&ax.sup, TOP_PROPERTY) => {}
            C::DeclareObjectProperty(_) => {}
            c => uses_top.component(c),
        }
    }
    if uses_top.into_visit().0 {
        let top = names.role(TOP_PROPERTY);
        out.chains.push((vec![top, top], top));
        out.simple.push((top, top.inverse()));
    }
    Some(out)
}

/// Whether the top object property was met.
struct UsesTop(bool);

impl Visit<RcStr> for UsesTop {
    fn visit_object_property(&mut self, p: &ObjectProperty<RcStr>) {
        self.0 |= &*p.0 == TOP_PROPERTY;
    }
}

/// Each role's told super-roles through single-role inclusions, closed under
/// inverse and composition, without the role itself.
fn roles_above(inclusions: &RoleInclusions) -> HashMap<Role, HashSet<Role>> {
    let mut direct: HashMap<Role, Vec<Role>> = HashMap::new();
    for (sub, sup) in &inclusions.simple {
        direct.entry(*sub).or_default().push(*sup);
        direct.entry(sub.inverse()).or_default().push(sup.inverse());
    }
    let mut above = HashMap::new();
    for role in direct.keys() {
        let mut reached: HashSet<Role> = HashSet::new();
        let mut pending = vec![*role];
        while let Some(next) = pending.pop() {
            for sup in direct.get(&next).into_iter().flatten() {
                if sup != role && reached.insert(*sup) {
                    pending.push(*sup);
                }
            }
        }
        above.insert(*role, reached);
    }
    above
}

/// Whether an inclusion with `ce` on its left gives a DL engine nothing to
/// choose: it acts on what is found to be in `ce`. One in which `ce` holds a
/// negation or a universal makes the engine decide, for everything in the
/// model, whether it is in `ce`.
fn is_recognised(ce: &Ce) -> bool {
    match ce {
        Ce::ObjectIntersectionOf(v) | Ce::ObjectUnionOf(v) => v.iter().all(is_recognised),
        Ce::ObjectSomeValuesFrom { bce, .. } | Ce::ObjectMinCardinality { n: 1, bce, .. } => is_recognised(bce),
        Ce::Class(_)
        | Ce::ObjectOneOf(_)
        | Ce::ObjectHasValue { .. }
        | Ce::ObjectHasSelf(_)
        | Ce::DataSomeValuesFrom { .. }
        | Ce::DataHasValue { .. } => true,
        _ => false,
    }
}

fn complement(ce: Ce) -> Ce {
    match ce {
        Ce::ObjectComplementOf(ce) => *ce,
        ce => Ce::ObjectComplementOf(Box::new(ce)),
    }
}

/// The words of a role, less those an edge's own super-roles stand for, as an
/// automaton whose initial state is 0. A transition without a property is an ε
/// transition.
struct Words {
    /// Whether a word may end at each state.
    terminal: Vec<bool>,
    transitions: Vec<(usize, Option<Ope>, usize)>,
}

struct Compiler {
    build: Build<ArcStr>,
    thing: Ce,
    nothing: Ce,
    names: RoleNames,
    automata: RoleAutomata,
    above: HashMap<Role, HashSet<Role>>,
    /// The words of each role asked for: `None` where they are its own edges.
    words: HashMap<Role, Option<std::rc::Rc<Words>>>,
    /// The class at the initial state for a restriction: `∃R.C`, or `∀R.C`
    /// where the flag is set.
    states: HashMap<(Role, Ce, bool), Ce>,
    axioms: Vec<AnnotatedComponent<ArcStr>>,
    fresh: usize,
    /// The ontology uses a complex role where only a simple one may stand.
    refused: bool,
    /// See [`MOST_STATES`]; an automaton past it is stated as it stands.
    limit: usize,
}

impl Compiler {
    fn state(&mut self) -> Ce {
        self.fresh += 1;
        Ce::Class(self.build.class(format!("internal:role#{}", self.fresh - 1)))
    }

    fn assert(&mut self, component: Component<ArcStr>) {
        self.axioms.push(AnnotatedComponent { component, ann: BTreeSet::new() });
    }

    fn include(&mut self, sub: Ce, sup: Ce) {
        self.assert(Component::SubClassOf(SubClassOf { sub, sup }));
    }

    fn is_top_role(&self, role: Role) -> bool {
        self.names.iris[role.property()] == TOP_PROPERTY
    }

    /// Whether a restriction on `ope` is propagated along words other than its
    /// own edges. The DL engine has the top property's words itself.
    fn words(&mut self, ope: &Ope) -> Option<std::rc::Rc<Words>> {
        let role = self.names.expression(ope);
        if self.is_top_role(role) {
            return None;
        }
        if !self.words.contains_key(&role) {
            let words = self.automata.of(role).and_then(|automaton| self.words_of(role, automaton));
            self.words.insert(role, words.map(std::rc::Rc::new));
        }
        self.words[&role].clone()
    }

    /// The words `automaton` gives `role`, or `None` where they are its own
    /// edges alone.
    fn words_of(&self, role: Role, automaton: &Automaton) -> Option<Words> {
        // An edge of a role is an edge of every role above it, so a transition
        // on the role adds nothing beside one on a role above. Of two roles
        // above each other the first stands.
        let is_above = |a: Role, b: Role| self.above.get(&b).is_some_and(|above| above.contains(&a));
        let mut between: HashMap<(usize, usize), Vec<Role>> = HashMap::new();
        for (from, label, to) in &automaton.transitions {
            between.entry((*from, *to)).or_default().extend(label);
        }
        let mut pruned = automaton.clone();
        pruned.transitions.retain(|(from, label, to)| {
            !label.is_some_and(|role| {
                between[&(*from, *to)]
                    .iter()
                    .any(|other| is_above(*other, role) && (!is_above(role, *other) || *other < role))
            })
        });
        let expression = |role: Role| {
            let property = self.build.object_property(self.names.iris[role.property()].as_str());
            if role.is_inverse() {
                ObjectPropertyExpression::InverseObjectProperty(property)
            } else {
                ObjectPropertyExpression::ObjectProperty(property)
            }
        };
        let Some(minimal) = pruned.minimal(self.limit) else {
            // Its states in the order they are numbered, the initial one first.
            let number = |state: usize| match state {
                s if s == pruned.initial => 0,
                0 => pruned.initial,
                s => s,
            };
            return Some(Words {
                terminal: (0..pruned.states).map(|s| number(s) == pruned.terminal).collect(),
                transitions: pruned
                    .transitions
                    .iter()
                    .map(|(from, label, to)| (number(*from), label.map(expression), number(*to)))
                    .collect(),
            });
        };
        let only_edge = minimal.transitions[0].iter().next().filter(|(label, _)| **label == role);
        if let (Some((_, end)), 1) = (only_edge, minimal.transitions.iter().map(BTreeMap::len).sum()) {
            if minimal.terminal[*end] {
                return None;
            }
        }
        let transitions = (0..)
            .zip(&minimal.transitions)
            .flat_map(|(from, row)| row.iter().map(move |(role, to)| (from, *role, *to)))
            .map(|(from, role, to)| (from, Some(expression(role)), to))
            .collect();
        Some(Words { terminal: minimal.terminal, transitions })
    }

    /// The class of what `∃ope.filler` holds of, for the left of an inclusion.
    fn some(&mut self, ope: &Ope, words: &Words, filler: Ce) -> Ce {
        if !is_recognised(&filler) {
            let universal = self.all(ope, words, complement(filler), false);
            return complement(universal);
        }
        let key = (self.names.expression(ope), filler.clone(), false);
        if let Some(class) = self.states.get(&key) {
            return class.clone();
        }
        // A state whose filler holds of everything holds of everything.
        let anything = filler == self.thing;
        let classes: Vec<Ce> = words
            .terminal
            .iter()
            .map(|terminal| if anything && *terminal { self.thing.clone() } else { self.state() })
            .collect();
        self.states.insert(key, classes[0].clone());
        for (class, terminal) in classes.iter().zip(&words.terminal) {
            if *terminal && !anything {
                self.include(filler.clone(), class.clone());
            }
        }
        for (from, label, to) in &words.transitions {
            if classes[*from] != self.thing {
                let to = classes[*to].clone();
                let sub = match label {
                    Some(ope) => Ce::ObjectSomeValuesFrom { ope: ope.clone(), bce: Box::new(to) },
                    None => to,
                };
                self.include(sub, classes[*from].clone());
            }
        }
        classes[0].clone()
    }

    /// The class that everything `∀ope.filler` is said of is in, for the right
    /// of an inclusion. With `everywhere` it is said of everything.
    fn all(&mut self, ope: &Ope, words: &Words, filler: Ce, everywhere: bool) -> Ce {
        let excluded = match &filler {
            Ce::ObjectComplementOf(excluded) if is_recognised(excluded) => Some((**excluded).clone()),
            f if *f == self.nothing => Some(self.thing.clone()),
            _ => None,
        };
        if let (Some(excluded), false) = (excluded, everywhere) {
            return complement(self.some(ope, words, excluded));
        }
        let key = (self.names.expression(ope), filler.clone(), true);
        if let (Some(class), false) = (self.states.get(&key), everywhere) {
            return class.clone();
        }
        let classes: Vec<Ce> = (0..words.terminal.len())
            .map(|s| if everywhere && s == 0 { self.thing.clone() } else { self.state() })
            .collect();
        if !everywhere {
            self.states.insert(key, classes[0].clone());
        }
        for (class, terminal) in classes.iter().zip(&words.terminal) {
            if *terminal {
                self.include(class.clone(), filler.clone());
            }
        }
        for (from, label, to) in &words.transitions {
            if classes[*to] != self.thing {
                let to = classes[*to].clone();
                let sup = match label {
                    Some(ope) => Ce::ObjectAllValuesFrom { ope: ope.clone(), bce: Box::new(to) },
                    None => to,
                };
                self.include(classes[*from].clone(), sup);
            }
        }
        classes[0].clone()
    }

    /// Whether `ce` holds a restriction this compiler has to look at: any on a
    /// property with words of its own, or on a complex one.
    fn concerns(&mut self, ce: &Ce) -> bool {
        match ce {
            Ce::Class(_) | Ce::ObjectOneOf(_) => false,
            Ce::ObjectIntersectionOf(v) | Ce::ObjectUnionOf(v) => v.iter().any(|c| self.concerns(c)),
            Ce::ObjectComplementOf(c) => self.concerns(c),
            Ce::ObjectSomeValuesFrom { ope, bce }
            | Ce::ObjectAllValuesFrom { ope, bce }
            | Ce::ObjectMinCardinality { ope, bce, .. }
            | Ce::ObjectMaxCardinality { ope, bce, .. }
            | Ce::ObjectExactCardinality { ope, bce, .. } => self.concerns_role(ope) || self.concerns(bce),
            Ce::ObjectHasValue { ope, .. } | Ce::ObjectHasSelf(ope) => self.concerns_role(ope),
            _ => false,
        }
    }

    fn concerns_role(&mut self, ope: &Ope) -> bool {
        self.is_complex(ope) || self.words(ope).is_some()
    }

    fn is_complex(&mut self, ope: &Ope) -> bool {
        let role = self.names.expression(ope);
        self.automata.is_complex(role)
    }

    /// Only a simple role may stand here.
    fn need_simple(&mut self, ope: &Ope) {
        self.refused |= self.is_complex(ope);
    }

    /// `ce` as it is on the right of an inclusion, or on the left of one.
    fn class(&mut self, ce: &Ce, right: bool) -> Ce {
        if !self.concerns(ce) {
            return ce.clone();
        }
        match ce {
            Ce::ObjectIntersectionOf(v) => Ce::ObjectIntersectionOf(v.iter().map(|c| self.class(c, right)).collect()),
            Ce::ObjectUnionOf(v) => Ce::ObjectUnionOf(v.iter().map(|c| self.class(c, right)).collect()),
            Ce::ObjectComplementOf(c) => Ce::ObjectComplementOf(Box::new(self.class(c, !right))),
            Ce::ObjectSomeValuesFrom { ope, bce } | Ce::ObjectMinCardinality { n: 1, ope, bce } => {
                let filler = self.class(bce, right);
                match self.words(ope) {
                    Some(words) if !right && filler != self.nothing => self.some(ope, &words, filler),
                    _ => Ce::ObjectSomeValuesFrom { ope: ope.clone(), bce: Box::new(filler) },
                }
            }
            Ce::ObjectHasValue { ope, i } => match self.words(ope) {
                Some(words) if !right => self.some(ope, &words, Ce::ObjectOneOf(vec![i.clone()])),
                _ => ce.clone(),
            },
            Ce::ObjectAllValuesFrom { ope, bce } => {
                let filler = self.class(bce, right);
                match self.words(ope) {
                    Some(words) if right && filler != self.thing => self.all(ope, &words, filler, false),
                    _ => Ce::ObjectAllValuesFrom { ope: ope.clone(), bce: Box::new(filler) },
                }
            }
            Ce::ObjectMinCardinality { n: 0, .. } => ce.clone(),
            Ce::ObjectMaxCardinality { n: 0, ope, bce } | Ce::ObjectExactCardinality { n: 0, ope, bce } => {
                let none = Ce::ObjectSomeValuesFrom { ope: ope.clone(), bce: bce.clone() };
                Ce::ObjectComplementOf(Box::new(self.class(&none, !right)))
            }
            Ce::ObjectMinCardinality { n, ope, bce } => {
                self.need_simple(ope);
                Ce::ObjectMinCardinality { n: *n, ope: ope.clone(), bce: Box::new(self.class(bce, right)) }
            }
            Ce::ObjectMaxCardinality { n, ope, bce } => {
                self.need_simple(ope);
                Ce::ObjectMaxCardinality { n: *n, ope: ope.clone(), bce: Box::new(self.class(bce, !right)) }
            }
            Ce::ObjectExactCardinality { n, ope, bce } => {
                let least = Ce::ObjectMinCardinality { n: *n, ope: ope.clone(), bce: bce.clone() };
                let most = Ce::ObjectMaxCardinality { n: *n, ope: ope.clone(), bce: bce.clone() };
                Ce::ObjectIntersectionOf(vec![self.class(&least, right), self.class(&most, right)])
            }
            Ce::ObjectHasSelf(ope) => {
                self.need_simple(ope);
                ce.clone()
            }
            _ => ce.clone(),
        }
    }

    fn left(&mut self, ce: &Ce) -> Ce {
        self.class(ce, false)
    }

    fn right(&mut self, ce: &Ce) -> Ce {
        self.class(ce, true)
    }

    fn axiom(&mut self, axiom: &AnnotatedComponent<ArcStr>) {
        use Component as C;
        match &axiom.component {
            // The automata have these; the properties stay in the signature.
            C::TransitiveObjectProperty(ax) => self.declare(&ax.0),
            C::SubObjectPropertyOf(SubObjectPropertyOf {
                sub: SubObjectPropertyExpression::ObjectPropertyChain(chain),
                sup,
            }) if chain.len() > 1 => {
                chain.iter().for_each(|ope| self.declare(ope));
                self.declare(sup);
            }
            C::SubClassOf(ax) => {
                let (sub, sup) = (self.left(&ax.sub), self.right(&ax.sup));
                self.include(sub, sup);
            }
            C::EquivalentClasses(ax) if ax.0.len() > 1 && ax.0.iter().any(|c| self.concerns(c)) => {
                let next = ax.0.iter().cycle().skip(1);
                for (sub, sup) in ax.0.iter().zip(next) {
                    let (sub, sup) = (self.left(sub), self.right(sup));
                    self.include(sub, sup);
                }
            }
            C::DisjointClasses(ax) => {
                let members = ax.0.iter().map(|c| self.left(c)).collect();
                self.assert(C::DisjointClasses(DisjointClasses(members)));
            }
            C::DisjointUnion(ax) if ax.1.iter().any(|c| self.concerns(c)) => {
                let class = Ce::Class(ax.0.clone());
                let parts: Vec<Ce> = ax.1.iter().map(|c| self.right(c)).collect();
                self.include(class.clone(), Ce::ObjectUnionOf(parts));
                let members: Vec<Ce> = ax.1.iter().map(|c| self.left(c)).collect();
                for member in &members {
                    self.include(member.clone(), class.clone());
                }
                self.assert(C::DisjointClasses(DisjointClasses(members)));
            }
            C::ObjectPropertyDomain(ax) => {
                let domain = self.right(&ax.ce);
                match self.words(&ax.ope) {
                    Some(words) => {
                        let sub = self.some(&ax.ope, &words, self.thing.clone());
                        self.include(sub, domain);
                    }
                    None => {
                        self.assert(C::ObjectPropertyDomain(ObjectPropertyDomain { ope: ax.ope.clone(), ce: domain }))
                    }
                }
            }
            C::ObjectPropertyRange(ax) => {
                let range = self.right(&ax.ce);
                match self.words(&ax.ope) {
                    Some(words) => {
                        self.all(&ax.ope, &words, range, true);
                    }
                    None => self.assert(C::ObjectPropertyRange(ObjectPropertyRange { ope: ax.ope.clone(), ce: range })),
                }
            }
            C::ClassAssertion(ax) => {
                let ce = self.right(&ax.ce);
                self.assert(C::ClassAssertion(ClassAssertion { ce, i: ax.i.clone() }));
            }
            C::NegativeObjectPropertyAssertion(ax) => match self.words(&ax.ope) {
                Some(words) => {
                    // The object is told by a class of its own, not a nominal.
                    let object = self.state();
                    self.member(object.clone(), &ax.to);
                    let reaching = self.some(&ax.ope, &words, object);
                    self.member(complement(reaching), &ax.from);
                }
                None => self.axioms.push(axiom.clone()),
            },
            C::HasKey(ax) => {
                let ce = self.left(&ax.ce);
                self.assert(C::HasKey(HasKey { ce, vpe: ax.vpe.clone() }));
            }
            C::Rule(rule) => {
                let mut atoms = |v: &[Atom<ArcStr>], right: bool| -> Vec<Atom<ArcStr>> {
                    v.iter()
                        .map(|atom| match atom {
                            Atom::ClassAtom { pred, arg } => {
                                Atom::ClassAtom { pred: self.class(pred, right), arg: arg.clone() }
                            }
                            other => other.clone(),
                        })
                        .collect()
                };
                let (body, head) = (atoms(&rule.body, false), atoms(&rule.head, true));
                self.assert(C::Rule(Rule { head, body }));
            }
            C::FunctionalObjectProperty(ax) => self.simple_role_axiom(axiom, &[&ax.0]),
            C::InverseFunctionalObjectProperty(ax) => self.simple_role_axiom(axiom, &[&ax.0]),
            C::IrreflexiveObjectProperty(ax) => self.simple_role_axiom(axiom, &[&ax.0]),
            C::AsymmetricObjectProperty(ax) => self.simple_role_axiom(axiom, &[&ax.0]),
            C::DisjointObjectProperties(ax) => self.simple_role_axiom(axiom, &ax.0.iter().collect::<Vec<_>>()),
            _ => self.axioms.push(axiom.clone()),
        }
    }

    fn declare(&mut self, ope: &Ope) {
        let (ObjectPropertyExpression::ObjectProperty(p) | ObjectPropertyExpression::InverseObjectProperty(p)) = ope;
        self.assert(Component::DeclareObjectProperty(DeclareObjectProperty(p.clone())));
    }

    fn member(&mut self, ce: Ce, individual: &Individual<ArcStr>) {
        self.assert(Component::ClassAssertion(ClassAssertion { ce, i: individual.clone() }));
    }

    /// An axiom that only simple roles may stand in.
    fn simple_role_axiom(&mut self, axiom: &AnnotatedComponent<ArcStr>, roles: &[&Ope]) {
        for role in roles {
            self.need_simple(role);
        }
        self.axioms.push(axiom.clone());
    }
}

#[cfg(test)]
mod tests;
