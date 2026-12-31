//! `runoak` — the ontology-access CLI surface a repo's QC targets call by that
//! name. MONDO's `test` runs `runoak -i pronto:mondo.obo ontology-metadata` to
//! assert the released `.obo` parses and to print its version metadata, so
//! owlmake answers to the name directly rather than leaving the check to die as
//! a missing command.
//!
//! `ontology-metadata` takes a `pronto:` OBO input, which is parsed in full and its header
//! echoed as YAML, and `diff` two `simpleobo:` inputs, which it compares as KGCL changes
//! (see `runoak_diff`). The other commands read an ontology's SQL database (see `oak`). A
//! command or an option that is not here is refused by its name.
//!
//! The metadata is a YAML fragment derived from the document header:
//!
//! ```text
//! owl:versionInfo:
//! - obo:{ontology}/{data-version}{ontology}.owl
//! ```
//!
//! with `{}` for a header that carries no `data-version`. The file is parsed in
//! full first, so a document the reader cannot make sense of fails the check
//! rather than printing metadata for a file nothing could load.

use std::io::BufRead;

pub fn main(args: &[String]) -> i32 {
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("runoak: {e}");
            1
        }
    }
}

/// The commands that are run.
pub(crate) const COMMANDS: &[&str] = &["ontology-metadata", "diff", "annotate", "lexmatch", "diff-via-mappings", "statistics"];

/// The options that go ahead of any command, each with whether a value follows it.
const GLOBAL: &[(&str, bool)] = &[("--input", true), ("--stacktrace", false)];

/// The options of `command`, each with whether a value follows it.
fn options_of(command: &str) -> &'static [(&'static str, bool)] {
    match command {
        "diff" => &[
            ("--other-ontology", true),
            ("--output", true),
            ("--output-type", true),
            ("--statistics", false),
            ("--group-by-property", true),
        ],
        "annotate" => &[("--matches-whole-text", false), ("--text-file", true), ("--output", true), ("--output-type", true)],
        "lexmatch" => &[("--output", true)],
        "diff-via-mappings" => &[("--other-ontology", true), ("--mapping-input", true), ("--output", true)],
        "statistics" => &[("--has-prefix", true)],
        _ => &[],
    }
}

/// The long name of an option `command` has a short one for.
fn long_name(option: &str) -> &str {
    match option {
        "-i" => "--input",
        "-X" => "--other-ontology",
        "-o" => "--output",
        "-O" => "--output-type",
        _ => option,
    }
}

/// The options a line gives, by their long names.
struct Given {
    options: Vec<(String, String)>,
}

impl Given {
    fn value(&self, option: &str) -> Option<String> {
        self.options.iter().rev().find(|(name, _)| name == option).map(|(_, value)| value.clone())
    }

    fn has(&self, option: &str) -> bool {
        self.options.iter().any(|(name, _)| name == option)
    }

    fn needed(&self, option: &str) -> anyhow::Result<String> {
        self.value(option).ok_or_else(|| anyhow::anyhow!("no {option} given"))
    }
}

fn run(args: &[String]) -> anyhow::Result<()> {
    let mut given = Given { options: Vec::new() };
    let mut command: Option<&str> = None;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        if !word.starts_with('-') {
            match command {
                None if COMMANDS.contains(&word.as_str()) => command = Some(word),
                None => anyhow::bail!("unsupported command `{word}` ({})", COMMANDS.join(", ")),
                Some(command) => anyhow::bail!("unsupported argument `{word}` of `{command}`"),
            }
            continue;
        }
        let (name, joined) = match word.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_string())),
            _ => (long_name(word), None),
        };
        let options = command.map_or(GLOBAL, options_of);
        let value = match options.iter().find(|(option, _)| *option == name) {
            None => anyhow::bail!("unsupported option `{word}`"),
            Some((_, false)) if joined.is_none() => String::new(),
            Some((_, false)) => anyhow::bail!("the option `{name}` takes no value"),
            Some((_, true)) => match joined.or_else(|| words.next().cloned()) {
                Some(value) => value,
                None => anyhow::bail!("the option `{word}` needs a value"),
            },
        };
        given.options.push((name.to_string(), value));
    }
    let Some(command) = command else { anyhow::bail!("no command given") };
    let Some(input) = given.value("--input") else { anyhow::bail!("no --input given ahead of `{command}`") };
    match command {
        "diff" => {
            let strip = |s: &str| {
                s.strip_prefix("simpleobo:")
                    .or_else(|| s.strip_prefix("pronto:"))
                    .map(str::to_string)
                    .ok_or_else(|| anyhow::anyhow!("unsupported input selector `{s}` (simpleobo:<file>.obo)"))
            };
            super::runoak_diff::run(&super::runoak_diff::DiffArgs {
                old_path: strip(&input)?,
                new_path: strip(&given.needed("--other-ontology")?)?,
                output: given.value("--output"),
                output_type: given.value("--output-type").unwrap_or_else(|| "yaml".to_string()),
                statistics: given.has("--statistics"),
                group_by: given.value("--group-by-property"),
            })
        }
        "ontology-metadata" => ontology_metadata(&input),
        _ => of_a_database(command, &input, &given),
    }
}

/// The commands that read an ontology's SQL database.
#[cfg(not(target_arch = "wasm32"))]
fn of_a_database(command: &str, input: &str, given: &Given) -> anyhow::Result<()> {
    use super::oak;
    let out = match command {
        "annotate" => {
            if !given.has("--matches-whole-text") {
                anyhow::bail!("`annotate` needs `--matches-whole-text`: names within a line are not looked for");
            }
            match given.value("--output-type").as_deref() {
                Some("csv") => oak::annotate::table(input, &given.needed("--text-file")?)?,
                other => anyhow::bail!("unsupported output type `{}` of `annotate` (csv)", other.unwrap_or("yaml")),
            }
        }
        "lexmatch" => oak::lexmatch::mappings(input)?,
        "diff-via-mappings" => {
            let other = given.needed("--other-ontology")?;
            oak::diff_via_mappings::report(input, &other, &given.needed("--mapping-input")?)?
        }
        "statistics" => match given.options.iter().filter(|(name, _)| name == "--has-prefix").count() {
            1 => oak::statistics::report(input, &given.needed("--has-prefix")?)?,
            count => anyhow::bail!("`statistics` is of one `--has-prefix`, and {count} are given"),
        },
        _ => unreachable!("`{command}` is none of the commands"),
    };
    match given.value("--output") {
        Some(path) => std::fs::write(&path, out).map_err(|e| anyhow::anyhow!("writing {path}: {e}")),
        None => {
            use std::io::Write;
            Ok(std::io::stdout().write_all(out.as_bytes())?)
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn of_a_database(command: &str, _: &str, _: &Given) -> anyhow::Result<()> {
    anyhow::bail!("`{command}` reads an SQL database, which this build cannot")
}

fn ontology_metadata(input: &str) -> anyhow::Result<()> {
    let Some(path) = input.strip_prefix("pronto:") else {
        anyhow::bail!("unsupported input selector `{input}` (only pronto:<file>.obo)");
    };

    // Parse the whole document — the check is that the file LOADS — and read
    // the header tags the metadata is built from.
    let f = std::fs::File::open(path).map_err(|e| anyhow::anyhow!("opening {path}: {e}"))?;
    let _ = crate::io::obo::load(std::io::BufReader::new(f))
        .map_err(|e| anyhow::anyhow!("parsing {path}: {e}"))?;
    let f = std::fs::File::open(path).map_err(|e| anyhow::anyhow!("opening {path}: {e}"))?;
    let mut ontology: Option<String> = None;
    let mut data_version: Option<String> = None;
    for line in std::io::BufReader::new(f).lines() {
        let line = line?;
        // The header ends at the first stanza.
        if line.starts_with('[') {
            break;
        }
        if let Some(v) = line.strip_prefix("ontology:") {
            ontology = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("data-version:") {
            data_version = Some(v.trim().to_string());
        }
    }
    match (ontology, data_version) {
        (Some(ont), Some(ver)) => {
            println!("owl:versionInfo:");
            println!("- obo:{ont}/{ver}{ont}.owl");
        }
        _ => println!("{{}}"),
    }
    Ok(())
}
