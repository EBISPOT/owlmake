//! `plugins` — say whose commands the plugins of the ontology command have.
//!
//! A plugin adds commands that its name opens (`uberon:merge-species`). owlmake loads none:
//! it runs the commands of the plugins below itself, so a step that names one needs no
//! plugin. A build that is asked for plugins says so here and writes no file. A plugin
//! owlmake knows nothing of is an error, since no step that runs a command of it could be
//! carried out.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::Context as _;
use clap::Args as ClapArgs;

/// A plugin whose commands owlmake runs itself.
struct Plugin {
    /// What each of its commands opens with, which is the name of its file.
    name: &'static str,
    /// Those owlmake has.
    commands: &'static [&'static str],
    /// Those it does not have: a step that runs one is refused by its name.
    without: &'static [&'static str],
}

const PLUGINS: &[Plugin] = &[
    Plugin { name: "flybase", commands: &["rewrite-def"], without: &[] },
    Plugin { name: "kgcl", commands: &["mint"], without: &["apply", "extract", "store"] },
    Plugin {
        name: "odk",
        commands: &["check-align", "extract-orcids", "normalize", "subset"],
        without: &["check", "import", "obsolete-replace"],
    },
    Plugin { name: "sssom", commands: &["inject", "rename", "xref-extract"], without: &[] },
    Plugin {
        name: "uberon",
        commands: &["create-species-subset", "inference-diff", "merge-equivalent-sets", "merge-species"],
        without: &[],
    },
    Plugin { name: "upheno", commands: &["extract-upheno-relations"], without: &[] },
];

/// The name owlmake has the command `word` names under (`subset`, for `odk:subset`), where
/// it is one of a plugin's that owlmake has. A command of `sssom` has its whole name.
pub fn bare_name(word: &str) -> Option<&str> {
    let (plugin, bare) = word.split_once(':').filter(|(plugin, _)| *plugin != "sssom")?;
    PLUGINS.iter().find(|known| known.name == plugin)?.commands.contains(&bare).then_some(bare)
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
            files = PLUGINS.iter().map(|plugin| plugin.name.to_string()).collect();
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
    let known = |name: &String| PLUGINS.iter().find(|plugin| plugin.name == name);
    let unknown: Vec<String> = names.iter().filter(|name| known(name).is_none()).cloned().collect();
    if !unknown.is_empty() {
        anyhow::bail!(
            "owlmake loads no ROBOT plugin, and does not have the commands of {}: no step that runs one can be carried out",
            listed(&unknown)
        );
    }
    let without = names.iter().filter_map(known);
    let without: Vec<String> =
        without.flat_map(|plugin| plugin.without.iter().map(|command| format!("{}:{command}", plugin.name))).collect();
    let but = if without.is_empty() { String::new() } else { format!(", but for {}, which it does not have", listed(&without)) };
    println!("owlmake installs no plugin: it runs the commands of {} itself{but}.", listed(&names));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The command line has each command the list says owlmake has, and none of the others.
    #[test]
    fn a_plugins_commands_are_those_of_the_command_line() {
        let cli = <crate::cli::Cli as clap::CommandFactory>::command();
        for plugin in PLUGINS.iter().filter(|plugin| plugin.name != "sssom") {
            for command in plugin.commands {
                assert_eq!(bare_name(&format!("{}:{command}", plugin.name)), Some(*command));
                assert!(cli.find_subcommand(command).is_some(), "{command}");
            }
            for command in plugin.without {
                assert_eq!(bare_name(&format!("{}:{command}", plugin.name)), None, "{command}");
            }
        }
        for word in ["sssom:rename", "human_subset", "uberon:human_subset", "obo:subset"] {
            assert_eq!(bare_name(word), None, "{word}");
        }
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
