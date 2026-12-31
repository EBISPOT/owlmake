//! The shell a build's command lines run in ([`Plan::shell`](super::Plan::shell)).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The program a command line is handed to, with the options ahead of the line:
/// `bash -eu -o pipefail -c`. Empty where that is `/bin/sh -c`.
///
/// It may be a script of the repository's (`./stamp.sh -c`, [`RecipeShell::script`]). The
/// plan then states every line of a recipe as the command line it is, and the script is
/// given each.
///
/// It is one shell for every command line of the build: the lines of its recipes,
/// the tests its branches ask, and the commands whose output a step takes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct RecipeShell(Vec<String>);

/// The variables of a build configuration, or of a run's command line, that name the
/// program and what stands between it and the line.
pub const PROGRAM_NAME: &str = "SHELL";
pub const FLAGS_NAME: &str = ".SHELLFLAGS";

/// The programs that read a command line as a shell does.
const SHELLS: [&str; 7] = ["ash", "bash", "dash", "ksh", "mksh", "sh", "zsh"];

/// What stands ahead of a line where a build says nothing.
const FLAGS: &str = "-c";

impl RecipeShell {
    /// The shell of a configuration whose `SHELL` is `program` and whose
    /// `.SHELLFLAGS` are `flags`.
    pub fn of(program: &str, flags: &str) -> RecipeShell {
        let words: Vec<String> = program.split_whitespace().chain(flags.split_whitespace()).map(str::to_string).collect();
        match &words[..] {
            [sh, c] if matches!(sh.as_str(), "/bin/sh" | "sh") && c == FLAGS => RecipeShell::default(),
            _ => RecipeShell(words),
        }
    }

    /// This shell for a run whose command line gives `SHELL` the value `program`
    /// and `.SHELLFLAGS` the value `flags`.
    pub fn given(&self, program: Option<&str>, flags: Option<&str>) -> RecipeShell {
        let at = self.program_words();
        let (own_program, own_flags) = match self.0.is_empty() {
            true => ("/bin/sh".to_string(), FLAGS.to_string()),
            false => (self.0[..at].join(" "), self.0[at..].join(" ")),
        };
        RecipeShell::of(program.unwrap_or(&own_program), flags.unwrap_or(&own_flags))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The program and what stands between it and the line; empty for `/bin/sh -c`.
    pub fn words(&self) -> &[String] {
        &self.0
    }

    /// How many of the words name the program: `env bash` is one that `env` finds.
    fn program_words(&self) -> usize {
        let named_by_env = self.0.first().is_some_and(|word| base(word) == "env");
        self.0.len().min(if named_by_env { 2 } else { 1 })
    }

    /// Each option the shell is given, one letter or, after an `o`, one name; and
    /// whether every word is an option.
    fn options(&self) -> (Vec<&str>, bool) {
        let (mut out, mut nothing_else) = (Vec::new(), true);
        let mut words = self.0[self.program_words()..].iter();
        while let Some(word) = words.next() {
            if word.starts_with("--") || word.starts_with('+') {
                continue;
            }
            let Some(letters) = word.strip_prefix('-') else {
                nothing_else = false;
                continue;
            };
            for (at, letter) in letters.char_indices() {
                match letter {
                    'o' => out.extend(words.next().map(String::as_str)),
                    _ => out.push(&letters[at..at + letter.len_utf8()]),
                }
            }
        }
        (out, nothing_else)
    }

    /// Whether a line ends at the first of its commands that fails, where another
    /// follows it behind a `;`.
    pub fn stops_at_a_failure(&self) -> bool {
        self.script().is_none() && self.options().0.iter().any(|o| matches!(*o, "e" | "errexit"))
    }

    /// The file of the repository that the lines are handed to, where the program is one
    /// (`./stamp.sh -c`, `/usr/bin/env ./stamp.sh -c`) or a shell that runs one
    /// (`bash ./stamp.sh -c`): a path from the directory the build runs in. What it does with
    /// a line, and with what stands ahead of one, is its own to say.
    pub fn script(&self) -> Option<&str> {
        let at = self.program_words();
        let program = self.0.get(at.checked_sub(1)?)?;
        let is_a_shell = SHELLS.contains(&base(program));
        let is_a_file = |word: &&String| !word.starts_with(['/', '-', '+']);
        match is_a_shell {
            true => self.0.get(at).filter(is_a_file),
            false => Some(program).filter(is_a_file).filter(|program| program.contains('/')),
        }
        .map(String::as_str)
    }

    /// Why no command line of a build can run in it: the program is no shell
    /// owlmake knows and no script of the repository's, or is not given the line as a
    /// command (`-c`).
    pub fn refused(&self) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        let shown = self.0.join(" ");
        let plain = |word: &String| !word.contains(['\'', '"', '\\', '$', '`']);
        if self.script().is_some() && self.0.iter().all(plain) {
            return None;
        }
        let program = self.0.get(self.program_words() - 1).map(|word| base(word)).unwrap_or_default();
        if !SHELLS.contains(&program) || !self.0.iter().all(plain) {
            return Some(format!(
                "the recipes run in `{shown}` (`SHELL`, `.SHELLFLAGS`), and owlmake runs a command line in a script \
                 of the repository's or in {} alone",
                SHELLS.join(", ")
            ));
        }
        let (options, nothing_else) = self.options();
        (!options.contains(&"c") || !nothing_else).then(|| {
            format!("the recipes run in `{shown}` (`SHELL`, `.SHELLFLAGS`), which does not hand the line over as a command (`-c`)")
        })
    }
}

/// The name of the program at `path`.
fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_is_read_from_its_program_and_its_flags() {
        for (program, flags, stops, refused) in [
            ("/bin/sh", "-c", false, None),
            ("sh", "-ec", true, None),
            ("bash", "-eu -o pipefail -c", true, None),
            ("/bin/bash", "-o errexit -o pipefail -c", true, None),
            ("bash", "-o pipefail -c", false, None),
            ("/usr/bin/env bash", "-euo pipefail -c", true, None),
            ("bash", "--noprofile -c", false, None),
            ("../scripts/run-command.sh", "-c", false, None),
            ("./stamp.sh", "-ec", false, None),
            ("/usr/bin/env ./stamp.sh", "--time", false, None),
            ("bash ./stamp.sh", "-ec", false, None),
            ("bash", "stamp.sh", false, None),
            ("/tools/run-command.sh", "-c", false, Some("`/tools/run-command.sh -c`")),
            ("run-command.sh", "-c", false, Some("`run-command.sh -c`")),
            ("/usr/bin/env python3", "-c", false, Some("`/usr/bin/env python3 -c`")),
            ("bash", "-e", true, Some("as a command")),
            ("bash", "-c -e", true, None),
            ("bash", "-c x", false, Some("as a command")),
            ("bash", "-c 'x'", false, Some("alone")),
        ] {
            let shell = RecipeShell::of(program, flags);
            assert_eq!(shell.stops_at_a_failure(), stops, "{program} {flags}");
            let said = shell.refused();
            assert_eq!(said.is_some(), refused.is_some(), "{program} {flags}: {said:?}");
            assert!(said.unwrap_or_default().contains(refused.unwrap_or_default()), "{program} {flags}");
        }
        assert!(RecipeShell::of("/bin/sh", "-c").is_empty() && RecipeShell::of("sh", "-c").is_empty());
    }

    #[test]
    fn a_run_may_name_the_program_or_the_flags() {
        let own = RecipeShell::of("bash", "-eu -c");
        assert_eq!(own.given(None, None), own);
        assert_eq!(own.given(Some("/bin/dash"), None), RecipeShell::of("/bin/dash", "-eu -c"));
        assert_eq!(own.given(None, Some("-c")), RecipeShell::of("bash", "-c"));
        assert_eq!(RecipeShell::default().given(Some("bash"), None), RecipeShell::of("bash", "-c"));
        assert_eq!(own.given(Some("/bin/sh"), Some("-c")), RecipeShell::default());
    }
}
