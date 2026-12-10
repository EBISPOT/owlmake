//! What a plan's shape may ask of the repository while the plan is written.
//!
//! A plan stands in for the build configuration, so a build from it runs each
//! command when the build needs it; writing the plan runs none of them, and
//! starts no process at all. What a plan cannot leave to a build is its own
//! shape: the names of its targets, their prerequisites, which rules exist,
//! the paths its steps name. Where a command decides one of those, the answer
//! is part of the plan — and the only commands answered are the ones owlmake
//! can answer by reading the repository itself:
//!
//! - a LISTING, `ls PATTERN…` with or without `| grep -v TEXT` after it, read
//!   as a `$(wildcard …)` is read, from the directory listing;
//! - the check of the build configuration against the rules generated from
//!   it, a comparison of the file's SHA-256 with the one the rules record.
//!
//! Any other command in such a place refuses the plan, by name. Asking takes a
//! [`Structural`], which says what the answer decides and can be made only by
//! the constructors below, one for each thing a plan's shape is made of; every
//! answer given is reported with it and recorded in the plan
//! ([`crate::plan::Plan::listings`]).

use std::path::Path;

/// Why a command is answered while a plan is written: what part of the plan's
/// shape its answer decides.
pub(crate) struct Structural {
    decides: String,
    /// The answer is computed on before it lands anywhere, so where the
    /// result lands is checked once it has ([`Structural::computes`]).
    computes: bool,
}

impl Structural {
    /// The command's output is part of the names of a rule's targets.
    pub(crate) fn target_names(rule: &str) -> Structural {
        Structural { decides: format!("it names the targets of the rule `{}`", rule.trim()), computes: false }
    }

    /// The command's output is part of a rule's prerequisites.
    pub(crate) fn prerequisites(rule: &str) -> Structural {
        Structural { decides: format!("it names the prerequisites of `{}`", rule.trim()), computes: false }
    }

    /// A conditional tests the command's output, so it decides which rules
    /// and assignments exist.
    pub(crate) fn conditional(operand: &str) -> Structural {
        Structural { decides: format!("the conditional on `{}` tests it", operand.trim()), computes: false }
    }

    /// A function takes the output apart, and what it makes of it is part of
    /// the plan: a list walked word by word, a pattern applied to each name.
    pub(crate) fn function(call: &str) -> Structural {
        Structural { decides: format!("`$({})` computes names the plan states out of it", call.trim()), computes: true }
    }

    /// Whether a function computes on the answer. Such an answer is part of
    /// the plan's shape only where what the function made of it lands in a
    /// target's name, a prerequisite, a conditional or a path a step names;
    /// the caller refuses it anywhere else.
    pub(crate) fn computes(&self) -> bool {
        self.computes
    }

    /// The plan states the value of `expression` outside any recipe: a
    /// product's name, a directory, a setting.
    pub(crate) fn plan_value(expression: &str) -> Structural {
        Structural { decides: format!("the plan states what `{}` is", expression.trim()), computes: false }
    }

    /// The output is, or is part of, a path a step of `target` names in its
    /// `field`.
    pub(crate) fn step_path(target: &str, field: &str) -> Structural {
        Structural { decides: format!("it names a path in the `{field}` of a step of `{target}`"), computes: false }
    }

    /// The value is a whole word of the command line a step of `target` is
    /// read from, so it decides which words the step has.
    pub(crate) fn step_words(target: &str) -> Structural {
        Structural { decides: format!("it is a word of a step of `{target}`"), computes: false }
    }

    /// The value stands in the recipe of `what`, which is built by an engine
    /// of owlmake's own and not by steps a plan states.
    pub(crate) fn engine_recipe(what: &str) -> Structural {
        Structural { decides: format!("it stands in the recipe of {what}"), computes: false }
    }

    /// The exit status says whether the build configuration is the one its
    /// generated rules were written for.
    pub(crate) fn configuration_check() -> Structural {
        Structural { decides: "it checks the build configuration against the rules generated from it".to_string(), computes: false }
    }

    /// What the answer decides, for a message.
    pub(crate) fn decides(&self) -> &str {
        &self.decides
    }
}

/// What the listing `command` prints, as the one line a command substitution
/// gives; an error naming why when the command is not a listing owlmake reads
/// itself.
///
/// A listing is `ls PATTERN…`, each PATTERN a path whose last part may hold
/// `*`, `?` and `[…]`; optionally piped through one or more `grep -v TEXT`, TEXT
/// plain but for `.`, which stands for any one character. The names come out
/// in byte order, a pattern that matches nothing giving none.
pub(crate) fn listing(command: &str, dir: Option<&Path>, why: &Structural) -> Result<String, String> {
    let mut stages = command.split('|').map(str::trim);
    let refuse = |what: &str| {
        Err(format!(
            "`{command}` is no listing owlmake reads itself ({what}); only `ls PATTERN…`, with or \
             without `| grep -v TEXT`, is answered while a plan is written"
        ))
    };
    let plain = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "._-/+@%:=,*".contains(c));
    let mut ls = stages.next().unwrap_or("").split_whitespace();
    if ls.next() != Some("ls") {
        return refuse("it does not start with `ls`");
    }
    let mut names: Vec<String> = Vec::new();
    for pattern in ls {
        // A pattern stands for names in its last part only: `*`, `?`, `[a-z]`.
        let (before, last) = pattern.rsplit_once('/').unwrap_or(("", pattern));
        let plain_path = |part: &str| part.chars().all(|c| c.is_ascii_alphanumeric() || "._-/+@%:=,".contains(c));
        let pattern_part = last.chars().all(|c| c.is_ascii_alphanumeric() || "._-+@%:=,*?[]!^".contains(c));
        if pattern.starts_with('-') || !plain_path(before) || !pattern_part || last.is_empty() {
            return refuse(&format!("`{pattern}` is not a path whose last part alone may be a pattern"));
        }
        let matched = super::makefile::list_files(pattern, dir);
        // A listing prints the ENTRIES of a directory it is given, under a
        // heading when it is given more than one thing; that is not answered.
        let is_dir = |f: &String| dir.map_or_else(|| Path::new(f).is_dir(), |d| d.join(f).is_dir());
        if let Some(directory) = matched.iter().find(|f| is_dir(f)) {
            return refuse(&format!(
                "`{directory}` is a directory, and a listing of a directory prints what it holds"
            ));
        }
        names.extend(matched);
    }
    names.sort();
    names.dedup();
    for stage in stages {
        let words: Vec<&str> = stage.split_whitespace().collect();
        let [grep, flag, text] = words.as_slice() else { return refuse(&format!("`{stage}` is not `grep -v TEXT`")) };
        let text = text.trim_matches(['\'', '"']);
        if *grep != "grep" || *flag != "-v" || !plain(text) || text.contains('*') {
            return refuse(&format!("`{stage}` is not `grep -v TEXT`"));
        }
        let text: Vec<char> = text.chars().collect();
        let holds = |name: &str| {
            let name: Vec<char> = name.chars().collect();
            name.windows(text.len()).any(|w| w.iter().zip(&text).all(|(c, t)| *t == '.' || c == t))
        };
        names.retain(|n| !holds(n));
    }
    report_listing(command, why);
    Ok(names.join(" "))
}

/// Say that `listing` was read off the repository, and what its answer
/// decides: once for a listing, however many times the configuration is read.
pub(crate) fn report_listing(listing: &str, why: &Structural) {
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.iter().any(|c| c == listing) {
        said.push(listing.to_string());
        status!("make: listed `{listing}` while writing the plan: {}", why.decides());
    }
}

/// Whether the build configuration is the one its generated rules were written
/// for, when `condition` is that check as the rules write it:
/// `[ "$(tr -d '\r' < FILE | sha256sum | cut -c1-64)" = "DIGEST" ]`. `None` for
/// a condition of any other shape, and for a file that cannot be read.
pub(crate) fn configuration_matches(condition: &str, dir: &Path, why: &Structural) -> Option<bool> {
    let rest = condition.trim().strip_prefix("[ \"$(tr -d '\\r' < ")?;
    let (file, rest) = rest.split_once(" | sha256sum | cut -c1-64)\" = \"")?;
    let digest = rest.strip_suffix("\" ]")?;
    if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) || file.contains(char::is_whitespace) {
        return None;
    }
    let mut bytes = std::fs::read(dir.join(file)).ok()?;
    bytes.retain(|b| *b != b'\r');
    status!("make: read `{file}` while writing the plan: {}", why.decides());
    Some(crate::cmd::config_check::sha256_hex(&bytes).eq_ignore_ascii_case(digest))
}
