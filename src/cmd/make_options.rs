//! The words of a `make` command line, as [`super::make::Args`] take them.
//!
//! make has options that say how it reports and when it starts a job: `-s`, `-w`,
//! `--trace`, `-l 4`. They change nothing of what a build makes, and `om make` says what
//! it does in its own words, so a run given one goes on as it would without it. What its
//! recipes start is told of it, as make tells it, in `MAKEFLAGS` ([`Reporting`]): another
//! make that a script runs is as silent as this one was asked to be.

use std::iter::Peekable;

/// The options by which a run was told how to report, each as one word of `MAKEFLAGS`.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Reporting(Vec<String>);

impl Reporting {
    /// Take `word`, of the option `option`, in the place of what was said of it.
    fn say(&mut self, option: &str, word: Option<String>) {
        self.0.retain(|held| !held.starts_with(option));
        self.0.extend(word);
    }

    /// Take `word`, one that `MAKEFLAGS` or [`REPORTING`] holds.
    pub fn take(&mut self, word: &str) {
        self.option(word, &mut std::iter::empty().peekable());
    }

    /// Take what `handed` says and this run does not. What this run says is over it.
    pub fn take_up(&mut self, handed: Reporting) {
        let own = std::mem::replace(&mut self.0, handed.0);
        own.iter().for_each(|word| self.take(word));
    }

    /// Name the directory (`-w`), as a make does that another started or that was told
    /// to work in one (`-C`), but for one that is told to be silent or to name none.
    pub fn name_the_directory(&mut self) {
        if !self.0.iter().any(|word| word == "-s" || word == "--no-print-directory") {
            self.take("-w");
        }
    }

    /// The options of one letter.
    pub fn letters(&self) -> impl Iterator<Item = char> + '_ {
        self.0.iter().filter(|word| word.len() == 2).filter_map(|word| word.chars().nth(1))
    }

    /// The others, as `MAKEFLAGS` holds them after the letters and in its order.
    pub fn words(&self) -> impl Iterator<Item = &String> {
        const ORDER: &[&str] =
            &["-l", "-O", "--debug", "--trace", "--no-print-directory", "--warn-undefined-variables"];
        ORDER.iter().flat_map(|option| self.0.iter().find(|word| word.len() != 2 && word.starts_with(option)))
    }

    /// Take the option `word` is, with what of `after` is its value. What comes back is
    /// what is left of the word: all of it where it is another option or none, and
    /// nothing where it is one of these.
    fn option(&mut self, word: &str, after: &mut Peekable<impl Iterator<Item = String>>) -> Option<String> {
        let (name, value) = match word.split_once('=').filter(|_| word.starts_with("--")) {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (word, None),
        };
        match (name, value) {
            ("--silent" | "--quiet", None) => self.say("-s", Some("-s".into())),
            ("--no-silent", None) => self.say("-s", None),
            // One told to name no directory names none, whatever else it is told.
            ("--print-directory", None) => {
                let named = !self.0.iter().any(|word| word == "--no-print-directory");
                self.say("-w", named.then(|| "-w".into()));
            }
            ("--no-print-directory", None) => {
                self.say("-w", None);
                self.say(word, Some(word.into()));
            }
            ("--no-builtin-rules", None) => self.say("-r", Some("-r".into())),
            // make takes no rules of its own where it has no variables of its own.
            ("--no-builtin-variables", None) => {
                self.say("-r", Some("-r".into()));
                self.say("-R", Some("-R".into()));
            }
            ("--trace" | "--warn-undefined-variables", None) => self.say(word, Some(word.into())),
            ("--debug", None) => self.say("-d", Some("-d".into())),
            ("--debug", Some(_)) => self.say("--debug", Some(word.into())),
            ("--output-sync", kind) => self.say("-O", Some(format!("-O{}", kind.as_deref().unwrap_or("target")))),
            ("--load-average" | "--max-load", load) => self.load(load, after),
            _ => return self.letters_together(word, after),
        }
        None
    }

    /// [`Self::option`] for letters written together behind one dash (`-skw`).
    fn letters_together(&mut self, word: &str, after: &mut Peekable<impl Iterator<Item = String>>) -> Option<String> {
        let Some(letters) = word.strip_prefix('-').filter(|rest| !rest.is_empty() && !rest.starts_with('-')) else {
            return Some(word.to_string());
        };
        let mut left = String::new();
        for (at, letter) in letters.char_indices() {
            let value = Some(letters[at + 1..].to_string()).filter(|value| !value.is_empty());
            match letter {
                's' => self.option("--silent", after),
                'w' => self.option("--print-directory", after),
                'r' => self.option("--no-builtin-rules", after),
                'R' => self.option("--no-builtin-variables", after),
                'd' => self.option("--debug", after),
                // make takes these for what other makes have them for, and does nothing.
                'b' | 'm' => None,
                'l' => {
                    self.load(value, after);
                    break;
                }
                'O' => {
                    self.say("-O", Some(format!("-O{}", value.as_deref().unwrap_or("target"))));
                    break;
                }
                letter if NO_VALUE.contains(letter) => {
                    left.push(letter);
                    None
                }
                _ => {
                    left.push_str(&letters[at..]);
                    break;
                }
            };
        }
        (!left.is_empty()).then(|| format!("-{left}"))
    }

    /// Take the load `-l` names, which may be the word after it. With none it lifts what
    /// was said of it.
    fn load(&mut self, value: Option<String>, after: &mut Peekable<impl Iterator<Item = String>>) {
        let opens_a_number = |word: &String| word.starts_with(|c: char| c.is_ascii_digit() || c == '.');
        let value = value.or_else(|| after.next_if(opens_a_number));
        self.say("-l", value.map(|value| format!("-l{value}")));
    }
}

/// The letters of the options of `om make` that take no value.
const NO_VALUE: &str = "BSiknv";

/// What is said of a letter of `words` that is make's option for something `om make` does
/// not do, and that this program has another use for in its other commands. A line that
/// has one is refused by name.
pub fn refused(words: &[String]) -> Option<String> {
    let given = words.iter().take_while(|word| *word != "--");
    given.filter_map(|word| word.strip_prefix('-')).find_map(|letters| {
        match letters.trim_start_matches(|c| NO_VALUE.contains(c) || TELLS.contains(c)).chars().next()? {
            'o' => Some(
                "`-o FILE` is make's option to take a file for older than anything, which `om make` has not. The \
                 directory a run writes its release targets in is `--output-dir`"
                    .to_string(),
            ),
            'I' => Some(
                "`-I DIR` is make's option for where a build configuration finds what it includes, which `om make` has \
                 not: the plan is the whole of the build"
                    .to_string(),
            ),
            _ => None,
        }
    })
}

/// The letters of the options that say how make reports and take no value, and of those
/// it takes and does nothing by.
const TELLS: &str = "bdmrRsw";

/// The option that carries what [`plain`] took off a command line.
pub const REPORTING: &str = "--reporting";

/// What `--jobs` has where a run names no number.
pub const UNLIMITED: &str = "unlimited";

/// `words`, the command line of an `om make`, as its [`Args`](super::make::Args) take
/// them: what says how to report is in one [`REPORTING`] for each option, ahead of the
/// others, and a `-j` with no number after it is `--jobs unlimited`. `-j all` builds the
/// target `all`.
pub fn plain(words: &[String]) -> Vec<String> {
    let mut reporting = Reporting::default();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut words = words.iter().cloned().peekable();
    while let Some(word) = words.next() {
        // What follows `--` is no option.
        if word == "--" {
            out.push(word);
            out.extend(words);
            break;
        }
        let Some(word) = reporting.option(&word, &mut words) else { continue };
        let jobs = word.strip_prefix('-').and_then(|letters| letters.strip_suffix('j'));
        if word != "--jobs" && !jobs.is_some_and(|before| before.chars().all(|c| NO_VALUE.contains(c))) {
            out.push(word);
            continue;
        }
        let number = |word: &String| !word.is_empty() && word.chars().all(|c| c.is_ascii_digit());
        out.push(word);
        out.push(words.next_if(number).unwrap_or_else(|| UNLIMITED.to_string()));
    }
    let carried: Vec<String> = reporting.0.into_iter().map(|word| format!("{REPORTING}={word}")).collect();
    out.splice(0..0, carried);
    out
}

/// The number of jobs `--jobs` names.
pub fn jobs(number: &str) -> Result<usize, String> {
    match number.parse() {
        Ok(jobs) if jobs > 0 => Ok(jobs),
        Err(_) if number == UNLIMITED => Ok(usize::MAX),
        _ => Err("the number of jobs is 1 or more".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    /// Each option make has for how it reports is taken off the line, whatever it is
    /// written together with, and what stands after it is a target where make takes it
    /// for one. Recorded from GNU Make 4.3: what `MAKEFLAGS` holds in a recipe.
    #[test]
    fn what_says_how_to_report_is_taken_as_make_takes_it() {
        for (line, left, letters, others) in [
            ("-wsrRkB", "-kB", "Rrsw", ""),
            ("-s -w all", "all", "sw", ""),
            ("-R", "", "Rr", ""),
            ("-d b", "b", "d", ""),
            ("--debug=b b", "b", "", "--debug=b"),
            ("--trace", "", "", "--trace"),
            ("--no-print-directory -s", "", "s", "--no-print-directory"),
            ("-w --no-print-directory", "", "", "--no-print-directory"),
            ("--no-print-directory -w", "", "", "--no-print-directory"),
            ("--trace --no-print-directory --debug=b -Oline -l4", "", "", "-l4 -Oline --debug=b --trace --no-print-directory"),
            ("-l 4 -s", "", "s", "-l4"),
            ("-l b", "b", "", ""),
            ("-sl2 b", "b", "s", "-l2"),
            ("--load-average 3 b", "b", "", "-l3"),
            ("--max-load=2.5", "", "", "-l2.5"),
            ("-Oline -s", "", "s", "-Oline"),
            ("-O b", "b", "", "-Otarget"),
            ("--output-sync=none", "", "", "-Onone"),
            ("--warn-undefined-variables", "", "", "--warn-undefined-variables"),
            ("--quiet --no-silent", "", "", ""),
            ("-b -m b", "b", "", ""),
            ("-j b", "-j unlimited b", "", ""),
            ("-kj", "-kj unlimited", "", ""),
            ("-sj 2 b", "-j 2 b", "s", ""),
            ("--jobs 2 b", "--jobs 2 b", "", ""),
            ("--jobs b", "--jobs unlimited b", "", ""),
            ("-j4 -C dir -W s b X=-s", "-j4 -C dir -W s b X=-s", "", ""),
            ("-- -s", "-- -s", "", ""),
        ] {
            let mut said = Reporting::default();
            let mut rest: Vec<String> = Vec::new();
            for word in plain(&words(line)) {
                match word.strip_prefix(REPORTING).and_then(|word| word.strip_prefix('=')) {
                    Some(word) => said.take(word),
                    None => rest.push(word),
                }
            }
            let mut single: Vec<char> = said.letters().collect();
            single.sort_unstable();
            let others_said: Vec<&str> = said.words().map(String::as_str).collect();
            let found = (rest.join(" "), single.into_iter().collect::<String>(), others_said.join(" "));
            assert_eq!(found, (left.to_string(), letters.to_string(), others.to_string()), "{line}");
        }
    }

    /// A make another started, or told to work in a directory, names that, unless it was
    /// told to be silent or to name none. What it is told itself is over what it was handed.
    /// Recorded from GNU Make 4.3: what `MAKEFLAGS` holds in a recipe of such a make.
    #[test]
    fn a_make_another_started_names_its_directory() {
        for (line, handed, letters, others) in [
            ("a", "", "w", ""),
            ("a", "-s", "s", ""),
            ("a", "--no-print-directory", "", "--no-print-directory"),
            ("--no-print-directory a", "-w", "", "--no-print-directory"),
            ("-s a", "-w", "sw", ""),
            ("-w a", "--no-print-directory", "", "--no-print-directory"),
        ] {
            let told = |line: &str| {
                let mut said = Reporting::default();
                words(line).iter().filter(|word| word.starts_with('-')).for_each(|word| said.take(word));
                said
            };
            let mut said = told(line);
            said.take_up(told(handed));
            said.name_the_directory();
            let mut single: Vec<char> = said.letters().collect();
            single.sort_unstable();
            let others_said: Vec<&str> = said.words().map(String::as_str).collect();
            assert_eq!((single.into_iter().collect::<String>(), others_said.join(" ")), (letters.into(), others.into()), "{line} under {handed}");
        }
    }

    /// `-o` and `-I` are refused as the options of make they are, wherever they stand, and
    /// a value that looks like one is none.
    #[test]
    fn what_make_means_otherwise_is_refused_by_name() {
        for (line, says) in [
            ("-o a.txt b", Some("`-o FILE`")),
            ("b -oa.txt", Some("`-o FILE`")),
            ("-ksoa.txt b", Some("`-o FILE`")),
            ("-I inc b", Some("`-I DIR`")),
            ("-Iinc", Some("`-I DIR`")),
            ("-Cout b", None),
            ("-Oline b", None),
            ("-Wfoo --output-dir out b", None),
            ("-- -o", None),
        ] {
            let found = refused(&words(line));
            assert_eq!(found.is_some(), says.is_some(), "{line}: {found:?}");
            assert!(says.is_none_or(|says| found.unwrap().contains(says)), "{line}");
        }
    }
}
