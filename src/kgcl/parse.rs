//! The language read: a change to a line, which `#` ends early.
//!
//! What names a node is an IRI in `<…>`, a CURIE of letters, digits and underscores, or a
//! label in quotation marks. A text is in single or double ones, with `\'`, `\"` or `\\` for a
//! mark or a backslash in it, and may be followed by a language (`@en`) or a datatype
//! (`^^xsd:token`). A text may go on over the end of a line.
//!
//! Each line is read for itself, so one that is no change is told of and the next is read.

use super::{Change, NodeKind, Prefixes, Text, Way, What};

/// What is wrong with a text, and where: its line, counted from 1, and its column, from 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}, column {}: {}", self.line, self.column, self.message)
    }
}

/// What gives the node a label names.
pub(crate) trait Labels {
    fn resolve(&mut self, label: &str) -> Option<String>;
    /// The node a change creates with a label has this IRI.
    fn add(&mut self, label: &str, iri: &str);
    /// The IRI of a node a change creates with a label and no name.
    fn new_node(&mut self, label: &str) -> String;
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Iri(String),
    Curie(String),
    Quoted(String),
    Lang(String),
    Typed,
    Comma,
    End,
}

#[derive(Clone, Debug)]
struct Placed {
    token: Token,
    line: usize,
    column: usize,
}

struct Lexer<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
    line: usize,
    column: usize,
}

impl Lexer<'_> {
    fn next(&mut self) -> Option<char> {
        let c = self.rest.next()?;
        (self.line, self.column) = if c == '\n' { (self.line + 1, 0) } else { (self.line, self.column + 1) };
        Some(c)
    }

    fn while_(&mut self, holds: impl Fn(char) -> bool) -> String {
        let mut taken = String::new();
        while let Some(&c) = self.rest.peek().filter(|c| holds(**c)) {
            taken.push(c);
            self.next();
        }
        taken
    }

    /// The next line's tokens, or the first thing in it that is none and the rest of it
    /// passed over. `None` at the end of the text.
    fn line(&mut self) -> Option<Result<Vec<Placed>, SyntaxError>> {
        self.rest.peek()?;
        let mut tokens = Vec::new();
        loop {
            self.while_(|c| matches!(c, ' ' | '\t' | '\r'));
            let (line, column) = (self.line, self.column);
            let mut placed = |token| tokens.push(Placed { token, line, column });
            let Some(&c) = self.rest.peek() else {
                placed(Token::End);
                return Some(Ok(tokens));
            };
            let read = match c {
                '\n' => {
                    self.next();
                    placed(Token::End);
                    return Some(Ok(tokens));
                }
                '#' => {
                    self.while_(|c| c != '\n');
                    continue;
                }
                '\'' | '"' => self.quoted(c),
                '<' => self.iri(),
                '@' => self.lang(),
                '^' => self.typed(),
                ',' => {
                    self.next();
                    Ok(Token::Comma)
                }
                c if is_word(c) => Ok(self.word()),
                c => Err(format!("`{c}` begins nothing here")),
            };
            match read {
                Ok(token) => placed(token),
                Err(message) => {
                    self.while_(|c| c != '\n');
                    self.next();
                    return Some(Err(SyntaxError { line, column, message }));
                }
            }
        }
    }

    fn quoted(&mut self, mark: char) -> Result<Token, String> {
        self.next();
        let mut text = String::new();
        loop {
            match self.next() {
                None => return Err("the text has no end".to_string()),
                Some(c) if c == mark => return Ok(Token::Quoted(text)),
                Some('\\') if self.rest.peek().is_some_and(|c| *c == mark || *c == '\\') => {
                    text.extend(self.next());
                }
                Some(c) => text.push(c),
            }
        }
    }

    fn iri(&mut self) -> Result<Token, String> {
        self.next();
        let iri = self.while_(|c| c != '>' && !c.is_whitespace());
        match self.rest.peek() {
            Some('>') if !iri.is_empty() => {
                self.next();
                Ok(Token::Iri(iri))
            }
            _ => Err("the IRI has no end".to_string()),
        }
    }

    fn lang(&mut self) -> Result<Token, String> {
        self.next();
        let tag = self.while_(|c| c.is_ascii_alphanumeric() || c == '-');
        let mut parts = tag.split('-');
        let first = parts.next().unwrap_or_default();
        let is_tag = matches!(first.len(), 2 | 3)
            && first.chars().all(|c| c.is_ascii_alphabetic())
            && parts.all(|part| !part.is_empty());
        match is_tag {
            true => Ok(Token::Lang(tag)),
            false => Err(format!("`@{tag}` is no language")),
        }
    }

    fn typed(&mut self) -> Result<Token, String> {
        self.next();
        match self.next() {
            Some('^') => Ok(Token::Typed),
            _ => Err("`^` begins nothing here".to_string()),
        }
    }

    fn word(&mut self) -> Token {
        let word = self.while_(is_word);
        let mut after = self.rest.clone();
        if after.next() == Some(':') && after.next().is_some_and(is_word) {
            self.next();
            return Token::Curie(format!("{word}:{}", self.while_(is_word)));
        }
        Token::Word(word)
    }
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The changes `text` states, read with the namespaces of `prefixes` and the labels of
/// `labels`, and what of it is no change.
pub(crate) fn parse(text: &str, prefixes: &Prefixes, labels: &mut dyn Labels) -> (Vec<Change>, Vec<SyntaxError>) {
    let mut lexer = Lexer { rest: text.chars().peekable(), line: 1, column: 0 };
    let (mut changes, mut errors) = (Vec::new(), Vec::new());
    while let Some(line) = lexer.line() {
        let mut line = match line {
            Ok(tokens) => Line { tokens, at: 0, prefixes, labels: &mut *labels, unresolved: Vec::new() },
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        if *line.peek() == Token::End {
            continue;
        }
        match line.change() {
            Ok(change) if line.unresolved.is_empty() => changes.push(change),
            Ok(_) => errors.append(&mut line.unresolved),
            Err(error) => errors.push(error),
        }
    }
    (changes, errors)
}

struct Line<'a> {
    tokens: Vec<Placed>,
    at: usize,
    prefixes: &'a Prefixes,
    labels: &'a mut dyn Labels,
    /// The labels that name no node.
    unresolved: Vec<SyntaxError>,
}

type Read<T> = Result<T, SyntaxError>;

impl Line<'_> {
    fn peek(&self) -> &Token {
        &self.tokens[self.at].token
    }

    /// The token after the next; the last token is the end of the line.
    fn second(&self) -> &Token {
        &self.tokens[(self.at + 1).min(self.tokens.len() - 1)].token
    }

    fn take(&mut self) -> Placed {
        let placed = self.tokens[self.at].clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        placed
    }

    fn expected<T>(&self, what: &str) -> Read<T> {
        let Placed { token, line, column } = &self.tokens[self.at];
        let found = match token {
            Token::Word(word) => format!("`{word}`"),
            Token::Iri(iri) => format!("`<{iri}>`"),
            Token::Curie(curie) => format!("`{curie}`"),
            Token::Quoted(text) => format!("'{text}'"),
            Token::Lang(tag) => format!("`@{tag}`"),
            Token::Typed => "`^^`".to_string(),
            Token::Comma => "`,`".to_string(),
            Token::End => "the end of the line".to_string(),
        };
        Err(SyntaxError { line: *line, column: *column, message: format!("{what} is to stand here, and not {found}") })
    }

    /// Whether the next word is `word`, which is then taken.
    fn is(&mut self, word: &str) -> bool {
        let is = matches!(self.peek(), Token::Word(next) if next == word);
        if is {
            self.take();
        }
        is
    }

    fn word(&mut self, word: &str) -> Read<()> {
        match self.is(word) {
            true => Ok(()),
            false => self.expected(&format!("`{word}`")),
        }
    }

    /// The node an IRI, a CURIE or a label names.
    fn node(&mut self) -> Read<String> {
        match self.peek() {
            Token::Iri(_) | Token::Curie(_) | Token::Quoted(_) => {}
            _ => return self.expected("an IRI, a CURIE or a label"),
        }
        let Placed { token, line, column } = self.take();
        Ok(match token {
            Token::Iri(iri) => iri,
            Token::Curie(curie) => self.prefixes.expand(&curie),
            Token::Quoted(label) => self.labels.resolve(&label).unwrap_or_else(|| {
                self.unresolved.push(SyntaxError { line, column, message: format!("Unresolved label {label}") });
                String::new()
            }),
            _ => unreachable!("the token is one of the three"),
        })
    }

    fn text(&mut self) -> Read<Text> {
        if !matches!(self.peek(), Token::Quoted(_)) {
            return self.expected("a text in quotation marks");
        }
        let Token::Quoted(value) = self.take().token else { unreachable!("the token is a text") };
        let mut text = Text { value: Some(value), ..Text::default() };
        match self.peek().clone() {
            Token::Lang(tag) => {
                self.take();
                text.lang = Some(tag);
            }
            Token::Typed => {
                self.take();
                text.datatype = Some(match self.peek().clone() {
                    Token::Curie(curie) => self.prefixes.expand(&curie),
                    Token::Iri(iri) => iri,
                    _ => return self.expected("a datatype"),
                });
                self.take();
            }
            _ => {}
        }
        Ok(text)
    }

    fn change(&mut self) -> Read<Change> {
        const BEGINNINGS: [&str; 11] = [
            "rename", "obsolete", "unobsolete", "delete", "create", "remove", "change", "add", "move", "deepen",
            "shallow",
        ];
        let Some(beginning) = BEGINNINGS.into_iter().find(|word| self.is(word)) else {
            return self.expected("a change (`rename`, `obsolete`, `create`, …)");
        };
        let change = match beginning {
            "rename" => self.rename()?,
            "obsolete" => self.obsolete()?.into(),
            "unobsolete" => What::Unobsolete { node: self.node()? }.into(),
            "delete" => match self.is("edge") {
                true => What::DeleteEdge {
                    subject: self.node()?,
                    predicate: Some(self.node()?),
                    object: self.node()?,
                },
                false => What::Delete { node: self.node()? },
            }
            .into(),
            "create" => self.create()?,
            "remove" => self.remove()?,
            "change" => self.change_one_thing()?,
            "add" => self.add()?,
            way => {
                let subject = self.node()?;
                self.word("from")?;
                let old = self.node()?;
                self.word("to")?;
                let way = match way {
                    "deepen" => Way::Deeper,
                    "shallow" => Way::Shallower,
                    _ => Way::Any,
                };
                What::Move { way, subject, old, new: self.node()? }.into()
            }
        };
        match self.peek() {
            Token::End => Ok(change),
            _ => self.expected("the end of the line"),
        }
    }

    fn rename(&mut self) -> Read<Change> {
        let node = self.node()?;
        let (old, new) = self.from_to()?;
        Ok(Change { old, new, ..What::Rename { node }.into() })
    }

    fn from_to(&mut self) -> Read<(Text, Text)> {
        self.word("from")?;
        let old = self.text()?;
        self.word("to")?;
        Ok((old, self.text()?))
    }

    fn obsolete(&mut self) -> Read<What> {
        let node = self.node()?;
        let (mut replacement, mut alternatives) = (None, Vec::new());
        if self.is("with") {
            if self.is("replacement") {
                replacement = Some(self.node()?);
            } else if self.is("alternative") {
                alternatives.push(self.node()?);
                while *self.peek() == Token::Comma {
                    self.take();
                    alternatives.push(self.node()?);
                }
            } else {
                return self.expected("`replacement` or `alternative`");
            }
        }
        Ok(What::Obsolete { node, replacement, alternatives })
    }

    fn create(&mut self) -> Read<Change> {
        if self.is("edge") {
            let (subject, predicate, object) = (self.node()?, self.node()?, self.node()?);
            return Ok(What::NewEdge { subject, predicate, object }.into());
        }
        let kinds = [
            ("class", NodeKind::Class),
            ("relation", NodeKind::Relation),
            ("instance", NodeKind::Instance),
            ("annotation", NodeKind::AnnotationProperty),
        ];
        if let Some((_, kind)) = kinds.into_iter().find(|(word, _)| self.is(word)) {
            if kind == NodeKind::AnnotationProperty {
                self.word("property")?;
            }
            return self.create_node(kind);
        }
        let qualifier = ["exact", "narrow", "broad", "related"].into_iter().find(|word| self.is(word));
        if !self.is("synonym") {
            return self.expected("a kind of node, `edge` or `synonym`");
        }
        let new = self.text()?;
        self.word("for")?;
        let what = What::NewSynonym { node: self.node()?, qualifier: qualifier.map(str::to_string) };
        Ok(Change { new, ..what.into() })
    }

    /// A node to create, by its name or by its label alone.
    fn create_node(&mut self, kind: NodeKind) -> Read<Change> {
        let named = !matches!((self.peek(), self.second()), (Token::Quoted(_), second) if !matches!(second, Token::Quoted(_)));
        let node = if named { Some(self.node()?) } else { None };
        let new = self.text()?;
        let label = new.value.as_deref().unwrap_or_default();
        let node = match node {
            Some(node) => {
                self.labels.add(label, &node);
                node
            }
            None => self.labels.new_node(label),
        };
        Ok(Change { new, ..What::Create { kind, node }.into() })
    }

    fn remove(&mut self) -> Read<Change> {
        if self.is("synonym") {
            let old = self.text()?;
            self.word("for")?;
            return Ok(Change { old, ..What::RemoveSynonym { node: self.node()? }.into() });
        }
        if self.is("definition") {
            self.word("for")?;
            return Ok(What::RemoveDefinition { node: self.node()? }.into());
        }
        let node = self.node()?;
        self.word("from")?;
        self.word("subset")?;
        Ok(What::RemoveFromSubset { node, subset: self.node()? }.into())
    }

    fn change_one_thing(&mut self) -> Read<Change> {
        if self.is("synonym") {
            let (old, new) = self.from_to()?;
            self.word("for")?;
            return Ok(Change { old, new, ..What::ChangeSynonym { node: self.node()? }.into() });
        }
        if self.is("definition") {
            self.word("of")?;
            let node = self.node()?;
            let old = if self.is("from") { self.text()? } else { Text::default() };
            self.word("to")?;
            return Ok(Change { old, new: self.text()?, ..What::ChangeDefinition { node }.into() });
        }
        if self.is("annotation") {
            self.word("of")?;
            let node = self.node()?;
            self.word("with")?;
            let property = self.node()?;
            let (old, new) = self.from_to()?;
            return Ok(Change { old, new, ..What::ChangeAnnotation { node, property }.into() });
        }
        if self.is("relationship") {
            self.word("between")?;
            let subject = self.node()?;
            self.word("and")?;
            let object = self.node()?;
            self.word("from")?;
            let old = self.node()?;
            self.word("to")?;
            return Ok(What::ChangePredicate { subject, object, old, new: self.node()? }.into());
        }
        self.expected("`synonym`, `definition`, `annotation` or `relationship`")
    }

    fn add(&mut self) -> Read<Change> {
        if self.is("label") {
            let new = self.text()?;
            self.word("to")?;
            return Ok(Change { new, ..What::NewLabel { node: self.node()? }.into() });
        }
        if self.is("definition") {
            let new = self.text()?;
            self.word("to")?;
            return Ok(Change { new, ..What::NewDefinition { node: self.node()? }.into() });
        }
        let node = self.node()?;
        self.word("to")?;
        self.word("subset")?;
        Ok(What::AddToSubset { node, subset: self.node()? }.into())
    }
}
