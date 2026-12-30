//! `plugins` — say whose commands the plugins of the ontology command have.
//!
//! A plugin adds commands that its name opens (`uberon:merge-species`). owlmake loads none:
//! it runs the commands of the plugins below itself, so a step that names one needs no
//! plugin. A build that is asked for plugins says so here and writes no file. A plugin
//! owlmake knows nothing of is an error, since no step that runs a command of it could be
//! carried out.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use anyhow::Context as _;
use clap::Args as ClapArgs;

/// The plugins whose commands owlmake runs itself, each by what its commands open with,
/// which is the name of its file, and with those commands.
const PLUGINS: &[(&str, &[&str])] = &[
    ("flybase", &["rewrite-def"]),
    ("kgcl", &["apply", "extract", "mint", "store"]),
    ("odk", &["check", "check-align", "extract-orcids", "import", "normalize", "obsolete-replace", "subset"]),
    ("sssom", &["inject", "rename", "xref-extract"]),
    ("uberon", &["create-species-subset", "inference-diff", "merge-equivalent-sets", "merge-species"]),
    ("upheno", &["extract-upheno-relations"]),
];

/// Every command of the plugins, as a chain names it: `odk:subset`.
pub fn commands() -> impl Iterator<Item = String> {
    PLUGINS.iter().flat_map(|(plugin, commands)| commands.iter().map(move |command| format!("{plugin}:{command}")))
}

/// The name owlmake has the command `word` under, `names` being those of its command line,
/// where `word` is a plugin's: the bare one (`subset`, for `odk:subset`), or the whole one
/// where the bare one says something else, or not enough (`odk:import` is no `import`).
/// Those of `sssom` have a command line of their own.
pub fn own_name<'a>(word: &'a str, names: &HashMap<String, ()>) -> &'a str {
    let bare = word.split_once(':').filter(|(plugin, bare)| {
        *plugin != "sssom" && PLUGINS.iter().any(|(name, commands)| name == plugin && commands.contains(bare))
    });
    match bare {
        Some((_, bare)) if !names.contains_key(word) => bare,
        _ => word,
    }
}

#[derive(ClapArgs)]
pub struct Args {
    /// The files of the plugins, each named as its commands are (`uberon.jar`): every one
    /// owlmake knows where neither a file nor a folder is given.
    pub plugins: Vec<String>,
    /// A folder of plugins, each `.jar` file in it one. One that is not there holds none.
    #[arg(long, value_name = "DIR")]
    pub folder: Vec<PathBuf>,
}

impl Args {
    /// The names of the plugins asked about.
    fn names(&self) -> anyhow::Result<BTreeSet<String>> {
        let mut files = self.plugins.clone();
        for folder in self.folder.iter().filter(|folder| folder.is_dir()) {
            let in_it = std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))?;
            for file in in_it {
                files.extend(Some(file?.file_name().to_string_lossy().into_owned()).filter(|file| file.ends_with(".jar")));
            }
        }
        if self.plugins.is_empty() && self.folder.is_empty() {
            files = PLUGINS.iter().map(|(name, _)| name.to_string()).collect();
        }
        Ok(files.iter().map(|file| name_of(file).to_string()).collect())
    }
}

/// The name of the plugin `named`, which is that of its file: what its commands open with.
fn name_of(named: &str) -> &str {
    let file = named.rsplit('/').next().unwrap_or(named);
    file.strip_suffix(".jar").unwrap_or(file)
}

/// `names` as a sentence has them.
fn listed(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    match &quoted[..] {
        [] => String::new(),
        [one] => one.clone(),
        [others @ .., last] => format!("{} and {last}", others.join(", ")),
    }
}

pub fn run(args: &Args) -> anyhow::Result<()> {
    let names: Vec<String> = args.names()?.into_iter().collect();
    if names.is_empty() {
        println!("owlmake installs no plugin, and none is named.");
        return Ok(());
    }
    let known = |name: &String| PLUGINS.iter().any(|(plugin, _)| plugin == name);
    let unknown: Vec<String> = names.iter().filter(|name| !known(name)).cloned().collect();
    if !unknown.is_empty() {
        anyhow::bail!(
            "owlmake loads no ROBOT plugin, and does not have the commands of {}: no step that runs one can be carried out",
            listed(&unknown)
        );
    }
    println!("owlmake installs no plugin: it runs the commands of {} itself.", listed(&names));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The command line has every command of a listed plugin, under a name of its own.
    #[test]
    fn a_plugins_commands_are_those_of_the_command_line() {
        let cli = <crate::cli::Cli as clap::CommandFactory>::command();
        let names: HashMap<String, ()> = cli.get_subcommands().map(|command| (command.get_name().to_string(), ())).collect();
        for (plugin, commands) in PLUGINS.iter().filter(|(plugin, _)| *plugin != "sssom") {
            for command in *commands {
                let word = format!("{plugin}:{command}");
                assert!(names.contains_key(own_name(&word, &names)), "{word}");
            }
        }
        for word in ["odk:import", "kgcl:extract", "sssom:rename", "human_subset", "uberon:human_subset", "obo:subset"] {
            assert_eq!(own_name(word, &names), word);
        }
        assert_eq!(own_name("odk:subset", &names), "subset");
    }

    #[test]
    fn a_plugin_is_named_by_its_file() {
        for (named, name) in [("uberon.jar", "uberon"), ("tmp/plugins/uberon.jar", "uberon"), ("a.b.jar", "a.b")] {
            assert_eq!(name_of(named), name);
        }
        assert!(run(&Args { plugins: vec!["odk.jar".into(), "uberon.jar".into()], folder: vec!["no-folder".into()] }).is_ok());
        let refused = run(&Args { plugins: vec!["odk.jar".into(), "other.jar".into()], folder: Vec::new() }).unwrap_err().to_string();
        assert!(refused.contains("the commands of `other`:"), "{refused}");
    }
}
