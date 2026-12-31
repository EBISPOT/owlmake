//! The variables a subquery hides, under names of their own.
//!
//! A subquery that is asked for each solution of the pattern around it is read as a
//! part of that pattern. A variable it does not show is then another than one of its
//! name outside. Its new name has the old one, the number of subqueries around it
//! that hide variables, and a number no other subquery has: `d#1.3`.

use oxigraph::model::Variable;
use spargebra::algebra::{AggregateExpression, Expression, GraphPattern, OrderExpression};
use spargebra::term::{NamedNodePattern, TermPattern, TriplePattern};

/// The name of the variable `name` where a subquery `depth` deep hides it, the
/// `number`th of the query.
pub(super) fn hidden(name: &str, depth: usize, number: usize) -> String {
    format!("{}#{depth}.{number}", as_written(name))
}

/// The name a variable has in the query's text.
pub(super) fn as_written(name: &str) -> &str {
    name.split('#').next().unwrap_or(name)
}

/// The name a variable goes by where parts of a pattern are compared: a hidden one
/// has a `/` ahead of it for each subquery it is hidden in, so two that are hidden
/// at one depth under one name are told apart no more.
pub(super) fn in_scope(name: &str) -> String {
    let depth = name.split_once('#').and_then(|(_, at)| at.split('.').next()?.parse().ok());
    "/".repeat(depth.unwrap_or(0)) + as_written(name)
}

/// `pattern` with each of its variables renamed.
pub(super) fn renamed(pattern: GraphPattern, to: &impl Fn(&str) -> String) -> GraphPattern {
    use GraphPattern as P;
    let variable = |v: Variable| Variable::new_unchecked(to(v.as_str()));
    let part = |p: Box<P>| Box::new(renamed(*p, to));
    let term = |t: TermPattern| match t {
        TermPattern::Variable(v) => TermPattern::Variable(variable(v)),
        other => other,
    };
    let name = |n: NamedNodePattern| match n {
        NamedNodePattern::Variable(v) => NamedNodePattern::Variable(variable(v)),
        named => named,
    };
    let of = |e: Expression| in_expression(e, to, &|p| renamed(p, to));
    match pattern {
        P::Bgp { patterns } => P::Bgp {
            patterns: patterns
                .into_iter()
                .map(|t| TriplePattern { subject: term(t.subject), predicate: name(t.predicate), object: term(t.object) })
                .collect(),
        },
        P::Path { subject, path, object } => P::Path { subject: term(subject), path, object: term(object) },
        P::Join { left, right } => P::Join { left: part(left), right: part(right) },
        P::LeftJoin { left, right, expression } => {
            P::LeftJoin { left: part(left), right: part(right), expression: expression.map(of) }
        }
        P::Lateral { left, right } => P::Lateral { left: part(left), right: part(right) },
        P::Filter { expr, inner } => P::Filter { expr: of(expr), inner: part(inner) },
        P::Union { left, right } => P::Union { left: part(left), right: part(right) },
        P::Graph { name: graph, inner } => P::Graph { name: name(graph), inner: part(inner) },
        P::Extend { inner, variable: v, expression } => {
            P::Extend { inner: part(inner), variable: variable(v), expression: of(expression) }
        }
        P::Minus { left, right } => P::Minus { left: part(left), right: part(right) },
        P::Values { variables, bindings } => {
            P::Values { variables: variables.into_iter().map(variable).collect(), bindings }
        }
        P::OrderBy { inner, expression } => P::OrderBy {
            inner: part(inner),
            expression: expression
                .into_iter()
                .map(|key| match key {
                    OrderExpression::Asc(e) => OrderExpression::Asc(of(e)),
                    OrderExpression::Desc(e) => OrderExpression::Desc(of(e)),
                })
                .collect(),
        },
        P::Project { inner, variables } => {
            P::Project { inner: part(inner), variables: variables.into_iter().map(variable).collect() }
        }
        P::Distinct { inner } => P::Distinct { inner: part(inner) },
        P::Reduced { inner } => P::Reduced { inner: part(inner) },
        P::Slice { inner, start, length } => P::Slice { inner: part(inner), start, length },
        P::Group { inner, variables, aggregates } => P::Group {
            inner: part(inner),
            variables: variables.into_iter().map(variable).collect(),
            aggregates: aggregates
                .into_iter()
                .map(|(v, aggregate)| {
                    let aggregate = match aggregate {
                        AggregateExpression::FunctionCall { name, expr, distinct } => {
                            AggregateExpression::FunctionCall { name, expr: of(expr), distinct }
                        }
                        count => count,
                    };
                    (variable(v), aggregate)
                })
                .collect(),
        },
        P::Service { name: service, inner, silent } => {
            P::Service { name: name(service), inner: part(inner), silent }
        }
    }
}

/// `expression` with each pattern in it, that of an `EXISTS`, made another by `to`.
pub(super) fn with_patterns(expression: Expression, to: &dyn Fn(GraphPattern) -> GraphPattern) -> Expression {
    in_expression(expression, &str::to_string, to)
}

fn in_expression(
    expression: Expression,
    to: &impl Fn(&str) -> String,
    within: &dyn Fn(GraphPattern) -> GraphPattern,
) -> Expression {
    use Expression as E;
    let variable = |v: Variable| Variable::new_unchecked(to(v.as_str()));
    let part = |e: Box<E>| Box::new(in_expression(*e, to, within));
    let each = |list: Vec<E>| list.into_iter().map(|e| in_expression(e, to, within)).collect::<Vec<_>>();
    match expression {
        constant @ (E::NamedNode(_) | E::Literal(_)) => constant,
        E::Variable(v) => E::Variable(variable(v)),
        E::Bound(v) => E::Bound(variable(v)),
        E::Or(a, b) => E::Or(part(a), part(b)),
        E::And(a, b) => E::And(part(a), part(b)),
        E::Equal(a, b) => E::Equal(part(a), part(b)),
        E::SameTerm(a, b) => E::SameTerm(part(a), part(b)),
        E::Greater(a, b) => E::Greater(part(a), part(b)),
        E::GreaterOrEqual(a, b) => E::GreaterOrEqual(part(a), part(b)),
        E::Less(a, b) => E::Less(part(a), part(b)),
        E::LessOrEqual(a, b) => E::LessOrEqual(part(a), part(b)),
        E::Add(a, b) => E::Add(part(a), part(b)),
        E::Subtract(a, b) => E::Subtract(part(a), part(b)),
        E::Multiply(a, b) => E::Multiply(part(a), part(b)),
        E::Divide(a, b) => E::Divide(part(a), part(b)),
        E::In(a, list) => E::In(part(a), each(list)),
        E::UnaryPlus(a) => E::UnaryPlus(part(a)),
        E::UnaryMinus(a) => E::UnaryMinus(part(a)),
        E::Not(a) => E::Not(part(a)),
        E::Exists(pattern) => E::Exists(Box::new(within(*pattern))),
        E::If(a, b, c) => E::If(part(a), part(b), part(c)),
        E::Coalesce(list) => E::Coalesce(each(list)),
        E::FunctionCall(function, list) => E::FunctionCall(function, each(list)),
    }
}
