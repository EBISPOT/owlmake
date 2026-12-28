//! How `grep` and `sed` read a pattern: basic and extended regular expressions with the
//! GNU operators, as the expression the regex engine takes.

/// What a pattern is written in.
#[derive(Clone, Copy, PartialEq)]
pub enum Syntax {
    /// `(`, `{`, `|`, `+` and `?` are operators after a backslash.
    Basic,
    /// They are operators without one (`-E`).
    Extended,
    /// The text itself (`-F`).
    Fixed,
    /// The engine's own syntax, which reads what most `-P` patterns hold.
    Perl,
}

/// What is said of a pattern such as `[:space:]`.
pub const CLASS_IN_NO_BRACKETS: &str = "character class syntax is [[:space:]], not [:space:]";

/// Whose pattern it is, where the two commands read one differently.
#[derive(Clone, Copy, PartialEq)]
pub enum Command {
    /// `grep`. Where a newline ends a line (`in_a_line`), nothing in the pattern matches
    /// one, so that a match is within a line of the text searched, however many it holds.
    Grep { in_a_line: bool },
    /// `sed`, whose text may hold newlines that a pattern matches. Where it is read as
    /// `lines`, a list of what is not to match holds the newline too. An operator with
    /// nothing to repeat, a brace that opens no count and a `)` that closes nothing are
    /// errors.
    Sed { lines: bool },
}

/// A pattern as it is read.
pub struct Read {
    /// The pattern in the engine's syntax.
    pub text: String,
    /// How many groups it has.
    pub groups: usize,
    /// Whether it looks for what one of them matched (`\1`).
    pub refers: bool,
}

/// `pattern`, which `command` was given in `syntax`. What is odd about it and not wrong is
/// added to `warnings`.
pub fn read(pattern: &str, syntax: Syntax, command: Command, warnings: &mut Vec<String>) -> Result<Read, String> {
    match syntax {
        Syntax::Fixed => Ok(Read { text: regex::escape(pattern), groups: 0, refers: false }),
        Syntax::Perl => Ok(Read { text: pattern.to_string(), groups: 0, refers: true }),
        Syntax::Basic | Syntax::Extended => {
            let extended = syntax == Syntax::Extended;
            let (in_a_line, strict, lines) = match command {
                Command::Grep { in_a_line } => (in_a_line, false, in_a_line),
                Command::Sed { lines } => (false, true, lines),
            };
            let mut reader = Reader {
                text: pattern.chars().collect(),
                at: 0,
                extended,
                in_a_line,
                strict,
                lines,
                groups: 0,
                closed: Vec::new(),
                refers: false,
                warnings,
            };
            let text = reader.alternatives(0)?;
            Ok(Read { text, groups: reader.groups, refers: reader.refers })
        }
    }
}

struct Reader<'w> {
    text: Vec<char>,
    at: usize,
    extended: bool,
    in_a_line: bool,
    /// It is a pattern of `sed` ([`Command::Sed`]).
    strict: bool,
    /// `[^a]` matches no newline.
    lines: bool,
    /// How many groups have been opened.
    groups: usize,
    /// Those that may be referred to: they are closed, and stand in no other branch.
    closed: Vec<usize>,
    /// Whether one of them is referred to.
    refers: bool,
    warnings: &'w mut Vec<String>,
}

/// The operators of both syntaxes.
#[derive(Clone, Copy, PartialEq)]
enum Operator {
    Open,
    Close,
    Or,
    Star,
    Plus,
    Optional,
    Interval,
}

impl Reader<'_> {
    /// The operator that stands here, and how many characters it is.
    fn operator(&self) -> Option<(Operator, usize)> {
        let here = *self.text.get(self.at)?;
        if here == '*' {
            return Some((Operator::Star, 1));
        }
        let (named, length) = match self.extended {
            true => (here, 1),
            false if here == '\\' => (*self.text.get(self.at + 1)?, 2),
            false => return None,
        };
        let operator = match named {
            '(' => Operator::Open,
            ')' => Operator::Close,
            '|' => Operator::Or,
            '+' => Operator::Plus,
            '?' => Operator::Optional,
            '{' => Operator::Interval,
            _ => return None,
        };
        Some((operator, length))
    }

    /// The branches from here to the end or to the `)` that ends the group, which is
    /// left to be read.
    fn alternatives(&mut self, depth: usize) -> Result<String, String> {
        let ahead = self.closed.clone();
        let mut out = self.branch(depth)?;
        while let Some((Operator::Or, length)) = self.operator() {
            self.at += length;
            out.push('|');
            let others = std::mem::replace(&mut self.closed, ahead.clone());
            out.push_str(&self.branch(depth)?);
            self.closed.extend(others);
        }
        Ok(out)
    }

    fn branch(&mut self, depth: usize) -> Result<String, String> {
        let mut out = String::new();
        // Where the last thing that can be repeated begins, and whether it is
        // repeated already.
        let mut last: Option<usize> = None;
        let mut repeated = false;
        // Whether nothing but an anchor stands before.
        let mut first = true;
        while self.at < self.text.len() {
            if let Some((operator, length)) = self.operator() {
                match operator {
                    Operator::Or => return Ok(out),
                    Operator::Close if depth > 0 => return Ok(out),
                    Operator::Close if !self.extended || self.strict => return Err("Unmatched ) or \\)".to_string()),
                    Operator::Open => {
                        self.at += length;
                        self.groups += 1;
                        let number = self.groups;
                        let group = self.alternatives(depth + 1)?;
                        match self.operator() {
                            Some((Operator::Close, length)) => self.at += length,
                            _ => return Err("Unmatched ( or \\(".to_string()),
                        }
                        self.closed.push(number);
                        (last, repeated, first) = (Some(out.len()), false, false);
                        out.push_str(&format!("({group})"));
                        continue;
                    }
                    // What `sed` has nothing to repeat for, or has repeated already.
                    Operator::Interval if self.strict && first => return Err(nothing_to_repeat()),
                    Operator::Star | Operator::Plus | Operator::Optional if self.strict && self.extended && first => {
                        return Err(nothing_to_repeat());
                    }
                    Operator::Star | Operator::Interval if self.strict && !self.extended && repeated => {
                        return Err(nothing_to_repeat());
                    }
                    // One that opens a basic expression is the character, as a `)`
                    // that closes nothing is.
                    repeat if repeat != Operator::Close && (self.extended || !first) => {
                        if let Some((times, read)) = self.repetition(repeat, length)? {
                            if first {
                                let shown: String = self.text[self.at..self.at + read].iter().collect();
                                let shown = if repeat == Operator::Interval { "{...}".to_string() } else { shown };
                                self.warnings.push(format!("{shown} at start of expression"));
                            }
                            self.at += read;
                            if let Some(from) = last {
                                if repeated {
                                    out.insert_str(from, "(?:");
                                    out.push(')');
                                }
                                out.push_str(&times);
                                repeated = true;
                            }
                            continue;
                        }
                    }
                    _ => {}
                }
                (last, repeated, first) = (Some(out.len()), false, false);
                let c = self.text[self.at + length - 1];
                out.push_str(&regex::escape(&c.to_string()));
                self.at += length;
                continue;
            }
            let c = self.text[self.at];
            let from = out.len();
            match c {
                '\\' => {
                    self.at += 1;
                    let Some(&next) = self.text.get(self.at) else { return Err("Trailing backslash".to_string()) };
                    self.at += 1;
                    match next {
                        'W' | 's' if self.in_a_line => out.push_str(&format!("[\\{next}--\\n]")),
                        'w' | 'W' | 's' | 'S' | 'b' | 'B' => out.extend(['\\', next]),
                        '<' => out.push_str("\\b{start}"),
                        '>' => out.push_str("\\b{end}"),
                        // The ends of the text, which are not those of a line of it.
                        '`' if self.strict => out.push_str("\\A"),
                        '\'' if self.strict => out.push_str("\\z"),
                        '`' => out.push('^'),
                        '\'' => out.push('$'),
                        '1'..='9' => {
                            if next.to_digit(10).is_some_and(|n| !self.closed.contains(&(n as usize))) {
                                return Err("Invalid back reference".to_string());
                            }
                            self.refers = true;
                            out.push_str(&format!("(?:\\{next})"));
                        }
                        _ => out.push_str(&regex::escape(&next.to_string())),
                    }
                    // No operator repeats an anchor: there is nothing before it.
                    if self.strict && matches!(next, '<' | '>' | '`' | '\'' | 'b' | 'B') {
                        (last, repeated, first) = (None, false, true);
                        continue;
                    }
                }
                '^' if self.extended || from == 0 => {
                    self.at += 1;
                    out.push('^');
                    (last, repeated, first) = (Some(from), false, first || self.strict);
                    continue;
                }
                '$' if self.extended || self.ends_a_branch(self.at + 1) => {
                    self.at += 1;
                    out.push('$');
                    if self.strict {
                        (last, repeated, first) = (None, false, true);
                        continue;
                    }
                }
                '.' => {
                    self.at += 1;
                    out.push('.');
                }
                '[' => out.push_str(&self.bracket()?),
                c => {
                    self.at += 1;
                    out.push_str(&regex::escape(&c.to_string()));
                }
            }
            (last, repeated, first) = (Some(from), false, false);
        }
        Ok(out)
    }

    /// Whether a branch of a basic expression ends at `at`.
    fn ends_a_branch(&self, at: usize) -> bool {
        match self.text[at..] {
            [] => true,
            ['\\', c, ..] => c == ')' || c == '|',
            _ => false,
        }
    }

    /// The repetition that stands here in the engine's syntax, with how many
    /// characters it is, and `None` where a brace opens no count and is the character.
    fn repetition(&self, operator: Operator, length: usize) -> Result<Option<(String, usize)>, String> {
        let simple = match operator {
            Operator::Star => "*",
            Operator::Plus => "+",
            Operator::Optional => "?",
            _ => {
                let rest = &self.text[self.at + length..];
                let closes: &[char] = if self.extended { &['}'] } else { &['\\', '}'] };
                let invalid = || Err("Invalid content of \\{\\}".to_string());
                let Some(end) = rest.windows(closes.len()).position(|w| w == closes) else {
                    // What stands ahead of a comma is wrong before the end is missed.
                    let counts: Vec<&[char]> = rest.split(|c| *c == ',').collect();
                    let ahead = &counts[..counts.len() - 1];
                    let wrong = |count: &&[char]| !count.iter().all(char::is_ascii_digit);
                    return match self.extended && !self.strict {
                        true => Ok(None),
                        false if self.strict && (ahead.iter().any(wrong) || ahead.len() > 1) => invalid(),
                        false => Err("Unmatched \\{".to_string()),
                    };
                };
                let count: String = rest[..end].iter().collect();
                let (least, most) = match count.split_once(',') {
                    Some((least, most)) => (least, Some(most)),
                    None => (count.as_str(), None),
                };
                // What stands in the first two places is a number or nothing, or the
                // brace is the character.
                let no_number = |text: &str| !text.chars().all(|c| c.is_ascii_digit());
                if no_number(least) || most.is_some_and(|most| no_number(most.split(',').next().unwrap_or_default())) {
                    return if self.extended && !self.strict { Ok(None) } else { invalid() };
                }
                if count.is_empty() || most.is_some_and(|most| most.contains(',')) {
                    return invalid();
                }
                let number = |text: &str| (!text.is_empty()).then(|| text.parse().unwrap_or(u32::MAX));
                let least = number(least).unwrap_or(0);
                let most = most.map_or(Some(least), number);
                if most.is_some_and(|most| most < least) {
                    return invalid();
                }
                if most.unwrap_or(least) > 32767 {
                    return Err("Regular expression too big".to_string());
                }
                let most = most.map(|most| most.to_string()).unwrap_or_default();
                return Ok(Some((format!("{{{least},{most}}}"), length + end + closes.len())));
            }
        };
        Ok(Some((simple.to_string(), length)))
    }

    /// The bracket expression that opens here. A backslash in one is a backslash.
    fn bracket(&mut self) -> Result<String, String> {
        let unmatched = || "Unmatched [, [^, [:, [., or [=".to_string();
        self.at += 1;
        let mut out = String::from("[");
        if self.text.get(self.at) == Some(&'^') {
            out.push('^');
            if self.lines {
                out.push_str("\\n");
            }
            self.at += 1;
        }
        let from = self.at;
        if from == self.text.len() {
            return Err("Invalid regular expression".to_string());
        }
        loop {
            let c = *self.text.get(self.at).ok_or_else(unmatched)?;
            if c == ']' && self.at > from {
                self.at += 1;
                break;
            }
            let kind = self.text.get(self.at + 1).copied().filter(|k| c == '[' && matches!(k, ':' | '.' | '='));
            if let Some(kind @ (':' | '=')) = kind {
                let name = self.named(kind).ok_or_else(unmatched)?;
                match kind {
                    ':' => {
                        let holds = class(&name).ok_or("Invalid character class name")?;
                        match name.as_str() {
                            "space" | "cntrl" if self.in_a_line => out.push_str(&format!("[{holds}--\\n]")),
                            _ => out.push_str(holds),
                        }
                    }
                    _ => out.push_str(&in_brackets(one(&name)?)),
                }
                continue;
            }
            // A `-` that is neither first nor last can only be a range, and one that has no
            // beginning is wrong.
            if self.strict && c == '-' && self.at > from && self.text.get(self.at + 1) != Some(&']') {
                return Err("Invalid range end".to_string());
            }
            let least = self.element().ok_or_else(unmatched)??;
            // `-` is a range where something stands on either side of it.
            let ranges = self.text.get(self.at) == Some(&'-') && self.text.get(self.at + 1).is_some_and(|c| *c != ']');
            if !ranges {
                out.push_str(&in_brackets(least));
                continue;
            }
            self.at += 1;
            let most = self.element().ok_or_else(unmatched)??;
            if most < least {
                return Err("Invalid range end".to_string());
            }
            out.push_str(&format!("{}-{}", in_brackets(least), in_brackets(most)));
        }
        let inside: String = self.text[from..self.at - 1].iter().collect();
        if out.starts_with("[:") && inside.len() > 1 && inside.starts_with(':') && inside.ends_with(':') {
            return Err(CLASS_IN_NO_BRACKETS.to_string());
        }
        out.push(']');
        Ok(out)
    }

    /// One character of a bracket expression, `[.x.]` among them.
    fn element(&mut self) -> Option<Result<char, String>> {
        let c = *self.text.get(self.at)?;
        if c == '[' && self.text.get(self.at + 1) == Some(&'.') {
            let name = self.named('.')?;
            return Some(one(&name));
        }
        self.at += 1;
        Some(Ok(c))
    }

    /// The name in `[:name:]`, `[.name.]` or `[=name=]`, which opens here.
    fn named(&mut self, kind: char) -> Option<String> {
        let rest = &self.text[self.at + 2..];
        let end = rest.windows(2).position(|w| w == [kind, ']'])?;
        let name = rest[..end].iter().collect();
        self.at += 2 + end + 2;
        Some(name)
    }
}

fn nothing_to_repeat() -> String {
    "Invalid preceding regular expression".to_string()
}

fn one(name: &str) -> Result<char, String> {
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(c),
        _ => Err("Invalid collation character".to_string()),
    }
}

/// `c` as a character of the engine's bracket expression.
fn in_brackets(c: char) -> String {
    match c {
        '\\' | '[' | ']' | '^' | '-' | '&' | '~' => format!("\\{c}"),
        c => c.to_string(),
    }
}

/// The characters of the class `name`, inside brackets.
fn class(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => r"\p{Alphabetic}",
        "digit" => "0-9",
        "alnum" => r"\p{Alphabetic}\p{N}",
        "upper" => r"\p{Uppercase}",
        "lower" => r"\p{Lowercase}",
        "space" => r"\s",
        "blank" => r"\t\p{Zs}",
        "punct" => r"\p{P}\p{S}",
        "cntrl" => r"\p{Cc}",
        "print" => r"\P{C}",
        "graph" => r"\p{L}\p{M}\p{N}\p{P}\p{S}",
        "xdigit" => "0-9A-Fa-f",
        _ => return None,
    })
}
