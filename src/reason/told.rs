//! The told class hierarchy, as the structural reasoner holds it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::cmd::reason::{naming_axioms, told_parents};
use crate::model::Model;

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

/// The told class hierarchy. A class's parents are the classes [the
/// structural reasoner](crate::cmd::reason) is told it is a subclass of; the
/// classes of a told cycle make one node, any other class a node of its own.
/// The top node holds `owl:Thing`, the bottom node `owl:Nothing`.
///
/// The nodes, and what lies directly below the top node and above the bottom one, are
/// those of the ontology and its imports. The hierarchy `reason` infers from
/// ([`Told::to_infer`]) has them too, and has the parents the ontology alone tells where
/// the closure outlives the imports ([`Model::outlives_imports`]).
pub(crate) struct Told {
    parents: HashMap<String, Vec<String>>,
    children: HashMap<String, Vec<String>>,
    /// The node of each class in a told cycle.
    cycle: HashMap<String, Rc<Vec<String>>>,
    pub(crate) top: Rc<Vec<String>>,
    pub(crate) bottom: Rc<Vec<String>>,
    /// The classes directly below the top node: those told no parent but
    /// `owl:Thing`'s node, and each cycle told none outside itself.
    below_top: HashSet<String>,
    /// The classes directly above the bottom node: those told no child but
    /// `owl:Nothing`'s node, and each cycle told none outside itself.
    above_bottom: HashSet<String>,
    /// Each node's ancestors, as they are asked for.
    ancestors: RefCell<HashMap<String, Rc<HashSet<String>>>>,
}

impl Told {
    /// The hierarchy the ontology and its imports tell.
    pub(crate) fn of(model: &Model) -> Told {
        let parents = distinct(told_parents(model.ont.iter()));
        let mut signature: Vec<String> = model
            .ont
            .iter()
            .flat_map(|ac| crate::sig::typed_signature(&ac.component))
            .filter(|(k, _)| *k == crate::sig::kind::CLASS)
            .map(|(_, iri)| iri)
            .collect();
        signature.sort();
        signature.dedup();
        let mut children: HashMap<String, Vec<String>> = HashMap::new();
        for (c, ps) in &parents {
            for p in ps {
                children.entry(p.clone()).or_default().push(c.clone());
            }
        }
        let mut cycle: HashMap<String, Rc<Vec<String>>> = HashMap::new();
        for scc in strongly_connected(&signature, &parents) {
            if scc.len() > 1 {
                let scc = Rc::new(scc);
                for c in scc.iter() {
                    cycle.insert(c.clone(), scc.clone());
                }
            }
        }
        let node = |c: &str| -> Rc<Vec<String>> {
            cycle.get(c).cloned().unwrap_or_else(|| Rc::new(vec![c.to_string()]))
        };
        let top = node(OWL_THING);
        let bottom = node(OWL_NOTHING);
        let no_parents: Vec<String> = Vec::new();
        let mut below_top: HashSet<String> = HashSet::new();
        let mut above_bottom: HashSet<String> = HashSet::new();
        for c in &signature {
            let ps = parents.get(c).unwrap_or(&no_parents);
            if ps.is_empty() || ps.iter().any(|p| p == OWL_THING) {
                below_top.insert(c.clone());
            }
            let cs = children.get(c).unwrap_or(&no_parents);
            if cs.is_empty() || cs.iter().any(|k| k == OWL_NOTHING) {
                above_bottom.insert(c.clone());
            }
        }
        let mut cycles: Vec<&Rc<Vec<String>>> = cycle.values().collect();
        cycles.sort();
        cycles.dedup();
        for scc in cycles {
            if scc.iter().any(|c| c == OWL_THING || c == OWL_NOTHING) {
                continue;
            }
            let outside = |links: &HashMap<String, Vec<String>>, end: &Rc<Vec<String>>| {
                scc.iter().any(|c| {
                    links.get(c).into_iter().flatten().any(|l| !scc.contains(l) && !end.contains(l))
                })
            };
            if !outside(&parents, &top) {
                below_top.extend(scc.iter().cloned());
            }
            if !outside(&children, &bottom) {
                above_bottom.extend(scc.iter().cloned());
            }
        }
        below_top.retain(|c| !top.contains(c));
        above_bottom.retain(|c| !bottom.contains(c));
        Told {
            parents,
            children,
            cycle,
            top,
            bottom,
            below_top,
            above_bottom,
            ancestors: RefCell::new(HashMap::new()),
        }
    }

    /// The hierarchy `reason` infers from: that of [`Told::of`], each class with the
    /// parents told by the axioms that name the terms inferences are made of.
    pub(crate) fn to_infer(model: &Model) -> Told {
        let mut told = Told::of(model);
        if model.outlives_imports() {
            told.parents = distinct(told_parents(naming_axioms(model)));
        }
        told
    }

    /// The hierarchy with `owl:Thing` and `owl:Nothing` alone in their nodes, and each
    /// class told equal to one of them in a node of its own, with the parents it is told.
    /// This is how the hierarchy stands once a restriction has been given a class of its
    /// own in it, as `materialize` gives each.
    pub(crate) fn with_ends_apart(mut self) -> Told {
        for end in [&self.top, &self.bottom] {
            for c in end.iter() {
                self.cycle.remove(c);
            }
        }
        self.top = Rc::new(vec![OWL_THING.to_string()]);
        self.bottom = Rc::new(vec![OWL_NOTHING.to_string()]);
        self.ancestors.take();
        self
    }

    pub(crate) fn node(&self, c: &str) -> Rc<Vec<String>> {
        self.cycle.get(c).cloned().unwrap_or_else(|| Rc::new(vec![c.to_string()]))
    }

    /// Whether a class outside the bottom node is told it is below it. The nodes above
    /// such a class never end: they are the bottom node, those above that one, and the
    /// class again.
    pub(crate) fn holds_below_bottom(&self) -> bool {
        self.bottom.iter().any(|b| self.children.get(b).into_iter().flatten().any(|c| !self.bottom.contains(c)))
    }

    /// The nodes directly above `c`'s: the node of each class its classes are
    /// told a subclass of outside it, none of them reduced away, the top
    /// node where one of them is directly below it, and above the bottom node
    /// every node directly above it. The top node has none above it.
    pub(crate) fn super_nodes(&self, c: &str) -> Vec<Rc<Vec<String>>> {
        let start = self.node(c);
        if start.iter().any(|m| self.top.contains(m)) {
            return Vec::new();
        }
        let mut above: Vec<&String> =
            start.iter().flat_map(|m| self.parents.get(m).into_iter().flatten()).filter(|p| !start.contains(p)).collect();
        if start.iter().any(|m| self.bottom.contains(m)) {
            let mut extra: Vec<&String> = self.above_bottom.iter().collect();
            extra.sort();
            above.extend(extra);
        }
        let below_top = start.iter().any(|m| self.below_top.contains(m));
        let mut seen: HashSet<Rc<Vec<String>>> = HashSet::new();
        above
            .into_iter()
            .map(|p| self.node(p))
            .chain(below_top.then(|| self.top.clone()))
            .filter(|n| seen.insert(n.clone()))
            .collect()
    }

    /// The types the structural reasoner gives an individual told it is an
    /// instance of `asserted`: the node of each class, and under `!direct`
    /// every class above it, the top node's included.
    pub(crate) fn types(&self, asserted: &[String], direct: bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in asserted {
            out.extend(self.node(c).iter().cloned());
            if !direct {
                out.extend(self.ancestors_of(c).iter().cloned());
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// The classes of the nodes above `c`'s, as [`Told::super_nodes`] leads from each to
    /// the next: the walk goes no higher than the top node. A class told a subclass of
    /// itself, and of nothing else, has none above it, the top node included.
    pub(crate) fn ancestors_of(&self, c: &str) -> Rc<HashSet<String>> {
        let start = self.node(c);
        if start.iter().any(|m| self.top.contains(m)) {
            return Rc::new(HashSet::new());
        }
        if let Some(found) = self.ancestors.borrow().get(&start[0]) {
            return found.clone();
        }
        let mut out: HashSet<String> = HashSet::new();
        let mut pending: Vec<String> = start.to_vec();
        let mut walked: HashSet<String> = HashSet::new();
        while let Some(x) = pending.pop() {
            if !walked.insert(x.clone()) {
                continue;
            }
            if self.top.contains(&x) {
                continue;
            }
            if self.below_top.contains(&x) {
                out.extend(self.top.iter().cloned());
            }
            let above_bottom = self.bottom.contains(&x).then_some(&self.above_bottom).into_iter().flatten();
            for p in self.parents.get(&x).into_iter().flatten().chain(above_bottom) {
                if start.contains(p) {
                    continue;
                }
                for m in self.node(p).iter() {
                    out.insert(m.clone());
                    pending.push(m.clone());
                }
            }
        }
        out.retain(|m| !start.contains(m));
        let out = Rc::new(out);
        self.ancestors.borrow_mut().insert(start[0].clone(), out.clone());
        out
    }

    /// Whether `x` lies strictly above `y`: it is a class of one of the nodes above
    /// `y`'s ([`Told::ancestors_of`]).
    pub(crate) fn above(&self, y: &str, x: &str) -> bool {
        self.ancestors_of(y).contains(x)
    }

    /// The nodes directly below `node`: those of its classes' told children,
    /// with the classes directly below the top node under the top node, and
    /// the bottom node under a node with a class directly above it.
    pub(crate) fn sub_nodes(&self, node: &[String]) -> Vec<Vec<String>> {
        if node.iter().any(|c| self.bottom.contains(c)) {
            return Vec::new();
        }
        let mut below: Vec<&String> = node
            .iter()
            .flat_map(|c| self.children.get(c).into_iter().flatten())
            .filter(|k| !node.contains(k))
            .collect();
        if node.iter().any(|c| self.top.contains(c)) {
            let mut extra: Vec<&String> = self.below_top.iter().collect();
            extra.sort();
            below.extend(extra);
        }
        let mut out: Vec<Vec<String>> = Vec::new();
        if node.iter().any(|c| self.above_bottom.contains(c)) {
            out.push(self.bottom.to_vec());
        }
        for c in below {
            let members = self.node(c).to_vec();
            if !out.contains(&members) {
                out.push(members);
            }
        }
        out
    }
}

/// The told parents of each class, each once.
fn distinct(told: HashMap<&str, Vec<&str>>) -> HashMap<String, Vec<String>> {
    let mut parents: HashMap<String, Vec<String>> = HashMap::new();
    for (c, ps) in told {
        let entry = parents.entry(c.to_string()).or_default();
        for p in ps {
            if !entry.iter().any(|e| e == p) {
                entry.push(p.to_string());
            }
        }
    }
    parents
}

/// The strongly connected components of the graph `edges` makes over
/// `nodes`, each sorted.
pub(crate) fn strongly_connected(nodes: &[String], edges: &HashMap<String, Vec<String>>) -> Vec<Vec<String>> {
    struct State<'a> {
        index: HashMap<&'a str, usize>,
        low: HashMap<&'a str, usize>,
        on_stack: HashSet<&'a str>,
        stack: Vec<&'a str>,
        next: usize,
        out: Vec<Vec<String>>,
    }
    let none: Vec<String> = Vec::new();
    let mut st = State {
        index: HashMap::new(),
        low: HashMap::new(),
        on_stack: HashSet::new(),
        stack: Vec::new(),
        next: 0,
        out: Vec::new(),
    };
    for root in nodes {
        if st.index.contains_key(root.as_str()) {
            continue;
        }
        // An explicit stack of (node, next edge to follow).
        let mut work: Vec<(&str, usize)> = vec![(root.as_str(), 0)];
        while let Some(&mut (v, ref mut i)) = work.last_mut() {
            if *i == 0 && !st.index.contains_key(v) {
                st.index.insert(v, st.next);
                st.low.insert(v, st.next);
                st.next += 1;
                st.stack.push(v);
                st.on_stack.insert(v);
            }
            let out_edges = edges.get(v).unwrap_or(&none);
            if *i < out_edges.len() {
                let w = out_edges[*i].as_str();
                *i += 1;
                if !st.index.contains_key(w) {
                    work.push((w, 0));
                } else if st.on_stack.contains(w) {
                    let lw = st.index[w];
                    let lv = st.low[v];
                    st.low.insert(v, lv.min(lw));
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                let lv = st.low[v];
                let lp = st.low[parent];
                st.low.insert(parent, lp.min(lv));
            }
            if st.low[v] == st.index[v] {
                let mut scc: Vec<String> = Vec::new();
                while let Some(w) = st.stack.pop() {
                    st.on_stack.remove(w);
                    scc.push(w.to_string());
                    if w == v {
                        break;
                    }
                }
                scc.sort();
                st.out.push(scc);
            }
        }
    }
    st.out
}
