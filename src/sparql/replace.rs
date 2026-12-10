//! SPARQL `REPLACE`, which owlmake evaluates itself.
//!
//! The replacement is read group by group ([`expand_replacement`]):
//! `"$1level$2"` is group 1, the text `level`, then group 2; `\$` is a dollar
//! sign and `\\` a backslash. The pattern and its flags compile as `REGEX`'s do
//! ([`super::compile_pattern`]). Matches are replaced left to right, the first
//! one even when it is empty and an empty one after it not at all, so
//! `REPLACE("ab", "x*", "-")` is `-ab`.
//!
//! A text the pattern does not match comes back as it is, and its replacement
//! is never read. Where the pattern matches, a replacement that numbers a group
//! past the pattern's last makes the call an error, as an argument of the wrong
//! type does: a `BIND` leaves its variable unbound and a `FILTER` drops the row.
//! A replacement that is malformed — a `$` before neither a digit nor `{`, a
//! trailing `$` or `\`, a `${…}` naming no group — fails the query or update.
//! Only under a `FILTER`, or in the condition of an `OPTIONAL`, does it drop
//! the row instead, and owlmake then says so once on stderr.
//!
//! The engine evaluating the rest of the query is not asked to do any of this:
//! each `REPLACE` in the parsed query becomes a call to one of two functions
//! registered with it, one for calls under a `FILTER` and one for the rest, and
//! [`Replacements`] holds what they met until the results are consumed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use oxigraph::model::vocab::xsd;
use oxigraph::model::{Literal, NamedNode, Term};
use oxigraph::sparql::SparqlEvaluator;
use spargebra::algebra::{AggregateExpression, Expression, Function, GraphPattern, OrderExpression};
use spargebra::{GraphUpdateOperation, Query, Update};

use crate::dosdp::java::{expand_replacement, ReplacementError};

/// The function a `REPLACE` outside every `FILTER` becomes.
const REPLACE: &str = "urn:owlmake:sparql:replace";
/// The function a `REPLACE` under a `FILTER` becomes.
const REPLACE_UNDER_FILTER: &str = "urn:owlmake:sparql:replace-under-filter";

/// Make each `REPLACE` in `query` a call to owlmake's.
pub(super) fn route_query(query: &mut Query) {
    let (Query::Select { pattern, .. }
    | Query::Construct { pattern, .. }
    | Query::Describe { pattern, .. }
    | Query::Ask { pattern, .. }) = query;
    route_pattern(pattern, false);
}

/// Make each `REPLACE` in `update` a call to owlmake's.
pub(super) fn route_update(update: &mut Update) {
    for operation in &mut update.operations {
        if let GraphUpdateOperation::DeleteInsert { pattern, .. } = operation {
            route_pattern(pattern, false);
        }
    }
}

/// Route the `REPLACE` calls in `p`. `under_filter` says whether a `FILTER`,
/// or the condition of an `OPTIONAL`, encloses `p`: a malformed replacement
/// anywhere beneath one drops that filter's row.
fn route_pattern(p: &mut GraphPattern, under_filter: bool) {
    match p {
        GraphPattern::Bgp { .. } | GraphPattern::Path { .. } | GraphPattern::Values { .. } => {}
        GraphPattern::Join { left, right }
        | GraphPattern::Union { left, right }
        | GraphPattern::Minus { left, right }
        | GraphPattern::Lateral { left, right } => {
            route_pattern(left, under_filter);
            route_pattern(right, under_filter);
        }
        GraphPattern::LeftJoin { left, right, expression } => {
            route_pattern(left, under_filter);
            route_pattern(right, under_filter);
            if let Some(condition) = expression {
                route_expression(condition, true);
            }
        }
        GraphPattern::Filter { expr, inner } => {
            route_expression(expr, true);
            route_pattern(inner, under_filter);
        }
        GraphPattern::Extend { inner, expression, .. } => {
            route_pattern(inner, under_filter);
            route_expression(expression, under_filter);
        }
        GraphPattern::OrderBy { inner, expression } => {
            route_pattern(inner, under_filter);
            for order in expression {
                let (OrderExpression::Asc(e) | OrderExpression::Desc(e)) = order;
                route_expression(e, under_filter);
            }
        }
        GraphPattern::Group { inner, aggregates, .. } => {
            route_pattern(inner, under_filter);
            for (_, aggregate) in aggregates {
                if let AggregateExpression::FunctionCall { expr, .. } = aggregate {
                    route_expression(expr, under_filter);
                }
            }
        }
        GraphPattern::Graph { inner, .. }
        | GraphPattern::Project { inner, .. }
        | GraphPattern::Distinct { inner }
        | GraphPattern::Reduced { inner }
        | GraphPattern::Slice { inner, .. }
        | GraphPattern::Service { inner, .. } => route_pattern(inner, under_filter),
    }
}

fn route_expression(e: &mut Expression, under_filter: bool) {
    match e {
        Expression::NamedNode(_) | Expression::Literal(_) | Expression::Variable(_) | Expression::Bound(_) => {}
        Expression::Or(a, b)
        | Expression::And(a, b)
        | Expression::Equal(a, b)
        | Expression::SameTerm(a, b)
        | Expression::Greater(a, b)
        | Expression::GreaterOrEqual(a, b)
        | Expression::Less(a, b)
        | Expression::LessOrEqual(a, b)
        | Expression::Add(a, b)
        | Expression::Subtract(a, b)
        | Expression::Multiply(a, b)
        | Expression::Divide(a, b) => {
            route_expression(a, under_filter);
            route_expression(b, under_filter);
        }
        Expression::In(a, list) => {
            route_expression(a, under_filter);
            for x in list {
                route_expression(x, under_filter);
            }
        }
        Expression::UnaryPlus(a) | Expression::UnaryMinus(a) | Expression::Not(a) => route_expression(a, under_filter),
        Expression::Exists(p) => route_pattern(p, under_filter),
        Expression::If(a, b, c) => {
            route_expression(a, under_filter);
            route_expression(b, under_filter);
            route_expression(c, under_filter);
        }
        Expression::Coalesce(list) => {
            for x in list {
                route_expression(x, under_filter);
            }
        }
        Expression::FunctionCall(function, args) => {
            for a in args {
                route_expression(a, under_filter);
            }
            if matches!(function, Function::Replace) {
                let name = if under_filter { REPLACE_UNDER_FILTER } else { REPLACE };
                *function = Function::Custom(NamedNode::new_unchecked(name));
            }
        }
    }
}

/// What one evaluation's `REPLACE` calls share: the patterns compiled so far,
/// and the malformed replacements met.
#[derive(Default)]
pub(super) struct Replacements {
    /// Each pattern compiled, keyed by pattern and then flags; `None` where
    /// it does not compile.
    compiled: Mutex<HashMap<String, HashMap<String, Option<regex::Regex>>>>,
    /// The first malformed replacement met outside every `FILTER`.
    failure: Mutex<Option<String>>,
    /// The first malformed replacement met under a `FILTER`.
    dropped: Mutex<Option<String>>,
}

impl Replacements {
    /// `evaluator` with the two functions `REPLACE` becomes registered on it.
    pub(super) fn register(self: &Arc<Self>, evaluator: SparqlEvaluator) -> SparqlEvaluator {
        let (outside, under) = (Arc::clone(self), Arc::clone(self));
        evaluator
            .with_custom_function(NamedNode::new_unchecked(REPLACE), move |args| outside.call(args, false))
            .with_custom_function(NamedNode::new_unchecked(REPLACE_UNDER_FILTER), move |args| under.call(args, true))
    }

    /// Once the results are consumed: a malformed replacement met outside
    /// every `FILTER` is the evaluation's error, and one met under a `FILTER`,
    /// whose rows were dropped, is reported.
    pub(super) fn finish(&self) -> anyhow::Result<()> {
        if let Some(why) = lock(&self.failure).take() {
            anyhow::bail!("REPLACE: {why}");
        }
        if let Some(why) = lock(&self.dropped).take() {
            crate::status!("warning: REPLACE under a FILTER: {why}; the FILTER rejects every row it met it for");
        }
        Ok(())
    }

    /// `REPLACE(text, pattern, replacement[, flags])`; `None` is an error.
    fn call(&self, args: &[Term], under_filter: bool) -> Option<Term> {
        let [text_term, pattern, replacement, rest @ ..] = args else { return None };
        let flags = match rest {
            [] => "",
            [flags] => string_literal(flags)?.0,
            _ => return None,
        };
        let (text, language) = string_literal(text_term)?;
        let regex = self.compile(string_literal(pattern)?.0, flags)?;
        let (replacement, _) = string_literal(replacement)?;
        match replace_all(&regex, text, replacement) {
            Ok(None) => Some(text_term.clone()),
            Ok(Some(replaced)) => Some(
                match language {
                    Some(language) => Literal::new_language_tagged_literal_unchecked(replaced, language),
                    None => Literal::new_simple_literal(replaced),
                }
                .into(),
            ),
            Err(ReplacementError::NoGroup(_)) => None,
            Err(ReplacementError::Malformed(why)) => {
                lock(if under_filter { &self.dropped } else { &self.failure }).get_or_insert(why);
                None
            }
        }
    }

    fn compile(&self, pattern: &str, flags: &str) -> Option<regex::Regex> {
        let mut compiled = lock(&self.compiled);
        if let Some(regex) = compiled.get(pattern).and_then(|by_flags| by_flags.get(flags)) {
            return regex.clone();
        }
        let regex = super::compile_pattern(pattern, Some(flags)).ok();
        compiled.entry(pattern.to_string()).or_default().insert(flags.to_string(), regex.clone());
        regex
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `text` with the matches of `regex` replaced, or `None` when it has none.
fn replace_all(regex: &regex::Regex, text: &str, replacement: &str) -> Result<Option<String>, ReplacementError> {
    let groups = regex.captures_len() - 1;
    let named = |name: &str| regex.capture_names().position(|n| n == Some(name));
    let mut out = String::new();
    let mut last = 0;
    let mut matched = false;
    for captures in regex.captures_iter(text) {
        let m = captures.get(0).expect("group 0 is the match");
        if matched && m.is_empty() {
            continue;
        }
        matched = true;
        out.push_str(&text[last..m.start()]);
        out.push_str(&expand_replacement(replacement, groups, named, |i| captures.get(i).map(|g| g.as_str()))?);
        last = m.end();
    }
    if !matched {
        return Ok(None);
    }
    out.push_str(&text[last..]);
    Ok(Some(out))
}

/// The text and language of a string literal, plain or language-tagged. Each
/// of `REPLACE`'s arguments may be either; only the text's language carries
/// over to the result.
fn string_literal(term: &Term) -> Option<(&str, Option<&str>)> {
    let Term::Literal(l) = term else { return None };
    match l.language() {
        Some(language) => Some((l.value(), Some(language))),
        None => (l.datatype() == xsd::STRING).then(|| (l.value(), None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(text: &str, pattern: &str, replacement: &str) -> Result<Option<String>, ReplacementError> {
        replace_all(&regex::Regex::new(pattern).unwrap(), text, replacement)
    }

    #[test]
    fn a_group_number_takes_the_digits_that_still_number_a_group() {
        let r = |t, p, s| replace(t, p, s).unwrap().unwrap();
        assert_eq!(r("amount of X in Y", "(^| )amount( |$)", "$1level$2"), "level of X in Y");
        assert_eq!(r("X amount", "(^| )amount( |$)", "$1level$2"), "X level");
        assert_eq!(r("a", "(a)", "$12"), "a2");
        assert_eq!(r("abcdefghijklm", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)(l)", "$12"), "lm");
        assert_eq!(r("abcdefghijklm", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)(l)", "$13"), "a3m");
        assert_eq!(r("abcdefghijklm", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", "[$10|$100|$11]"), "[j|j0|a1]klm");
        assert_eq!(r("a", "(a)", "$01"), "a");
        assert_eq!(r("a", "(a)", "[$0]"), "[a]");
        assert_eq!(r("b", "(a)|(b)", "[$1]"), "[]");
        assert_eq!(r("a", "(?<name>a)", "[${name}|$1]"), "[a|a]");
    }

    #[test]
    fn a_backslash_takes_the_next_character_as_it_is() {
        assert_eq!(replace("a", "(a)", r"\$1").unwrap().unwrap(), "$1");
        assert_eq!(replace("a", "(a)", r"\\").unwrap().unwrap(), r"\");
        assert_eq!(replace("a", "(a)", r"\n").unwrap().unwrap(), "n");
    }

    #[test]
    fn a_missing_group_and_a_malformed_replacement_are_different_errors() {
        let no_group = |p, s| matches!(replace("a", p, s), Err(ReplacementError::NoGroup(_)));
        let malformed = |p, s| matches!(replace("a", p, s), Err(ReplacementError::Malformed(_)));
        assert!(no_group("(a)", "$2"));
        assert!(no_group("a", "[$1]"));
        for bad in ["$x", "x$", "$$", "$ 1", r"x\", "${1}", "${}", "${nosuch}", "$١"] {
            assert!(malformed("(a)", bad), "{bad}");
        }
        assert!(malformed("(?<name>a)", "${name"));
        // A replacement is read only for a match.
        assert_eq!(replace("a", "(z)", "$x"), Ok(None));
        assert_eq!(replace("b", "(a)", "$2"), Ok(None));
    }

    #[test]
    fn an_empty_match_is_replaced_only_first() {
        let r = |t, p, s| replace(t, p, s).unwrap().unwrap();
        assert_eq!(r("a", "x*", "-"), "-a");
        assert_eq!(r("abcdefghijklm", "x*", "-"), "-abcdefghijklm");
        assert_eq!(r("abcdefghijklm", "^", "-"), "-abcdefghijklm");
        assert_eq!(r("abcdefghijklm", "$", "-"), "abcdefghijklm-");
        assert_eq!(r("abcdefghijklm", "b*", "-"), "-a-cdefghijklm");
        assert_eq!(r("abcdefghijklm", "c|", "-"), "-ab-defghijklm");
        assert_eq!(r("amount of X in Y", " *", "_"), "_amount_of_X_in_Y");
        assert_eq!(r("b", "b?", "[$0]"), "[b]");
    }
}
