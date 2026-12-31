//! SPARQL `REGEX` and `REPLACE`, which owlmake evaluates itself.
//!
//! A pattern is read as [`java::Regex`] reads one: lookahead and lookbehind,
//! back-references, possessive quantifiers and inline flags are all part of it,
//! and `\s`, `\d`, `\w` and `\b` are ASCII. The flags argument takes `i`
//! (letters match in either case, by Unicode's case), `m` (`^` and `$` match at
//! the line ends inside the text), `s` (`.` matches a line terminator) and `q`
//! (the pattern is plain text). Any other letter is refused, `x` among them but in
//! `om arq`, where the blanks of the pattern and what follows a `#` are none of it.
//!
//! `REGEX` takes its pattern and flags as plain strings; a number or a
//! language-tagged string is not one. `REPLACE` takes a language-tagged string
//! for any of its arguments, and only the text's language carries over.
//!
//! The replacement is read group by group ([`expand_replacement`]):
//! `"$1level$2"` is group 1, the text `level`, then group 2; `\$` is a dollar
//! sign and `\\` a backslash. Matches are replaced left to right, the first
//! one even when it is empty and an empty one after it not at all, so
//! `REPLACE("ab", "x*", "-")` is `-ab`. A text the pattern does not match comes
//! back as it is, and its replacement is never read.
//!
//! What goes wrong comes out in one of three ways ([`Fault`]):
//!
//! - As an error of that one call, as an argument of the wrong type is: a
//!   `BIND` leaves its variable unbound and a `FILTER` drops the row. A pattern
//!   that is not one, a refused flag and a replacement that numbers a group
//!   past the pattern's last are these, when the pattern or the flags come
//!   from the data.
//! - As the failure of the query or update, when the pattern and the flags are
//!   both written in it: nothing the data holds could make the call work, so
//!   the query fails before it is evaluated, with no row to evaluate it for as
//!   well. An argument computed from literals by functions alone, such as
//!   `CONCAT("^", "a")`, is the literal it computes ([`fold`]).
//! - As the failure of the query or update unless a `FILTER`, or the condition
//!   of an `OPTIONAL`, encloses the call, which then drops the row, and owlmake
//!   says so once on stderr. A malformed replacement (a `$` before neither a
//!   digit nor `{`, a trailing `$` or `\`, a `${…}` naming no group) and a
//!   `REGEX` pattern or flags argument that is not a plain string are these.
//!
//! The engine evaluating the rest of the query is not asked to do any of this:
//! each `REGEX` and `REPLACE` in the parsed query becomes a call to a function
//! registered with it, one for each place a call can stand ([`Site`]), and
//! [`Patterns`] holds what they met until the results are consumed.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use oxigraph::model::vocab::xsd;
use oxigraph::model::{Literal, NamedNode, Term, Variable};
use oxigraph::sparql::{QueryResults, SparqlEvaluator};
use oxigraph::store::Store;
use rustc_hash::FxHashMap;
use spareval::{is_kind_of_string, Dialect, Rules};
use spargebra::algebra::{AggregateExpression, Expression, Function, GraphPattern, OrderExpression};
use spargebra::{GraphUpdateOperation, Query, Update};

use crate::dosdp::java::{self, expand_replacement, ReplacementError};
use crate::emulation::Behaviour;

/// The two functions evaluated here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Regex,
    Replace,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Regex => "REGEX",
            Kind::Replace => "REPLACE",
        }
    }

    /// Which argument holds the flags.
    fn flags_at(self) -> usize {
        match self {
            Kind::Regex => 2,
            Kind::Replace => 3,
        }
    }
}

/// Where a call stands, which decides what a fault in it does.
#[derive(Clone, Copy)]
struct Site {
    kind: Kind,
    /// A `FILTER`, or the condition of an `OPTIONAL`, encloses the call.
    under_filter: bool,
}

impl Site {
    /// Every site, each with a function of its own.
    fn all() -> impl Iterator<Item = Site> {
        [Kind::Regex, Kind::Replace]
            .into_iter()
            .flat_map(|kind| [false, true].into_iter().map(move |under_filter| Site { kind, under_filter }))
    }

    /// The function a call at this site becomes.
    fn function(self) -> NamedNode {
        NamedNode::new_unchecked(format!(
            "urn:owlmake:sparql:{}{}",
            self.kind.name().to_ascii_lowercase(),
            if self.under_filter { "-under-filter" } else { "" },
        ))
    }
}

/// What routing a query carries down its algebra.
#[derive(Clone, Copy)]
struct Scope<'a> {
    /// A `FILTER`, or the condition of an `OPTIONAL`, encloses this part: a
    /// fault anywhere beneath one may drop that filter's row.
    under_filter: bool,
    rules: Rules,
    /// The first call whose literal pattern or flags are refused.
    refused: &'a RefCell<Option<String>>,
    /// The functions it calls that there are none of.
    none_of: &'a RefCell<BTreeSet<String>>,
}

impl Scope<'_> {
    fn filter(self) -> Self {
        Scope { under_filter: true, ..self }
    }
}

/// Make each `REGEX` and `REPLACE` in `query` a call to owlmake's. An error is
/// a call whose literal pattern or flags are refused.
pub(super) fn route_query(query: &mut Query, rules: Rules) -> Result<(), String> {
    let (Query::Select { pattern, .. }
    | Query::Construct { pattern, .. }
    | Query::Describe { pattern, .. }
    | Query::Ask { pattern, .. }) = query;
    let (refused, none_of) = (RefCell::new(None), RefCell::new(BTreeSet::new()));
    route_pattern(pattern, Scope { under_filter: false, rules, refused: &refused, none_of: &none_of });
    warn_of(none_of.into_inner());
    refused.into_inner().map_or(Ok(()), Err)
}

/// Make each `REGEX` and `REPLACE` in `update` a call to owlmake's, as
/// [`route_query`] does.
pub(super) fn route_update(update: &mut Update) -> Result<(), String> {
    let (refused, none_of) = (RefCell::new(None), RefCell::new(BTreeSet::new()));
    for operation in &mut update.operations {
        if let GraphUpdateOperation::DeleteInsert { pattern, .. } = operation {
            let rules = super::rules(Dialect::Query);
            route_pattern(pattern, Scope { under_filter: false, rules, refused: &refused, none_of: &none_of });
        }
    }
    warn_of(none_of.into_inner());
    refused.into_inner().map_or(Ok(()), Err)
}

/// Route the calls in `p`.
fn route_pattern(p: &mut GraphPattern, scope: Scope) {
    match p {
        GraphPattern::Bgp { .. } | GraphPattern::Path { .. } | GraphPattern::Values { .. } => {}
        GraphPattern::Join { left, right }
        | GraphPattern::Union { left, right }
        | GraphPattern::Minus { left, right }
        | GraphPattern::Lateral { left, right } => {
            route_pattern(left, scope);
            route_pattern(right, scope);
        }
        GraphPattern::LeftJoin { left, right, expression } => {
            route_pattern(left, scope);
            route_pattern(right, scope);
            if let Some(condition) = expression {
                route_expression(condition, scope.filter());
            }
        }
        GraphPattern::Filter { expr, inner } => {
            route_expression(expr, scope.filter());
            route_pattern(inner, scope);
        }
        GraphPattern::Extend { inner, expression, .. } => {
            route_pattern(inner, scope);
            route_expression(expression, scope);
        }
        GraphPattern::OrderBy { inner, expression } => {
            route_pattern(inner, scope);
            for order in expression {
                let (OrderExpression::Asc(e) | OrderExpression::Desc(e)) = order;
                route_expression(e, scope);
            }
        }
        GraphPattern::Group { inner, aggregates, .. } => {
            route_pattern(inner, scope);
            for (_, aggregate) in aggregates {
                if let AggregateExpression::FunctionCall { expr, .. } = aggregate {
                    route_expression(expr, scope);
                }
            }
        }
        GraphPattern::Graph { inner, .. }
        | GraphPattern::Project { inner, .. }
        | GraphPattern::Distinct { inner }
        | GraphPattern::Reduced { inner }
        | GraphPattern::Slice { inner, .. }
        | GraphPattern::Service { inner, .. } => route_pattern(inner, scope),
    }
}

fn route_expression(e: &mut Expression, scope: Scope) {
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
            route_expression(a, scope);
            route_expression(b, scope);
        }
        Expression::In(a, list) => {
            route_expression(a, scope);
            for x in list {
                route_expression(x, scope);
            }
        }
        Expression::UnaryPlus(a) | Expression::UnaryMinus(a) | Expression::Not(a) => route_expression(a, scope),
        Expression::Exists(p) => route_pattern(p, scope),
        Expression::If(a, b, c) => {
            route_expression(a, scope);
            route_expression(b, scope);
            route_expression(c, scope);
        }
        Expression::Coalesce(list) => {
            for x in list {
                route_expression(x, scope);
            }
        }
        Expression::FunctionCall(function, args) => {
            for a in &mut *args {
                route_expression(a, scope);
            }
            let kind = match function {
                Function::Regex => Kind::Regex,
                Function::Replace => Kind::Replace,
                Function::Custom(name) if spareval::there_is_no(name.as_ref()) => {
                    scope.none_of.borrow_mut().insert(name.as_str().to_string());
                    return;
                }
                _ => return,
            };
            for at in [1, kind.flags_at()] {
                if let Some(argument) = args.get_mut(at) {
                    fold(argument, scope.rules);
                }
            }
            let flags = match args.get(kind.flags_at()) {
                None => Some(None),
                Some(Expression::Literal(flags)) => Some(Some(flags)),
                Some(_) => None,
            };
            // A `REPLACE` reads flags with a language as the call is made.
            let flags = flags.filter(|f| kind == Kind::Regex || f.is_none_or(|f| f.language().is_none()));
            if let (Some(Expression::Literal(pattern)), Some(flags)) = (args.get(1), flags) {
                if let Err(Fault::Query(why)) = compile(kind, pattern, flags, true, scope.rules.dialect) {
                    scope.refused.borrow_mut().get_or_insert(why);
                }
            }
            *function = Function::Custom(Site { kind, under_filter: scope.under_filter }.function());
        }
    }
}

/// Say once of each of the functions that there is none.
fn warn_of(none_of: BTreeSet<String>) {
    static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    for name in none_of.into_iter().filter(|name| lock(&SAID).insert(name.clone())) {
        crate::status!("warning: there is no function <{name}>; a call of it has no value");
    }
}

/// Make `e` the literal it computes, where it is functions of literals alone
/// and no evaluation would give it another value.
fn fold(e: &mut Expression, rules: Rules) {
    fn is_fixed(e: &Expression) -> bool {
        match e {
            Expression::Literal(_) => true,
            Expression::FunctionCall(function, args) => {
                !matches!(
                    function,
                    Function::Rand
                        | Function::Now
                        | Function::Uuid
                        | Function::StrUuid
                        | Function::BNode
                        | Function::Custom(_)
                ) && args.iter().all(is_fixed)
            }
            _ => false,
        }
    }
    if !matches!(e, Expression::FunctionCall(..)) || !is_fixed(e) {
        return;
    }
    // Evaluated as the one column of a query over no data.
    let value = Variable::new_unchecked("value");
    let query = Query::Select {
        dataset: None,
        pattern: GraphPattern::Project {
            inner: Box::new(GraphPattern::Extend {
                inner: Box::new(GraphPattern::Bgp { patterns: Vec::new() }),
                variable: value.clone(),
                expression: e.clone(),
            }),
            variables: vec![value],
        },
        base_iri: None,
    };
    let Ok(store) = Store::new() else { return };
    let Ok(QueryResults::Solutions(mut rows)) =
        SparqlEvaluator::new().with_rules(rules).for_query(query).on_store(&store).execute()
    else {
        return;
    };
    if let Some(Ok(row)) = rows.next() {
        if let Some(Term::Literal(literal)) = row.get("value") {
            *e = Expression::Literal(literal.clone());
        }
    }
}

/// How a call goes wrong.
enum Fault {
    /// An error of this call alone.
    Call,
    /// The failure of the evaluation, unless the call stands under a `FILTER`,
    /// which drops its row.
    Evaluation(String),
    /// The failure of the query, wherever the call stands.
    Query(String),
}

/// The compiled pattern of a `kind` call, from its pattern and flags
/// arguments. `fixed` says both are written in the query, which makes a
/// pattern or flags that are refused the query's failure.
fn compile(
    kind: Kind,
    pattern: &Literal,
    flags: Option<&Literal>,
    fixed: bool,
    dialect: Dialect,
) -> Result<java::Regex, Fault> {
    let name = kind.name();
    let refuse = |why: String| if fixed { Fault::Query(why) } else { Fault::Call };
    let (pattern, flags) = match kind {
        Kind::Regex => {
            let Some(text) = plain_string(pattern) else {
                return Err(Fault::Evaluation(format!("{name}: the pattern {pattern} is not a plain string")));
            };
            let flags = match flags {
                None => "",
                Some(f) => plain_string(f).ok_or_else(|| {
                    let why = format!("{name}: the flags {f} are not a plain string");
                    if fixed { Fault::Query(why) } else { Fault::Evaluation(why) }
                })?,
            };
            (text, flags)
        }
        Kind::Replace => {
            let text = |l| string_literal(l).map(|(text, _)| text).ok_or(Fault::Call);
            (text(pattern)?, flags.map_or(Ok(""), text)?)
        }
    };
    let (mut modifiers, mut blanks) = (java::Modifiers::default(), true);
    for flag in flags.chars() {
        match flag {
            'i' => modifiers.ignore_case = true,
            'm' => modifiers.multiline = true,
            's' => modifiers.dotall = true,
            'q' => modifiers.literal = true,
            'x' if !has_no_flag_x(dialect) => blanks = false,
            other => {
                let flags = if has_no_flag_x(dialect) { "i, m, s and q" } else { "i, m, s, x and q" };
                return Err(refuse(format!("{name}: `{other}` is not a flag; the flags are {flags}")));
            }
        }
    }
    let mut pattern = std::borrow::Cow::Borrowed(pattern);
    // Of a text to be found as it is written nothing is left out.
    if !blanks && !modifiers.literal {
        if dialect != Dialect::Query && Behaviour::ArqReadsCommentsInAPattern.is_reproduced() {
            modifiers.comments = true;
        } else {
            pattern = without_blanks(&pattern).into();
        }
    }
    java::Regex::with_modifiers(&pattern, modifiers).map_err(|why| refuse(format!("{name}: {why}")))
}

/// Whether a query that gives the flag `x` is refused.
fn has_no_flag_x(dialect: Dialect) -> bool {
    match dialect {
        Dialect::Query => Behaviour::QueryHasNoFlagX.is_reproduced(),
        Dialect::Arq | Dialect::EarlyArq => Behaviour::ArqHasNoFlagX.is_reproduced(),
    }
}

/// A pattern without its blanks, but for those between `[` and `]`.
fn without_blanks(pattern: &str) -> String {
    let (mut kept, mut depth, mut escaped) = (String::new(), 0_usize, false);
    for c in pattern.chars() {
        if depth == 0 && !escaped && matches!(c, ' ' | '\t' | '\n' | '\r') {
            continue;
        }
        match c {
            _ if escaped => {}
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        escaped = c == '\\' && !escaped;
        kept.push(c);
    }
    kept
}

/// What one evaluation's calls share: the patterns compiled so far, and the
/// faults met.
#[derive(Default)]
pub(super) struct Patterns {
    dialect: Dialect,
    /// What each pattern argument is compiled as, under each function and flags it has
    /// been met with.
    compiled: Mutex<FxHashMap<Literal, Vec<Compiled>>>,
    /// The first fault that fails the evaluation.
    failure: Mutex<Option<String>>,
    /// The first fault a `FILTER` dropped its row for.
    dropped: Mutex<Option<String>>,
}

/// A pattern under one function and one flags argument.
struct Compiled {
    kind: Kind,
    flags: Option<Literal>,
    /// The fault where they do not compile.
    regex: Result<Arc<java::Regex>, Arc<Fault>>,
}

impl Patterns {
    pub(super) fn new(dialect: Dialect) -> Self {
        Patterns { dialect, ..Patterns::default() }
    }

    /// `evaluator` with the functions `REGEX` and `REPLACE` become registered
    /// on it.
    pub(super) fn register(self: &Arc<Self>, evaluator: SparqlEvaluator) -> SparqlEvaluator {
        Site::all().fold(evaluator, |evaluator, site| {
            let patterns = Arc::clone(self);
            evaluator.with_custom_function(site.function(), move |args| patterns.call(site, args))
        })
    }

    /// Once the results are consumed: a fault that fails the evaluation is its
    /// error, and one a `FILTER` dropped rows for is reported.
    pub(super) fn finish(&self) -> anyhow::Result<()> {
        if let Some(why) = lock(&self.failure).take() {
            anyhow::bail!("{why}");
        }
        if let Some(why) = lock(&self.dropped).take() {
            crate::status!("warning: under a FILTER, {why}; the FILTER rejects every row it met it for");
        }
        Ok(())
    }

    /// The call at `site` with `args`; `None` is an error.
    fn call(&self, site: Site, args: &[Term]) -> Option<Term> {
        let fault = match self.evaluate(site, args) {
            Ok(term) => return Some(term),
            Err(fault) => fault,
        };
        match &*fault {
            Fault::Call => {}
            Fault::Evaluation(why) if site.under_filter => {
                lock(&self.dropped).get_or_insert_with(|| why.clone());
            }
            Fault::Evaluation(why) | Fault::Query(why) => {
                lock(&self.failure).get_or_insert_with(|| why.clone());
            }
        }
        None
    }

    fn evaluate(&self, site: Site, args: &[Term]) -> Result<Term, Arc<Fault>> {
        let error = || Arc::new(Fault::Call);
        let literal = |i: usize| match args.get(i) {
            Some(Term::Literal(l)) => Ok(l),
            _ => Err(error()),
        };
        // A text of a type derived from `xsd:string` is one too, and what is made of it is of
        // its type.
        let given = literal(0)?;
        let kind = is_kind_of_string(given.value(), given.datatype(), self.dialect).then(|| given.datatype());
        let (text, language) = match kind {
            Some(_) => (given.value(), None),
            None => string_literal(given).ok_or_else(error)?,
        };
        let flags = if args.len() > site.kind.flags_at() { Some(literal(site.kind.flags_at())?) } else { None };
        match site.kind {
            Kind::Regex => {
                let regex = self.compile(site, literal(1)?, flags)?;
                let matched = regex.is_match(text).map_err(|why| Arc::new(Fault::Evaluation(format!("REGEX: {why}"))))?;
                Ok(Literal::from(matched).into())
            }
            Kind::Replace => {
                let regex = self.compile(site, literal(1)?, flags)?;
                let (replacement, _) = string_literal(literal(2)?).ok_or_else(error)?;
                match replace_all(&regex, text, replacement) {
                    Ok(None) => Ok(args[0].clone()),
                    Ok(Some(replaced)) => Ok(match (language, kind) {
                        (Some(language), _) => Literal::new_language_tagged_literal_unchecked(replaced, language),
                        (None, Some(kind)) => Literal::new_typed_literal(replaced, kind),
                        (None, None) => Literal::new_simple_literal(replaced),
                    }
                    .into()),
                    Err(ReplaceFault::Replacement(ReplacementError::NoGroup(_))) => Err(error()),
                    Err(ReplaceFault::Replacement(ReplacementError::Malformed(why)) | ReplaceFault::Match(why)) => {
                        Err(Arc::new(Fault::Evaluation(format!("REPLACE: {why}"))))
                    }
                }
            }
        }
    }

    fn compile(&self, site: Site, pattern: &Literal, flags: Option<&Literal>) -> Result<Arc<java::Regex>, Arc<Fault>> {
        let mut compiled = lock(&self.compiled);
        let met = |c: &&Compiled| c.kind == site.kind && c.flags.as_ref() == flags;
        if let Some(found) = compiled.get(pattern).and_then(|under| under.iter().find(met)) {
            return found.regex.clone();
        }
        let regex = compile(site.kind, pattern, flags, false, self.dialect).map(Arc::new).map_err(Arc::new);
        let under = compiled.entry(pattern.clone()).or_default();
        under.push(Compiled { kind: site.kind, flags: flags.cloned(), regex: regex.clone() });
        regex
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Why a text's matches are not replaced.
#[derive(Debug, PartialEq)]
enum ReplaceFault {
    /// The replacement does not expand against a match.
    Replacement(ReplacementError),
    /// Matching the text gave up.
    Match(String),
}

/// `text` with the matches of `regex` replaced, or `None` when it has none.
fn replace_all(regex: &java::Regex, text: &str, replacement: &str) -> Result<Option<String>, ReplaceFault> {
    let mut out = String::new();
    let mut last = 0;
    let mut matched = false;
    for m in regex.find_all(text).map_err(ReplaceFault::Match)? {
        if matched && m.start() == m.end() {
            continue;
        }
        matched = true;
        out.push_str(&text[last..m.start()]);
        out.push_str(
            &expand_replacement(replacement, regex.group_count(), |name| regex.group_named(name), |i| m.group(i))
                .map_err(ReplaceFault::Replacement)?,
        );
        last = m.end();
    }
    if !matched {
        return Ok(None);
    }
    out.push_str(&text[last..]);
    Ok(Some(out))
}

/// The text and language of a string literal, plain or language-tagged.
fn string_literal(l: &Literal) -> Option<(&str, Option<&str>)> {
    match l.language() {
        Some(language) => Some((l.value(), Some(language))),
        None => plain_string(l).map(|text| (text, None)),
    }
}

/// The text of a plain string literal, one with no language.
fn plain_string(l: &Literal) -> Option<&str> {
    (l.datatype() == xsd::STRING).then(|| l.value())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(text: &str, pattern: &str, replacement: &str) -> Result<Option<String>, ReplacementError> {
        replace_all(&java::Regex::new(pattern).unwrap(), text, replacement).map_err(|fault| match fault {
            ReplaceFault::Replacement(e) => e,
            ReplaceFault::Match(why) => panic!("{why}"),
        })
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
