//! Where a recipe's target stands between two of its steps.
//!
//! An ontology command makes the target in the model the steps hand on, and one
//! write at the end of the steps — the CLOSING write — puts it on disk. A plan
//! states every write of the target but that one, so whether there is a closing
//! write follows from the steps alone: there is one where the target is still in
//! the model when they end ([`Made::is_left_to_the_end`]).
//!
//! The planner asks that of the steps before it leaves a write out of the plan
//! ([`closing_write_follows`]), and the executor asks it of the steps as they
//! run, so the two cannot differ.

use super::step::{Condition, Op, Step};
use crate::build::recipe::{has_shell_expansion, is_status_test, only_shows, FileOp};

/// What a step that is no ontology command does with a file, by what the step
/// says of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileUse {
    /// It works on the file as the steps before it left it: reads it, asks after
    /// it, edits it, adds to its end, removes it.
    pub needs: bool,
    /// It leaves a file there, or may.
    pub writes: bool,
    /// Nothing it says shows which files it works on, so the file may be one of
    /// them: it runs a script, names files by a pattern, lists a folder.
    pub looks: bool,
}

impl FileUse {
    fn and(self, other: FileUse) -> FileUse {
        FileUse {
            needs: self.needs || other.needs,
            writes: self.writes || other.writes,
            looks: self.looks || other.looks,
        }
    }

    /// What `step` does with the file `is_file` names. A command line says which
    /// files it opens for its output and names the others it is given, and
    /// nothing says of one it names whether it changes it: `sed -i … f` does and
    /// `grep … f` does not.
    pub fn of(step: &Step, is_file: &dyn Fn(&str) -> bool) -> FileUse {
        let all = |steps: &[Step]| steps.iter().fold(FileUse::default(), |u, s| u.and(FileUse::of(s, is_file)));
        match step {
            Step::File(op) => FileUse::of_operation(op, is_file),
            Step::Shell { command, .. } => FileUse::of_line(command, is_file),
            Step::Jq(args) => FileUse { needs: args.iter().any(|a| is_file(a)), ..FileUse::default() },
            Step::Sssom(args) => {
                let named = args.iter().any(|a| is_file(a));
                FileUse { needs: named, writes: named, looks: false }
            }
            // The targets a sub-make builds may be made from any file.
            Step::OwlmakeCli { name, .. } if name == "make" => FileUse { looks: true, ..FileUse::default() },
            Step::Op(_) | Step::Partial { .. } | Step::OwlmakeCli { .. } => {
                let written = crate::build::step_built_paths(std::slice::from_ref(step));
                FileUse { writes: written.iter().any(|path| is_file(path)), ..FileUse::default() }
            }
            Step::MayFail(steps) => all(steps),
            Step::OrElse { steps, command, .. } => {
                all(steps).and(FileUse::of(&crate::odk::robot::answering_step(command), is_file))
            }
            Step::Branch { condition, then_steps, else_steps } => {
                let asked = match condition {
                    Condition::FileExists(f)
                    | Condition::FileNonEmpty(f)
                    | Condition::FileMissing(f)
                    | Condition::DirExists(f) => is_file(f),
                    Condition::Shell(test) => words(test).iter().any(|w| is_file(&w.text)),
                };
                let looks = matches!(condition, Condition::Shell(test) if works_beyond_its_words(test));
                FileUse { needs: asked, writes: false, looks }.and(all(then_steps)).and(all(else_steps))
            }
            _ => FileUse::default(),
        }
    }

    fn of_operation(op: &FileOp, is_file: &dyn Fn(&str) -> bool) -> FileUse {
        let any = |files: &[String]| files.iter().any(|f| is_file(f));
        let optional = |file: &Option<String>| file.as_deref().is_some_and(is_file);
        let (needs, writes) = match op {
            FileOp::Copy { src, dst, .. } | FileOp::Move { src, dst } => (any(src), is_file(dst)),
            FileOp::Remove { paths, .. } => (any(paths), false),
            FileOp::Mkdir { .. } => (false, false),
            FileOp::Touch { paths } => (any(paths), any(paths)),
            FileOp::Concat { src, dst, append } => (any(src) || (*append && is_file(dst)), is_file(dst)),
            FileOp::Sort { input, output, .. } => (any(input), is_file(output)),
            FileOp::Fetch { dst, .. } => (false, is_file(dst)),
            FileOp::BabelonMerge { inputs, output, .. } => (any(inputs), is_file(output)),
            FileOp::BabelonPrepare {
                input, term_list, output, output_source_changed, output_not_translated, ..
            } => (
                optional(input) || optional(term_list),
                optional(output) || optional(output_source_changed) || optional(output_not_translated),
            ),
            FileOp::Print { dst, append, .. } => (*append && optional(dst), optional(dst)),
        };
        // What a folder holds is taken with it.
        let looks = matches!(op, FileOp::Copy { recursive: true, .. } | FileOp::Remove { recursive: true, .. });
        FileUse { needs, writes, looks }
    }

    fn of_line(command: &str, is_file: &dyn Fn(&str) -> bool) -> FileUse {
        let mut used = FileUse::default();
        for word in words(command).iter().filter(|w| is_file(&w.text)) {
            used = used.and(match word.redirection {
                Some(Redirection::Replaces) => FileUse { needs: false, writes: true, looks: false },
                Some(Redirection::Appends) | None => FileUse { needs: true, writes: true, looks: false },
            });
        }
        used.looks = works_beyond_its_words(command);
        let line = command.trim_start().trim_start_matches(['@', '+']).trim_start();
        let program = line.split_whitespace().next().unwrap_or_default();
        let only_text = crate::odk::robot::SimpleCommand::read(line).is_some_and(|c| c.redirections.is_empty())
            && matches!(program, "echo" | "printf");
        if only_text && !has_shell_expansion(line) {
            return FileUse::default();
        }
        if only_text || is_status_test(line) || only_shows(line) {
            used.writes = false;
        }
        used
    }
}

/// The programs that work on the files their words name and on no others.
const WORKS_ON_WHAT_IT_NAMES: &[&str] = &[
    "echo", "printf", "true", "false", ":", "test", "[", "date", "sleep", "exit", "mkdir", "touch", "cat", "tee", "cp",
    "mv", "rm", "ln", "head", "tail", "cut", "sort", "uniq", "comm", "join", "paste", "wc", "tr", "fold", "rev", "tac",
    "nl", "dirname", "basename", "sed", "grep", "egrep", "fgrep", "obo-grep.pl", "obo-grep", "jq", "gzip", "gunzip",
    "zcat", "sha256sum", "curl", "wget",
];

/// Whether a command line may work on files that none of its words names: the
/// shell makes a name of one (a pattern, a variable, what a command prints), or
/// it runs a program whose words do not say what it works on, as a script's do
/// not.
fn works_beyond_its_words(command: &str) -> bool {
    has_shell_expansion(command)
        || crate::odk::robot::programs_of(command).iter().any(|(program, words)| {
            let name = program.rsplit('/').next().unwrap_or(program);
            // With `-r`, what a folder holds.
            let recursive = |w: &String| w == "--recursive" || (!w.starts_with("--") && w.starts_with('-') && w.contains(['r', 'R']));
            !WORKS_ON_WHAT_IT_NAMES.contains(&name)
                || (matches!(name, "grep" | "egrep" | "fgrep" | "cp" | "rm") && words.iter().any(recursive))
        })
}

/// How a command line opens a word of it for the output of a command.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Redirection {
    /// `> FILE`: the file is emptied first.
    Replaces,
    /// `>> FILE`.
    Appends,
}

struct Word {
    text: String,
    redirection: Option<Redirection>,
}

/// The words of a command line that may name a file: what stands between blanks,
/// quotes and shell punctuation, and either side of a `=` (`--output=f`, `F=f`).
/// A word in quotes is split as one outside them is, so a file named by a command
/// inside another's argument (`sh -c "sed -i s/a/b/ f"`) is found; a `>` there
/// opens nothing.
fn words(line: &str) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut text = String::new();
    let mut redirection = None;
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    let mut end = |text: &mut String, redirection: &mut Option<Redirection>| {
        if !text.is_empty() {
            out.push(Word { text: std::mem::take(text), redirection: redirection.take() });
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                end(&mut text, &mut redirection);
                match quote {
                    Some(q) if q == c => quote = None,
                    None => quote = Some(c),
                    Some(_) => {}
                }
            }
            // A character behind a backslash is text of the word it stands in, and a
            // quote there opens and closes none of the line's.
            '\\' if quote != Some('\'') => match chars.next() {
                Some('\'' | '"') => end(&mut text, &mut redirection),
                escaped => text.extend(escaped),
            },
            '>' if quote.is_none() => {
                end(&mut text, &mut redirection);
                let appends = chars.next_if_eq(&'>').is_some();
                redirection = Some(if appends { Redirection::Appends } else { Redirection::Replaces });
            }
            c if c.is_whitespace() => end(&mut text, &mut redirection),
            '(' | ')' | ';' | ',' | '<' | '>' | '|' | '`' | '=' | '&' => {
                end(&mut text, &mut redirection);
                // What follows `>|` is the file, as after `>`; past any other
                // punctuation a new command or operand starts.
                if c != '|' || !text.is_empty() {
                    redirection = None;
                }
            }
            c => text.push(c),
        }
    }
    end(&mut text, &mut redirection);
    out
}

/// Where what a recipe has made of its target stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// The steps so far made none of it. The next ontology command makes it in
    /// the model.
    Nowhere,
    /// In the model.
    InModel,
    /// On disk, and opened from there by the invocation the steps are in. The
    /// next command that changes the ontology makes the target in the model.
    Opened,
    /// On disk, by a write of its own among the steps. An ontology command after
    /// that makes the target only by another, unless its invocation opens over
    /// the target.
    Written,
    /// On disk, as a command that worked on the file left it. The next ontology
    /// command goes on from the file and makes the target in the model; one whose
    /// invocation opens another file makes it only by a write of its own.
    Edited,
    /// On disk, put there whole by a copy, a move, a fetch, a redirection or a
    /// query. An ontology command after that makes the target only by a write of
    /// its own, whatever its invocation opens over.
    Put,
}

impl Made {
    /// Where it stands before the first step of a recipe. One with no closing write
    /// (`side_effect_only`) makes its target by a step that says so or not at all: the
    /// ontology in hand is the target only where a step writes it there.
    pub fn at_the_start(side_effect_only: bool) -> Made {
        match side_effect_only {
            true => Made::Put,
            false => Made::Nowhere,
        }
    }

    /// Whether the target is the closing write's to make: nothing left it on
    /// disk.
    pub fn is_left_to_the_end(self) -> bool {
        matches!(self, Made::Nowhere | Made::InModel)
    }

    /// Where it stands once `step`, which holds no steps of its own, has run.
    /// `closing` is whether a write of the target that `step` states is the
    /// closing one ([`goes_on_past`]).
    pub fn after(self, step: &Step, is_target: &dyn Fn(&str) -> bool, closing: bool) -> Made {
        let in_model = if matches!(self, Made::Nowhere | Made::Opened | Made::Edited) { Made::InModel } else { self };
        let written = if self == Made::Put { self } else { Made::Written };
        match step {
            Step::Boundary { input, .. } => match self {
                Made::Put => self,
                _ if input.as_deref().is_some_and(is_target) => Made::Opened,
                Made::InModel => Made::Nowhere,
                Made::Opened | Made::Edited => Made::Written,
                _ => self,
            },
            Step::Op(op) | Step::Partial { op, .. } => match op {
                Op::Prefixes { .. } => self,
                Op::Write { path } if is_target(path) => written,
                Op::Write { .. } => self,
                Op::Convert { output: None, .. } => Made::InModel,
                Op::Convert { output: Some(path), .. } if is_target(path) => {
                    if closing {
                        Made::InModel
                    } else {
                        written
                    }
                }
                Op::Convert { .. } => self,
                _ if op.side_outputs().iter().any(|out| is_target(out)) => Made::Put,
                Op::Query { updates, .. } => {
                    if updates.is_empty() {
                        self
                    } else {
                        in_model
                    }
                }
                _ => in_model,
            },
            Step::OwlmakeCli { name, args, .. } => {
                if crate::build::step_built_paths(std::slice::from_ref(step)).iter().any(|p| is_target(p)) {
                    written
                } else if crate::build::is_terminal_command(name, args) {
                    self
                } else {
                    in_model
                }
            }
            Step::File(FileOp::Copy { dst, .. } | FileOp::Move { dst, .. } | FileOp::Fetch { dst, .. })
                if is_target(dst) =>
            {
                Made::Put
            }
            step => {
                let used = FileUse::of(step, is_target);
                let replaced = used.writes && !used.needs;
                match step {
                    Step::Shell { .. } if replaced => Made::Put,
                    _ if self == Made::Put => self,
                    _ if used.writes => Made::Edited,
                    // It was put on disk for a command to read. A test asks
                    // whether it is there, and is not answered by putting it there.
                    Step::Shell { command, .. } if is_status_test(command) => self,
                    Step::File(FileOp::Remove { .. }) => self,
                    _ if used.needs && self == Made::InModel => Made::Written,
                    _ => self,
                }
            }
        }
    }
}

/// Whether `later`, the steps after one that writes the target, go on past that
/// write: one of them works on the target's file or may, or on an ontology, or can
/// fail, which leaves the target as the write made it. The write is then made where it
/// stands. Otherwise nothing tells it from the closing one.
pub fn goes_on_past(later: &[Step], is_target: &dyn Fn(&str) -> bool) -> bool {
    later.iter().any(|s| {
        let used = FileUse::of(s, is_target);
        !super::lines::cannot_fail(s) || crate::build::works_on_model(s) || used.needs || used.writes || used.looks
    })
}

/// Whether the closing write makes the target of `steps`, whichever of their
/// branches run and whichever of the commands they let fail do.
pub fn closing_write_follows(steps: &[Step], is_target: &dyn Fn(&str) -> bool) -> bool {
    walk(&[Made::Nowhere], steps, true, is_target, &mut false).into_iter().all(Made::is_left_to_the_end)
}

/// Whether the ontology in hand is written to the target somewhere in `steps`, or may be:
/// by the closing write, whichever of their branches run and whichever of the commands they
/// let fail do, or for a step that works on the target's file and finds it in the model.
pub fn may_be_written(steps: &[Step], is_target: &dyn Fn(&str) -> bool) -> bool {
    let mut written = false;
    let ends = walk(&[Made::Nowhere], steps, true, is_target, &mut written);
    written || ends.into_iter().any(Made::is_left_to_the_end)
}

/// Where the target may stand once `steps` have run, from each place in `from`. `written`
/// is set where a step finds it in the model and works on its file.
fn walk(
    from: &[Made],
    steps: &[Step],
    closing: bool,
    is_target: &dyn Fn(&str) -> bool,
    written: &mut bool,
) -> Vec<Made> {
    let mut at: Vec<Made> = from.to_vec();
    for (i, step) in steps.iter().enumerate() {
        let closing = closing && !goes_on_past(&steps[i + 1..], is_target);
        let mut next: Vec<Made> = match step {
            Step::Branch { then_steps, else_steps, .. } => {
                let mut ends = walk(&at, then_steps, closing, is_target, written);
                ends.extend(walk(&at, else_steps, closing, is_target, written));
                ends
            }
            Step::MayFail(command) => {
                let mut ends = walk(&at, command, false, is_target, written);
                ends.extend(&at);
                ends
            }
            Step::OrElse { steps, command, .. } => {
                let answer = [crate::odk::robot::answering_step(command)];
                let mut ends = walk(&at, steps, false, is_target, written);
                ends.extend(walk(&at, &answer, false, is_target, written));
                ends
            }
            step => {
                let asks = matches!(step, Step::Shell { command, .. } if is_status_test(command));
                *written |= at.contains(&Made::InModel) && !asks && FileUse::of(step, is_target).needs;
                at.iter().map(|m| m.after(step, is_target, closing)).collect()
            }
        };
        next.dedup();
        at = next;
    }
    at
}

/// Whether `steps` state the closing write themselves: a `convert` to the target that every
/// run comes to and no later step goes on past.
pub fn states_its_closing_write(steps: &[Step], is_target: &dyn Fn(&str) -> bool) -> bool {
    let at = steps
        .iter()
        .rposition(|s| matches!(s, Step::Op(Op::Convert { output: Some(path), .. }) if is_target(path)));
    at.is_some_and(|at| !goes_on_past(&steps[at + 1..], is_target)) && closing_write_follows(steps, is_target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::odk::robot::parse_command;

    /// The steps of a recipe's lines, none of its writes left out and each
    /// ontology command opening the file it names.
    fn steps(lines: &[&str]) -> Vec<Step> {
        let mut out = Vec::new();
        for line in lines {
            if line.starts_with("robot ") {
                let input = line.split_whitespace().skip_while(|t| *t != "-i").nth(1).map(str::to_string);
                out.push(Step::Boundary { input, catalog: None });
            }
            out.extend(parse_command(line, "robot"));
        }
        out
    }

    fn used(line: &str) -> (bool, bool) {
        let used = parse_command(line, "robot")
            .iter()
            .fold(FileUse::default(), |u, s| u.and(FileUse::of(s, &|f| f == "t.ofn")));
        (used.needs, used.writes)
    }

    #[test]
    fn a_command_line_says_what_it_does_with_a_file() {
        for (line, needs, writes) in [
            ("sed -i s/a/b/ t.ofn", true, true),
            ("./edit.sh --file=t.ofn", true, true),
            ("sh -c \"sed -i 's/a/b/' t.ofn\"", true, true),
            ("for w in a b; do echo $w >> t.ofn; done", true, true),
            ("echo '# c' >> t.ofn", true, true),
            ("cat x.ofn >> t.ofn", true, true),
            ("touch t.ofn", true, true),
            ("touch -d 2020-01-01 t.ofn", true, true),
            ("grep x t.ofn > y.txt", true, true),
            ("test -f y || touch t.ofn", true, true),
            ("grep -v x y.ofn > t.ofn", false, true),
            ("grep -v x y.ofn >t.ofn", false, true),
            ("echo x > t.ofn", false, true),
            ("cp x.ofn t.ofn", false, true),
            ("cp t.ofn x.ofn", true, false),
            ("rm t.ofn", true, false),
            ("test -s t.ofn", true, false),
            ("cat t.ofn", true, false),
            ("head -1 t.ofn", true, false),
            ("if [ -s t.ofn ]; then touch y; fi", true, false),
            ("echo made t.ofn $(date)", true, false),
            ("echo made t.ofn", false, false),
            ("grep x t.ofn.tmp", false, false),
            ("grep 'a > t' x.ofn", false, false),
        ] {
            assert_eq!(used(line), (needs, writes), "{line}");
        }
    }

    /// A line whose words say which files it works on, and one that may work on any.
    #[test]
    fn a_command_line_that_may_work_on_any_file_is_told_from_one_that_names_them() {
        let looks = |line: &str| parse_command(line, "robot").iter().any(|s| FileUse::of(s, &|_| false).looks);
        for line in [
            "./count.sh",
            "sh count.sh",
            ". ./count.sh",
            "perl count.pl",
            "python3 count.py",
            "wc -l *.ofn > n.txt",
            "f=t; wc -l < $f.ofn",
            "echo `ls`",
            "ls > names.txt",
            "find . -name x | sort",
            "grep -rl x . > names.txt",
            "cp -r . copy",
            "cd tmp && cat t.ofn",
            "make other.txt",
            "grep x y.txt | xargs cat",
            "FOO=1 ./count.sh",
            "false || ./count.sh",
            "./count.sh || true",
            "if [ -f x ]; then ./count.sh; fi",
            "if [ -n \"$(ls *.ofn)\" ]; then touch y; fi",
        ] {
            assert!(looks(line), "{line}");
        }
        for line in [
            "sed -i s/a/b/ x.ofn",
            "grep -v x y.txt | sort -u > z.txt",
            "LC_ALL=C sort x.txt > y.txt",
            "echo '*.ofn' > x.txt",
            "test -f x || touch y",
            "mkdir -p tmp && cp x.ofn tmp/",
            "if [ -s x.txt ]; then grep y x.txt > z.txt; fi",
        ] {
            assert!(!looks(line), "{line}");
        }
    }

    #[test]
    fn the_closing_write_makes_a_target_that_is_still_in_the_model() {
        let closing = |lines: &[&str]| closing_write_follows(&steps(lines), &|f| f == "t.ofn");
        for in_the_model in [
            &["robot merge -i a.ofn"] as &[&str],
            &["robot convert -i a.ofn -o t.ofn"],
            &["robot convert -i a.ofn -o t.ofn", "echo made"],
            &["robot merge -i a.ofn -o x.ofn", "robot reason -i x.ofn"],
            &["rm -f t.ofn", "robot merge -i a.ofn"],
            &["./gen.sh t.ofn", "robot merge -i t.ofn"],
        ] {
            assert!(closing(in_the_model), "{in_the_model:?}");
        }
        for on_disk in [
            // A command worked on the file the write before it left.
            &["robot convert -i a.ofn -o t.ofn", "sed -i s/a/b/ t.ofn"] as &[&str],
            &["robot merge -i a.ofn", "echo '# c' >> t.ofn"],
            &["robot merge -i a.ofn", "if [ -f x ]; then ./edit.sh t.ofn; fi"],
            // Another file is made after the target was.
            &["robot convert -i a.ofn -o t.ofn", "robot merge -i a.ofn -i b.ofn -o x.ofn"],
            &["./gen.sh t.ofn", "robot merge -i a.ofn -i b.ofn -o x.ofn"],
            // A script may work on it.
            &["robot merge -i a.ofn -o t.ofn", "./count.sh"],
            // What follows works on no ontology and may fail, with the target there.
            &["robot convert -i a.ofn -o t.ofn", "rm x.tmp"],
            // The target is read and nothing is made of it.
            &["robot merge -i a.ofn -o t.ofn", "robot query -i t.ofn --query q.rq q.csv"],
            // A file put there is changed only by a write that says so.
            &["cp x.ofn t.ofn", "robot annotate -i t.ofn --ontology-iri http://example.org/x"],
        ] {
            assert!(!closing(on_disk), "{on_disk:?}");
        }
        // The `convert` that states it is one every run comes to, with nothing after it that
        // goes on past the target.
        let stated = |lines: &[&str]| states_its_closing_write(&steps(lines), &|f| f == "t.ofn");
        assert!(stated(&["robot convert -i a.ofn -o t.ofn", "echo made"]));
        for not_closing in [
            &["robot convert -i a.ofn -o t.ofn", "robot merge -i a.ofn -o x.ofn"] as &[&str],
            &["robot convert -i a.ofn -o t.ofn", "rm x.tmp"],
            &["robot merge -i a.ofn -o x.ofn", "if [ -f x ]; then robot convert -i a.ofn -o t.ofn; fi"],
            &["robot merge -i a.ofn -o x.ofn", "robot convert -i a.ofn -o t.ofn || true"],
        ] {
            assert!(!stated(not_closing), "{not_closing:?}");
        }
        // A query that names no output writes a file of its own name.
        let queried = steps(&["robot query -i a.ofn --queries q/t.rq --output-dir made/"]);
        assert!(!closing_write_follows(&queried, &|f| f == "made/t.csv"));
        assert!(closing_write_follows(&queried, &|f| f == "made/other.csv"));
    }
}
