use super::{
    EvalDataset, EvalNodeWithStats, InternalTuple, InternalTupleEvaluator, InternalTuplesIterator,
    QueryEvaluationError, SimpleEvaluator, TupleSelector,
};
use crate::dataset::QueryableDataset;
use oxrdf::Variable;
use sparopt::algebra::GraphPattern;
use std::iter::once;
use std::rc::Rc;

/// A pattern is evaluated in its turn where it may match no more triples than this, and the
/// sizes of the others are not asked for.
const FEW: usize = 8;

/// The triple patterns that a plan joins one after another, each with the variables it
/// compares, after the pattern they are joined to, if there is one.
///
/// `None` where there are fewer than two.
pub(super) fn joined_triple_patterns(
    pattern: &GraphPattern,
) -> Option<(Option<&GraphPattern>, Vec<(&GraphPattern, &[Variable])>)> {
    let mut patterns = Vec::new();
    let mut before = Some(pattern);
    // Which of them are left to evaluate is said by the bits of a `u64`.
    while let Some(GraphPattern::Lateral { left, right, exact }) = before {
        if patterns.len() == 62 || !matches!(right.as_ref(), GraphPattern::QuadPattern { .. }) {
            break;
        }
        patterns.push((right.as_ref(), exact.as_slice()));
        before = Some(left);
    }
    if let Some(first @ GraphPattern::QuadPattern { .. }) = before {
        patterns.push((first, &[]));
        before = None;
    }
    patterns.reverse();
    (patterns.len() > 1).then_some((before, patterns))
}

/// Triple patterns that are joined, evaluated for each solution in the order of how many
/// triples each may match with the terms the solution has by then.
///
/// The order of the plan is decided before a term is known. For
/// `?term ?prop ?value . ?axiom owl:annotatedProperty ?prop . ?axiom owl:annotatedSource ?term`
/// the axioms of a term are few and those of a property may be all there are, and the two
/// patterns look alike.
pub(super) struct TriplePatterns<'a, D: QueryableDataset<'a>> {
    dataset: EvalDataset<'a, D>,
    patterns: Vec<TriplePattern<'a, D::InternalTerm>>,
}

struct TriplePattern<'a, T> {
    /// Its subject, predicate and object
    terms: [TupleSelector<T>; 3],
    evaluator: InternalTupleEvaluator<'a, T>,
    /// For each of the terms that is a variable, the other patterns that have it
    shared: [u64; 3],
    /// The patterns of the plan before this one that have the same variable for their object.
    /// A literal may match another of the same value, and a solution has it as the first of
    /// the patterns gives it.
    after: u64,
}

impl<T> TriplePattern<'_, T> {
    fn variables(&self) -> [Option<usize>; 3] {
        self.terms.each_ref().map(|term| {
            if let TupleSelector::Variable(variable) = term { Some(*variable) } else { None }
        })
    }
}

impl<'a, D: QueryableDataset<'a>> TriplePatterns<'a, D> {
    pub(super) fn new(
        evaluator: &SimpleEvaluator<'a, D>,
        patterns: &[(&GraphPattern, &[Variable])],
        encoded_variables: &mut Vec<Variable>,
        stat_children: &mut Vec<Rc<EvalNodeWithStats>>,
    ) -> Result<Self, QueryEvaluationError> {
        let dataset = evaluator.dataset.clone();
        let mut joined = Vec::with_capacity(patterns.len());
        for (pattern, exact) in patterns {
            let GraphPattern::QuadPattern { subject, predicate, object, .. } = pattern else {
                unreachable!("only triple patterns are evaluated in the order of their sizes")
            };
            let terms = [
                TupleSelector::from_ground_term_pattern(subject, encoded_variables, &dataset)?,
                TupleSelector::from_named_node_pattern(predicate, encoded_variables, &dataset)?,
                TupleSelector::from_ground_term_pattern(object, encoded_variables, &dataset)?,
            ];
            let around = evaluator.exact.borrow().clone();
            evaluator.exact.borrow_mut().extend(exact.iter().cloned());
            let (built, stats) = evaluator.graph_pattern_evaluator(pattern, encoded_variables);
            evaluator.exact.replace(around);
            stat_children.push(stats);
            joined.push(TriplePattern { terms, evaluator: built?, shared: [0; 3], after: 0 });
        }
        let variables = joined.iter().map(TriplePattern::variables).collect::<Vec<_>>();
        let those = |has: &dyn Fn(usize) -> bool| {
            (0..variables.len()).filter(|i| has(*i)).fold(0, |those, i| those | 1 << i)
        };
        for (i, pattern) in joined.iter_mut().enumerate() {
            pattern.shared = variables[i].map(|variable| {
                those(&|j| j != i && variable.is_some() && variables[j].contains(&variable))
            });
            let object = variables[i][2];
            pattern.after = those(&|j| j < i && object.is_some() && variables[j][2] == object);
        }
        Ok(Self { dataset, patterns: joined })
    }

    pub(super) fn evaluate(
        self: &Rc<Self>,
        from: InternalTuple<D::InternalTerm>,
    ) -> InternalTuplesIterator<'a, D::InternalTerm> {
        self.evaluate_those((1 << self.patterns.len()) - 1, from)
    }

    fn evaluate_those(
        self: &Rc<Self>,
        left: u64,
        from: InternalTuple<D::InternalTerm>,
    ) -> InternalTuplesIterator<'a, D::InternalTerm> {
        let next = self.next(left, &from);
        let found = (self.patterns[next].evaluator)(from);
        let left = left & !(1 << next);
        if left == 0 {
            return found;
        }
        let patterns = Rc::clone(self);
        Box::new(found.flat_map(move |tuple| match tuple {
            Ok(tuple) => patterns.evaluate_those(left, tuple),
            Err(e) => Box::new(once(Err(e))),
        }))
    }

    /// The pattern of those that are left to evaluate next.
    fn next(&self, left: u64, from: &InternalTuple<D::InternalTerm>) -> usize {
        let first = left.trailing_zeros() as usize;
        if left.is_power_of_two() || self.size(first, from).is_none_or(|size| size <= FEW) {
            return first;
        }
        (first..self.patterns.len())
            .filter(|i| left & 1 << i != 0 && left & self.patterns[*i].after == 0)
            .min_by_key(|i| self.rank(*i, left, from))
            .unwrap_or(first)
    }

    /// What a pattern goes before another by: a term the solution has, without which it matches
    /// the same triples for every solution; a term that another pattern is asked for next, or
    /// none to give, for one that gives what no other has can but multiply the solutions; and
    /// how many triples it may match.
    fn rank(
        &self,
        pattern: usize,
        left: u64,
        from: &InternalTuple<D::InternalTerm>,
    ) -> (bool, bool, Option<usize>) {
        let variables = self.patterns[pattern].variables();
        let is_known = |variable: Option<usize>| variable.is_some_and(|v| from.contains(v));
        let given = (0..3).filter(|i| variables[*i].is_some() && !is_known(variables[*i]));
        let (mut gives, mut is_asked) = (false, false);
        for i in given {
            gives = true;
            is_asked |= self.patterns[pattern].shared[i] & left != 0;
        }
        (!variables.into_iter().any(is_known), gives && !is_asked, self.size(pattern, from))
    }

    /// No fewer than the triples a pattern matches with the terms of a solution, where the
    /// dataset says it.
    fn size(&self, pattern: usize, from: &InternalTuple<D::InternalTerm>) -> Option<usize> {
        let [subject, predicate, object] = &self.patterns[pattern].terms;
        self.dataset.dataset.at_most(subject.known(from), predicate.known(from), object.known(from))
    }
}
