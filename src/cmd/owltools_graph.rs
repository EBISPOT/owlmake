//! The asserted graph of an ontology, as `owltools` walks it: what points to what
//! by a subclass axiom, a restriction or an assertion. An equivalence adds no edge.
//!
//! - [`list_cycles`] — `--list-cycles`: what is its own ancestor;
//! - [`AssertedGraph::ancestors`] and [`Relations`] — what
//!   `--extract-ontology-subset` keeps above a subset, and how the classes of a
//!   subset are related across those that are left out.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use horned_owl::model::{
    ClassExpression as CE, Component, ObjectProperty, ObjectPropertyExpression as OPE, SubObjectPropertyExpression,
};

use crate::cmd::owltools_ops::is_builtin_class;
use crate::model::{Model, Str};

/// A node of the asserted graph: a named class or individual, or a class
/// expression, which points on to what it is built from.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Node {
    Class(String),
    Individual(String),
    Expr(CE<Str>),
}

impl Node {
    pub(crate) fn of(ce: &CE<Str>) -> Self {
        match ce {
            CE::Class(c) => Node::Class(c.0.to_string()),
            other => Node::Expr(other.clone()),
        }
    }

    fn individual(i: &horned_owl::model::Individual<Str>) -> Self {
        match i {
            horned_owl::model::Individual::Named(n) => Node::Individual(n.0.to_string()),
            horned_owl::model::Individual::Anonymous(a) => {
                Node::Individual(format!("_:{}", a.0.as_ref()))
            }
        }
    }

    /// A named class or a named individual: what the cycles are counted from.
    /// `owl:Thing` and `owl:Nothing` are not among them.
    fn is_counted(&self) -> bool {
        match self {
            Node::Class(iri) => !is_builtin_class(iri),
            Node::Individual(id) => !id.starts_with("_:"),
            Node::Expr(_) => false,
        }
    }
}

/// How one node of the asserted graph is related to the next.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Link {
    /// A class to its superclass, or an intersection to an operand.
    SubClassOf,
    /// A restriction to its filler: `p some`, and at least one or exactly so many.
    Some(OPE<Str>),
    /// `p only`.
    Only(OPE<Str>),
    /// At most so many: it says nothing of whether there is one.
    AtMost(OPE<Str>),
    /// `p value`.
    Value(OPE<Str>),
    /// An individual to its type.
    InstanceOf,
    /// An individual to another, by an object property assertion.
    Asserted(OPE<Str>),
}

impl Link {
    /// How a path that goes over it is described; a subclass link adds nothing.
    fn label(&self) -> Option<String> {
        match self {
            Link::SubClassOf => None,
            Link::Some(p) | Link::AtMost(p) => Some(format!("{} some", ope_label(p))),
            Link::Only(p) => Some(format!("{} only", ope_label(p))),
            Link::Value(p) => Some(format!("{} value", ope_label(p))),
            Link::InstanceOf => Some("instanceOf".to_string()),
            Link::Asserted(p) => Some(ope_label(p)),
        }
    }
}

fn ope_label(ope: &OPE<Str>) -> String {
    match ope {
        OPE::ObjectProperty(p) => p.0.to_string(),
        OPE::InverseObjectProperty(p) => format!("inverse({})", p.0),
    }
}

/// What a class expression points to: a restriction to its filler, an
/// intersection to its operands. A union, a complement, a one-of, a self
/// restriction, a data restriction and a restriction of cardinality 0 point
/// nowhere.
fn expr_edges(ce: &CE<Str>) -> Vec<(Node, Link)> {
    match ce {
        CE::ObjectSomeValuesFrom { ope, bce } => vec![(Node::of(bce), Link::Some(ope.clone()))],
        CE::ObjectAllValuesFrom { ope, bce } => vec![(Node::of(bce), Link::Only(ope.clone()))],
        CE::ObjectHasValue { ope, i } => vec![(Node::individual(i), Link::Value(ope.clone()))],
        CE::ObjectMinCardinality { n, ope, bce } | CE::ObjectExactCardinality { n, ope, bce } if *n > 0 => {
            vec![(Node::of(bce), Link::Some(ope.clone()))]
        }
        CE::ObjectMaxCardinality { n, ope, bce } if *n > 0 => {
            vec![(Node::of(bce), Link::AtMost(ope.clone()))]
        }
        CE::ObjectIntersectionOf(ops) => ops.iter().map(|o| (Node::of(o), Link::SubClassOf)).collect(),
        _ => Vec::new(),
    }
}

/// The asserted graph: a class points to each superclass in its `SubClassOf`
/// axioms, named or not (an equivalence adds no edge), an individual to its
/// types and to the individuals its object property assertions name, and each
/// class expression reached to what it is built from.
#[derive(Default)]
pub(crate) struct AssertedGraph {
    index: HashMap<Node, usize>,
    nodes: Vec<Node>,
    edges: Vec<Vec<(usize, Link)>>,
}

impl AssertedGraph {
    fn node(&mut self, n: Node) -> usize {
        if let Some(&i) = self.index.get(&n) {
            return i;
        }
        let i = self.nodes.len();
        self.index.insert(n.clone(), i);
        self.nodes.push(n);
        self.edges.push(Vec::new());
        i
    }

    fn edge(&mut self, from: Node, to: Node, link: Link) {
        let (f, t) = (self.node(from), self.node(to));
        self.edges[f].push((t, link));
    }

    pub(crate) fn of<'a>(models: impl Iterator<Item = &'a Model>) -> Self {
        let mut g = AssertedGraph::default();
        for m in models {
            for ac in m.ont.iter() {
                match &ac.component {
                    Component::SubClassOf(sc) => {
                        if let CE::Class(c) = &sc.sub {
                            g.edge(Node::Class(c.0.to_string()), Node::of(&sc.sup), Link::SubClassOf);
                        }
                    }
                    Component::ClassAssertion(ca) => g.edge(
                        Node::individual(&ca.i),
                        Node::of(&ca.ce),
                        Link::InstanceOf,
                    ),
                    Component::ObjectPropertyAssertion(pa) => g.edge(
                        Node::individual(&pa.from),
                        Node::individual(&pa.to),
                        Link::Asserted(pa.ope.clone()),
                    ),
                    _ => {}
                }
            }
        }
        // Unfolding an expression can reach new ones, which are unfolded in turn.
        let mut next = 0;
        while next < g.nodes.len() {
            if let Node::Expr(ce) = g.nodes[next].clone() {
                for (to, link) in expr_edges(&ce) {
                    let t = g.node(to);
                    g.edges[next].push((t, link));
                }
            }
            next += 1;
        }
        g
    }

    /// The strongly connected component of each node (Tarjan's algorithm, kept
    /// iterative so a long chain of superclasses cannot exhaust the stack).
    fn components(&self) -> Vec<usize> {
        let n = self.nodes.len();
        let (mut index, mut low) = (vec![usize::MAX; n], vec![0usize; n]);
        let (mut on_stack, mut comp) = (vec![false; n], vec![usize::MAX; n]);
        let (mut stack, mut next_index, mut next_comp) = (Vec::new(), 0usize, 0usize);
        for root in 0..n {
            if index[root] != usize::MAX {
                continue;
            }
            index[root] = next_index;
            low[root] = next_index;
            next_index += 1;
            stack.push(root);
            on_stack[root] = true;
            let mut work: Vec<(usize, usize)> = vec![(root, 0)];
            while let Some(top) = work.last_mut() {
                let v = top.0;
                if top.1 < self.edges[v].len() {
                    let w = self.edges[v][top.1].0;
                    top.1 += 1;
                    if index[w] == usize::MAX {
                        index[w] = next_index;
                        low[w] = next_index;
                        next_index += 1;
                        stack.push(w);
                        on_stack[w] = true;
                        work.push((w, 0));
                    } else if on_stack[w] {
                        low[v] = low[v].min(index[w]);
                    }
                } else {
                    work.pop();
                    if let Some(&(u, _)) = work.last() {
                        low[u] = low[u].min(low[v]);
                    }
                    if low[v] == index[v] {
                        while let Some(w) = stack.pop() {
                            on_stack[w] = false;
                            comp[w] = next_comp;
                            if w == v {
                                break;
                            }
                        }
                        next_comp += 1;
                    }
                }
            }
        }
        comp
    }

    /// The labels along a shortest path from `from` to `to` (to `from` itself
    /// through at least one edge when they are the same node), or `None`.
    fn path_labels(&self, from: usize, to: usize) -> Option<Vec<String>> {
        let mut prev: HashMap<usize, (usize, Option<String>)> = HashMap::new();
        let mut queue = std::collections::VecDeque::new();
        for (t, l) in &self.edges[from] {
            if !prev.contains_key(t) {
                prev.insert(*t, (from, l.label()));
                queue.push_back(*t);
            }
        }
        while let Some(v) = queue.pop_front() {
            if v == to {
                let (mut labels, mut at) = (Vec::new(), to);
                loop {
                    let (p, l) = prev[&at].clone();
                    labels.extend(l);
                    if p == from {
                        break;
                    }
                    at = p;
                }
                labels.reverse();
                return Some(labels);
            }
            for (t, l) in &self.edges[v] {
                if !prev.contains_key(t) {
                    prev.insert(*t, (v, l.label()));
                    queue.push_back(*t);
                }
            }
        }
        None
    }
}

/// `--list-cycles`: the objects that are each other's ancestors in the asserted
/// graph of `models`. An ancestor is anything reachable over the graph's edges,
/// class expressions included, so two objects are each other's ancestors exactly
/// when they share a strongly connected component, and an object is its own when
/// it lies on a cycle.
///
/// For every named class or individual on a cycle, each member of its component
/// is one cycle — the count ends the output as `Number of cycles: N`. Each pair
/// of an object and a named class in its component is also printed, with the
/// properties along a shortest path from one to the other. Prints to standard
/// output and returns the count.
pub(crate) fn list_cycles<'a>(models: impl Iterator<Item = &'a Model>) -> usize {
    let g = AssertedGraph::of(models);
    let comp = g.components();
    let mut size = vec![0usize; g.nodes.len()];
    for &c in &comp {
        size[c] += 1;
    }
    let on_cycle =
        |v: usize| size[comp[v]] > 1 || g.edges[v].iter().any(|(t, _)| *t == v);
    let name = |v: usize| match &g.nodes[v] {
        Node::Class(iri) | Node::Individual(iri) => iri.clone(),
        Node::Expr(_) => String::new(),
    };
    let mut counted: Vec<usize> =
        (0..g.nodes.len()).filter(|&v| g.nodes[v].is_counted() && on_cycle(v)).collect();
    counted.sort_by_key(|&v| name(v));
    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for (v, node) in g.nodes.iter().enumerate() {
        if matches!(node, Node::Class(_)) {
            members.entry(comp[v]).or_default().push(v);
        }
    }
    let mut cycles = 0;
    for &x in &counted {
        cycles += size[comp[x]];
        let mut classes = members.get(&comp[x]).cloned().unwrap_or_default();
        classes.sort_by_key(|&v| name(v));
        for y in classes {
            if let Some(labels) = g.path_labels(x, y) {
                let via = if labels.is_empty() { "subClassOf".to_string() } else { labels.join(", ") };
                println!("{} in-cycle-with {} // via [{via}]", name(x), name(y));
            }
        }
    }
    println!("Number of cycles: {cycles}");
    cycles
}

impl AssertedGraph {
    /// The classes of `from` and every named class above one of them, over any path.
    pub(crate) fn ancestors(&self, from: &HashSet<String>) -> HashSet<String> {
        let mut reached = vec![false; self.nodes.len()];
        let mut waiting: Vec<usize> =
            from.iter().filter_map(|iri| self.index.get(&Node::Class(iri.clone())).copied()).collect();
        let mut classes = from.clone();
        while let Some(v) = waiting.pop() {
            if std::mem::replace(&mut reached[v], true) {
                continue;
            }
            if let Node::Class(iri) = &self.nodes[v] {
                if !is_builtin_class(iri) {
                    classes.insert(iri.clone());
                }
            }
            waiting.extend(self.edges[v].iter().map(|(t, _)| *t).filter(|t| !reached[*t]));
        }
        classes
    }
}

/// How the classes of a set are related to each other by paths of the asserted
/// graph that one link says: `x SubClassOf y`, `x SubClassOf p some y` or
/// `x SubClassOf p only y`.
pub(crate) struct Relations<'a> {
    graph: &'a AssertedGraph,
    transitive: HashSet<ObjectProperty<Str>>,
    /// Of two properties in a row, those a property chain of theirs implies.
    chains: HashMap<(ObjectProperty<Str>, ObjectProperty<Str>), BTreeSet<ObjectProperty<Str>>>,
    /// The classes of the set, by their nodes.
    members: BTreeMap<usize, String>,
    /// Each member's relations to members.
    of: BTreeMap<usize, BTreeSet<(usize, Link)>>,
}

impl<'a> Relations<'a> {
    pub(crate) fn between<'m>(
        graph: &'a AssertedGraph,
        models: impl Iterator<Item = &'m Model>,
        classes: &HashSet<String>,
    ) -> Self {
        let mut transitive = HashSet::new();
        let mut chains: HashMap<_, BTreeSet<_>> = HashMap::new();
        for ac in models.flat_map(|model| model.ont.iter()) {
            match &ac.component {
                Component::TransitiveObjectProperty(p) => {
                    if let OPE::ObjectProperty(p) = &p.0 {
                        transitive.insert(p.clone());
                    }
                }
                Component::SubObjectPropertyOf(sub) => {
                    let SubObjectPropertyExpression::ObjectPropertyChain(chain) = &sub.sub else { continue };
                    if let ([OPE::ObjectProperty(p), OPE::ObjectProperty(q)], OPE::ObjectProperty(r)) =
                        (chain.as_slice(), &sub.sup)
                    {
                        chains.entry((p.clone(), q.clone())).or_default().insert(r.clone());
                    }
                }
                _ => {}
            }
        }
        let members: BTreeMap<usize, String> = classes
            .iter()
            .filter_map(|iri| graph.index.get(&Node::Class(iri.clone())).map(|v| (*v, iri.clone())))
            .collect();
        let mut relations = Relations { graph, transitive, chains, members, of: BTreeMap::new() };
        relations.of = relations.members.keys().map(|v| (*v, relations.reached(*v))).collect();
        relations
    }

    /// What two links in a row come to, where one link says it: `p some` after a
    /// subclass link is `p some`, and so is `p some` twice where `p` is transitive.
    fn joined(&self, first: &Link, second: &Link) -> Vec<Link> {
        match (first, second) {
            (Link::SubClassOf, Link::SubClassOf) => vec![Link::SubClassOf],
            (Link::SubClassOf, link @ (Link::Some(_) | Link::Only(_)))
            | (link @ (Link::Some(_) | Link::Only(_)), Link::SubClassOf) => vec![link.clone()],
            (Link::Some(p), Link::Some(q)) => {
                let (OPE::ObjectProperty(a) | OPE::InverseObjectProperty(a)) = p;
                if p == q && self.transitive.contains(a) {
                    return vec![first.clone()];
                }
                let (OPE::ObjectProperty(a), OPE::ObjectProperty(b)) = (p, q) else { return Vec::new() };
                let implied = self.chains.get(&(a.clone(), b.clone()));
                implied.into_iter().flatten().map(|r| Link::Some(OPE::ObjectProperty(r.clone()))).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The members `from` is related to, and how.
    fn reached(&self, from: usize) -> BTreeSet<(usize, Link)> {
        let mut seen: HashSet<(usize, Link)> = HashSet::new();
        let mut waiting: Vec<(usize, Link)> = self.graph.edges[from].clone();
        while let Some(at) = waiting.pop() {
            if seen.contains(&at) {
                continue;
            }
            for (to, link) in &self.graph.edges[at.0] {
                waiting.extend(self.joined(&at.1, link).into_iter().map(|joined| (*to, joined)));
            }
            seen.insert(at);
        }
        seen.into_iter().filter(|(to, _)| self.members.contains_key(to)).collect()
    }

    /// The links by which the member `from` is related to the member `to`.
    fn links(&self, from: usize, to: usize) -> impl Iterator<Item = &Link> {
        self.of[&from].range((to, Link::SubClassOf)..).take_while(move |(at, _)| *at == to).map(|(_, link)| link)
    }

    /// Whether `from` is related to `to` by `link` through another member, where
    /// `to` does not in turn lead back to that one.
    fn follows(&self, from: usize, to: usize, link: &Link) -> bool {
        self.of[&from].iter().any(|(by, first)| {
            *by != to
                && *by != from
                && self.links(*by, to).any(|second| self.joined(first, second).contains(link))
                && !self.links(to, *by).any(|back| self.joined(link, back).contains(first))
        })
    }

    /// The relations no others imply: each class, what it is related to, and how.
    pub(crate) fn direct(&self) -> Vec<(&str, Link, &str)> {
        let mut direct = Vec::new();
        for (from, relations) in &self.of {
            for (to, link) in relations {
                if !(from == to && *link == Link::SubClassOf) && !self.follows(*from, *to, link) {
                    direct.push((self.members[from].as_str(), link.clone(), self.members[to].as_str()));
                }
            }
        }
        direct
    }
}
