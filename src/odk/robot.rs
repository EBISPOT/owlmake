//! Parse a (make-expanded) recipe line — a `robot` command chain or a shell
//! command — into plan [`Step`]s.
//!
//! Ingest only: this turns the command lines an ODK Makefile carries into the
//! plan's own vocabulary ([`crate::plan::step`]). Nothing here runs at build
//! time — by then the steps are in the plan and the Makefile is irrelevant.

pub use crate::plan::step::*;
use crate::build::recipe::FileOp;
use crate::cmd::Switch;
use crate::plan::{catalog_beside, CATALOG_BESIDE_EACH};
use std::path::{Path, PathBuf};

const SUBCOMMANDS: &[&str] = &[
    "merge", "reason", "relax", "reduce", "materialize", "remove", "filter", "annotate", "convert",
    "query", "verify", "report", "template", "export", "export-prefixes", "measure", "extract", "mirror", "repair",
    "rename", "expand", "collapse", "unmerge", "diff", "explain", "validate-profile", "reduce",
    "mireot", "rdfxml-to-json", "python",
    // owlmake's own names for the commands a recipe may also spell `odk:<name>`.
    "normalize", "subset", "check-align", "extract-orcids",
];

/// Commands that read their own inputs and write an output that is not the
/// ontology flowing through the chain — a report, a table, a prefix map, a mirror
/// directory — so running the command line IS the operation. A command that
/// threads a model on (`mint`) has to be a pipeline op instead, or the chain it
/// sits in loses the model.
const TERMINAL_COMMANDS: &[&str] = &[
    "report", "verify", "validate-profile", "measure", "diff", "export", "export-prefixes",
    "explain", "mirror", "check-align",
];

/// How many of the words of the ontology commands `steps` run are `word` where it says how
/// such a command does its work: all of an option of one that runs by its own command line
/// ([`super::robot_cli::is_a_setting`]), or of one owlmake reads ([`settings_of`]).
pub(super) fn settings_that_are(steps: &[Step], word: &str) -> usize {
    let settings = Step::flattened(steps).map(|step| match step {
        Step::Branch { then_steps, else_steps, .. } => settings_that_are(then_steps, word) + settings_that_are(else_steps, word),
        Step::OwlmakeCli { name, args, .. } if TERMINAL_COMMANDS.contains(&name.as_str()) => {
            (0..args.len()).filter(|at| args[*at] == word && super::robot_cli::is_a_setting(name, args, *at)).count()
        }
        Step::Op(op) => {
            let settings = settings_of(op).into_iter().flatten().filter(|setting| *setting == word).count();
            // A format may be part of the name of a file as well (`query --queries`).
            let texts = crate::spec::step_texts(std::slice::from_ref(step));
            if texts.iter().filter(|(_, _, text)| text.contains(word)).count() == settings { settings } else { 0 }
        }
        _ => 0,
    });
    settings.sum()
}

/// The options of `op` that say how it does its work in one word, which is read when the
/// step runs: a format, a reasoner, a limit. One that decides what the other options mean
/// (`extract --method`) is none.
fn settings_of(op: &Op) -> Vec<&Option<String>> {
    match op {
        Op::Babelon { format, .. } | Op::Query { format, .. } => vec![format],
        Op::Collapse { threshold, .. } => vec![threshold],
        Op::Convert { format, clean_obo, .. } => vec![format, clean_obo],
        Op::Extract { individuals, intermediates, .. } => vec![individuals, intermediates],
        Op::Materialize { reasoner, .. }
        | Op::MergeEquivalentSets { reasoner, .. }
        | Op::Reduce { reasoner, .. }
        | Op::Subset { reasoner, .. } => vec![reasoner],
        Op::Reason { reasoner, equivalent_classes_allowed, exclude_tautologies, .. } => {
            vec![reasoner, equivalent_classes_allowed, exclude_tautologies]
        }
        _ => Vec::new(),
    }
}

/// The command words every environment has, so that a plan that runs one asks
/// for no tool: the shell's builtins and control words, and the dependency-free
/// text processors and file commands that appear in ODK recipes (e.g. MONDO's
/// `filtered.obo` perl/grep xref pruning).
const RUNNABLE_SHELL: &[&str] = &[
    "echo", "mv", "cp", "true", ":", "test", "[", "mkdir", "rm", "touch", "cat", "cd", "pwd",
    "sort", "uniq", "printf", "date", "ls", "tee", "head", "tail", "cut",
    "perl", "grep", "egrep", "fgrep", "sed", "awk", "gawk", "tr", "comm", "join", "paste", "wc",
    "xargs", "dirname", "basename", "gzip", "gunzip", "zcat", "split", "fold", "rev", "tac", "nl",
    // `jq`/`sssom` are normally lifted into dedicated `Step::Jq`/`Step::Sssom`
    // steps before this list is consulted; they remain here as a backstop for
    // odd launchers, and are still served by the bundled engines.
    "jq", "sssom", "odk-info",
    // `!` is sh's negation operator, not a program.
    "!",
    // shell control constructs (a recipe line may begin with one when it spans an
    // `if … ; then … ; fi` or a `for`/`while` loop).
    "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac",
];

/// Whether `step` is a command line that does nothing, or nothing but print, and does so
/// whatever the tree holds: no run fails at it, and no step after it finds a file changed.
pub(crate) fn prints_alone(step: &Step) -> bool {
    let Step::Shell { command, .. } = step else { return false };
    SimpleCommand::read(command).is_some_and(|c| c.redirections.is_empty() && only_prints(&c.words))
}

/// Whether a command does nothing, or nothing but print, whatever the tree
/// holds. `toks` are the words of a command with no redirection.
///
/// A command that names a file it reads is not one: it fails where the file is
/// not there, and the recipe stops at it. So `ls` prints and `ls -alt $@` asks
/// whether the target was made; `date` prints and `date -r $<` reads a file. Nor is
/// one given an option it does not know, or one whose words the shell has yet to work
/// out, which may run any command.
fn only_prints(toks: &[String]) -> bool {
    if toks.is_empty() || toks.iter().any(|t| t.contains(['$', '`'])) {
        return false;
    }
    let mut args = toks[1..].iter();
    // An argument that is options alone, each of `letters` and none taking a value.
    let of = |letters: &'static str| {
        move |t: &String| t.strip_prefix('-').is_some_and(|t| !t.is_empty() && t.chars().all(|c| letters.contains(c)))
    };
    match toks[0].as_str() {
        "true" | ":" => true,
        "pwd" => args.all(of("LP")),
        "printf" => formats_any_text(&toks[1..]),
        "ls" => args.all(of("aAbBcCdDfFgGhHiklLmnNopqQrRsStuUvxXZ1")),
        "date" => args.clone().filter(|t| t.starts_with('+')).count() < 2 && args.all(|t| t.starts_with('+') || t == "-u"),
        // `rm -f $(CLEANFILES)` with nothing to remove; without `-f` it fails.
        "rm" => {
            let forced = |t: &String| t == "--force" || (of("dfiIrRv")(t) && t.contains('f'));
            args.clone().all(|t| t == "--force" || of("dfiIrRv")(t)) && args.any(forced)
        }
        _ => false,
    }
}

/// Whether `printf` can print `args`, a format and what it is for, without failing:
/// the format has no conversion but `%%` and those that take any text. A number's
/// (`%d`) fails for an argument that is none, and so does one `printf` does not know.
fn formats_any_text(args: &[String]) -> bool {
    let args = args.strip_prefix(&["--".to_string()]).unwrap_or(args);
    let Some(format) = args.first().filter(|format| !format.starts_with('-')) else { return false };
    let mut after_each = format.split('%').skip(1);
    while let Some(after) = after_each.next() {
        // `%%` leaves nothing between its two.
        if after.is_empty() {
            if after_each.next().is_none() {
                return false;
            }
            continue;
        }
        let conversion = after.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.'));
        if !conversion.starts_with(['s', 'c', 'b']) {
            return false;
        }
    }
    true
}

/// The make command word, however the recipe spells it (`$(MAKE)` expands to
/// `make`; a path-qualified `/usr/bin/gmake` is the same tool).
pub(crate) fn is_make(tok: &str) -> bool {
    matches!(tok, "make" | "gmake") || tok.ends_with("/make") || tok.ends_with("/gmake")
}

/// The words after a recipe's `make`, as `om make` takes them, wherever on the line
/// each stands.
///
/// What decides which recipes run, and how far, stays: `-B` has every one of them run,
/// `-k` goes on past one that fails, `-S` does not, and `-i` goes on past a line that
/// does.
///
/// So does what says how make reports, which the recipes of that make find in `MAKEFLAGS`:
/// each option of it once, ahead of the others, as [`make_options::plain`] reads them.
///
/// The number of jobs is dropped, alone or among letters written together (`-kj8`): it is
/// the run's to say. So is the build configuration the line names (`-f`) and no file beside it,
/// which is what the plan stands in for; another file is a build of its own, and stays.
///
/// [`make_options::plain`]: crate::cmd::make_options::plain
fn make_args(words: &[String]) -> Vec<String> {
    // The one the line itself stands in is a file of a name too (`-f $(firstword $(MAKEFILE_LIST))`).
    let file = |named: &str| ["-f".to_string(), super::makefile::build_files::as_plain_names(named)];
    let mut out: Vec<String> = Vec::new();
    let mut left = crate::cmd::make_options::plain(words).into_iter();
    'words: while let Some(word) = left.next() {
        if let Some(said) = word.strip_prefix(crate::cmd::make_options::REPORTING) {
            out.push(said.trim_start_matches('=').to_string());
            continue;
        }
        if word.starts_with("--jobs=") {
            continue;
        }
        if word == "--jobs" {
            left.next();
            continue;
        }
        if let Some(named) = ["--file", "--makefile"].iter().find_map(|option| word.strip_prefix(option)) {
            match named.strip_prefix('=') {
                Some(named) => out.extend(file(named)),
                None if named.is_empty() => out.extend(left.next().iter().flat_map(|named| file(named))),
                None => out.push(word),
            }
            continue;
        }
        let Some(letters) = word.strip_prefix('-').filter(|rest| !rest.is_empty() && !rest.starts_with('-')) else {
            out.push(word);
            continue;
        };
        let mut kept: Vec<String> = Vec::new();
        for (at, letter) in letters.char_indices() {
            // What stands after a letter that takes a value is its value.
            let value = Some(letters[at + letter.len_utf8()..].to_string()).filter(|value| !value.is_empty());
            match letter {
                'B' | 'i' | 'k' | 'S' => kept.push(format!("-{letter}")),
                'j' => {
                    if value.is_none() {
                        left.next();
                    }
                    break;
                }
                'f' => {
                    kept.extend(value.or_else(|| left.next()).iter().flat_map(|named| file(named)));
                    break;
                }
                _ => {
                    out.push(word);
                    continue 'words;
                }
            }
        }
        out.extend(kept);
    }
    // Named beside a directory, a file is that directory's.
    let elsewhere = words.iter().any(|w| w.starts_with("-C") || w == "--directory" || w.starts_with("--directory="));
    let named: Vec<usize> = (0..out.len()).filter(|at| out[*at] == "-f").collect();
    if let [at] = named[..] {
        if !elsewhere && out.get(at + 1).is_some_and(super::names_the_build_configuration) {
            out.drain(at..at + 2);
        }
    }
    out
}

/// A shell step, with the command words owlmake cannot vouch for.
///
/// Vouched: the tools it bundles as PATH shims (`robot`, `jq`, `sssom`, `sed`,
/// `grep`, `comm`), and the shell builtins and control words, text processors and
/// file commands every environment has (`RUNNABLE_SHELL`). Everything else —
/// `git`, `wget`, a project's own script — must exist in the environment, and the
/// plan says which.
pub(crate) fn shell_step(command: String) -> Step {
    if let Some(refused) = unread_fetch(&command).or_else(|| unread_release_runner(&command)) {
        return refused;
    }
    let requires = unvouched_tools_nested(&command);
    Step::Shell { command, requires, not_started_in_dry_run: false }
}

/// Have each command line of `steps` require the programs it runs where `stands` says what some
/// of its words stand for: one that stands for assignments alone (`ROBOT_JAVA_ARGS=-Xmx12G`)
/// names no program, and the word after it does.
pub(crate) fn require_past_assignments(steps: &mut [Step], stands: &[(String, String)]) {
    let assigns = |text: &str| {
        let words = tokenize(text);
        !words.is_empty() && words.iter().all(|word| is_env_assignment(word))
    };
    let assigning: Vec<&(String, String)> = stands.iter().filter(|(_, text)| assigns(text)).collect();
    fn require(step: &mut Step, assigning: &[&(String, String)]) {
        if let Step::Shell { command, requires, .. } = step {
            let names_one = |tool: &String| assigning.iter().any(|(word, _)| tool.contains(word.as_str()));
            if requires.iter().any(names_one) {
                let valued = assigning.iter().fold(command.clone(), |line, (word, text)| line.replace(word.as_str(), text));
                *requires = unvouched_tools_nested(&valued);
            }
        }
        for_each_within(step, &mut |step| require(step, assigning));
    }
    if !assigning.is_empty() {
        steps.iter_mut().for_each(|step| require(step, &assigning));
    }
}

/// The refusal of a command line in which a `curl` or `wget` has options
/// owlmake does not read. owlmake answers those two command words itself when
/// the line runs, so what it would not read then is refused here, by name.
fn unread_fetch(line: &str) -> Option<Step> {
    let (tool, options) = crate::build::fetch::unread_in_shell_line(&split_commands(line))?;
    Some(Step::UnsupportedOptions { command: tool.name().to_string(), options })
}

/// The refusal of a command line in which an `ontology-release-runner` has
/// options owlmake does not implement.
fn unread_release_runner(line: &str) -> Option<Step> {
    split_commands(line).iter().find_map(|command| {
        let words = SimpleCommand::read_loosely(command).words;
        let (word, args) = crate::build::fetch::command_of(&words)?;
        if word.rsplit('/').next() != Some(crate::cmd::release_runner::NAME) {
            return None;
        }
        let options = crate::cmd::release_runner::unread(args);
        (!options.is_empty())
            .then(|| Step::UnsupportedOptions { command: crate::cmd::release_runner::NAME.to_string(), options })
    })
}

/// The programs that read no variable of their environment but the ones every program may
/// ([`super::makefile::READ_BY_PROGRAMS`]).
const READ_NO_VARIABLE: &[&str] = &[
    "echo", "printf", "cat", "sed", "grep", "egrep", "fgrep", "cut", "sort", "uniq", "head", "tail", "tr", "wc", "ls", "basename",
    "dirname", "pwd", "date", "test", "[", "true", "false", "seq", "expr", "comm", "cmp", "diff", "cp", "mv", "rm", "mkdir", "touch",
    "paste", "join", "tac", "rev", "nl", "tee", "realpath", "readlink", "sha256sum", "md5sum", "gzip", "gunzip", "zcat", "jq",
];

/// Whether the text of the command `line` has the word `name` in it.
pub(super) fn names(line: &str, name: &str) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    line.match_indices(name).any(|(at, _)| {
        !line[..at].ends_with(is_part) && !line[at + name.len()..].starts_with(is_part)
    })
}

/// Whether the command `line` may read the variable `name` of its environment: it names it,
/// or it runs a program that may read any.
pub(super) fn may_read(line: &str, name: &str) -> bool {
    let reads_none = |command: &String| match SimpleCommand::read_loosely(command).words.iter().find(|word| !is_env_assignment(word)) {
        Some(word) => READ_NO_VARIABLE.contains(&word.as_str()),
        None => true,
    };
    names(line, name)
        || super::makefile::READ_BY_PROGRAMS.contains(&name)
        || line.contains(['`', '(', '{'])
        || !split_commands(line).iter().all(reads_none)
}

/// Command words in `line` that owlmake cannot vouch for, deduplicated in first
/// appearance order. Each pipeline/sequence segment contributes its own command
/// word, so `git show x | robot convert` reports `git` and not `robot`.
fn unvouched_tools(line: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (nth, seg) in split_commands(line).into_iter().enumerate() {
        // The command word is the first word that is no assignment; a
        // redirection, wherever it stands, is no word of the command.
        let words = SimpleCommand::read_loosely(&seg).words;
        let Some(word) = words.iter().find(|t| !is_env_assignment(t)) else { continue };
        // An option stands where a command does past an `&` no quotes hold: the shell
        // looks for a program of that name, and no machine has one to give it.
        if nth > 0 && word.starts_with('-') {
            continue;
        }
        // `!` negates a command in POSIX sh (`! grep -q x file`), so it is trimmed
        // off the command word rather than reported as a tool the machine needs.
        let word = word.trim_start_matches(['@', '+', '-', '(', '!']);
        let base = word.rsplit('/').next().unwrap_or(word);
        // A word that opens with an expansion names its program only when the
        // line runs.
        // `amm` runs the check of a repository's ID ranges, which owlmake answers, or
        // a script of the repository's, which takes the machine's `amm`.
        let runs_the_id_range_check = || {
            let program = words.iter().skip_while(|t| t.as_str() != word).skip(1).find(|t| !t.starts_with('-'));
            program.is_some_and(|p| p.rsplit('/').next() == Some(crate::cmd::validate_id_ranges::SCRIPT))
        };
        if base.is_empty()
            || (word == "amm" && runs_the_id_range_check())
            || word.starts_with(['$', '`'])
            || base.starts_with('$')
            || crate::build::recipe::serves(base)
            || RUNNABLE_SHELL.contains(&base)
            || is_shell_syntax(base)
            || is_python(base)
        {
            continue;
        }
        // A program named by path is a file of the repository (`../scripts/x.pl`),
        // and the plan names it as the path it is, so the build can see whether it
        // is there. A bare word is a program the machine provides on PATH.
        let name = if word.contains('/') { word } else { base };
        if !out.iter().any(|o| o == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// Add to what the shell steps in `step` require the tools of the commands
/// their lines run between backticks, which stand in the line as its shell
/// runs them.
pub(super) fn require_backtick_tools(step: &mut Step) {
    match step {
        Step::Shell { command, requires, .. } | Step::OrElse { command, requires, .. } => {
            let mut inside = false;
            for part in command.split('`') {
                if inside {
                    // A word no command could be named by is the shell's to
                    // fail on, as it does for the recipe, and no tool to ask for.
                    let names_a_command = |t: &String| t.chars().all(|c| c.is_ascii_alphanumeric() || "._-+/".contains(c));
                    for tool in unvouched_tools_nested(part).into_iter().filter(names_a_command) {
                        if !requires.contains(&tool) {
                            requires.push(tool);
                        }
                    }
                }
                inside = !inside;
            }
        }
        _ => {}
    }
    for_each_within(step, &mut require_backtick_tools);
}

/// Give `with` what each shell step in `step` requires.
pub(super) fn for_each_requires(step: &mut Step, with: &mut dyn FnMut(&mut Vec<String>)) {
    if let Step::Shell { requires, .. } | Step::OrElse { requires, .. } = step {
        with(requires);
    }
    for_each_within(step, &mut |step| for_each_requires(step, with));
}

/// Give `with` each step that `step` holds.
fn for_each_within(step: &mut Step, with: &mut dyn FnMut(&mut Step)) {
    match step {
        Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter_mut().for_each(with),
        Step::Branch { then_steps, else_steps, .. } => then_steps.iter_mut().chain(else_steps).for_each(with),
        _ => {}
    }
}

/// [`unvouched_tools`] of a line whose command substitutions hold quotes of
/// their own: the line with each `$(…)` standing as one word, then each
/// substitution's command, read the same way. `paste -sd" " f` inside
/// `X="$(…)"` is the command `paste`, and its `" "` closes no quote of the
/// line's.
pub(super) fn unvouched_tools_nested(line: &str) -> Vec<String> {
    let mut outer = String::with_capacity(line.len());
    let mut inner: Vec<&str> = Vec::new();
    let bytes = line.as_bytes();
    let (mut i, mut single, mut double) = (0, false, false);
    while i < bytes.len() {
        // Arithmetic, `$((…))`, runs nothing.
        let opens = !single && bytes[i] == b'$' && bytes.get(i + 1) == Some(&b'(') && bytes.get(i + 2) != Some(&b'(');
        if !opens {
            // A quote or a backslash is one byte, so the slice ends on a boundary.
            let next = line[i..].char_indices().nth(1).map_or(line.len(), |(n, _)| i + n);
            match bytes[i] {
                b'\\' if !single => {
                    let after = line[next..].char_indices().nth(1).map_or(line.len(), |(n, _)| next + n);
                    outer.push_str(&line[i..after.max(next)]);
                    i = after.max(next);
                    continue;
                }
                b'\'' if !double => single = !single,
                b'"' if !single => double = !double,
                _ => {}
            }
            outer.push_str(&line[i..next]);
            i = next;
            continue;
        }
        // The substitution closes at its own `)`, quotes inside it being its own.
        let (mut depth, mut quote, mut j) = (1usize, None::<u8>, i + 2);
        while j < bytes.len() && depth > 0 {
            match (quote, bytes[j]) {
                (Some(q), b) if b == q => quote = None,
                (None | Some(b'"'), b'\\') => j += 1,
                (Some(_), _) => {}
                (None, b'\'' | b'"') => quote = Some(bytes[j]),
                (None, b'(') => depth += 1,
                (None, b')') => depth -= 1,
                _ => {}
            }
            j += 1;
        }
        let j = j.min(bytes.len());
        inner.push(&line[i + 2..if depth == 0 { j - 1 } else { j }]);
        outer.push_str("$_");
        i = j;
    }
    let mut out = unvouched_tools(&outer);
    for command in inner {
        for tool in unvouched_tools_nested(command) {
            if !out.contains(&tool) {
                out.push(tool);
            }
        }
    }
    out
}

/// The simple commands of a line, split at every unquoted `|`, `;`, `&` or
/// newline. Quoted text is one word whatever it contains: a regex argument
/// `"(is_a|intersection_of):"` is an argument, not two commands, and splitting
/// inside it would read `intersection_of` as a program and swallow the rest of
/// the line into the unbalanced quote that follows. A `&` right after an
/// unquoted `<` or `>`, and a `|` right after a `>`, are part of a redirection
/// (`2>&1`, `>&2`, `>|`), which separates nothing.
fn split_commands(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    // The unquoted `<` or `>` just read, if the character before is one.
    let mut after_operator: Option<char> = None;
    while let Some(c) = chars.next() {
        let operator = std::mem::take(&mut after_operator);
        if quote.is_none() && matches!(c, '<' | '>') {
            after_operator = Some(c);
            cur.push(c);
            continue;
        }
        if quote.is_none() && (c == '&' && operator.is_some() || c == '|' && operator == Some('>')) {
            cur.push(c);
            continue;
        }
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if q == '"' && c == '\\' {
                    // An escaped `"` does not close the string.
                    if let Some(&n) = chars.peek() {
                        cur.push(c);
                        cur.push(n);
                        chars.next();
                        continue;
                    }
                }
                cur.push(c);
            }
            None => match c {
                '"' | '\'' | '`' => {
                    quote = Some(c);
                    cur.push(c);
                }
                '\\' => {
                    cur.push(c);
                    if let Some(n) = chars.next() {
                        cur.push(n);
                    }
                }
                '|' | ';' | '&' | '\n' => out.push(std::mem::take(&mut cur)),
                _ => cur.push(c),
            },
        }
    }
    out.push(cur);
    out
}

/// Whether a token is shell syntax rather than the name of a program.
///
/// Segmenting a line on `|;&` is right for a pipeline but cuts a compound
/// command mid-construct, so what lands in the "command word" position is often
/// punctuation: a `case` arm's pattern (`*)`, `"")`), a `{ … }` group's braces,
/// or a builtin that terminates the shell rather than running anything. None of
/// them names a tool the machine has to provide, and a plan that says otherwise
/// asks for an install that cannot succeed.
fn is_shell_syntax(tok: &str) -> bool {
    // A `case` arm ends its pattern with `)`; nothing else in command position
    // does. Anything with no alphanumeric at all is pure punctuation.
    if tok.ends_with(')') || !tok.chars().any(|c| c.is_alphanumeric()) {
        return true;
    }
    STATEFUL_BUILTINS.contains(&tok)
        || matches!(tok, "exit" | "return" | "break" | "continue" | "time" | "until" | "select")
}

/// The shell builtins whose effect outlives the command: the working directory,
/// variables, options, traps, functions, jobs and the shell's own limits. A part
/// of a line that runs one changes what the parts after it see.
const STATEFUL_BUILTINS: &[&str] = &[
    "cd", "pushd", "popd", "export", "unset", "readonly", "declare", "typeset", "local", "let",
    "set", "shopt", "umask", "ulimit", "alias", "unalias", ".", "source", "eval", "exec", "trap",
    "shift", "read", "mapfile", "readarray", "getopts", "hash", "enable", "wait", "bg", "fg",
    "jobs", "disown", "function",
];

/// Whether a recipe command is a Python interpreter invocation (`python`,
/// `python3`, or a path ending in one).
fn is_python(tok: &str) -> bool {
    matches!(tok, "python" | "python3")
        || tok.ends_with("/python")
        || tok.ends_with("/python3")
}

/// Whether owlmake performs this step itself, with no command line involved.
///
/// The test for whether a parse is worth keeping over the text it came from: a
/// step that ends up shelling out anyway has been decomposed for nothing, and
/// decomposing costs the shell's own short-circuiting and redirection.
fn runs_without_a_shell(s: &Step) -> bool {
    match s {
        Step::Op(_) | Step::Partial { .. } | Step::Boundary { .. } | Step::NextLine => true,
        Step::File(_) | Step::Jq(_) | Step::Sssom(_) | Step::OwlmakeCli { .. } => true,
        // ROBOT's refusal fails the step as the command line would, and an
        // option owlmake does not read refuses it in the plan; neither needs a
        // shell.
        Step::Refused { .. } | Step::UnsupportedOptions { .. } => true,
        Step::Capture { .. } | Step::Export { .. } | Step::Rule { .. } => false,
        Step::MayFail(cmd) => cmd.iter().all(runs_without_a_shell),
        // `Shell` is a command line by definition, and so is what an `OrElse`
        // runs where its list fails; an unsupported
        // subcommand is one owlmake has no implementation for, and a `Branch`
        // is replayed rather than threaded.
        Step::Shell { .. } | Step::OrElse { .. } | Step::UnsupportedSubcommand(_) | Step::Branch { .. } => false,
    }
}

/// Parse one shell command line (already variable-expanded) into steps.
pub fn parse_command(cmd: &str, robot_prefix: &str) -> Vec<Step> {
    parse_commands(cmd, robot_prefix, Place::Line)
}

/// A recipe line without the characters make takes off its front (`@`, `+`, `-`,
/// in any order), and whether a `-` is one of them: make goes on past such a line
/// whatever it comes to.
pub(crate) fn recipe_prefix(line: &str) -> (&str, bool) {
    let command = line.trim_start_matches([' ', '\t', '@', '+', '-']);
    (command, line[..line.len() - command.len()].contains('-'))
}

/// Parse one line of a recipe as make hands it to its shell: a command line, which
/// may fail where the recipe marks it with a `-`.
pub(crate) fn parse_recipe_line(line: &str, robot_prefix: &str) -> Vec<Step> {
    match recipe_prefix(line) {
        (command, true) => {
            let mut steps = parse_commands(command, robot_prefix, Place::ToleratedLine);
            if let [Step::MayFail(line)] = steps.as_mut_slice() {
                line.marked = is_let_fail_by_its_mark_alone(command);
            }
            steps
        }
        (_, false) => parse_command(line, robot_prefix),
    }
}

/// The step that hands a line of a recipe to its shell whole.
pub(crate) fn whole_line(line: &str) -> Step {
    let (command, may_fail) = recipe_prefix(line);
    let step = shell_step(command.trim_end().to_string());
    if !may_fail {
        return step;
    }
    let mut line = crate::plan::step::Tolerated::from(vec![step]);
    line.marked = is_let_fail_by_its_mark_alone(command);
    Step::MayFail(line)
}

/// Whether `command`, a line that its recipe marks with a `-`, says nothing itself of what
/// runs where it fails: a run that prints it then prints all there is of it.
fn is_let_fail_by_its_mark_alone(command: &str) -> bool {
    !command.contains("||")
}

/// Whether the steps [`parse_recipe_line`] reads `line` as go on past a command of it
/// that fails to another behind a `;`, which a shell told to stop at a failure (`-e`)
/// does not.
pub(crate) fn goes_on_past_a_failure(line: &str) -> bool {
    let commands = split_shell_seq(recipe_prefix(line).0);
    commands.iter().enumerate().any(|(n, (command, sep))| {
        let another = || commands[n + 1..].iter().any(|(rest, _)| !rest.trim().is_empty());
        // The parts of an `if` a `;` ends each open with the word that says what they
        // are, but for a second command of its test or of a body.
        let in_an_if = || {
            let word = |part: &str| part.split_whitespace().next().unwrap_or_default().to_string();
            let opens = |part: &String| !matches!(word(part).as_str(), "then" | "else" | "elif" | "fi");
            opens_with_an_if(command) && split_semicolons(command).iter().skip(1).any(opens)
        };
        (matches!(sep, Some(ShellSep::Semi)) && another()) || in_an_if()
    })
}

/// Where a command line stands in its recipe.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// A line of the recipe, or a command of one.
    Line,
    /// A line the recipe goes on past whatever it comes to ([`recipe_prefix`]).
    ToleratedLine,
    /// A command of an `if`'s body.
    Branch,
}

/// [`parse_command`], for a command line that stands at `place`.
///
/// The ontology a recipe opens is the target's input, which the plan states
/// beside its steps. What a branch opens is known when its test is answered, so
/// each ontology command in one says itself which file or IRI it reads. So does
/// one in a list another command answers for (`robot … || touch $@`), which has
/// failed where it finds no input.
fn parse_commands(cmd: &str, robot_prefix: &str, place: Place) -> Vec<Step> {
    let steps = parse_lists(cmd, robot_prefix, place);
    // Each of its lists may fail, the last one too, and past one that fails the
    // line goes on to the next.
    if place != Place::ToleratedLine || steps.iter().all(only_says) {
        return steps;
    }
    let mut out = Vec::new();
    let mut list = Vec::new();
    for step in steps {
        match step {
            Step::MayFail(_) => {
                out.extend((!list.is_empty()).then(|| Step::MayFail(std::mem::take(&mut list).into())));
                out.push(step);
            }
            step => list.push(step),
        }
    }
    out.extend((!list.is_empty()).then(|| Step::MayFail(list.into())));
    out
}

/// Whether the line `whole` is an `echo` that make starts as a program, whose text the
/// `echo` of a shell may say another way: it has an option, or a backslash, or in quotes
/// something known only when the line runs. Run by `env`, it is the program that says it.
fn is_said_by_the_program(whole: &str) -> bool {
    use crate::build::recipe::{is_a_program_make_starts, is_echo_option};
    let mut words = whole.split_whitespace();
    let late = || whole.contains('\'') && whole.contains(crate::plan::step::HELD_OPEN);
    words.next() == Some("echo")
        && is_a_program_make_starts(whole)
        && (whole.contains('\\') || late() || words.next().is_some_and(|word| word != "-n" && is_echo_option(word)))
}

/// Whether a step does nothing but say something on the console.
fn only_says(step: &Step) -> bool {
    match step {
        Step::File(FileOp::Print { dst: None, .. }) => true,
        step if prints_alone(step) => true,
        Step::Shell { command, .. } => {
            !crate::build::recipe::has_pipe(command)
                && SimpleCommand::read(command)
                    .filter(|c| c.redirections.is_empty())
                    .is_some_and(|c| c.words.iter().find(|w| *w != "env").is_some_and(|w| w == "echo"))
        }
        _ => false,
    }
}

/// The steps of the lists of commands of `cmd`.
fn parse_lists(cmd: &str, robot_prefix: &str, place: Place) -> Vec<Step> {
    // A shell `if … then … [else …] fi` construct is one logical command whose
    // internal `;` separators bind the block together — splitting it on `;` would
    // strand an `if` from its `then`/`fi`. Decompose it into a structured
    // [`Step::Branch`] (recursively, for nested `if`s) instead.
    let whole = cmd.trim().trim_start_matches(['@', '+']).trim();
    // A recipe line that is nothing but a shell comment is empty once its comment
    // is off ([`before_comment`]). It runs no command — EFO has three, tab-indented
    // section headers sitting inside `trait_reports`' recipe — and so it is no step.
    if whole.is_empty() {
        return Vec::new();
    }
    // A line whose parts share the shell they run in stays one command, run by
    // one shell (see [`shares_shell_state`]), and so does one that shell refuses:
    // none of it runs, and the recipe fails at it.
    if shares_shell_state(whole) || is_refused_by_the_shell(whole) {
        return vec![shell_step(whole.to_string())];
    }
    if opens_with_an_if(whole) {
        if let Some(step) = parse_shell_if(whole, robot_prefix) {
            return vec![step];
        }
        // Unparseable control flow — keep it whole and runnable rather than split.
        return vec![shell_step(whole.to_string())];
    }
    // Other control-flow heads (`for`/`while`/`case`/`{`) stay a single shell op.
    if is_shell_block(whole) {
        return vec![shell_step(whole.to_string())];
    }

    if place != Place::Branch && is_said_by_the_program(whole) {
        return vec![Step::Shell { command: format!("env {whole}"), requires: Vec::new(), not_started_in_dry_run: false }];
    }

    let mut steps = Vec::new();
    // A robot invocation that names its own `--input` opens a new pipeline over
    // that file where an earlier part of the line may have written it: a
    // separate process shares nothing with the last but files, exactly as a
    // later recipe LINE does. MONDO's chebi mirror is `convert -I …
    // -o tmp.owl && remove -i tmp.owl …` on one line: the remove re-reads the
    // file the convert wrote, and the re-read is what hands the document's
    // declared xmlns block to the final writer. MONDO's `NORM` is `owltools …
    // -o NORM.norm && convert -i NORM.norm …`, whose input is not there until
    // the owltools command has run.
    // `split_shell_seq` records the separator that FOLLOWS each part, so the one
    // that governs a part is its predecessor's. `&&` needs nothing recorded —
    // steps already run in order and abort on failure — but `||` inverts that, and
    // dropping it would turn every error path into an unconditional step (see
    // `Step::OrElse`), and past a `;` the shell goes on whatever came before it
    // ([`going_on_past_each`]).
    let seq = split_shell_seq(cmd);
    if goes_on_to_an_answered_list(&seq) {
        return vec![shell_step(whole.to_string())];
    }
    // The list of commands joined by `&&` and `||` that a part belongs to:
    // where its parts start in `seq`, and its steps in `steps`.
    let (mut list, mut list_steps) = (0, 0);
    // Where the steps of each list a `;` ends stop.
    let mut ended: Vec<usize> = Vec::new();
    for (idx, (sub, _)) in seq.iter().enumerate() {
        let before = idx.checked_sub(1).and_then(|p| seq[p].1);
        let after_or = matches!(before, Some(ShellSep::Or));
        let opens_its_own = place == Place::Branch || answered_for(&seq[idx..]);
        if matches!(before, Some(ShellSep::Semi)) {
            (list, list_steps) = (idx, steps.len());
            // A `;` with nothing after it ends the line's last list.
            if seq[idx..].iter().any(|(rest, _)| !rest.trim().is_empty()) {
                ended.push(steps.len());
            }
        }
        // Make's per-recipe-line prefixes (`@` silent, `+` always-run) come off,
        // so e.g. `@echo`/`@rm` are recognised as the underlying command.
        let unprefixed = |part: &str| part.trim().trim_start_matches(['@', '+']).trim().to_string();
        let sub = unprefixed(sub);
        let sub = sub.as_str();
        if sub.is_empty() {
            continue;
        }
        let tolerated = matches!(seq[idx].1, Some(ShellSep::Or))
            && matches!(seq.get(idx + 1), Some((next, _)) if next.trim() == "true" || next.trim() == ":");
        // Shell no-ops — the `true`/`:` builtins. Beside another command there is
        // nothing to record; as the tail of `cmd || true` they were folded into the
        // command that precedes them, below. One that ends a list which may fail
        // (`cmd && true || true`) is read as the list's last command is.
        let does_nothing = sub == "true" || sub == ":";
        if does_nothing && !(tolerated && steps.len() > list_steps) {
            // Past an `|| true` the list cannot fail, so what `&&` joins to it
            // always runs, as the start of a list of its own does.
            if after_or && matches!(seq[idx].1, Some(ShellSep::And)) {
                (list, list_steps) = (idx + 1, steps.len());
            }
            continue;
        }
        // `cmd || true` says cmd MAY FAIL. Dropping the `true` would not express
        // that — it would leave `cmd` an ordinary step whose failure aborts the
        // recipe — so the command is recorded as one that may fail, its steps
        // held together: the first of them that fails ends the command.
        //
        // `&&` and `||` bind alike and group from the left, so what may fail is
        // the whole list before the `|| true`: in `a && b || true` a failing `a`
        // skips `b`, and the line goes on.
        //
        // Tolerating a failure says nothing about what the command IS, so the
        // command is still parsed. A plan is the whole build once the recipe it
        // came from is gone, and an ontology command belongs in it as the op
        // owlmake runs — EFO's mondo import excludes HGNC terms with a tolerated
        // `query`, which the plan names as `op: query` like any other.
        //
        // Only when the parse is fully native, though. MONDO's OMIM-gene check is
        // `grep -Ff $< mondo-edit.obo | grep '^xref' > $@ || true` — a pipeline of
        // text tools, where grep exits 1 on no match and that is the PASSING case.
        // Nothing is gained by taking it apart, so it stays one command and the
        // shell that runs it applies its own semantics.
        if tolerated {
            let mut command = steps.split_off(list_steps);
            let mut parsed = match keeps_what_it_says(sub, robot_prefix) {
                _ if does_nothing => Vec::new(),
                true => vec![shell_step(sub.to_string())],
                false => parse_command(sub, robot_prefix),
            };
            // A list that also holds an `||` has steps that run on a failure.
            let in_order = seq[list..idx].iter().all(|(_, sep)| matches!(sep, Some(ShellSep::And)));
            if in_order && (does_nothing || !parsed.is_empty()) && command.iter().chain(&parsed).all(runs_without_a_shell) {
                // A robot invocation after another on the line opens over its
                // own input, as an untolerated one does (below) — inside the
                // command, since reading its input is the first thing it does.
                let toks = tokenize(sub);
                let skip = toks.iter().take_while(|t| is_env_assignment(t)).count();
                if skip < toks.len() && is_robot(&toks[skip..], robot_prefix) {
                    if opens_its_own || steps.iter().chain(&command).any(may_write_a_file) {
                        if let Some(input) = super::planner::opening_robot_input(sub, robot_prefix) {
                            open_over(&mut parsed, input);
                        }
                    }
                }
                command.extend(parsed);
                steps.push(Step::MayFail(command.into()));
            } else {
                let mut line = String::new();
                for (part, sep) in &seq[list..=idx] {
                    line.push_str(&unprefixed(part));
                    line.push_str(if matches!(sep, Some(ShellSep::And)) { " && " } else { " || " });
                }
                steps.push(shell_step(line + "true"));
            }
            continue;
        }
        // The right-hand side of `||` runs only on failure, whatever it parses as,
        // so it is recorded verbatim rather than decomposed, with the steps of
        // the list it answers for. A list that holds no step has nothing to fail.
        if after_or {
            if let Some(refused) = unread_fetch(sub) {
                steps.push(refused);
                continue;
            }
            let list = steps.split_off(list_steps);
            if !list.is_empty() {
                let requires = unvouched_tools_nested(sub);
                steps.push(Step::OrElse { steps: list, command: sub.to_string(), requires });
            }
            continue;
        }
        // A compound command is one command of the line, read as a line that is
        // nothing but that command is read: an `if` as a branch, a loop or a
        // `case` whole.
        if is_compound_command(sub) {
            steps.extend(parse_command(sub, robot_prefix));
            continue;
        }
        // The command's words, and its redirections wherever they stand among
        // them. What is no simple command to the shell — a subshell, a job put
        // in the background, a redirection `sh` refuses — is the shell's to run.
        let Some(command) = SimpleCommand::read(sub) else {
            steps.push(shell_step(sub.to_string()));
            continue;
        };
        let redirected = !command.redirections.is_empty();
        let printed_to = command.stdout_file().map(|(file, append)| (file.to_string(), append));
        if command.words.is_empty() {
            // Nothing but redirections, `> $@`: the files they open are the
            // whole of what the command does.
            if redirected {
                steps.push(shell_step(sub.to_string()));
            }
            continue;
        }
        // Strip a leading run of `VAR=value` environment assignments (e.g.
        // `OWLTOOLS_MEMORY=20G owltools …`), so the command word that
        // follows is what gets classified. The original `sub` string is kept for
        // any RunShell/Shell step that needs to be replayed verbatim.
        let (environment, toks): (Vec<String>, Vec<String>) = {
            let mut toks = command.words;
            let skip = toks.iter().take_while(|t| is_env_assignment(t)).count();
            match skip < toks.len() {
                true => {
                    let named = toks.split_off(skip);
                    (toks, named)
                }
                false => (Vec::new(), toks),
            }
        };
        // A pipeline (`a | b`) keeps shell semantics and is executed through the
        // shell (with the bundled tools substituted by explicit path), so record
        // it as a single runnable shell step rather than mis-parsing the stages.
        if crate::build::recipe::has_pipe(sub) {
            steps.push(shell_step(sub.to_string()));
            continue;
        }
        // A command whose text holds a shell expansion is not static: its value
        // is whatever the shell computes at run time. Neither an op nor a native
        // `FileOp`, which keep the text as written, can carry that, so run it.
        //
        // EFO's mondo import counts its auto-excluded HGNC terms with
        // `echo "Auto-excluding $(wc -l < …hgnc.txt) HGNC terms…"`. Parsed as a
        // `Print`, it would announce the substitution instead of the count.
        if crate::build::recipe::has_shell_expansion(sub) {
            steps.push(shell_step(sub.to_string()));
            continue;
        }
        if is_robot(&toks, robot_prefix) {
            // A `sssom:` plugin command (e.g. `sssom:xref-extract`) is served by
            // the bundled `owlmake sssom` and writes its own target
            // (`--mapping-file $@`), so record the whole line as a runnable shell
            // step (the interpreter dispatches the bundled tool by explicit path)
            // rather than decomposing it into chained ops.
            if toks.iter().any(|t| t.starts_with("sssom:")) {
                steps.push(shell_step(sub.to_string()));
            } else {
                let words = program_words(sub);
                let skip = words.iter().take_while(|t| is_env_assignment(t)).count();
                let (mut chain, of_a_process) = parse_robot_chain(&words[skip..], robot_prefix);
                // A file the line sends standard error to holds what the command
                // says there — the rows of a failing `verify` — and one it sends
                // standard output to what the command prints, so the command runs
                // as the line it is, in a process that writes to that file. So does
                // one given an option of its process ([`OF_A_PROCESS`]). One the
                // plan cannot carry out is still named as such.
                //
                // Where the command is the whole line, and its failure the recipe's,
                // the plan can say where its recipe's console output goes instead
                // ([`chain_stdout_file`]).
                let alone = seq.len() == 1 && place == Place::Line;
                let kept = of_a_process
                    || errors_go_to_a_file(&command.redirections)
                    || printed_to.is_some_and(|(file, append)| file != "/dev/null" && (append || !alone));
                if kept && chain.iter().all(|s| s.gaps().is_empty()) {
                    chain = vec![shell_step(sub.to_string())];
                } else if (opens_its_own || steps.iter().any(may_write_a_file)) && !chain.is_empty() {
                    if let Some(input) = super::planner::opening_robot_input(sub, robot_prefix) {
                        open_over(&mut chain, input);
                    }
                }
                steps.extend(chain);
            }
        } else if let Some(op) = FileOp::of_command(&toks, &command.redirections)
            .filter(|op| !(redirected && matches!(op, FileOp::Print { .. }) && has_the_release_as_a_word(sub)))
        {
            // cp/mv/rm/mkdir/touch → a native, declarative file operation.
            steps.push(Step::File(op));
        } else if redirected {
            // A redirection none of owlmake's own steps takes is the shell's to
            // apply, so the command runs as written: `echo hi > $@ 2>/dev/null`,
            // `sort < in.txt > $@`, `jq . in.json > $@`. A text utility that
            // would print and nothing else does work here: MONDO's
            // `tmp/omim-genes.tsv` ends `tail -n +2 $@ > output_file && mv
            // output_file $@`, and the `tail` is what drops the header row.
            steps.push(shell_step(sub.to_string()));
        } else if toks[0] == "owltools" || toks[0].ends_with("/owltools") {
            // `owltools` — served by `owlmake owltools`, so replay the line with
            // the command word substituted. It takes the operations in the order
            // the line gives them and writes the file each `-o` names, in the
            // format its `-f` gives: MONDO's `NORM` merges axiom annotations into
            // `NORM.norm`, which the command after it reads.
            steps.push(shell_step(sub.to_string()));
        } else if toks[0] == "babelon" || toks[0].ends_with("/babelon") {
            steps.push(parse_babelon(&toks, sub));
        } else if toks[0].rsplit('/').next() == Some(crate::cmd::release_runner::NAME) {
            // `ontology-release-runner` — owlmake's own, given the line as it is
            // written. It writes a directory of release files, which the line
            // names (`--outdir`) and the files in it do not.
            steps.push(shell_step(sub.to_string()));
        } else if toks[0] == "jq" || toks[0].ends_with("/jq") {
            steps.push(Step::Jq(toks[1..].to_vec()));
        } else if toks[0] == "dosdp-tools" || toks[0].ends_with("/dosdp-tools") {
            // `dosdp-tools generate` / `prototype` — DOSDP pattern expansion,
            // served by `owlmake dosdp`, so replay the line with the command word
            // substituted. OBA releases both of its outputs:
            // `patterns/definitions.owl` and `patterns/pattern.owl`.
            steps.push(shell_step(sub.to_string()));
        } else if toks[0] == "kgx" || toks[0].ends_with("/kgx") {
            // `kgx transform` — a KGX graph export, served by `owlmake kgx`, so
            // replay the line with the command word substituted.
            steps.push(shell_step(sub.to_string()));
        } else if toks[0] == "sssom-cli" || toks[0].ends_with("/sssom-cli") {
            // `sssom-cli` — a distinct command word from `sssom`, taking the
            // SSSOM/T grammar; replayed through the shell with the bundled
            // `owlmake sssom-cli` substituted for the command word.
            steps.push(shell_step(sub.to_string()));
        } else if toks[0] == "sssom" || toks[0].ends_with("/sssom") || toks[0].starts_with("sssom:") {
            steps.push(Step::Sssom(toks.clone()));
        } else if is_make(&toks[0]) {
            // Recursive make. The plan is the only instruction set at build time,
            // so a recipe that shells out to `make` has to become owlmake building
            // that target: `make IMP=false reports/x.txt -B` → `om make IMP=false
            // reports/x.txt -B`. Exactly the `robot`→om rewrite, for the other tool a
            // recipe can invoke.
            let args = make_args(&toks[1..]);
            steps.push(Step::OwlmakeCli { name: "make".to_string(), args, environment, not_started_in_dry_run: false });
        } else {
            // Any other command is a step, whether or not it leaves a file: the
            // recipe stops where one fails. `test` and `[` do nothing but answer
            // with their exit status, and a stamped component's rule is
            // `test -f $@ || touch $@`, whose `touch` is never reached with the
            // test left out. `cat $<`, `head -1 $<` and `cd $(DIR)` ask whether
            // what they name is there. One that only prints (`true`, `pwd`) runs, and
            // a dry run prints its line.
            //
            // A project's own scripts (uPheno's `python3 upheno_build.py`) are
            // steps too: whether their interpreter is present is a matter of the
            // execution environment, and the plan does not probe the local PATH.
            steps.push(shell_step(sub.to_string()));
        }
    }
    // A line that holds no other command is one its shell runs, as every line is that
    // comes to nothing (`true || touch $@`), and a dry run prints it. A body of an `if`
    // that holds none is empty.
    if steps.is_empty() && place != Place::Branch {
        return vec![shell_step(whole.to_string())];
    }
    if ended.is_empty() {
        return steps;
    }
    let mut lists: Vec<Vec<Step>> = ended.iter().rev().map(|&at| steps.split_off(at)).collect();
    lists.push(steps);
    lists.reverse();
    going_on_past_each(lists)
}

/// The steps of `lists`, the lists of commands a `;` parts: the shell goes on
/// past one that fails, and what the line comes to is the last one's to say. So
/// each but the last is a command the recipe lets fail ([`Step::MayFail`]).
///
/// A download that fails fails its target, whatever comes after it, so the steps
/// of a list up to its last download are not among those that may fail.
fn going_on_past_each(mut lists: Vec<Vec<Step>>) -> Vec<Step> {
    let downloads = |s: &Step| {
        Step::flattened(std::slice::from_ref(s)).any(|s| match s {
            Step::File(FileOp::Fetch { .. }) => true,
            Step::Shell { command, .. } => crate::build::held_fetch::fetches(command),
            _ => false,
        })
    };
    let last = lists.pop().unwrap_or_default();
    let mut out = Vec::new();
    for mut list in lists {
        let may_fail = list.split_off(list.iter().rposition(downloads).map_or(0, |at| at + 1));
        out.extend(list);
        if matches!(may_fail.as_slice(), [Step::MayFail(_)]) || may_fail.iter().all(only_says) {
            out.extend(may_fail);
        } else {
            out.push(Step::MayFail(may_fail.into()));
        }
    }
    out.extend(last);
    out
}

/// The step that runs `command`, which answers for a list that failed
/// ([`Step::OrElse`]): the file operation it is, or the line its shell runs.
pub(crate) fn answering_step(command: &str) -> Step {
    use crate::build::recipe::{has_pipe, has_shell_expansion};
    let op = SimpleCommand::read(command)
        .filter(|_| !has_pipe(command) && !has_shell_expansion(command))
        .and_then(|line| FileOp::of_command(&line.words, &line.redirections));
    match op {
        Some(op) => Step::File(op),
        None => Step::Shell { command: command.to_string(), requires: Vec::new(), not_started_in_dry_run: false },
    }
}

/// Whether the first command of `seq`, the rest of a line, is in a list that a
/// command after an `||` answers for: one that runs where the list fails. The
/// no-ops of `|| true` answer for nothing ([`Step::MayFail`]).
fn answered_for(seq: &[(String, Option<ShellSep>)]) -> bool {
    let or = seq.iter().position(|(_, sep)| !matches!(sep, Some(ShellSep::And)));
    or.is_some_and(|or| {
        matches!(seq[or].1, Some(ShellSep::Or)) && !matches!(seq.get(or + 1), Some((next, _)) if matches!(next.trim(), "true" | ":"))
    })
}

/// Whether a `;` in `seq` stands before a list another command answers for:
/// `A; B || C`. The shell goes on past an `A` that fails, and what the line
/// comes to is `B || C`'s to say, so the line is its shell's, whole.
fn goes_on_to_an_answered_list(seq: &[(String, Option<ShellSep>)]) -> bool {
    let ended = seq.iter().position(|(_, sep)| matches!(sep, Some(ShellSep::Semi)));
    ended.is_some_and(|ended| (ended + 1..seq.len()).any(|at| answered_for(&seq[at..])))
}

/// Whether a recipe line is a shell `if`.
pub(super) fn opens_with_an_if(line: &str) -> bool {
    let line = line.trim().trim_start_matches(['@', '+']).trim();
    line.split_whitespace().next() == Some("if") || line.starts_with("if[")
}

/// Whether a step may write a file a later command of its line reads: any but a
/// message to the console, a folder made and a file removed.
fn may_write_a_file(step: &Step) -> bool {
    !matches!(step, Step::File(FileOp::Mkdir { .. } | FileOp::Remove { .. } | FileOp::Print { dst: None, .. }))
        && !prints_alone(step)
}

/// The optional `true`/`false` value after a flag (`--flag true`); a bare flag takes `default`.
fn bool_arg(it: &mut std::iter::Peekable<std::vec::IntoIter<String>>, default: bool) -> bool {
    match it.peek() {
        Some(v) if !v.starts_with('-') => {
            let v = it.next().unwrap();
            crate::cmd::babelon::boolean(&v).unwrap_or(false)
        }
        _ => default,
    }
}

/// `babelon merge A.tsv B.tsv … [-o OUT]`. Any flag the recipe leaves out takes
/// its default: `--sort-tables` true, the other two false. HPO passes none of
/// them, so its merged table IS sorted.
fn parse_babelon_merge(toks: Vec<String>, sub: &str) -> Step {
    let mut inputs = Vec::new();
    let mut output = None;
    let mut sort_tables = true;
    let mut drop_unknown_columns = false;
    let mut update_translations = false;
    let mut it = toks.into_iter().peekable();
    while let Some(t) = it.next() {
        match t.as_str() {
            "-o" | "--output" => output = it.next(),
            "--sort-tables" => sort_tables = bool_arg(&mut it, true),
            "--drop-unknown-columns" => drop_unknown_columns = bool_arg(&mut it, true),
            "--update-translations" => update_translations = bool_arg(&mut it, true),
            s if s.starts_with('-') => return shell_step(sub.to_string()),
            _ => inputs.push(t),
        }
    }
    match output {
        Some(output) if !inputs.is_empty() => {
            Step::File(crate::build::recipe::FileOp::BabelonMerge {
                inputs,
                output,
                sort_tables,
                drop_unknown_columns,
                update_translations,
            })
        }
        _ => shell_step(sub.to_string()),
    }
}

/// `babelon prepare-translation IN.tsv --oak-adapter … --language-code … --field …`.
fn parse_babelon_prepare(toks: Vec<String>, sub: &str) -> Step {
    let mut input = None;
    let mut oak_adapter = None;
    let mut language_code = None;
    let mut fields = Vec::new();
    let mut term_list = None;
    let mut output = None;
    let mut output_source_changed = None;
    let mut output_not_translated = None;
    let mut include_not_translated = false;
    let mut update_translation_status = true;
    let mut sort_tables = true;
    let mut drop_unknown_columns = false;
    let mut it = toks.into_iter().peekable();
    while let Some(t) = it.next() {
        match t.as_str() {
            "-o" | "--output" => output = it.next(),
            "--oak-adapter" => oak_adapter = it.next(),
            "--language-code" => language_code = it.next(),
            "--field" => {
                if let Some(f) = it.next() {
                    fields.push(f);
                }
            }
            "--term-list" => term_list = it.next(),
            "--output-source-changed" => output_source_changed = it.next(),
            "--output-not-translated" => output_not_translated = it.next(),
            "--include-not-translated" => include_not_translated = bool_arg(&mut it, true),
            "--update-translation-status" => update_translation_status = bool_arg(&mut it, true),
            "--sort-tables" => sort_tables = bool_arg(&mut it, true),
            "--drop-unknown-columns" => drop_unknown_columns = bool_arg(&mut it, true),
            s if s.starts_with('-') => return shell_step(sub.to_string()),
            _ => {
                if input.is_none() {
                    input = Some(t);
                }
            }
        }
    }
    match (oak_adapter, language_code) {
        (Some(oak_adapter), Some(language_code)) => {
            Step::File(crate::build::recipe::FileOp::BabelonPrepare {
                input,
                oak_adapter,
                language_code,
                fields,
                term_list,
                output,
                output_source_changed,
                output_not_translated,
                include_not_translated,
                update_translation_status,
                sort_tables,
                drop_unknown_columns,
            })
        }
        _ => shell_step(sub.to_string()),
    }
}

/// Map a `babelon convert <tsv>` invocation to [`Op::Babelon`], carrying
/// `--output-format` through so execution knows whether to emit OWL annotation
/// axioms or the JSON table. `merge` and `prepare-translation` get their own
/// steps. Any other subcommand stays a shell step, and so does a line with a word
/// its step has no field for, or that prints what it makes: the command reads those
/// itself.
fn parse_babelon(toks: &[String], sub: &str) -> Step {
    // Skip global flags (`-q`/`-v…`) to find the subcommand.
    let mut rest = toks[1..].iter().skip_while(|t| t.starts_with('-'));
    let subcmd = rest.next().map(|s| s.as_str());
    match subcmd {
        Some("merge") => return parse_babelon_merge(rest.cloned().collect(), sub),
        Some("prepare-translation") => {
            return parse_babelon_prepare(rest.cloned().collect(), sub)
        }
        _ => {}
    }
    if subcmd != Some("convert") {
        return shell_step(sub.to_string());
    }
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut format: Option<String> = None;
    while let Some(t) = rest.next() {
        match t.as_str() {
            "-o" | "--output" => output = rest.next().cloned(),
            "-t" | "--output-format" => format = rest.next().cloned(),
            // It drops them unless it is told not to.
            "--drop-unknown-columns" if rest.next().is_some_and(|value| crate::cmd::babelon::boolean(value) == Ok(true)) => {}
            word if !word.starts_with('-') && input.is_none() => input = Some(word.to_string()),
            _ => return shell_step(sub.to_string()),
        }
    }
    match (input, output, format.as_deref()) {
        (Some(input), Some(output), Some("json" | "owl")) => Step::Op(Op::Babelon { input, output: Some(output), format }),
        _ => shell_step(sub.to_string()),
    }
}

/// A leading shell environment assignment token, `NAME=value` where `NAME` is a
/// valid identifier (so a real command word like `x=y` never matches unless it
/// precedes the command — callers only test the leading run).
pub(crate) fn is_env_assignment(t: &str) -> bool {
    match t.split_once('=') {
        Some((name, _)) => {
            !name.is_empty()
                && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

/// Whether `toks` is a chain of ontology commands: a launcher — the expanded
/// `$(ROBOT)`, or a word that names `robot` or `run.sh` — whose first word past
/// its own options is a command. `robot --version`, `robot help merge` and a
/// line whose first word names no command read no ontology and make none. The
/// step's shell runs those, and the command line answers them.
pub(crate) fn is_robot(toks: &[String], robot_prefix: &str) -> bool {
    let prefix_toks: Vec<String> = tokenize(robot_prefix);
    let mut i = if !prefix_toks.is_empty() && toks.starts_with(&prefix_toks) {
        prefix_toks.len()
    } else if toks[0].contains("robot") || toks[0].ends_with("run.sh") {
        1 + toks[1..].iter().take_while(|t| t.rsplit('/').next() == Some("robot")).count()
    } else {
        return false;
    };
    while let Some(option) = toks.get(i).filter(|t| t.starts_with('-')) {
        if matches!(option.as_str(), "--version" | "-V" | "--help" | "-h") {
            return false;
        }
        i += crate::cmd::global_option(&toks[i..]).map_or(1, |(_, _, taken)| taken);
    }
    toks.get(i).is_some_and(|t| is_subcommand_token(t))
}

/// A token that begins a new subcommand in a `robot` command line: either a
/// built-in subcommand or a `prefix:command` plugin invocation (e.g.
/// `uberon:merge-species`).
pub(super) fn is_subcommand_token(t: &str) -> bool {
    SUBCOMMANDS.contains(&t) || is_plugin_cmd(t)
}

/// `prefix:command` where prefix is alphanumeric and command is a lowercase
/// dashed word (distinguishes plugin commands from CURIE option values like
/// `oboInOwl:inSubset` or `RO:0002131`).
fn is_plugin_cmd(t: &str) -> bool {
    match t.split_once(':') {
        Some((p, c)) => {
            !p.is_empty()
                && p.chars().all(|x| x.is_ascii_alphanumeric() || x == '_')
                && c.starts_with(|x: char| x.is_ascii_lowercase())
                && c.chars().all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '-')
        }
        None => false,
    }
}

/// The argument tokens of a `robot` invocation with its launcher stripped — i.e.
/// everything from the first subcommand onward. Used to re-dispatch the chain
/// through the bundled `owlmake` binary, whose own subcommands serve these
/// command lines.
pub(crate) fn robot_subcommand_args(toks: &[String], robot_prefix: &str) -> Vec<String> {
    // Carry the launcher's GLOBAL options through, ahead of the first subcommand,
    // where every command of the chain is given them.
    //
    // They live in two places: inside the launcher itself (MONDO's
    // `ROBOT = robot --catalog $(CATALOG)`) and between the launcher and the first
    // subcommand. `launcher_len` skips everything up to the subcommand, so
    // dropping them turns `robot --catalog catalog-v001.xml merge -i
    // mondo-edit.obo` into `om merge -i mondo-edit.obo` — no catalog, so
    // `resolve_import_closure` falls through to its NETWORK branch and merges the
    // PUBLISHED `merged_import.owl` instead of the repo's committed one. The two
    // differ, so every artefact downstream of the closure — MONDO's
    // `subsets/mondo-rare.*` among them — is built from the wrong imports.
    let prefix_toks = tokenize(robot_prefix);
    let matched = !prefix_toks.is_empty()
        && toks.len() >= prefix_toks.len()
        && toks[..prefix_toks.len()] == prefix_toks[..];
    let mut globals: Vec<String> = Vec::new();
    let mut i = if matched {
        globals.extend(prefix_toks[1..].iter().cloned());
        prefix_toks.len()
    } else {
        // The launcher word itself is not an argument; anything after it and
        // before the subcommand is.
        1.min(toks.len())
    };
    while i < toks.len() && !is_subcommand_token(&toks[i]) {
        globals.push(toks[i].clone());
        i += 1;
    }
    if i >= toks.len() {
        return Vec::new();
    }
    globals.extend(toks[i..].iter().cloned());
    globals
}

/// Index of the first subcommand token (past the `$(ROBOT)` launcher).
fn launcher_len(toks: &[String], robot_prefix: &str) -> usize {
    let prefix_toks = tokenize(robot_prefix);
    let mut i = if !prefix_toks.is_empty() && toks.len() >= prefix_toks.len() && toks[..prefix_toks.len()] == prefix_toks[..] {
        prefix_toks.len()
    } else {
        0
    };
    while i < toks.len() && !is_subcommand_token(&toks[i]) {
        i += 1;
    }
    i
}

/// The catalog the words of a launcher name (`robot --catalog FILE`, or
/// `--catalog=FILE`), the first where they name several.
pub(crate) fn launcher_catalog(launcher: &[String]) -> Option<String> {
    launcher.iter().enumerate().find_map(|(at, word)| match word.strip_prefix("--catalog")? {
        "" => launcher.get(at + 1).cloned(),
        rest => rest.strip_prefix('=').map(str::to_string),
    })
}

/// The prefix options a command line states, as [`Op::Prefixes`] records them.
#[derive(Clone, Default, PartialEq)]
struct PrefixOptions {
    prefixes: Option<String>,
    noprefixes: bool,
    add_prefixes: Vec<String>,
    prefix: Vec<String>,
    add_prefix: Vec<String>,
}

impl PrefixOptions {
    /// Record `option`, with its `value`, when it is one of the prefix options;
    /// whether it was. A ROBOT command's options come by their long names
    /// ([`super::robot_cli`]), and a plugin's as they are written.
    fn take(&mut self, option: &str, value: Option<&str>) -> bool {
        fn push(list: &mut Vec<String>, value: &str) {
            if !list.iter().any(|v| v == value) {
                list.push(value.to_string());
            }
        }
        match (option, value) {
            ("--noprefixes", _) => self.noprefixes = true,
            ("--prefixes" | "-P", Some(v)) => {
                self.prefixes.get_or_insert_with(|| v.to_string());
            }
            ("--add-prefixes", Some(v)) => push(&mut self.add_prefixes, v),
            ("--prefix" | "-p", Some(v)) => push(&mut self.prefix, v),
            ("--add-prefix", Some(v)) => push(&mut self.add_prefix, v),
            _ => return false,
        }
        true
    }

    /// These options with `own` after them, as a command given both reads them:
    /// the first `--prefixes` file, and every binding of each.
    fn then(&self, own: &PrefixOptions) -> PrefixOptions {
        let mut out = self.clone();
        if out.prefixes.is_none() {
            out.prefixes = own.prefixes.clone();
        }
        out.noprefixes |= own.noprefixes;
        for (list, more) in [
            (&mut out.add_prefixes, &own.add_prefixes),
            (&mut out.prefix, &own.prefix),
            (&mut out.add_prefix, &own.add_prefix),
        ] {
            for v in more {
                if !list.contains(v) {
                    list.push(v.clone());
                }
            }
        }
        out
    }

    /// These options as a command line gives them.
    fn args(&self) -> Vec<String> {
        let given = |option: &str, value: &String| [option.to_string(), value.clone()];
        let mut out: Vec<String> = self.prefixes.iter().flat_map(|v| given("--prefixes", v)).collect();
        out.extend(self.noprefixes.then(|| "--noprefixes".to_string()));
        for (option, values) in
            [("--add-prefixes", &self.add_prefixes), ("--prefix", &self.prefix), ("--add-prefix", &self.add_prefix)]
        {
            out.extend(values.iter().flat_map(|v| given(option, v)));
        }
        out
    }

    fn step(&self) -> Step {
        Step::Op(Op::Prefixes {
            prefixes: self.prefixes.clone(),
            noprefixes: self.noprefixes,
            add_prefixes: self.add_prefixes.clone(),
            prefix: self.prefix.clone(),
            add_prefix: self.add_prefix.clone(),
        })
    }
}

/// The options that say how the command they are given to reads and writes its
/// files, and hold for that command alone: whether it takes what an RDF document
/// states wrongly, what format its input is in, and whether an XML document it
/// writes names its namespaces as entities. A pipeline's steps have no place for
/// them, so a line that gives one runs as the line it is, in a process of its own.
const OF_A_PROCESS: [&str; 3] = ["--strict", "--input-format", "--xml-entities"];

/// The steps of the chain of commands `toks`, and whether it runs as the line it is: it
/// has an option [`OF_A_PROCESS`] that the plan does not state, or opens an IRI by no
/// catalog. `--strict` and `--xml-entities` in `$(ROBOT)` are the plan's own
/// ([`crate::plan::Plan::strict`]).
fn parse_robot_chain(toks: &[String], robot_prefix: &str) -> (Vec<Step>, bool) {
    // Skip the launcher prefix: drop tokens until the first subcommand…
    let mut i = launcher_len(toks, robot_prefix);
    let mut steps = Vec::new();
    let launcher = tokenize(robot_prefix);
    let given_ahead = if toks.starts_with(&launcher) { &toks[launcher.len().min(i)..i] } else { &toks[..i] };
    let options_ahead = |words: &[String]| -> Vec<&'static str> {
        let mut found = Vec::new();
        let mut k = 0;
        while k < words.len() {
            let option = crate::cmd::global_option(&words[k..]);
            found.extend(option.map(|(name, ..)| if name == "-x" { "--xml-entities" } else { name }));
            k += option.map_or(1, |(_, _, taken)| taken);
        }
        found
    };
    let (of_the_plan, of_each_command): (Vec<&str>, Vec<&str>) =
        options_ahead(&launcher).into_iter().partition(|name| *name != "--input-format");
    let mut of_a_process = !of_each_command.is_empty()
        || options_ahead(given_ahead).iter().any(|name| OF_A_PROCESS.contains(name) && !of_the_plan.contains(name));
    // …but not its PREFIX OPTIONS. What is stated before any subcommand is given
    // to every command of the chain, and each command reads its CURIEs with those
    // and its own ([`Op::Prefixes`]): CL's `components/hra_subset.owl` is
    // `robot --add-prefix "obo: …" annotate …` and declares `xmlns:obo`, and a
    // repository that uses its context runs every command as
    // `robot --add-prefixes config/context.json …`.
    // An option given there by its short name is read by each command as one of
    // its own, ahead of the ones that follow its name: `-p` is `--prefix` to
    // `annotate` and `--preserve-structure` to `remove`.
    let mut chain = PrefixOptions::default();
    let mut by_short_name: Vec<String> = Vec::new();
    for (words, on_the_line) in [(tokenize(robot_prefix).as_slice(), false), (&toks[..i], true)] {
        let mut k = 0;
        while k < words.len() {
            let Some((option, value, taken)) = crate::cmd::global_option(&words[k..]) else {
                k += 1;
                continue;
            };
            k += taken;
            if !crate::cmd::COMMON_SHORT_NAMES.iter().any(|(short, _)| *short == option) {
                chain.take(option, value);
            } else if on_the_line {
                by_short_name.push(option.to_string());
                by_short_name.extend(value.map(str::to_string));
            }
        }
    }
    // A catalog named before any command is the one every command of the chain
    // opens its documents by, whatever a command names itself. The one `$(ROBOT)`
    // names is the plan's own, which a step has no need to say; a line that names
    // none opens a file by the catalog in the folder of that file.
    let ahead = launcher_catalog(&toks[..i]);
    let plans_own = launcher_catalog(&tokenize(robot_prefix));
    let unnamed = plans_own.as_ref().map(|_| super::planner::CONVENTIONAL_CATALOG.to_string());
    let opened_by = |own: Option<String>, opens: Option<&str>| {
        ahead
            .clone()
            .or(own)
            .or_else(|| match opens.and_then(catalog_beside) {
                Some(_) => Some(CATALOG_BESIDE_EACH.to_string()),
                None => unnamed.clone(),
            })
            .filter(|file| plans_own.as_ref() != Some(file))
    };
    // The catalog of the document the chain works on, where that is not the plan's, and
    // the file it is in.
    let mut chain_catalog: Option<String> = None;
    let mut chain_opened: Option<String> = None;
    // The options the model's context is made of as the next command starts.
    let mut in_force = PrefixOptions::default();
    // Whether an input has been named yet: the chain's first is the input of
    // the rule ([`super::planner::first_robot_input`]).
    let mut input_named = false;
    // A command named by the rest of a token the previous command read part of.
    let mut pending: Option<String> = None;
    // Whether the command is the chain's first, which has an ontology only
    // when it names an input.
    let mut first_command = true;
    // Whether the command before it made the folder of a dataset, and so handed nothing on.
    let mut after_a_dataset = false;
    // Whether a command so far has handed on an ontology, which is then the one
    // every later command works on.
    let mut handed_on = false;
    while i < toks.len() || pending.is_some() {
        let name = match pending.take() {
            Some(name) => name,
            None => {
                i += 1;
                toks[i - 1].clone()
            }
        };
        // Gather this subcommand's option tokens up to the next subcommand. A
        // ROBOT command reads its own as ROBOT reads them, and runs only when
        // what follows names the next command.
        let mut opts: Vec<(String, Vec<String>)> = Vec::new();
        let mut makes_a_dataset = false;
        if let Some(options) = super::robot_cli::command(&name) {
            let given: Vec<String> = by_short_name.iter().chain(&toks[i..]).cloned().collect();
            let parsed = match super::robot_cli::parse(&options, &given) {
                Ok(parsed) => parsed,
                Err(message) => {
                    steps.push(Step::Refused { message });
                    return (steps, of_a_process);
                }
            };
            i += parsed.consumed.saturating_sub(by_short_name.len());
            opts = parsed.options;
            // The chain's first command has no ontology but the one it names:
            // the rule's prerequisites and the line before it are not its input.
            let given = |key: &str| opts.iter().any(|(k, _)| k == key);
            let names_input = given("--input") || given("--input-iri");
            // A `query` of a folder's dataset opens what the folder holds.
            let of_a_folder = name == "query" && given("--tdb-directory") && !given("--update");
            // A `kgcl:apply` that makes a new ontology opens none.
            let creates = name == "kgcl:apply" && given("--create");
            if first_command && !names_input && super::robot_cli::needs_an_ontology(&name, &options) {
                if !given("--inputs") && !of_a_folder && !creates {
                    let wanted = if matches!(name.as_str(), "merge" | "unmerge") { "at least one" } else { "an" };
                    steps.push(Step::Refused {
                        message: format!("{name}: MISSING INPUT ERROR {wanted} --input is required"),
                    });
                    return (steps, of_a_process);
                }
                // Which file the chain opens is known when the command reads its
                // pattern: the chain starts from no ontology.
                let own = opts.iter().find(|(k, _)| k == "--catalog").and_then(|(_, v)| v.first().cloned());
                steps.push(Step::Boundary { input: None, catalog: opened_by(own, None) });
            }
            // A `query` that makes a dataset's folder and nothing else hands nothing on: the
            // command after it opens a document of its own, as a chain's first does.
            let creates = |(k, v): &(String, Vec<String>)| {
                k == "--create-tdb" && v.first().is_some_and(|v| crate::cmd::read_bool("create-tdb", v).is_ok_and(|on| on))
            };
            makes_a_dataset = name == "query" && !handed_on && !given("--update") && opts.iter().any(creates);
            // A command that is handed an ontology takes no `--input`, and does not
            // read an `--input-iri`; `merge` and `unmerge` read each as one more.
            if handed_on && !matches!(name.as_str(), "merge" | "unmerge") {
                if given("--input") {
                    steps.push(Step::Refused { message: crate::cmd::CHAINED_INPUT.to_string() });
                    return (steps, of_a_process);
                }
                opts.retain(|(option, _)| option != "--input-iri");
                // The ontology a `diff` is handed is its left side, and what the line
                // names for one is not read.
                if name == "diff" {
                    opts.retain(|(option, _)| !matches!(option.as_str(), "--left" | "--left-iri" | "--left-catalog"));
                }
            }
            handed_on |= options.long("input").is_some() && !makes_a_dataset;
            let next = parsed.next.clone().or_else(|| toks.get(i).cloned());
            if let Some(next) = next.filter(|n| !is_subcommand_token(n)) {
                steps.push(Step::Refused { message: format!("UNKNOWN ARG ERROR unknown command or option: {next}") });
                return (steps, of_a_process);
            }
            pending = parsed.next;
        } else {
            handed_on = true;
            let mut words = by_short_name.iter().peekable();
            while let Some(option) = words.next() {
                opts.push((option.clone(), words.next_if(|v| !v.starts_with('-')).cloned().into_iter().collect()));
            }
        }
        while super::robot_cli::command(&name).is_none() && i < toks.len() && !is_subcommand_token(&toks[i]) {
            let tok = toks[i].clone();
            i += 1;
            // A token that is no option and no option's value is one more thing
            // the command is given, which its step has to read.
            let arity = if tok.starts_with('-') { option_arity(&tok, toks.get(i)) } else { 0 };
            let vals: Vec<String> = toks[i..(i + arity).min(toks.len())].to_vec();
            i += vals.len();
            opts.push((tok, vals));
        }
        let (mut step, read) = map_subcommand(&name, &opts);
        if let Step::Refused { .. } = step {
            steps.push(step);
            return (steps, of_a_process);
        }
        // A catalog is what the documents the command opens find their imports by.
        // The chain's first command opens what the chain works on, and the step
        // that opens it says by which catalog; a command that opens nothing reads
        // the option and does nothing with it.
        let named = |keys: [&str; 2]| {
            opts.iter().find(|(k, _)| keys.contains(&k.as_str())).and_then(|(_, v)| v.first().cloned())
        };
        let opens = named(["--input", "-i"]).or_else(|| named(["--input-iri", "-I"]));
        let is_op = matches!(step, Step::Op(_) | Step::Partial { .. });
        let opens_nothing = opens.is_none() && !opts.iter().any(|(k, _)| k == "--inputs");
        let own = named(["--catalog", "--catalog"]);
        // An IRI is found by the catalog the line names, and where it names none it is
        // fetched, and so is what its document imports: the plan's catalog and the one
        // beside a file are for a line that names the first and an input that is a file.
        // Such a line runs as it is written.
        of_a_process |= ahead.is_none() && own.is_none() && named(["--input-iri", "-I"]).is_some();
        // A command that names no catalog finds the imports of each file by the one beside
        // that file. `merge` and `unmerge` say so themselves of the files they open.
        let files = || {
            let given = opts.iter().filter(|(k, _)| matches!(k.as_str(), "--input" | "-i" | "--inputs"));
            given.filter_map(|(_, v)| v.first()).map(String::as_str)
        };
        let beside_each = ahead.is_none() && own.is_none() && files().any(|file| catalog_beside(file).is_some());
        // Which of the files a listing names is the first is known when the command runs,
        // and there may be none: the command opens it, and no step before it.
        let named_file = opens.clone().filter(|file| !beside_each || !crate::plan::listing::holds_stand_in(file));
        let own_document = opened_by(own.clone(), named_file.as_deref());
        if first_command {
            chain_catalog = own_document.clone();
            chain_opened = named_file.clone();
            // The document that is opened ahead of all others is the rule's input, which a step
            // names where it has a catalog of its own.
            if let Some(input) = named_file.as_ref().filter(|_| chain_catalog.is_some() || after_a_dataset) {
                steps.push(Step::Boundary { input: Some(input.clone()), catalog: chain_catalog.clone() });
            }
            input_named &= !after_a_dataset;
        }
        // A later one that opens documents says by which catalog itself, where that is
        // another than the chain's.
        let mut catalog_is_read = is_op && (ahead.is_some() || first_command || opens_nothing);
        if let Step::Op(Op::Merge { catalog, .. } | Op::Unmerge { catalog, .. }) = &mut step {
            if !first_command && own_document != chain_catalog {
                let plans_own = || plans_own.clone().unwrap_or_else(|| super::planner::CONVENTIONAL_CATALOG.to_string());
                *catalog = Some(own_document.clone().unwrap_or_else(plans_own));
            }
            // The step that opens the chain says so of a file that is alone.
            if beside_each && (!first_command || named_file.is_none() || files().count() > 1) {
                *catalog = Some(CATALOG_BESIDE_EACH.to_string());
            }
            catalog_is_read = true;
        }
        // A command run from its own command line reads its document again, so that
        // line names the catalog it is read by. A `diff` that opens the chain names
        // two documents instead, and its line stands as it is.
        if let Step::OwlmakeCli { args, .. } = &mut step {
            // The ontology of the chain is in no file of the folder it was opened in: the
            // command is told of the catalog there.
            let chains = match chain_catalog.as_deref() {
                Some(CATALOG_BESIDE_EACH) => chain_opened.as_deref().and_then(catalog_beside),
                other => other.map(str::to_string),
            };
            let catalog = if opens.is_some() { &own_document } else { &chains };
            if *catalog != own && !(first_command && opens.is_none()) {
                while let Some(at) = args.iter().position(|a| a == "--catalog") {
                    args.drain(at..(at + 2).min(args.len()));
                }
                args.extend(catalog.iter().flat_map(|file| ["--catalog".to_string(), file.clone()]));
            }
        }
        // The options the command is given that the plan cannot carry out.
        let mut unread: Vec<String> = Vec::new();
        // What a `template` that writes and then merges merges into: whether it
        // takes the imports out, its input, and the catalog that finds them.
        let mut merged_after: Option<(bool, Option<String>, Option<String>)> = None;
        if let Step::Op(Op::Template { merge, collapse_import_closure, .. }) = &mut step {
            let given = |key: &str| opts.iter().any(|(k, _)| k == key);
            // A merge goes into the chain's ontology, which the chain's first
            // command has only when it names an input.
            if *merge && first_command && !given("--input") && !given("--input-iri") {
                let switch = if given("--merge-after") { "--merge-after" } else { "--merge-before" };
                steps.push(Step::Refused { message: format!("template: {switch} has no input ontology to merge into") });
                return (steps, of_a_process);
            }
            // One that names no input finds no ontology's labels: it starts from
            // none, whatever the recipe has at hand.
            if first_command && !given("--input") && !given("--input-iri") {
                steps.push(Step::Boundary { input: None, catalog: opened_by(None, None) });
            }
            // `--merge-after` writes the generated axioms alone where `-o` says,
            // and goes on with the merge. The command that opens the chain writes
            // them first, and then opens its input again and merges, which fails
            // where the input cannot be read. One that works on what a command
            // before it left has nothing to open again: ending the chain, what it
            // writes is what the chain yields and the merge goes nowhere, and part
            // way through no step does both.
            if given("--merge-after") {
                if let Some((_, out)) = opts.iter().find(|(k, _)| k == "--output") {
                    if first_command {
                        merged_after = Some((*collapse_import_closure, opens.clone(), chain_catalog.clone()));
                        *merge = false;
                        *collapse_import_closure = false;
                    } else if pending.is_none() && i >= toks.len() {
                        *merge = false;
                        *collapse_import_closure = false;
                    } else {
                        unread.push("--merge-after".to_string());
                        unread.push(std::iter::once("--output".to_string()).chain(out.iter().cloned()).collect::<Vec<_>>().join(" "));
                    }
                }
            }
        }
        // `unmerge` takes its inputs in this order: every `--input`, then every
        // `--input-iri`, then the files the first `--inputs` pattern names. When it
        // opens the chain, the first of them is the ontology the chain opens with,
        // and every other one is subtracted from it. Later in the chain, every one
        // is subtracted from the chain's ontology. Each subtraction is a step of its
        // own, and that of a pattern's files one.
        let mut subtractions: Vec<Step> = Vec::new();
        if let Step::Op(Op::Unmerge { second_input, matching, catalog }) = &mut step {
            // Each says what is so of its own files: one of the ontology's folder has the
            // catalog there, which is said where the chain opened by another.
            let stated = catalog.take();
            let by = |file: &str| match stated.as_deref() == Some(CATALOG_BESIDE_EACH) && catalog_beside(file).is_none() {
                true => chain_catalog.as_ref().map(|_| super::planner::CONVENTIONAL_CATALOG.to_string()),
                false => stated.clone(),
            };
            let of = |second_input: Option<String>, matching: Option<String>| {
                let catalog = second_input.as_deref().or(matching.as_deref()).and_then(&by);
                Step::Op(Op::Unmerge { second_input, matching, catalog })
            };
            let named = |keys: &[&str]| -> Vec<String> {
                opts.iter().filter(|(k, _)| keys.contains(&k.as_str())).filter_map(|(_, v)| v.first().cloned()).collect()
            };
            let mut inputs = named(&["--input", "-i"]);
            inputs.extend(named(&["--input-iri", "-I"]));
            let mut subtracted = inputs.into_iter().skip(usize::from(first_command));
            let pattern = named(&["--inputs"]).into_iter().next();
            *second_input = subtracted.next();
            *catalog = second_input.as_deref().or(pattern.as_deref()).and_then(&by);
            subtractions.extend(subtracted.map(|input| of(Some(input), None)));
            match second_input {
                None => *matching = pattern,
                Some(_) => subtractions.extend(pattern.map(|pattern| of(None, Some(pattern)))),
            }
        }
        (first_command, after_a_dataset) = (makes_a_dataset, makes_a_dataset);
        // A command reads its CURIEs with the chain's prefix options and its own,
        // and the command after it with the chain's alone. One run from its own
        // command line has its own there, and is given the chain's ahead of them. An
        // ontology it hands on is read from the file it writes, with no option in force.
        if let Step::OwlmakeCli { args, .. } = &mut step {
            args.splice(0..0, chain.args());
            if !crate::build::is_terminal_command(&name, args) {
                in_force = PrefixOptions::default();
            }
        } else {
            let mut own = PrefixOptions::default();
            for (option, values) in &opts {
                own.take(option, values.first().map(String::as_str));
            }
            let wanted = chain.then(&own);
            if wanted != in_force {
                steps.push(wanted.step());
                in_force = wanted;
            }
        }
        // `-O`/`--output-iri`, `--ontology-iri` and `-V`/`--version-iri` name the
        // IRIs of the ontology a command writes. A step that has them reads its own
        // (`annotate`, `extract`, `filter` and `repair`); one the step does not read,
        // as `template … --ontology-iri …`, is recorded as the `annotate` it is
        // equivalent to, after the step. On `verify`, `-O` is `--output-dir` and
        // names no IRI.
        let o_is_output_dir = name == "verify";
        let sets_iri = |option: &str| {
            !o_is_output_dir && matches!(option, "--output-iri" | "-O" | "--ontology-iri" | "--version-iri" | "-V")
        };
        // `convert` models its own `--output`, and a command run from its own
        // command line is given its `--output` and writes it, a report or a
        // table that is no ontology; every other command's `-o` is a process
        // boundary (see below).
        let models_own_output = matches!(step, Step::Op(Op::Convert { .. }) | Step::OwlmakeCli { .. })
            && !super::robot_cli::is_of_a_plugin(&name);
        // An option the command is given that neither its step nor the chain
        // reads is something the plan cannot do: it refuses the step by name.
        for ((option, values), read) in opts.iter().zip(&read) {
            let input = matches!(option.as_str(), "--input" | "-i" | "--input-iri" | "-I");
            let read_by_chain = PrefixOptions::default().take(option, values.first().map(String::as_str))
                || matches!(
                    option.as_str(),
                    "--output" | "-o" | "--verbose" | "-v" | "--very-verbose" | "-vv" | "--very-very-verbose" | "-vvv"
                )
                || (input && !input_named)
                || (option == "--catalog" && catalog_is_read)
                || OF_A_PROCESS.contains(&option.as_str())
                || sets_iri(option);
            of_a_process |= OF_A_PROCESS.contains(&option.as_str()) && !of_the_plan.contains(&option.as_str());
            input_named |= input;
            if !read && !read_by_chain {
                unread.push(std::iter::once(option.clone()).chain(values.iter().cloned()).collect::<Vec<_>>().join(" "));
            }
        }
        if !unread.is_empty() {
            steps.push(Step::UnsupportedOptions { command: name.clone(), options: unread });
        }
        let generated = merged_after.is_some().then(|| step.clone());
        let at = steps.len();
        steps.push(step);
        steps.extend(subtractions);
        let unread_value = |keys: &[&str]| -> Option<String> {
            opts.iter()
                .zip(&read)
                .find(|((k, _), read)| !**read && sets_iri(k) && keys.contains(&k.as_str()))
                .and_then(|((_, v), _)| v.first().cloned())
        };
        let (ontology_iri, version_iri) = (
            unread_value(&["--output-iri", "-O"]).or_else(|| unread_value(&["--ontology-iri"])),
            unread_value(&["--version-iri", "-V"]),
        );
        // Under a merge the generated axioms take no IRI.
        if (ontology_iri.is_some() || version_iri.is_some()) && merged_after.is_none() {
            steps.push(Step::Op(Op::Annotate(AnnotateSpec { ontology_iri, version_iri, ..Default::default() })));
        }
        // Each `-o` writes a file where the command stands, and the chain goes on
        // with the model. (The rule's final `-o $@` is dropped by the caller —
        // the pipeline's closing write already is that write.) A `query` that updates
        // nothing writes its results alone, and one that updates writes the ontology in
        // the format `--format` names, whatever its file is called.
        let updates = match &steps[at] {
            Step::Op(Op::Query { updates, .. }) => Some(!updates.is_empty()),
            _ => None,
        };
        if !models_own_output && updates != Some(false) {
            let format = opts
                .iter()
                .find(|(option, _)| updates.is_some() && (option == "--format" || option == "-f"))
                .and_then(|(_, values)| values.first());
            for (_, values) in opts.iter().filter(|(option, _)| option == "--output" || option == "-o") {
                steps.extend(values.first().map(|path| {
                    Step::Op(match format {
                        Some(_) => Op::Convert {
                            format: format.cloned(),
                            clean_obo: None,
                            output: Some(path.clone()),
                            check: None,
                        },
                        None => Op::Write { path: path.clone() },
                    })
                }));
            }
        }
        if let (Some((collapses, input, catalog)), Some(mut merges)) = (merged_after, generated) {
            if let Step::Op(Op::Template { merge, collapse_import_closure, .. }) = &mut merges {
                (*merge, *collapse_import_closure) = (true, collapses);
            }
            steps.push(Step::Boundary { input, catalog });
            if in_force != PrefixOptions::default() {
                steps.push(in_force.step());
            }
            steps.push(merges);
        }
    }
    (steps, of_a_process)
}

/// Have the commands `chain` open over `input`, unless its first says what it
/// opens.
fn open_over(chain: &mut Vec<Step>, input: String) {
    if !matches!(chain.first(), Some(Step::Boundary { .. })) {
        chain.insert(0, Step::Boundary { input: Some(input), catalog: None });
    }
}

/// How many values option `opt` of a command ROBOT does not have takes — a
/// plugin's, whose options only the plugin knows: one, the token after it,
/// unless that is another option or names a command. `-O` always takes one.
fn option_arity(opt: &str, next: Option<&String>) -> usize {
    match opt {
        "-O" => 1,
        "--remove-annotations" | "--noprefixes" => 0,
        // Do NOT treat a plugin-shaped CURIE here — `--term rdfs:label`,
        // `--term SO:0000704`, `--prefix "oio: …"` — as a boundary; those are
        // values. (Plugin commands only start a segment, which the delimiter in
        // `parse_robot_chain` still recognises via `is_subcommand_token`.)
        _ => match next {
            Some(n) if !n.starts_with('-') && !SUBCOMMANDS.contains(&n.as_str()) => 1,
            _ => 0,
        },
    }
}

/// The step a command's options map to, and which of `opts` the mapping read.
fn map_subcommand(name: &str, opts: &[(String, Vec<String>)]) -> (Step, Vec<bool>) {
    let read = std::cell::RefCell::new(vec![false; opts.len()]);
    // The values of every occurrence of the options `keys` names, in recipe
    // order, each marked as read.
    let take = |keys: &[&str]| -> Vec<&Vec<String>> {
        let mut out = Vec::new();
        for (i, (k, v)) in opts.iter().enumerate() {
            if keys.contains(&k.as_str()) {
                read.borrow_mut()[i] = true;
                out.push(v);
            }
        }
        out
    };
    let has = |key: &str| !take(&[key]).is_empty();
    let val = |key: &str| -> Option<String> { take(&[key]).first().and_then(|v| v.first().cloned()) };
    // An option spelt long or short: its first value in recipe order, as the
    // command reads one value, and every value in recipe order.
    let val2 = |a: &str, b: &str| -> Option<String> { take(&[a, b]).first().and_then(|v| v.first().cloned()) };
    let all = |key: &str| -> Vec<String> { take(&[key]).into_iter().filter_map(|v| v.first().cloned()).collect() };
    let boolv = |key: &str| -> Option<bool> { val(key).map(|s| s == "true") };
    // The message of the first thing the command cannot be run with: a switch
    // it reads that is neither `true` nor `false`, on which it fails, or what
    // a step has no way to state.
    let refusal: std::cell::RefCell<Option<String>> = std::cell::RefCell::new(None);
    // Switch `long`, read where the command reads it: its value, `None` when
    // it is not given or is refused. The step reads it when `used`, and one it
    // does not use is read all the same when it asks for `default`, which is
    // what the step does without it.
    let switch = |long: &str, used: bool, default: bool| -> Option<bool> {
        let value = opts.iter().find(|(k, _)| k == long).and_then(|(_, v)| v.first().cloned())?;
        match crate::cmd::read_bool(long.trim_start_matches('-'), &value) {
            Ok(on) => {
                if used || on == default {
                    take(&[long]);
                }
                Some(on)
            }
            Err(message) => {
                refusal.borrow_mut().get_or_insert(message);
                None
            }
        }
    };
    // A switch the command reads as on for `true` or `yes` in any case and
    // off for anything else, as [`switch`] reads it otherwise.
    let lenient = |long: &str, used: bool, default: bool| -> Option<bool> {
        let value = opts.iter().find(|(k, _)| k == long).and_then(|(_, v)| v.first().cloned())?;
        let on = crate::cmd::option_is_true(&value);
        if used || on == default {
            take(&[long]);
        }
        Some(on)
    };
    // Every option token of this invocation, flattened back to argv order, for the
    // `OwlmakeCli` steps that are executed by re-invoking the owlmake binary.
    let argv = || -> Vec<String> {
        read.borrow_mut().fill(true);
        opts.iter()
            .flat_map(|(k, v)| std::iter::once(k.clone()).chain(v.iter().cloned()))
            .collect()
    };
    let all2 = |a: &str, b: &str| -> Vec<String> {
        take(&[a, b]).into_iter().filter_map(|v| v.first().cloned()).collect()
    };
    // The options `remove` and `filter` share.
    let selection = || SelectionSpec {
        terms: all2("--term", "-t"),
        term_files: all2("--term-file", "-T"),
        include_terms: all2("--include-term", "-n"),
        include_term_files: all2("--include-terms", "-N"),
        exclude_terms: all2("--exclude-term", "-e"),
        exclude_term_files: all2("--exclude-terms", "-E"),
        selects: all2("--select", "-s"),
        axioms: all2("--axioms", "-a"),
        base_iri: all("--base-iri"),
        // Each switch as the recipe gives it: the step reads it where the
        // command does, which for all but `--allow-punning` is only once
        // something is selected.
        trim: val2("--trim", "-r").map(|s| Switch::parse(&s)),
        signature: val2("--signature", "-S").map(|s| Switch::parse(&s)),
        preserve_structure: val2("--preserve-structure", "-p").map(|s| Switch::parse(&s)),
        allow_punning: val("--allow-punning").map(|s| Switch::parse(&s)),
        drop_axiom_annotations: all2("--drop-axiom-annotations", "-d"),
        ontology_iri: (name == "filter").then(|| val2("--ontology-iri", "-O")).flatten(),
    };

    // These run from their own command lines and hand on the ontology they make, so an
    // `--output` is one more write of it where the command stands.
    if super::robot_cli::is_of_a_plugin(name) {
        let mut args = argv();
        while let Some(at) = args.iter().position(|arg| arg == "--output") {
            args.drain(at..(at + 2).min(args.len()));
        }
        let step = Step::OwlmakeCli { name: name.to_string(), args, environment: Vec::new(), not_started_in_dry_run: false };
        return (step, read.into_inner());
    }

    // `odk:` is a plugin namespace a recipe can spell; owlmake serves those
    // commands itself, so strip the prefix and treat e.g. `odk:normalize` as
    // `normalize`. (Other plugin prefixes — `flybase:`, … — are handled below.)
    let name = name.strip_prefix("odk:").unwrap_or(name);

    // A `prefix:command` plugin invocation → route the bare command to the
    // matching generic built-in (un-prefixed). Unknown plugin commands remain
    // uncovered.
    if let Some((_, bare)) = name.split_once(':') {
        let step = match bare {
            // uPheno chains this between `merge` and `remove` on the way to
            // `mirror/merged.owl`, so it threads the model rather than running as
            // its own command.
            "extract-upheno-relations" => Step::Op(Op::ExtractUphenoRelations {
                relations: all2("--relation", "-r"),
                terms: all2("--term", "-t"),
                term_files: all2("--term-file", "-T"),
                roots: all2("--root-phenotype", "-p"),
                root_files: all2("--root-phenotype-file", "-P"),
            }),
            "merge-equivalent-sets" => Step::Op(Op::MergeEquivalentSets {
                iri_priority: all2("-s", "--iri-priority"),
                label_priority: all2("-l", "--label-priority"),
                comment_priority: all2("-c", "--comment-priority"),
                definition_priority: all2("-d", "--definition-priority"),
                preserve: all2("-p", "--preserve"),
                reasoner: val2("--reasoner", "-r"),
            }),
            "merge-species" => Step::Op(Op::MergeSpecies {
                batch_file: val2("--batch-file", "-b"),
                extended: has("--extended-translation") || has("-x"),
                gca_translate: has("--translate-gcas") || has("-g"),
                gca_delete: has("--remove-gcas") || has("-G"),
                remove_declarations: has("--remove-declarations") || has("-d"),
                taxon: val2("--taxon", "-t"),
                suffix: val2("--suffix", "-s"),
                properties: all2("--property", "-p"),
                included: all2("--include-property", "-q"),
            }),
            "rewrite-def" => Step::Op(Op::RewriteDef(RewriteDefSpec {
                sub: has("--sub-definitions") || has("-s"),
                dot: has("--dot-definitions") || has("-d"),
                null_definitions: has("--null-definitions") || has("-D"),
                no_ids: has("--no-ids"),
                include_obsolete: has("--include-obsolete"),
                filter_prefix: val2("--filter-prefix", "-f"),
                add_annotation: all("--add-annotation"),
                add_annotation_iri: all("--add-annotation-iri"),
            })),
            "create-species-subset" => {
                Step::OwlmakeCli { name: name.to_string(), args: argv(), environment: Vec::new(), not_started_in_dry_run: false }
            }
            // `kgcl:mint` is a pipeline op rather than a CLI re-invocation: EFO's
            // `allocate-definitive-ids` chains it into `convert`, so it has to
            // thread the model on.
            "mint" => Step::Op(Op::Mint {
                temp_id_prefix: val("--temp-id-prefix").unwrap_or_else(|| crate::cmd::mint::TEMPORARY.to_string()),
                minted_id_prefix: val("--minted-id-prefix"),
                min_id: val("--min-id"),
                max_id: val("--max-id"),
                pad_width: val("--pad-width"),
                id_range_name: val("--id-range-name"),
                id_ranges: val("--id-range-file").into_iter().collect(),
                minted_from_property: val("--minted-from-property"),
                keep_deprecated: has("--keep-deprecated"),
            }),
            // owlmake has these as CLI commands but not as pipeline ops, so they
            // run from the recipe's command line. OBA releases
            // `reports/oba.owl-obo-report.tsv`, built by `robot report`; EFO's QC
            // and release-diff targets are eight `robot diff` invocations. Each
            // entry is a claim that the command reads its own inputs and writes
            // its own output — a command that THREADS a model (`mint`) must be a
            // real op instead, or the chain it sits in loses the model.
            name if TERMINAL_COMMANDS.contains(&name) => {
                Step::OwlmakeCli { name: name.to_string(), args: argv(), environment: Vec::new(), not_started_in_dry_run: false }
            }
            _ => Step::UnsupportedSubcommand(name.to_string()),
        };
        return (step, read.into_inner());
    }

    let step = match name {
        "normalize" => {
            // `--all` asks for the three that a switch of its own does not turn off.
            let every = has("--all") | has("-a");
            Step::Op(Op::Normalize {
                base_iris: all("--base-iri"),
                merge_axioms: switch("--merge-axioms", true, false).unwrap_or(every),
                subset_decls: switch("--subset-decls", true, false).unwrap_or(every),
                synonym_decls: switch("--synonym-decls", true, false).unwrap_or(every),
                add_source: switch("--add-source", true, false).unwrap_or(false),
            })
        }
        // It reads the ontology it is given and hands on another, which the commands
        // after it work on.
        "extract-orcids" => Step::OwlmakeCli { name: name.to_string(), args: argv(), environment: Vec::new(), not_started_in_dry_run: false },
        "merge-equivalent-sets" => Step::Op(Op::MergeEquivalentSets {
            iri_priority: all2("-s", "--iri-priority"),
            label_priority: all2("-l", "--label-priority"),
            comment_priority: all2("-c", "--comment-priority"),
            definition_priority: all2("-d", "--definition-priority"),
            preserve: all2("-p", "--preserve"),
            reasoner: val2("--reasoner", "-r"),
        }),
        "template" => {
            let templates = all2("--template", "-t");
            // Only the first is read.
            let external_template = all("--external-template").into_iter().next();
            let (before, after) = (has("--merge-before"), has("--merge-after"));
            let merge = before || after;
            let force = lenient("--force", true, false).unwrap_or(false);
            // A merge's input keeps its own IRIs: the ones the command names are
            // read and set nothing. `--include-annotations` adds the ontology
            // annotations of the generated axioms' ontology, which has none.
            if merge {
                take(&["--ontology-iri", "--version-iri"]);
            }
            switch("--include-annotations", true, false);
            let collapse_import_closure = switch("--collapse-import-closure", true, false).unwrap_or(false) && merge;
            let ancestors = has("--ancestors");
            let errors = val("--errors");
            if before && after {
                Step::Refused { message: "MERGE ERROR merge-before and merge-after cannot be combined".into() }
            } else {
                Step::Op(Op::Template { templates, external_template, merge, collapse_import_closure, ancestors, force, errors })
            }
        }
        "rename" => Step::Op(Op::Rename {
            mappings: val2("--mappings", "-m"),
            mapping: take(&["--mapping"])
                .into_iter()
                .filter_map(|v| match v.as_slice() {
                    [old, new] => Some((old.clone(), new.clone())),
                    _ => None,
                })
                .collect(),
            prefix_mappings: val2("--prefix-mappings", "-r"),
            allow_missing: switch("--allow-missing-entities", true, false).unwrap_or(false),
            allow_duplicates: switch("--allow-duplicates", true, false).unwrap_or(false),
        }),
        "extract" => {
            let method = val2("--method", "-m").unwrap_or_else(|| "BOT".into());
            // MIREOT neither trims nor annotates its module as a locality
            // module's options do: given, they are read and set nothing.
            let mireot = method.eq_ignore_ascii_case("MIREOT");
            if mireot {
                take(&["--annotate-with-source", "--sources", "--imports"]);
            }
            Step::Op(Op::Extract {
                method,
                terms: all2("--term", "-t"),
                term_files: all2("--term-file", "-T"),
                copy_ontology_annotations: switch("--copy-ontology-annotations", true, false).unwrap_or(false),
                individuals: val("--individuals"),
                branch_from_terms: all("--branch-from-term"),
                branch_from_term_files: all("--branch-from-terms"),
                lower_terms: all("--lower-term"),
                lower_term_files: all("--lower-terms"),
                upper_terms: all("--upper-term"),
                upper_term_files: all("--upper-terms"),
                intermediates: val("--intermediates"),
                // Read as ROBOT reads it: `true` or `yes`, in any case.
                force: val2("--force", "-f").is_some_and(|v| crate::cmd::option_is_true(&v)),
                exclude_imports: !mireot && val("--imports").is_some_and(|v| v.eq_ignore_ascii_case("exclude")),
                annotate_with_source: !mireot && lenient("--annotate-with-source", true, false).unwrap_or(false),
                sources: val("--sources").filter(|_| !mireot),
                output_iri: val2("--output-iri", "-O"),
            })
        }
        "collapse" => Step::Op(Op::Collapse {
            precious: {
                let mut v = all2("-r", "--precious");
                v.extend(all("--term"));
                v
            },
            precious_files: {
                let mut v = all2("-R", "--precious-terms");
                v.extend(all("--term-file"));
                v
            },
            threshold: val2("--threshold", "-t"),
        }),
        "expand" => Step::Op(Op::Expand {
            expand_terms: all2("--expand-term", "-t"),
            expand_term_files: all2("--expand-term-file", "-T"),
            no_expand_terms: all2("--no-expand-term", "-n"),
            no_expand_term_files: all2("--no-expand-term-file", "-N"),
            create_new_ontology: val("--create-new-ontology").map(|v| crate::cmd::expand::is_on(&v)),
            annotate_expansion_axioms: val("--annotate-expansion-axioms").map(|v| crate::cmd::expand::is_on(&v)),
        }),
        // ODK `odk:subset` (the `odk:` prefix is stripped above).
        // Two modes. UBERON's fourteen `*-minimal` subsets are QUERY mode —
        // `odk:subset -i $< -r whelk -a true --query "BFO:0000050 some UBERON:…"
        // --query UBERON:… -o $@` — and recording only `--subset` left them with
        // an empty selector, so each built from nothing and reported success.
        "subset" => Step::Op(Op::Subset {
            subset: val2("--subset", "-s").unwrap_or_default(),
            queries: all2("--query", "-q"),
            terms: all2("--term", "-t"),
            term_files: all2("--term-file", "-T"),
            reasoner: val2("--reasoner", "-r"),
            ancestors: val2("--ancestors", "-a").map(|s| s == "true"),
            fill_gaps: val2("--fill-gaps", "-f").map(|s| s == "true"),
        }),
        // `-I/--input-iri` is an input like any other, so it belongs in the same
        // list — the plan then NAMES the IRI the build reads. Dropping it left
        // `robot merge -I <url> convert -o tmp/omim.owl` as a bare `op: merge`
        // with no inputs: an inert step that wrote a 658-byte empty ontology, and
        // MONDO's OMIM-gene QC check then grepped `mondo-edit.obo` for the one
        // word its empty report left behind.
        //
        // `--inputs` names the files a pattern matches when the command runs, so
        // the plan states the pattern. The first one given is the one read.
        "merge" => Step::Op(Op::Merge {
            inputs: all2("--input", "-i")
                .into_iter()
                .chain(all2("--input-iri", "-I"))
                .collect(),
            inputs_matching: val("--inputs").into_iter().collect(),
            collapse_import_closure: switch("--collapse-import-closure", true, true),
            include_annotations: switch("--include-annotations", true, false) == Some(true),
            annotate_derived_from: switch("--annotate-derived-from", true, false) == Some(true),
            annotate_defined_by: switch("--annotate-defined-by", true, false) == Some(true),
            catalog: None,
        }),
        // Every `--input` and `--input-iri` is read, and the first `--inputs`. Which of
        // them are subtracted, and by which catalog they are read, depends on where the command stands in its chain, so
        // `parse_robot_chain` names them on the step.
        "unmerge" => {
            take(&["--input", "-i", "--input-iri", "-I", "--inputs"]);
            Step::Op(Op::Unmerge { second_input: None, matching: None, catalog: None })
        }
        "reason" => Step::Op(Op::Reason {
            reasoner: val2("--reasoner", "-r"),
            equivalent_classes_allowed: val2("--equivalent-classes-allowed", "-e"),
            exclude_tautologies: val2("--exclude-tautologies", "-t"),
            annotate_inferred_axioms: lenient("--annotate-inferred-axioms", true, false),
            allow_incoherent: boolv("--allow-incoherent"),
            exclude_external_entities: lenient("--exclude-external-entities", true, false),
            exclude_owl_thing: lenient("--exclude-owl-thing", true, false),
            remove_redundant_subclass_axioms: lenient("--remove-redundant-subclass-axioms", true, false),
            create_new_ontology: lenient("--create-new-ontology", true, false),
            create_new_ontology_with_annotations: lenient("--create-new-ontology-with-annotations", true, false),
            exclude_duplicate_axioms: {
                lenient("--preserve-annotated-axioms", false, false);
                lenient("--exclude-duplicate-axioms", true, false)
            },
            include_indirect: lenient("--include-indirect", true, false),
            dump_unsatisfiable: val2("--dump-unsatisfiable", "-D"),
            // The generators are one value, a list, and the first one given is read.
            axiom_generators: val2("--axiom-generators", "-A").into_iter().collect(),
            properties: all("--properties"),
        }),
        "relax" => Step::Op(Op::Relax {
            include_subclass_of: {
                switch("--enforce-obo-format", false, false);
                switch("--exclude-named-classes", false, true);
                switch("--include-subclass-of", true, false).unwrap_or(false)
            },
        }),
        "reduce" => {
            let on = |long: &str, short: &str| val2(long, short).is_some_and(|v| crate::cmd::option_is_true(&v));
            Step::Op(Op::Reduce {
                reasoner: val2("--reasoner", "-r"),
                include_subproperties: val2("--include-subproperties", "-s").map(|v| crate::cmd::option_is_true(&v)),
                preserve_annotated_axioms: on("--preserve-annotated-axioms", "-p"),
                named_classes_only: on("--named-classes-only", "-c"),
            })
        }
        "materialize" => Step::Op(Op::Materialize {
            reasoner: {
                // ROBOT's materialize takes these and reads neither.
                take(&["--annotate-inferred-axioms", "-a", "--remove-redundant-subclass-axioms", "-s"]);
                val2("--reasoner", "-r")
            },
            create_new_ontology: lenient("--create-new-ontology", true, false),
            properties: { let mut p = all("--term"); p.extend(all("-t")); p },
            term_files: { let mut f = all("--term-file"); f.extend(all("-T")); f },
        }),
        "remove" => remove_step(selection()),
        // `-O`/`--ontology-iri` is recorded as the `annotate` that follows (below).
        "filter" => filter_step(selection()),
        "annotate" => {
            // The values of every occurrence of an option, spelt long or short, in
            // recipe order.
            let values = |long: &str, short: &str| -> Vec<&Vec<String>> { take(&[long, short]) };
            let pairs = |long: &str, short: &str| -> Vec<(String, String)> {
                values(long, short)
                    .into_iter()
                    .filter_map(|v| match v.as_slice() {
                        [p, x] => Some((p.clone(), x.clone())),
                        _ => None,
                    })
                    .collect()
            };
            let triples = |long: &str, short: &str| -> Vec<(String, String, String)> {
                values(long, short)
                    .into_iter()
                    .filter_map(|v| match v.as_slice() {
                        [p, x, y] => Some((p.clone(), x.clone(), y.clone())),
                        _ => None,
                    })
                    .collect()
            };
            let remove_annotations = !take(&["--remove-annotations", "-R"]).is_empty();
            let interpolate = switch("--interpolate", true, false).unwrap_or(false);
            let annotate_derived_from = switch("--annotate-derived-from", true, false).unwrap_or(false);
            let annotate_defined_by = switch("--annotate-defined-by", true, false).unwrap_or(false);
            Step::Op(Op::Annotate(AnnotateSpec {
                ontology_iri: val2("--ontology-iri", "-O"),
                version_iri: val2("--version-iri", "-V"),
                annotations: pairs("--annotation", "-a"),
                link_annotations: pairs("--link-annotation", "-k"),
                language_annotations: triples("--language-annotation", "-l"),
                typed_annotations: triples("--typed-annotation", "-t"),
                axiom_annotations: values("--axiom-annotation", "-x").into_iter().flatten().cloned().collect(),
                annotation_files: all2("--annotation-file", "-A"),
                remove_annotations,
                interpolate,
                annotate_defined_by,
                annotate_derived_from,
            }))
        }
        "convert" if all2("--output", "-o").len() > 1 => {
            Step::Refused { message: "OUTPUT ERROR only one output file is allowed".into() }
        }
        "convert" => match val2("--output", "-o") {
            None => Step::Refused { message: crate::cmd::convert::NO_OUTPUT.into() },
            output => Step::Op(Op::Convert {
                format: val2("--format", "-f"),
                clean_obo: val("--clean-obo"),
                output,
                check: switch("--check", true, true),
            }),
        },
        "query" => 'query: {
            let pairs = |keys: &[&str]| -> Vec<(String, String)> {
                take(keys)
                    .into_iter()
                    .filter_map(|v| if v.len() >= 2 { Some((v[0].clone(), v[1].clone())) } else { None })
                    .collect()
            };
            // `--queries Q…` names no output: each query's result goes to
            // `<--output-dir>/<query basename>.<format>`. With the format given
            // that is the file the NEXT step reads — MONDO's
            // `tmp/mondo-tags-sparql.ttl` runs five tag queries into `tmp/` and
            // then merges the five `.ttl`s — so it is named here and recorded as
            // an ordinary (query, output) pair, which any form of query runs as.
            // With none, the form of the query gives it: that is what the query
            // file holds when the step runs, and the plan names the query and the
            // folder. So it does where the folder's whole name is known only when the
            // step runs: an empty one is the current folder, and has no `/` after it.
            let format = val2("--format", "-f");
            let output_dir = val2("--output-dir", "-O");
            let listed: Vec<String> = take(&["--queries", "-Q"]).into_iter().flatten().cloned().collect();
            let (named, queries): (Vec<(String, String)>, Vec<String>) = match &format {
                Some(format) if !output_dir.as_deref().is_some_and(super::makefile::may_be_empty) => {
                    let result = |q: &String| crate::plan::step::query_result(q, output_dir.as_deref(), format);
                    (listed.iter().map(|q| (q.clone(), result(q))).collect(), Vec::new())
                }
                _ => (Vec::new(), listed),
            };
            // The switches as the command reads them: with an update,
            // `--temporary-file` alone; otherwise `--create-tdb`, then unless
            // that is on `--tdb`, then `--keep-tdb-mappings` on disk (`--tdb` or
            // a `--tdb-directory`) or `--use-graphs` in memory. A switch it does
            // not read is left alone, whatever it says. `tdb` records any
            // on-disk dataset, which is of the document as it stands
            // (see `Op::Query::tdb`).
            let given = |key: &str| opts.iter().any(|(k, _)| k == key);
            let ignored = |keys: &[&str]| {
                take(keys);
            };
            if given("--update") {
                // No query is run beside an update, whose ontology is all that is made.
                ignored(&["--create-tdb", "--tdb", "--tdb-directory", "--keep-tdb-mappings", "--use-graphs"]);
                ignored(&["--query", "-q", "--select", "-s", "--construct", "-c"]);
                let tdb = switch("--temporary-file", true, false) == Some(true);
                break 'query Step::Op(Op::Query {
                    updates: all2("--update", "-u"),
                    selects: Vec::new(),
                    constructs: Vec::new(),
                    queries: Vec::new(),
                    output_dir: None,
                    format: None,
                    use_graphs: false,
                    tdb,
                });
            }
            let creates = switch("--create-tdb", true, false) == Some(true);
            if refusal.borrow().is_none() && (creates || given("--tdb-directory")) {
                // The folder of a dataset is the command's own to make, to read and to
                // remove.
                break 'query Step::OwlmakeCli { name: name.to_string(), args: argv(), environment: Vec::new(), not_started_in_dry_run: false };
            }
            let (use_graphs, tdb) = if switch("--tdb", true, false) == Some(true) {
                switch("--keep-tdb-mappings", false, false);
                ignored(&["--use-graphs", "--temporary-file"]);
                (false, true)
            } else {
                ignored(&["--keep-tdb-mappings", "--temporary-file"]);
                (switch("--use-graphs", true, false) == Some(true), false)
            };
            Step::Op(Op::Query {
                updates: all2("--update", "-u"),
                selects: {
                    let mut v = pairs(&["--query", "-q", "--select", "-s"]);
                    v.extend(named);
                    v
                },
                constructs: pairs(&["--construct", "-c"]),
                output_dir: output_dir.filter(|_| !queries.is_empty()),
                queries,
                format,
                use_graphs,
                tdb,
            })
        }
        "repair" => {
            let repairs = crate::cmd::repair::RepairOptions::from_switches(
                switch("--invalid-references", true, false),
                switch("--merge-axiom-annotations", true, false),
            );
            Step::Op(Op::Repair {
                invalid_references: repairs.invalid_references,
                merge_axiom_annotations: repairs.merge_axiom_annotations,
                annotation_properties: all2("--annotation-property", "-a"),
                annotation_properties_file: val2("--annotation-properties-file", "-A"),
                output_iri: val2("--output-iri", "-O"),
            })
        }
        // …and the same set on the non-chained path.
        // Terminal commands: each reads its own inputs and writes a non-ontology
        // output (a report, a table, a prefix map, a mirror directory), leaving
        // the ontology untouched — so dispatching a fresh `om` subcommand IS the
        // operation, and no model has to thread through.
        name if TERMINAL_COMMANDS.contains(&name) => {
            Step::OwlmakeCli { name: name.to_string(), args: argv(), environment: Vec::new(), not_started_in_dry_run: false }
        }
        other => Step::UnsupportedSubcommand(other.to_string()),
    };
    if let Some(message) = refusal.into_inner() {
        return (Step::Refused { message }, read.into_inner());
    }
    (step, read.into_inner())
}

/// The shell operator that separates two commands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ShellSep {
    /// `;` — always run the next command.
    Semi,
    /// `&&` — run the next command only if the previous one succeeded.
    And,
    /// `||` — run the next command only if the previous one failed.
    Or,
}

/// Split a recipe line into commands plus the operator that *follows* each
/// (`None` for the last). Honours `;`, `&&` and `||` outside quotes, so callers
/// can reproduce shell short-circuiting (`cmd || true`, `a && b`).
///
/// A compound command — `if … fi`, `for`/`while`/`until … done`, `case … esac` —
/// is one command of the line, wherever it stands in it: the separators inside
/// it are its own. MONDO's QC document is written by `echo … > $@ && for file in
/// …/*.sparql ; do … ; done && echo … >> $@`, three commands of which the loop
/// is the second.
pub(crate) fn split_shell_seq(s: &str) -> Vec<(String, Option<ShellSep>)> {
    split_shell_line(s, &[ShellGroup::If, ShellGroup::Loop, ShellGroup::Case])
}

/// A construct whose separators belong to it rather than to the line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ShellGroup {
    /// `( … )`, a subshell or the `$( … )` of a substitution.
    Paren,
    /// `{ … ; }`.
    Brace,
    /// `if … fi`.
    If,
    /// `for`/`while`/`until … done`.
    Loop,
    /// `case … esac`.
    Case,
}

/// Where the text after `bytes[i]` starts when a shell reads what opens there as no
/// more than text: quoted text, a command in backquotes, a `${…}`, or a backslash
/// with the character it escapes. A separator in it separates nothing. Any other
/// character stands for itself, and the end of the line ends what is never closed.
pub(crate) fn past_quoted(bytes: &[u8], i: usize) -> usize {
    match bytes[i] {
        b'"' | b'\'' | b'`' | b'\\' => past_character(bytes, i).min(bytes.len()),
        b'$' if bytes.get(i + 1) == Some(&b'{') => past_character(bytes, i),
        _ => i + 1,
    }
}

/// Split a line at its top-level `;`, `&&` and `||`, keeping `( … )` and
/// `{ … ; }` groups whole, and the compound commands `whole` names. Each command
/// inside another compound is a part of its own, with the reserved words that frame
/// it attached to its neighbours: what [`shares_shell_state`] reads, since every one
/// of those commands runs in the same shell.
fn split_shell_line(s: &str, whole: &[ShellGroup]) -> Vec<(String, Option<ShellSep>)> {
    let bytes = s.as_bytes();
    let mut parts: Vec<(String, Option<ShellSep>)> = Vec::new();
    let mut start = 0;
    let mut i = 0;
    // The groups and compound commands open at `i`, innermost last. A separator
    // inside one belongs to it, not to the recipe, and splitting there hands `sh`
    // an unterminated construct. A profile check is exactly this shape —
    // `robot validate-profile … || { cat $@ && exit 1; }` — and cutting it at the
    // `&&` runs `{ cat reports/…` on its own: `syntax error: unexpected end of file`,
    // exit 2, a FAILED check on both HPO and OBA even though the validation itself
    // passed and wrote its report.
    let mut open: Vec<ShellGroup> = Vec::new();
    // Whether a word starting here is in command position, where the shell reads
    // a reserved word as one: at the start of the line, after an operator, or
    // after a reserved word that leads into a command (`then`, `do`, …). `done`
    // as an argument (`echo done`) closes nothing.
    let mut at_command = true;
    // The word being read: where it starts and whether that is command position.
    let mut word: Option<(usize, bool)> = None;
    // A closing word ends only the construct innermost at that point, so a
    // reserved word the scan did not take as an opener cannot end another.
    let close = |open: &mut Vec<ShellGroup>, group: ShellGroup| {
        if open.last() == Some(&group) {
            open.pop();
        }
    };
    while i < bytes.len() {
        let b = bytes[i];
        let delimits = matches!(
            b,
            b' ' | b'\t' | b'\n' | b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>'
        );
        if !delimits {
            if word.is_none() {
                word = Some((i, at_command));
            }
            i = past_quoted(bytes, i);
            continue;
        }
        if let Some((from, command)) = word.take() {
            at_command = command
                && match &s[from..i] {
                    // A `{` opens a group only when it stands as its own word;
                    // `${VAR}` and brace expansion do not.
                    "{" if matches!(b, b' ' | b'\t' | b'\n') => {
                        open.push(ShellGroup::Brace);
                        true
                    }
                    "}" => {
                        close(&mut open, ShellGroup::Brace);
                        true
                    }
                    "if" if whole.contains(&ShellGroup::If) => {
                        open.push(ShellGroup::If);
                        true
                    }
                    "while" | "until" if whole.contains(&ShellGroup::Loop) => {
                        open.push(ShellGroup::Loop);
                        true
                    }
                    // The name and word list that follow are not commands.
                    "for" if whole.contains(&ShellGroup::Loop) => {
                        open.push(ShellGroup::Loop);
                        false
                    }
                    "case" if whole.contains(&ShellGroup::Case) => {
                        open.push(ShellGroup::Case);
                        false
                    }
                    "fi" => {
                        close(&mut open, ShellGroup::If);
                        true
                    }
                    "done" => {
                        close(&mut open, ShellGroup::Loop);
                        true
                    }
                    "esac" => {
                        close(&mut open, ShellGroup::Case);
                        true
                    }
                    "if" | "while" | "until" | "then" | "do" | "else" | "elif" | "!" | "time" => {
                        true
                    }
                    _ => false,
                };
        }
        let sep = match b {
            b'(' => {
                open.push(ShellGroup::Paren);
                at_command = true;
                None
            }
            b')' => {
                if open.last() == Some(&ShellGroup::Paren) {
                    open.pop();
                    at_command = false;
                } else {
                    // The `)` that ends a `case` pattern: its commands follow.
                    at_command = open.last() == Some(&ShellGroup::Case);
                }
                None
            }
            b'&' if bytes.get(i + 1) == Some(&b'&') => Some(ShellSep::And),
            b'|' if bytes.get(i + 1) == Some(&b'|') => Some(ShellSep::Or),
            b';' => Some(ShellSep::Semi),
            b'&' | b'|' | b'\n' => {
                at_command = true;
                None
            }
            b'<' | b'>' => {
                at_command = false;
                None
            }
            _ => None,
        };
        if let Some(sep) = sep {
            at_command = true;
            let len = if matches!(sep, ShellSep::Semi) { 1 } else { 2 };
            if open.is_empty() {
                parts.push((s[start..i].to_string(), Some(sep)));
                start = i + len;
            }
            i += len;
            continue;
        }
        i += 1;
    }
    parts.push((s[start..].to_string(), None));
    parts
}

/// Whether a line has to run as ONE shell, as make runs every recipe line,
/// rather than part by part.
///
/// Its parts share the shell they run in. A part that `exit`s ends that shell, so
/// nothing after it runs: HPO's `grep '^ERROR' hp_report && exit -1 || echo "No
/// errors"` must die with 255 when the grep matches, where the `exit -1` taken as
/// an ordinary failing part would hand control to the `||`. A part that changes
/// the shell's state — `cd`, an assignment, `export`, `set`, `umask`, a function
/// definition — changes what every part after it sees, and a part that reads
/// `$?` or `$!` reads what the part before it left. A job started with `&` is the
/// shell's to wait for.
pub(crate) fn shares_shell_state(line: &str) -> bool {
    let line = line.trim().trim_start_matches(['@', '+', '-']);
    let parts = split_shell_line(line, &[]);
    if parts.iter().any(|(p, _)| {
        let p = p.trim().trim_start_matches(['@', '+', '-']).trim();
        p == "exit" || p.starts_with("exit ")
    }) {
        return true;
    }
    let scan = ShellScan::of(line);
    // An `exit` in a group ends the shell as well, and with it what a `;` after
    // the group would go on to: `a || { b; exit 1; }; c`.
    let lists = split_shell_seq(line);
    let ended = lists.iter().rposition(|(_, sep)| matches!(sep, Some(ShellSep::Semi)));
    let exits = |(list, _): &(String, Option<ShellSep>)| ShellScan::of(list).commands.iter().any(|c| c == "exit");
    scan.background
        || ended.is_some_and(|at| {
            lists[at + 1..].iter().any(|(rest, _)| !rest.trim().is_empty()) && lists[..=at].iter().any(exits)
        })
        || parts.len() > 1
            && (scan.reads_status
                || scan.defines_function
                || scan.assigns
                || scan.commands.iter().any(|c| STATEFUL_BUILTINS.contains(&c.as_str())))
}

/// The makes a line that a shell runs starts, as the line gives them.
pub(crate) fn makes_in(line: &str) -> Vec<String> {
    let makes = programs_of(line).into_iter().filter(|(program, _)| is_make(program));
    makes.map(|(_, args)| args.join(" ")).collect()
}

/// Another build that a make may be started for: the directory it runs in, from the one its
/// line stands in, and the files its words name as holding the build (`-f sub.mk`).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct MakeStarted {
    pub folder: PathBuf,
    pub files: Vec<PathBuf>,
}

impl MakeStarted {
    /// The one that a make given `words` is for, where they say it by its names.
    pub(crate) fn of(words: &[String]) -> Option<MakeStarted> {
        let words = make_args(words);
        let mut files = Vec::new();
        for (at, word) in words.iter().enumerate() {
            if word == "-f" {
                files.push(PathBuf::from(named_folder(words.get(at + 1)?)?));
            }
        }
        let names_a_folder = words.iter().any(|word| word.starts_with("-C") || word.starts_with("--directory"));
        let folder = match names_a_folder {
            true => folder_named(&words)?,
            false => PathBuf::new(),
        };
        Some(MakeStarted { folder, files })
    }
}

/// The directory a make's own words have it run in, where they name one: `sub`, for
/// `make -C sub all`.
fn folder_named(words: &[String]) -> Option<PathBuf> {
    let mut words = words.iter();
    let mut at: Option<PathBuf> = None;
    while let Some(word) = words.next() {
        let named = match word.strip_prefix("--directory=").or_else(|| word.strip_prefix("-C")) {
            Some("") => words.next().map(String::as_str),
            None if word == "--directory" => words.next().map(String::as_str),
            named => named,
        };
        let Some(named) = named else { continue };
        at = Some(at.unwrap_or_default().join(named_folder(named)?));
    }
    at
}

/// `word`, which names a directory or a file, where it is its name and nothing the shell or
/// a run has yet to put in.
fn named_folder(word: &str) -> Option<&str> {
    let word = word.trim_end_matches(')');
    (!word.is_empty() && word != "-" && !word.contains(['$', '`', '{', '*', '?', '~'])).then_some(word)
}

/// The builds that the makes `line` starts are for, where a shell runs it and it says them by
/// their names, each with the words of the make: that of `sub`, for `cd sub && make all`.
pub(crate) fn makes_started(line: &str) -> Vec<(MakeStarted, Vec<String>)> {
    let mut at = Some(PathBuf::new());
    let mut out = Vec::new();
    for (program, words) in programs_of(line) {
        if program == "cd" {
            let to = words.iter().find(|word| !word.starts_with('-') || *word == "-");
            at = to.and_then(|to| Some(at.take()?.join(named_folder(to)?)));
        } else if is_make(&program) {
            let named = at.as_ref().zip(MakeStarted::of(&words));
            out.extend(named.map(|(at, named)| (MakeStarted { folder: at.join(named.folder), ..named }, words)));
        }
    }
    out
}

/// The programs a command line runs, each by the word that names it, with the words
/// it is given: past the reserved words and the assignments ahead of it, and not
/// those of a substitution, which stands in a word.
pub(crate) fn programs_of(line: &str) -> Vec<(String, Vec<String>)> {
    let assigned = |words: &[String]| words.iter().take_while(|t| is_env_assignment(t)).count();
    let mut out = Vec::new();
    for command in split_commands(line) {
        let words = SimpleCommand::read_loosely(&command).words;
        let leads = |w: &&String| {
            matches!(w.trim_start_matches(['@', '+', '(', '{']), "" | "!" | "if" | "then" | "else" | "elif" | "while" | "until" | "do" | "time" | "}" | ")")
        };
        let words: Vec<String> = words[assigned(&words)..].iter().skip_while(leads).cloned().collect();
        let Some((program, given)) = words.split_first() else { continue };
        let program = program.trim_start_matches(['@', '+', '(', '{']).trim_end_matches(')');
        if matches!(program, "fi" | "done" | "esac" | "for") {
            continue;
        }
        out.push((program.to_string(), given.to_vec()));
    }
    out
}

/// What a scan of a shell line finds at its command positions.
#[derive(Default)]
struct ShellScan {
    /// The command word of each simple command, unquoted, after the
    /// assignments and redirections before it and the reserved words that lead
    /// into it.
    commands: Vec<String>,
    /// A simple command that is nothing but assignments, which set variables
    /// of the shell itself.
    assigns: bool,
    /// A function definition, `name () …`.
    defines_function: bool,
    /// A `$?` or `$!` outside single quotes.
    reads_status: bool,
    /// A command run in the background with `&`.
    background: bool,
}

impl ShellScan {
    fn of(line: &str) -> ShellScan {
        let mut scan = ShellScan::default();
        // The line as words and operators, quotes removed from the words.
        enum Tok {
            Word(String),
            Op(&'static str),
        }
        let mut toks: Vec<Tok> = Vec::new();
        let chars: Vec<char> = line.chars().collect();
        let mut word = String::new();
        let mut in_word = false;
        let mut i = 0;
        // The text of a `$(…)`, `${…}` or backquoted substitution, read whole.
        let substitution = |i: &mut usize, open: char, close: char, word: &mut String| {
            let mut depth = 0;
            while *i < chars.len() {
                let c = chars[*i];
                word.push(c);
                *i += 1;
                if c == open {
                    depth += 1;
                } else if c == close {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
        };
        while i < chars.len() {
            let c = chars[i];
            match c {
                '\\' => {
                    if let Some(&n) = chars.get(i + 1) {
                        word.push(n);
                    }
                    in_word = true;
                    i += 2;
                }
                '\'' => {
                    i += 1;
                    while i < chars.len() && chars[i] != '\'' {
                        word.push(chars[i]);
                        i += 1;
                    }
                    in_word = true;
                    i += 1;
                }
                '"' => {
                    i += 1;
                    while i < chars.len() && chars[i] != '"' {
                        if chars[i] == '\\' && i + 1 < chars.len() {
                            i += 1;
                        } else if chars[i] == '$' && matches!(chars.get(i + 1), Some('?' | '!')) {
                            scan.reads_status = true;
                        }
                        word.push(chars[i]);
                        i += 1;
                    }
                    in_word = true;
                    i += 1;
                }
                '`' => {
                    substitution(&mut i, '`', '`', &mut word);
                    in_word = true;
                }
                '$' if matches!(chars.get(i + 1), Some('(')) => {
                    word.push('$');
                    i += 1;
                    substitution(&mut i, '(', ')', &mut word);
                    in_word = true;
                }
                '$' if matches!(chars.get(i + 1), Some('{')) => {
                    word.push('$');
                    i += 1;
                    substitution(&mut i, '{', '}', &mut word);
                    in_word = true;
                }
                '$' if matches!(chars.get(i + 1), Some('?' | '!')) => {
                    scan.reads_status = true;
                    word.push(c);
                    in_word = true;
                    i += 1;
                }
                ' ' | '\t' | '\n' | ';' | '&' | '|' | '(' | ')' | '<' | '>' => {
                    // A redirection with a descriptor is one word: `2>&1`, `2>/dev/null`.
                    // A `&` before a `>` ends the command before it, which runs in
                    // the background: `sh` reads `cmd &> file` as `cmd &` and `> file`.
                    let redirect = matches!(c, '<' | '>')
                        || c == '&' && matches!(i.checked_sub(1).map(|p| chars[p]), Some('<' | '>'));
                    if redirect {
                        // `cmd>out`: the redirection starts a word of its own.
                        if in_word && !word.chars().all(|c| c.is_ascii_digit() || c == '<' || c == '>' || c == '&') {
                            toks.push(Tok::Word(std::mem::take(&mut word)));
                        }
                        word.push(c);
                        in_word = true;
                        i += 1;
                        continue;
                    }
                    if in_word {
                        toks.push(Tok::Word(std::mem::take(&mut word)));
                        in_word = false;
                    }
                    let next = chars.get(i + 1).copied();
                    let (op, len): (&'static str, usize) = match (c, next) {
                        (' ' | '\t', _) => ("", 1),
                        ('&', Some('&')) => ("&&", 2),
                        ('|', Some('|')) => ("||", 2),
                        (';', Some(';')) => (";;", 2),
                        ('&', _) => ("&", 1),
                        ('|', _) => ("|", 1),
                        (';', _) => (";", 1),
                        ('\n', _) => ("\n", 1),
                        ('(', _) => ("(", 1),
                        _ => (")", 1),
                    };
                    if !op.is_empty() {
                        toks.push(Tok::Op(op));
                    }
                    i += len;
                }
                _ => {
                    word.push(c);
                    in_word = true;
                    i += 1;
                }
            }
        }
        if in_word {
            toks.push(Tok::Word(word));
        }

        // Walk the commands: at a command position, step over assignments,
        // redirections and the reserved words that lead into a command.
        let is_redirection = |w: &str| {
            let w = w.trim_start_matches(|c: char| c.is_ascii_digit());
            w.starts_with('<') || w.starts_with('>')
        };
        let mut at_command = true;
        let mut only_assignments = false;
        let mut skip_target = false;
        let mut last_command: Option<usize> = None;
        for (n, tok) in toks.iter().enumerate() {
            match tok {
                Tok::Op(op) => {
                    if only_assignments {
                        scan.assigns = true;
                    }
                    if *op == "&" {
                        scan.background = true;
                    }
                    // `name ( )`: a function definition.
                    if *op == "("
                        && last_command == Some(n.wrapping_sub(1))
                        && matches!(toks.get(n + 1), Some(Tok::Op(")")))
                    {
                        scan.defines_function = true;
                    }
                    at_command = true;
                    only_assignments = false;
                    skip_target = false;
                }
                Tok::Word(w) => {
                    if skip_target {
                        skip_target = false;
                        continue;
                    }
                    if is_redirection(w) {
                        // A bare operator takes the next word as its target.
                        skip_target = w.trim_start_matches(|c: char| c.is_ascii_digit())
                            .trim_start_matches(['<', '>', '&', '|'])
                            .is_empty();
                        continue;
                    }
                    if !at_command {
                        continue;
                    }
                    if is_env_assignment(w) {
                        only_assignments = true;
                        continue;
                    }
                    if matches!(
                        w.as_str(),
                        "!" | "{" | "}" | "if" | "then" | "else" | "elif" | "while" | "until"
                            | "do" | "time" | "command" | "builtin"
                    ) {
                        continue;
                    }
                    scan.commands.push(w.clone());
                    last_command = Some(n);
                    at_command = false;
                    only_assignments = false;
                }
            }
        }
        if only_assignments {
            scan.assigns = true;
        }
        scan
    }
}

/// Whether a command begins with a shell control-flow head we keep intact
/// (`for`/`while`/`until`/`case`/`{`). `if` is handled separately (decomposed).
fn is_shell_block(cmd: &str) -> bool {
    let first = cmd.split_whitespace().next().unwrap_or("");
    matches!(first, "for" | "while" | "until" | "case" | "{")
}

/// Whether a command is a compound command or a `{ … }` group: a shell block, or
/// an `if`.
fn is_compound_command(cmd: &str) -> bool {
    is_shell_block(cmd) || cmd.split_whitespace().next() == Some("if")
}

/// The statements of an `if … fi`: its line split at each `;` that is no part of a
/// group, a loop or a `case` in it, with the `&&`, `||` and pipes of each statement
/// left there. An `if` inside it is split too.
fn split_semicolons(s: &str) -> Vec<String> {
    let mut statements = vec![String::new()];
    for (part, sep) in split_shell_line(s, &[ShellGroup::Loop, ShellGroup::Case]) {
        let statement = statements.last_mut().expect("one is there from the start");
        statement.push_str(&part);
        match sep {
            Some(ShellSep::Semi) => statements.push(String::new()),
            Some(ShellSep::And) => statement.push_str("&&"),
            Some(ShellSep::Or) => statement.push_str("||"),
            None => {}
        }
    }
    statements.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

/// One token of a segmented shell `if` block.
enum IfTok {
    If,
    Then,
    Else,
    Fi,
    Stmt(String),
}

/// Decompose a shell `if … then … [else …] fi` line into a structured
/// [`Step::Branch`], recursing into the bodies (so nested `if`s and the ordinary
/// statements inside each branch are parsed by [`parse_command`] as usual).
/// Returns `None` if the block isn't a well-formed `if … fi`.
fn parse_shell_if(block: &str, robot_prefix: &str) -> Option<Step> {
    let mut toks = Vec::new();
    for seg in split_semicolons(block) {
        // Peel a leading keyword off the segment; the remainder (if any) is the
        // condition test (after `if`) or the first body statement (after `then`).
        let (kw, rest): (Option<IfTok>, &str) = if seg == "fi" {
            (Some(IfTok::Fi), "")
        } else if let Some(r) = seg
            .strip_prefix("else ")
            .or_else(|| (seg == "else").then_some(""))
        {
            // make's line-continuation join leaves ODK's
            // `…; then \` / `echo A ; else \` / `echo B ; fi` as the single
            // segment `else\t\techo "…"`, which an `== "else"` test misses —
            // `config_check` (an `all_odk` prerequisite in OBA, CL and UBERON)
            // would then fail to parse and run as raw shell, with a syntax error.
            (Some(IfTok::Else), r.trim())
        } else if let Some(r) = seg.strip_prefix("if ") {
            (Some(IfTok::If), r.trim())
        } else if let Some(r) = seg.strip_prefix("then ").or_else(|| (seg == "then").then_some("")) {
            (Some(IfTok::Then), r.trim())
        } else {
            (None, seg.as_str())
        };
        match kw {
            Some(IfTok::If) => {
                toks.push(IfTok::If);
                if !rest.is_empty() {
                    toks.push(IfTok::Stmt(rest.to_string()));
                }
            }
            Some(IfTok::Then) => {
                toks.push(IfTok::Then);
                if !rest.is_empty() {
                    toks.push(IfTok::Stmt(rest.to_string()));
                }
            }
            Some(IfTok::Else) => {
                toks.push(IfTok::Else);
                if !rest.is_empty() {
                    toks.push(IfTok::Stmt(rest.to_string()));
                }
            }
            Some(other) => toks.push(other),
            None => toks.push(IfTok::Stmt(rest.to_string())),
        }
    }

    let mut pos = 0usize;
    let step = parse_if_at(&toks, &mut pos, robot_prefix)?;
    // The whole line must be exactly one balanced `if … fi`.
    if pos == toks.len() {
        Some(step)
    } else {
        None
    }
}

/// Parse a single `if` starting at `toks[*pos]`, advancing `*pos` past its `fi`.
fn parse_if_at(toks: &[IfTok], pos: &mut usize, robot_prefix: &str) -> Option<Step> {
    if !matches!(toks.get(*pos), Some(IfTok::If)) {
        return None;
    }
    *pos += 1;
    // Condition: the statement(s) between `if` and `then`.
    let mut cond = String::new();
    while let Some(IfTok::Stmt(s)) = toks.get(*pos) {
        if !cond.is_empty() {
            cond.push_str("; ");
        }
        cond.push_str(s);
        *pos += 1;
    }
    if !matches!(toks.get(*pos), Some(IfTok::Then)) {
        return None;
    }
    *pos += 1;
    let then_steps = parse_if_body(toks, pos, robot_prefix)?;
    let else_steps = if matches!(toks.get(*pos), Some(IfTok::Else)) {
        *pos += 1;
        parse_if_body(toks, pos, robot_prefix)?
    } else {
        Vec::new()
    };
    if !matches!(toks.get(*pos), Some(IfTok::Fi)) {
        return None;
    }
    *pos += 1;
    // A path that holds what is known when the recipe runs — a run's value, what a
    // command prints — is one a shell reads with the rest of the line: `[ -f $(FILES) ]`
    // given `*.tsv` asks for the files of that pattern.
    let condition = match super::makefile::holds_command(&cond) {
        true => Condition::Shell(cond),
        false => Condition::parse(&cond),
    };
    Some(Step::Branch { condition, then_steps, else_steps })
}

/// Parse the statements of a branch body until its terminating `else`/`fi`,
/// recursing into nested `if`s. Leaves `*pos` on the terminating keyword.
fn parse_if_body(toks: &[IfTok], pos: &mut usize, robot_prefix: &str) -> Option<Vec<Step>> {
    // Each statement is a list a `;` ends.
    let mut lists: Vec<Vec<Step>> = Vec::new();
    while let Some(tok) = toks.get(*pos) {
        match tok {
            IfTok::Else | IfTok::Fi => break,
            IfTok::If => lists.push(vec![parse_if_at(toks, pos, robot_prefix)?]),
            // The shell goes on past a command of the body that fails to a list
            // another command answers for ([`goes_on_to_an_answered_list`]).
            IfTok::Stmt(s) if !lists.is_empty() && answered_for(&split_shell_seq(s)) => return None,
            IfTok::Stmt(s) => {
                lists.push(parse_commands(s, robot_prefix, Place::Branch));
                *pos += 1;
            }
            // A stray `then` inside a body is malformed.
            IfTok::Then => return None,
        }
    }
    Some(going_on_past_each(lists))
}

/// The file a recipe line sends its console output to (`$(ROBOT) … reason > $@`).
///
/// A chained ontology command is recorded as structured steps, and those name
/// only the intermediates the chain writes with `-o`. The redirect is what names
/// the target, so it is carried separately; without it the rule claims to build a
/// file none of its steps mentions.
///
/// Only for a single, unpiped ontology command that empties the file first: any
/// other shape is recorded as a shell step, where the redirect is part of the
/// command line and is applied when the command runs.
pub(crate) fn chain_stdout_file(cmd: &str, robot_prefix: &str) -> Option<String> {
    if crate::build::recipe::has_pipe(cmd) || split_shell_seq(cmd).len() != 1 {
        return None;
    }
    let command = SimpleCommand::read_loosely(cmd.trim().trim_start_matches(['@', '+']).trim());
    let (dst, append) = command.stdout_file()?;
    if append {
        return None;
    }
    let words = &command.words;
    if words.is_empty() || !is_robot(words, robot_prefix) || words.iter().any(|t| t.starts_with("sssom:")) {
        return None;
    }
    Some(dst.to_string())
}

/// Whether a command's redirections send its standard error to a file that
/// keeps it (`2> err.log`, `2>> err.log`), as against `2>/dev/null`.
fn errors_go_to_a_file(redirections: &[Redirection]) -> bool {
    redirections
        .iter()
        .any(|r| r.fd == 2 && matches!(r.op, RedirectOp::Write | RedirectOp::Append) && r.target != "/dev/null")
}

/// Whether `part`, one command of a line, is an ontology command that has a file
/// for what it says: its standard output, its errors, or both.
fn keeps_what_it_says(part: &str, robot_prefix: &str) -> bool {
    SimpleCommand::read(part.trim()).is_some_and(|command| {
        let skip = command.words.iter().take_while(|t| is_env_assignment(t)).count();
        let printed = command.stdout_file().is_some_and(|(file, _)| file != "/dev/null");
        (printed || errors_go_to_a_file(&command.redirections))
            && skip < command.words.len()
            && is_robot(&command.words[skip..], robot_prefix)
            && !command.words.iter().any(|t| t.starts_with("sssom:"))
    })
}

/// Whether a recipe's steps hold an ontology command that keeps what it says in
/// a file and runs as the line it is for that ([`parse_command`]).
pub(crate) fn keep_what_they_say(steps: &[Step], robot_prefix: &str) -> bool {
    steps.iter().any(|s| match s {
        Step::Shell { command, .. } => {
            split_shell_seq(command).iter().any(|(part, _)| keeps_what_it_says(part, robot_prefix))
        }
        Step::Branch { then_steps, else_steps, .. } => {
            keep_what_they_say(then_steps, robot_prefix) || keep_what_they_say(else_steps, robot_prefix)
        }
        Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => keep_what_they_say(steps, robot_prefix),
        _ => false,
    })
}

/// The words of a command line as the program it runs is given them: the
/// shell takes the redirections (`2>/dev/null`, `2>&1`, `> $@`) for itself.
fn program_words(cmd: &str) -> Vec<String> {
    SimpleCommand::read_loosely(cmd).words
}

/// What a redirection does with the descriptor it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RedirectOp {
    /// `<`: the descriptor reads the file.
    Read,
    /// `>` and `>|`: the descriptor writes the file, emptied first.
    Write,
    /// `>>`: the descriptor writes at the end of the file.
    Append,
    /// `<>`: the descriptor reads and writes the file.
    ReadWrite,
    /// `<&` and `>&`: the descriptor is a copy of the one the word names, or is
    /// closed where the word is `-`.
    Duplicate,
    /// `<<` and `<<-`: the descriptor reads the lines that follow the command,
    /// up to the word.
    HereDocument,
}

/// One redirection of a command, `[N]OP WORD`, as the shell reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Redirection {
    /// The descriptor redirected: the digit written just before the operator,
    /// else standard input (0) for an operator that starts with `<` and
    /// standard output (1) for one that starts with `>`.
    pub fd: u32,
    pub op: RedirectOp,
    /// The word after the operator, quotes removed: the file, or for
    /// [`RedirectOp::Duplicate`] the descriptor copied or `-`.
    pub target: String,
}

/// A simple command as the shell reads it: its words, and its redirections
/// wherever they stand among the words.
///
/// `echo hi > out.txt 2>/dev/null` is the words `echo hi`, with standard
/// output written to `out.txt` and standard error to `/dev/null`;
/// `sort < in.txt > out.txt` is the word `sort` reading `in.txt`;
/// `> out.txt echo hi` is `echo hi` again. An operator in quotes is part of a
/// word (`echo ">"`), and a descriptor is one digit right before its operator,
/// so `a2>out` is the word `a2` with its output written to `out`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SimpleCommand {
    /// The words, quotes removed: the assignments that open the command, its
    /// command word and its arguments.
    pub words: Vec<String>,
    /// The redirections, in the order the shell applies them.
    pub redirections: Vec<Redirection>,
}

impl SimpleCommand {
    /// `text` as one simple command, or `None` when it is something else to
    /// the shell: it holds an unquoted `;`, `&`, `|`, `(` or `)` that is no
    /// part of a redirection, a here-document, or a redirection `sh` refuses
    /// as a syntax error — an operator with no word after it, a `>&` whose
    /// word is neither one digit nor `-`. `&>` is `&`, which ends a command,
    /// and then `>`.
    pub(crate) fn read(text: &str) -> Option<SimpleCommand> {
        read_simple_command(text, true)
    }

    /// The words and redirections of `text`, read as [`SimpleCommand::read`]
    /// reads them, whatever `text` holds: a character no simple command holds
    /// is taken as part of a word, and a redirection `sh` refuses is left out.
    pub(crate) fn read_loosely(text: &str) -> SimpleCommand {
        read_simple_command(text, false).unwrap_or_default()
    }

    /// The file standard output is written to, and whether it is appended to:
    /// what the last redirection of standard output names, when that
    /// redirection writes a file.
    pub(crate) fn stdout_file(&self) -> Option<(&str, bool)> {
        let last = self.redirections.iter().rev().find(|r| r.fd == 1)?;
        match last.op {
            RedirectOp::Write => Some((&last.target, false)),
            RedirectOp::Append => Some((&last.target, true)),
            _ => None,
        }
    }
}

/// The reading behind [`SimpleCommand::read`] (`strict`) and
/// [`SimpleCommand::read_loosely`].
fn read_simple_command(text: &str, strict: bool) -> Option<SimpleCommand> {
    let chars: Vec<char> = text.chars().collect();
    let mut command = SimpleCommand::default();
    // A redirection whose operator has been read, waiting for its word.
    let mut waiting: Option<(u32, RedirectOp)> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let (fd, at) = if matches!(c, '<' | '>') {
            (None, i)
        } else {
            let (word, plain, end) = shell_word(&chars, i, strict)?;
            let digit = word.len() == 1 && word.as_bytes()[0].is_ascii_digit();
            if !(plain && digit && matches!(chars.get(end), Some('<' | '>'))) {
                match waiting.take() {
                    Some((_, RedirectOp::Duplicate)) if !(digit || word == "-") => {
                        if strict {
                            return None;
                        }
                    }
                    Some((fd, op)) => command.redirections.push(Redirection { fd, op, target: word }),
                    None => command.words.push(word),
                }
                i = end;
                continue;
            }
            (word.parse::<u32>().ok(), end)
        };
        // An operator where a redirection's word should be leaves that
        // redirection without one.
        if waiting.is_some() && strict {
            return None;
        }
        let (op, len, default_fd) = match (chars[at], chars.get(at + 1)) {
            ('<', Some('<')) => (RedirectOp::HereDocument, if chars.get(at + 2) == Some(&'-') { 3 } else { 2 }, 0),
            ('<', Some('&')) => (RedirectOp::Duplicate, 2, 0),
            ('<', Some('>')) => (RedirectOp::ReadWrite, 2, 0),
            ('<', _) => (RedirectOp::Read, 1, 0),
            ('>', Some('>')) => (RedirectOp::Append, 2, 1),
            ('>', Some('&')) => (RedirectOp::Duplicate, 2, 1),
            ('>', Some('|')) => (RedirectOp::Write, 2, 1),
            _ => (RedirectOp::Write, 1, 1),
        };
        // A here-document's lines follow the command, and a recipe line has
        // none to give it.
        if op == RedirectOp::HereDocument && strict {
            return None;
        }
        waiting = Some((fd.unwrap_or(default_fd), op));
        i = at + len;
    }
    if waiting.is_some() && strict {
        return None;
    }
    Some(command)
}

/// The word that starts at `chars[i]`: its text with the quotes removed,
/// whether none of it was quoted, and where it ends — at an unquoted blank,
/// `<` or `>`. Quotes and backslashes are read as [`tokenize_quoted`] reads
/// them, and a `$(…)`, `${…}` or backquoted command is part of the word, kept
/// as it is written. With `strict`, `None` at an unquoted `;`, `&`, `|`, `(`
/// or `)`, which no word of a simple command holds; otherwise each is a
/// character of the word.
fn shell_word(chars: &[char], mut i: usize, strict: bool) -> Option<(String, bool, usize)> {
    let mut word = String::new();
    let mut plain = true;
    while i < chars.len() {
        let c = chars[i];
        match c {
            c if c.is_whitespace() => break,
            '<' | '>' => break,
            ';' | '&' | '|' | '(' | ')' if strict => return None,
            '\'' => {
                plain = false;
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    word.push(chars[i]);
                    i += 1;
                }
                i += 1;
            }
            '"' => {
                plain = false;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' && matches!(chars.get(i + 1), Some('"' | '\\' | '$' | '`')) {
                        i += 1;
                    }
                    word.push(chars[i]);
                    i += 1;
                }
                i += 1;
            }
            '\\' => {
                plain = false;
                if let Some(&n) = chars.get(i + 1) {
                    word.push(n);
                }
                i += 2;
            }
            '$' if matches!(chars.get(i + 1), Some('(' | '{')) => {
                plain = false;
                let (open, close) = if chars[i + 1] == '(' { ('(', ')') } else { ('{', '}') };
                word.push('$');
                i += 1;
                let mut depth = 0;
                while i < chars.len() {
                    let c = chars[i];
                    word.push(c);
                    i += 1;
                    if c == open {
                        depth += 1;
                    } else if c == close {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
            }
            '`' => {
                plain = false;
                word.push('`');
                i += 1;
                while i < chars.len() && chars[i] != '`' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        word.push('\\');
                        i += 1;
                    }
                    word.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() {
                    word.push('`');
                    i += 1;
                }
            }
            _ => {
                word.push(c);
                i += 1;
            }
        }
    }
    Some((word, plain, i))
}

/// The part of a shell line ahead of its comment. A `#` that opens a word —
/// after a blank or an operator, outside quotes and substitutions — makes the
/// rest of the line a comment, which the shell reads nothing of: in `convert
/// -o a.ofn # && mv a.ofn b.ofn` there is no `mv`. A `#` anywhere else is a
/// character of its word (`http://x.org/a#b`, `"# QC"`, `$#`).
///
/// The prefixes make takes off a recipe line (`@`, `+`, `-`) open no word, so
/// `@# note` is all comment. A text of several lines is given back as it is: a
/// line of it that starts with `#` may be the text of a here-document.
pub(crate) fn before_comment(line: &str) -> &str {
    if line.contains('\n') {
        return line;
    }
    let bytes = line.as_bytes();
    let mut i = line.len() - line.trim_start_matches([' ', '\t', '@', '+', '-']).len();
    let mut opens_word = true;
    while i < bytes.len() {
        match bytes[i] {
            b'#' if opens_word => return &line[..i],
            b' ' | b'\t' | b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>' => {
                opens_word = true;
                i += 1;
            }
            _ => {
                opens_word = false;
                i = past_character(bytes, i);
            }
        }
    }
    line
}

/// Where the text after `bytes[i]` starts, when a shell reads what opens there
/// whole: a quoted string, a `$(…)`, `${…}` or backquoted substitution, with
/// the quotes and substitutions inside it, and a backslash with the character
/// it escapes. Any other character stands for itself.
fn past_character(bytes: &[u8], i: usize) -> usize {
    closed_character(bytes, i).unwrap_or(bytes.len())
}

/// [`past_character`], or `None` where what opens at `bytes[i]` is never closed.
fn closed_character(bytes: &[u8], i: usize) -> Option<usize> {
    let (mut at, close) = match (bytes[i], bytes.get(i + 1)) {
        (b'\\', _) => return Some(i + 2),
        (b'\'', _) => return bytes[i + 1..].iter().position(|&b| b == b'\'').map(|n| i + n + 2),
        (b'"', _) => (i + 1, b'"'),
        (b'`', _) => (i + 1, b'`'),
        (b'$', Some(b'(')) => (i + 2, b')'),
        (b'$', Some(b'{')) => (i + 2, b'}'),
        _ => return Some(i + 1),
    };
    let mut parentheses = 0;
    while at < bytes.len() {
        at = match bytes[at] {
            b if b == close && parentheses == 0 => return Some(at + 1),
            // An apostrophe in double quotes quotes nothing.
            b'\'' if close == b'"' => at + 1,
            b'(' if close == b')' => {
                parentheses += 1;
                at + 1
            }
            b')' if close == b')' => {
                parentheses -= 1;
                at + 1
            }
            _ => closed_character(bytes, at)?,
        };
    }
    None
}

/// Whether `line` is one a shell refuses before it runs any of it: a quote or a
/// substitution it opens is never closed, or a command is missing beside a `|`,
/// an `&&`, an `||` or a `;`. A `;` may end a line.
pub(crate) fn is_refused_by_the_shell(line: &str) -> bool {
    // The text of a here-document is not read as a command is.
    if line.contains('\n') {
        return false;
    }
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match closed_character(bytes, at) {
            Some(next) => at = next,
            None => return true,
        }
    }
    if line.trim().is_empty() || line.split_whitespace().any(|word| word == "case" || word == "esac") {
        return false;
    }
    let seq = split_shell_seq(line);
    let missing = |(n, (list, _)): (usize, &(String, Option<ShellSep>))| {
        let ends_the_line = n + 1 == seq.len() && n > 0 && matches!(seq[n - 1].1, Some(ShellSep::Semi));
        match list.trim().is_empty() {
            true => !ends_the_line,
            false => crate::build::recipe::split_pipe(list).iter().any(|command| command.trim().is_empty()),
        }
    };
    seq.iter().enumerate().any(missing)
}

/// Quote-aware whitespace tokenizer.
pub(crate) fn tokenize(s: &str) -> Vec<String> {
    tokenize_quoted(s).into_iter().map(|(t, _)| t).collect()
}

/// Whether a word of the command `line`, in no quotes, is the release version or the day and
/// nothing else. A run may give either no text, and a shell then has one word less.
fn has_the_release_as_a_word(line: &str) -> bool {
    use crate::plan::{VERSION_REF, VERSION_TODAY};
    let is_one = |word: &str| !word.is_empty() && word.replace(VERSION_REF, "").replace(VERSION_TODAY, "").is_empty();
    tokenize_quoted(line).iter().any(|(word, quoted)| !quoted && is_one(word))
}

/// As [`tokenize`], but also reports whether each token contained any QUOTED
/// text. The caller needs this to tell a shell redirection from an argument that
/// merely starts with `<` or `>`: an IRI-pattern selector is written
/// `--select "<http://purl.obolibrary.org/obo/BFO_*>"`, and the quotes are what
/// make it an argument rather than `< http://…` — an input redirection from a
/// file that does not exist. MONDO's `mondo-base.owl` recipe uses exactly that
/// form, so dropping the quoting makes replaying the rule through the shell fail
/// with "No such file or directory".
pub(crate) fn tokenize_quoted(s: &str) -> Vec<(String, bool)> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    let mut quoted = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            // Single quotes take everything literally, backslash included.
            Some('\'') => {
                if c == '\'' {
                    quote = None;
                } else {
                    cur.push(c);
                }
            }
            // Inside double quotes a backslash escapes only `"`, `\`, `$` and a
            // backtick; before anything else it is an ordinary character. MONDO's
            // mappings query is `-Q "SELECT … IN (\"skos:exactMatch\", …)"`, and the
            // inner quotes are what make SQLite read those words as string
            // literals rather than column names — dropped, the query selects
            // nothing and `sssom dosql` fails on an unknown column.
            Some(_) => {
                if c == '"' {
                    quote = None;
                } else if c == '\\' {
                    match chars.peek() {
                        Some(&n) if matches!(n, '"' | '\\' | '$' | '`') => {
                            cur.push(n);
                            chars.next();
                        }
                        _ => cur.push('\\'),
                    }
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    has = true;
                    quoted = true;
                }
                // Unquoted, a backslash escapes whatever follows it.
                '\\' => {
                    if let Some(n) = chars.next() {
                        cur.push(n);
                        has = true;
                    }
                }
                c if c.is_whitespace() => {
                    if has {
                        toks.push((std::mem::take(&mut cur), quoted));
                        has = false;
                        quoted = false;
                    }
                }
                _ => {
                    cur.push(c);
                    has = true;
                }
            },
        }
    }
    if has {
        toks.push((cur, quoted));
    }
    toks
}

#[cfg(test)]
mod annotate_tests {
    use super::*;

    /// EFO's main product is built by a hand-written (non-ODK) recipe whose
    /// `annotate` step uses the *short* flag spellings and backtick command
    /// substitutions: `-a owl:versionInfo <ver> -a rdfs:comment <date> -O <iri>
    /// -V <version-iri>`. The version/date backticks are evaluated by the
    /// Makefile layer before this point, so the parser has to capture the short
    /// forms (`-a`, `-O`, `-V`) the same way it does the long ones.
    #[test]
    fn efo_short_flag_annotate_is_parsed() {
        let recipe = "robot annotate -i a.owl \
            -a owl:versionInfo 3.90.0 \
            -a rdfs:comment 2026-06-25 \
            -O http://www.ebi.ac.uk/efo/efo.owl \
            -V http://www.ebi.ac.uk/efo/releases/v3.90.0/efo.owl \
            -o build/efo.owl";
        let steps = parse_command(recipe, "robot");
        let spec = steps
            .iter()
            .find_map(|s| match s {
                Step::Op(Op::Annotate(a)) => Some(a),
                _ => None,
            })
            .expect("annotate step should be parsed");

        assert_eq!(
            spec.version_iri.as_deref(),
            Some("http://www.ebi.ac.uk/efo/releases/v3.90.0/efo.owl")
        );
        assert_eq!(spec.ontology_iri.as_deref(), Some("http://www.ebi.ac.uk/efo/efo.owl"));
        assert!(
            spec.annotations.contains(&("owl:versionInfo".into(), "3.90.0".into())),
            "versionInfo annotation missing: {:?}",
            spec.annotations
        );
        assert!(
            spec.annotations.contains(&("rdfs:comment".into(), "2026-06-25".into())),
            "build-date annotation missing: {:?}",
            spec.annotations
        );
    }

    /// The long-form spelling of the same flags parses to the same spec.
    #[test]
    fn long_flag_annotate_still_parsed() {
        let recipe = "robot annotate -i a.owl --annotation owl:versionInfo 2024-01-01 \
            --version-iri http://x/releases/2024-01-01/x.owl --ontology-iri http://x/x.owl";
        let steps = parse_command(recipe, "robot");
        let spec = steps
            .iter()
            .find_map(|s| match s {
                Step::Op(Op::Annotate(a)) => Some(a),
                _ => None,
            })
            .expect("annotate step should be parsed");
        assert_eq!(spec.version_iri.as_deref(), Some("http://x/releases/2024-01-01/x.owl"));
        assert_eq!(spec.ontology_iri.as_deref(), Some("http://x/x.owl"));
        assert_eq!(spec.annotations, vec![("owl:versionInfo".into(), "2024-01-01".into())]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a recipe gives a make it starts reaches `om make` where it says which
    /// recipes run or how to report, wherever on the line it stands, and the number of
    /// jobs does not.
    #[test]
    fn a_recursive_make_keeps_the_options_that_say_which_recipes_run() {
        let args = |line: &str| make_args(&tokenize(line)).join(" ");
        assert_eq!(args("a.txt -B"), "a.txt -B");
        assert_eq!(args("-B IMP=false a.txt"), "-B IMP=false a.txt");
        assert_eq!(args("a.txt --always-make --keep-going"), "a.txt --always-make --keep-going");
        assert_eq!(args("-sB a.txt -ks"), "-s -B a.txt -k");
        assert_eq!(args("a.txt -s -r -R -w --no-print-directory"), "-s -r -R --no-print-directory a.txt");
        assert_eq!(args("--trace -l 4 a.txt -Oline --debug=b -kS"), "--trace -l4 -Oline --debug=b a.txt -k -S");
        assert_eq!(args("-i a.txt -si --ignore-errors"), "-s -i a.txt -i --ignore-errors");
        assert_eq!(args("a.txt -j 4 -B"), "a.txt -B");
        assert_eq!(args("-j4 a.txt -kj8 b.txt -j -B --jobs=2"), "a.txt -k b.txt -B");
        // The number of `-j` is told from a target by being one.
        assert_eq!(args("-j a.txt"), "a.txt");
        // A letter that takes a value, and what stands after it.
        assert_eq!(args("-C sub -W in.txt"), "-C sub -W in.txt");
        // The configuration the plan is written from is what a make reads anyway, and
        // another file is another build, as is one of another directory.
        for named in ["-f Makefile", "-fMakefile", "-f ./Makefile", "--file=Makefile", "--makefile Makefile", "--file Makefile"] {
            assert_eq!(args(&format!("a.txt {named} b.txt")), "a.txt b.txt", "{named}");
        }
        assert_eq!(args("-Bf Makefile a.txt"), "-B a.txt");
        assert_eq!(args("-Bf other.mk a.txt"), "-B -f other.mk a.txt");
        assert_eq!(args("--makefile=../Makefile a.txt"), "-f ../Makefile a.txt");
        assert_eq!(args("-C sub -f Makefile a.txt"), "-C sub -f Makefile a.txt");
    }
    use crate::plan::step::Op;

    /// A test's exit status is what `||` and `&&` act on, so it is a step that
    /// runs, and the command after the `||` answers for it.
    #[test]
    fn a_test_command_runs_so_that_another_can_answer_for_it() {
        let steps = parse_command("test -f components/x.owl || touch components/x.owl", "robot");
        assert!(
            matches!(&steps[..], [Step::OrElse { steps, command, .. }]
                if command == "touch components/x.owl"
                    && matches!(&steps[..], [Step::Shell { command, .. }] if command == "test -f components/x.owl")),
            "{steps:?}"
        );
        let steps = parse_command("[ -s reports/x.tsv ] && echo found", "robot");
        assert!(matches!(steps.first(), Some(Step::Shell { command, .. }) if command == "[ -s reports/x.tsv ]"), "{steps:?}");
    }

    /// Queries a listing names are read when they run. With the format given,
    /// each is paired with the file it writes, whatever form the query has;
    /// with none, the file's extension depends on the form, and the step names
    /// the query and the folder.
    #[test]
    fn listed_queries_are_paired_with_what_they_write_where_the_format_is_given() {
        let listed = crate::plan::listing::Each::of("q/*-tags.sparql", &[]).stand_in(0);
        let steps = parse_command(&format!("robot query -i x.owl -f ttl --queries {listed} --output-dir tmp/"), "robot");
        let pairs = steps.iter().find_map(|s| match s {
            Step::Op(Op::Query { selects, constructs, .. }) => Some((selects.clone(), constructs.clone())),
            _ => None,
        });
        let (selects, constructs) = pairs.unwrap_or_else(|| panic!("{steps:?}"));
        assert!(constructs.is_empty(), "{constructs:?}");
        let shown: Vec<(String, String)> = selects
            .iter()
            .map(|(q, o)| (crate::plan::listing::shown(q), crate::plan::listing::shown(o)))
            .collect();
        assert_eq!(
            shown,
            [(
                "q/<each of q/*-tags.sparql>-tags.sparql".to_string(),
                "tmp/<each of q/*-tags.sparql>-tags.ttl".to_string()
            )]
        );
        let steps = parse_command(&format!("robot query -i x.owl --queries {listed} --output-dir tmp/"), "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Query { queries, output_dir, selects, constructs, .. })
                if *queries == [listed.clone()]
                    && output_dir.as_deref() == Some("tmp/")
                    && selects.is_empty()
                    && constructs.is_empty())),
            "{steps:?}"
        );
    }

    /// A query file is planned the same whatever it holds, and where it is not
    /// there: with the format given it is paired with the file it writes, and
    /// with none the step names the query and the folder, and may write the
    /// file of each form.
    #[test]
    fn a_query_is_planned_whatever_its_file_holds() {
        let file = crate::scratch::dir().join("form.sparql");
        let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
        for (format, written) in [
            (" -f ttl", vec![format!("tmp/{stem}.ttl")]),
            ("", ["csv", "txt", "ttl"].map(|ext| format!("tmp/{stem}.{ext}")).to_vec()),
        ] {
            let line = format!("robot query -i x.owl{format} --queries {} --output-dir tmp/", file.display());
            let _ = std::fs::remove_file(&file);
            let absent = parse_command(&line, "robot");
            let outputs: Vec<String> =
                absent.iter().filter_map(|s| if let Step::Op(op) = s { Some(op.side_outputs()) } else { None }).flatten().collect();
            assert_eq!(outputs, written, "`{line}`: {absent:?}");
            for holds in ["SELECT ?s WHERE { ?s ?p ?o }", "CONSTRUCT { ?s ?p ?o } WHERE { ?s ?p ?o }", "ASK { ?s ?p ?o }", ""] {
                std::fs::write(&file, holds).unwrap();
                assert_eq!(
                    format!("{:?}", parse_command(&line, "robot")),
                    format!("{absent:?}"),
                    "`{line}` planned otherwise for `{holds}`"
                );
            }
        }
        let _ = std::fs::remove_file(&file);
    }

    /// A command run from its own command line writes its own `--output`: the
    /// plan has the command with that option, and no write of an ontology to
    /// the report or table it names.
    #[test]
    fn a_command_run_from_its_command_line_writes_its_own_output() {
        for line in [
            "robot diff --left a.owl --right b.owl -o reports/diff.txt",
            "robot report -i a.owl --fail-on None -o reports/report.tsv",
        ] {
            let steps = parse_command(line, "robot");
            let given = steps.iter().find_map(|s| match s {
                Step::OwlmakeCli { args, .. } => Some(args.clone()),
                _ => None,
            });
            let args = given.unwrap_or_else(|| panic!("{line}: {steps:?}"));
            assert!(args.iter().any(|a| a.starts_with("reports/")), "{line}: {args:?}");
            assert!(!steps.iter().any(|s| matches!(s, Step::Op(Op::Write { .. }))), "{line}: {steps:?}");
        }
    }

    /// An `owltools` line is one command, run as it is written: its operations
    /// and the file its `-o` names are both the line's.
    #[test]
    fn an_owltools_line_runs_as_it_is_written() {
        for line in [
            "owltools --use-catalog x.obo --merge-axiom-annotations -o -f obo x.norm",
            "../bin/owltools x.owl --remove-axiom-annotations --extract-mingraph -o y.owl",
            "OWLTOOLS_MEMORY=20G owltools x.owl --merge-imports-closure -o y.owl",
            "owltools x.owl -o -f obo y.obo",
            "ontology-release-runner --reasoner elk x.owl --no-subsets --simple --allow-overwrite --outdir oort",
            "../bin/ontology-release-runner x.owl --outdir oort --ignore-selected-equivalent-pairs X:1 X:2 // --force",
        ] {
            let steps = parse_command(line, "robot");
            assert!(matches!(&steps[..], [Step::Shell { command, requires, .. }] if command == line && requires.is_empty()), "{steps:?}");
        }
    }

    /// A line in which an `ontology-release-runner` has options the command
    /// does not implement is refused in the plan by each of them, wherever the
    /// command stands on the line.
    #[test]
    fn an_option_the_release_runner_does_not_implement_is_refused_in_the_plan() {
        let refused = |line: &str| match &parse_command(line, "robot")[..] {
            [Step::UnsupportedOptions { command, options }] => {
                assert_eq!(command, "ontology-release-runner");
                options.clone()
            }
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(refused("ontology-release-runner x.owl --makeEL --outdir oort --justify > log"), ["--makeEL", "--justify"]);
        assert_eq!(refused("cd x && bin/ontology-release-runner --reasoner jfact x.owl 2>&1 | tee log"), ["--reasoner jfact"]);
    }

    /// An ontology command opens its own input where a command before it on the
    /// line may have written that file, and nothing but a message, a new folder
    /// or a removal before it leaves the file as the recipe found it.
    #[test]
    fn a_command_opens_the_file_an_earlier_command_of_its_line_may_have_written() {
        let opened = |line: &str| -> Vec<bool> {
            parse_command(line, "robot").iter().map(|s| matches!(s, Step::Boundary { input: Some(i), .. } if i == "x.obo")).collect()
        };
        for first in ["owltools a.obo -o -f obo x.obo", "cp a.obo x.obo", "./make-it.sh", "robot convert -i a.obo -o x.obo"] {
            assert_eq!(opened(&format!("{first} && robot convert -i x.obo -o y.obo")), [false, true, false], "{first}");
        }
        for first in ["mkdir -p tmp", "rm -f y.obo", "echo start"] {
            assert_eq!(opened(&format!("{first} && robot convert -i x.obo -o y.obo")), [false, false], "{first}");
        }
        assert_eq!(opened("robot convert -i x.obo -o y.obo"), [false]);
        let steps = parse_command("cp a.obo x.obo && robot convert -i x.obo -o y.obo || true", "robot");
        assert!(matches!(&steps[..], [Step::MayFail(list)] if matches!(&list[1], Step::Boundary { input: Some(i), .. } if i == "x.obo")), "{steps:?}");
    }

    /// The shell goes on past a command a `;` ends, so the plan says that it may
    /// fail; one that only says something cannot. A download that fails fails its
    /// target, so it and what comes before it in its list stay steps of their own.
    #[test]
    fn a_command_a_semicolon_ends_may_fail_unless_it_downloads() {
        for (line, labels) in [
            ("cp a b ; cp c d", &["cp a → b (may fail)", "cp c → d"] as &[&str]),
            ("cp a b && cp c d ; cp e f", &["cp a → b, cp c → d (may fail)", "cp e → f"]),
            ("cp a b ; true", &["cp a → b (may fail)"]),
            ("cp a b ;", &["cp a → b"]),
            ("cp a b || true ; cp c d", &["cp a → b (may fail)", "cp c → d"]),
            ("echo start ; cp a b", &["echo start", "cp a → b"]),
            ("curl -o x http://example.org/x ; cp a b", &["fetch http://example.org/x → x", "cp a → b"]),
            (
                "mkdir d && curl -o x http://example.org/x && cp x y ; cp a b",
                &["mkdir d", "fetch http://example.org/x → x", "cp x → y (may fail)", "cp a → b"],
            ),
        ] {
            let steps: Vec<String> = parse_command(line, "robot").iter().map(Step::label).collect();
            assert_eq!(steps, labels, "{line}");
        }
    }

    /// A line a recipe marks with a `-` may fail, and so may each of the lists of
    /// commands its `;` part, a download among them. What only says something
    /// cannot. A `-` ahead of any other command of the line is part of its name.
    #[test]
    fn a_line_marked_with_a_dash_may_fail() {
        for (line, labels) in [
            ("-cp a b", &["cp a → b (may fail)"] as &[&str]),
            ("@- +cp a b", &["cp a → b (may fail)"]),
            ("-cp a b && cp c d", &["cp a → b, cp c → d (may fail)"]),
            ("-cp a b ; cp c d", &["cp a → b (may fail)", "cp c → d (may fail)"]),
            ("-cp a b || true", &["cp a → b (may fail)"]),
            ("-curl -o x http://example.org/x", &["fetch http://example.org/x → x (may fail)"]),
            ("-echo a", &["echo a"]),
            ("-", &[]),
            ("@cp a b", &["cp a → b"]),
        ] {
            let steps = parse_recipe_line(line, "robot");
            assert_eq!(steps.iter().map(Step::label).collect::<Vec<_>>(), labels, "{line}");
        }
        assert_eq!(whole_line("-cd a && b").label(), format!("{} (may fail)", whole_line("cd a && b").label()));
        assert!(matches!(&parse_recipe_line("true ; -b", "robot")[..], [Step::Shell { command, .. }] if command == "-b"));
    }

    /// A line its shell refuses is one step, the line, and any other is read as the
    /// commands it holds: a quote inside another or behind a backslash opens
    /// nothing, a `;` may end a line, and the arms of a `case` end in `;;`.
    #[test]
    fn a_line_the_shell_refuses_is_told_from_one_it_runs() {
        for line in [
            "echo 'a",
            "echo \"a",
            "echo `date",
            "echo $(date",
            "echo ${X",
            "echo \"$(date\"",
            "a &&",
            "a ||",
            "a |",
            "&& a",
            "| a",
            "; a",
            "a ;; b",
            "a && ; b",
            "a | && b",
            ";",
        ] {
            assert!(is_refused_by_the_shell(line), "{line}");
        }
        for line in [
            "echo \"it's\" 'say \"a\"' \\' \\\"",
            "echo 'a\\'",
            "echo \"$(echo ')')\"",
            "a ;",
            "a && b ; c | d || e",
            "case $x in a|b) c ;; *) d ;; esac",
            "for f in a; do b | c; done",
            "a >| b",
            "a 2>&1",
            "",
        ] {
            assert!(!is_refused_by_the_shell(line), "{line}");
        }
    }

    /// An ontology command in a branch, or in a list another command answers
    /// for, says which file it opens, wherever it stands there: a branch that is
    /// not taken opens none, and a list whose input is missing has failed.
    #[test]
    fn a_command_of_a_branch_or_an_answered_list_opens_its_own_file() {
        fn opened(steps: &[Step]) -> Vec<&str> {
            steps
                .iter()
                .flat_map(|s| match s {
                    Step::Boundary { input, .. } => vec![input.as_deref().unwrap_or("nothing")],
                    Step::Branch { then_steps, else_steps, .. } => [opened(then_steps), opened(else_steps)].concat(),
                    Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => opened(steps),
                    _ => vec![],
                })
                .collect()
        }
        for (line, expected) in [
            ("if [ -f f ]; then robot convert -i a.owl -o x.owl; fi", &["a.owl"][..]),
            ("if [ -f f ]; then echo no; else robot convert -i a.owl -o x.owl; fi", &["a.owl"]),
            ("if [ -f f ]; then robot convert -i a.owl -o t.owl; robot merge -i t.owl -i b.owl -o x.owl; fi", &["a.owl", "t.owl"]),
            ("if [ -f f ]; then robot --catalog c.xml convert -I http://example.org/a.owl -o x.owl; fi", &["http://example.org/a.owl"]),
            ("if [ -f f ]; then robot convert -i a.owl -o x.owl || true; fi", &["a.owl"]),
            ("robot convert -i a.owl -o x.owl || touch x.owl", &["a.owl"]),
            ("robot convert -i a.owl -o t.owl && robot convert -i t.owl -o x.owl || touch x.owl", &["a.owl", "t.owl"]),
            ("robot convert -i a.owl -o x.owl || true", &[]),
        ] {
            assert_eq!(opened(&parse_command(line, "robot")), expected, "{line}");
        }
    }

    /// A `#` that opens a word, outside quotes and substitutions, makes the rest
    /// of a line a comment; any other is a character of its word.
    #[test]
    fn a_line_ends_where_its_comment_starts() {
        for (line, read) in [
            ("convert -o a.ofn # && mv a.ofn b.ofn", "convert -o a.ofn "),
            ("echo a > f #glued", "echo a > f "),
            ("echo a;# after an operator", "echo a;"),
            ("(echo a)# after a group", "(echo a)"),
            ("echo $(cat f)# in a word # out of one", "echo $(cat f)# in a word "),
            ("# the whole line", ""),
            ("@# the whole line", "@"),
            ("  -@ # the whole line", "  -@ "),
            ("echo \"it's\" # don't", "echo \"it's\" "),
            ("echo \"$(cat \"a # b\")\" # c", "echo \"$(cat \"a # b\")\" "),
            ("echo é # à", "echo é "),
        ] {
            assert_eq!(before_comment(line), read, "{line}");
        }
        for line in [
            "robot annotate -O http://x.org/a#b -o a.ofn",
            "echo '# a' \"# b\" \\# c",
            "echo $# ${#x} ${x# y} $((1 # 2))",
            "echo $(grep -v '#' f | sed 's/ # .*//') `cut -d # f`",
            "echo \"a `echo \\\" # b` c\"",
            "cat > f <<EOF\n# a heading\nEOF",
            "echo 'never closed # b",
            "echo a\\",
        ] {
            assert_eq!(before_comment(line), line);
        }
    }

    /// A command that names a file it reads, or a directory it goes to, is a step
    /// that runs, since it fails when that is not there, and so is a file command
    /// in options owlmake does not model. A command that only prints is none, unless it
    /// is given what it cannot print or an option it does not know.
    #[test]
    fn a_command_that_can_fail_runs() {
        for line in [
            "ls -alt a.owl b.obo",
            "cat a.txt",
            "sort a.txt",
            "head -1 a.txt",
            "tail -1 a.txt",
            "cut -f1 a.txt",
            "uniq a.txt",
            "cd reports",
            "date -r a.txt",
            "! grep -q x a.txt",
            "cp -rf a.txt b",
            "cp a.txt",
            "rm -v a.txt",
            "owltools a.owl",
            "printf '%d\\n' abc",
            "printf '100%\\n'",
            "printf '%5%'",
            "printf",
            "ls --nosuch",
            "ls -y",
            "pwd -x",
            "date +%Y +%m",
            "rm -fy",
        ] {
            let steps = parse_command(line, "robot");
            assert!(
                matches!(&steps[..], [Step::Shell { command, requires, .. }] if command == line && requires.is_empty()) && !prints_alone(&steps[0]),
                "{line}: {steps:?}"
            );
        }
        for line in ["true", ":", "ls -alt", "pwd", "date +%Y", "date -u +%Y", "rm -rf", "printf 'done\\n'", "printf '%-5s 100%%\\n' a"] {
            let steps = parse_command(line, "robot");
            assert!(matches!(&steps[..], [step @ Step::Shell { command, .. }] if command == line && prints_alone(step)), "{line}: {steps:?}");
        }
        // An empty line, which one of a comment alone is by now, runs nothing.
        assert!(parse_command("", "robot").is_empty());
    }

    /// A recipe's `--prefix` binding is what a `--select` CURIE resolves through,
    /// so ingest has to record it. UBERON's `cumbo` term list is
    /// `filter --prefix 'uberon: …/obo/uberon/core#' --select
    /// 'oboInOwl:inSubset=uberon:cumbo'`: with the binding dropped the selector
    /// matched nothing, and since an empty seed means the whole ontology the
    /// export listed all 16,417 terms rather than 14.
    #[test]
    fn filter_records_the_prefix_its_selector_resolves_through() {
        let steps = parse_command(
            "robot filter -i x.owl --prefix 'uberon: http://purl.obolibrary.org/obo/uberon/core#' \
             --select 'oboInOwl:inSubset=uberon:cumbo' -o y.owl",
            "robot",
        );
        let filter = steps
            .iter()
            .position(|s| matches!(s, Step::Op(Op::Filter(_)) | Step::Partial { op: Op::Filter(_), .. }))
            .expect("a filter step");
        assert!(
            matches!(
                &steps[..filter],
                [.., Step::Op(Op::Prefixes { prefix, .. })]
                    if prefix == &["uberon: http://purl.obolibrary.org/obo/uberon/core#"]
            ),
            "the --prefix binding must reach the plan, before the filter: {steps:?}"
        );
    }

    /// Every option of an `annotate` command line reaches its step, each with as
    /// many values as it takes: `-k` is the link annotation and `-l` the
    /// language annotation, and `-x` takes two values, or three, read in pairs
    /// across its occurrences, and none that names the next command.
    #[test]
    fn annotate_records_every_option() {
        let steps = parse_command(
            "robot annotate -i in.owl -a rdfs:comment c -k rdfs:seeAlso ex:y -l rdfs:label chien fr \
             -t rdfs:comment 5 xsd:integer -x rdfs:comment x rdfs:comment -x y dc:source s \
             -A extra.owl -e true -d true -f true -R -O http://example.org/x.owl -o out.owl",
            "robot",
        );
        let a = steps
            .iter()
            .find_map(|s| match s {
                Step::Op(Op::Annotate(a)) => Some(a.clone()),
                _ => None,
            })
            .expect("an annotate step");
        let pair = |p: &str, v: &str| (p.to_string(), v.to_string());
        let triple = |p: &str, v: &str, x: &str| (p.to_string(), v.to_string(), x.to_string());
        assert_eq!(a.annotations, vec![pair("rdfs:comment", "c")]);
        assert_eq!(a.link_annotations, vec![pair("rdfs:seeAlso", "ex:y")]);
        assert_eq!(a.language_annotations, vec![triple("rdfs:label", "chien", "fr")]);
        assert_eq!(a.typed_annotations, vec![triple("rdfs:comment", "5", "xsd:integer")]);
        assert_eq!(a.axiom_annotations, ["rdfs:comment", "x", "rdfs:comment", "y", "dc:source", "s"]);
        assert_eq!(a.annotation_files, ["extra.owl"]);
        assert!(a.interpolate && a.annotate_defined_by && a.annotate_derived_from && a.remove_annotations);
        assert_eq!(a.ontology_iri.as_deref(), Some("http://example.org/x.owl"));

        let steps = parse_command("robot annotate -i in.owl -x rdfs:comment x reduce -o out.owl", "robot");
        let taken = steps.iter().any(|s| matches!(s, Step::Op(Op::Annotate(a)) if a.axiom_annotations == ["rdfs:comment", "x"]));
        assert!(taken && steps.iter().any(|s| matches!(s, Step::Op(Op::Reduce { .. }))), "{steps:?}");
    }

    /// A template's `--force true` reaches the plan, and its absence does too.
    #[test]
    fn template_records_whether_it_is_forced() {
        let forced = |cmd: &str| {
            parse_command(cmd, "robot")
                .iter()
                .find_map(|s| match s {
                    Step::Op(Op::Template { force, .. }) => Some(*force),
                    _ => None,
                })
                .expect("a template step")
        };
        assert!(forced("robot template --template t.tsv --force true -o x.owl"));
        assert!(forced("robot template --template t.tsv -f true -o x.owl"));
        assert!(!forced("robot template --template t.tsv -o x.owl"));
        assert!(!forced("robot template --template t.tsv --force false -o x.owl"));
    }

    /// A template's merge switches reach the plan as ROBOT 1.9.11 runs them.
    /// `--merge-before`, and a `--merge-after` that writes nothing, merge, and
    /// the IRIs the command names set nothing then. A `--merge-after` that
    /// ends its chain writes the generated axioms alone; part way through one,
    /// it would write one ontology and go on with another, which the plan
    /// refuses by name. The two switches together, a merge with no input and a
    /// value after a switch fail as ROBOT's do.
    #[test]
    fn mireot_and_ancestors_are_recorded_as_robot_reads_them() {
        let extract = |cmd: &str| -> Op {
            parse_command(cmd, "robot")
                .iter()
                .find_map(|s| match s {
                    Step::Op(op @ Op::Extract { .. }) => Some(op.clone()),
                    _ => None,
                })
                .expect("an extract step")
        };
        let cmd = "robot extract -i i.owl --method MIREOT --lower-terms l.txt --lower-term X:1 --upper-term X:2 \
                   --upper-terms u.txt -b X:3 -B b.txt --intermediates none -O http://x/o --annotate-with-source true \
                   --sources s.txt --imports exclude -o x.owl";
        let Op::Extract {
            lower_terms, lower_term_files, upper_terms, upper_term_files, branch_from_terms, branch_from_term_files,
            intermediates, output_iri, ..
        } = extract(cmd)
        else {
            unreachable!()
        };
        assert_eq!(
            (lower_terms, lower_term_files, upper_terms, upper_term_files, branch_from_terms, branch_from_term_files),
            (
                vec!["X:1".to_string()],
                vec!["l.txt".to_string()],
                vec!["X:2".to_string()],
                vec!["u.txt".to_string()],
                vec!["X:3".to_string()],
                vec!["b.txt".to_string()]
            )
        );
        assert_eq!(intermediates.as_deref(), Some("none"));
        // The step has the IRI its module is said to be loaded from, and the options that
        // trim or annotate a locality module set nothing: read, and nothing left over.
        assert_eq!(output_iri.as_deref(), Some("http://x/o"));
        let steps = parse_command(cmd, "robot");
        assert!(steps.iter().all(|s| s.unrunnable_gaps().is_empty()), "{steps:?}");
        let bot = parse_command("robot extract -i i.owl --method BOT -T t.txt -O http://x/o --imports exclude -o x.owl", "robot");
        assert!(
            bot.iter().any(|s| matches!(s, Step::Op(Op::Extract { exclude_imports: true, output_iri: Some(iri), .. })
                if iri == "http://x/o")),
            "{bot:?}"
        );
        assert!(!bot.iter().chain(&steps).any(|s| matches!(s, Step::Op(Op::Annotate(_)))), "{steps:?} {bot:?}");
        assert!(bot.iter().all(|s| s.gaps().is_empty()), "{bot:?}");
        let ancestors = |cmd: &str| {
            parse_command(cmd, "robot").iter().find_map(|s| match s {
                Step::Op(Op::Template { ancestors, .. }) => Some(*ancestors),
                _ => None,
            })
        };
        assert_eq!(ancestors("robot template -i i.owl -t t.tsv --ancestors -o x.owl"), Some(true));
        assert_eq!(ancestors("robot template -i i.owl -t t.tsv -a -o x.owl"), Some(true));
        assert_eq!(ancestors("robot template -i i.owl -t t.tsv -o x.owl"), Some(false));
        assert!(
            parse_command("robot template -i i.owl -t t.tsv --ancestors true -o x.owl", "robot")
                .iter()
                .any(|s| matches!(s, Step::Refused { message } if message.contains("UNKNOWN ARG ERROR"))),
            "--ancestors true was read"
        );
    }

    #[test]
    fn template_records_its_merge_as_robot_runs_it() {
        let template = |cmd: &str| -> (bool, bool) {
            parse_command(cmd, "robot")
                .iter()
                .find_map(|s| match s {
                    Step::Op(Op::Template { merge, collapse_import_closure, .. }) => {
                        Some((*merge, *collapse_import_closure))
                    }
                    _ => None,
                })
                .expect("a template step")
        };
        assert_eq!(template("robot template -i i.owl -t t.tsv --merge-before -o x.owl"), (true, false));
        assert_eq!(template("robot template -i i.owl -t t.tsv -m --collapse-import-closure true -o x.owl"), (true, true));
        assert_eq!(
            template("robot template -i i.owl -t t.tsv --merge-after annotate --annotation rdfs:comment c -o x.owl"),
            (true, false)
        );
        assert_eq!(
            template("robot template -i i.owl -t t.tsv --merge-after --collapse-import-closure true -o x.owl"),
            (false, false)
        );
        assert_eq!(template("robot template -i i.owl -t t.tsv --collapse-import-closure true -o x.owl"), (false, false));
        assert_eq!(template("robot merge -i i.owl template -t t.tsv --merge-before -o x.owl"), (true, false));
        let annotates = |cmd: &str| parse_command(cmd, "robot").iter().any(|s| matches!(s, Step::Op(Op::Annotate(_))));
        assert!(!annotates("robot template -i i.owl -t t.tsv --merge-before -O http://x/o -V http://x/v -o x.owl"));
        assert!(!annotates("robot template -i i.owl -t t.tsv -M -O http://x/o -o x.owl"));
        assert!(annotates("robot template -i i.owl -t t.tsv -O http://x/o -o x.owl"));
        let steps = parse_command(
            "robot template -i i.owl -t t.tsv -m --include-annotations true --collapse-import-closure false -o x.owl",
            "robot",
        );
        assert!(steps.iter().all(|s| s.unrunnable_gaps().is_empty()), "{steps:?}");
        let refused = |cmd: &str| -> String {
            parse_command(cmd, "robot")
                .iter()
                .find_map(|s| match s {
                    Step::Refused { message } => Some(message.clone()),
                    Step::UnsupportedOptions { options, .. } => Some(options.join(", ")),
                    _ => None,
                })
                .unwrap_or_default()
        };
        assert_eq!(
            refused("robot template -i i.owl -t t.tsv --merge-before --merge-after -o x.owl"),
            "MERGE ERROR merge-before and merge-after cannot be combined"
        );
        assert_eq!(
            refused("robot template -t t.tsv --merge-before -o x.owl"),
            "template: --merge-before has no input ontology to merge into"
        );
        assert_eq!(
            refused("robot template -i i.owl -t t.tsv --merge-before true -o x.owl"),
            "UNKNOWN ARG ERROR unknown command or option: true"
        );
        assert_eq!(
            refused("robot merge -i i.owl template -t t.tsv --merge-after -o mid.owl relax -o x.owl"),
            "--merge-after, --output mid.owl"
        );
        // One that opens the line writes what it generates, and merges into its
        // input opened again, under the line's prefixes.
        let steps =
            parse_command("robot --prefix 'e: http://e.org/' template -i i.owl -t t.tsv --merge-after -o mid.owl relax", "robot");
        assert!(
            matches!(
                &steps[..],
                [
                    Step::Op(Op::Prefixes { .. }),
                    Step::Op(Op::Template { merge: false, .. }),
                    Step::Op(Op::Write { path }),
                    Step::Boundary { input: Some(input), catalog: None },
                    Step::Op(Op::Prefixes { .. }),
                    Step::Op(Op::Template { merge: true, .. }),
                    Step::Op(Op::Relax { .. }),
                ] if path == "mid.owl" && input == "i.owl"
            ),
            "{steps:?}"
        );
    }

    /// A materialize step keeps the reasoner it checks the ontology with, and
    /// whether it only checks it (`-n/--create-new-ontology`).
    #[test]
    fn materialize_records_its_reasoner_and_whether_it_keeps_the_input() {
        let step = |cmd: &str| {
            parse_command(cmd, "robot")
                .iter()
                .find_map(|s| match s {
                    Step::Op(Op::Materialize { reasoner, create_new_ontology, properties, .. }) => {
                        Some((reasoner.clone(), *create_new_ontology, properties.clone()))
                    }
                    _ => None,
                })
                .expect("a materialize step")
        };
        assert_eq!(
            step("robot materialize -i a.owl --reasoner hermit --create-new-ontology true --term BFO:0000050 -o x.owl"),
            (Some("hermit".to_string()), Some(true), vec!["BFO:0000050".to_string()])
        );
        assert_eq!(step("robot materialize -i a.owl -r WHELK -n false -o x.owl"), (Some("WHELK".to_string()), Some(false), vec![]));
        assert_eq!(step("robot materialize -i a.owl --term BFO:0000050 -o x.owl").0, None);
    }

    /// A collapse step records its threshold as the recipe writes it, so one
    /// that is not an integer of at least 2 fails the step rather than
    /// collapsing at the default.
    #[test]
    fn collapse_records_its_threshold_as_written() {
        let threshold = |cmd: &str| {
            parse_command(cmd, "robot")
                .iter()
                .find_map(|s| match s {
                    Step::Op(Op::Collapse { threshold, .. }) => Some(threshold.clone()),
                    _ => None,
                })
                .expect("a collapse step")
        };
        assert_eq!(threshold("robot collapse -i a.owl --threshold 3 -o x.owl"), Some("3".to_string()));
        assert_eq!(threshold("robot collapse -i a.owl -t x -o x.owl"), Some("x".to_string()));
        assert_eq!(threshold("robot collapse -i a.owl --precious EX:1 -o x.owl"), None);
    }

    /// Each command of a chain reads its CURIEs with the prefix options stated
    /// before the first command and its own, and the command after it with the
    /// first alone. `-p` is `--prefix` only where the command has no `-p` of its
    /// own: on `remove` it is `--preserve-structure`.
    #[test]
    fn each_command_reads_with_the_chains_prefix_options_and_its_own() {
        let steps = parse_command(
            "robot --add-prefixes config/context.json template --add-prefixes extra.json \
             -p 'zz: http://example.org/zz#' --template t.tsv \
             annotate --ontology-iri http://example.org/t.owl \
             remove -p false --term zz:A -o t.owl",
            "robot",
        );
        let at = |is: fn(&Op) -> bool| {
            steps
                .iter()
                .position(|s| matches!(s, Step::Op(op) | Step::Partial { op, .. } if is(op)))
                .expect("the command's step")
        };
        let template = at(|op| matches!(op, Op::Template { .. }));
        let annotate = at(|op| matches!(op, Op::Annotate(_)));
        let prefixes: Vec<(usize, Vec<String>, Vec<String>)> = steps
            .iter()
            .enumerate()
            .filter_map(|(k, s)| match s {
                Step::Op(Op::Prefixes { add_prefixes, prefix, .. }) => {
                    Some((k, add_prefixes.clone(), prefix.clone()))
                }
                _ => None,
            })
            .collect();
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            prefixes,
            vec![
                (
                    template - 1,
                    strings(&["config/context.json", "extra.json"]),
                    strings(&["zz: http://example.org/zz#"])
                ),
                (annotate - 1, strings(&["config/context.json"]), vec![]),
            ],
            "{steps:?}"
        );
    }

    /// A command run from its own command line is given the options stated before the
    /// first command ahead of its own, and no step beside it says them again. The command
    /// after one that hands on an ontology it has written is told them afresh.
    #[test]
    fn a_command_run_from_its_own_line_is_given_the_chains_prefix_options() {
        let said = |line: &str| -> Vec<String> {
            parse_command(line, "robot")
                .iter()
                .filter_map(|s| match s {
                    Step::OwlmakeCli { name, args, .. } => Some(format!("{name} {}", args.join(" "))),
                    Step::Op(Op::Prefixes { prefix, .. }) => Some(format!("prefixes {}", prefix.join(" "))),
                    Step::Op(Op::Annotate(_)) => Some("annotate".to_string()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            said("robot --noprefixes --prefixes p.json report --prefix 'f: http://f.org/' -i x.owl -o r.tsv"),
            ["report --prefixes p.json --noprefixes --prefix f: http://f.org/ --input x.owl --output r.tsv"]
        );
        assert_eq!(
            said("robot --prefix 'e: http://e.org/' annotate -i x.owl -a e:p v export --header ID --export x.csv annotate -a e:p w"),
            ["prefixes e: http://e.org/", "annotate", "export --prefix e: http://e.org/ --header ID --export x.csv", "annotate"]
        );
        assert_eq!(
            said("robot --prefix 'e: http://e.org/' annotate -i x.owl -a e:p v explain --axiom a --explanation w.md annotate -a e:p w"),
            [
                "prefixes e: http://e.org/",
                "annotate",
                "explain --prefix e: http://e.org/ --axiom a --explanation w.md",
                "prefixes e: http://e.org/",
                "annotate"
            ]
        );
    }

    /// `filter --axioms internal` judges each axiom's subjects against the
    /// `--base-iri` namespaces, so the plan carries them: without them no axiom
    /// is internal, and `--axioms external` takes every one.
    #[test]
    fn filter_records_its_base_iris() {
        let steps = parse_command(
            "robot filter -i x.owl --base-iri http://purl.obolibrary.org/obo/X_ \
             --base-iri http://purl.obolibrary.org/obo/x# --axioms internal -o y.owl",
            "robot",
        );
        let spec = steps
            .iter()
            .find_map(|s| match s {
                Step::Op(Op::Filter(f)) => Some(f),
                _ => None,
            })
            .expect("a filter step owlmake runs");
        assert_eq!(
            spec.base_iri,
            vec!["http://purl.obolibrary.org/obo/X_", "http://purl.obolibrary.org/obo/x#"]
        );
    }

    /// Every option `remove` and `filter` share reaches the step, spelt long or
    /// short, its values in recipe order, and a filter's `-O` with them.
    #[test]
    fn remove_and_filter_record_every_option() {
        let options = "-t A --term B -T t.txt -n C --include-term D -N i.txt --include-terms j.txt \
                       -e E --exclude-term F -E e.txt -s parents --select 'self children' -a subclass \
                       --axioms logical --base-iri http://example.org/x_ -r false -S true -p false \
                       --allow-punning true -d rdfs:comment --drop-axiom-annotations 'IAO:0000115=~^x'";
        let want = SelectionSpec {
            terms: vec!["A".into(), "B".into()],
            term_files: vec!["t.txt".into()],
            include_terms: vec!["C".into(), "D".into()],
            include_term_files: vec!["i.txt".into(), "j.txt".into()],
            exclude_terms: vec!["E".into(), "F".into()],
            exclude_term_files: vec!["e.txt".into()],
            selects: vec!["parents".into(), "self children".into()],
            axioms: vec!["subclass".into(), "logical".into()],
            base_iri: vec!["http://example.org/x_".into()],
            trim: Some(false.into()),
            signature: Some(true.into()),
            preserve_structure: Some(false.into()),
            allow_punning: Some(true.into()),
            drop_axiom_annotations: vec!["rdfs:comment".into(), "IAO:0000115=~^x".into()],
            ontology_iri: None,
        };
        let steps = parse_command(&format!("robot remove -i x.owl {options} -o y.owl"), "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Remove(spec)) if spec == &want)),
            "{steps:?}"
        );
        let steps = parse_command(&format!("robot filter -i x.owl {options} -O http://example.org/y.owl -o y.owl"), "robot");
        let want = SelectionSpec { ontology_iri: Some("http://example.org/y.owl".into()), ..want };
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Filter(spec)) if spec == &want)),
            "{steps:?}"
        );
    }

    /// A command reads its options as the line gives them: a token that is no
    /// option is a value (`--format --csv`), a switch of extract or reduce is on
    /// for `true` or `yes` in any case and off for anything else, and a
    /// redirection is the shell's.
    #[test]
    fn a_command_reads_its_options_as_the_line_gives_them() {
        let steps = parse_command("robot query --input x.owl --format --csv --query q.sparql out.csv 2>/dev/null", "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Query { format, selects, .. })
                if format.as_deref() == Some("--csv") && selects == &[("q.sparql".to_string(), "out.csv".to_string())])),
            "{steps:?}"
        );
        for (value, on) in [("Yes", true), (" TRUE ", true), ("on", false)] {
            let line = format!("robot extract -i x.owl --method BOT -T t.txt --force '{value}' -o y.owl");
            let steps = parse_command(&line, "robot");
            assert!(steps.iter().any(|s| matches!(s, Step::Op(Op::Extract { force, .. }) if *force == on)), "{line}: {steps:?}");
        }
        let steps = parse_command("robot reduce -i x.owl -p yes --named-classes-only TRUE -s True -o y.owl", "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Reduce {
                preserve_annotated_axioms: true,
                named_classes_only: true,
                include_subproperties: Some(true),
                ..
            }))),
            "{steps:?}"
        );
        let steps = parse_command("robot reduce -i x.owl -o y.owl", "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Reduce {
                preserve_annotated_axioms: false,
                named_classes_only: false,
                include_subproperties: None,
                ..
            }))),
            "{steps:?}"
        );
        let steps = parse_command(
            "robot --catalog c.xml merge -i a.owl -I http://example.org/b.owl -d true -a true --annotate-derived-from false -o y.owl",
            "robot",
        );
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Merge {
                inputs,
                inputs_matching,
                collapse_import_closure: None,
                include_annotations: true,
                annotate_defined_by: true,
                annotate_derived_from: false,
                catalog: None,
            }) if inputs == &["a.owl", "http://example.org/b.owl"] && inputs_matching.is_empty())),
            "{steps:?}"
        );
        // The files a pattern matches are known when the command runs, so the
        // step states the pattern: the first, as the command reads one.
        let steps =
            parse_command("robot merge -i a.owl --inputs 'parts/*.owl' --inputs 'more/*.owl' -o y.owl", "robot");
        assert!(steps.iter().all(|s| s.unrunnable_gaps().is_empty()), "{steps:?}");
        assert!(
            matches!(steps.first(), Some(Step::Op(Op::Merge { inputs, inputs_matching, .. }))
                if inputs == &["a.owl"] && inputs_matching == &["parts/*.owl"]),
            "{steps:?}"
        );
        // With no other input the first file it matches is what the chain opens.
        let steps = parse_command("robot merge --inputs 'parts/*.owl' -o y.owl", "robot");
        assert!(
            matches!(steps.as_slice(), [Step::Boundary { input: None, .. }, Step::Op(Op::Merge { inputs, inputs_matching, .. }), _]
                if inputs.is_empty() && inputs_matching == &["parts/*.owl"]),
            "{steps:?}"
        );
    }

    /// An option a command is given that its step does not read is a gap that
    /// names it, and a line its commands cannot read is refused with the
    /// message that says why.
    #[test]
    fn an_option_no_step_reads_is_named_and_an_unreadable_line_refused() {
        let steps = parse_command("robot reason -i x.owl --preserve-annotated-axioms true -o y.owl", "robot");
        let gaps: Vec<String> = steps.iter().flat_map(Step::unrunnable_gaps).collect();
        assert_eq!(
            gaps,
            ["unsupported option `reason --preserve-annotated-axioms true`"],
            "{steps:?}"
        );
        for (line, message) in [
            ("robot convert -i x.owl --no-check -o y.obo", "UNKNOWN ARG ERROR unknown command or option: --no-check"),
            ("robot convert -i x.owl y.obo", "UNKNOWN ARG ERROR unknown command or option: y.obo"),
            ("robot remove -i x.owl --term", "Missing argument for option: t"),
            ("robot convert -i x.owl -f obo annotate -O http://x.org/z -o y.owl", "OUTPUT ERROR an output file is required"),
            ("robot merge -i x.owl -o y.owl convert", "OUTPUT ERROR an output file is required"),
        ] {
            let steps = parse_command(line, "robot");
            assert!(
                matches!(steps.last(), Some(Step::Refused { message: m }) if m == message),
                "{line}: {steps:?}"
            );
        }
        // owlmake's own options are read with ROBOT's.
        let steps = parse_command("robot reason -i x.owl --axiom-generators PropertyAssertion --properties ex:p -o y.owl", "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Reason { properties, .. }) if properties == &["ex:p"])),
            "{steps:?}"
        );
        assert!(steps.iter().all(|s| s.unrunnable_gaps().is_empty()), "{steps:?}");
    }

    /// The command that opens a line works on the ontology it names, so one that
    /// names none is refused by its name, whatever the commands after it name.
    /// `template` makes its ontology and `export-prefixes` reads none.
    #[test]
    fn a_line_that_opens_with_no_input_is_refused_by_name() {
        for (line, command) in [
            ("robot convert -o y.owl", "convert"),
            ("robot annotate --ontology-iri http://ex.org/x -o y.owl", "annotate"),
            ("robot reason relax reduce -o y.owl", "reason"),
            ("robot query --query q.rq out.csv", "query"),
            ("robot verify --queries q.rq", "verify"),
            ("robot report -o r.tsv", "report"),
            ("robot export --header ID --export e.csv", "export"),
            ("robot --catalog c.xml remove --term ex:A -o y.owl", "remove"),
            ("robot convert -o x.owl annotate -i a.owl -o y.owl", "convert"),
        ] {
            let steps = parse_command(line, "robot");
            assert!(
                matches!(steps.as_slice(), [Step::Refused { message }]
                    if *message == format!("{command}: MISSING INPUT ERROR an --input is required")),
                "{line}: {steps:?}"
            );
        }
        for (line, command) in [("robot merge -o y.owl", "merge"), ("robot unmerge -o y.owl", "unmerge")] {
            let steps = parse_command(line, "robot");
            assert!(
                matches!(steps.as_slice(), [Step::Refused { message }]
                    if *message == format!("{command}: MISSING INPUT ERROR at least one --input is required")),
                "{line}: {steps:?}"
            );
        }
        for line in [
            "robot template --template t.tsv annotate --ontology-iri http://ex.org/x -o y.owl",
            "robot export-prefixes -o p.json",
            "robot merge -I http://ex.org/a.owl reason -o y.owl",
            "robot convert --input=a.owl -o y.owl",
        ] {
            let steps = parse_command(line, "robot");
            assert!(steps.iter().all(|s| !matches!(s, Step::Refused { .. })), "{line}: {steps:?}");
        }
    }

    /// A switch is read as its command reads it. One the command reads as
    /// `true` or `false` exactly refuses any other value where the command
    /// reads it, and the first such switch the command reads names the
    /// refusal; `remove` and `filter` read theirs only once something is
    /// selected, so their steps carry the text. One read leniently is on for
    /// `true` or `yes` in any case and off for anything else.
    #[test]
    fn a_switch_is_read_as_its_command_reads_it() {
        let refused = |line: &str| match parse_command(line, "robot").last() {
            Some(Step::Refused { message }) => message.clone(),
            other => panic!("{line}: expected a refusal, got {other:?}"),
        };
        for (line, switch) in [
            ("robot annotate -i x.owl --annotation rdfs:comment c --interpolate yes -o y.owl", "interpolate"),
            ("robot merge -i a.owl --collapse-import-closure TRUE -o y.owl", "collapse-import-closure"),
            ("robot merge -i a.owl --annotate-defined-by True --include-annotations 1 -o y.owl", "include-annotations"),
            ("robot convert -i x.owl --check FALSE -o y.obo", "check"),
            ("robot extract -i x.owl -m BOT -t ex:A --copy-ontology-annotations yes -o y.owl", "copy-ontology-annotations"),
            ("robot relax -i x.owl --exclude-named-classes 1 -o y.owl", "exclude-named-classes"),
            ("robot rename -i x.owl --mappings m.tsv --allow-duplicates yes -o y.owl", "allow-duplicates"),
            ("robot repair -i x.owl --invalid-references yes -o y.owl", "invalid-references"),
            ("robot template -t t.tsv --include-annotations nope -o y.owl", "include-annotations"),
            ("robot query -i x.owl --use-graphs True --query q.rq out.csv", "use-graphs"),
            ("robot query -i x.owl --update u.ru --temporary-file yes -o y.owl", "temporary-file"),
            ("robot query -i x.owl --tdb true --keep-tdb-mappings yes --query q.rq out.csv", "keep-tdb-mappings"),
        ] {
            assert_eq!(refused(line), format!("BOOLEAN VALUE ERROR arg for {switch} must be true or false"), "{line}");
        }
        // Where the command does not read a switch, the switch says nothing.
        for line in [
            "robot query -i x.owl --tdb true --use-graphs nope --query q.rq out.csv",
            "robot query -i x.owl --update u.ru --use-graphs nope --tdb maybe -o y.owl",
        ] {
            let steps = parse_command(line, "robot");
            assert!(steps.iter().all(|s| !matches!(s, Step::Refused { .. }) && s.unrunnable_gaps().is_empty()), "{line}: {steps:?}");
        }
        let steps = parse_command("robot query -i x.owl --tdb true --use-graphs true --query q.rq out.csv", "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Query { use_graphs: false, tdb: true, .. }))),
            "{steps:?}"
        );
        let steps = parse_command("robot repair -i x.owl --invalid-references false --merge-axiom-annotations true -o y.owl", "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Repair { invalid_references: false, merge_axiom_annotations: true, .. }))),
            "{steps:?}"
        );
        // `repair` migrates whenever it does not merge, and carries the annotation
        // properties it moves and the IRI its ontology is said to be loaded from.
        let steps = parse_command(
            "robot repair -i x.owl -r false -a oboInOwl:hasDbXref --annotation-property rdfs:comment -A props.txt \
             -O http://example.org/y.owl -o y.owl",
            "robot",
        );
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Repair {
                invalid_references: true,
                merge_axiom_annotations: false,
                annotation_properties,
                annotation_properties_file: Some(file),
                output_iri: Some(iri),
            }) if annotation_properties == &["oboInOwl:hasDbXref", "rdfs:comment"]
                && file == "props.txt"
                && iri == "http://example.org/y.owl")),
            "{steps:?}"
        );
        assert!(
            !steps.iter().any(|s| matches!(s, Step::Op(Op::Annotate(_)) | Step::UnsupportedOptions { .. })),
            "{steps:?}"
        );
        // `remove` and `filter` carry the text to where they read it.
        let steps = parse_command("robot remove -i x.owl --term ex:A --trim TRUE --allow-punning yes -o y.owl", "robot");
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Remove(spec))
                if spec.trim == Some(Switch::Text("TRUE".into())) && spec.allow_punning == Some(Switch::Text("yes".into())))),
            "{steps:?}"
        );
        // Read leniently.
        let steps = parse_command(
            "robot reason -i x.owl --exclude-owl-thing Yes --annotate-inferred-axioms nope --create-new-ontology TRUE -o y.owl",
            "robot",
        );
        assert!(
            steps.iter().any(|s| matches!(s, Step::Op(Op::Reason {
                exclude_owl_thing: Some(true),
                annotate_inferred_axioms: Some(false),
                create_new_ontology: Some(true),
                ..
            }))),
            "{steps:?}"
        );
        let steps = parse_command("robot template -t t.tsv --force YES -o y.owl", "robot");
        assert!(steps.iter().any(|s| matches!(s, Step::Op(Op::Template { force: true, .. }))), "{steps:?}");
        // A switch no step reads is no gap when it asks for what the step does
        // without it.
        let steps = parse_command("robot relax -i x.owl --exclude-named-classes true --enforce-obo-format false -o y.owl", "robot");
        assert!(steps.iter().all(|s| s.unrunnable_gaps().is_empty()), "{steps:?}");
        let gaps: Vec<String> = parse_command("robot relax -i x.owl --enforce-obo-format true -o y.owl", "robot")
            .iter()
            .flat_map(Step::unrunnable_gaps)
            .collect();
        assert_eq!(gaps, ["unsupported option `relax --enforce-obo-format true`"]);
    }

    /// A tolerated ontology command is an op that may fail, not a command line.
    ///
    /// EFO's mondo import excludes HGNC terms with a query whose failure the
    /// recipe walks past. The redirection and the `|| true` around it are the
    /// shell's, and neither changes what the command does, so both are read and
    /// the query itself is what the plan names.
    #[test]
    fn a_tolerated_robot_command_is_parsed_and_marked_may_fail() {
        let steps = parse_command(
            "bin/robot query -i imports/mondo_import.owl.tmp.owl \
             -q ../sparql/hgnc_terms.sparql imports/mondo_import.owl.hgnc.tsv \
             2>/dev/null || true",
            "bin/robot",
        );
        let cmd = steps
            .iter()
            .find_map(|s| match s {
                Step::MayFail(cmd) => Some(cmd.as_slice()),
                _ => None,
            })
            .expect("the tolerated command is a step that may fail");
        match cmd {
            // The line names no catalog, and its file is in another folder.
            [Step::Boundary { input: Some(input), catalog: Some(catalog) }, Step::Op(Op::Query { selects, .. })] => {
                assert_eq!((input.as_str(), catalog.as_str()), ("imports/mondo_import.owl.tmp.owl", CATALOG_BESIDE_EACH));
                assert_eq!(
                    selects,
                    &[(
                        "../sparql/hgnc_terms.sparql".to_string(),
                        "imports/mondo_import.owl.hgnc.tsv".to_string()
                    )]
                );
            }
            other => panic!("expected a native query, got {other:?}"),
        }
        assert!(
            !steps.iter().any(|s| matches!(s, Step::Shell { .. })),
            "nothing is left for a shell — and so nothing names a robot binary"
        );
    }

    /// A tolerated command is one step that holds everything the command does:
    /// `merge … -o $@ || true` is a merge and a write of the target, and a
    /// merge that fails ends the command before the write.
    #[test]
    fn a_tolerated_command_is_one_step_holding_all_it_does() {
        let steps = parse_command("robot merge -i a.owl -i missing.owl -o c20.owl || true", "robot");
        let [Step::MayFail(cmd)] = steps.as_slice() else {
            panic!("the command is not one step that may fail: {steps:?}")
        };
        assert!(
            matches!(
                cmd.as_slice(),
                [Step::Op(Op::Merge { inputs, .. }), Step::Op(Op::Write { path })]
                    if inputs == &["a.owl", "missing.owl"] && path == "c20.owl"
            ),
            "the command's merge and write are not its steps: {cmd:?}"
        );
    }

    /// A robot command after another in a tolerated list opens over its own
    /// input, and reading it is that command's first step: a missing input is
    /// the tolerated list's failure, not the line's.
    #[test]
    fn a_later_command_of_a_tolerated_list_reads_its_own_input() {
        let steps = parse_command(
            "robot convert -i a.owl -o t.owl && robot convert -i missing.owl -o x.owl || true",
            "robot",
        );
        let [Step::MayFail(cmd)] = steps.as_slice() else {
            panic!("the list is not one step that may fail: {steps:?}")
        };
        assert!(
            matches!(
                cmd.as_slice(),
                [
                    Step::Op(Op::Convert { output: Some(first), .. }),
                    Step::Boundary { input: Some(input), .. },
                    Step::Op(Op::Convert { output: Some(out), .. })
                ] if first == "t.owl" && input == "missing.owl" && out == "x.owl"
            ),
            "the list's second command does not open over its own input: {cmd:?}"
        );
    }

    /// `&&` and `||` bind alike and group from the left, so an `|| true` lets
    /// the whole list before it fail: the commands of `a && b || true` are one
    /// that may fail, held as its steps where owlmake runs them all and as the
    /// line where a shell runs any. A `;` ends a list and lets it fail, and so
    /// does an `|| true`, past which what `&&` joins on always runs.
    #[test]
    fn an_or_true_lets_the_whole_list_before_it_fail() {
        fn shown(steps: &[Step]) -> Vec<String> {
            steps
                .iter()
                .map(|s| match s {
                    Step::MayFail(cmd) => format!("may fail: {}", shown(cmd).join(", ")),
                    Step::Shell { command, .. } => format!("sh: {command}"),
                    Step::OrElse { steps, command, .. } => format!("{{{}}} || {command}", shown(steps).join(", ")),
                    other => other.label(),
                })
                .collect()
        }
        for (line, expected) in [
            ("mkdir a && mkdir b || true", &["may fail: mkdir a, mkdir b"][..]),
            ("mkdir a && mkdir b && mkdir c || :", &["may fail: mkdir a, mkdir b, mkdir c"]),
            ("mkdir a && ./b.sh || true", &["sh: mkdir a && ./b.sh || true"]),
            ("./a.sh && mkdir b || true", &["sh: ./a.sh && mkdir b || true"]),
            ("mkdir a ; mkdir b && mkdir c || true", &["may fail: mkdir a", "may fail: mkdir b, mkdir c"]),
            ("mkdir a || true && mkdir b || true", &["may fail: mkdir a", "may fail: mkdir b"]),
            ("mkdir a && mkdir b || true && mkdir c", &["may fail: mkdir a, mkdir b", "mkdir c"]),
            ("mkdir a || mkdir b && mkdir c || true", &["sh: mkdir a || mkdir b && mkdir c || true"]),
            ("mkdir a || true || mkdir b || true", &["sh: mkdir a || true || mkdir b || true"]),
            // So does one after a list whose last command does nothing.
            ("mkdir a && true || true", &["may fail: mkdir a"]),
            ("mkdir a && mkdir b && : || true", &["may fail: mkdir a, mkdir b"]),
            ("mkdir a ; mkdir b && true || :", &["may fail: mkdir a", "may fail: mkdir b"]),
            ("true || true", &["sh: true || true"]),
            // A command that is no no-op answers for the list the same way.
            ("mkdir a && mkdir b || touch c", &["{mkdir a, mkdir b} || touch c"]),
            ("mkdir a || mkdir b && mkdir c", &["{mkdir a} || mkdir b", "mkdir c"]),
            ("mkdir a || mkdir b || touch c", &["{{mkdir a} || mkdir b} || touch c"]),
            ("mkdir a || touch b ; mkdir c", &["may fail: {mkdir a} || touch b", "mkdir c"]),
            ("mkdir a || true && mkdir b || touch c", &["may fail: mkdir a", "{mkdir b} || touch c"]),
            // Nothing before it can fail, so it never runs.
            ("true || touch c", &["sh: true || touch c"]),
            // The shell goes on past an `a` that fails.
            ("mkdir a ; mkdir b || touch c", &["sh: mkdir a ; mkdir b || touch c"]),
        ] {
            assert_eq!(shown(&parse_command(line, "robot")), expected, "{line}");
        }
    }

    /// A tolerated command owlmake does NOT implement stays one shell command.
    ///
    /// MONDO's OMIM-gene check is a pipeline of text tools whose `grep` exits 1
    /// when it matches nothing — the passing case. Taking it apart would buy
    /// nothing and cost the shell's own short-circuiting.
    #[test]
    fn a_tolerated_shell_pipeline_is_left_whole() {
        let steps = parse_command(
            "grep -Ff $< mondo-edit.obo | grep '^xref' > omim.txt || true",
            "robot",
        );
        assert!(
            matches!(steps.as_slice(), [Step::Shell { command, .. }] if command.ends_with("|| true")),
            "expected one tolerated shell command, got {steps:?}"
        );
    }

    /// A command later in a chain opens the documents it names by the catalog it names, or
    /// by the conventional one, and its step says which where that is not the catalog the
    /// chain opened by. One ahead of the chain is every command's, and a command that opens
    /// nothing does nothing with its own.
    #[test]
    fn a_later_command_states_the_catalog_it_opens_documents_by() {
        let stated = |line: &str| -> Option<String> {
            let steps = parse_command(line, "robot");
            assert!(steps.iter().all(|s| s.unrunnable_gaps().is_empty()), "{line}: {steps:?}");
            steps.iter().rev().find_map(|s| match s {
                Step::Op(Op::Merge { catalog, .. } | Op::Unmerge { catalog, .. }) => Some(catalog.clone()),
                _ => None,
            })?
        };
        for command in ["merge", "unmerge"] {
            for opened in ["-i b.owl", "--inputs 'b*.owl'"] {
                for (line, catalog) in [
                    (format!("robot merge -i a.owl {command} --catalog c.xml {opened} -o out.owl"), Some("c.xml")),
                    (format!("robot merge --catalog c.xml -i a.owl {command} {opened} -o out.owl"), Some("catalog-v001.xml")),
                    (format!("robot merge --catalog c.xml -i a.owl {command} --catalog c.xml {opened} -o out.owl"), None),
                    (format!("robot merge -i a.owl {command} {opened} -o out.owl"), None),
                    (format!("robot --catalog c.xml merge -i a.owl {command} --catalog d.xml {opened} -o out.owl"), None),
                    (format!("robot {command} --catalog c.xml {opened} -o out.owl"), None),
                ] {
                    assert_eq!(stated(&line).as_deref(), catalog, "{line}");
                }
            }
        }
        assert_eq!(stated("robot merge -i a.owl reduce --catalog c.xml -o out.owl"), None);
    }

    /// An IRI that a command opens is found by the catalog the line names, ahead of the
    /// command or as its own. A line that names none runs as it is written, and one that
    /// opens files alone does not, nor one whose command is handed an ontology and reads no
    /// `--input-iri`.
    #[test]
    fn a_line_that_opens_an_iri_by_no_catalog_runs_as_it_is_written() {
        for (line, launcher, as_written) in [
            ("robot convert -I http://x.org/a.owl -o y.owl", "robot --catalog c.xml", true),
            ("robot merge -i a.owl --input-iri http://x.org/b.owl -o y.owl", "robot --catalog c.xml", true),
            ("robot relax -i a.owl unmerge -I http://x.org/b.owl -o y.owl", "robot --catalog c.xml", true),
            ("robot --catalog c.xml convert -I http://x.org/a.owl -o y.owl", "robot --catalog c.xml", false),
            ("robot --catalog c.xml merge -i a.owl -I http://x.org/b.owl -o y.owl", "robot", false),
            ("robot convert --catalog d.xml -I http://x.org/a.owl -o y.owl", "robot --catalog c.xml", false),
            ("robot convert -i a.owl -o y.owl", "robot --catalog c.xml", false),
            ("robot relax -i a.owl reduce -I http://x.org/b.owl -o y.owl", "robot --catalog c.xml", false),
        ] {
            let steps = parse_command(line, launcher);
            assert_eq!(matches!(&steps[..], [Step::Shell { command, .. }] if command == line), as_written, "{line}: {steps:?}");
        }
    }

    /// `unmerge` subtracts each ontology it is given, one step for each, and
    /// takes every `--input` before every `--input-iri`. When it opens the
    /// chain, its first input is the ontology the chain opens with, and the
    /// others are subtracted from it.
    #[test]
    fn unmerge_subtracts_every_input_but_the_one_its_chain_opens_with() {
        for (line, subtracted) in [
            ("robot unmerge -i a.owl --inputs 'b*.owl' -o out.owl", &[Some("matching b*.owl")][..]),
            ("robot unmerge --inputs 'b*.owl' --inputs 'c*.owl' -i a.owl -i d.owl -o out.owl", &[Some("d.owl"), Some("matching b*.owl")]),
            ("robot unmerge --inputs 'b*.owl' -o out.owl", &[Some("matching b*.owl")]),
            ("robot merge -i a.owl unmerge --inputs 'b*.owl' -o out.owl", &[Some("matching b*.owl")]),
            ("robot unmerge -i a.owl -i b.owl -o out.owl", &[Some("b.owl")]),
            ("robot unmerge -i a.owl -i b.owl -i c.owl -o out.owl", &[Some("b.owl"), Some("c.owl")]),
            ("robot unmerge -i a.owl -i a.owl -o out.owl", &[Some("a.owl")]),
            ("robot unmerge -i a.owl -o out.owl", &[None]),
            ("robot --catalog c.xml unmerge -i a.owl -I http://x.org/b.owl -o out.owl", &[Some("http://x.org/b.owl")]),
            ("robot merge -i a.owl unmerge -i b.owl -i c.owl -o out.owl", &[Some("b.owl"), Some("c.owl")]),
            ("robot --catalog c.xml merge -i a.owl unmerge -I http://x.org/b.owl -i c.owl -o out.owl", &[Some("c.owl"), Some("http://x.org/b.owl")]),
        ] {
            let steps = parse_command(line, "robot");
            let found: Vec<Option<String>> = steps
                .iter()
                .filter_map(|s| match s {
                    Step::Op(Op::Unmerge { second_input, matching, .. }) => {
                        Some(second_input.clone().or_else(|| matching.as_ref().map(|pattern| format!("matching {pattern}"))))
                    }
                    _ => None,
                })
                .collect();
            let found: Vec<Option<&str>> = found.iter().map(Option::as_deref).collect();
            assert_eq!(found, subtracted, "`{line}`: the ontologies its unmerge steps subtract");
            assert!(steps.iter().all(|s| s.unrunnable_gaps().is_empty()), "`{line}`: {steps:?}");
        }
    }
}

#[cfg(test)]
mod shell_state_tests {
    use super::*;

    /// A part that changes the shell, or reads what an earlier part left, ties
    /// the line to one shell.
    #[test]
    fn parts_that_share_the_shell_are_seen() {
        for line in [
            "mkdir -p sub && cd sub && pwd > ../where.txt",
            "mkdir -p sub; cd sub; pwd > ../out.txt",
            "export x=1 && sh -c 'echo x=$x' > out.txt",
            "x=1; echo $x > out.txt",
            "false; echo $? > out.txt",
            "umask 077 && touch secret",
            "set -e; false; touch never",
            "f() { touch $1; }; f made",
            "{ cd sub; } && touch here",
            "-cd sub && touch here",
            "sleep 1 & touch a",
            "grep '^ERROR' hp_report && exit -1 || echo \"No errors\"",
            "command cd sub && ls",
        ] {
            assert!(shares_shell_state(line), "{line}");
        }
    }

    /// Parts that only run commands do not, whatever their arguments say.
    #[test]
    fn independent_parts_are_not() {
        for line in [
            "mkdir -p a/b && touch a/b/c.txt ; touch a/d.txt",
            "robot convert -i x.owl -o y.owl && cp y.owl z.owl",
            "grep -v cd notes.txt > out.txt || true",
            "echo cd export set > words.txt && cat words.txt",
            "X=1 make y && touch done",
            "robot report -i x.owl --fail-on none -o r.tsv 2>&1 > log.txt && cat log.txt",
            "( cd sub && make x )",
            "cd sub",
            "echo '$?' > literal.txt && cat literal.txt",
        ] {
            assert!(!shares_shell_state(line), "{line}");
        }
    }

    /// A command holding a shell expansion is recorded as the command line it
    /// is, whatever its program: an op or a native file operation would keep
    /// `$X` as written.
    #[test]
    fn ingest_leaves_an_expansion_to_the_shell() {
        for line in ["echo $HOME > home.txt", "robot convert -i $SRC -o out.owl"] {
            match parse_command(line, "robot").as_slice() {
                [Step::Shell { command, .. }] => assert_eq!(command, line),
                other => panic!("{line}: expected one shell step, got {other:?}"),
            }
        }
        assert!(matches!(parse_command("echo '$HOME' > literal.txt", "robot").as_slice(), [Step::File(_)]));
    }

    /// Ingest keeps such a line one shell step, so the plan does not split what
    /// the shell would have shared.
    #[test]
    fn ingest_keeps_a_shared_line_whole() {
        let line = "cd src/patterns && make test";
        match parse_command(line, "robot").as_slice() {
            [Step::Shell { command, requires, .. }] => {
                assert_eq!(command, line);
                assert!(requires.is_empty(), "{requires:?}");
            }
            other => panic!("expected one shell step, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod compound_command_tests {
    use super::*;

    fn parts(line: &str) -> Vec<(String, Option<ShellSep>)> {
        split_shell_seq(line).into_iter().map(|(p, sep)| (p.trim().to_string(), sep)).collect()
    }

    /// A separator in quotes or behind a backslash separates nothing, and a quote behind a
    /// backslash neither opens nor closes any.
    #[test]
    fn a_separator_that_is_text_ends_no_command() {
        use crate::build::recipe::split_pipe;
        for whole in [
            r"find . -exec echo {} \; -print",
            r#"echo "a \"b; c && d || e | f\" g""#,
            r"echo a\; b \&\& c \|\| d \| e",
            r"echo it\'s\;",
            r#"echo "$(echo "a; b | c")""#,
            "echo `echo 'a; b'` ${X:-c; d | e}",
            r#"sed 's/x/"; |/' a"#,
        ] {
            assert_eq!(parts(whole), [(whole.to_string(), None)]);
            assert_eq!(split_pipe(whole), [whole]);
            assert_eq!(split_semicolons(whole), [whole]);
        }
        // In single quotes a backslash is a character like any other, and one behind a
        // backslash quotes nothing.
        for (line, first, second) in
            [(r"echo 'a\'; b", r"echo 'a\'", "b"), (r#"echo "a \\"; b"#, r#"echo "a \\""#, "b"), (r"echo \\; b", r"echo \\", "b")]
        {
            assert_eq!(parts(line), [(first.to_string(), Some(ShellSep::Semi)), (second.to_string(), None)]);
            assert_eq!(split_pipe(&line.replace(';', "|")), [first, " b"]);
        }
    }

    /// The statements of an `if` end where the shell ends them: not in a group, a loop or a
    /// `case` inside it.
    #[test]
    fn an_if_holds_whole_groups_and_loops() {
        assert_eq!(
            split_semicolons("if a; then for i in 1 2; do b; done > c && d; (e; f); else { g; h; }; case x in x) i;; esac; fi"),
            [
                "if a",
                "then for i in 1 2; do b; done > c && d",
                "(e; f)",
                "else { g; h; }",
                "case x in x) i;; esac",
                "fi",
            ]
        );
    }

    /// A compound command is one command of the line wherever it stands, and
    /// the separators around it are the line's.
    #[test]
    fn a_compound_command_is_one_part_of_its_line() {
        use ShellSep::{And, Or, Semi};
        for (line, expected) in [
            (
                "a && for f in x y ; do b ; c ; done && d",
                vec![("a", Some(And)), ("for f in x y ; do b ; c ; done", Some(And)), ("d", None)],
            ),
            (
                "a ; while read l ; do b ; done < list.txt || c",
                vec![("a", Some(Semi)), ("while read l ; do b ; done < list.txt", Some(Or)), ("c", None)],
            ),
            (
                "a && until test -f x ; do b ; done ; c",
                vec![("a", Some(And)), ("until test -f x ; do b ; done", Some(Semi)), ("c", None)],
            ),
            (
                "a && if [ -f x ] ; then b ; elif c ; then d ; else e ; fi && f",
                vec![("a", Some(And)), ("if [ -f x ] ; then b ; elif c ; then d ; else e ; fi", Some(And)), ("f", None)],
            ),
            (
                "a && case $x in *.owl) b ; c ;; *) d ;; esac && e",
                vec![("a", Some(And)), ("case $x in *.owl) b ; c ;; *) d ;; esac", Some(And)), ("e", None)],
            ),
            // Nested, the inner `done` ends the inner loop.
            (
                "a && for i in 1 2 ; do for j in 3 4 ; do b ; done ; c ; done && d",
                vec![("a", Some(And)), ("for i in 1 2 ; do for j in 3 4 ; do b ; done ; c ; done", Some(And)), ("d", None)],
            ),
            (
                "a && for f in x ; do if [ -s $f ] ; then b ; fi ; done && c",
                vec![("a", Some(And)), ("for f in x ; do if [ -s $f ] ; then b ; fi ; done", Some(And)), ("c", None)],
            ),
            // Inside a group, and holding a substitution.
            (
                "a || { for f in x ; do b ; done ; exit 1 ; }",
                vec![("a", Some(Or)), ("{ for f in x ; do b ; done ; exit 1 ; }", None)],
            ),
            (
                "a && for f in $(ls q) ; do echo $(basename $f) ; done && b",
                vec![("a", Some(And)), ("for f in $(ls q) ; do echo $(basename $f) ; done", Some(And)), ("b", None)],
            ),
            // A reserved word that is an argument, or quoted, opens and closes nothing.
            (
                "echo for while if case && echo done fi esac ; b",
                vec![("echo for while if case", Some(And)), ("echo done fi esac", Some(Semi)), ("b", None)],
            ),
            (
                "a && for f in x ; do echo done \"; done\" ; done && b",
                vec![("a", Some(And)), ("for f in x ; do echo done \"; done\" ; done", Some(And)), ("b", None)],
            ),
        ] {
            let expected: Vec<(String, Option<ShellSep>)> =
                expected.into_iter().map(|(p, sep)| (p.to_string(), sep)).collect();
            assert_eq!(parts(line), expected, "{line}");
        }
    }

    /// MONDO's QC document: a loop between two commands of an `&&` chain. The
    /// commands on either side are read on their own, and the loop reaches its
    /// step whole.
    #[test]
    fn a_loop_in_a_chain_is_one_step() {
        let the_loop = "for file in q/*.sparql ; do echo \"### \" $(basename ${file}) >> doc.md ; cat ${file} >> doc.md ; done";
        let line = format!("echo \"# QC\" > doc.md && {the_loop} && echo \"end\" >> doc.md");
        match parse_command(&line, "robot").as_slice() {
            [Step::File(FileOp::Print { .. }), Step::Shell { command, requires, .. }, Step::File(FileOp::Print { .. })] => {
                assert_eq!(command, the_loop);
                assert!(requires.is_empty(), "{requires:?}");
            }
            other => panic!("expected print, the loop, print: got {other:?}"),
        }
    }

    /// An `if` in a chain is the branch it is on a line of its own.
    #[test]
    fn an_if_in_a_chain_is_the_branch_it_is_alone() {
        let alone = "if [ -s x.txt ] ; then cp x.txt y.txt ; else touch y.txt ; fi";
        let steps = parse_command(&format!("touch a.txt && {alone} && touch b.txt"), "robot");
        match steps.as_slice() {
            [Step::File(_), branch @ Step::Branch { .. }, Step::File(_)] => {
                assert_eq!(format!("{branch:?}"), format!("{:?}", parse_command(alone, "robot")[0]));
            }
            other => panic!("expected touch, the branch, touch: got {other:?}"),
        }
    }

    /// Every command inside a compound runs in the line's one shell, so a `cd`
    /// in an `if` still ties what follows it to that shell.
    #[test]
    fn a_command_inside_a_compound_shares_the_shell() {
        let line = "if [ -d sub ] ; then cd sub ; make x ; fi";
        assert!(shares_shell_state(line));
        assert!(matches!(parse_command(line, "robot").as_slice(), [Step::Shell { .. }]));
    }
}

#[cfg(test)]
mod requires_tests {
    use super::*;

    fn requires(cmd: &str) -> Vec<String> {
        match shell_step(cmd.to_string()) {
            Step::Shell { requires, .. } => requires,
            other => panic!("expected a shell step, got {other:?}"),
        }
    }

    /// A quoted regex is one argument however many `|` it holds. UBERON's
    /// orphan report pipes four stanza-filter calls, two of them over
    /// alternations, and the only thing the machine has to provide is the script
    /// — and when the script is `obo-grep.pl`, owlmake provides that too.
    #[test]
    fn a_quoted_alternation_is_not_a_pipeline() {
        let cmd = r#"../scripts/obo-filter.pl --neg -r "(is_a|intersection_of|is_obsolete):" uberon.obo |  ../scripts/obo-filter.pl -r Term - |  ../scripts/obo-filter.pl --neg -r "id: UBERON:(0001062|0000000)" - |  ../scripts/obo-filter.pl -r Term - > reports/uberon-orphans.tmp"#;
        assert_eq!(requires(cmd), vec!["../scripts/obo-filter.pl"]);
        assert!(requires(&cmd.replace("obo-filter.pl", "obo-grep.pl")).is_empty());
        let cmd = "(egrep '^(id|name):'  reports/uberon-orphans.tmp > reports/uberon-orphans || echo ok)";
        assert!(requires(cmd).is_empty(), "{:?}", requires(cmd));
    }

    /// Each simple command contributes its own program word, and a program on
    /// PATH is named bare.
    #[test]
    fn every_command_of_a_pipeline_is_seen() {
        assert_eq!(requires("git show HEAD:x.owl | robot convert -o y.owl"), vec!["git"]);
        assert_eq!(requires("rsync a b && gzip -d a; docker ps"), vec!["rsync", "docker"]);
        assert_eq!(requires("FOO=1 ./run.sh | sort"), vec!["./run.sh"]);
    }

    /// A program that runs inside `$(…)` is one the line needs, as one between backticks
    /// is, however deep it stands, and arithmetic runs none. A list that goes on past a
    /// command that fails needs those of its commands too.
    #[test]
    fn a_program_run_for_its_output_is_seen() {
        assert_eq!(requires("echo \"$(git --version)\" > out.txt"), ["git"]);
        assert_eq!(requires("x=$(mytool 2 'a \"b'); echo $x"), ["mytool"]);
        assert_eq!(requires("test \"$(sort a | mytool $(ruby -v))\" = '' && othertool b"), ["othertool", "mytool", "ruby"]);
        assert!(requires("echo '$(git --version)' $((1 + 2)) $(sort a)").is_empty());
        let steps = parse_command("robot convert -i a.owl -o b.owl || echo \"$(git log -1)\" > b.owl", "robot");
        let [Step::OrElse { requires, .. }] = steps.as_slice() else { panic!("{steps:?}") };
        assert_eq!(*requires, ["git"]);
    }

    /// An option that stands where a command does names no program: the quotes around the
    /// address close before its `&`, so the shell reads what follows as commands.
    #[test]
    fn an_option_where_a_command_stands_is_no_program() {
        let line = r#"wget ""http://127.0.0.1/t.tsv?gid=0&single=true&output=tsv"" -O t.tsv"#;
        assert!(requires(line).is_empty(), "{:?}", requires(line));
        assert_eq!(requires("-mytool a & other b"), ["mytool", "other"]);
    }

    /// The script that checks a repository's ID ranges is one owlmake answers, so a line
    /// that hands it to `amm` asks the machine for nothing. Any other script takes the
    /// machine's `amm`.
    #[test]
    fn the_id_range_script_asks_for_no_amm() {
        assert!(requires("amm ../scripts/validate_id_ranges.sc x-idranges.owl").is_empty());
        assert!(requires("amm --silent validate_id_ranges.sc x-idranges.owl && touch x").is_empty());
        assert_eq!(requires("amm ../scripts/other.sc validate_id_ranges.sc"), vec!["amm"]);
        assert_eq!(requires("cat amm; amm"), vec!["amm"]);
    }

    /// The lines that go on past a command that fails: those with another command behind
    /// a `;`, on the line or in a body or the test of an `if`.
    #[test]
    fn a_line_goes_on_past_a_failure_behind_a_semicolon() {
        for (line, goes_on) in [
            ("a", false),
            ("a && b || c", false),
            ("a | b", false),
            ("a;", false),
            ("a; b", true),
            ("-a; b", true),
            ("a && b; c", true),
            ("echo 'a; b'", false),
            ("if a; then b; fi", false),
            ("if a; then b; else c; fi", false),
            ("if a; then if b; then c; fi; fi", false),
            ("if a; then b; c; fi", true),
            ("if a; then b; else c; d; fi", true),
            ("if a; then if b; then c; d; fi; fi", true),
            ("if a; b; then c; fi", true),
            ("if a; then b; fi; c", true),
        ] {
            assert_eq!(goes_on_past_a_failure(line), goes_on, "{line}");
        }
    }

    /// A `curl` or `wget` in a command line is one owlmake answers, so the
    /// line asks the machine for neither — and where it has an option owlmake
    /// does not read, the line is refused by that option, wherever in the line
    /// the command stands.
    #[test]
    fn a_fetch_in_a_command_line_is_read_or_refused_by_name() {
        for line in [
            "wget -O - \"http://x/fbbt.sssom.tsv\" | sssom-cli --prefix-map-from-input --output fbbt.sssom.tsv",
            "curl -L https://x/hgnc_gene.nt.gz | gzip -d > mirror/hgnc_gene.nt.tmp",
            "wget https://x/mim2gene_medgen",
            "wget ftp://ftp.ncbi.nih.gov/gene/DATA/mim2gene_medgen && touch mim2gene_medgen",
            "curl -X POST --data-binary @blazegraph/dataloader.txt --header 'Content-Type:text/plain' http://localhost:8889/bigdata/dataloader",
            "curl -s https://api.github.com/repos/${GITHUB_REPO}/releases/tags/${TAGNAME} > tmp/release_get.txt",
        ] {
            assert!(requires(line).is_empty(), "{line}: {:?}", requires(line));
        }
        let refused = |line: &str| match parse_command(line, "robot").as_slice() {
            [Step::UnsupportedOptions { command, options }] => (command.clone(), options.clone()),
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(refused("wget -r -np http://x/dir/"), ("wget".to_string(), vec!["-r".to_string(), "-np".to_string()]));
        assert_eq!(
            refused("curl -T x.owl http://x/upload | tee log.txt"),
            ("curl".to_string(), vec!["-T".to_string()])
        );
        assert_eq!(
            refused("wget ftp://ftp.example.org/pub/ -O index.html"),
            ("wget".to_string(), vec!["ftp://ftp.example.org/pub/".to_string()])
        );
        // In the body of a conditional, the refusal is the body's step.
        let steps = parse_command("if [ -s list.txt ]; then wget -N -i list.txt -P tmp; fi", "robot");
        let gaps: Vec<String> = steps.iter().flat_map(Step::unrunnable_gaps).collect();
        assert_eq!(gaps, ["unsupported option `wget -N`"], "{steps:?}");
    }
}

#[cfg(test)]
mod redirection_tests {
    use super::*;

    fn redirect(fd: u32, op: RedirectOp, target: &str) -> Redirection {
        Redirection { fd, op, target: target.to_string() }
    }

    fn read(text: &str) -> (Vec<String>, Vec<Redirection>) {
        let command = SimpleCommand::read(text).unwrap_or_else(|| panic!("`{text}` is a simple command"));
        (command.words, command.redirections)
    }

    /// A command's redirections are read as `sh` reads them, wherever they
    /// stand, and none of them is a word of the command.
    #[test]
    fn a_simple_command_is_read_as_the_shell_reads_it() {
        use RedirectOp::*;
        let cases: Vec<(&str, Vec<&str>, Vec<Redirection>)> = vec![
            (
                "echo hi > out.txt 2>/dev/null",
                vec!["echo", "hi"],
                vec![redirect(1, Write, "out.txt"), redirect(2, Write, "/dev/null")],
            ),
            (
                "sort < in.txt > out.txt 2>&1",
                vec!["sort"],
                vec![redirect(0, Read, "in.txt"), redirect(1, Write, "out.txt"), redirect(2, Duplicate, "1")],
            ),
            ("> out.txt echo hi", vec!["echo", "hi"], vec![redirect(1, Write, "out.txt")]),
            ("echo hi>out.txt", vec!["echo", "hi"], vec![redirect(1, Write, "out.txt")]),
            ("echo hi 1>>out.txt", vec!["echo", "hi"], vec![redirect(1, Append, "out.txt")]),
            ("echo hi >| out.txt", vec!["echo", "hi"], vec![redirect(1, Write, "out.txt")]),
            ("cat 0<>rw.txt", vec!["cat"], vec![redirect(0, ReadWrite, "rw.txt")]),
            ("echo note >&2", vec!["echo", "note"], vec![redirect(1, Duplicate, "2")]),
            ("echo hi 2>&-", vec!["echo", "hi"], vec![redirect(2, Duplicate, "-")]),
            // A descriptor is one unquoted digit right before its operator.
            ("echo a2>out.txt", vec!["echo", "a2"], vec![redirect(1, Write, "out.txt")]),
            ("echo hi 10>out.txt", vec!["echo", "hi", "10"], vec![redirect(1, Write, "out.txt")]),
            ("echo '2'>out.txt", vec!["echo", "2"], vec![redirect(1, Write, "out.txt")]),
            // An operator in quotes, or after a backslash, is text.
            ("echo \">\" x '2>/dev/null' > q.txt", vec!["echo", ">", "x", "2>/dev/null"], vec![redirect(1, Write, "q.txt")]),
            ("echo hi >\"q r.txt\"", vec!["echo", "hi"], vec![redirect(1, Write, "q r.txt")]),
            ("echo hi>\\>w", vec!["echo", "hi"], vec![redirect(1, Write, ">w")]),
            ("robot remove --select \"<http://x/BFO_*>\"", vec!["robot", "remove", "--select", "<http://x/BFO_*>"], vec![]),
        ];
        for (text, words, redirections) in cases {
            assert_eq!(read(text), (words.iter().map(|w| w.to_string()).collect(), redirections), "{text}");
        }
    }

    /// What `sh` reads as something other than one simple command — `&>` is
    /// `&`, which ends a command, then `>` — or refuses as a syntax error is
    /// not read as one.
    #[test]
    fn what_is_no_simple_command_is_not_read_as_one() {
        for text in [
            "echo hi &> out.txt",
            "echo hi >& out.txt",
            "echo hi 2>&x",
            "echo hi 2>&1>out.txt",
            "echo hi >",
            "cat <<EOF",
            "sort in.txt | uniq > out.txt",
            "(cd sub && touch x)",
        ] {
            assert_eq!(SimpleCommand::read(text), None, "{text}");
        }
    }

    fn one_step(line: &str) -> Step {
        match parse_command(line, "robot").as_slice() {
            [step] => step.clone(),
            other => panic!("{line}: expected one step, got {other:?}"),
        }
    }

    /// An `echo` is a step that says its text, whatever backslashes that has. One with an
    /// option a shell may read or say is the shell's, and a whole line that make starts as
    /// a program is that program's, where the two may say it differently.
    #[test]
    fn an_echo_is_said_by_the_shell_or_by_the_program_make_starts() {
        let said = |line: &str| match parse_recipe_line(line, "robot").as_slice() {
            [Step::File(FileOp::Print { message, newline, .. })] => format!("{message}{}", if *newline { "" } else { "|" }),
            [step @ Step::Shell { command, requires, .. }] => {
                assert!(requires.is_empty() && (command.contains('>') || only_says(step)), "{line}: {requires:?}");
                format!("$ {command}")
            }
            steps => panic!("{line}: {steps:?}"),
        };
        for (line, expected) in [
            ("@echo hi", "hi"),
            ("@echo 'hi there'", "hi there"),
            ("@echo -n hi", "hi|"),
            ("echo a -n", "a -n"),
            ("@echo \"a\\tb\"", "a\\tb"),
            ("echo 'a\\tb' > x", "a\\tb"),
            ("true && echo 'a\\tb'", "a\\tb"),
            ("@echo 'a\\tb'", "$ env echo 'a\\tb'"),
            ("@echo a\\\\tb", "$ env echo a\\\\tb"),
            ("@echo -e 'a b'", "$ env echo -e 'a b'"),
            ("echo -e \"a\\tb\"", "$ echo -e \"a\\tb\""),
            ("echo -n -e hi > x", "$ echo -n -e hi > x"),
            ("@echo -x hi", "-x hi"),
        ] {
            assert_eq!(said(line), expected, "{line}");
        }
    }

    fn print(message: &str, dst: &str, append: bool) -> Step {
        Step::File(FileOp::Print { message: message.into(), dst: Some(dst.into()), append, newline: true })
    }

    /// A line's redirections are taken off its words before the line is read
    /// as one of owlmake's own steps. A step that does what every redirection
    /// says takes the line; otherwise the line is the shell's to run, as
    /// written.
    #[test]
    fn a_redirection_is_never_an_argument_of_a_step() {
        for line in [
            "echo hi > b.txt 2>/dev/null",
            "echo hi 2>&1 > b.txt",
            "echo hi > b.txt 2> b.err",
            "echo note >&2",
            "sort < in.txt > c.txt 2>&1",
            "sort < in.txt > c.txt",
            "sort in.txt >> c.txt",
            "sort -o c.txt in.txt > d.txt",
            "cat < in.txt > c.txt",
            "cat in.txt > c.txt 2>/dev/null",
            "cp in.txt c.txt 2>/dev/null",
            "mv in.txt c.txt 2>/dev/null",
            "rm -f c.txt 2>/dev/null",
            "mkdir -p made 2>/dev/null",
            "touch c.txt 2>/dev/null",
            "head -n 1 in.txt >c.txt",
            "uniq in.txt 1> c.txt",
            "jq . in.json > j.json",
            "echo hi &> b.txt",
            "> b.txt",
        ] {
            let step = one_step(line);
            assert!(
                matches!(&step, Step::Shell { command, requires, .. } if command == line && requires.is_empty()),
                "{line}: {step:?}"
            );
        }
        for (line, step) in [
            ("echo hi >b.txt", print("hi", "b.txt", false)),
            ("echo hi>b.txt", print("hi", "b.txt", false)),
            ("echo hi 1> b.txt", print("hi", "b.txt", false)),
            ("echo hi 1>>b.txt", print("hi", "b.txt", true)),
            ("> b.txt echo hi", print("hi", "b.txt", false)),
            ("echo hi >| b.txt", print("hi", "b.txt", false)),
            ("echo a2>b.txt", print("a2", "b.txt", false)),
            ("echo \">\" x \"2>/dev/null\" '<' > q.txt", print("> x 2>/dev/null <", "q.txt", false)),
        ] {
            assert_eq!(format!("{:?}", one_step(line)), format!("{step:?}"), "{line}");
        }
        assert!(matches!(
            one_step("sort in.txt >c.txt"),
            Step::File(FileOp::Sort { input, output, unique: false, reads_first: false })
                if input == ["in.txt"] && output == "c.txt"
        ));
        assert!(matches!(
            one_step("cat in.txt >c.txt"),
            Step::File(FileOp::Concat { src, dst, append: false }) if src == ["in.txt"] && dst == "c.txt"
        ));
    }

    /// An ontology command that writes its errors to a file is recorded as the
    /// line it is; one that throws them away, or sends them where its output
    /// goes, as the steps it is made of. An option the plan cannot carry out is
    /// named either way.
    #[test]
    fn an_ontology_command_that_keeps_its_errors_is_a_line() {
        for line in [
            "robot convert -i a.owl -o b.owl 2> err.log",
            "robot convert -i a.owl -o b.owl 2>>err.log",
            "2> err.log robot convert -i a.owl -o b.owl",
            "robot reason -i a.owl > out.txt 2> err.log",
            "ROBOT_JAVA_ARGS=-Xmx8G robot convert -i a.owl -o b.owl 2> err.log",
            "robot merge -i a.owl --inputs 'parts/*.owl' -o b.owl 2> err.log",
        ] {
            let step = one_step(line);
            assert!(
                matches!(&step, Step::Shell { command, requires, .. } if command == line && requires.is_empty()),
                "{line}: {step:?}"
            );
            assert!(keep_what_they_say(&[step], "robot"), "{line}");
        }
        for line in [
            "robot convert -i a.owl -o b.owl 2>/dev/null",
            "robot convert -i a.owl -o b.owl > out.txt 2>&1",
            "robot convert -i a.owl -o b.owl > out.txt",
        ] {
            let step = one_step(line);
            assert!(matches!(&step, Step::Op(Op::Convert { .. })), "{line}: {step:?}");
            assert!(!keep_what_they_say(&[step], "robot"), "{line}");
        }
        let steps = parse_command("robot reason -i a.owl --preserve-annotated-axioms true -o b.owl 2> err.log", "robot");
        assert!(steps.iter().any(|s| matches!(s, Step::UnsupportedOptions { .. })), "{steps:?}");
    }

    /// The descriptor of `2>&1` or `>&2` is no program, and a redirection
    /// before the command word is no program either.
    #[test]
    fn a_descriptor_is_no_program() {
        let requires = |line: &str| match parse_command(line, "robot").as_slice() {
            [Step::Shell { requires, .. }] => requires.clone(),
            other => panic!("{line}: expected one shell step, got {other:?}"),
        };
        let none: [&str; 0] = [];
        assert_eq!(requires("ls nosuch > a.txt 2>&1 || true"), none);
        // UBERON's own recipes.
        assert_eq!(
            requires("((../scripts/obo-map-ids.pl --use-consider uberon.obo uberon.obo) > /dev/null) 2>&1 > map.txt"),
            ["../scripts/obo-map-ids.pl"]
        );
        assert_eq!(requires("{ echo \"ERROR: Normalization would add changes.\" >&2; exit 1; }"), none);
        assert_eq!(requires("echo hi 1>&2 >| out.txt 2>&-"), none);
        assert_eq!(requires("2>/dev/null git log > log.txt"), ["git"]);
        assert_eq!(requires("> log.txt git log"), ["git"]);
    }
}
