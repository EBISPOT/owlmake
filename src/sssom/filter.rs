//! The filters of a ruleset: which mappings a rule is for.
//!
//! A filter is one test, or several between `&&` and `||`, which are read from left to
//! right and bind alike; two tests with nothing between them are joined by `&&`. A test
//! compares a slot (`subject==EX:*`, `confidence>=0.8`) or asks a function of the
//! ontology (`exists(%{subject_id})`).

use anyhow::{bail, Result};

use super::owl::{call_args, option_of, past_string, split_top_commas, unquote};
use super::prefixes::PrefixMap;
use super::text::Argument;
use super::Mapping;

#[derive(Debug, Clone)]
pub enum Filter {
    /// Every mapping.
    Always,
    /// The slot has a value that is, or begins with, the pattern's text.
    Is { slot: &'static str, pattern: Pattern },
    /// The number in the slot, compared.
    Number { slot: &'static str, is: Comparison, number: f64 },
    /// The day in the slot, compared.
    Day { slot: &'static str, is: Comparison, day: String },
    /// The two sides of the mapping's cardinality, `*` for either.
    Cardinality(String, String),
    /// The mapping says that its predicate does not hold.
    Negated,
    /// The entity is one the ontology has, and not a deprecated one.
    Exists(Argument),
    /// The first entity is the second or stands below it.
    IsA { entity: Argument, parent: Argument, kind: Option<Kind> },
    And(Vec<Filter>),
    Or(Vec<Filter>),
    Not(Box<Filter>),
}

#[derive(Debug, Clone)]
pub enum Pattern {
    /// `~`, or empty text: there is no value.
    Nothing,
    Text(String),
    Prefix(String),
}

#[derive(Debug, Clone, Copy)]
pub enum Comparison {
    Equal,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Class,
    Property,
}

/// What a filter asks of the ontology and of the rules around it.
pub trait Asked {
    fn exists(&self, iri: &str) -> bool;
    fn is_a(&self, iri: &str, parent: &str, kind: Option<Kind>) -> bool;
    fn argument(&self, argument: &Argument, mapping: &Mapping) -> String;
}

/// The names a filter has for the slots of entities, and the slots.
const ENTITIES: [(&str, &str); 21] = [
    ("author", "author_id"),
    ("creator", "creator_id"),
    ("curation_rule", "curation_rule"),
    ("derived_from", "derived_from"),
    ("issue_tracker_item", "issue_tracker_item"),
    ("justification", "mapping_justification"),
    ("mapping_justification", "mapping_justification"),
    ("mapping_source", "mapping_source"),
    ("mapping_tool_id", "mapping_tool_id"),
    ("object", "object_id"),
    ("object_match_field", "object_match_field"),
    ("object_preprocessing", "object_preprocessing"),
    ("object_source", "object_source"),
    ("predicate", "predicate_id"),
    ("raw_predicate", "predicate_id"),
    ("record", "record_id"),
    ("reviewer", "reviewer_id"),
    ("subject", "subject_id"),
    ("subject_match_field", "subject_match_field"),
    ("subject_preprocessing", "subject_preprocessing"),
    ("subject_source", "subject_source"),
];

/// The slots whose text a filter compares.
const TEXTS: [&str; 23] = [
    "author_label", "cardinality_scope", "comment", "creator_label", "curation_rule_text", "license",
    "mapping_provider", "mapping_tool", "mapping_tool_version", "object_category", "object_label",
    "object_source_version", "object_type", "other", "predicate_label", "predicate_type", "reviewer_label",
    "see_also", "similarity_measure", "subject_category", "subject_label", "subject_source_version", "subject_type",
];

const NUMBERS: [(&str, &str); 4] = [
    ("confidence", "confidence"),
    ("reviewer_agreement", "reviewer_agreement"),
    ("semantic_similarity_score", "similarity_score"),
    ("similarity_score", "similarity_score"),
];

const DAYS: [&str; 3] = ["mapping_date", "publication_date", "review_date"];

impl Filter {
    pub fn parse(source: &str, prefixes: &PrefixMap) -> Result<Filter> {
        let mut parser = Parser { source, at: 0, prefixes };
        if parser.next().is_none() {
            return Ok(Filter::Always);
        }
        let filter = parser.filters()?;
        match parser.next() {
            None => Ok(filter),
            Some(c) => bail!("the filter `{}`: a `{c}` that nothing opens", source.trim()),
        }
    }

    pub fn holds(&self, mapping: &Mapping, asked: &dyn Asked) -> bool {
        let value = |slot: &str| mapping.get(slot).map(String::as_str).filter(|v| !v.is_empty());
        match self {
            Filter::Always => true,
            Filter::And(all) => all.iter().all(|f| f.holds(mapping, asked)),
            Filter::Or(any) => any.iter().any(|f| f.holds(mapping, asked)),
            Filter::Not(filter) => !filter.holds(mapping, asked),
            Filter::Is { slot, pattern } => match value(slot) {
                None => matches!(pattern, Pattern::Nothing),
                Some(cell) if super::is_multivalued(slot) => cell.split('|').any(|item| pattern.fits(item.trim())),
                Some(cell) => pattern.fits(cell),
            },
            Filter::Number { slot, is, number } => {
                value(slot).and_then(|v| v.parse::<f64>().ok()).is_some_and(|v| is.of(v.partial_cmp(number)))
            }
            Filter::Day { slot, is, day } => value(slot).is_some_and(|v| is.of(Some(v.cmp(day.as_str())))),
            Filter::Cardinality(subject, object) => {
                value("mapping_cardinality").and_then(|c| c.split_once(':')).is_some_and(|(s, o)| {
                    [(subject, s), (object, o)].iter().all(|(asked, side)| *asked == "*" || asked == side)
                })
            }
            Filter::Negated => value("predicate_modifier") == Some("Not"),
            Filter::Exists(entity) => asked.exists(&asked.argument(entity, mapping)),
            Filter::IsA { entity, parent, kind } => {
                asked.is_a(&asked.argument(entity, mapping), &asked.argument(parent, mapping), *kind)
            }
        }
    }

    /// Whether the filter looks at how many mappings an entity has.
    pub fn asks_cardinality(&self) -> bool {
        match self {
            Filter::Cardinality(..) => true,
            Filter::Is { slot, .. } => *slot == "mapping_cardinality",
            Filter::And(filters) | Filter::Or(filters) => filters.iter().any(Filter::asks_cardinality),
            Filter::Not(filter) => filter.asks_cardinality(),
            _ => false,
        }
    }

    /// Whether the filter asks what an ontology says of an entity.
    pub fn asks_ontology(&self) -> bool {
        match self {
            Filter::Exists(_) | Filter::IsA { .. } => true,
            Filter::And(filters) | Filter::Or(filters) => filters.iter().any(Filter::asks_ontology),
            Filter::Not(filter) => filter.asks_ontology(),
            _ => false,
        }
    }

    /// The mappings that both filters are for.
    pub fn and(self, other: Filter) -> Filter {
        match (self, other) {
            (Filter::Always, filter) | (filter, Filter::Always) => filter,
            (Filter::And(mut all), filter) => {
                all.push(filter);
                Filter::And(all)
            }
            (first, second) => Filter::And(vec![first, second]),
        }
    }

    fn or(self, other: Filter) -> Filter {
        match self {
            Filter::Or(mut any) => {
                any.push(other);
                Filter::Or(any)
            }
            first => Filter::Or(vec![first, other]),
        }
    }
}

impl Pattern {
    fn new(text: String) -> Pattern {
        match text.strip_suffix('*') {
            Some(start) => Pattern::Prefix(start.to_string()),
            None => Pattern::Text(text),
        }
    }

    fn fits(&self, value: &str) -> bool {
        match self {
            Pattern::Nothing => false,
            Pattern::Text(text) => value == text,
            Pattern::Prefix(start) => value.starts_with(start.as_str()),
        }
    }
}

impl Comparison {
    fn of(self, ordering: Option<std::cmp::Ordering>) -> bool {
        ordering.is_some_and(|is| match self {
            Comparison::Equal => is.is_eq(),
            Comparison::Less => is.is_lt(),
            Comparison::LessOrEqual => is.is_le(),
            Comparison::Greater => is.is_gt(),
            Comparison::GreaterOrEqual => is.is_ge(),
        })
    }
}

struct Parser<'a> {
    source: &'a str,
    at: usize,
    prefixes: &'a PrefixMap,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }

    /// The character that comes next, past any white space.
    fn next(&mut self) -> Option<char> {
        self.at += self.rest().len() - self.rest().trim_start().len();
        self.rest().chars().next()
    }

    /// Whether `token` comes next; if so it is passed.
    fn passes(&mut self, token: &str) -> bool {
        self.next();
        let is_next = self.rest().starts_with(token);
        if is_next {
            self.at += token.len();
        }
        is_next
    }

    fn filters(&mut self) -> Result<Filter> {
        let mut filter = self.filter()?;
        while !matches!(self.next(), None | Some(')')) {
            let either = self.passes("||");
            if !either {
                self.passes("&&");
            }
            let next = self.filter()?;
            filter = if either { filter.or(next) } else { filter.and(next) };
        }
        Ok(filter)
    }

    fn filter(&mut self) -> Result<Filter> {
        if self.passes("!") {
            return Ok(Filter::Not(Box::new(self.filter()?)));
        }
        if self.passes("(") {
            let filter = self.filters()?;
            if !self.passes(")") {
                bail!("the filter `{}`: a `(` that no `)` closes", self.source.trim());
            }
            return Ok(filter);
        }
        self.next();
        let start = self.at;
        let length = self.rest().find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(self.rest().len());
        self.at += length;
        let name = &self.source[start..self.at];
        if name.is_empty() {
            bail!("the filter `{}`: no filter can stand at `{}`", self.source.trim(), self.rest().trim());
        }
        if self.next() == Some('(') {
            self.at = closing(self.source, self.at);
            return self.function(self.source[start..self.at].trim());
        }
        let operators = [
            ("==", Comparison::Equal),
            (">=", Comparison::GreaterOrEqual),
            ("<=", Comparison::LessOrEqual),
            (">", Comparison::Greater),
            ("<", Comparison::Less),
        ];
        let Some((_, is)) = operators.into_iter().find(|(written, _)| self.passes(written)) else {
            bail!("the filter `{}`: nothing compares `{name}`", self.source.trim());
        };
        self.next();
        let value_at = self.at;
        self.at = match self.rest().starts_with(['"', '\'']) {
            true => past_string(self.source.as_bytes(), self.at),
            false => {
                let end = |(at, c): (usize, char)| {
                    c.is_whitespace() || c == ')' || self.rest()[at..].starts_with("&&") || self.rest()[at..].starts_with("||")
                };
                let length = self.rest().char_indices().find(|&c| end(c)).map_or(self.rest().len(), |(at, _)| at);
                self.at + length
            }
        };
        let filter = self.comparison(name, is, &self.source[value_at..self.at]);
        filter.map_err(|e| e.context(format!("the filter `{}`", self.source[start..self.at].trim())))
    }

    fn comparison(&self, name: &str, is: Comparison, value: &str) -> Result<Filter> {
        if let Some((_, slot)) = NUMBERS.iter().find(|(named, _)| *named == name) {
            return Ok(match value.parse() {
                _ if value == "~" => Filter::Is { slot, pattern: Pattern::Nothing },
                Ok(number) => Filter::Number { slot, is, number },
                Err(_) => bail!("`{value}` is no number"),
            });
        }
        if let Some(slot) = DAYS.into_iter().find(|slot| *slot == name) {
            let a_day = value.len() == 10
                && value.char_indices().all(|(at, c)| if at == 4 || at == 7 { c == '-' } else { c.is_ascii_digit() });
            return Ok(match a_day {
                _ if value == "~" => Filter::Is { slot, pattern: Pattern::Nothing },
                true => Filter::Day { slot, is, day: value.to_string() },
                false => bail!("`{value}` is no day, as 2025-12-31 is"),
            });
        }
        if !matches!(is, Comparison::Equal) {
            bail!("`{name}` has no order; `==` compares it");
        }
        if matches!(name, "cardinality" | "mapping_cardinality") {
            let side = |side: &str| matches!(side, "0" | "1" | "n" | "*");
            return Ok(match value.split_once(':') {
                _ if value == "~" => Filter::Is { slot: "mapping_cardinality", pattern: Pattern::Nothing },
                Some((subject, object)) if side(subject) && side(object) => {
                    Filter::Cardinality(subject.to_string(), object.to_string())
                }
                _ => bail!("`{value}` is no cardinality, as `1:n` and `*:1` are"),
            });
        }
        if name == "predicate_modifier" && value == "Not" {
            return Ok(Filter::Negated);
        }
        let (slot, pattern) = if let Some((_, slot)) = ENTITIES.iter().find(|(named, _)| *named == name) {
            let pattern = match value {
                "*" => return Ok(Filter::Always),
                "~" => Pattern::Nothing,
                value => Pattern::new(self.prefixes.entity(value)?),
            };
            (*slot, pattern)
        } else if let Some(slot) = TEXTS.into_iter().find(|slot| *slot == name) {
            if !value.starts_with(['"', '\'']) {
                bail!("the text a slot is compared with stands in quotes");
            }
            let pattern = match unquote(value) {
                text if text == "*" => return Ok(Filter::Always),
                text if text.is_empty() => Pattern::Nothing,
                text => Pattern::new(text),
            };
            (slot, pattern)
        } else {
            bail!("a filter cannot compare `{name}`");
        };
        let filter = Filter::Is { slot, pattern };
        // A mapping that says its predicate does not hold is none of that predicate.
        Ok(match matches!(name, "predicate" | "predicate_label") {
            true => filter.and(Filter::Not(Box::new(Filter::Negated))),
            false => filter,
        })
    }

    fn function(&self, call: &str) -> Result<Filter> {
        let (arguments, options): (Vec<_>, Vec<_>) = call_args(call, call.split('(').next().unwrap_or_default().trim())
            .map(|inside| split_top_commas(&inside))
            .unwrap_or_default()
            .into_iter()
            .partition(|a| !a.trim_start().starts_with('/'));
        let argument = |at: usize| Argument::parse(&arguments[at], self.prefixes);
        match (call.split('(').next().map(str::trim), arguments.len()) {
            (Some("exists"), 1) if options.is_empty() => Ok(Filter::Exists(argument(0)?)),
            (Some("is_a"), 2) => {
                let kind = match option_of(&options, "type").as_deref() {
                    None => None,
                    Some("class") => Some(Kind::Class),
                    Some("property" | "object_property" | "data_property") => Some(Kind::Property),
                    Some(kind) => bail!("`{call}`: `{kind}` is no type of entity"),
                };
                Ok(Filter::IsA { entity: argument(0)?, parent: argument(1)?, kind })
            }
            _ => bail!("owlmake has no filter `{call}`"),
        }
    }
}

/// Where the call that opens with the `(` at `start` ends: past the `)` that closes it.
fn closing(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let (mut at, mut depth) = (start, 0);
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => {
                at = past_string(bytes, at);
                continue;
            }
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        at += 1;
        if depth == 0 {
            break;
        }
    }
    at
}
