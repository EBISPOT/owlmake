//! The release a run writes as, and what it does otherwise for it.
//!
//! owlmake gives the correct result. A plan may state the ODK release, or the ROBOT
//! version, whose artefacts a repository has already published (`emulate_odk_version`,
//! `emulate_robot_version`), and its build then writes what the tools of that release
//! write, a fault of theirs included. What that changes is one list ([`list`]), and the
//! list is the only way to ask: code that does something for a release stands under
//! [`Behaviour::is_reproduced`], and nothing outside this module compares a release.
//! `docs/emulation.md` is the list as a page ([`page`]).
//!
//! Every owlmake process a build starts runs under the build's emulation
//! ([`arguments`]), so a step writes the same bytes whether it runs in the build's process
//! or in one of its own. A run no plan governs, and a plan that states no release,
//! reproduce nothing.

mod list;

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{bail, Result};

pub use list::{Behaviour, Entry, LIST};

type Version = (u32, u32, u32);

/// A release of the ODK a plan can have owlmake write as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Release {
    /// The ones before ODK 1.6. What ODK 1.6 has they have too, unless the list says it of
    /// them alone.
    Before1_6,
    V1_6,
    V1_6_1,
    /// ODK 1.7, and any after it.
    V1_7,
}

impl Release {
    fn name(self) -> &'static str {
        match self {
            Release::Before1_6 => "before 1.6",
            Release::V1_6 => "1.6",
            Release::V1_6_1 => "1.6.1",
            Release::V1_7 => "1.7",
        }
    }

    fn of_odk(version: Version) -> Release {
        match version {
            v if v < (1, 6, 0) => Release::Before1_6,
            v if v < (1, 6, 1) => Release::V1_6,
            v if v < (1, 7, 0) => Release::V1_6_1,
            _ => Release::V1_7,
        }
    }

    /// The release whose ROBOT behaves as `version` does: 1.9.8 is that of ODK 1.6, 1.9.10
    /// that of 1.6.1 and 1.9.11 that of 1.7.
    fn of_robot(version: Version) -> Release {
        match version {
            v if v < (1, 9, 8) => Release::Before1_6,
            v if v < (1, 9, 9) => Release::V1_6,
            v if v < (1, 9, 11) => Release::V1_6_1,
            _ => Release::V1_7,
        }
    }
}

/// Whose behaviour an entry of the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tool {
    Robot,
    /// The plugins of ROBOT the ODK has in its image.
    RobotPlugins,
    Owltools,
    /// SSSOM-Java: `sssom-cli`, and the `sssom:` commands of ROBOT.
    SssomJava,
    /// The `sssom` command.
    Sssom,
    DosdpTools,
    Kgx,
    Babelon,
    /// The Ontology Access Kit: `runoak`.
    Oak,
    /// `relation-graph`, by itself and as `semsql` runs it.
    RelationGraph,
    /// The `arq` of Jena.
    Arq,
    Tsvalid,
    Make,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Robot => "ROBOT",
            Tool::RobotPlugins => "The plugins of ROBOT",
            Tool::Owltools => "OWLTools",
            Tool::SssomJava => "SSSOM-Java (`sssom-cli` and the `sssom:` commands of ROBOT)",
            Tool::Sssom => "sssom",
            Tool::DosdpTools => "dosdp-tools",
            Tool::Kgx => "KGX",
            Tool::Babelon => "babelon",
            Tool::Oak => "OAK (`runoak`)",
            Tool::RelationGraph => "relation-graph, which `semsql` runs too",
            Tool::Arq => "Jena's `arq`",
            Tool::Tsvalid => "tsvalid",
            Tool::Make => "GNU Make",
        }
    }
}

/// What makes a behaviour an entry of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The tool is wrong, in one of the ways there are.
    Fault(Wrong),
    /// The tool does it one way and a later release, or owlmake, another, and neither is
    /// wrong: an order, a layout, the version of a vocabulary.
    Convention,
}

/// How a tool is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Wrong {
    /// It loses a statement.
    Loses,
    /// It changes what the ontology, or the set, says.
    Changes,
    /// It writes a file that is not valid for its format.
    Invalid,
    /// It refuses a valid input.
    Refuses,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Fault(Wrong::Loses) => "fault: loses a statement",
            Kind::Fault(Wrong::Changes) => "fault: changes what is said",
            Kind::Fault(Wrong::Invalid) => "fault: writes an invalid file",
            Kind::Fault(Wrong::Refuses) => "fault: refuses a valid input",
            Kind::Convention => "convention",
        }
    }
}

/// The releases a run writes as: a plan's `emulate_robot_version` and
/// `emulate_odk_version`, each where the plan states it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Emulation {
    robot: Option<Version>,
    odk: Option<Version>,
}

impl Emulation {
    pub fn of(odk: Option<Version>, robot: Option<Version>) -> Emulation {
        Emulation { robot, odk }
    }

    /// The emulation this process runs under.
    pub fn current() -> Emulation {
        governing().unwrap_or_default()
    }

    /// The release whose `tool` this writes as. ROBOT goes by its own version, which a
    /// repository with a ROBOT of its own states; the rest go by the ODK release, or by the
    /// one that has the stated ROBOT. What such a ROBOT says nothing of is a tool whose
    /// output no repository that states one has published.
    fn release_of(self, tool: Tool) -> Option<Release> {
        let (robot, odk) = (self.robot.map(Release::of_robot), self.odk.map(Release::of_odk));
        match tool {
            Tool::Robot => robot.or(odk),
            Tool::DosdpTools | Tool::Tsvalid | Tool::Make => odk,
            _ => odk.or(robot),
        }
    }

    /// Whether a run under this emulation does what the list says of `behaviour`.
    pub fn reproduces(self, behaviour: Behaviour) -> bool {
        let entry = behaviour.entry();
        self.release_of(entry.tool).is_some_and(|release| {
            entry.releases.contains(&release)
                || release == Release::Before1_6 && entry.releases.contains(&Release::V1_6)
        })
    }
}

/// The emulation this process runs under: `None` while no plan governs the run.
static GOVERNING: std::sync::Mutex<Option<Emulation>> = std::sync::Mutex::new(None);

/// What of the list this process reproduces, in the order of the list.
static REPRODUCED: [AtomicBool; LIST.len()] = [const { AtomicBool::new(false) }; LIST.len()];

/// Put this process under `emulation`, or under that of no plan.
pub fn set(emulation: Option<Emulation>) {
    let mut governing = GOVERNING.lock().unwrap_or_else(|e| e.into_inner());
    for (entry, reproduced) in LIST.iter().zip(&REPRODUCED) {
        reproduced.store(emulation.unwrap_or_default().reproduces(entry.behaviour), Ordering::Relaxed);
    }
    *governing = emulation;
}

fn governing() -> Option<Emulation> {
    *GOVERNING.lock().unwrap_or_else(|e| e.into_inner())
}

impl Behaviour {
    /// Whether this process does what the list says the tool does, and not what owlmake
    /// does without emulation.
    pub fn is_reproduced(self) -> bool {
        REPRODUCED[self as usize].load(Ordering::Relaxed)
    }

    pub fn entry(self) -> &'static Entry {
        &LIST[self as usize]
    }
}

/// What `robot --version` answers: the ROBOT the run writes as, or owlmake itself.
pub fn robot_version() -> String {
    match Emulation::current().robot {
        Some(version) => format!("ROBOT version {}", spelled(version)),
        None => format!("owlmake {}", env!("CARGO_PKG_VERSION")),
    }
}

fn spelled((major, minor, patch): Version) -> String {
    format!("{major}.{minor}.{patch}")
}

const ROBOT_ARGUMENT: &str = "__emulate-robot-version=";
const ODK_ARGUMENT: &str = "__emulate-odk-version=";

/// The arguments naming this process's emulation: `__emulate-robot-version=`, with nothing
/// after it where the plan states no version, and `__emulate-odk-version=` where it states
/// an ODK release. Every owlmake process a build starts is given them ahead of its command,
/// and takes them ([`take_arguments`]) before anything else. Empty while no plan governs the
/// run.
pub fn arguments() -> Vec<String> {
    let Some(Emulation { robot, odk }) = governing() else { return Vec::new() };
    let robot = format!("{ROBOT_ARGUMENT}{}", robot.map(spelled).unwrap_or_default());
    std::iter::once(robot).chain(odk.map(|odk| format!("{ODK_ARGUMENT}{}", spelled(odk)))).collect()
}

/// Take the [`arguments`] that lead `argv` off it, and put this process under the emulation
/// they name. An argv without them is left as it is.
pub fn take_arguments(argv: &mut Vec<String>) -> Result<()> {
    let version = |s: &str| -> Result<Version> {
        let parts: Result<Vec<u32>, _> = s.split('.').map(str::parse).collect();
        match parts.as_deref() {
            Ok(&[a, b, c]) => Ok((a, b, c)),
            _ => bail!("`{s}` is not a version"),
        }
    };
    let (mut robot, mut odk, mut taken) = (None, None, 0);
    for arg in argv.iter() {
        if let Some(v) = arg.strip_prefix(ROBOT_ARGUMENT) {
            robot = Some(if v.is_empty() { None } else { Some(version(v)?) });
        } else if let Some(v) = arg.strip_prefix(ODK_ARGUMENT) {
            odk = Some(version(v)?);
        } else {
            break;
        }
        taken += 1;
    }
    if taken == 0 {
        return Ok(());
    }
    let Some(robot) = robot else {
        bail!("`{ODK_ARGUMENT}` names an ODK release without `{ROBOT_ARGUMENT}`")
    };
    argv.drain(..taken);
    set(Some(Emulation { robot, odk }));
    Ok(())
}

/// The list as the page a person reads, `docs/emulation.md`. `om __emulation-page` prints
/// it.
pub fn page() -> String {
    use std::fmt::Write;
    let faults = LIST.iter().filter(|entry| entry.kind != Kind::Convention).count();
    let mut out = format!(
        "# What owlmake does otherwise for an ODK release\n\n\
         <!-- Made from src/emulation/list.rs by `om __emulation-page`. Change the list, not this page. -->\n\n\
         owlmake gives the correct result. Where the tool of an ODK release gives another, owlmake gives that one\n\
         only in a build whose `owlmake.yaml` states the release:\n\n\
         ```yaml\nemulate_odk_version: 1.6.1\n```\n\n\
         or, for a repository with a ROBOT of its own, `emulate_robot_version: 1.9.8`. `om` run by hand, and a file that\n\
         states neither, do nothing of what is listed here under what the tool does.\n\n\
         A **fault** is where the tool is wrong: it loses a statement, changes what the ontology says, writes a file that\n\
         is not valid for its format, or refuses a valid input. A **convention** is where neither is: an order, a layout,\n\
         the version of a vocabulary. The releases are those of the ODK whose tool does it: 1.6 has ROBOT 1.9.8, 1.6.1 has\n\
         1.9.10 and 1.7 has 1.9.11. A file that states a release before 1.6 has what is listed for 1.6 as well.\n\n\
         The list has {} entries, {faults} faults and {} conventions.\n",
        LIST.len(),
        LIST.len() - faults,
    );
    let mut tools: Vec<Tool> = LIST.iter().map(|entry| entry.tool).collect();
    tools.sort();
    tools.dedup();
    for tool in tools {
        let _ = write!(out, "\n## {}\n", tool.name());
        let mut entries: Vec<&Entry> = LIST.iter().filter(|entry| entry.tool == tool).collect();
        entries.sort_by_key(|entry| entry.kind == Kind::Convention);
        for entry in entries {
            let releases: Vec<&str> = entry.releases.iter().map(|release| release.name()).collect();
            let _ = write!(
                out,
                "\n### {}\n\n*{}; ODK {}*\n\n- The tool: {}\n- owlmake: {}\n",
                entry.name,
                entry.kind.name(),
                releases.join(", "),
                entry.tool_does,
                entry.owlmake_does
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_told_by_the_version_a_build_states() {
        for (odk, robot, of_robot, of_the_rest) in [
            (Some((1, 5, 4)), Some((1, 9, 7)), Release::Before1_6, Release::Before1_6),
            (Some((1, 6, 0)), Some((1, 9, 8)), Release::V1_6, Release::V1_6),
            (Some((1, 6, 1)), Some((1, 9, 10)), Release::V1_6_1, Release::V1_6_1),
            (Some((1, 7, 0)), Some((1, 9, 11)), Release::V1_7, Release::V1_7),
            (None, Some((1, 9, 7)), Release::Before1_6, Release::Before1_6),
            (None, Some((1, 9, 9)), Release::V1_6_1, Release::V1_6_1),
            (None, Some((1, 9, 12)), Release::V1_7, Release::V1_7),
        ] {
            let emulation = Emulation::of(odk, robot);
            assert_eq!(emulation.release_of(Tool::Robot), Some(of_robot), "{odk:?} {robot:?}");
            assert_eq!(emulation.release_of(Tool::Sssom), Some(of_the_rest), "{odk:?} {robot:?}");
        }
        assert_eq!(Emulation::of(None, Some((1, 9, 8))).release_of(Tool::DosdpTools), None);
    }

    #[test]
    fn without_emulation_nothing_of_the_list_is_reproduced() {
        for entry in LIST {
            assert!(!Emulation::default().reproduces(entry.behaviour), "{}", entry.name);
            assert!(!entry.releases.is_empty(), "{} names no release", entry.name);
            for text in [entry.tool_does, entry.owlmake_does] {
                assert!(text.ends_with('.') && !text.contains("  "), "{}: {text:?}", entry.name);
            }
        }
        let v1_5 = Emulation::of(Some((1, 5, 4)), Some((1, 9, 7)));
        assert!(v1_5.reproduces(Behaviour::UpdateDropsPrefixes) && v1_5.reproduces(Behaviour::DiffListsByKind));
        assert!(!Emulation::of(Some((1, 6, 0)), None).reproduces(Behaviour::DiffListsByKind));
    }
}
