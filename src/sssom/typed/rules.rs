//! SSSOM/Transform, the language of rules that select and edit mappings, and make something
//! of them.
//!
//! A rule is a filter and what is done with the mappings it takes: `FILTER -> ACTION;`, or
//! `FILTER { … }` around rules for some of those. Each rule goes through all the mappings
//! before the next one does. `invert()`, `assign(…)`, `replace(…)` and `edit(…)` change a
//! mapping for the rules behind them, and `stop()` keeps it from them. A set of rules can
//! begin with prefixes and with variables.
//!
//! What a rule makes of a mapping is for whoever runs the rules to say ([`Making`]):
//! `sssom transform` takes it into its result ([`Include`]), and `sssom:inject` makes an axiom
//! of it. The rules `sssom:inject` runs also ask of the ontology ([`Ontology`]), as
//! `exists(…)` and `is_a(…)` do, and a side that a set gives no label has the ontology's. This
//! is the one reader of the language, and the one place that runs it.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use anyhow::{anyhow, bail, Result};

use super::format::{Format, Names};
use super::{Kind, Mapping, Of, Prefixes, Set, Slot, Value};
use crate::emulation::Behaviour;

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
            // A comment goes to the end of its line.
            if let Some(comment) = rest.strip_prefix('#') {
                rest = comment.split_once('\n').map_or("", |(_, after)| after);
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
pub enum Filter<'a> {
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
    Seen(Format<'a>, RefCell<HashSet<String>>),
    /// The confidence, with what reviewers think of it, is above this, or below.
    Confidence { below: bool, than: f64 },
    /// The ontology has the entity, and it is not a deprecated one.
    Exists(Format<'a>, &'a dyn Ontology),
    /// The first entity is the second, or stands below it.
    IsA { entity: Format<'a>, parent: Format<'a>, among: Option<Among>, ontology: &'a dyn Ontology },
    /// The filter around a rule.
    Shared(Rc<Filter<'a>>),
    Not(Box<Filter<'a>>),
    Both(Box<Filter<'a>>, Box<Filter<'a>>),
    Either(Box<Filter<'a>>, Box<Filter<'a>>),
}

/// What rules ask of an ontology.
pub trait Ontology {
    /// Whether it has an entity, and not a deprecated one.
    fn has(&self, iri: &str) -> bool;
    /// Whether an entity is `parent` or stands below it.
    fn is_a(&self, iri: &str, parent: &str, among: Option<Among>) -> bool;
    /// The label it gives an entity.
    fn label(&self, iri: &str) -> Option<&str>;
}

/// Among what an entity is looked for below another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Among {
    Classes,
    Properties,
}

impl<'a> Filter<'a> {
    /// What this filter does not take.
    pub fn not(self) -> Filter<'a> {
        Filter::Not(Box::new(self))
    }

    pub fn and(self, other: Filter<'a>) -> Filter<'a> {
        Filter::Both(Box::new(self), Box::new(other))
    }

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
            Filter::Exists(entity, ontology) => ontology.has(&entity.of(mapping)),
            Filter::IsA { entity, parent, among, ontology } => ontology.is_a(&entity.of(mapping), &parent.of(mapping), *among),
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
enum Edit<'a> {
    To(Option<Value>),
    /// What a format makes of the mapping; nothing where the slot cannot have that.
    Filled(Format<'a>),
    /// A pattern, and what stands for each place it is found in.
    Replaced(crate::dosdp::java::Regex, String),
}

enum Action<'a, M> {
    Stop,
    /// Turn the mapping round, by the predicate of a format or by the inverse of its own, and
    /// have it say that it was, and from which mapping it was made.
    Invert { predicate: Option<Format<'a>>, justify: bool, derive: bool },
    Edit(Vec<(u8, Edit<'a>)>),
    /// Say the cardinality of the mappings, among those alike in these slots.
    InferCardinality(Vec<&'static str>),
    /// Give a variable a value for these mappings.
    SetVariable(String, Rc<Format<'a>>),
    Make(M),
}

/// What a rule makes of a mapping, by the functions there are for that.
pub trait Making<'a>: Sized {
    /// What a call says, where its function is one of them.
    fn of(call: &Call, names: &Names<'a>) -> Result<Option<Self>>;
}

/// Takes the mapping into the result, as it then is: `include()`.
pub struct Include;

impl<'a> Making<'a> for Include {
    fn of(call: &Call, _names: &Names<'a>) -> Result<Option<Include>> {
        Ok(match call.name.as_str() {
            "include" => {
                let [] = call.arguments()?;
                Some(Include)
            }
            _ => None,
        })
    }
}

/// A call of a function.
pub struct Call {
    pub name: String,
    pub arguments: Vec<String>,
    /// The arguments that have a name, `/name="value"`.
    pub named: Vec<(String, String)>,
}

impl Call {
    /// The arguments of a function that takes as many.
    pub fn arguments<const N: usize>(&self) -> Result<[String; N]> {
        self.arguments.clone().try_into().map_err(|_| anyhow!("Invalid call for function {}", self.name))
    }

    /// The arguments of a function that takes as many, and the one that in ODK 1.6 can stand
    /// behind them.
    pub fn arguments_and_last<const N: usize>(&self) -> Result<([String; N], Option<&str>)> {
        match self.arguments.split_last() {
            Some((last, ahead)) if ahead.len() == N && Behaviour::SssomJavaOf1_6.is_reproduced() => {
                Ok((ahead.to_vec().try_into().expect("they are as many"), Some(last)))
            }
            _ => Ok((self.arguments()?, None)),
        }
    }

    /// The argument of this name.
    pub fn named(&self, name: &str) -> Option<&str> {
        self.named.iter().rev().find(|(given, _)| given == name).map(|(_, value)| value.as_str())
    }
}

struct Rule<'a, M> {
    /// The tags of the rule, and those of the rules it stands in.
    tags: Vec<String>,
    filter: Rc<Filter<'a>>,
    /// Whether the mappings are counted anew for its filter, where some have gone or changed.
    counts: bool,
    action: Action<'a, M>,
}

/// Rules, with the prefixes and the variables they are written with.
pub struct Rules<'a, M> {
    rules: Vec<Rule<'a, M>>,
    names: Names<'a>,
    /// The prefixes the rules use and nothing declares.
    undeclared: BTreeSet<String>,
    /// The entities a `declare(…)` names, each behind the kind it is of.
    declared: Vec<(String, String)>,
}

impl<'a> Rules<'a, Include> {
    /// The mappings of a set the rules take into the result, in the order they are taken, and
    /// behind them all the others that are left where those are asked for.
    pub fn apply(&self, mappings: Vec<Mapping>, all_others: bool) -> Result<Vec<Mapping>> {
        let mut included = Vec::new();
        let (mappings, left) = self.run(mappings, |Include, _, _, at| {
            included.push(at);
            Ok(())
        })?;
        if all_others {
            included.extend(left);
        }
        Ok(included.into_iter().map(|at| mappings[at].clone()).collect())
    }
}

/// What a rule that is put ahead of others does.
pub enum First<M> {
    Stop,
    Invert,
    Make(M),
}

impl<'a, M: Making<'a>> Rules<'a, M> {
    pub fn new(prefixes: &Prefixes, ontology: Option<&'a dyn Ontology>) -> Rules<'a, M> {
        let mut known = Prefixes::builtin();
        known.extend(prefixes);
        Rules { rules: Vec::new(), names: Names::new(known, ontology), undeclared: BTreeSet::new(), declared: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// The prefixes of the rules, the ones no set has to declare among them.
    pub fn prefixes(&self) -> &Prefixes {
        &self.names.prefixes
    }

    /// What the names in a format of these rules stand for.
    pub fn names(&self) -> &Names<'a> {
        &self.names
    }

    /// The entities a `declare(…)` names, each behind the kind it is of.
    pub fn declared(&self) -> &[(String, String)] {
        &self.declared
    }

    /// Put rules ahead of these. The mappings are not counted for them.
    pub fn begin_with(&mut self, rules: Vec<(Filter<'a>, First<M>)>) {
        let rules = rules.into_iter().map(|(filter, first)| {
            let action = match first {
                First::Stop => Action::Stop,
                First::Invert => Action::Invert { predicate: None, justify: false, derive: false },
                First::Make(made) => Action::Make(made),
            };
            Rule { tags: Vec::new(), filter: Rc::new(filter), counts: false, action }
        });
        self.rules.splice(0..0, rules.collect::<Vec<_>>());
    }

    /// Keep the rules whose tags are such.
    pub fn retain(&mut self, are: impl Fn(&[String]) -> bool) {
        self.rules.retain(|rule| are(&rule.tags));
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
        self.names = Names {
            serial: self.names.serial.clone(),
            variables: self.names.variables.take().into(),
            ..Names::new(self.names.prefixes.clone(), self.names.ontology)
        };
        // A line that is a call alone states something ahead of the rules; one that goes on is
        // a rule whose filter begins with a function.
        while matches!(words.peek(), Some((Token::Function, _))) {
            let start = words.at;
            let call = self.call(&mut words)?;
            words.blanks();
            if !words.take(";") {
                words.at = start;
                break;
            }
            words.blanks();
            self.directive(&call)?;
        }
        while words.peek().is_some() {
            self.rule(&mut words, None, &[])?;
            words.blanks();
        }
        if !self.undeclared.is_empty() {
            bail!("Undeclared prefix: {}", self.undeclared.iter().map(String::as_str).collect::<Vec<_>>().join(", "));
        }
        Ok(())
    }

    /// Take in a call that stands ahead of the rules: a variable all mappings have, or
    /// entities that the axioms made of them may name although the ontology does not declare
    /// them.
    fn directive(&mut self, call: &Call) -> Result<()> {
        let of_1_6 = Behaviour::SssomJavaOf1_6.is_reproduced() && self.names.ontology.is_some();
        match call.name.as_str() {
            // In ODK 1.6 a value can be for the mappings of which a side stands below a class.
            "set_var" if of_1_6 && call.arguments.len() == 3 => {
                let [name, value, condition] = call.arguments()?;
                let filter = self.stands_below(&condition)?;
                self.names.variable(&name).say(Some(Rc::new(filter)), self.names.value(&value)?);
            }
            "set_var" => {
                let [name, value] = call.arguments()?;
                self.names.variable(&name).say(None, self.names.value(&value)?);
            }
            "declare_class" | "declare_object_property" if of_1_6 => {
                if call.arguments.is_empty() {
                    bail!("Invalid call for function {}", call.name);
                }
                let kind = call.name.trim_start_matches("declare_");
                self.declared.extend(call.arguments.iter().map(|iri| (kind.to_string(), iri.clone())));
            }
            "declare" if self.names.ontology.is_some() => {
                let kind = call.named("type").unwrap_or("class");
                const KINDS: [&str; 6] = ["class", "object_property", "data_property", "individual", "datatype", "annotation_property"];
                if !KINDS.contains(&kind) {
                    bail!("declare: `{kind}` is no type of entity");
                }
                if call.arguments.is_empty() {
                    bail!("Invalid call for function {}", call.name);
                }
                self.declared.extend(call.arguments.iter().map(|iri| (kind.to_string(), iri.clone())));
            }
            name => bail!("Unrecognised function: {name}"),
        }
        Ok(())
    }

    /// The filter that a condition is, `%subject_id is_a EX:1`.
    fn stands_below(&mut self, condition: &str) -> Result<Filter<'a>> {
        let mut words = condition.splitn(3, ' ');
        let (Some(side @ ("%subject_id" | "%object_id")), Some("is_a"), Some(parent), Some(ontology)) =
            (words.next(), words.next(), words.next(), self.names.ontology)
        else {
            bail!("Invalid condition for set_var: {condition}");
        };
        let parent = self.names.prefixes.expand(parent, &mut self.undeclared);
        let [entity, parent] = [side, &parent].map(|text| Format::parse(text, &self.names));
        Ok(Filter::IsA { entity: entity?, parent: parent?, among: Some(Among::Classes), ontology })
    }

    /// Read a rule, for the mappings `around` takes where it is given; `outer` are the tags of
    /// the rules it stands in.
    fn rule(&mut self, words: &mut Words, around: Option<&Rc<Filter<'a>>>, outer: &[String]) -> Result<()> {
        let mut tags = outer.to_vec();
        if words.take("[") {
            loop {
                tags.push(words.of_kind(Token::Tag).ok_or_else(|| words.unexpected("a tag"))?);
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
                return self.action(words, &filter, &tags);
            }
            words.blanks();
            loop {
                self.action(words, &filter, &tags)?;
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
            self.rule(words, Some(&filter), &tags)?;
            words.blanks();
            if words.take("}") {
                return Ok(());
            }
        }
    }

    /// Filters, each joined with all that stands ahead of it: by the `&&` or the `||` between
    /// them, which have a blank on either side, or as by `&&` where there is a blank alone.
    fn filters(&mut self, words: &mut Words) -> Result<Filter<'a>> {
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

    fn filter(&mut self, words: &mut Words) -> Result<Filter<'a>> {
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
            let call = self.call(words)?;
            return self.function(&call);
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

    fn compared(&mut self, words: &mut Words, at: u8, slot: &Slot) -> Result<Filter<'a>> {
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

    fn equals(&mut self, words: &mut Words, at: u8, slot: &Slot) -> Result<Filter<'a>> {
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

    fn call(&mut self, words: &mut Words) -> Result<Call> {
        let name = words.of_kind(Token::Function).ok_or_else(|| words.unexpected("a function"))?;
        let name = name.trim_end_matches('(').to_string();
        let (mut arguments, mut named) = (Vec::new(), Vec::new());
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
                Some(key) => named.push((key, argument)),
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
        Ok(Call { name, arguments, named })
    }

    /// The filter a function is.
    fn function(&mut self, call: &Call) -> Result<Filter<'a>> {
        match (call.name.as_str(), self.names.ontology) {
            ("is_duplicate", _) => {
                let [key] = call.arguments()?;
                Ok(Filter::Seen(Format::parse(&key, &self.names)?, RefCell::default()))
            }
            ("has_extension", _) => {
                let [property] = call.arguments()?;
                Ok(Filter::HasExtension(property))
            }
            ("confidence", _) if !Behaviour::SssomJavaOf1_6_1.is_reproduced() => {
                let [than] = call.arguments()?;
                let below = than.starts_with('<');
                let number = than.strip_prefix(['<', '>']).unwrap_or(&than);
                let number = crate::java_number::parse_double(number).ok_or_else(|| anyhow!("Invalid argument for confidence_filter function: {than}"))?;
                Ok(Filter::Confidence { below, than: number })
            }
            ("exists", Some(ontology)) => {
                let [entity] = call.arguments()?;
                Ok(Filter::Exists(Format::parse(&entity, &self.names)?, ontology))
            }
            ("is_a", Some(ontology)) => {
                let [entity, parent] = call.arguments()?;
                let among = match call.named("type") {
                    None => None,
                    Some("class") => Some(Among::Classes),
                    Some("property" | "object_property" | "data_property") => Some(Among::Properties),
                    Some(kind) => bail!("is_a: `{kind}` is no type of entity"),
                };
                let [entity, parent] = [entity, parent].map(|text| Format::parse(&text, &self.names));
                Ok(Filter::IsA { entity: entity?, parent: parent?, among, ontology })
            }
            ("uriexpr_contains", _) => bail!("the filter {} is not one owlmake has", call.name),
            (name, _) => bail!("Unrecognised filter: {name}"),
        }
    }

    fn action(&mut self, words: &mut Words, filter: &Rc<Filter<'a>>, tags: &[String]) -> Result<()> {
        let call = self.call(words)?;
        words.blanks();
        words.expect(";")?;
        let (name, arguments) = (call.name.as_str(), &call.arguments);
        let wrong = |e: anyhow::Error| anyhow!("Invalid argument for function {name}: {e}");
        let mut filter = filter.clone();
        let action = match (name, self.names.ontology) {
            ("stop", _) => {
                let [] = call.arguments()?;
                Action::Stop
            }
            // Keeps from the rules behind it a mapping of which the ontology has not the side.
            ("check_subject_existence" | "check_object_existence", Some(ontology)) if Behaviour::SssomJavaOf1_6.is_reproduced() => {
                let [] = call.arguments()?;
                let side = if name == "check_subject_existence" { "%{subject_id}" } else { "%{object_id}" };
                let there = Filter::Exists(Format::parse(side, &self.names)?, ontology);
                filter = Rc::new(Filter::Shared(filter).and(there.not()));
                Action::Stop
            }
            ("invert", _) => {
                let yes = |key: &str| call.named(key).is_some_and(|value| ["yes", "true", "on"].contains(&value.to_lowercase().as_str()));
                let of_1_7 = !Behaviour::SssomJavaOf1_6_1.is_reproduced();
                if arguments.len() > 1 {
                    bail!("Invalid call for function {name}");
                }
                let predicate = arguments.first().map(|predicate| Format::parse(predicate, &self.names)).transpose()?;
                Action::Invert { predicate, justify: yes("fill_justification") && of_1_7, derive: yes("fill_derived_from") && of_1_7 }
            }
            ("assign", _) => {
                if arguments.is_empty() || arguments.len() % 2 != 0 {
                    bail!("Invalid call for function {name}");
                }
                let edits = arguments.chunks(2).map(|pair| self.assigned(&pair[0], &pair[1], true)).collect::<Result<_>>();
                Action::Edit(edits.map_err(wrong)?)
            }
            ("edit", _) if Behaviour::SssomJavaOf1_6_1.is_reproduced() => {
                let mut edits = Vec::new();
                for argument in arguments {
                    let (slot, value) = argument.split_once('=').ok_or_else(|| anyhow!("expected \"key=value\" pair, found {argument}")).map_err(wrong)?;
                    edits.push(self.assigned(slot, value, false).map_err(wrong)?);
                }
                if edits.is_empty() {
                    bail!("Invalid call for function {name}");
                }
                Action::Edit(edits)
            }
            ("replace", _) => {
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
            ("infer_cardinality", _) => {
                Action::InferCardinality(arguments.iter().filter_map(|name| Of::Mapping.slot(name)).map(|(_, slot)| slot.name).collect())
            }
            ("set_var", _) => {
                let [name, value] = call.arguments()?;
                // A variable is one from the first rule that sets it, as it is from a `set_var`
                // ahead of the rules.
                if self.names.ontology.is_some() || !Behaviour::VariableOfARuleIsUnknown.is_reproduced() {
                    self.names.variable(&name);
                }
                Action::SetVariable(name, self.names.value(&value)?)
            }
            ("uriexpr_toext", _) => bail!("the function {name} is not one owlmake has"),
            _ => match M::of(&call, &self.names)? {
                Some(made) => Action::Make(made),
                None => bail!("Unrecognised function: {name}"),
            },
        };
        self.rules.push(Rule { tags: tags.to_vec(), counts: filter.needs_cardinality(), filter, action });
        Ok(())
    }

    /// What `slot` is given for `value`, which is a format where it may be one.
    fn assigned(&mut self, slot: &str, value: &str, formatted: bool) -> Result<(u8, Edit<'a>)> {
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

    /// Run the rules over the mappings of a set. `make` is given what a rule makes, the tags of
    /// the rule, the mappings and the number of the one it makes it of. What is left are the
    /// mappings, each edit of one a mapping behind them, and the numbers of those that no rule
    /// has stopped, in the order they have.
    pub fn run(
        &self,
        mut mappings: Vec<Mapping>,
        mut make: impl FnMut(&M, &[String], &[Mapping], usize) -> Result<()>,
    ) -> Result<(Vec<Mapping>, Vec<usize>)> {
        // An edit makes a mapping of its own. What a rule says of a mapping later, its
        // cardinality, it says of one that something was made of already as well.
        let mut current: Vec<usize> = (0..mappings.len()).collect();
        let infers = self.rules.iter().any(|rule| matches!(rule.action, Action::InferCardinality(_)));
        // What a set says of its cardinalities is taken for stale.
        let mut stale = !infers;
        for rule in &self.rules {
            if stale && rule.counts {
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
                    self.names.variable(name).say(Some(rule.filter.clone()), value.clone());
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
                    Action::Make(made) => {
                        make(made, &rule.tags, &mappings, i)?;
                        kept.push(i);
                        continue;
                    }
                    Action::Invert { predicate, justify, derive } => {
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
                            if *derive {
                                let mut from = match mapping.get("derived_from") {
                                    Some(Value::List(from)) => from.clone(),
                                    _ => Vec::new(),
                                };
                                from.push(super::hash::sameness(mapping));
                                inverted.set("derived_from", Some(Value::List(from)));
                            }
                            inverted
                        })
                    }
                    Action::Edit(edits) => Some(self.edited(&mappings[i], edits)?),
                    Action::Stop | Action::InferCardinality(_) | Action::SetVariable(..) => None,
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
        Ok((mappings, current))
    }

    fn edited(&self, mapping: &Mapping, edits: &[(u8, Edit<'a>)]) -> Result<Mapping> {
        let mut edited = mapping.clone();
        for (at, edit) in edits {
            let slot = Of::Mapping.at(*at);
            let value = match edit {
                Edit::To(value) => value.clone(),
                Edit::Filled(format) => {
                    let text = format.of(mapping);
                    let value = given(slot, &text, &self.names.prefixes, &mut BTreeSet::new());
                    // A text the slot cannot have leaves the mapping with the value it has.
                    if value.is_none() && !text.is_empty() && !Behaviour::UnfitValueEmptiesTheSlot.is_reproduced() {
                        continue;
                    }
                    value
                }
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
            if value.is_none() && matches!(slot.kind, Kind::Number(..)) && Behaviour::NumberIsNotTakenAway.is_reproduced() {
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
