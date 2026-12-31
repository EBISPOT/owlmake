//! Joins whose sides share no variable and are told by a filter to be of equal values:
//! `?a rdfs:label ?l . ?b oio:hasExactSynonym ?s FILTER(LCASE(?l) = LCASE(?s))`.
//!
//! Evaluated as it is written, every solution of one side is put together with every one of
//! the other for the filter to look at. The value each side has for the filter depends on
//! that side alone, so it can be worked out once, and the solutions matched by it
//! ([`JoinAlgorithm::MatchByValue`]). The filter stays where it is and decides.

use crate::algebra::{Expression, GraphPattern, JoinAlgorithm};
use crate::optimizer::estimate_graph_pattern_size;
use crate::type_inference::{VariableType, VariableTypes, infer_graph_pattern_types};
use oxrdf::Variable;
use spargebra::algebra::Function;
use std::collections::HashSet;

/// From how many solutions, as the optimizer estimates them, that a side has for each one of
/// the other it is asked once for all of them. Fewer are found by what the solution binds.
const MANY: usize = 10_000;

/// `pattern`, which a filter for `condition` reads, with its joins matched by the values that
/// have to be equal for the condition to hold.
pub fn match_by_value(
    mut pattern: GraphPattern,
    condition: &Expression,
    input_types: &VariableTypes,
) -> GraphPattern {
    let all = match condition {
        Expression::And(all) => all.as_slice(),
        one => std::slice::from_ref(one),
    };
    for one in all {
        if let Expression::Equal(a, b) | Expression::SameTerm(a, b) = one {
            if [a, b].iter().all(|side| has_one_value(side)) {
                pattern = matched(pattern, a, b, input_types);
            }
        }
    }
    pattern
}

/// Whether an expression has the same value each time it is worked out for a solution, and
/// needs nothing but the terms of the solution for it.
fn has_one_value(expression: &Expression) -> bool {
    match expression {
        Expression::Exists(_) | Expression::Bound(_) => false,
        Expression::FunctionCall(
            Function::Rand | Function::Uuid | Function::StrUuid | Function::BNode,
            _,
        ) => false,
        Expression::NamedNode(_) | Expression::Literal(_) | Expression::Variable(_) => true,
        Expression::Or(all)
        | Expression::And(all)
        | Expression::Coalesce(all)
        | Expression::FunctionCall(_, all) => all.iter().all(has_one_value),
        Expression::Equal(a, b)
        | Expression::SameTerm(a, b)
        | Expression::Greater(a, b)
        | Expression::GreaterOrEqual(a, b)
        | Expression::Less(a, b)
        | Expression::LessOrEqual(a, b)
        | Expression::Add(a, b)
        | Expression::Subtract(a, b)
        | Expression::Multiply(a, b)
        | Expression::Divide(a, b) => has_one_value(a) && has_one_value(b),
        Expression::UnaryPlus(a) | Expression::UnaryMinus(a) | Expression::Not(a) => {
            has_one_value(a)
        }
        Expression::If(a, b, c) => has_one_value(a) && has_one_value(b) && has_one_value(c),
    }
}

/// The variables a pattern may give a solution.
fn bound_by(pattern: &GraphPattern) -> HashSet<Variable> {
    infer_graph_pattern_types(pattern, VariableTypes::default())
        .iter()
        .filter(|(_, t)| **t != VariableType::UNDEF)
        .map(|(v, _)| v.clone())
        .collect()
}

/// `pattern` with the join in it that brings the values of `a` and `b` together matched by
/// them, where each is of one of its sides.
fn matched(
    pattern: GraphPattern,
    a: &Expression,
    b: &Expression,
    input_types: &VariableTypes,
) -> GraphPattern {
    let (left, right) = match &pattern {
        GraphPattern::Join {
            left,
            right,
            algorithm: JoinAlgorithm::HashBuildLeftProbeRight { .. },
        } => (left, right),
        #[cfg(feature = "sep-0006")]
        GraphPattern::Lateral { left, right, .. } => (left, right),
        // The value a variable is given is that of its expression.
        GraphPattern::Extend {
            variable,
            expression,
            ..
        } if !has_one_value(expression) => {
            let is_used = |e: &Expression| e.used_variables().contains(variable);
            if is_used(a) || is_used(b) {
                return pattern;
            }
            return matched_inside(pattern, a, b, input_types, true);
        }
        GraphPattern::Extend {
            variable,
            expression,
            ..
        } => {
            let (a, b) = (
                with_value(a, variable, expression),
                with_value(b, variable, expression),
            );
            return matched_inside(pattern, &a, &b, input_types, true);
        }
        GraphPattern::Filter { .. } => return matched_inside(pattern, a, b, input_types, true),
        _ => return pattern,
    };
    let (of_left, of_right) = (bound_by(left), bound_by(right));
    let reads = |e: &Expression, side: &HashSet<Variable>| {
        e.used_variables().into_iter().any(|v| side.contains(v))
    };
    let only_left = |e: &Expression| reads(e, &of_left) && !reads(e, &of_right);
    let only_right = |e: &Expression| reads(e, &of_right) && !reads(e, &of_left);
    let (a, b) = if only_left(a) && only_right(b) {
        (a, b)
    } else if only_left(b) && only_right(a) {
        (b, a)
    } else if !reads(a, &of_right) && !reads(b, &of_right) {
        return matched_inside(pattern, a, b, input_types, true);
    } else if !reads(a, &of_left) && !reads(b, &of_left) {
        return matched_inside(pattern, a, b, input_types, false);
    } else {
        return pattern;
    };
    let asked_with = match &pattern {
        GraphPattern::Join {
            algorithm: JoinAlgorithm::HashBuildLeftProbeRight { keys, .. },
            ..
        } if !keys.is_empty() => return pattern,
        GraphPattern::Join { .. } => input_types.clone(),
        _ => infer_graph_pattern_types(left, input_types.clone()),
    };
    if matches!(**right, GraphPattern::Values { .. } | GraphPattern::LeftJoin { .. })
        || estimate_graph_pattern_size(right, &asked_with) < MANY
    {
        return pattern;
    }
    let mut shared = Vec::new();
    right.lookup_used_variables(&mut |v| {
        if of_left.contains(v) && !shared.contains(v) {
            shared.push(v.clone());
        }
    });
    let (a, b) = (Box::new(a.clone()), Box::new(b.clone()));
    let by_value = |exact| JoinAlgorithm::MatchByValue { shared, exact, left: a, right: b };
    match pattern {
        GraphPattern::Join {
            left,
            right,
            algorithm: JoinAlgorithm::HashBuildLeftProbeRight { exact, .. },
        } => GraphPattern::Join { left, right, algorithm: by_value(exact) },
        #[cfg(feature = "sep-0006")]
        GraphPattern::Lateral { left, right, exact } => {
            GraphPattern::Join { left, right, algorithm: by_value(exact) }
        }
        pattern => pattern,
    }
}

/// [`matched`] for a part of `pattern`: what a filter or a `BIND` reads, and of a join the
/// first side or the second.
fn matched_inside(
    pattern: GraphPattern,
    a: &Expression,
    b: &Expression,
    input_types: &VariableTypes,
    first: bool,
) -> GraphPattern {
    let part = |part: Box<GraphPattern>, types: &VariableTypes| Box::new(matched(*part, a, b, types));
    match pattern {
        GraphPattern::Extend { inner, variable, expression } => {
            GraphPattern::Extend { inner: part(inner, input_types), variable, expression }
        }
        GraphPattern::Filter { inner, expression } => {
            GraphPattern::Filter { inner: part(inner, input_types), expression }
        }
        GraphPattern::Join { left, right, algorithm } => match first {
            true => GraphPattern::Join { left: part(left, input_types), right, algorithm },
            false => GraphPattern::Join { left, right: part(right, input_types), algorithm },
        },
        #[cfg(feature = "sep-0006")]
        GraphPattern::Lateral { left, right, exact } => match first {
            true => GraphPattern::Lateral { left: part(left, input_types), right, exact },
            false => {
                let types = infer_graph_pattern_types(&left, input_types.clone());
                GraphPattern::Lateral { left, right: part(right, &types), exact }
            }
        },
        pattern => pattern,
    }
}

/// `e` with `value` in the place of `variable`.
fn with_value(e: &Expression, variable: &Variable, value: &Expression) -> Expression {
    let one = |e: &Expression| Box::new(with_value(e, variable, value));
    let all = |list: &[Expression]| list.iter().map(|e| with_value(e, variable, value)).collect();
    match e {
        Expression::Variable(v) if v == variable => value.clone(),
        Expression::NamedNode(_)
        | Expression::Literal(_)
        | Expression::Variable(_)
        | Expression::Bound(_)
        | Expression::Exists(_) => e.clone(),
        Expression::Or(list) => Expression::Or(all(list)),
        Expression::And(list) => Expression::And(all(list)),
        Expression::Coalesce(list) => Expression::Coalesce(all(list)),
        Expression::FunctionCall(name, list) => Expression::FunctionCall(name.clone(), all(list)),
        Expression::Equal(a, b) => Expression::Equal(one(a), one(b)),
        Expression::SameTerm(a, b) => Expression::SameTerm(one(a), one(b)),
        Expression::Greater(a, b) => Expression::Greater(one(a), one(b)),
        Expression::GreaterOrEqual(a, b) => Expression::GreaterOrEqual(one(a), one(b)),
        Expression::Less(a, b) => Expression::Less(one(a), one(b)),
        Expression::LessOrEqual(a, b) => Expression::LessOrEqual(one(a), one(b)),
        Expression::Add(a, b) => Expression::Add(one(a), one(b)),
        Expression::Subtract(a, b) => Expression::Subtract(one(a), one(b)),
        Expression::Multiply(a, b) => Expression::Multiply(one(a), one(b)),
        Expression::Divide(a, b) => Expression::Divide(one(a), one(b)),
        Expression::UnaryPlus(a) => Expression::UnaryPlus(one(a)),
        Expression::UnaryMinus(a) => Expression::UnaryMinus(one(a)),
        Expression::Not(a) => Expression::Not(one(a)),
        Expression::If(a, b, c) => Expression::If(one(a), one(b), one(c)),
    }
}
