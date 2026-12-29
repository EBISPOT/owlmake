//! SSSOM/Transform, the language of rules that select and edit mappings.
//!
//! A rule is a filter and what is done with the mappings it takes: `FILTER -> ACTION;`, or
//! `FILTER { … }` around rules for some of those. Each rule goes through all the mappings
//! before the next one does. `invert()`, `assign(…)`, `replace(…)` and `edit(…)` change a mapping for the
//! rules behind them, `stop()` keeps it from them, and `include()` takes it into the result as
//! it is then. A set of rules can begin with prefixes and with variables.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use anyhow::{anyhow, bail, Result};

use super::format::{Format, Names};
use super::{Kind, Mapping, Of, Prefixes, Set, Slot, Value};
use crate::sssom::release::Release;

// ───────────────────────────── the words of a rule ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Blank,
    /// A word or a sign that is itself: `subject`, `==`, `->`.
    Itself,
    /// `~`, nothing.
    Empty,
    /// `/name=`
    Key,
    /// `name(`
    Function,
    Text,
    Date,
    Tag,
    Cardinality,
    Curie,
    /// `name:`
    Prefix,
    Iri,
    Decimal,
    Placeholder,
}

/// The words a rule has that are themselves.
const WORDS: [&str; 20] = [
    "prefix", "->", "{", "}", "[", ",", "]", "==", "predicate_modifier==Not", ")", "(", "!", "*", ">", "<", ">=", "<=", "&&", "||", ";",
];

/// The names a filter can begin with, and the slots they are.
fn field(name: &str) -> Option<&'static str> {
    Some(match name {
        "justification" => "mapping_justification",
        "cardinality" => "mapping_cardinality",
        "semantic_similarity_score" => "similarity_score",
        "raw_predicate" | "predicate" => "predicate_id",
        "record" => "record_id",
        "subject" => "subject_id",
        "object" => "object_id",
        "author" => "author_id",
        "creator" => "creator_id",
        "reviewer" => "reviewer_id",
        // These go by the names above.
        "subject_id" | "object_id" | "predicate_id" | "record_id" | "author_id" | "creator_id" | "reviewer_id" => return None,
        "match_string" | "predicate_modifier" => return None,
        name => Of::Mapping.slot(name)?.1.name,
    })
}

struct Words {
    words: Vec<(Token, String)>,
    at: usize,
}

impl Words {
    /// The words of a text. Of two that begin at one place the longer is taken.
    fn of(text: &str) -> Result<Words> {
        static KINDS: std::sync::LazyLock<Vec<(Token, regex::Regex)>> = std::sync::LazyLock::new(|| {
            let kinds = [
                (Token::Blank, r"[ \t]|\r?\n"),
                (Token::Empty, "~"),
                (Token::Key, "/[a-z_]+="),
                (Token::Function, r"[A-Za-z_][A-Za-z0-9_]*\("),
                (Token::Text, r#"'(?:\\['\\]|[^'])*?'"#),
                (Token::Text, r#""(?:\\["\\]|[^"])*?""#),
                (Token::Date, "[0-9]{4}-[01][0-9]-[0-3][0-9]"),
                (Token::Tag, "[-0-9A-Za-z]+"),
                (Token::Cardinality, r"1:1|1:n|n:1|1:0|0:1|n:n|\*:n|\*:1|n:\*|1:\*"),
                (Token::Curie, "[0-9A-Za-z_]+:[#%&*+./0-9:=?A-Z_a-z-]+"),
                (Token::Prefix, "[0-9A-Za-z_]+:"),
                (Token::Iri, "<[#%&*+./0-9:=?A-Z_a-z-]+>"),
                (Token::Decimal, r"[0-9]+\.[0-9]+"),
                (Token::Placeholder, r"%\{[A-Za-z][0-9A-Za-z_]*(?:\|[A-Za-z][0-9A-Za-z_]*)?\}"),
            ];
            kinds.into_iter().map(|(token, pattern)| (token, regex::Regex::new(&format!("^(?:{pattern})")).expect("it is a pattern"))).collect()
        });
        let mut words = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            // A comment goes to the end of its line, which has to have one.
            if let Some((_, after)) = rest.strip_prefix('#').and_then(|comment| comment.split_once('\n')) {
                rest = after;
                continue;
            }
            let named = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
            let mut longest = if field(&rest[..named]).is_some() { named } else { 0 };
            longest = WORDS.iter().filter(|word| rest.starts_with(**word)).map(|word| word.len()).fold(longest, usize::max);
            let mut token = Token::Itself;
            for (kind, pattern) in KINDS.iter() {
                if let Some(found) = pattern.find(rest).filter(|found| found.end() > longest) {
                    (token, longest) = (*kind, found.end());
                }
            }
            if longest == 0 {
                bail!("the rule cannot be read from `{}` on", rest.chars().take(20).collect::<String>());
            }
            words.push((token, rest[..longest].to_string()));
            rest = &rest[longest..];
        }
        Ok(Words { words, at: 0 })
    }

    fn peek(&self) -> Option<(Token, &str)> {
        self.words.get(self.at).map(|(token, text)| (*token, text.as_str()))
    }

    fn is(&self, text: &str) -> bool {
        self.peek() == Some((Token::Itself, text))
    }

    /// Take the next word where it is `text`.
    fn take(&mut self, text: &str) -> bool {
        let is = self.is(text);
        self.at += usize::from(is);
        is
    }

    /// Take the next word where it is of a kind.
    fn of_kind(&mut self, token: Token) -> Option<String> {
        let (_, text) = self.words.get(self.at).filter(|(kind, _)| *kind == token)?;
        self.at += 1;
        Some(text.clone())
    }

    fn expect(&mut self, text: &str) -> Result<()> {
        if self.take(text) {
            return Ok(());
        }
        Err(self.unexpected(&format!("`{text}`")))
    }

    /// Whether a filter begins here.
    fn at_filter(&self) -> bool {
        match self.peek() {
            Some((Token::Function, _)) => true,
            Some((Token::Itself, word)) => matches!(word, "!" | "(" | "predicate_modifier==Not") || field(word).is_some(),
            _ => false,
        }
    }

    fn unexpected(&self, instead_of: &str) -> anyhow::Error {
        let found: String = self.words[self.at.min(self.words.len())..].iter().map(|(_, text)| text.as_str()).collect();
        match found.trim_end() {
            "" => anyhow!("the rule ends where {instead_of} is to stand"),
            found => anyhow!("{instead_of} is to stand where the rule has `{}`", found.chars().take(20).collect::<String>()),
        }
    }

    fn blanks(&mut self) {
        while self.of_kind(Token::Blank).is_some() {}
    }
}

/// The text between a word's quotation marks.
fn unquoted(text: &str) -> String {
    let text = &text[1..text.len() - 1];
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' { chars.next_if(|next| matches!(next, '"' | '\'' | '\\')).unwrap_or(c) } else { c });
    }
    out
}

// ───────────────────────────────── filters ─────────────────────────────────

/// Which mappings a rule takes.
pub enum Filter {
    All,
    None,
    /// A slot is this text, or begins with it.
    Text { slot: u8, text: String, begins: bool },
    /// A slot has no value, or an empty one.
    Empty(u8),
    /// The number or the date in a slot stands so to this one.
    Compared { slot: u8, to: Value, how: fn(std::cmp::Ordering) -> bool },
    /// The mapping does not deny its predicate.
    Affirmed,
    Denied,
    /// The cardinality is one of these.
    Cardinality(Vec<&'static str>),
    HasExtension(String),
    /// A mapping before had the same text.
    Seen(Format, RefCell<HashSet<String>>),
    /// The confidence, with what reviewers think of it, is above this, or below.
    Confidence { below: bool, than: f64 },
    /// The filter around a rule.
    Shared(Rc<Filter>),
    Not(Box<Filter>),
    Both(Box<Filter>, Box<Filter>),
    Either(Box<Filter>, Box<Filter>),
}

impl Filter {
    pub fn takes(&self, mapping: &Mapping) -> bool {
        match self {
            Filter::All => true,
            Filter::None => false,
            Filter::Text { slot, text, begins } => {
                let is = |value: &str| if *begins { value.starts_with(text.as_str()) } else { value == text };
                match mapping.slots.get(*slot) {
                    Some(Value::Text(value)) => is(value),
                    Some(Value::List(items)) => items.iter().any(|item| is(item)),
                    _ => false,
                }
            }
            Filter::Empty(slot) => match mapping.slots.get(*slot) {
                None => true,
                Some(Value::Text(text)) => text.is_empty(),
                Some(Value::List(items)) => items.is_empty(),
                Some(Value::Number(_)) => false,
            },
            Filter::Compared { slot, to, how } => match (mapping.slots.get(*slot), to) {
                (Some(Value::Number(value)), Value::Number(to)) => value.partial_cmp(to).is_some_and(how),
                (Some(Value::Text(value)), Value::Text(to)) => how(value.cmp(to)),
                _ => false,
            },
            Filter::Affirmed => mapping.get("predicate_modifier").is_none(),
            Filter::Denied => mapping.get("predicate_modifier").is_some(),
            Filter::Cardinality(any) => mapping.text("mapping_cardinality").is_some_and(|cardinality| any.contains(&cardinality)),
            Filter::HasExtension(property) => mapping.extensions.as_ref().is_some_and(|extensions| extensions.contains_key(property)),
            Filter::Seen(key, seen) => !seen.borrow_mut().insert(key.of(mapping)),
            Filter::Confidence { below, than } => {
                let number = |slot: &str| match mapping.get(slot) {
                    Some(Value::Number(number)) => *number,
                    _ => 1.0,
                };
                let (confidence, agreement) = (number("confidence"), number("reviewer_agreement"));
                let weight = agreement.abs();
                let both = (1.0 - weight) * confidence + weight * ((agreement + 1.0) / 2.0);
                if *below {
                    both < *than
                } else {
                    both > *than
                }
            }
            Filter::Shared(filter) => filter.takes(mapping),
            Filter::Not(filter) => !filter.takes(mapping),
            Filter::Both(one, other) => one.takes(mapping) && other.takes(mapping),
            Filter::Either(one, other) => one.takes(mapping) || other.takes(mapping),
        }
    }

    /// Whether the filter asks for the cardinality of a mapping.
    fn needs_cardinality(&self) -> bool {
        match self {
            Filter::Cardinality(_) => true,
            Filter::Empty(slot) => Of::Mapping.at(*slot).kind == Kind::Cardinality,
            Filter::Shared(filter) => filter.needs_cardinality(),
            Filter::Not(filter) => filter.needs_cardinality(),
            Filter::Both(one, other) | Filter::Either(one, other) => one.needs_cardinality() || other.needs_cardinality(),
            _ => false,
        }
    }
}

// ───────────────────────────────── actions ─────────────────────────────────

/// What a slot is given.
enum Edit {
    To(Option<Value>),
    /// What a format makes of the mapping; nothing where the slot cannot have that.
    Filled(Format),
    /// Its own text with what a pattern finds replaced.
    Replaced(crate::dosdp::java::Regex, String),
}

enum Action {
    Include,
    Stop,
    /// Turn the mapping round, by its own inverse predicate or the one a format makes.
    Invert { predicate: Option<Format>, justify: bool },
    Edit(Vec<(u8, Edit)>),
    /// Say the cardinality of the mappings, among those alike in these slots.
    InferCardinality(Vec<&'static str>),
    /// Give a variable a value for these mappings.
    SetVariable(String, String),
}

struct Rule {
    filter: Rc<Filter>,
    action: Action,
}

/// Rules, with the prefixes and the variables they are written with.
pub struct Rules {
    rules: Vec<Rule>,
    names: Names,
    /// The prefixes the rules use and nothing declares.
    undeclared: BTreeSet<String>,
}

impl Rules {
    pub fn new(prefixes: &Prefixes) -> Rules {
        let mut known = Prefixes::builtin();
        known.extend(prefixes);
        Rules { rules: Vec::new(), names: Names::new(known), undeclared: BTreeSet::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// The prefixes of the rules, the ones no set has to declare among them.
    pub fn prefixes(&self) -> &Prefixes {
        &self.names.prefixes
    }

    /// Take in the rules of `text`.
    pub fn read(&mut self, text: &str) -> Result<()> {
        let mut words = Words::of(text)?;
        words.blanks();
        while words.take("prefix") {
            words.blanks();
            let name = words.of_kind(Token::Prefix).ok_or_else(|| words.unexpected("a prefix"))?;
            words.blanks();
            let iri = words.of_kind(Token::Iri).ok_or_else(|| words.unexpected("the IRI of a prefix"))?;
            self.names.prefixes.set(name.trim_end_matches(':'), &iri[1..iri.len() - 1]);
            words.blanks();
        }
        self.names = Names { serial: self.names.serial.clone(), variables: self.names.variables.take().into(), ..Names::new(self.names.prefixes.clone()) };
        // A line that is a call alone states something ahead of the rules; one that goes on is
        // a rule whose filter begins with a function.
        while matches!(words.peek(), Some((Token::Function, _))) {
            let start = words.at;
            let (name, arguments, keyed) = self.call(&mut words)?;
            words.blanks();
            if !words.take(";") {
                words.at = start;
                break;
            }
            words.blanks();
            if name != "set_var" {
                bail!("Unrecognised function: {name}");
            }
            let [name, value] = exactly(&name, arguments, &keyed)?;
            self.variable(&name).borrow_mut().push((None, value));
        }
        while words.peek().is_some() {
            self.rule(&mut words, None)?;
            words.blanks();
        }
        if !self.undeclared.is_empty() {
            bail!("Undeclared prefix: {}", self.undeclared.iter().map(String::as_str).collect::<Vec<_>>().join(", "));
        }
        Ok(())
    }

    fn variable(&self, name: &str) -> super::format::Variable {
        self.names.variables.borrow_mut().entry(name.to_string()).or_default().clone()
    }

    /// Read a rule, for the mappings `around` takes where it is given.
    fn rule(&mut self, words: &mut Words, around: Option<&Rc<Filter>>) -> Result<()> {
        if words.take("[") {
            loop {
                words.of_kind(Token::Tag).ok_or_else(|| words.unexpected("a tag"))?;
                if !words.take(",") {
                    break;
                }
            }
            words.expect("]")?;
            words.blanks();
        }
        let own = self.filters(words)?;
        let filter = Rc::new(match around {
            Some(around) => Filter::Both(Box::new(Filter::Shared(around.clone())), Box::new(own)),
            None => own,
        });
        words.blanks();
        if words.take("->") {
            words.blanks();
            if !words.take("{") {
                return self.action(words, &filter);
            }
            words.blanks();
            loop {
                self.action(words, &filter)?;
                words.blanks();
                if words.take("}") {
                    return Ok(());
                }
            }
        }
        if !words.take("{") {
            return Err(words.unexpected("`->` or `{`"));
        }
        words.blanks();
        loop {
            self.rule(words, Some(&filter))?;
            words.blanks();
            if words.take("}") {
                return Ok(());
            }
        }
    }

    /// Filters, each joined with all that stands ahead of it: by the `&&` or the `||` between
    /// them, which have a blank on either side, or as by `&&` where there is a blank alone.
    fn filters(&mut self, words: &mut Words) -> Result<Filter> {
        let mut filter = self.filter(words)?;
        loop {
            let end = words.at;
            words.blanks();
            let apart = words.at > end;
            let either = apart && words.take("||");
            if either || apart && words.take("&&") {
                words.of_kind(Token::Blank).ok_or_else(|| words.unexpected("a blank"))?;
                words.blanks();
            } else if !apart || !words.at_filter() {
                words.at = end;
                return Ok(filter);
            }
            let next = self.filter(words)?;
            filter = if either { Filter::Either(Box::new(filter), Box::new(next)) } else { Filter::Both(Box::new(filter), Box::new(next)) };
        }
    }

    fn filter(&mut self, words: &mut Words) -> Result<Filter> {
        if words.take("!") {
            words.blanks();
            return Ok(Filter::Not(Box::new(self.filter(words)?)));
        }
        if words.take("(") {
            words.blanks();
            let filter = self.filters(words)?;
            words.blanks();
            words.expect(")")?;
            return Ok(filter);
        }
        if words.take("predicate_modifier==Not") {
            return Ok(Filter::Denied);
        }
        if let Some((Token::Function, _)) = words.peek() {
            let (name, arguments, keyed) = self.call(words)?;
            return self.function(&name, arguments, &keyed);
        }
        let named = words.peek().filter(|(token, name)| *token == Token::Itself && field(name).is_some()).map(|(_, name)| name.to_string());
        let Some(name) = named else { return Err(words.unexpected("a filter")) };
        words.at += 1;
        let (at, slot) = field(&name).and_then(|slot| Of::Mapping.slot(slot)).ok_or_else(|| anyhow!("{name} is no slot"))?;
        let filter = match slot.kind {
            Kind::Number(..) | Kind::Date => self.compared(words, at, slot)?,
            _ => {
                words.expect("==")?;
                self.equals(words, at, slot)?
            }
        };
        // A predicate that is denied is another one, unless it is asked for by itself.
        if matches!(name.as_str(), "predicate" | "predicate_label") && !matches!(filter, Filter::All) {
            return Ok(Filter::Both(Box::new(filter), Box::new(Filter::Affirmed)));
        }
        Ok(filter)
    }

    fn compared(&mut self, words: &mut Words, at: u8, slot: &Slot) -> Result<Filter> {
        use std::cmp::Ordering;
        let how: [(&str, fn(Ordering) -> bool); 5] =
            [("==", Ordering::is_eq), (">=", Ordering::is_ge), ("<=", Ordering::is_le), (">", Ordering::is_gt), ("<", Ordering::is_lt)];
        let Some((sign, how)) = how.into_iter().find(|(sign, _)| words.take(sign)) else { return Err(words.unexpected("`==`")) };
        if sign == "==" && words.of_kind(Token::Empty).is_some() {
            return Ok(Filter::Empty(at));
        }
        if slot.kind == Kind::Date {
            let date = words.of_kind(Token::Date).ok_or_else(|| words.unexpected("a date"))?;
            return Ok(Filter::Compared { slot: at, to: Value::Text(date), how });
        }
        let number = words.of_kind(Token::Decimal).ok_or_else(|| words.unexpected("a number with a point"))?;
        Ok(Filter::Compared { slot: at, to: Value::Number(number.parse()?), how })
    }

    fn equals(&mut self, words: &mut Words, at: u8, slot: &Slot) -> Result<Filter> {
        if slot.kind == Kind::Cardinality {
            if words.of_kind(Token::Empty).is_some() {
                return Ok(Filter::Empty(at));
            }
            let value = words.of_kind(Token::Cardinality).ok_or_else(|| words.unexpected("a cardinality"))?;
            return Ok(Filter::Cardinality(match value.as_str() {
                "*:n" => vec!["1:n", "n:n"],
                "*:1" => vec!["1:1", "n:1"],
                "n:*" => vec!["n:1", "n:n"],
                "1:*" => vec!["1:1", "1:n"],
                value => super::CARDINALITIES.into_iter().filter(|known| *known == value).collect(),
            }));
        }
        let text = if slot.kind == Kind::Entity {
            if words.take("*") {
                return Ok(Filter::All);
            }
            if words.of_kind(Token::Empty).is_some() {
                return Ok(Filter::Empty(at));
            }
            let curie = words.of_kind(Token::Curie).ok_or_else(|| words.unexpected("a CURIE"))?;
            self.names.prefixes.expand(&curie, &mut self.undeclared)
        } else {
            unquoted(&words.of_kind(Token::Text).ok_or_else(|| words.unexpected("a text in quotation marks"))?)
        };
        Ok(match (text.as_str(), slot.kind) {
            ("*", _) => Filter::All,
            ("", _) => Filter::Empty(at),
            (kind, Kind::EntityType) => match super::entity_type(kind) {
                Some(kind) => Filter::Text { slot: at, text: kind.to_string(), begins: false },
                None => Filter::None,
            },
            (text, _) => {
                let begins = text.strip_suffix('*');
                Filter::Text { slot: at, text: begins.unwrap_or(text).to_string(), begins: begins.is_some() }
            }
        })
    }

    /// A call: the name of its function, its arguments, and those that have a name of theirs.
    #[allow(clippy::type_complexity)]
    fn call(&mut self, words: &mut Words) -> Result<(String, Vec<String>, Vec<(String, String)>)> {
        let name = words.of_kind(Token::Function).ok_or_else(|| words.unexpected("a function"))?;
        let name = name.trim_end_matches('(').to_string();
        let (mut arguments, mut keyed) = (Vec::new(), Vec::new());
        words.blanks();
        while !words.is(")") {
            let key = words.of_kind(Token::Key).map(|key| key[1..key.len() - 1].to_string());
            let Some((token, text)) = words.peek().map(|(token, text)| (token, text.to_string())) else { return Err(words.unexpected("`)`")) };
            let argument = match token {
                Token::Text => unquoted(&text),
                Token::Placeholder => text,
                Token::Iri => text[1..text.len() - 1].to_string(),
                Token::Curie => self.names.prefixes.expand(&text, &mut self.undeclared),
                _ => return Err(words.unexpected("an argument")),
            };
            words.at += 1;
            match key {
                Some(key) => keyed.push((key, argument)),
                None => arguments.push(argument),
            }
            words.blanks();
            if words.take(",") {
                words.blanks();
            } else if !words.is(")") {
                return Err(words.unexpected("`,` or `)`"));
            }
        }
        words.expect(")")?;
        Ok((name, arguments, keyed))
    }

    /// The filter a function is.
    fn function(&mut self, name: &str, arguments: Vec<String>, keyed: &[(String, String)]) -> Result<Filter> {
        match name {
            "is_duplicate" => {
                let [key] = exactly(name, arguments, keyed)?;
                Ok(Filter::Seen(Format::parse(&key, &self.names)?, RefCell::default()))
            }
            "has_extension" => {
                let [property] = exactly(name, arguments, keyed)?;
                Ok(Filter::HasExtension(property))
            }
            "confidence" if Release::current() >= Release::V1_7 => {
                let [than] = exactly(name, arguments, keyed)?;
                let below = than.starts_with('<');
                let number = than.strip_prefix(['<', '>']).unwrap_or(&than);
                let number = crate::java_number::parse_double(number).ok_or_else(|| anyhow!("Invalid argument for confidence_filter function: {than}"))?;
                Ok(Filter::Confidence { below, than: number })
            }
            "uriexpr_contains" => bail!("the filter {name} is not one owlmake has"),
            _ => bail!("Unrecognised filter: {name}"),
        }
    }

    fn action(&mut self, words: &mut Words, filter: &Rc<Filter>) -> Result<()> {
        let (name, arguments, keyed) = self.call(words)?;
        words.blanks();
        words.expect(";")?;
        let wrong = |e: anyhow::Error| anyhow!("Invalid argument for function {name}: {e}");
        let action = match name.as_str() {
            "include" => {
                let [] = exactly(&name, arguments, &keyed)?;
                Action::Include
            }
            "stop" => {
                let [] = exactly(&name, arguments, &keyed)?;
                Action::Stop
            }
            "invert" => {
                let yes = |key: &str| keyed.iter().any(|(name, value)| name == key && ["yes", "true", "on"].contains(&value.to_lowercase().as_str()));
                let of_1_7 = Release::current() >= Release::V1_7;
                if yes("fill_derived_from") && of_1_7 {
                    bail!("the argument fill_derived_from of invert is not one owlmake has");
                }
                if arguments.len() > 1 {
                    bail!("Invalid call for function {name}");
                }
                let predicate = arguments.first().map(|predicate| Format::parse(predicate, &self.names)).transpose()?;
                Action::Invert { predicate, justify: yes("fill_justification") && of_1_7 }
            }
            "assign" => {
                if arguments.is_empty() || arguments.len() % 2 != 0 {
                    bail!("Invalid call for function {name}");
                }
                let edits = arguments.chunks(2).map(|pair| self.assigned(&pair[0], &pair[1], true)).collect::<Result<_>>();
                Action::Edit(edits.map_err(wrong)?)
            }
            "edit" if Release::current() < Release::V1_7 => {
                let mut edits = Vec::new();
                for argument in &arguments {
                    let (slot, value) = argument.split_once('=').ok_or_else(|| anyhow!("expected \"key=value\" pair, found {argument}")).map_err(wrong)?;
                    edits.push(self.assigned(slot, value, false).map_err(wrong)?);
                }
                if edits.is_empty() {
                    bail!("Invalid call for function {name}");
                }
                Action::Edit(edits)
            }
            "replace" => {
                if arguments.is_empty() || arguments.len() % 3 != 0 {
                    bail!("Invalid call for function {name}");
                }
                let mut edits = Vec::new();
                for triple in arguments.chunks(3) {
                    let (at, slot) = Of::Mapping.slot(&triple[0]).ok_or_else(|| wrong(anyhow!("Invalid slot name: {}", triple[0])))?;
                    if !matches!(slot.kind, Kind::Text | Kind::Entity | Kind::Uri) {
                        return Err(wrong(anyhow!("Replacement operation not supported for slot '{}'", slot.name)));
                    }
                    let pattern = crate::dosdp::java::Regex::new(&triple[1]).map_err(|e| wrong(anyhow!("Invalid regular expression: {e}")))?;
                    edits.push((at, Edit::Replaced(pattern, triple[2].clone())));
                }
                Action::Edit(edits)
            }
            "infer_cardinality" => {
                Action::InferCardinality(arguments.iter().filter_map(|name| Of::Mapping.slot(name)).map(|(_, slot)| slot.name).collect())
            }
            "set_var" => {
                let [name, value] = exactly(&name, arguments, &keyed)?;
                Action::SetVariable(name, value)
            }
            "uriexpr_toext" => bail!("the function {name} is not one owlmake has"),
            _ => bail!("Unrecognised function: {name}"),
        };
        self.rules.push(Rule { filter: filter.clone(), action });
        Ok(())
    }

    /// What `slot` is given for `value`, which is a format where it may be one.
    fn assigned(&mut self, slot: &str, value: &str, formatted: bool) -> Result<(u8, Edit)> {
        let (at, slot) = Of::Mapping.slot(slot).ok_or_else(|| anyhow!("Invalid slot name: {slot}"))?;
        if formatted && value.contains("%{") {
            return Ok((at, Edit::Filled(Format::parse(value, &self.names)?)));
        }
        if value.is_empty() {
            if matches!(slot.name, "subject_id" | "object_id" | "predicate_id") {
                bail!("Cannot set slot \"{}\" to nothing", slot.name);
            }
            return Ok((at, Edit::To(None)));
        }
        let given = given(slot, value, &self.names.prefixes, &mut self.undeclared);
        Ok((at, Edit::To(Some(given.ok_or_else(|| anyhow!("Invalid value \"{value}\" for slot \"{}\"", slot.name))?))))
    }

    /// The mappings of a set the rules take into the result, in the order they are.
    pub fn apply(&self, mappings: Vec<Mapping>, all_others: bool) -> Result<Vec<Mapping>> {
        // An edit makes a mapping of its own. What a rule says of a mapping later, its
        // cardinality, it says of one that is in the result already as well.
        let mut mappings = mappings;
        let mut current: Vec<usize> = (0..mappings.len()).collect();
        let mut result = Vec::new();
        let infers = self.rules.iter().any(|rule| matches!(rule.action, Action::InferCardinality(_)));
        // What a set says of its cardinalities is taken for stale.
        let mut stale = !infers;
        for rule in &self.rules {
            if stale && rule.filter.needs_cardinality() {
                Set::fill_cardinality(&mut mappings, &current, &[]);
                stale = false;
            }
            match &rule.action {
                Action::InferCardinality(scope) => {
                    let of: Vec<usize> = current.iter().copied().filter(|&i| rule.filter.takes(&mappings[i])).collect();
                    Set::fill_cardinality(&mut mappings, &of, scope);
                    continue;
                }
                Action::SetVariable(name, value) => {
                    self.variable(name).borrow_mut().insert(0, (Some(rule.filter.clone()), value.clone()));
                    continue;
                }
                _ => {}
            }
            let mut kept = Vec::with_capacity(current.len());
            for i in current {
                if !rule.filter.takes(&mappings[i]) {
                    kept.push(i);
                    continue;
                }
                let edited = match &rule.action {
                    Action::Include => {
                        result.push(i);
                        kept.push(i);
                        continue;
                    }
                    Action::Invert { predicate, justify } => {
                        let mapping = &mappings[i];
                        let predicate = match predicate {
                            Some(format) => Some(format.of(mapping)),
                            None => mapping.inverse_predicate().map(str::to_string),
                        };
                        predicate.map(|predicate| {
                            let mut inverted = mapping.inverted(&predicate);
                            if *justify {
                                inverted.set_text("mapping_justification", "https://w3id.org/semapv/vocab/MappingInversion");
                            }
                            inverted
                        })
                    }
                    Action::Edit(edits) => Some(self.edited(&mappings[i], edits)?),
                    _ => None,
                };
                let Some(edited) = edited else {
                    stale = !infers;
                    continue;
                };
                if ["subject", "object"].iter().any(|side| edited.side(side) != mappings[i].side(side)) {
                    stale = !infers;
                }
                kept.push(mappings.len());
                mappings.push(edited);
            }
            current = kept;
        }
        if all_others {
            result.extend(current);
        }
        Ok(result.into_iter().map(|i| mappings[i].clone()).collect())
    }

    fn edited(&self, mapping: &Mapping, edits: &[(u8, Edit)]) -> Result<Mapping> {
        let mut edited = mapping.clone();
        for (at, edit) in edits {
            let slot = Of::Mapping.at(*at);
            let value = match edit {
                Edit::To(value) => value.clone(),
                Edit::Filled(format) => given(slot, &format.of(mapping), &self.names.prefixes, &mut BTreeSet::new()),
                Edit::Replaced(pattern, with) => {
                    let replaced = |text: &str| pattern.replace_all(text, with).map_err(|e| anyhow!(e));
                    match mapping.slots.get(*at) {
                        Some(Value::Text(text)) => Some(Value::Text(replaced(text)?)),
                        Some(Value::List(items)) => Some(Value::List(items.iter().map(|item| replaced(item)).collect::<Result<_>>()?)),
                        other => other.cloned(),
                    }
                }
            };
            if let (Kind::Number(least, most), Some(Value::Number(number))) = (slot.kind, &value) {
                if *number < f64::from(least) || *number > f64::from(most) {
                    bail!("Invalid value for {}", slot.name);
                }
            }
            // Before ODK 1.7 a number is not taken away, nor replaced by what is none.
            if value.is_none() && matches!(slot.kind, Kind::Number(..)) && Release::current() < Release::V1_7 {
                continue;
            }
            edited.slots.set(*at, value);
        }
        Ok(edited)
    }
}

/// The value a rule gives a slot, where the slot can have it.
fn given(slot: &Slot, text: &str, prefixes: &Prefixes, undeclared: &mut BTreeSet<String>) -> Option<Value> {
    let mut one = |text: &str| if slot.kind == Kind::Entity { prefixes.expand(text, undeclared) } else { text.to_string() };
    if slot.list {
        let mut items: Vec<&str> = text.split('|').collect();
        while items.last().is_some_and(|item| item.is_empty()) {
            items.pop();
        }
        return Some(Value::List(items.into_iter().map(|item| one(item.trim())).collect()));
    }
    match slot.kind {
        Kind::Text | Kind::Entity | Kind::Uri => Some(Value::Text(one(text))),
        Kind::Number(..) => crate::java_number::parse_double(text).map(Value::Number),
        Kind::Date => super::read::day(text).filter(|day| day == text).map(Value::Text),
        Kind::EntityType => super::entity_type(text).map(|kind| Value::Text(kind.to_string())),
        Kind::Modifier => (text == "Not").then(|| Value::Text(text.to_string())),
        Kind::Cardinality => super::CARDINALITIES.contains(&text).then(|| Value::Text(text.to_string())),
    }
}

/// The arguments of a call that takes as many, and none by name.
fn exactly<const N: usize>(name: &str, arguments: Vec<String>, _keyed: &[(String, String)]) -> Result<[String; N]> {
    arguments.try_into().map_err(|_| anyhow!("Invalid call for function {name}"))
}
