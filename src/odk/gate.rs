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
//! - the WORDS OF A FILE, `cat FILE` or `$(file <FILE)`, where something is made of each;
//! - the check of the build configuration against the rules generated from
//!   it, a comparison of the file's SHA-256 with the one the rules record.
//!
//! Any other command in such a place refuses the plan, by name. Asking takes a
//! [`Structural`], which says what the answer decides and can be made only by
//! the constructors below, one for each thing a plan's shape is made of. Neither
//! a directory nor a file is read for a list: one stand-in name takes the place of
//! the names the pattern or the file will give ([`crate::plan::listing`]).

use std::path::Path;

/// Why a command is answered while a plan is written: what part of the plan's
/// shape its answer decides.
pub(crate) struct Structural {
    decides: String,
    /// The answer decides which rules and assignments there are: a conditional tests it, or
    /// it names a file that is read for them.
    tests: bool,
    /// The answer is a name the plan states, or part of one, as it is given.
    is_a_name: bool,
    /// Each word of the answer has something made of it: a target, a prerequisite, what a
    /// function makes of a word.
    is_a_list: bool,
}

impl Structural {
    /// The command's output is part of the names of a rule's targets.
    pub(crate) fn target_names(rule: &str) -> Structural {
        Structural {
            decides: format!("it names the targets of the rule `{}`", rule.trim()),
            tests: false,
            is_a_name: true,
            is_a_list: true,
        }
    }

    /// The command's output is part of the prerequisites of the rule whose
    /// targets are `targets`.
    pub(crate) fn prerequisites(targets: &str) -> Structural {
        Structural {
            decides: format!("it names the prerequisites of `{}`", targets.trim()),
            tests: false,
            is_a_name: true,
            is_a_list: true,
        }
    }

    /// A conditional tests the command's output, so it decides which rules
    /// and assignments exist.
    pub(crate) fn conditional(operand: &str) -> Structural {
        Structural {
            decides: format!("the conditional on `{}` tests it", operand.trim()),
            tests: true,
            is_a_name: false,
            is_a_list: false,
        }
    }

    /// The output is part of the names of the files `line` includes, whose rules and
    /// assignments are the configuration's.
    pub(crate) fn included(line: &str) -> Structural {
        Structural {
            decides: format!("`{}` includes the files it names", line.trim()),
            tests: true,
            is_a_name: false,
            is_a_list: false,
        }
    }

    /// The output names the target a build given none makes.
    pub(crate) fn default_goal() -> Structural {
        Structural {
            decides: format!("`{}` names the target a bare build makes", crate::plan::DEFAULT_GOAL),
            tests: true,
            is_a_name: false,
            is_a_list: false,
        }
    }

    /// A function takes the output apart, and what it makes of it is part of
    /// the plan: a list walked word by word, a pattern applied to each name. One
    /// that gives back a word as it was given, with or without text beside it,
    /// makes a name of a name.
    pub(crate) fn function(call: &str) -> Structural {
        let name = call.split_whitespace().next().unwrap_or_default();
        Structural {
            decides: format!("`$({})` computes names the plan states out of it", call.trim()),
            tests: false,
            is_a_name: matches!(name, "firstword" | "lastword" | "addprefix" | "addsuffix"),
            is_a_list: true,
        }
    }

    /// This, asked as the names of a rule are read (`here`), each word of which is one: a function
    /// that puts text beside a word does so to each, and one name is what a file holds nowhere.
    pub(crate) fn in_a_rule(self, here: bool) -> Structural {
        Structural { is_a_name: self.is_a_name && !here, ..self }
    }

    /// This, asked by what takes one of the words, or is one text whatever words are in it: a
    /// file it is given the text of holds one name.
    pub(crate) fn of_one_name(self) -> Structural {
        Structural { is_a_list: false, ..self }
    }

    /// The value is part of the name of the variable the reference
    /// `$(reference)` reads, so it decides which variable that is.
    pub(crate) fn variable_name(reference: &str) -> Structural {
        Structural {
            decides: format!("it names the variable `$({})` reads", reference.trim()),
            tests: false,
            is_a_name: false,
            is_a_list: true,
        }
    }

    /// Whether the answer decides which rules and assignments there are, as one a
    /// conditional tests does: the names of a listing cannot be it.
    pub(crate) fn tests(&self) -> bool {
        self.tests
    }

    /// Whether the plan states the answer as it is given, as a name or a part of
    /// one: it may then say that the name is what a file holds.
    pub(crate) fn is_a_name(&self) -> bool {
        self.is_a_name
    }

    /// Whether the answer is a list the plan states something of each word of, which may be
    /// the words a file holds.
    pub(crate) fn is_a_list(&self) -> bool {
        self.is_a_list
    }

    /// The output is what the line `line` of the configuration says, which may be a rule.
    pub(crate) fn line_of_a_rule(line: &str) -> Structural {
        Structural {
            decides: format!("the line `{}` says what it is, which may be a rule", line.trim()),
            tests: true,
            is_a_name: false,
            is_a_list: false,
        }
    }

    /// The output is, or is part of, the name of the variable the line `line` is about.
    pub(crate) fn variable_of(line: &str) -> Structural {
        Structural {
            decides: format!("it names the variable of the line `{}`", line.trim()),
            tests: false,
            is_a_name: false,
            is_a_list: false,
        }
    }

    /// The plan states the value of `expression` outside any recipe: a
    /// product's name, a directory, a setting.
    pub(crate) fn plan_value(expression: &str) -> Structural {
        Structural {
            decides: format!("the plan states what `{}` is", expression.trim()),
            tests: false,
            is_a_name: true,
            is_a_list: false,
        }
    }

    /// The output is, or is part of, a path a step of `target` names in its
    /// `field`.
    pub(crate) fn step_path(target: &str, field: &str) -> Structural {
        Structural {
            decides: format!("it names a path in the `{field}` of a step of `{target}`"),
            tests: false,
            is_a_name: true,
            is_a_list: false,
        }
    }

    /// The output names files given to `what`, which owlmake builds with an
    /// engine of its own.
    pub(crate) fn engine(what: &str) -> Structural {
        Structural { decides: format!("it names files of {what}"), tests: false, is_a_name: true, is_a_list: false }
    }

    /// The value is a whole word of the command line a step of `target` is
    /// read from, so it decides which words the step has.
    pub(crate) fn step_words(target: &str) -> Structural {
        Structural {
            decides: format!("it is a word of a step of `{target}`"),
            tests: false,
            is_a_name: false,
            is_a_list: false,
        }
    }

    /// The value stands in the recipe of `what`, which is built by an engine
    /// of owlmake's own and not by steps a plan states.
    pub(crate) fn engine_recipe(what: &str) -> Structural {
        Structural { decides: format!("it stands in the recipe of {what}"), tests: false, is_a_name: false, is_a_list: false }
    }

    /// The exit status says whether the build configuration is the one its
    /// generated rules were written for.
    pub(crate) fn configuration_check() -> Structural {
        Structural {
            decides: "it checks the build configuration against the rules generated from it".to_string(),
            tests: false,
            is_a_name: false,
            is_a_list: false,
        }
    }

    /// What the answer decides, for a message.
    pub(crate) fn decides(&self) -> &str {
        &self.decides
    }

}

/// The patterns the listing `command` reads and the texts it leaves names
/// out by; an error naming why when the command is not a listing owlmake
/// reads itself, and what its answer was to decide (`why`).
///
/// A listing is `ls PATTERN…`, each PATTERN a path whose last part may hold
/// `*`, `?` and `[…]`; optionally piped through one or more `grep -v TEXT`, TEXT
/// plain but for `.`, which stands for any one character.
pub(crate) fn listing(command: &str, why: &Structural) -> Result<(Vec<String>, Vec<String>), String> {
    let mut stages = command.split('|').map(str::trim);
    let refuse = |what: &str| Err(no_listing(command, what, why));
    let plain = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "._-/+@%:=,*".contains(c));
    let mut ls = stages.next().unwrap_or("").split_whitespace();
    if ls.next() != Some("ls") {
        return refuse("it does not start with `ls`");
    }
    let mut patterns: Vec<String> = Vec::new();
    for pattern in ls {
        // A pattern stands for names in its last part only: `*`, `?`, `[a-z]`.
        let (before, last) = pattern.rsplit_once('/').unwrap_or(("", pattern));
        let plain_path = |part: &str| part.chars().all(|c| c.is_ascii_alphanumeric() || "._-/+@%:=,".contains(c));
        let pattern_part = last.chars().all(|c| c.is_ascii_alphanumeric() || "._-+@%:=,*?[]!^".contains(c));
        if pattern.starts_with('-') || !plain_path(before) || !pattern_part || last.is_empty() {
            return refuse(&format!("`{pattern}` is not a path whose last part alone may be a pattern"));
        }
        patterns.push(pattern.to_string());
    }
    let mut excluding: Vec<String> = Vec::new();
    for stage in stages {
        let words: Vec<&str> = stage.split_whitespace().collect();
        let [grep, flag, text] = words.as_slice() else { return refuse(&format!("`{stage}` is not `grep -v TEXT`")) };
        let text = text.trim_matches(['\'', '"']);
        if *grep != "grep" || *flag != "-v" || !plain(text) || text.contains('*') {
            return refuse(&format!("`{stage}` is not `grep -v TEXT`"));
        }
        excluding.push(text.to_string());
    }
    excluding.sort();
    excluding.dedup();
    Ok((patterns, excluding))
}

/// The refusal of `command`, which is not a listing owlmake reads itself:
/// `what` it is instead, and what its answer was to decide.
pub(crate) fn no_listing(command: &str, what: &str, why: &Structural) -> String {
    format!(
        "`{command}` is no listing owlmake reads itself ({what}); only `ls PATTERN…`, with or without \
         `| grep -v TEXT`, and the words of one file (`cat FILE`) are answered while a plan is written, and {}",
        why.decides()
    )
}

/// Whether the build configuration is the one its generated rules were written
/// for, when `condition` is that check in either form the rules write it:
/// `[ "$(tr -d '\r' < FILE | sha256sum | cut -c1-64)" = "DIGEST" ]`, the digest
/// of the file without its carriage returns, or
/// `[ "$(sha256sum FILE | cut -c1-64)" = "DIGEST" ]`, the digest of its bytes
/// as they are. `None` for a condition of any other shape, and for a file that
/// cannot be read.
pub(crate) fn configuration_matches(condition: &str, dir: &Path, why: &Structural) -> Option<bool> {
    /// The file a digest test names, the digest it compares the file's with, and
    /// whether the file is digested without its carriage returns.
    fn digest_test(condition: &str) -> Option<(&str, &str, bool)> {
        let (file, rest, without_returns) = match condition.strip_prefix("[ \"$(tr -d '\\r' < ") {
            Some(rest) => {
                let (file, rest) = rest.split_once(" | sha256sum | cut -c1-64)\" = \"")?;
                (file, rest, true)
            }
            None => {
                let (file, rest) = condition.strip_prefix("[ \"$(sha256sum ")?.split_once(" | cut -c1-64)\" = \"")?;
                (file, rest, false)
            }
        };
        let digest = rest.strip_suffix("\" ]")?;
        let named = !file.is_empty() && !file.contains(|c: char| c.is_whitespace() || "|<>;&$`".contains(c));
        (digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()) && named)
            .then_some((file, digest, without_returns))
    }
    let (file, digest, without_returns) = digest_test(condition.trim())?;
    let mut bytes = std::fs::read(dir.join(file)).ok()?;
    if without_returns {
        bytes.retain(|b| *b != b'\r');
    }
    status!("make: read `{file}` while writing the plan: {}", why.decides());
    Some(crate::cmd::config_check::sha256_hex(&bytes).eq_ignore_ascii_case(digest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configuration_check_is_answered_in_either_form_the_rules_write() {
        let dir = crate::scratch::dir().join("gate");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("x-odk.yaml"), "id: x\r\ntitle: X\r\n").unwrap();
        let as_it_is = crate::cmd::config_check::sha256_hex(b"id: x\r\ntitle: X\r\n");
        let without_returns = crate::cmd::config_check::sha256_hex(b"id: x\ntitle: X\n");
        let why = Structural::configuration_check();
        let answer = |condition: &str| configuration_matches(condition, &dir, &why);

        let stripped = |digest: &str| format!("[ \"$(tr -d '\\r' < x-odk.yaml | sha256sum | cut -c1-64)\" = \"{digest}\" ]");
        assert_eq!(answer(&stripped(&without_returns)), Some(true));
        assert_eq!(answer(&stripped(&as_it_is)), Some(false));

        let whole = |digest: &str| format!("[ \"$(sha256sum x-odk.yaml | cut -c1-64)\" = \"{digest}\" ]");
        assert_eq!(answer(&whole(&as_it_is)), Some(true));
        assert_eq!(answer(&whole(&without_returns)), Some(false));

        // Not a comparison of the file's digest with a recorded one.
        assert_eq!(answer("[ -f x-odk.yaml ]"), None);
        assert_eq!(answer(&format!("[ \"$(sha256sum x-odk.yaml | cut -c1-8)\" = \"{as_it_is}\" ]")), None);
        assert_eq!(answer(&format!("[ \"$(sha256sum x-odk.yaml other | cut -c1-64)\" = \"{as_it_is}\" ]")), None);
        assert_eq!(answer("[ \"$(sha256sum x-odk.yaml | cut -c1-64)\" = \"abc\" ]"), None);
        // A file that is not there has no answer.
        assert_eq!(answer(&whole(&as_it_is).replace("x-odk.yaml", "y-odk.yaml")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
