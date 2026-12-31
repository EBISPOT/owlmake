//! `owlmake.yaml` — the declarative build plan.
//!
//! This is the on-disk, hand-editable description of a build: a repository's
//! options over owlmake's standard build, and what it states beyond them.
//! owlmake reads [`OwlmakeSpec`] from the file, resolves the standard build for
//! its options, lays the file's statements over it, and consults nothing else
//! about how the repository is built.
//!
//! The format is decoupled from owlmake's internal runtime types ([`Plan`],
//! [`Op`], [`Step`]) on purpose, so the file stays a stable, documented contract
//! even as the internals evolve. A JSON Schema is *derived* from these types
//! (via `schemars`), so it can never drift from what the loader accepts, and
//! loaded files are validated against it (via `jsonschema`) before use.

use anyhow::{bail, Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod keys;
mod written;
mod yaml;

use crate::plan::one_file::OneFile;
use crate::plan::{ArtefactPlan, ImportPlan, Plan};
use crate::build::recipe::FileOp;
use crate::plan::step::{self as step, AnnotateSpec, Op, SelectionSpec, Step};

/// Conventional filename of the build plan at the repository root. YAML is the
/// default — the plan is meant to be read and edited by hand, and YAML keeps the
/// recipe lines and long IRI lists legible.
pub const PLAN_FILE: &str = "owlmake.yaml";
/// The JSON spelling of the same plan (`--plan-format json`). Both are accepted
/// on load; committing both is fine as long as they describe the same build.
pub const PLAN_FILE_JSON: &str = "owlmake.json";

/// Serialization format of the plan file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanFormat {
    Yaml,
    Json,
}

impl PlanFormat {
    pub fn parse(name: &str) -> Result<PlanFormat> {
        match name.trim().to_ascii_lowercase().as_str() {
            "yaml" | "yml" => Ok(PlanFormat::Yaml),
            "json" => Ok(PlanFormat::Json),
            other => bail!("unknown plan format `{other}` (expected `yaml` or `json`)"),
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            PlanFormat::Yaml => PLAN_FILE,
            PlanFormat::Json => PLAN_FILE_JSON,
        }
    }

    /// The name of the plan file of a build that a make names by `build_files`
    /// ([`OwlmakeSpec::build_file`]), where it does: `sub.mk.owlmake.yaml`, for
    /// `make -f sub.mk`, and `a.mk,b.mk.owlmake.yaml` for `make -f a.mk -f b.mk`. It says the
    /// folder of a file that is in another one, so that two files of one name have a plan file
    /// each: `a+x.mk` for `a/x.mk`, and `up+x.mk` for `../x.mk`.
    pub fn file_name_for(self, build_files: &[PathBuf]) -> String {
        if build_files.is_empty() {
            return self.file_name().to_string();
        }
        let part = |part: std::path::Component| match part {
            std::path::Component::ParentDir => Some("up".to_string()),
            std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        };
        let named = |file: &PathBuf| file.components().filter_map(part).collect::<Vec<_>>().join("+");
        format!("{}.{}", build_files.iter().map(named).collect::<Vec<_>>().join(","), self.file_name())
    }

    /// The format a plan file's name implies (JSON only for a `.json` suffix).
    pub fn of_path(path: &Path) -> PlanFormat {
        match path.extension().and_then(|e| e.to_str()) {
            Some("json") => PlanFormat::Json,
            _ => PlanFormat::Yaml,
        }
    }
}

/// Whether `file` has the name of a plan file, of a build that a make names
/// ([`PlanFormat::file_name_for`]) or of a directory's own.
pub(crate) fn is_a_plan_file(file: &Path) -> bool {
    is_of_a_named_build(file) || file.file_name().is_some_and(|name| name == PLAN_FILE || name == PLAN_FILE_JSON)
}

/// Whether `file` has the name of the plan file of a build that a make names
/// ([`PlanFormat::file_name_for`]).
fn is_of_a_named_build(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let named = |own: &str| name.strip_suffix(own).and_then(|name| name.strip_suffix('.')).is_some_and(|name| !name.is_empty());
    [PLAN_FILE, PLAN_FILE_JSON].into_iter().any(named)
}

/// The plan file of the build that runs in `dir`, whichever spelling it uses.
pub fn find_in(dir: &Path) -> Result<Option<PathBuf>> {
    find_for(dir, &[])
}

/// The plan file in `dir` of the build that a make names by `build_files`, or of the one a make
/// there builds that names none.
///
/// A repo may commit both spellings; that is only meaningful if they describe the SAME
/// build, so when both are present they are compared and a mismatch is an error
/// rather than a silent choice between two different plans.
pub fn find_for(dir: &Path, build_files: &[PathBuf]) -> Result<Option<PathBuf>> {
    let yaml = dir.join(PlanFormat::Yaml.file_name_for(build_files));
    let json = dir.join(PlanFormat::Json.file_name_for(build_files));
    match (yaml.is_file(), json.is_file()) {
        (false, false) => Ok(None),
        (true, false) => Ok(Some(yaml)),
        (false, true) => Ok(Some(json)),
        (true, true) => {
            let a = serde_json::to_value(load(&yaml)?)?;
            let b = serde_json::to_value(load(&json)?)?;
            if a != b {
                bail!(
                    "{} and {} describe different builds — delete or regenerate one of them",
                    yaml.display(),
                    json.display()
                );
            }
            Ok(Some(yaml))
        }
    }
}

/// A path, or a list of several.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
enum OneOrSeveral {
    One(String),
    Several(Vec<String>),
}

/// A list of paths that a plan file states as the path where it is of one.
mod one_or_several {
    use super::OneOrSeveral;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::path::PathBuf;

    pub fn serialize<S: Serializer>(paths: &[PathBuf], to: S) -> Result<S::Ok, S::Error> {
        let named: Vec<String> = paths.iter().map(|path| path.to_string_lossy().into_owned()).collect();
        match <[String; 1]>::try_from(named) {
            Ok([one]) => OneOrSeveral::One(one).serialize(to),
            Err(several) => OneOrSeveral::Several(several).serialize(to),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<PathBuf>, D::Error> {
        Ok(match OneOrSeveral::deserialize(from)? {
            OneOrSeveral::One(one) => vec![one.into()],
            OneOrSeveral::Several(several) => several.into_iter().map(PathBuf::from).collect(),
        })
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_as_sent(c: &crate::io::Coding) -> bool {
    *c == crate::io::Coding::AsSent
}

/// `(1, 9, 10)` → `"1.9.10"`.
fn format_version(v: (u32, u32, u32)) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

/// `"1.9.8"` → `(1, 9, 8)`; a missing component reads as zero.
fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches('v');
    let mut it = s.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    Some((it.next()?, it.next().unwrap_or(0), it.next().unwrap_or(0)))
}

/// What a repository commits: `owlmake.yaml`.
///
/// One shape. The file is a set of options over owlmake's standard build, and
/// statements about the plan those options resolve to. Its top-level keys are
/// the repository's options — `release_artefacts`, `import_group`, `components`,
/// `report`, … (see [`crate::odk::builtin::Config`]) — and beside them what the
/// repository states outright: a target it builds in a way of its own, an
/// import or the pattern products it obtains its own way, the release version,
/// the ontology IRI, the output conventions it emulates. A statement overrides
/// or extends what the standard build derives; what the file leaves out is
/// derived. A file with no statements is the standard build for its options; a
/// file that states every target is a build of the repository's own; and every
/// file in between means what it says.
///
/// Every path in it is from the directory the build runs in, as a command line of a
/// step names it: `src/ontology` where the repository has that folder beside the file,
/// the file's own folder where it has not.
///
/// A repository whose build is all its own — one with no standard build to lean
/// on — says so with `use_builtin_rules: false`. Nothing is then derived: the
/// file names every target, every path and every switch, and an option of the
/// standard build is refused because nothing would read it.
///
/// An unknown key is an error wherever it stands ([`OwlmakeSpec::check`], [`keys`]).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OwlmakeSpec {
    /// Optional pointer to a (shared) JSON Schema for editor/CI validation. Not
    /// written by default — `owlmake schema` emits the canonical schema; the
    /// loader always validates against the built-in one regardless of this field.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// The lowest owlmake version that can build this plan.
    ///
    /// Set automatically to the version that GENERATED the file: a plan can only
    /// use the vocabulary its generator knew, so that version is by construction
    /// sufficient to execute it. An older binary reading a newer plan would
    /// otherwise fail somewhere in the middle of a build, on a step it cannot
    /// name — this turns that into one clear message before anything runs.
    ///
    /// Optional: a hand-written plan may omit it, and one without the field is
    /// accepted by every version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_owlmake_version: Option<String>,
    /// The file by which a make names the build this plan is of, from the directory both
    /// are in: `sub.mk`, for a recipe that runs `$(MAKE) -f sub.mk part.txt`. The plan file
    /// has that file's name before its own, `sub.mk.owlmake.yaml`, and the build runs in the
    /// directory it stands in. A list where the make is given several, which it reads one after
    /// the other: `[a.mk, b.mk]`, for `$(MAKE) -f a.mk -f b.mk`.
    ///
    /// Absent in the plan of the build that a make there runs when it names no file. A
    /// `Makefile` is named in a directory whose `owlmake.yaml` is of the build in its
    /// `src/ontology`.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "one_or_several")]
    #[schemars(with = "OneOrSeveral")]
    pub build_file: Vec<PathBuf>,
    /// Whether owlmake's built-in rules — the standard build — underlie this
    /// file. They do unless the file says otherwise: the rules for the options
    /// resolve to every target, path and switch the file does not state itself.
    ///
    /// `false` for a repository whose build is all its own. The file is then the
    /// whole build — every target under `targets`, every import under `imports`,
    /// the release `version`, the `ontology_iri`, the `reasoner` — and nothing is
    /// derived from a convention. An option of the standard build is refused in
    /// such a file, because nothing would read it.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub use_builtin_rules: bool,
    /// The standard build this file is written against: `odk-1.7`, the build ODK
    /// 1.7 generates for a configuration, `odk-1.6`, the one ODK 1.6 and 1.6.1
    /// generate, which is what a file that states none has, or `odk-1.5`, the one
    /// ODK 1.5, 1.5.1, 1.5.2 and 1.5.4 generate. It decides the
    /// options there are and the rules they resolve to, and nothing else: what
    /// the artefacts are written like is [`Self::emulate_odk_version`]'s.
    ///
    /// Refused in a file that says `use_builtin_rules: false`, which has no
    /// standard build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "crate::odk::builtin::StandardBuild")]
    pub standard_build: Option<crate::odk::builtin::StandardBuild>,
    /// The ODK release whose output this build emulates, e.g. `"1.6.1"`: the
    /// bytes its artefacts carry, not the rules that build them, which are those
    /// of the [`Self::standard_build`] whatever this says.
    ///
    /// A release settles more than a tool version does — the OBO extended prefix
    /// map a recipe copies out of the image, and the one `sssom parse` takes the
    /// namespaces of its prefixes from, are other ones in each — and a release
    /// neither writes nor reads OBO `[Instance]` frames.
    /// Absent, the artefacts are written under owlmake's own conventions: the
    /// current tool generation, and `[Instance]` frames written and read, unless
    /// `emulate_robot_version` states a tool version. A repository migrating from
    /// the release records it; one that wants its individuals in its OBO export
    /// deletes the line and keeps everything else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emulate_odk_version: Option<String>,
    /// The artefact-format generation this build emulates, e.g. `"1.9.8"`. Two
    /// byte-level behaviours flip at 1.9.9 — see `Plan::emulate_robot_version`
    /// for both — and no version writes or reads OBO `[Instance]` frames. Absent,
    /// it follows from `emulate_odk_version`; where that is absent too the
    /// artefacts are written under owlmake's own conventions, as it says.
    ///
    /// Stated by a repository that ships its own tool — EFO launches
    /// `../../bin/robot` at 1.9.7 — and so emulates a tool version and no
    /// release. Recording BOTH is an error unless they agree, because a plan that
    /// says two things about one behaviour cannot be obeyed: see
    /// [`OwlmakeSpec::check_emulation_versions`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emulate_robot_version: Option<String>,
    /// Ontology short id (e.g. `oba`). The built-in rules name the ontology's
    /// products after it, so a file that uses them states it. A build of the
    /// repository's own states it where its configuration names one: a Makefile
    /// that sets no `ONT` has none, and its targets are named as it names them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// The release version to stamp, as a default (typically `{today}`, the date
    /// of the build). Stated, it replaces the one the standard build derives; a
    /// build of the repository's own must state it, or the
    /// [`version_file`](Self::version_file) it is read from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// The file the release version is read from, stated in place of
    /// [`version`](Self::version). A run that names no version reads it, and a target
    /// that stamps the version fails where the file is missing or empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_file: Option<String>,
    /// The ontology's IRI, which the IRIs of its merged import are made from.
    /// Stated, it replaces the one the standard build derives from `uribase` and
    /// `id`; a build of the repository's own that merges its imports must state
    /// it. Nothing else reads it, so a build that merges none leaves it out: the
    /// IRI of a product is stated by the step that annotates it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ontology_iri: String,
    /// The repository's options for the standard build, held as written and in the
    /// order they were written.
    #[serde(flatten)]
    #[schemars(with = "crate::odk::builtin::Config")]
    pub options: serde_json::Map<String, serde_json::Value>,
    /// Whether imports are squashed into a single base-merged module. The standard
    /// build takes this from `import_group`; a build of the repository's own
    /// states it here.
    #[serde(default, skip_serializing_if = "is_false")]
    pub use_base_merging: bool,
    /// IRI patterns dropped from the merged import. From `import_group` in the
    /// standard build.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_iri_patterns: Vec<String>,
    /// How individuals are handled in the merged import — the `--individuals`
    /// setting of its module extraction:
    /// `include`/`minimal`/`definitions`/`exclude`. From `import_group` in the
    /// standard build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slme_individuals: Option<String>,
    /// Import products feeding the release. Each entry is the whole of how that
    /// import is obtained and cut: with the standard build it replaces the
    /// standard import of its id, and must be a product of `import_group`; a
    /// build of the repository's own lists every import here. A file may state an
    /// import in parts: the entries of one `id` are one import, and each of its fields
    /// is in one of them ([`written`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<ImportSpec>,
    /// The single merged-import file, when base-merging is on. The standard build
    /// derives it from `import_group`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_import: Option<String>,
    /// The ontology IRI to stamp on the merged import module. Without it the IRI is
    /// derived from `ontology_iri` and the module path (compression suffix and the
    /// ontology directory stripped).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_import_iri: Option<String>,
    /// Shard the merged import: one functional-syntax document per source
    /// ontology in this directory (`imports/merged`), and `merged_import` becomes
    /// the index that `owl:imports` them. Opt-in; without it the merged import is
    /// the single file `merged_import` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_import_shards: Option<String>,
    /// Cap on one shard file in bytes; a shard above it is split on its local ids
    /// (`mondo-000.owl`, …). Default 10 MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_import_shard_bytes: Option<usize>,
    /// What a bare `owlmake` builds, RESOLVED. A goal NAME (`all`) would need
    /// something outside the plan to say what it covered; the resolved list needs
    /// nothing. Stated, it is the whole list and replaces the one the standard
    /// build derives from its default goal. EFO's `all` covers `all_imports
    /// all_gwas all_components release qc`, so a bare build that stopped at the
    /// release artefacts would leave the QC unrun. A file in the list that nothing
    /// in the plan makes is a source the build needs, and fails without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_targets: Option<Vec<String>>,
    /// What a bare build makes for a run whose parameters are of other cases
    /// than their defaults', where that differs: `given` names the case of
    /// each parameter the answer depends on, as a target's `branches` do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_target_cases: Vec<GoalCaseSpec>,
    /// The runs that build nothing, whatever they name: the build needs a value they do not
    /// give, or give wrongly. `given` names the cases of the parameters of such a run, and
    /// `text` is what it says as it stops, which may refer to what the run gives
    /// (`{param:NAME}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<StopSpec>,
    /// Targets that are always out of date, never satisfied by a file of their
    /// name. Most name no file; one whose recipe writes its target is that file,
    /// made again on every run. Joined to the standard build's phony names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phony: Vec<String>,
    /// Paths the build writes on its way to something else and does not keep — a
    /// file it reaches only through a pattern, never named outright. Removed once
    /// the chain that needed it is done. Joined to the standard build's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transient_targets: Vec<String>,
    /// Files a line says are on the way to something else that `transient_targets` does not
    /// hold: those of a listing, stated as the pattern of what the names are made from
    /// (`each: '*.x'`, `as: '{each:stem}.y'`), which go as well, and one that is `precious` too
    /// and stays. A file of these is on the way while it is there as well: it is made again
    /// only with what needs it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub listed_on_the_way: Vec<String>,
    /// Which of those paths a run under other values of the switches keeps, and which
    /// others it does not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transient_target_cases: Vec<TransientCaseSpec>,
    /// A recipe that fails takes the file it was making with it. Without this the file
    /// stays as the recipe left it, and a later run may take it for made.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delete_on_error: bool,
    /// Targets whose files stay as they are when their recipe fails or the run is
    /// interrupted; `{stem}` in a name says it of what that pattern target makes.
    /// Joined to the standard build's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub precious: Vec<String>,
    /// Commands a build runs once, when it starts: a step that writes
    /// `{capture:NAME}` gets what the command of that name printed, as one
    /// line. They run in the order listed, and one may refer to another before
    /// it. Joined to the standard build's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captures: Vec<PlanCapture>,
    /// The parameters of the build: what a run may set as `NAME=value`, on its
    /// command line or in its environment, each with what it is when the run
    /// does not (`default`). A step that reads one says `{param:NAME}`. One
    /// that says `fixed` decided part of the plan's shape under its default — a
    /// target's name, a prerequisite, a path — and a run that gives it another
    /// value is refused. `VERSION` and `TODAY`, which any run may name on its command
    /// line, are listed where the environment of a run gives them a value as well, and
    /// `TODAY` where the day is not the clock's: its `default` is a literal, `{clock:FORMAT}`
    /// or what a file holds, `{file:PATH}`.
    ///
    /// Some are asked of the run and named by no line of one ([`crate::plan::asked`]). `origin
    /// NAME` is where the run gives `NAME` its value: `command line`, `environment`, or its
    /// `default` where it gives none (`file`, `undefined`). `origin NAME =` is that of a variable
    /// the build assigns, which takes none from the environment. `MAKECMDGOALS` is the targets
    /// the run is asked for, and `goals clean`, `goals but clean` and `goals with clean` those of
    /// them that are `clean`, those that are not, and `clean` where it is part of one.
    ///
    /// Joined to the standard build's.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub parameters: std::collections::BTreeMap<String, crate::plan::Parameter>,
    /// Paths owlmake's own engines produce without a recorded rule — the DOSDP
    /// pattern products and the per-import mirrors. A prerequisite naming one of
    /// these is satisfied by the build even though no target produces it. Joined
    /// to the standard build's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub native_targets: Vec<String>,
    /// The edit ontology, relative to the ontology directory. The standard build
    /// reads `<id>-edit.<edit_format>`; stated, this is the file every rule reads
    /// instead. A build of the repository's own names it here or has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_file: Option<String>,
    /// The `owl:imports` catalog file, relative to the ontology directory. The
    /// plan names it; execution reads it. Not inlined — Protégé writes that file.
    /// An option of the standard build as well as a plan field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_file: Option<String>,
    /// The DOSDP pattern set, enumerated at plan time. Stated, it replaces the set
    /// the standard build enumerates from the pattern directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dosdp: Option<DosdpSpec>,
    /// `--strict` parsing: structurally-broken RDF is rejected rather than
    /// repaired, so it decides which axioms survive a parse.
    #[serde(default, skip_serializing_if = "is_false")]
    pub strict: bool,
    /// `-x`/`--xml-entities` output: `&prefix;` entity references in RDF/XML, a
    /// byte-level change to every RDF/XML artefact.
    #[serde(default, skip_serializing_if = "is_false")]
    pub xml_entities: bool,
    /// The rebuild switches this plan exposes — the target groups a run may ask
    /// to rebuild rather than reuse. The VALUES are run inputs and are not
    /// recorded; the parameter space is. Stated, it is the whole list and
    /// replaces the groups the build derives from its switches; a target that
    /// exists only under a switch says so with `when`, and joins that switch's
    /// group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_groups: Option<Vec<crate::plan::RefreshGroup>>,
    /// The build-configuration variables whose value decides which rules exist,
    /// and the value this repository gives each. A run may assign one, but only
    /// to the value recorded here: the plan holds the rules of one branch, so a
    /// run asking for the other is refused rather than quietly given this one.
    /// Joined to the standard build's, the stated value winning.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub gating_flags: std::collections::BTreeMap<String, String>,
    /// How the build tells the values of a switch of `gating_flags` apart, for each it
    /// does not by comparing it with `true` alone. `ifneq ($(KEEP),false)` gives
    /// `compared_with: ['false']`: `false` turns `KEEP` off, and any other value leaves
    /// it on. `held` are the values the build is stated under whose text a step holds:
    /// a run gives that value and no other like it. Joined to the standard build's, the
    /// stated words winning. `VERSION` and `TODAY` are stated here too where a run may name
    /// one with another value than that of `gating_flags`: with `compared_with: ['']`, any
    /// that is not empty (`ifdef VERSION`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub switch_words: std::collections::BTreeMap<String, crate::plan::SwitchWords>,
    /// The variables this repository's build configuration assigns and its
    /// build reads, each with its value; `null` for a value no command line
    /// can spell. `om make NAME=value` for one of them gives the value stated
    /// here or is refused: the file describes the build under that value. One
    /// that is among the `parameters` as well is also read where it is not
    /// assigned: it is the parameter there, and has this value elsewhere.
    /// Joined to the standard build's, the stated value winning.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assigned: std::collections::BTreeMap<String, Option<String>>,
    /// Other values that the build itself gives `assigned` variables and
    /// `parameters` that are `fixed`: each entry is what a make one of its
    /// recipes starts is given (`$(MAKE) check TSV=data.tsv`), with what the
    /// make running the recipe was given. The file describes the build under each, and a target that
    /// comes out differently says so with a branch whose `assigned` is the
    /// entry. A run that gives exactly an entry's values builds under it.
    /// Stated, it replaces the entries the standard build derives from its recipes,
    /// also where it has none: the file does not say what is built under those. A
    /// value made of the names of the files a pattern names is a list of its
    /// words, with an `each` for those names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe_assignments: Option<Vec<RecipeValuesSpec>>,
    /// The variables the build exports: each is in the environment of every
    /// process a step starts, with this value, unless the run's command line
    /// gives it another. A value may refer to a parameter (`{param:NAME}`), to
    /// the version, and to a capture of the plan; one made of what commands
    /// print states them (`commands`), and they run when a target's recipe is
    /// about to. `null` is a variable of the standard build that is not
    /// exported. Joined to the standard build's, the stated value winning.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exported: std::collections::BTreeMap<String, Option<crate::plan::Exported>>,
    /// What is exported otherwise for a run of the other value of a rebuild
    /// switch (`group`, `value`), of other cases of parameters (`given`), or
    /// under an entry of `recipe_assignments` (`assigned`): each variable that
    /// differs, `null` where it is not exported.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exported_cases: Vec<ExportCaseSpec>,
    /// The options every run of the build has beside those of its command line:
    /// `always-make` (`-B`), `dry-run` (`-n`) and `keep-going` (`-k`). Joined to the
    /// standard build's, which has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub run_options: Vec<crate::plan::RunOption>,
    /// The shell the build's command lines run in, with the options that stand
    /// between it and a line: `[bash, -eu, -o, pipefail, -c]`. Without it a line
    /// runs in `/bin/sh -c`. It may be a script of the repository's, by its path from the
    /// directory the build runs in: `[./stamp.sh, -c]`.
    #[serde(default, skip_serializing_if = "crate::plan::RecipeShell::is_empty")]
    pub shell: crate::plan::RecipeShell,
    /// What the variables of the configuration are otherwise for a run of other
    /// values of the rebuild switches (`group` and `value`, or `groups`): each it
    /// assigns another value there (`assigned`), and each that decides the build
    /// there and only there under the value it has (`fixed`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub switch_variables: Vec<SwitchVariablesSpec>,
    /// What the variables of `assigned` are otherwise for a run of other cases of
    /// parameters (`given`), or under an entry of `recipe_assignments` (`assigned_by`), and
    /// that under values of the switches (`under`) where it is so for some alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assigned_cases: Vec<AssignedCaseSpec>,
    /// Build variables the executor reads at build time rather than at plan time
    /// — `SRC`, `OTHER_SRC`, `ROBOT`, `OBOBASE`, `MIRRORDIR`. They are
    /// recorded so a plan-only repo builds exactly what the plan was generated
    /// from: without `OTHER_SRC` the merged-import
    /// seed loses whole component branches. A stated variable is bound before the
    /// standard build's rules are built, so they read it too.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub variables: std::collections::BTreeMap<String, String>,
    /// The targets the repository builds in a way of its own — or, in a build of
    /// the repository's own, every target. Each replaces the standard target of
    /// that name, or is one the standard build does not have — unless it says
    /// `extends`, and then its `needs` join the standard target's and the standard
    /// steps stand. `artefact` makes it a release artefact; `when` names the
    /// switches it exists under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<ArtefactSpec>,
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// One import product.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportSpec {
    pub id: String,
    /// Upstream source URL, or `<custom mirror script>` for project scripts. The
    /// pipeline input is this ontology (mirrored under `mirror/<id>.owl`).
    /// An entry that `extends` leaves it out: the standard build derives it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Output module path, relative to `src/ontology` (`imports/<id>_import.owl`).
    /// An entry that `extends` leaves it out: the standard build derives it. So
    /// does a mirror the repository keeps for its own targets and makes into no
    /// module: that entry states `source` and `mirror_steps` alone, and its
    /// `mirror/<id>.owl` is built and kept as any other mirror is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
    /// The mirror→module pipeline: the ordered operations that turn the source
    /// ontology into the committed import module (`extract`/`filter`/`remove`/
    /// `rename`/…). Seed and exclude `term_files` are the paths the recipe
    /// names: a list made by a rule of its own (EFO's `imports/<id>_terms.txt`,
    /// a `cat` of lists under `iri_dependencies/`) is made before the pipeline
    /// reads it, and the pipeline reads what that rule wrote.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepSpec>,
    /// The import product declaration this module came from — mirror URL/type,
    /// base-IRI flags, `is_large`. A `--imports fresh` run reads these, so
    /// recording them keeps that path working from the plan alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<crate::odk::ImportProduct>,
    /// For a custom mirror (`mirror_type: custom`), the project's own
    /// `mirror-<id>` steps. owlmake cannot synthesize them — without these a
    /// plan-only fresh-import run has no way to produce `mirror/<id>.owl`. A
    /// mirror rule threads no model, so these are whole-command shell steps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirror_steps: Vec<StepSpec>,
    /// Appends this entry's `steps` to the end of the standard mirror→module
    /// pipeline for this import, which otherwise stands: the source, the output
    /// and the standard steps are derived as usual and need not be stated. This
    /// is how a repository states one extra operation over a module — COHO
    /// removes the subset properties its NCIT slice drags along with
    /// `remove --term oboInOwl:SubsetProperty --select children` — without
    /// restating the pipeline. Without it, the entry is the whole pipeline,
    /// taken as written.
    #[serde(default, skip_serializing_if = "is_false")]
    pub extends: bool,
    /// The files the mirror's rule is made from: those another rule makes
    /// (MONDO's `mirror/hgnc_gene.nt`, `mirror/ncbi_gene.nt`), built before the
    /// mirror steps run, and those the repository holds (EFO's
    /// `mondo_mirror_version.txt`). A mirror kept by default is made again when
    /// one of them is newer than it.
    /// A phony target whose recipe downloads such a file is named in the
    /// file's place, and is run before the mirror steps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirror_inputs: Vec<String>,
    /// What has to be there before the mirror steps run and is not what the mirror is
    /// made from: a directory they write to. It is made first where it is missing,
    /// and its age is never compared with the mirror's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirror_order_only: Vec<String>,
    /// The mirror's file is named by pattern rules alone and a phony target makes it
    /// (`mirror/%.owl: mirror-%`). While it is not there, the module is made again
    /// however new the module is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_intermediate: bool,
    /// The rule that makes the mirror stands whatever `MIR` is, or this plan is written with
    /// `MIR` off and has the rule, so a run that turns that off makes the mirror all the
    /// same.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_outside_its_switch: bool,
    /// A rule of the mirror's own makes it (`mirror/obi.owl:`), by steps that do not name it
    /// as what they write. One that is there is made again only where a file of
    /// `mirror_inputs` is newer.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_by_its_age: bool,
    /// Pattern rules alone make the mirror, from files they name (`mirror/%.owl: %.fetched`).
    /// While one of `mirror_inputs` or of `mirror_order_only` is not there and nothing
    /// makes it, there is no rule for the mirror, and one that is there is read as it is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_by_pattern: bool,
    /// The recipe that makes the mirror tests the switch of the imports beside its own
    /// (`if [ $(MIR) = true ] && [ $(IMP) = true ]`), so a run that turns either off leaves
    /// the mirror as it is, there or not.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_tests_imports: bool,
    /// The recipe that makes the mirror tests the switch of the mirrors, and the rule stands
    /// whatever that is: a run that turns it off has a rule for the mirror that does nothing.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_tests_its_switch: bool,
    /// How the mirror is made where a run under other values of the switches makes it by
    /// another rule than this entry's own, or has none, and where a run of another case of a
    /// parameter makes it otherwise. An entry whole for each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirror_branches: Vec<MirrorBranchSpec>,
}

/// The mirror of an import as a run under other values of the switches makes it, or one of
/// other cases of the parameters it depends on. Everything
/// but what selects it is as [`ImportSpec`] has it: a run it is for takes nothing of the
/// entry's own mirror. One without `mirror_steps` and with no address to fetch from is a
/// mirror nothing makes there, or, where it says what the mirror needs, one whose rule has no
/// recipe: that is made, and the mirror is as it stands. See [`crate::plan::MirrorBranch`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MirrorBranchSpec {
    /// The rebuild group whose switch this belongs to (`mirrors`, …), as `when` spells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The value of that group's switch which selects it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Where the values of several switches select it together, each with its group's
    /// name, in place of `group` and `value`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub groups: std::collections::BTreeMap<String, String>,
    /// The case of each parameter the mirror depends on which selects it, as a target's
    /// branch says it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<GivenSpec>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirror_steps: Vec<StepSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirror_inputs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirror_order_only: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_intermediate: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_outside_its_switch: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_by_its_age: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_by_pattern: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_tests_imports: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_tests_its_switch: bool,
}

impl MirrorBranchSpec {
    pub(crate) fn from_branch(b: &crate::plan::MirrorBranch) -> MirrorBranchSpec {
        let Selects { group, value, groups, given, .. } = Selects::of(&b.of);
        MirrorBranchSpec {
            group,
            value,
            groups,
            given,
            source: b.source.clone(),
            mirror_steps: b.mirror_steps.iter().map(StepSpec::from_step).collect(),
            mirror_inputs: b.mirror_inputs.clone(),
            mirror_order_only: b.mirror_order_only.clone(),
            mirror_intermediate: b.mirror_intermediate,
            mirror_outside_its_switch: b.mirror_outside_its_switch,
            mirror_by_its_age: b.mirror_by_its_age,
            mirror_by_pattern: b.mirror_by_pattern,
            mirror_tests_imports: b.mirror_tests_imports,
            mirror_tests_its_switch: b.mirror_tests_its_switch,
        }
    }

    fn into_branch(self) -> crate::plan::MirrorBranch {
        let Self { group, value, groups, given, .. } = self;
        crate::plan::MirrorBranch {
            of: Selects { group, value, groups, given, ..Selects::default() }.into_branch_of(),
            source: self.source,
            mirror_steps: self.mirror_steps.into_iter().map(StepSpec::into_step).collect(),
            mirror_inputs: self.mirror_inputs,
            mirror_order_only: self.mirror_order_only,
            mirror_intermediate: self.mirror_intermediate,
            mirror_outside_its_switch: self.mirror_outside_its_switch,
            mirror_by_its_age: self.mirror_by_its_age,
            mirror_by_pattern: self.mirror_by_pattern,
            mirror_tests_imports: self.mirror_tests_imports,
            mirror_tests_its_switch: self.mirror_tests_its_switch,
        }
    }
}

/// One SPARQL `--query`/`--select`/`--construct` invocation: the query file and
/// where its result is written. Named (rather than a positional pair) so the
/// `owlmake.json` is self-describing.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QueryResult {
    pub query: String,
    pub output: String,
}

impl QueryResult {
    fn from_pair((query, output): &(String, String)) -> Self {
        QueryResult { query: query.clone(), output: output.clone() }
    }
    fn into_pair(self) -> (String, String) {
        (self.query, self.output)
    }
}

/// A structured branch condition, e.g. `{ "condition": "file_exists", "filename":
/// "imports/foo.owl" }`. `condition` is one of `file_exists`, `file_non_empty`,
/// `file_missing`, `dir_exists` (each with a `filename`), or `shell` (with a
/// `command` evaluated by the shell as a fallback).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConditionSpec {
    pub condition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

impl ConditionSpec {
    fn from_condition(c: &crate::plan::step::Condition) -> Self {
        use crate::plan::step::Condition;
        let (condition, filename, command) = match c {
            Condition::FileExists(f) => ("file_exists", Some(f.clone()), None),
            Condition::FileNonEmpty(f) => ("file_non_empty", Some(f.clone()), None),
            Condition::FileMissing(f) => ("file_missing", Some(f.clone()), None),
            Condition::DirExists(f) => ("dir_exists", Some(f.clone()), None),
            Condition::Shell(c) => ("shell", None, Some(c.clone())),
        };
        ConditionSpec { condition: condition.into(), filename, command }
    }

    fn into_condition(self) -> crate::plan::step::Condition {
        use crate::plan::step::Condition;
        let f = self.filename.unwrap_or_default();
        match self.condition.as_str() {
            "file_exists" => Condition::FileExists(f),
            "file_non_empty" => Condition::FileNonEmpty(f),
            "file_missing" => Condition::FileMissing(f),
            "dir_exists" => Condition::DirExists(f),
            // `shell` (or any unrecognised kind) — fall back to a raw shell test.
            _ => Condition::Shell(self.command.unwrap_or(f)),
        }
    }
}

/// The DOSDP pattern set, resolved at plan time.
///
/// Ingest resolves the pattern directory once and enumerates it HERE, so
/// execution never `read_dir`s to discover which patterns to build and a missing
/// directory cannot skip the whole step in silence.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DosdpSpec {
    /// Where the generated definitions go (`../patterns/definitions.owl`).
    pub output: String,
    /// The query that derives the import seed's pattern half from the COMMITTED
    /// `output` when the DOSDP products are not regenerated (ODK `PAT=false`).
    ///
    /// That case is a DIFFERENT derivation, not a skipped one: with patterns
    /// regenerated the seed is the union of the per-pattern term files and
    /// `pattern_owl_seed.txt`, and without, the ODK runs this query over
    /// `definitions.owl` instead. Recorded because only the repo knows which
    /// query, and a plan-only build has to run it: with neither derivation, `cat
    /// $(PRESEED) $(TMPDIR)/all_pattern_terms.txt | sort | uniq` yields a seed
    /// short of every pattern term — and its exit status is `uniq`'s, so nothing
    /// reports the loss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_seed_query: Option<String>,
    /// The patterns that are BUILT: a template paired with its data table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<DosdpPattern>,
    /// What else the repository's rule for `output` merges with them, each file made by its
    /// own rule first where it has one: ZP's labels of the patterns its classes match.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged_with: Vec<String>,
    /// What happens to the per-pattern products once they are merged: the rest of
    /// the repo's `definitions.owl` pipeline, in order.
    ///
    /// The two `annotate`s that stamp the ontology and version IRI are always
    /// here; a repo may add more. OBA post-processes the merge with `query
    /// --update ../sparql/postprocess-definitions.ru`, which strips the placeholder
    /// location out of ~1,900 definitions and deletes the synonyms built from it.
    /// Deriving the tail from a convention instead would silently drop that
    /// update and publish a `definitions.owl` — and, because it is a source of the
    /// edit merge, an `oba.owl`, `oba-base.owl`, `oba-full.owl` and `oba-basic.owl`
    /// — that the repo never asked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepSpec>,
    /// Every template in the pattern directory — each file whose name ends
    /// `.yaml` or `.yml` — a SUPERSET of `patterns`: the
    /// prototype `pattern.owl` renders them all, and `dosdp validate` covers
    /// templates that have no data table yet. Recorded separately so neither
    /// can silently cover a subset.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub templates: Vec<String>,
}

/// One DOSDP pattern module: the template, the data table it is generated from,
/// and the options of the invocation that generates it.
///
/// A repository may run the generator over MORE THAN ONE data directory — HPO has
/// a `default` pipeline (`--restrict-axioms-to=logical`) and a `full` one
/// (unrestricted), and `patterns/definitions.owl` merges the products of both — so
/// the options belong to the module, not to the pattern set. The directory the
/// table sits in is also the BATCH: each `generate` invocation numbers its own
/// modules `urn:unnamed:ontology#ont1`, `#ont2`, … from one.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DosdpPattern {
    pub name: String,
    pub template: String,
    pub data: String,
    /// `--restrict-axioms-to`: `all` (the default), `logical`, or `annotation`,
    /// in any case. Any other value fails the build.
    ///
    /// It decides WHICH AXIOMS this module contains, so it is as much a part of
    /// what this plan builds as the pattern itself. MP asks for `logical`;
    /// generating everything instead adds 8,875 annotation assertions to its
    /// `definitions.owl` and carries them into every artefact that merges it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restrict_axioms: Option<String>,
    /// `--restrict-axioms-column`: a table column whose cell sets that ROW's
    /// kinds of axioms, `all`, `logical` or `annotation` in any case. An empty
    /// cell, or a table without the column, takes `restrict_axioms`; any other
    /// value fails the build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restrict_axioms_column: Option<String>,
    /// `--add-axiom-source-annotation`: annotate each generated axiom with the
    /// pattern IRI it came from.
    #[serde(default)]
    pub add_axiom_source_annotation: bool,
    /// `--axiom-source-annotation-property`: the property that annotation uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axiom_source_annotation_property: Option<String>,
    /// `--generate-defined-class`: mint each row's defined class from the
    /// pattern's `pattern_iri` and a hash of the row's fillers.
    #[serde(default)]
    pub generate_defined_class: bool,
    /// `--obo-prefixes`: read a CURIE whose prefix no prefix file names as an
    /// OBO identifier, and the standard prefixes (`rdfs`, `oio`, …) as theirs.
    /// Without it such a CURIE names no IRI.
    #[serde(default)]
    pub obo_prefixes: bool,
    /// `--prefixes`: the YAML file of CURIE prefixes the invocation reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefixes: Option<String>,
    /// `--ontology`: the file a filler's label and annotations are read from, with
    /// what it imports, by the catalog. A filler of an invocation that names none
    /// has its IRI where its label would stand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ontology: Option<String>,
    /// What the module's rule makes it from besides its template and its
    /// table — in the standard build, the preprocessed edit file
    /// (`tmp/<id>-preprocess.owl`). Each is brought up to date before the
    /// modules are looked at, and a module older than one of them is generated
    /// again: a module made before the edit file last changed, or before a
    /// `clean` removed what is built from it, is not current.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
}

/// One release artefact and its build pipeline.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArtefactSpec {
    /// Output filename (e.g. `oba-full.owl`). A rule whose steps thread an
    /// ontology writes it here, in the format the extension names. A file the
    /// rule's own commands write is the target as they leave it, and is read as
    /// an ontology only when a later step of the rule works on the model — so a
    /// `.json` data product is not parsed as OBO Graphs JSON.
    pub target: String,
    /// Of a pattern target (`{stem}`): the one name of its shape this entry is for. It
    /// says how that name is made by the rule the next entry with the same `target`
    /// states for all the others, where it is not made as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_for: Option<String>,
    /// Of a pattern target (`{stem}`): what its rule computes from the text its
    /// name holds, numbered from 1 in the order they stand here. The rest of the
    /// entry holds `{stem:1}` where the first of them goes, and an element of a list
    /// that is one of these and nothing else is each word of it. Their texts are as
    /// the build's commands write them: a path is one from the directory the build
    /// runs in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stem_values: Vec<crate::plan::stem_values::StemValue>,
    /// The pipeline input: the file the first step reads. It is made first, and
    /// its age compared with the target's, where it is among `needs`; any other
    /// is read as it stands, and is an error where it is not there. A file says it
    /// where it is not the first of `needs` that is not one of `order_only`, and `null`
    /// for a target that has none though it needs one ([`written`]). One that `extends`
    /// the standard target has the standard one's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// Everything this target depends on. Execution builds a prerequisite only
    /// when a target that needs it is missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// Which of `needs` are order-only: built first if missing, never compared
    /// with the target's age. Without them a rule whose only prerequisite is a
    /// DIRECTORY re-runs on every build, because a directory is touched by every
    /// file written into it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order_only: Vec<String>,
    /// Ordered operations applied to the input. None for a target that only groups
    /// others, or that `extends` a standard one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepSpec>,
    /// Set when ingest found no rule for this target. It blocks the release, so
    /// it is recorded: without it the artefact loads as one with no steps and
    /// silently builds nothing instead of reporting "no rule found".
    #[serde(default, skip_serializing_if = "is_false")]
    pub missing_rule: bool,
    /// The ontology in hand when the steps end is not the target, which is what a
    /// step makes of it: a `write` that names it, in a branch or ahead of the
    /// commands that go on to another file, or a `touch`. It may also be what the
    /// commands print (`stdout_file`), or no file at all.
    #[serde(default, skip_serializing_if = "is_false")]
    pub side_effect_only: bool,
    /// Where the recipe sends its console output (`… reason > $@`). The steps
    /// name only the intermediates they write with `-o`, so for a check built out
    /// of what its tool prints this is the only field that names the target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_file: Option<String>,
    /// The target whose steps make this one, where one run of a recipe makes several
    /// (`a.txt b.txt &: c.txt`). This entry then has no steps of its own. It is out of date
    /// by its own file and its `needs`, and is made by the steps of that target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_by: Option<String>,
    /// What the target needs by a rule of its own, which gives it no steps, where
    /// a pattern target makes it: `needs` lists these after what the pattern
    /// target needs for its name. A run makes the target by the pattern target
    /// the files there are call for, and where there is none for them it runs
    /// nothing and needs these alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_rule: Option<crate::plan::OwnRule>,
    /// Whether a pattern target makes this target for its name, said where the steps
    /// would tell it wrong. `true`: it does, though the steps are not that pattern
    /// target's — it cannot be stated for every name (`op: refused`), or more can be
    /// said for this one. While what the target needs is not there and nothing
    /// makes it, the target has no rule, and a file of its name stands. `false`: the
    /// target has a rule of its own, though its steps are the pattern target's, and
    /// the build fails where what it needs is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_pattern: Option<bool>,
    /// The target is made each time a run reaches it, however new its file is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub always: bool,
    /// The name is phony in the runs this is for, and not in all of them: a line says so under
    /// a value of a switch that has no part in the rule. Of what every run calls phony the
    /// plan's own `phony` says it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub phony: bool,
    /// Of a pattern target (`{stem}`): it is used only for a name whose `needs`
    /// are there already, and never where another pattern target would have to
    /// make one of them.
    #[serde(default, skip_serializing_if = "is_false")]
    pub terminal: bool,
    /// Of the pattern target for any name at all (`{stem}`): the names it makes none of,
    /// each a pattern (`{stem}.sh`). Those are of a kind the build knows by how they end, and
    /// where no other pattern target is for one it is a file of the repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_for: Vec<String>,
    /// The others that its recipe makes with it. Of a pattern target (`{stem}`), where one
    /// rule is for several (`%.g %.h: %.a`): a run that makes one of them on the way to
    /// another target has made them all, and keeps those it does not ask for first. Of any
    /// other target, where one run of a recipe makes several files and its steps name the
    /// one that is asked for (`a.txt b.txt &: c.txt` with `$@`): each is stated with the
    /// steps that make it, and a run takes those of the first that is out of date.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made_with: Vec<String>,
    /// The variables this target's steps are written under a value of its own for,
    /// each with that value, or `null` for one no command line spells. A run whose
    /// command line gives one another value is refused where it would make the
    /// target.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub own_variables: std::collections::BTreeMap<String, Option<String>>,
    /// The parameters whose value the recipe tells from the names of the files that the value
    /// opens, each with the ways to write it that this target's steps do not hold for: `.`,
    /// the folder the build runs in, and `./` for a folder written after it, since a file goes
    /// by its name without the `./`. A run that writes a value so is refused where it would
    /// make the target.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub not_written_as: std::collections::BTreeMap<String, Vec<String>>,
    /// How the target is built in a run in which some of its `needs` are one file: those a
    /// run names (`{param:X}.txt` and `b.txt` in a run with `X=b`), and those of a pattern
    /// target (`{stem}.txt` and `b.txt` for `b.out`). Its recipe reads each file it needs
    /// once, and `steps` are for files that are all told apart. A run in which names are one
    /// file that no entry says is refused where it would make the target.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub if_one_file: Vec<OneFileSpec>,
    /// What the recipe gives to the recipes run after it, and takes from those run
    /// before it.
    #[serde(default, skip_serializing_if = "crate::plan::RecipeVariables::is_empty")]
    pub recipe_variables: crate::plan::RecipeVariables,
    /// The target is an intermediate of a pattern-rule chain: nothing in the
    /// build configuration spells its concrete name. When it is missing and the
    /// target that needs it is otherwise up to date, the chain does not run and
    /// the file is not created (ECTO's `tmp/stamp-component-<x>.owl`). Or the build
    /// configuration says it is such a file (`.SECONDARY: mid.txt`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub intermediate: bool,
    /// What this target is built by under the OTHER value of a switch. Absent is
    /// the ordinary case: the other branch defines no rule, so under that value
    /// the target is not built and the committed file stands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<BranchSpec>,
    /// This entry ADDS its `needs` to the standard target of the same name, or to
    /// what a pattern target makes for the name, whose steps stand. Without it an
    /// entry is the whole of how the target is built, steps or none.
    ///
    /// Where the name holds `{stem}`, the entry is one more target for the names
    /// of that pattern, with `needs` and `steps` of its own: a run uses it for a
    /// name the standard one's `needs` are not there for. Without it, it stands
    /// in place of the standard one.
    #[serde(default, skip_serializing_if = "is_false")]
    pub extends: bool,
    /// Of a pattern target (`{stem}`) the standard build has too: the repository
    /// defines its rule again. Of two pattern targets that fit a name equally well a
    /// build uses the first, and a rule defined again stands behind all those there
    /// are. Without this key the entry stands where the standard target does.
    #[serde(default, skip_serializing_if = "is_false")]
    pub defined_again: bool,
    /// The rebuild groups this target exists under (`mirrors`, `imports`,
    /// `bridges`, …), as `--rebuild` and `--keep` spell them: it joins each.
    /// Kept, the target is not rebuilt and the file on disk stands, as for a
    /// standard target of the same group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub when: Vec<String>,
    /// The target is a release artefact: built by the release pipeline together
    /// with the other artefacts, in dependency order, and published with them.
    /// Said only of a target the standard build does not already build as one;
    /// a build of the repository's own says it of each of its artefacts.
    #[serde(default, skip_serializing_if = "is_false")]
    pub artefact: bool,
}

/// The directory a plan keeps its mirrors in, from the ontology directory: its
/// `MIRRORDIR`, or `mirror`.
pub(crate) fn mirror_dir(variables: &std::collections::BTreeMap<String, String>) -> &str {
    match variables.get("MIRRORDIR").map(|d| d.trim()) {
        Some(d) if !d.is_empty() => d,
        _ => "mirror",
    }
}

impl ImportSpec {
    /// The name `mirror-<id>`, where the mirror is stated as made from what it leaves.
    pub(crate) fn mirror_made_of(&self) -> Option<String> {
        let name = format!("mirror-{}", self.id);
        let of_branches = self.mirror_branches.iter().flat_map(|branch| &branch.mirror_inputs);
        self.mirror_inputs.iter().chain(of_branches).any(|input| *input == name).then_some(name)
    }

    pub fn from_plan(i: &ImportPlan) -> Self {
        ImportSpec {
            id: i.id.clone(),
            source: i.source.clone(),
            output: i.output.clone(),
            steps: i.steps.iter().map(StepSpec::from_step).collect(),
            extends: false,
            product: i.product.clone(),
            mirror_steps: i.mirror_steps.iter().map(StepSpec::from_step).collect(),
            mirror_inputs: i.mirror_inputs.clone(),
            mirror_order_only: i.mirror_order_only.clone(),
            mirror_intermediate: i.mirror_intermediate,
            mirror_outside_its_switch: i.mirror_outside_its_switch,
            mirror_by_its_age: i.mirror_by_its_age,
            mirror_by_pattern: i.mirror_by_pattern,
            mirror_tests_imports: i.mirror_tests_imports,
            mirror_tests_its_switch: i.mirror_tests_its_switch,
            mirror_branches: i.mirror_branches.iter().map(MirrorBranchSpec::from_branch).collect(),
        }
    }

    /// The import as the planner and executor hold it. `source` is taken as
    /// recorded — that is what recording it means. A `-base` product is resolved
    /// to its URL before it is written down, so re-resolving here would make a
    /// hand edit to the recorded source silently ineffective; and mirroring
    /// `mondo.owl` where `mondo/mondo-base.owl` was recorded pulls MONDO's whole
    /// closure, and BFO's disjointness with it, into EFO's module.
    ///
    /// Whether the module is already on disk, and what it lacks, are facts about
    /// this checkout and are derived here rather than read. `mirror_dir` is where
    /// the plan keeps its mirrors ([`mirror_dir`]).
    pub fn into_plan(self, dir: &Path, mirror_dir: &str, merged_cached: bool) -> ImportPlan {
        let mut plan = ImportPlan {
            id: self.id,
            source: self.source,
            output: self.output,
            steps: self.steps.into_iter().map(StepSpec::into_step).collect(),
            cached: false,
            absent: None,
            product: self.product,
            mirror_steps: self.mirror_steps.into_iter().map(StepSpec::into_step).collect(),
            mirror_inputs: self.mirror_inputs,
            mirror_order_only: self.mirror_order_only,
            mirror_intermediate: self.mirror_intermediate,
            mirror_outside_its_switch: self.mirror_outside_its_switch,
            mirror_by_its_age: self.mirror_by_its_age,
            mirror_by_pattern: self.mirror_by_pattern,
            mirror_tests_imports: self.mirror_tests_imports,
            mirror_tests_its_switch: self.mirror_tests_its_switch,
            mirror_branches: self.mirror_branches.into_iter().map(MirrorBranchSpec::into_branch).collect(),
            by_its_rule: false,
        };
        let (cached, absent) = crate::plan::gaps::import_state(dir, mirror_dir, &plan, merged_cached);
        plan.cached = cached;
        plan.absent = absent;
        plan
    }
}

impl ArtefactSpec {
    /// A target with nothing said about it yet.
    pub fn named(target: &str) -> ArtefactSpec {
        ArtefactSpec::from_plan(&ArtefactPlan {
            target: target.to_string(),
            input: None,
            needs: Vec::new(),
            order_only: Vec::new(),
            steps: Vec::new(),
            gaps: Vec::new(),
            absent: Vec::new(),
            missing_rule: false,
            intermediate: false,
            side_effect_only: false,
            stdout_file: None,
            made_by: None,
            own_rule: None,
            by_pattern: None,
            always: false,
            phony: false,
            terminal: false,
            not_for: Vec::new(),
            made_with: Vec::new(),
            only_for: None,
            own_variables: Default::default(),
            not_written_as: Default::default(),
            stem_values: Vec::new(),
            if_one_file: Vec::new(),
            recipe_variables: Default::default(),
            branches: Vec::new(),
        })
    }

    /// Refuse a target whose `stem_values` say nothing or say it of no name: each is of
    /// a target whose name holds `{stem}`, is made of those stated before it, and is
    /// one the target refers to; and each the target refers to is stated.
    fn stem_values_are_stated(&self) -> Result<()> {
        use crate::plan::stem_values::{reference, references, StemValue, KEY, MOST};
        let texts = |value: serde_json::Result<serde_json::Value>| -> Result<Vec<usize>> {
            fn refer(value: &serde_json::Value, found: &mut Vec<usize>) {
                match value {
                    serde_json::Value::String(text) => found.extend(references(text)),
                    serde_json::Value::Array(items) => items.iter().for_each(|v| refer(v, found)),
                    serde_json::Value::Object(fields) => fields.values().for_each(|v| refer(v, found)),
                    _ => {}
                }
            }
            let mut found = Vec::new();
            refer(&value.context("internal: a target did not serialize")?, &mut found);
            Ok(found)
        };
        let whole = ArtefactSpec { stem_values: Vec::new(), branches: Vec::new(), ..self.clone() };
        let ways = std::iter::once((&self.stem_values, texts(serde_json::to_value(whole)))).chain(self.branches.iter().map(|b| {
            let without = BranchSpec { stem_values: Vec::new(), ..b.clone() };
            (&b.stem_values, texts(serde_json::to_value(without)))
        }));
        for (values, by_the_target) in ways {
            let mut referred = by_the_target?;
            let refuse = |what: String| -> Result<()> { bail!("target `{}`: {what}", self.target) };
            if !values.is_empty() && !crate::plan::stems::holds_stem(&self.target) {
                return refuse(format!(
                    "it states `stem_values`, which say what is computed from the text `{}` stands for in a name, \
                     and its name holds none",
                    crate::plan::stems::STEM
                ));
            }
            if values.len() > MOST {
                return refuse(format!("it states {} `stem_values`, and a target has at most {MOST}", values.len()));
            }
            for (n, value) in (1..).zip(values) {
                let made_of: Vec<usize> = value.texts().iter().flat_map(|text| references(text)).collect();
                if let Some(later) = made_of.iter().find(|m| **m >= n) {
                    return refuse(format!("`{}` is made of `{}`, which is not stated before it", reference(n), reference(*later)));
                }
                referred.extend(made_of);
                if let StemValue::LookUp { variable, .. } = value {
                    if variable.matches(KEY).count() != 1 || variable == KEY {
                        return refuse(format!(
                            "the `variable` of `{}` names one variable for each text looked up, with `{KEY}` where the \
                             text stands in the name, and is `{variable}`",
                            reference(n)
                        ));
                    }
                }
            }
            if let Some(n) = referred.iter().find(|n| !(1..=values.len()).contains(n)) {
                return refuse(format!("it refers to `{}`, and states {} of its `stem_values`", reference(*n), values.len()));
            }
            if let Some(n) = (1..=values.len()).find(|n| !referred.contains(n)) {
                return refuse(format!("nothing refers to `{}` of its `stem_values`", reference(n)));
            }
        }
        Ok(())
    }

    /// The target as the planner and executor hold it.
    pub fn into_plan(self) -> ArtefactPlan {
        let steps: Vec<Step> = self.steps.into_iter().map(StepSpec::into_step).collect();
        let gaps = steps.iter().flat_map(|s| s.gaps()).collect();
        ArtefactPlan {
            target: self.target,
            input: self.input,
            needs: self.needs,
            order_only: self.order_only,
            steps,
            gaps,
            absent: Vec::new(),
            missing_rule: self.missing_rule,
            side_effect_only: self.side_effect_only,
            stdout_file: self.stdout_file,
            made_by: self.made_by,
            own_rule: self.own_rule,
            by_pattern: self.by_pattern,
            always: self.always,
            phony: self.phony,
            terminal: self.terminal,
            not_for: self.not_for,
            made_with: self.made_with,
            only_for: self.only_for,
            own_variables: self.own_variables,
            not_written_as: self.not_written_as,
            stem_values: self.stem_values,
            if_one_file: self.if_one_file.into_iter().map(OneFileSpec::into_plan).collect(),
            recipe_variables: self.recipe_variables,
            intermediate: self.intermediate,
            branches: self.branches.into_iter().map(BranchSpec::into_branch).collect(),
        }
    }

    pub fn from_plan(a: &ArtefactPlan) -> Self {
        ArtefactSpec {
            target: a.target.clone(),
            input: a.input.clone(),
            needs: a.needs.clone(),
            order_only: a.order_only.clone(),
            steps: a.steps.iter().map(StepSpec::from_step).collect(),
            missing_rule: a.missing_rule,
            side_effect_only: a.side_effect_only,
            stdout_file: a.stdout_file.clone(),
            made_by: a.made_by.clone(),
            own_rule: a.own_rule.clone(),
            by_pattern: a.by_pattern,
            always: a.always,
            phony: a.phony,
            terminal: a.terminal,
            not_for: a.not_for.clone(),
            made_with: a.made_with.clone(),
            only_for: a.only_for.clone(),
            own_variables: a.own_variables.clone(),
            not_written_as: a.not_written_as.clone(),
            stem_values: a.stem_values.clone(),
            if_one_file: a.if_one_file.iter().map(OneFileSpec::from_plan).collect(),
            recipe_variables: a.recipe_variables.clone(),
            intermediate: a.intermediate,
            branches: a.branches.iter().map(BranchSpec::from_branch).collect(),
            extends: false,
            defined_again: false,
            when: Vec::new(),
            artefact: false,
        }
    }
}

/// How a target is built where some of the names it needs are one file
/// ([`crate::plan::one_file::OneFile`]).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneFileSpec {
    /// Each file that several of the target's `needs` name, by those names.
    pub names: Vec<Vec<String>>,
    /// The file the pipeline opens with there, where it is another than the target's `input`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// What is done in place of the target's own `steps`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepSpec>,
}

impl OneFileSpec {
    fn from_plan(way: &crate::plan::one_file::OneFile) -> OneFileSpec {
        let steps = way.steps.iter().map(StepSpec::from_step).collect();
        OneFileSpec { names: way.names.clone(), input: way.input.clone(), steps }
    }

    fn into_plan(self) -> crate::plan::one_file::OneFile {
        let steps = self.steps.into_iter().map(StepSpec::into_step).collect();
        crate::plan::one_file::OneFile { names: self.names, input: self.input, steps }
    }
}

/// A value a recipe of the build gives a variable the configuration assigns,
/// as a file states it: the text, or, where it is made of the names of the
/// files a pattern names (`TSV="$^"`), its words, among them an `each` that
/// is read for those names when the plan is resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum RecipeValueSpec {
    Text(String),
    Words(Vec<String>),
}

/// The values of one entry of `recipe_assignments`, or of a branch or goal it
/// selects, by name.
pub type RecipeValuesSpec = std::collections::BTreeMap<String, RecipeValueSpec>;

/// `values` as a file states them: a value made of a pattern's names as its
/// words, one blank apart, and any other as its text.
fn recipe_values_spec(values: &std::collections::BTreeMap<String, String>) -> RecipeValuesSpec {
    let stated = |value: &String| match crate::plan::listing::holds_stand_in(value) {
        true => RecipeValueSpec::Words(value.split(' ').map(str::to_string).collect()),
        false => RecipeValueSpec::Text(value.clone()),
    };
    values.iter().map(|(name, value)| (name.clone(), stated(value))).collect()
}

/// The values a file states: words given one blank apart, as a make given
/// them reads them.
pub(crate) fn recipe_values(stated: RecipeValuesSpec) -> std::collections::BTreeMap<String, String> {
    stated
        .into_iter()
        .map(|(name, value)| match value {
            RecipeValueSpec::Text(text) => (name, text),
            RecipeValueSpec::Words(words) => (name, words.join(" ")),
        })
        .collect()
}

/// The fields a file states what selects a branch or a goal with: the group and
/// value of a switch, or those of several (`groups`), the values a recipe gives
/// (`assigned`), the cases of parameters (`given`), or both of these together, each alone or
/// with the values of switches beside it (`under`).
#[derive(Default)]
struct Selects {
    group: Option<String>,
    value: Option<String>,
    groups: std::collections::BTreeMap<String, String>,
    assigned: RecipeValuesSpec,
    given: Vec<GivenSpec>,
    under: std::collections::BTreeMap<String, String>,
}

impl Selects {
    fn of(of: &crate::plan::BranchOf) -> Selects {
        use crate::plan::BranchOf;
        let group = |flag: &String| crate::plan::switch_group_name(flag);
        match of {
            BranchOf::Switches(values) if values.len() == 1 => {
                let one = values.iter().next();
                Selects { group: one.map(|(flag, _)| group(flag)), value: one.map(|(_, v)| v.clone()), ..Selects::default() }
            }
            BranchOf::Switches(values) => {
                Selects { groups: values.iter().map(|(flag, v)| (group(flag), v.clone())).collect(), ..Selects::default() }
            }
            BranchOf::Assigned(values) => Selects { assigned: recipe_values_spec(values), ..Selects::default() },
            BranchOf::Parameters(cases) => Selects { given: GivenSpec::of(cases), ..Selects::default() },
            BranchOf::AssignedIn { values, cases } => {
                Selects { assigned: recipe_values_spec(values), given: GivenSpec::of(cases), ..Selects::default() }
            }
            BranchOf::Together { run, switches } => Selects { under: switches.clone(), ..Selects::of(run) },
        }
    }

    fn into_branch_of(self) -> crate::plan::BranchOf {
        use crate::plan::BranchOf;
        let one = self.group.map(|group| (group, self.value.unwrap_or_default()));
        let switches: std::collections::BTreeMap<String, String> = one
            .into_iter()
            .chain(self.groups)
            .map(|(group, value)| (crate::plan::switch_flag(&group), value))
            .collect();
        let run = match switches.is_empty() {
            false => return BranchOf::Switches(switches),
            true if !self.assigned.is_empty() && !self.given.is_empty() => {
                BranchOf::AssignedIn { values: recipe_values(self.assigned), cases: GivenSpec::cases(self.given) }
            }
            true if !self.assigned.is_empty() => BranchOf::Assigned(recipe_values(self.assigned)),
            true => BranchOf::Parameters(GivenSpec::cases(self.given)),
        };
        match self.under.is_empty() {
            true => run,
            false => BranchOf::Together { run: Box::new(run), switches: self.under },
        }
    }
}

impl BranchSpec {
    fn into_branch(self) -> crate::plan::Branch {
        let Self { group, value, groups, assigned, given, under, .. } = self;
        crate::plan::Branch {
            of: Selects { group, value, groups, assigned, given, under }.into_branch_of(),
            input: self.input,
            needs: self.needs,
            order_only: self.order_only,
            steps: self.steps.into_iter().map(StepSpec::into_step).collect(),
            missing_rule: self.missing_rule,
            side_effect_only: self.side_effect_only,
            stdout_file: self.stdout_file,
            own_rule: self.own_rule,
            intermediate: self.intermediate,
            by_pattern: self.by_pattern,
            always: self.always,
            phony: self.phony,
            terminal: self.terminal,
            not_for: self.not_for,
            made_with: self.made_with,
            own_variables: self.own_variables,
            not_written_as: self.not_written_as,
            stem_values: self.stem_values,
            if_one_file: self.if_one_file.into_iter().map(OneFileSpec::into_plan).collect(),
            recipe_variables: self.recipe_variables,
        }
    }

    fn from_branch(b: &crate::plan::Branch) -> BranchSpec {
        let Selects { group, value, groups, assigned, given, under } = Selects::of(&b.of);
        BranchSpec {
            group,
            value,
            groups,
            assigned,
            given,
            under,
            input: b.input.clone(),
            needs: b.needs.clone(),
            order_only: b.order_only.clone(),
            steps: b.steps.iter().map(StepSpec::from_step).collect(),
            missing_rule: b.missing_rule,
            side_effect_only: b.side_effect_only,
            stdout_file: b.stdout_file.clone(),
            own_rule: b.own_rule.clone(),
            intermediate: b.intermediate,
            by_pattern: b.by_pattern,
            always: b.always,
            phony: b.phony,
            terminal: b.terminal,
            not_for: b.not_for.clone(),
            made_with: b.made_with.clone(),
            own_variables: b.own_variables.clone(),
            not_written_as: b.not_written_as.clone(),
            stem_values: b.stem_values.clone(),
            if_one_file: b.if_one_file.iter().map(OneFileSpec::from_plan).collect(),
            recipe_variables: b.recipe_variables.clone(),
        }
    }
}

/// What a target is built by where a run does not take the entry's own
/// recipe: under the other value of a switch (`group` and `value`), under
/// values a recipe of the build gives variables it assigns (`assigned`), or
/// under other cases of the parameters it depends on (`given`). The rest is
/// the target as that run builds it, whole. See [`crate::plan::Branch`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchSpec {
    /// The rebuild group whose switch this pipeline belongs to (`bridges`,
    /// `mirrors`, …), as `when` spells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The value of that group's switch which selects it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Where the values of several switches select it together, each with its
    /// group's name, in place of `group` and `value`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub groups: std::collections::BTreeMap<String, String>,
    /// The entry of `recipe_assignments` which selects it: a run that gives
    /// exactly these values builds the target this way.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assigned: RecipeValuesSpec,
    /// The case of each parameter the target depends on which selects it: a
    /// run whose values are of exactly these cases builds the target this way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<GivenSpec>,
    /// The values of rebuild switches, by the name of each (`MIR: 'false'`), that select it
    /// beside `given` or `assigned`. Where one of a target's entries says so of a run, that
    /// run is built under its switches by such entries alone, and not by the ones that name a
    /// `group` or `groups`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub under: std::collections::BTreeMap<String, String>,
    /// As the entry's own, for the texts of this branch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stem_values: Vec<crate::plan::stem_values::StemValue>,
    /// As the entry's own, the first of the branch's `needs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order_only: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepSpec>,
    /// No rule builds the target under this branch.
    #[serde(default, skip_serializing_if = "is_false")]
    pub missing_rule: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub side_effect_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_file: Option<String>,
    /// As the entry's own `own_rule`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_rule: Option<crate::plan::OwnRule>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub intermediate: bool,
    /// As the entry's own `by_pattern`, `always`, `phony`, `terminal`, `not_for`, `made_with`, `own_variables`,
    /// `not_written_as` and `recipe_variables`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_pattern: Option<bool>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub always: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub phony: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub terminal: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_for: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made_with: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub own_variables: std::collections::BTreeMap<String, Option<String>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub not_written_as: std::collections::BTreeMap<String, Vec<String>>,
    /// As the entry's own, of the branch's `needs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub if_one_file: Vec<OneFileSpec>,
    #[serde(default, skip_serializing_if = "crate::plan::RecipeVariables::is_empty")]
    pub recipe_variables: crate::plan::RecipeVariables,
}

/// What a bare build makes for a run other than the default one: under the
/// other value of a switch (`group` and `value`), under values a recipe of the
/// build gives variables it assigns (`assigned`), or under one choice of
/// parameter cases (`given`). See [`crate::plan::GoalCase`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoalCaseSpec {
    /// The rebuild group whose switch selects these targets (`mirrors`, …),
    /// as `when` spells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The value of that group's switch which selects them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Where the values of several switches select them together, each with its
    /// group's name, in place of `group` and `value`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub groups: std::collections::BTreeMap<String, String>,
    /// The entry of `recipe_assignments` which selects them.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assigned: RecipeValuesSpec,
    /// The case of each parameter the answer depends on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<GivenSpec>,
    /// The values of rebuild switches that select them beside `given` or `assigned`, as a
    /// branch of a target states them.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub under: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub targets: Vec<String>,
}

impl GoalCaseSpec {
    fn from_case(case: &crate::plan::GoalCase) -> GoalCaseSpec {
        let Selects { group, value, groups, assigned, given, under } = Selects::of(&case.of);
        GoalCaseSpec { group, value, groups, assigned, given, under, targets: case.targets.clone() }
    }

    fn into_case(self) -> crate::plan::GoalCase {
        let Self { group, value, groups, assigned, given, under, targets } = self;
        crate::plan::GoalCase { of: Selects { group, value, groups, assigned, given, under }.into_branch_of(), targets }
    }
}

/// What a run under other values of the switches does otherwise with the files it makes on
/// its way to something else. See [`crate::plan::TransientCase`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransientCaseSpec {
    /// The rebuild group whose switch this is of, as `when` spells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The value of that group's switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Where this is of the values of several switches together, each with its group's
    /// name, in place of `group` and `value`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub groups: std::collections::BTreeMap<String, String>,
    /// The paths such a run does not keep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    /// The paths of `transient_targets` that it keeps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// The names and patterns precious to such a run beside those of `precious`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub precious: Vec<String>,
    /// Those of `precious` that are not precious to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_precious: Vec<String>,
    /// What such a run has beside those of `listed_on_the_way`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub listed: Vec<String>,
    /// Those of `listed_on_the_way` that it has not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_listed: Vec<String>,
}

impl TransientCaseSpec {
    fn from_case(case: &crate::plan::TransientCase) -> TransientCaseSpec {
        let Selects { group, value, groups, .. } = Selects::of(&case.of);
        TransientCaseSpec {
            group,
            value,
            groups,
            targets: case.targets.clone(),
            kept: case.kept.clone(),
            precious: case.precious.clone(),
            not_precious: case.not_precious.clone(),
            listed: case.listed.clone(),
            not_listed: case.not_listed.clone(),
        }
    }

    fn into_case(self) -> crate::plan::TransientCase {
        let Self { group, value, groups, targets, kept, precious, not_precious, listed, not_listed } = self;
        let of = Selects { group, value, groups, ..Selects::default() }.into_branch_of();
        crate::plan::TransientCase { of, targets, kept, precious, not_precious, listed, not_listed }
    }
}

/// A run that builds nothing and says why. See [`crate::plan::StopCase`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StopSpec {
    /// The case of each parameter that decides it. Absent where none does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<GivenSpec>,
    /// The values of rebuild switches it stops under, by the name of each (`MIR: 'true'`),
    /// where it goes on under others.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub under: std::collections::BTreeMap<String, String>,
    pub text: String,
}

impl StopSpec {
    fn from_case(case: &crate::plan::StopCase) -> StopSpec {
        StopSpec { given: Selects::of(&case.of).given, under: case.under.clone(), text: case.text.clone() }
    }

    fn into_case(self) -> crate::plan::StopCase {
        let of = crate::plan::BranchOf::Parameters(GivenSpec::cases(self.given));
        crate::plan::StopCase { of, under: self.under, text: self.text }
    }
}

/// What a build exports for a run other than the default one. See
/// [`crate::plan::ExportCase`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportCaseSpec {
    /// The rebuild group whose switch selects this (`patterns`, …), as `when`
    /// spells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The value of that group's switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Where the values of several switches select this together, each with its
    /// group's name, in place of `group` and `value`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub groups: std::collections::BTreeMap<String, String>,
    /// The entry of `recipe_assignments` which selects this.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assigned: RecipeValuesSpec,
    /// The case of each parameter this depends on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<GivenSpec>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exported: std::collections::BTreeMap<String, Option<crate::plan::Exported>>,
    /// The shell the command lines run in there, where that is another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<crate::plan::RecipeShell>,
}

impl ExportCaseSpec {
    fn from_case(case: &crate::plan::ExportCase) -> ExportCaseSpec {
        let Selects { group, value, groups, assigned, given, .. } = Selects::of(&case.of);
        let (exported, shell) = (case.exported.clone(), case.shell.clone());
        ExportCaseSpec { group, value, groups, assigned, given, exported, shell }
    }

    fn into_case(self) -> crate::plan::ExportCase {
        let Self { group, value, groups, assigned, given, exported, shell } = self;
        let of = Selects { group, value, groups, assigned, given, ..Selects::default() }.into_branch_of();
        crate::plan::ExportCase { of, exported, shell }
    }
}

/// What the variables of the configuration are under other values of the
/// switches. See [`crate::plan::SwitchVariables`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SwitchVariablesSpec {
    /// The rebuild group whose switch selects these (`mirrors`, …), as `when`
    /// spells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The value of that group's switch which selects these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Where the values of several switches select these together, each with its
    /// group's name, in place of `group` and `value`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub groups: std::collections::BTreeMap<String, String>,
    /// Each variable the configuration assigns there that has another value than
    /// `assigned` states, or none, with its value; `null` for one no command line
    /// can spell.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assigned: std::collections::BTreeMap<String, Option<String>>,
    /// Each variable that decides part of the build there and that nothing assigns
    /// but a default, with that default: a run that gives it another value there is
    /// refused.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub fixed: std::collections::BTreeMap<String, String>,
    /// The release version (`VERSION`) and the day (`TODAY`), where they are given
    /// otherwise there: as `parameters` states one, but that the `default` of `VERSION` is
    /// the version itself.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub inputs: std::collections::BTreeMap<String, crate::plan::Parameter>,
}

impl SwitchVariablesSpec {
    fn from_case(case: &crate::plan::SwitchVariables) -> SwitchVariablesSpec {
        let Selects { group, value, groups, .. } = Selects::of(&case.of);
        SwitchVariablesSpec {
            group,
            value,
            groups,
            assigned: case.assigned.clone(),
            fixed: case.fixed.clone(),
            inputs: case.inputs.clone(),
        }
    }

    fn into_case(self) -> crate::plan::SwitchVariables {
        let Self { group, value, groups, assigned, fixed, inputs } = self;
        let of = Selects { group, value, groups, ..Selects::default() }.into_branch_of();
        crate::plan::SwitchVariables { of, assigned, fixed, inputs }
    }
}

/// What the variables of the configuration are for the runs of other cases of its parameters,
/// or for those a recipe gives values. See [`crate::plan::AssignedCase`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignedCaseSpec {
    /// The entry of `recipe_assignments` which selects these.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assigned_by: RecipeValuesSpec,
    /// The case of each parameter these depend on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<GivenSpec>,
    /// The values of rebuild switches such a run has, by the name of each (`MIR: 'false'`),
    /// where these are so under some alone.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub under: std::collections::BTreeMap<String, String>,
    /// Each variable that has another value there, with that; `null` for one no command
    /// line can spell.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assigned: std::collections::BTreeMap<String, Option<String>>,
    /// Each variable that decides part of the build there and that nothing assigns but a
    /// default, with that default: a run that gives it another value there is refused.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub fixed: std::collections::BTreeMap<String, String>,
    /// How the conditionals of the configuration tell the values of one of `fixed` apart there,
    /// where nothing else reads it: a run may give it any value that they do not tell from the
    /// default.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub told_by: std::collections::BTreeMap<String, crate::plan::SwitchWords>,
    /// The switches of other runs, whose text the build of those holds, that the configuration
    /// leaves to such a run: it may give one any value.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub left_to_the_run: std::collections::BTreeSet<String>,
    /// The parameters of other runs that the configuration assigns in such a run: what its
    /// environment holds for one is not read, as make reads none for a variable that is
    /// assigned. One that `assigned` gives a value is not named here.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub environment_ignored: std::collections::BTreeSet<String>,
}

impl AssignedCaseSpec {
    fn from_case(case: &crate::plan::AssignedCase) -> AssignedCaseSpec {
        let Selects { assigned: assigned_by, given, under, .. } = Selects::of(&case.of);
        let crate::plan::AssignedCase { assigned, fixed, told_by, left_to_the_run, environment_ignored, .. } = case.clone();
        AssignedCaseSpec { assigned_by, given, under, assigned, fixed, told_by, left_to_the_run, environment_ignored }
    }

    fn into_case(self) -> crate::plan::AssignedCase {
        let Self { assigned_by, given, under, assigned, fixed, told_by, left_to_the_run, environment_ignored } = self;
        let of = Selects { assigned: assigned_by, given, under, ..Selects::default() }.into_branch_of();
        crate::plan::AssignedCase { of, assigned, fixed, told_by, left_to_the_run, environment_ignored }
    }
}

/// One parameter's case, in what selects a branch. See [`crate::plan::Given`].
pub type GivenSpec = crate::plan::Given;

/// An input of a `merge` or an `unmerge`: a file or an IRI, or the files of a pattern.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum MergeInput {
    Named(String),
    /// Every file whose name matches the pattern when the step runs, in name
    /// order. `*` in its last part is any run of characters and `?` any one.
    Matching { matching: String },
}

impl MergeInput {
    fn named(&self) -> Option<String> {
        match self {
            MergeInput::Named(input) => Some(input.clone()),
            MergeInput::Matching { .. } => None,
        }
    }

    fn pattern(&self) -> Option<String> {
        match self {
            MergeInput::Named(_) => None,
            MergeInput::Matching { matching } => Some(matching.clone()),
        }
    }
}

/// The ontology an invocation opens: a file or an IRI, or one with the catalog it
/// finds imports by. An invocation that opens none may name the catalog alone.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum InvocationInput {
    Named(String),
    /// The documents the invocation reads find their imports by `catalog`, in
    /// place of the plan's `catalog_file`.
    ByCatalog {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
        catalog: String,
    },
}

/// How an extraction takes its module: a method's name, or one with what the
/// module leaves out and what it says of its entities.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum ExtractMethod {
    Named(String),
    With {
        name: String,
        /// Take the module from the ontology's own axioms, without its imports'.
        #[serde(default, skip_serializing_if = "is_false")]
        exclude_imports: bool,
        /// State which ontology defines each entity of the module.
        #[serde(default, skip_serializing_if = "is_false")]
        annotate_with_source: bool,
        /// A `.tsv` or `.csv` table of entities and the ontology that defines each.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sources: Option<String>,
    },
}

/// The command a step runs owlmake with: its name, or one with what it finds in its
/// environment beside what every step does.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum CliCommand {
    Named(String),
    With {
        name: String,
        /// Each a `NAME=value`.
        environment: Vec<String>,
    },
}

/// The reasoner of a `reason`: its name, or that and what else it is asked. An
/// owlmake that reads a name alone there refuses the file rather than leave the
/// rest out.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum ReasonerChoice {
    Named(String),
    With {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Assert every superclass and type, not the direct ones alone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_indirect: Option<bool>,
        /// The file a module of the unsatisfiable classes is written to where there
        /// are any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dump_unsatisfiable: Option<String>,
    },
}

/// One step of an artefact's pipeline. Most variants are owlmake's own ops,
/// applied to the model in memory; `shell` carries a command line run
/// outside the pipeline, and `unsupported-subcommand` records an ontology subcommand
/// owlmake has no implementation for, so a coverage gap shows up in the plan
/// rather than vanishing from it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
pub enum StepSpec {
    /// The start of a new tool invocation: the model is re-established from this
    /// invocation's own `input` (or from nothing when it names none), never
    /// carried over from the previous command line.
    Boundary {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<InvocationInput>,
    },
    /// The line of the recipe that the steps before are of ends here. A run given
    /// `-i` leaves the rest of a line that fails undone and goes on with the next;
    /// any other stops there. Stated where another line follows one that can fail. A
    /// file has the lines themselves ([`written`]).
    #[schemars(skip)]
    NextLine,
    /// Merge `--input` files (and their import closures) into the ontology.
    Merge {
        /// The files and IRIs in the order given, then the files `matching` each
        /// pattern.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        inputs: Vec<MergeInput>,
        /// `--collapse-import-closure` (default true). False keeps imports as
        /// declarations and a read-only reasoning closure.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        collapse_import_closure: Option<bool>,
        /// `--include-annotations`: the inputs' ontology annotations are kept.
        #[serde(default, skip_serializing_if = "is_false")]
        include_annotations: bool,
        /// `--annotate-defined-by`: each entity is defined by the ontology that
        /// names it.
        #[serde(default, skip_serializing_if = "is_false")]
        annotate_defined_by: bool,
        /// `--annotate-derived-from`: each axiom names the ontology it came from.
        #[serde(default, skip_serializing_if = "is_false")]
        annotate_derived_from: bool,
        /// The catalog the inputs find their imports by, where that is not the one
        /// the recipe line's first ontology does.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        catalog: Option<String>,
    },
    /// Remove a second ontology's axioms from the current one, or those of each file
    /// `matching` a pattern.
    Unmerge {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second_input: Option<MergeInput>,
        /// As for `merge`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        catalog: Option<String>,
    },
    /// Classify and assert inferred subsumptions.
    Reason {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoner: Option<ReasonerChoice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        equivalent_classes_allowed: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exclude_tautologies: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        annotate_inferred_axioms: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        allow_incoherent: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exclude_external_entities: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exclude_owl_thing: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remove_redundant_subclass_axioms: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        create_new_ontology: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        create_new_ontology_with_annotations: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exclude_duplicate_axioms: Option<bool>,
        /// The inference types to assert; empty is the default, `SubClass`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        axiom_generators: Vec<String>,
        /// The object properties the `PropertyAssertion` generator is
        /// restricted to; empty is every named object property.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        properties: Vec<String>,
    },
    /// Relax equivalence axioms into weaker existentials.
    Relax {
        #[serde(default, skip_serializing_if = "is_false")]
        include_subclass_of: bool,
    },
    /// Transitive reduction of the asserted hierarchy.
    Reduce {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoner: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_subproperties: Option<bool>,
        /// Keep a redundant axiom that carries annotations.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        preserve_annotated_axioms: bool,
        /// Reduce only axioms between named classes.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        named_classes_only: bool,
    },
    /// Materialize inferred existential restrictions over the given properties.
    Materialize {
        /// The reasoner the ontology is checked with; `elk` when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoner: Option<String>,
        /// Check the ontology only, and keep it as it was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        create_new_ontology: Option<bool>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        properties: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        term_files: Vec<String>,
    },
    /// Remove the axioms a selection selects. Named `remove-terms` in the plan
    /// to distinguish it from the `remove-file` (`rm`) file operation.
    #[serde(rename = "remove-terms")]
    Remove {
        /// `--term`, `--term-file`: the terms the object set starts from.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        term_files: Vec<String>,
        /// `--include-term`, `--include-terms`: terms added to the selection.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        include_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        include_term_files: Vec<String>,
        /// `--exclude-term`, `--exclude-terms`: terms taken out of the selection.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exclude_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exclude_term_files: Vec<String>,
        /// `--select`: the selector groups, each mapping the set it is given.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        selects: Vec<String>,
        /// `--axioms`: the axiom types acted on.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        axioms: Vec<String>,
        /// `--base-iri`: the namespaces `--axioms internal|external` judge an
        /// axiom's subjects by.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        base_iri: Vec<String>,
        /// `--trim`, `--signature`, `--preserve-structure`, `--allow-punning`:
        /// `true`, `false`, or the text the recipe gives, which fails the step
        /// where it reads the switch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trim: Option<crate::cmd::Switch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<crate::cmd::Switch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preserve_structure: Option<crate::cmd::Switch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        allow_punning: Option<crate::cmd::Switch>,
        /// `--drop-axiom-annotations`, every value in recipe order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        drop_axiom_annotations: Vec<String>,
    },
    /// Keep the axioms a selection selects.
    Filter {
        /// `--term`, `--term-file`: the terms the object set starts from.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        term_files: Vec<String>,
        /// `--include-term`, `--include-terms`: terms added to the selection.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        include_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        include_term_files: Vec<String>,
        /// `--exclude-term`, `--exclude-terms`: terms taken out of the selection.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exclude_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exclude_term_files: Vec<String>,
        /// `--select`: the selector groups, each mapping the set it is given.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        selects: Vec<String>,
        /// `--axioms`: the axiom types acted on.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        axioms: Vec<String>,
        /// `--base-iri`: the namespaces `--axioms internal|external` judge an
        /// axiom's subjects by.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        base_iri: Vec<String>,
        /// `--trim`, `--signature`, `--preserve-structure`, `--allow-punning`:
        /// `true`, `false`, or the text the recipe gives, which fails the step
        /// where it reads the switch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trim: Option<crate::cmd::Switch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<crate::cmd::Switch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preserve_structure: Option<crate::cmd::Switch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        allow_punning: Option<crate::cmd::Switch>,
        /// `--drop-axiom-annotations`, every value in recipe order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        drop_axiom_annotations: Vec<String>,
        /// The IRI of the ontology the filter makes, in place of the one it was made
        /// from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ontology_iri: Option<String>,
    },
    /// Add ontology annotations / set the ontology and version IRIs.
    Annotate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ontology_iri: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version_iri: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        annotations: Vec<AnnotationSpec>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        link_annotations: Vec<AnnotationSpec>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        language_annotations: Vec<LanguageAnnotationSpec>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        typed_annotations: Vec<TypedAnnotationSpec>,
        /// `--axiom-annotation`'s values as given, read in `PROP VALUE` pairs.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        axiom_annotations: Vec<String>,
        /// Ontologies whose axioms and ontology annotations are merged in.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        annotation_files: Vec<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        remove_annotations: bool,
        /// Replace `%{ontology_iri}` and `%{version_iri}` in each value.
        #[serde(default, skip_serializing_if = "is_false")]
        interpolate: bool,
        /// Assert `rdfs:isDefinedBy` the ontology of every entity that has none.
        #[serde(default, skip_serializing_if = "is_false")]
        annotate_defined_by: bool,
        /// Annotate every axiom with the `prov:wasDerivedFrom` it lacks.
        #[serde(default, skip_serializing_if = "is_false")]
        annotate_derived_from: bool,
    },
    /// Re-serialize into another format (applied by the final write).
    Convert {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clean_obo: Option<String>,
        /// The step's own `-o/--output`, when it names one — see `Op::Convert`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        /// `--check false`: an OBO document is written as it is, however many
        /// times a frame repeats a single-valued tag.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<bool>,
    },
    /// SPARQL `query`: `--update` files (model transforms) and/or
    /// `--query`/`--select`/`--construct FILE OUTPUT` result files.
    Query {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        updates: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        selects: Vec<QueryResult>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        constructs: Vec<QueryResult>,
        /// Query files whose results go to `output_dir`, each in a file named
        /// after its query with `format` as its extension, or else the one the
        /// query's form gives: `csv` for a SELECT, `txt` for an ASK, `ttl` for a
        /// CONSTRUCT or a DESCRIBE.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        queries: Vec<String>,
        /// The folder the results of `queries` go to. Without one it is the
        /// directory the build runs in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_dir: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<String>,
        /// `-g,--use-graphs`: query the import closure, not just the root.
        #[serde(default, skip_serializing_if = "is_false")]
        use_graphs: bool,
        /// `-t,--tdb`: ask the input document as a dataset on disk holds it, and not the
        /// ontology in it — see [`crate::plan::step::Op`].
        #[serde(default, skip_serializing_if = "is_false")]
        tdb: bool,
    },
    /// Remove intermediate classes with fewer than `threshold` named subclasses
    /// (default 2), bridging the hierarchy across them. Leaves, top-level classes
    /// and the `precious` terms are kept whatever their subclass count.
    /// `threshold` is the recipe's text; a step whose text is not an integer of
    /// at least 2 fails.
    Collapse {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        precious: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        precious_files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        threshold: Option<String>,
    },
    /// Materialise uPheno's phenotype shortcut relations from EQ definitions
    /// (`upheno:extract-upheno-relations`).
    ExtractUphenoRelations {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        relations: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        term_files: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        roots: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        root_files: Vec<String>,
    },
    /// Replace temporary IDs with definitive ones from a range of IDs (KGCL
    /// `mint`).
    Mint {
        temp_id_prefix: String,
        /// What a definitive ID begins with, for a range that this step states and
        /// no ID-range file does: from `min_id` to the number before `max_id`, or
        /// 1000 numbers, of `pad_width` digits, or 7.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minted_id_prefix: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pad_width: Option<String>,
        /// Whose range of the ID-range file the IDs are of; `auto-minter` where
        /// this says nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id_range_name: Option<String>,
        /// The ID-range file the IDs are drawn from. A command that names none
        /// draws from the one file named `*-idranges.owl` beside the edit file,
        /// and the file states that pattern: a build where it names no file, or
        /// more than one, fails.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        id_ranges: Vec<String>,
        /// The annotation property that links a definitive ID to the temporary one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minted_from_property: Option<String>,
        /// The temporary terms stay, as deprecated ones.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_deprecated: bool,
    },
    /// Merge the axioms that are the same but for their annotations, inject subset
    /// and synonym-type subproperty declarations, and annotate the ontology with
    /// where it came from: each where the step says so.
    Normalize {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        base_iris: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        merge_axioms: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        subset_decls: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        synonym_decls: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        add_source: bool,
    },
    /// The prefix options in force from here: the commands that follow read their
    /// CURIEs with a context made afresh from them, and the document written next
    /// declares what they add. A chain's head states its command line's own; a
    /// command with options of its own has a step for those with them, and the
    /// command after it a step for the chain's again. Files are read when the
    /// step runs.
    Prefixes {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefixes: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        noprefixes: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        add_prefixes: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        prefix: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        add_prefix: Vec<String>,
    },
    /// Generate axioms from template tables — TSV/CSV carrying a row of template
    /// strings over a table of terms. The step yields the generated axioms' own
    /// ontology, or under `merge` its input with them added.
    Template {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        templates: Vec<String>,
        /// The table whose second row holds the template strings of every table
        /// of `templates`, which then have the same header row and only data
        /// below it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        external_template: Option<String>,
        /// The input, keeping its IRIs, annotations and prefixes, with the
        /// generated axioms added, counts as changed whatever they add.
        #[serde(default)]
        merge: bool,
        /// Under `merge`, the input's imports are taken out of it: the merged
        /// ontology imports nothing, and the imports' axioms stay out.
        #[serde(default, skip_serializing_if = "is_false")]
        collapse_import_closure: bool,
        /// The generated axioms' terms the input names come with the ancestors
        /// the input gives them, and their labels.
        #[serde(default, skip_serializing_if = "is_false")]
        ancestors: bool,
        /// `--force true`: a row the tables cannot be read into is reported and
        /// skipped instead of failing the step.
        #[serde(default, skip_serializing_if = "is_false")]
        force: bool,
        /// The table each such row is written to, where there is one: tab-separated, or
        /// comma-separated under a name that ends in `.csv`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        errors: Option<String>,
    },
    /// Rewrite entity IRIs from a mapping file. Named `rename-terms` in the plan
    /// to make clear it renames ontology entities, not files.
    #[serde(rename = "rename-terms")]
    Rename {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mappings: Option<String>,
        /// Pairs given one by one, after the table's.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mapping: Vec<RenameSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefix_mappings: Option<String>,
        #[serde(default)]
        allow_missing: bool,
        /// Two rows of the mappings table may give the same new IRI.
        #[serde(default, skip_serializing_if = "is_false")]
        allow_duplicates: bool,
    },
    /// Extract a module for a seed term set.
    Extract {
        method: ExtractMethod,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        term_files: Vec<String>,
        #[serde(default)]
        copy_ontology_annotations: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        individuals: Option<String>,
        /// MIREOT `--branch-from-term`/`--branch-from-terms` roots.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        branch_from_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        branch_from_term_files: Vec<String>,
        /// MIREOT `--lower-term`/`--lower-terms`: the terms whose ancestors are
        /// extracted.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lower_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lower_term_files: Vec<String>,
        /// MIREOT `--upper-term`/`--upper-terms`: the terms a climb stops at.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        upper_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        upper_term_files: Vec<String>,
        /// `--intermediates`: `all`, `minimal` or `none`; `all` when unset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        intermediates: Option<String>,
        /// Extract even when the ontology names none of the terms.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        force: bool,
        /// The module's IRI. A MIREOT module keeps the ontology's, and `diff` says that
        /// it was loaded from this one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_iri: Option<String>,
    },
    /// Write the model to `output`, in the format its extension names, and go
    /// on with the model: a command's `-o` part way through a chain.
    Write { output: String },
    /// Merge the annotations of axioms that are otherwise the same, and migrate
    /// every reference to a deprecated entity to its replacement.
    Repair {
        #[serde(default, skip_serializing_if = "is_false")]
        invalid_references: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        merge_axiom_annotations: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        annotation_properties: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        annotation_properties_file: Option<String>,
        /// The IRI that `diff` says the ontology was loaded from. The ontology keeps its
        /// own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_iri: Option<String>,
    },
    /// Collapse equivalent-class cliques by IRI-prefix priority.
    MergeEquivalentSets {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        iri_priority: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        label_priority: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        comment_priority: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        definition_priority: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        preserve: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoner: Option<String>,
    },
    /// Convert a Babelon translation TSV into OWL annotation axioms.
    Babelon {
        input: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        /// `--output-format`: `owl` (default) or `json` (the babelon profile).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<String>,
    },
    /// Expand `OMO:0002000` (defined by construct) macros.
    Expand {
        /// The ALLOW-list: with one, only these terms' macros are expanded.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        expand_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        expand_term_files: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        no_expand_terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        no_expand_term_files: Vec<String>,
        /// Keep of the ontology the expansions alone (`-c`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        create_new_ontology: Option<bool>,
        /// Annotate each expansion with the property whose macro made it (`-a`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        annotate_expansion_axioms: Option<bool>,
    },
    /// Extract an `oboInOwl:inSubset` slice, or a query-mode slice (`odk:subset`).
    Subset {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        subset: String,
        /// Manchester DL queries seeding a QUERY-mode subset.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        queries: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        terms: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        term_files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoner: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ancestors: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill_gaps: Option<bool>,
    },
    /// Fold species-specific classes into a composite ontology (`uberon:merge-species`).
    MergeSpecies {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        batch_file: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        extended: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        gca_translate: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        gca_delete: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        remove_declarations: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        taxon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suffix: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        properties: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        included: Vec<String>,
    },
    /// Regenerate textual definitions (FlyBase `rewrite-def`).
    RewriteDef {
        #[serde(default, skip_serializing_if = "is_false")]
        sub: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        dot: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        null_definitions: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        no_ids: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        include_obsolete: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter_prefix: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        add_annotation: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        add_annotation_iri: Vec<String>,
    },
    /// The simple/"basic" core-class subset: keep only classes in the ontology's
    /// own OBO ID-space, dropping axioms that reference an external class.
    /// `ont_id` names the ID space; absent, it is the one the ontology's own IRI
    /// names (`…/obo/<idspace>.owl`).
    SimpleSubset {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ont_id: Option<String>,
    },
    /// `--extract-ontology-subset [--fill-gaps] --subset NAME`: the named
    /// `oboInOwl:inSubset` slice, extended to its full graph-ancestor closure when
    /// `fill_gaps` is set, with whatever the slice leaves dangling pruned.
    ExtractOntologySubset { subset: String, fill_gaps: bool },
    /// `--extract-mingraph`: reduce the ontology to a minimal graph — class
    /// hierarchy, class labels and the property ontology — dropping every axiom
    /// that references an obsolete class.
    ExtractMingraph,
    /// `--remove-axiom-annotations`: strip the annotations carried on each axiom,
    /// keeping the axiom itself.
    RemoveAxiomAnnotations,
    /// `--make-subset-by-properties [-f] PROPS…`: drop every axiom using an object
    /// property outside `properties`, first weakening a named-subject existential
    /// `SubClassOf` onto each super-property that is inside the set.
    MakeSubsetByProperties {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        properties: Vec<String>,
    },
    /// A recipe line run as a command line: text processors, control flow, and
    /// anything else with an effect owlmake does not model as an op.
    Shell {
        command: String,
        /// Command words owlmake cannot vouch for: not bundled, not a POSIX text
        /// tool it knows. They must be present in the build environment.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        requires: Vec<String>,
        /// The line starts a make that a run which only says what it would do (`om make -n`)
        /// has no more to say of: it names it as plain `make`, not as `$(MAKE)`.
        #[serde(default, skip_serializing_if = "is_false")]
        not_started_in_dry_run: bool,
    },
    /// A list of commands and what runs in its place where it fails — a
    /// recipe's `LIST || command`. The `steps` of the list run in order, and the
    /// first that fails ends it; `command` then runs, and only then, and its
    /// exit status is the step's. See [`crate::plan::step::Step::OrElse`].
    OrElse {
        steps: Vec<StepSpec>,
        command: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        requires: Vec<String>,
    },
    /// One command whose failure is not the build's — a recipe's `cmd || true`,
    /// or a `cmd` a `;` ends with more of the line to come — as the steps it is
    /// made of. They run in order, and the first that fails ends the command. See
    /// [`crate::plan::step::Step::MayFail`].
    ///
    /// `marked` says that the line is one the recipe marks so (`-cmd`): `om make -n` says it
    /// without the `|| true` it says any other with.
    MayFail {
        steps: Vec<StepSpec>,
        #[serde(default, skip_serializing_if = "is_false")]
        marked: bool,
    },
    /// The bundled jq engine (`owlmake jq`) with its argument tokens.
    Jq { args: Vec<String> },
    /// The bundled SSSOM CLI (`owlmake sssom`) with its argument tokens
    /// (including the `sssom`/`sssom:<cmd>` launcher).
    Sssom { args: Vec<String> },
    /// `cp [-r] SRC… DST`, or `rsync [-r] [-R] SRC… DST` with `rsync` — a
    /// native file copy. `relative` is `rsync -R`'s relative mode: each source's
    /// own relative path is recreated under the destination. A source whose
    /// destination is the source itself is refused by `cp` and left as it is by
    /// `rsync`.
    CopyFile {
        src: Vec<String>,
        dst: String,
        #[serde(default, skip_serializing_if = "is_false")]
        recursive: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        relative: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        rsync: bool,
    },
    /// `mv SRC… DST` — a native file move.
    MoveFile { src: Vec<String>, dst: String },
    /// `rm [-r] [-f] PATH…` — a native file removal.
    RemoveFile {
        paths: Vec<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        recursive: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        force: bool,
    },
    /// `mkdir [-p] PATH…` — a native directory creation.
    Mkdir {
        paths: Vec<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        parents: bool,
    },
    /// `touch PATH…` — a native file touch.
    Touch { paths: Vec<String> },
    /// `wget URL -O DST` / `curl URL -o DST` — fetch a URL to a file over
    /// owlmake's own HTTP or FTP client. `headers` go with an HTTP request,
    /// each `Name: value`; `form` fields make it a POST of them, url-encoded.
    /// An `ftp://` URL names one file, which is written as the server sends
    /// it.
    ///
    /// A fetch that fails, one the server answers with an HTTP error such as
    /// a 404 included, fails the step and writes no file. This is deliberate,
    /// and differs from the tools: `curl` without `-f` saves the error page and
    /// succeeds, and `wget -O` leaves an empty file. A `curl` or `wget` in a
    /// `shell` step fails the pipeline it is part of in the same way.
    Fetch {
        url: String,
        dst: String,
        /// What the fetch asks the server for and what it writes of a coded
        /// answer. Absent (`as_sent`, curl): ask for no coding and write the
        /// bytes as the server sent them, whatever `Content-Encoding` they
        /// carry. `identity` (wget): ask for the identity coding and write the
        /// bytes as sent. `decoded` (`curl --compressed`): ask for gzip and
        /// write the document a gzip coding wraps. `decoded_unless_gzip_file`
        /// (`wget --compression=auto|gzip`): the same, except that an answer
        /// whose media type is gzip, or whose URL names a `.gz` or `.tgz` file,
        /// is written as sent.
        #[serde(default, skip_serializing_if = "is_as_sent")]
        coding: crate::io::Coding,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        headers: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        form: Vec<crate::build::recipe::FormField>,
        /// The file is dated by the server: with the answer's `Last-Modified`
        /// over HTTP (wget, and `curl -R`), and with the file's modification
        /// time over FTP (`curl -R`). Absent: it is dated when it is written,
        /// so whatever is made from it is remade.
        #[serde(default, skip_serializing_if = "is_false")]
        server_time: bool,
        /// The folder `dst` goes in is made where it is missing (`curl
        /// --create-dirs`). Absent: a missing folder fails the step.
        #[serde(default, skip_serializing_if = "is_false")]
        create_dirs: bool,
        /// When a server the URL gives no login is given the one the `~/.netrc`
        /// of whoever runs the build has for it: `sent` with the request (`curl
        /// --netrc`), or `when_asked`, which an HTTP server does by the answer 401
        /// and an FTP server always (`wget`). Absent, or where it has none: log in
        /// to an FTP server as `anonymous`, and give an HTTP server no login.
        #[serde(default, skip_serializing_if = "crate::io::Netrc::is_never")]
        netrc: crate::io::Netrc,
        /// The limits its recipe gives the fetch (`curl --retry 4 --max-time 200` is
        /// `{tries: 5, time: 200}`). Absent: owlmake's own.
        #[serde(default, skip_serializing_if = "crate::io::Limits::are_none", deserialize_with = "crate::io::Limits::stated")]
        limits: crate::io::Limits,
    },
    /// `babelon merge` — concatenate translation tables into one TSV.
    #[serde(rename = "babelon-merge")]
    BabelonMerge {
        inputs: Vec<String>,
        output: String,
        #[serde(default)]
        sort_tables: bool,
        #[serde(default)]
        drop_unknown_columns: bool,
        #[serde(default)]
        update_translations: bool,
    },
    /// `babelon prepare-translation` — reconcile a translation table against the
    /// ontology it translates.
    #[serde(rename = "babelon-prepare-translation")]
    BabelonPrepare {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
        oak_adapter: String,
        language_code: String,
        fields: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        term_list: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_source_changed: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_not_translated: Option<String>,
        #[serde(default)]
        include_not_translated: bool,
        #[serde(default)]
        update_translation_status: bool,
        #[serde(default)]
        sort_tables: bool,
        #[serde(default)]
        drop_unknown_columns: bool,
    },
    /// `cat SRC… >> DST` — concatenate files into `dst`, appending by default
    /// (set `overwrite` for `cat … > DST`). `dst` is opened before any file is
    /// read, so it is there whatever then goes wrong.
    Append {
        src: Vec<String>,
        dst: String,
        #[serde(default, skip_serializing_if = "is_false")]
        overwrite: bool,
    },
    /// `sort [-u] IN… > OUT` — a deterministic, platform-independent sort of the
    /// lines of every input together. `output` is opened, and emptied, before the
    /// inputs are read; with `reads_first` (`sort -o OUT`) it is written once they
    /// all have been, so it may be one of them.
    Sort {
        input: Vec<String>,
        output: String,
        #[serde(default, skip_serializing_if = "is_false")]
        unique: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        reads_first: bool,
    },
    /// `echo MSG [>|>> DST]` — print a message (to stdout, or to a file). A
    /// backslash in it is read by the `echo` of the build's shell: `\t` is a tab
    /// where that shell is dash, and stays as it is where it is bash.
    Print {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dst: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        append: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        no_newline: bool,
    },
    /// A shell `if … then … [else …] fi` decomposed into a condition and the
    /// nested step lists run on success / failure (sub-steps may be branches).
    /// A branch whose condition and bodies are all native runs without a shell.
    Branch {
        #[serde(rename = "if")]
        r#if: ConditionSpec,
        #[serde(default, rename = "then", skip_serializing_if = "Vec::is_empty")]
        then_steps: Vec<StepSpec>,
        #[serde(default, rename = "else", skip_serializing_if = "Vec::is_empty")]
        else_steps: Vec<StepSpec>,
    },
    /// An ontology subcommand a recipe names that owlmake does not implement (a
    /// coverage gap).
    UnsupportedSubcommand { command: String },
    /// Options a recipe gives a command that owlmake does not read, each with
    /// its values (a coverage gap).
    UnsupportedOptions { command: String, options: Vec<String> },
    /// A command line its commands cannot read, with the message that says
    /// why; the step fails.
    Refused { message: String },
    /// Commands run when the target is about to be built, before its other
    /// steps; what the N-th prints stands wherever a later step writes
    /// `{capture:N}`.
    Capture { commands: Vec<crate::plan::step::Capture> },
    /// Variables with the values the processes this target's steps start have them
    /// with in their environment, in the place of what the plan exports to every
    /// target.
    Export { exported: std::collections::BTreeMap<String, crate::plan::Exported> },
    /// The start of one of several rules that make the target. The steps after it, up to
    /// the next `rule`, are that rule's. The rules are taken in order: what one `needs`
    /// is made once the one before it has run, and its steps run where one of its
    /// `needs` is newer than the target's file was before any of the rules ran, or
    /// where there was no such file. A rule that needs nothing runs each time. The
    /// target's first step is then a `rule`, and its own `needs` are those of all of
    /// them.
    Rule {
        /// What this rule needs, made before its steps run.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        needs: Vec<String>,
        /// Which of its `needs` are order-only.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        order_only: Vec<String>,
        /// As a target's own `input`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
        /// As a target's own `side_effect_only`.
        #[serde(default, skip_serializing_if = "is_false")]
        side_effect_only: bool,
        /// As a target's own `stdout_file`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stdout_file: Option<String>,
        /// As `gives` of a target's own `recipe_variables`.
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        gives: std::collections::BTreeMap<String, Option<String>>,
        /// As `overrides` of a target's own `recipe_variables`.
        #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
        overrides: std::collections::BTreeSet<String>,
        /// This rule has no recipe. A run gives it that of the pattern target that makes the
        /// target for the files there are, with what that needs before its own `needs`, and
        /// none where there is no such pattern target.
        #[serde(default, skip_serializing_if = "is_false")]
        by_pattern: bool,
        /// As a target's own `if_one_file`, of what this rule needs.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        if_one_file: Vec<OneFileSpec>,
    },
    /// An ontology subcommand owlmake implements on its CLI but not as a pipeline
    /// op; executed by invoking the owlmake binary's matching subcommand with
    /// `args` (the invocation's own option tokens, in argv order).
    OwlmakeCli {
        command: CliCommand,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        args: Vec<String>,
        /// Of a `make`: a run that only says what it would do (`om make -n`) prints the
        /// command and does not start it. Any other make is started there, to say what it
        /// would do in its turn.
        #[serde(default, skip_serializing_if = "is_false")]
        not_started_in_dry_run: bool,
    },
}

/// An annotation property/value pair.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnnotationSpec {
    pub property: String,
    pub value: String,
}

/// An old IRI and the new IRI it is renamed to.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameSpec {
    pub old: String,
    pub new: String,
}

/// An annotation property and a value with its language tag.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LanguageAnnotationSpec {
    pub property: String,
    pub value: String,
    pub lang: String,
}

/// An annotation property and a value with its datatype.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TypedAnnotationSpec {
    pub property: String,
    pub value: String,
    pub datatype: String,
}

// --- Conversions: runtime Plan → spec ------------------------------------------

impl OwlmakeSpec {
    /// The whole of a [`Plan`] as a file states it: every target, import and
    /// setting, with no standard build underneath (`use_builtin_rules: false`), so
    /// that [`into_plan`](Self::into_plan) reads it back without deriving
    /// anything. Diagnostic fields (coverage gaps, cache state) are dropped —
    /// they are re-derived on load.
    pub fn from_plan(plan: &Plan) -> Self {
        let mut targets: Vec<ArtefactSpec> =
            plan.prerequisites.iter().map(ArtefactSpec::from_plan).collect();
        targets.extend(plan.artefacts.iter().map(|a| ArtefactSpec {
            artefact: true,
            ..ArtefactSpec::from_plan(a)
        }));
        // A pattern target is a target, told from the others by its name.
        targets.extend(plan.pattern_targets.iter().map(ArtefactSpec::from_plan));
        OwlmakeSpec {
            // No per-repo `$schema` pointer: the schema is the same for every
            // `owlmake.yaml` and is emitted on demand by `owlmake schema`. Users
            // who want editor validation can add a `$schema` pointing at a shared
            // copy; the loader validates against the built-in schema regardless.
            schema: None,
            build_file: Vec::new(),
            use_builtin_rules: false,
            standard_build: None,
            default_targets: Some(plan.default_targets.clone()),
            default_target_cases: plan.default_target_cases.iter().map(GoalCaseSpec::from_case).collect(),
            stops: plan.stops.iter().map(StopSpec::from_case).collect(),
            phony: plan.phony.clone(),
            transient_targets: plan.transient_targets.clone(),
            listed_on_the_way: plan.listed_on_the_way.clone(),
            transient_target_cases: plan.transient_target_cases.iter().map(TransientCaseSpec::from_case).collect(),
            delete_on_error: plan.delete_on_error,
            precious: plan.precious.clone(),
            captures: plan.captures.iter().map(PlanCapture::from_plan).collect(),
            parameters: plan.parameters.clone(),
            native_targets: plan.native_targets.clone(),
            edit_file: plan.edit_file.clone(),
            catalog_file: plan.catalog_file.clone(),
            dosdp: plan.dosdp.clone(),
            emulate_odk_version: plan.emulate_odk_version.map(format_version),
            // The tool generation is written only where the release does not
            // already imply it, so a file never says one thing twice.
            emulate_robot_version: plan
                .emulate_robot_version
                .filter(|_| plan.emulate_robot_version != implied_robot_version(plan.emulate_odk_version))
                .map(format_version),
            strict: plan.strict,
            xml_entities: plan.xml_entities,
            refresh_groups: Some(plan.refresh_groups.clone()),
            gating_flags: plan.gating_flags.clone(),
            switch_words: plan.switch_words.clone(),
            assigned: plan.assigned.clone(),
            recipe_assignments: Some(&plan.recipe_assignments)
                .filter(|sets| !sets.is_empty())
                .map(|sets| sets.iter().map(recipe_values_spec).collect()),
            exported: plan.exported.iter().map(|(name, value)| (name.clone(), Some(value.clone()))).collect(),
            exported_cases: plan.exported_cases.iter().map(ExportCaseSpec::from_case).collect(),
            run_options: plan.run_options.clone(),
            shell: plan.shell.clone(),
            switch_variables: plan.switch_variables.iter().map(SwitchVariablesSpec::from_case).collect(),
            assigned_cases: plan.assigned_cases.iter().map(AssignedCaseSpec::from_case).collect(),
            // The FORMAT floor, not the generator's version. Stamping
            // `CARGO_PKG_VERSION` would make every plan claim a minimum it does
            // not have, so a plan generated by 0.9.3 would refuse to load on 0.9.2
            // even when the format had not moved since 0.8. See
            // `PLAN_FORMAT_MIN_VERSION`.
            min_owlmake_version: Some(PLAN_FORMAT_MIN_VERSION.to_string()),
            id: plan.id.clone(),
            version: plan.version.clone(),
            version_file: plan.version_file.clone(),
            ontology_iri: plan.ontology_iri.clone(),
            use_base_merging: plan.use_base_merging,
            exclude_iri_patterns: plan.exclude_iri_patterns.clone(),
            slme_individuals: plan.slme_individuals.clone(),
            imports: plan.imports.iter().map(ImportSpec::from_plan).collect(),
            merged_import: plan.merged_import.clone(),
            merged_import_iri: plan.merged_import_iri.clone(),
            merged_import_shards: plan.merged_import_shards.clone(),
            merged_import_shard_bytes: plan.merged_import_shard_bytes,
            targets,
            options: Default::default(),
            variables: plan.variables.clone(),
        }
    }

    /// The [`Plan`] this spec states, read as a complete statement: nothing is
    /// derived, so this is the reverse of [`from_plan`](Self::from_plan) and the
    /// in-memory round trip a run binds its version through. A file is not read
    /// this way — the standard build for its options is resolved first and the
    /// file laid over it (`OdkRepo::from_file`).
    ///
    /// `dir` is the ONTOLOGY DIRECTORY, and it is used only to observe which
    /// files are already on disk — a fact about this filesystem right now, not a
    /// build instruction. Nothing else about the repository is consulted: taking
    /// an `&OdkRepo` and re-deriving gaps through `MakeModel::rule_for` would make
    /// loading a plan file read build information from outside the plan, and
    /// would report gaps for term files a repo's own rules build once that
    /// information is no longer there. The parameter is a `&Path` so that cannot
    /// happen.
    ///
    /// Every target needs what this spec says it needs and no more: a module only
    /// the edit file's imports name is read as it stands.
    pub fn into_plan(self, dir: &Path) -> Plan {
        let merged_cached =
            self.use_base_merging && dir.join("imports/merged_import.owl").exists();
        let imports: Vec<ImportPlan> = self
            .imports
            .into_iter()
            .map(|i| i.into_plan(dir, mirror_dir(&self.variables), merged_cached))
            .collect();

        // Gaps are diagnostics about THIS filesystem, so they are re-derived here
        // rather than serialized: a plan says what the build needs, and whether a
        // needed file is present is a question only the checkout can answer, and
        // answers differently tomorrow.
        //
        // Both kinds are derived, over the same target set the planner uses, so a
        // plan file and the repo it came from reach the same verdict. A
        // missing input is otherwise reported only while the repo still has the
        // files ingest read — that is, everywhere except the plan-only build the
        // check exists for, where a declared source deleted after planning would
        // leave a stale output standing and the build calling it up to date.
        let (mut prerequisites, mut artefacts): (Vec<ArtefactPlan>, Vec<ArtefactPlan>) =
            (Vec::new(), Vec::new());
        let mut pattern_targets: Vec<ArtefactPlan> = Vec::new();
        for t in self.targets {
            let is_artefact = t.artefact;
            let is_pattern = crate::plan::stems::holds_stem(&t.target);
            let planned = t.into_plan();
            if is_pattern {
                pattern_targets.push(planned);
            } else if is_artefact {
                artefacts.push(planned);
            } else {
                prerequisites.push(planned);
            }
        }
        {
            // Everything the build produces, by any route: a recorded rule, one of
            // owlmake's own engines, or another rule's recipe writing a file it
            // does not name as its target.
            let mut planned: std::collections::HashSet<String> = artefacts
                .iter()
                .chain(prerequisites.iter())
                .filter(|a| !a.missing_rule || !a.branches.is_empty())
                .map(|a| a.target.clone())
                .collect();
            planned.extend(self.native_targets.iter().cloned());
            for a in artefacts.iter().chain(prerequisites.iter()) {
                planned.extend(crate::plan::gaps::recipe_outputs(&a.steps));
            }
            let phony: std::collections::HashSet<String> = self.phony.iter().cloned().collect();
            let products: Vec<String> =
                imports.iter().filter(|i| !i.steps.is_empty()).map(|i| i.output.clone()).collect();
            let recipes = crate::plan::gaps::Recipes::of(artefacts.iter().chain(prerequisites.iter()));
            for a in artefacts.iter_mut().chain(prerequisites.iter_mut()) {
                a.absent.extend(crate::plan::gaps::absent_term_files(dir, &a.steps, &planned, &recipes));
                a.absent.extend(crate::plan::gaps::absent_prerequisites(
                    dir, &a.target, &a.needs, &planned, &phony, &products, &recipes,
                ));
            }
        }
        let target = |name: &str| artefacts.iter().chain(&prerequisites).find(|a| a.target == name);
        let component_gaps =
            crate::plan::gaps::component_gaps(dir, &crate::plan::components_of(&self.variables), &target);

        let emulate_odk_version = self.emulate_odk_version.as_deref().and_then(parse_version);
        let mut plan = Plan {
            default_targets: self.default_targets.unwrap_or_default(),
            default_target_cases: self.default_target_cases.into_iter().map(GoalCaseSpec::into_case).collect(),
            stops: self.stops.into_iter().map(StopSpec::into_case).collect(),
            phony: self.phony,
            transient_targets: self.transient_targets,
            listed_on_the_way: self.listed_on_the_way,
            transient_target_cases: self.transient_target_cases.into_iter().map(TransientCaseSpec::into_case).collect(),
            delete_on_error: self.delete_on_error,
            precious: self.precious,
            captures: self.captures.into_iter().map(|c| (c.name, c.capture)).collect(),
            parameters: self.parameters,
            native_targets: self.native_targets,
            edit_file: self.edit_file,
            catalog_file: self.catalog_file,
            dosdp: self.dosdp,
            emulate_odk_version,
            emulate_robot_version: self
                .emulate_robot_version
                .as_deref()
                .and_then(parse_version)
                .or_else(|| implied_robot_version(emulate_odk_version)),
            strict: self.strict,
            xml_entities: self.xml_entities,
            refresh_groups: self.refresh_groups.unwrap_or_default(),
            gating_flags: self.gating_flags,
            switch_words: self.switch_words,
            assigned: self.assigned,
            recipe_assignments: self.recipe_assignments.into_iter().flatten().map(recipe_values).collect(),
            exported: self.exported.into_iter().filter_map(|(name, value)| Some((name, value?))).collect(),
            exported_cases: self.exported_cases.into_iter().map(ExportCaseSpec::into_case).collect(),
            run_options: self.run_options,
            shell: self.shell,
            switch_variables: self.switch_variables.into_iter().map(SwitchVariablesSpec::into_case).collect(),
            assigned_cases: self.assigned_cases.into_iter().map(AssignedCaseSpec::into_case).collect(),
            id: self.id,
            version: self.version,
            version_file: self.version_file,
            ontology_iri: self.ontology_iri,
            use_base_merging: self.use_base_merging,
            exclude_iri_patterns: self.exclude_iri_patterns,
            slme_individuals: self.slme_individuals,
            imports,
            merged_import: self.merged_import,
            merged_import_iri: self.merged_import_iri,
            merged_import_shards: self.merged_import_shards,
            merged_import_shard_bytes: self.merged_import_shard_bytes,
            variables: self.variables,
            component_gaps,
            prerequisites,
            artefacts,
            pattern_targets,
        };
        plan.name_switches();
        plan
    }

    /// Lay this file's statements over `plan`, the standard build resolved for
    /// its options with its targets, imports and switches already threaded in
    /// (`OdkRepo::from_file`). What remains is the settings the rules never
    /// decide: each replaces what was derived, or joins it where the field is a
    /// list the file may only add to.
    ///
    /// The output conventions are the file's whatever the rules derived: absent,
    /// they are owlmake's own, which is what a repository that deletes its
    /// `emulate_odk_version` line is asking for.
    pub fn overlay(&self, plan: &mut Plan) {
        // The version is stated or read from a file, and the file says which.
        if !self.version.is_empty() || self.version_file.is_some() {
            plan.version = self.version.clone();
            plan.version_file = self.version_file.clone();
        }
        if !self.ontology_iri.is_empty() {
            plan.ontology_iri = self.ontology_iri.clone();
        }
        if self.edit_file.is_some() {
            plan.edit_file = self.edit_file.clone();
        }
        if self.catalog_file.is_some() {
            plan.catalog_file = self.catalog_file.clone();
        }
        if let Some(targets) = &self.default_targets {
            plan.default_targets = targets.clone();
        }
        if !self.default_target_cases.is_empty() {
            plan.default_target_cases =
                self.default_target_cases.iter().cloned().map(GoalCaseSpec::into_case).collect();
        }
        if !self.stops.is_empty() {
            plan.stops = self.stops.iter().cloned().map(StopSpec::into_case).collect();
        }
        if let Some(groups) = &self.refresh_groups {
            plan.refresh_groups = groups.clone();
        }
        for (name, value) in &self.gating_flags {
            plan.gating_flags.insert(name.clone(), value.clone());
        }
        plan.switch_words.extend(self.switch_words.clone());
        // What the file says of a variable replaces what the standard build
        // says of it: one it states assigned is no parameter, and one it
        // states a parameter is no variable the plan is written under, unless it
        // states both: one the build reads before it assigns it.
        for (name, value) in &self.assigned {
            if !self.parameters.contains_key(name) {
                plan.parameters.remove(name);
            }
            plan.assigned.insert(name.clone(), value.clone());
        }
        for name in self.parameters.keys().filter(|name| !self.assigned.contains_key(*name)) {
            plan.assigned.remove(name);
        }
        if let Some(sets) = &self.recipe_assignments {
            plan.recipe_assignments = sets.iter().cloned().map(recipe_values).collect();
        }
        for (name, value) in &self.exported {
            match value {
                Some(value) => plan.exported.insert(name.clone(), value.clone()),
                None => plan.exported.remove(name),
            };
        }
        if !self.shell.is_empty() {
            plan.shell = self.shell.clone();
        }
        if !self.exported_cases.is_empty() {
            plan.exported_cases = self.exported_cases.iter().cloned().map(ExportCaseSpec::into_case).collect();
        }
        if !self.switch_variables.is_empty() {
            plan.switch_variables = self.switch_variables.iter().cloned().map(SwitchVariablesSpec::into_case).collect();
        }
        if !self.assigned_cases.is_empty() {
            plan.assigned_cases = self.assigned_cases.iter().cloned().map(AssignedCaseSpec::into_case).collect();
        }
        for (name, value) in &self.variables {
            plan.variables.insert(name.clone(), value.clone());
        }
        let join = |into: &mut Vec<String>, from: &[String]| {
            for t in from {
                if !into.contains(t) {
                    into.push(t.clone());
                }
            }
            into.sort();
        };
        join(&mut plan.phony, &self.phony);
        plan.run_options.extend(self.run_options.iter().copied());
        plan.run_options.sort();
        plan.run_options.dedup();
        join(&mut plan.transient_targets, &self.transient_targets);
        join(&mut plan.listed_on_the_way, &self.listed_on_the_way);
        if !self.transient_target_cases.is_empty() {
            plan.transient_target_cases =
                self.transient_target_cases.iter().cloned().map(TransientCaseSpec::into_case).collect();
        }
        join(&mut plan.precious, &self.precious);
        plan.delete_on_error |= self.delete_on_error;
        for c in &self.captures {
            if !plan.captures.iter().any(|(name, _)| *name == c.name) {
                plan.captures.push((c.name.clone(), c.capture.clone()));
            }
        }
        for (name, parameter) in &self.parameters {
            plan.parameters.insert(name.clone(), parameter.clone());
        }
        join(&mut plan.native_targets, &self.native_targets);
        plan.strict |= self.strict;
        plan.xml_entities |= self.xml_entities;
        plan.emulate_odk_version = self.emulate_odk_version.as_deref().and_then(parse_version);
        plan.emulate_robot_version = self
            .emulate_robot_version
            .as_deref()
            .and_then(parse_version)
            .or_else(|| implied_robot_version(plan.emulate_odk_version));
        if self.use_base_merging {
            plan.use_base_merging = true;
        }
        if !self.exclude_iri_patterns.is_empty() {
            plan.exclude_iri_patterns = self.exclude_iri_patterns.clone();
        }
        if self.slme_individuals.is_some() {
            plan.slme_individuals = self.slme_individuals.clone();
        }
        if self.merged_import.is_some() {
            plan.merged_import = self.merged_import.clone();
        }
        if self.merged_import_iri.is_some() {
            plan.merged_import_iri = self.merged_import_iri.clone();
        }
        if self.merged_import_shards.is_some() {
            plan.merged_import_shards = self.merged_import_shards.clone();
        }
        if self.merged_import_shard_bytes.is_some() {
            plan.merged_import_shard_bytes = self.merged_import_shard_bytes;
        }
        plan.name_switches();
    }
}

/// The groups of `plan` a target is of, by name: the switches it exists under.
fn groups_of(plan: &Plan, target: &str) -> Vec<String> {
    plan.refresh_groups
        .iter()
        .filter(|g| !g.flag.is_empty() && g.targets.iter().any(|t| t == target))
        .map(|g| g.name.clone())
        .collect()
}

/// The tool generation an emulated release implies, or the current one where no
/// release is emulated.
fn implied_robot_version(odk: Option<(u32, u32, u32)>) -> Option<(u32, u32, u32)> {
    odk.map(crate::odk::workflows::odk_robot_version)
}

/// Bind a run's release version into a plan.
///
/// The plan states the version once, in its `version` field, and refers to it as
/// [`crate::plan::VERSION_REF`] everywhere else — in ontology and version IRIs,
/// in the `owl:versionInfo` literal an annotate step stamps. This replaces every
/// reference with the version this run stamps and records it as the plan's own,
/// so everything downstream reads an ordinary string.
///
/// The substitution runs over the SERIALIZED plan rather than over a list of
/// fields, so a step or an option added later is covered without anyone
/// remembering to add it here.
///
/// `None` is a run that names no version of a plan whose
/// [`version_file`](Plan::version_file) gives none: the references stay, and
/// the target that comes to use one fails (`build::refuse_without_a_version`).
///
/// So do those a step takes as one word where a run gives a version, or a day, with a
/// blank in it (`VERSION="2 "`): a shell makes several words of that. The command lines a
/// shell reads have it as it is. And so do those a step takes as text where the version, or
/// the day, holds what a shell reads as more, whoever gives it ([`more_than_text`]).
///
/// A target whose name is a pattern's with the version, or the day, for what the pattern
/// leaves open (`r/{version}.txt` of `r/{stem}.txt`) is none where a run gives an empty
/// one: a pattern stands for some text.
pub fn bind_version(
    plan: &Plan,
    version: Option<&str>,
    today: Option<&str>,
    clock: Option<&str>,
    dir: &Path,
) -> Result<Plan> {
    let named = [(crate::plan::VERSION_REF, version), (crate::plan::VERSION_TODAY, today)];
    let empty: Vec<&str> = named.into_iter().filter(|(_, given)| *given == Some("")).map(|(reference, _)| reference).collect();
    let of_no_text = names_of_no_text(plan, &empty);
    let mut spec = OwlmakeSpec::from_plan(plan);
    spec.targets.retain(|target| !of_no_text.contains(&target.target));
    let mut value = serde_json::to_value(&spec)
        .context("internal: a plan did not serialize while binding its release version")?;
    for (reference, given) in named {
        if let Some(given) = given.filter(|given| more_than_text(given) || (given.contains(char::is_whitespace) && *given != plan.version)) {
            bind_for_the_shell(&mut value, reference, given)?;
        }
    }
    let holds_a_blank = |given: Option<&str>| given.is_some_and(|given| given.contains(char::is_whitespace));
    // A recipe that reads the calendar date directly refers to it as
    // [`crate::plan::VERSION_TODAY`], which is the day the build runs whatever
    // version the run stamps — uPheno's pattern ontology names both, one in its
    // version IRI and the other in the artefacts around it.
    //
    // It is a RUN INPUT, so it comes from the run when the run named one: a build that
    // passes `TODAY=` across midnight stamps that day in every string, those built from
    // `{today}` as much as those built from `{version}`. Otherwise it is the one the plan
    // gives the parameter `TODAY`, and the clock's where it gives none.
    //
    // The clock is the clock, unless the run names it: a recipe that shells out to `date`
    // gets the time the build runs, in the format it asks for, whatever version it stamps,
    // and `CLOCK=` reproduces such a build on any later day.
    let at = crate::plan::run_clock(clock)?;
    let of_the_plan = plan.parameters.get("TODAY").map(|day| day.default.as_str()).filter(|day| !day.is_empty());
    let today = match (today, of_the_plan.unwrap_or(crate::plan::VERSION_CLOCK)) {
        (Some(named), _) => named.to_string(),
        (None, day) => {
            let day = match version {
                Some(version) => day.replace(crate::plan::VERSION_REF, version),
                None => day.to_string(),
            };
            let day = crate::plan::bind_clock(&day, &at)?;
            // One that a file holds which cannot be read stays a reference to the file,
            // and the target that comes to use it fails by the file's name.
            crate::plan::bind_files(&day, &mut |file| read_as_text(dir, file)).unwrap_or(day)
        }
    };
    // The version itself may be stated in terms of either (`v{today}`, or what
    // a `date` command prints), or of what a file holds, and it is put in place
    // resolved. One made of a file that cannot be read gives none.
    let version = version
        .map(|v| crate::plan::bind_clock(&v.replace(crate::plan::VERSION_TODAY, &today), &at))
        .transpose()?;
    let made_of_files = version.clone();
    let version = version.and_then(|v| crate::plan::bind_files(&v, &mut |file| read_as_text(dir, file)).ok());
    if let Some(version) = version.as_ref().filter(|version| !(more_than_text(version) || holds_a_blank(named[0].1.filter(|given| *given != plan.version)))) {
        substitute(&mut value, crate::plan::VERSION_REF, version);
    }
    value["version"] = version.or(made_of_files).unwrap_or_default().into();
    if !(more_than_text(&today) || holds_a_blank(named[1].1)) {
        substitute(&mut value, crate::plan::VERSION_TODAY, &today);
    }
    // Every reference to the day has its value now, so nothing reads what gave it: a file
    // that cannot be read fails the targets that use the day, and no other.
    if let Some(day) = value.pointer_mut("/parameters/TODAY/default") {
        *day = if crate::plan::file_refs(&today).is_empty() { today.clone() } else { String::new() }.into();
    }
    bind_clocks(&mut value, &at)?;
    // …and a name the plan holds outside its steps that is what a file holds is
    // read now. What the steps of a target refer to is read when its recipe is
    // about to run (`build::steps_with_files`).
    let mut unread = None;
    for (key, field) in value.as_object_mut().into_iter().flatten() {
        if key != "version" {
            each_text_outside_steps(field, &mut |text| {
                if unread.is_none() && !crate::plan::file_refs(text).is_empty() {
                    match crate::plan::bind_files(text, &mut |file| read_as_text(dir, file)) {
                        Ok(bound) if matches!(key.as_str(), "targets" | "default_targets") && bound.contains(char::is_whitespace) => {
                            unread = Some(anyhow::anyhow!(
                                "`{}`, which the plan names one file by, holds several words (`{bound}`)",
                                crate::plan::file_refs(text).join("`, `")
                            ))
                        }
                        Ok(bound) => *text = bound,
                        Err(e) => unread = Some(e),
                    }
                }
            });
        }
    }
    if let Some(e) = unread {
        return Err(e);
    }
    // Nothing is left to put in place in a name, so one that reads as a reference and is
    // text is that text. A command and what the plan exports are given what commands print,
    // and so are steps, and each is read as text once it has that.
    for (_, field) in value.as_object_mut().into_iter().flatten().filter(|(key, _)| !GIVEN_WHAT_COMMANDS_PRINT.contains(&key.as_str())) {
        each_text_outside_steps(field, &mut |text| {
            if let std::borrow::Cow::Owned(read) = crate::plan::text::read(text) {
                *text = read;
            }
        });
    }
    let bound: OwlmakeSpec = serde_json::from_value(value)
        .context("internal: a plan did not read back while binding its release version")?;
    let mut bound = bound.into_plan(dir);
    // What the run has settled of a module, which no plan states.
    for (module, settled) in bound.imports.iter_mut().zip(&plan.imports) {
        module.by_its_rule = settled.by_its_rule;
    }
    Ok(bound)
}

/// The fields of a plan, its steps besides, that refer to what a command prints.
const GIVEN_WHAT_COMMANDS_PRINT: [&str; 3] = ["captures", "exported", "exported_cases"];

/// Whether a shell reads `given`, the release version or the day, as more than text wherever it
/// stands in a line, between quotes too: it runs a command for a backtick, and a quote ends the
/// quotes it stands in.
pub(crate) fn more_than_text(given: &str) -> bool {
    given.contains(['`', '$', '"', '\'', '\\'])
}

/// Put `given`, which holds a blank or is more than text to a shell, in place of `reference` in
/// `value`, a plan as its file states it, where it is what `given` is there: in a command line a
/// shell reads, in a message that is the same whether or not a shell reads its words, in what a
/// process has in its environment and in what the plan says of its variables.
fn bind_for_the_shell(value: &mut serde_json::Value, reference: &str, given: &str) -> Result<()> {
    const OF_VARIABLES: [&str; 8] = [
        "assigned",
        "assigned_cases",
        "exported",
        "exported_cases",
        "gating_flags",
        "parameters",
        "recipe_assignments",
        "switch_variables",
    ];
    for (key, field) in value.as_object_mut().into_iter().flatten() {
        let of_variables = OF_VARIABLES.contains(&key.as_str());
        rewrite_texts(field, key, StepText::Other, &mut |text, field, said| {
            let with = said.replace(reference, given);
            let is_message = || field == "message" && !more_than_text(given) && crate::plan::without_blanks(&with) == with;
            let stands = of_variables || text == StepText::ShellLine || field == "exported" || is_message();
            Ok((stands && with != said).then_some(with))
        })?;
    }
    Ok(())
}

/// The targets of `plan` whose name is one of its patterns' only where one of the
/// references `empty`, which this run gives no text, stands for some: no rule makes the
/// name each has then.
fn names_of_no_text(plan: &Plan, empty: &[&str]) -> Vec<String> {
    use crate::plan::stems::{made_for, Stem, STEM};
    let steps = |a: &ArtefactPlan| a.steps.iter().map(|step| serde_json::to_value(StepSpec::from_step(step)).ok()).collect::<Vec<_>>();
    let is_of_no_text = |a: &&ArtefactPlan| {
        plan.pattern_targets.iter().any(|pattern| {
            let Some(stem) = Stem::of(&pattern.target, STEM, &a.target) else { return false };
            let text = empty.iter().fold(stem.whole(), |text, reference| text.replace(reference, ""));
            text.is_empty() && made_for(pattern, &stem).is_ok_and(|made| steps(&made) == steps(a))
        })
    };
    let targets = plan.artefacts.iter().chain(&plan.prerequisites).filter(|_| !empty.is_empty());
    targets.filter(is_of_no_text).map(|a| a.target.clone()).collect()
}

/// Whether a shell reads `c`, in a value that stands in the `field` of a step,
/// as more than text: inside double quotes, or, where the value is part of an
/// unquoted `word`, there. The address of a fetch names no file, so what makes
/// a word a pattern of file names is text in it: `http://x/q?format=owl`.
pub(crate) fn read_as_more(c: char, word: bool, field: &str) -> bool {
    let bare = if field == "url" { "';&|<>(){}*[]" } else { "';&|<>(){}*?[]#~!" };
    "\"$`\\".contains(c) || (word && (c.is_whitespace() || bare.contains(c)))
}

/// The address `value` is where it is one in quotes of its own, as a run may give it and a
/// shell reads it: `"http://x.org/a?b=1&c=2"`.
fn quoted_address(value: &str) -> Option<&str> {
    let within = |quote: char| value.strip_prefix(quote)?.strip_suffix(quote);
    let is_text = |text: &&str| !text.is_empty() && !text.contains(['"', '\'', '$', '`', '\\']);
    within('"').or_else(|| within('\'')).filter(is_text)
}

/// Whether `value` is, in double quotes as out of them, the text it is: each backslash
/// of it stands ahead of a character it takes no meaning from there, so that a shell
/// leaves both. The message of an `echo` may hold one, which the `echo` reads.
pub(crate) fn stands_in_quotes(value: &str) -> bool {
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        let read = match c {
            '\\' => chars.next().is_none_or(|next| "\"$`\\\n".contains(next)),
            c => "\"$`".contains(c),
        };
        if read {
            return false;
        }
    }
    true
}

/// How a step says that its target is refused for a value this run gives
/// ([`refused_by_a_value`]).
const BY_A_VALUE: &str = "by a value this run gives, ";

/// Why a run of `goals` builds nothing: a target it comes to is one that a value of the run
/// leaves no way to make, a file whose name is no name under it among what the target needs.
/// `None` where it comes to none, whatever other targets the values are of no use to.
pub fn refused_by_a_value(plan: &Plan, goals: &[String]) -> Option<String> {
    let targets: std::collections::HashMap<&str, &ArtefactPlan> = plan
        .artefacts
        .iter()
        .chain(&plan.prerequisites)
        .map(|a| (crate::plan::plain_name(&a.target), a))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut next: Vec<&str> = goals.iter().rev().map(String::as_str).collect();
    while let Some(name) = next.pop() {
        let Some(a) = targets.get(crate::plan::plain_name(name)).filter(|a| seen.insert(a.target.as_str())) else { continue };
        if let [Step::Refused { message }] = a.steps.as_slice() {
            if let Some(why) = message.strip_prefix(BY_A_VALUE) {
                return Some(why.to_string());
            }
        }
        next.extend(a.needs.iter().rev().map(String::as_str));
    }
    None
}

/// Why a target is not made in a run: a value it gives is one the target cannot take.
#[derive(Debug)]
struct OfAValue(String);

impl std::fmt::Display for OfAValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OfAValue {}

/// Return [`OfAValue`], with what it says.
macro_rules! refuse_value {
    ($($said:tt)*) => {
        return Err(OfAValue(format!($($said)*)).into())
    };
}

/// References of one kind that the steps of a target hold, and the values a run gives
/// them.
struct Bound<'a> {
    /// What each is to, as a message names it.
    what: &'a str,
    /// What the references in a text name.
    refs: &'a dyn Fn(&str) -> Vec<String>,
    value: &'a dyn Fn(&str) -> Result<String>,
    /// Whether a step takes the value where a shell would read it inside one unquoted
    /// word.
    word: &'a dyn Fn(&str) -> bool,
    /// Whether that word may be the reference alone in the field named.
    may_be_a_word: &'a dyn Fn(&str) -> bool,
    /// A text with each reference replaced by its value.
    line: &'a dyn Fn(&str) -> Result<String>,
}

impl Bound<'_> {
    /// `path`, a path the plan states for `target`, with what a run names in place of each
    /// reference: the folder it is in ([`crate::plan::in_a_folder`]), or any other part of the
    /// name. A name there is one word, so a value that holds what make or a shell reads as more
    /// is refused by its name.
    fn path(&self, target: &str, path: &str) -> Result<String> {
        for name in (self.refs)(path) {
            let given = (self.value)(&name)?;
            if !given.is_empty() && !crate::plan::is_plain_folder(&given) {
                match crate::plan::in_a_folder(path) {
                    Some(_) => refuse_value!(
                        "target `{target}`: `{name}={given}` names the folder of `{path}`, and a folder there is one path in \
                         plain text"
                    ),
                    None => refuse_value!(
                        "target `{target}`: `{name}={given}` is part of the name of `{path}`, and a name there is one path in \
                         plain text"
                    ),
                }
            }
        }
        let bound = self.as_named(path)?;
        if bound.is_empty() && !path.is_empty() {
            refuse_value!("target `{target}`: `{path}` names nothing under what this run gives, and the target needs the file it names");
        }
        Ok(bound)
    }

    /// Refuse a value written in one of the `ways` the steps of `target` do not hold for
    /// ([`ArtefactPlan::not_written_as`]).
    fn is_written_as_the_steps_hold(&self, target: &str, ways: &std::collections::BTreeMap<String, Vec<String>>) -> Result<()> {
        for (name, ways) in ways {
            let given = (self.value)(name)?;
            if ways.iter().any(|way| crate::plan::is_written_as(&given, way)) {
                let plainly = match crate::plan::plain_name(&given) {
                    plain if plain == given => "a folder by its name".to_string(),
                    plain => format!("`{name}={plain}`"),
                };
                refuse_value!(
                    "target `{target}`: `{name}={given}` opens the names of files, which go by them without the `./`, and its \
                     recipe looks for the value in such a name: give {plainly}"
                );
            }
        }
        Ok(())
    }

    /// `path` with the values of a run in it, whatever it comes to.
    fn as_named(&self, path: &str) -> Result<String> {
        match (self.refs)(path).is_empty() {
            true => Ok(path.to_string()),
            false => Ok(crate::plan::plain_name(&(self.line)(path)?).to_string()),
        }
    }

    /// The steps of `target` with each reference replaced by its value.
    ///
    /// A command line a shell reads takes the value as part of the line, to read as it
    /// reads the rest — as the line would have been written with the value in it. Any
    /// other text of a step takes it as plain text of the word it stands in, so a value
    /// a shell would have read otherwise there is refused, by its name. One in a name the
    /// plan states — a path, a target — is refused wherever a plan says it: the plan
    /// names those, but for a file the target needs, which a run may name (`needed`).
    fn steps(&self, target: &str, steps: &[Step], needed: &dyn Fn(&str) -> bool) -> Result<Vec<Step>> {
        // The commands a capture step runs, and those that make the value of a variable in the
        // environment, are command lines of a shell. The value is whatever text it is.
        let steps: Vec<Step> = steps
            .iter()
            .map(|s| match s {
                Step::Export { exported: named } => Ok(Step::Export {
                    exported: named.iter().map(|(name, value)| Ok((name.clone(), value.rewritten(self.line)?))).collect::<Result<_>>()?,
                }),
                Step::Capture { commands } => Ok(Step::Capture {
                    commands: commands
                        .iter()
                        .map(|c| c.rewritten(self.line))
                        .collect::<Result<_>>()?,
                }),
                other => Ok(other.clone()),
            })
            .collect::<Result<_>>()?;
        // What one of several rules does where names it needs are one file is steps of a target.
        let ways: Vec<Vec<OneFile>> = steps
            .iter()
            .map(|step| match step {
                Step::Rule { if_one_file, .. } => if_one_file.iter().map(|way| self.way(target, way, needed)).collect(),
                _ => Ok(Vec::new()),
            })
            .collect::<Result<_>>()?;
        let mut steps = steps;
        for step in &mut steps {
            if let Step::Rule { if_one_file, .. } = step {
                if_one_file.clear();
            }
        }
        let mut steps = rewrite_step_strings(&steps, &mut |position, field, text| {
            // The tools a command line needs are read off the line, and follow it.
            if position == StepText::ShellLine || field == "requires" {
                return (self.line)(text).map(Some);
            }
            if position == StepText::Other && (crate::plan::in_a_folder(text).is_some() || needed(text)) {
                return self.path(target, text).map(Some);
            }
            for name in (self.refs)(text) {
                let given = (self.value)(&name)?;
                if position == StepText::Other {
                    bail!(
                        "target `{target}`: the `{field}` of a step refers to the {} `{name}`, and a \
                         plan states that name itself: it cannot be left to a run",
                        self.what
                    );
                }
                let word = (self.word)(&name);
                let is_alone = (self.refs)(text).len() == 1 && (self.line)(text)? == given;
                if let Some(address) = quoted_address(&given).filter(|_| word && is_alone && field == "url") {
                    return Ok(Some(address.to_string()));
                }
                // A word of a command line that is the reference alone.
                let is_the_word = word && (self.may_be_a_word)(field) && is_alone;
                if is_the_word && (given.is_empty() || given.starts_with('-')) {
                    refuse_value!(
                        "target `{target}`: `{name}={given}` is no word of the command line where a step takes it as \
                         its `{field}`"
                    );
                }
                let said = field == "message" && !word && stands_in_quotes(&given);
                // The version and the day are given to the step after this, which says then
                // what a word cannot hold of them.
                let own = [crate::plan::VERSION_REF, crate::plan::VERSION_TODAY].iter().fold(given.clone(), |own, of| own.replace(of, ""));
                if !said && own.contains(|c| read_as_more(c, word, field)) {
                    refuse_value!(
                        "target `{target}`: `{name}={given}` holds what a shell would read as more than the \
                         plain text of {}, and a step takes it as that in its `{field}`",
                        if word { "one word" } else { "a quoted word" }
                    );
                }
            }
            (self.line)(text).map(Some)
        })?;
        for (step, ways) in steps.iter_mut().zip(ways) {
            if let Step::Rule { if_one_file, .. } = step {
                *if_one_file = ways;
            }
        }
        Ok(steps)
    }

    /// What `target` does where names it needs are one file, as [`Bound::steps`] has its steps.
    fn way(&self, target: &str, way: &OneFile, needed: &dyn Fn(&str) -> bool) -> Result<OneFile> {
        Ok(OneFile {
            names: way.names.iter().map(|names| names.iter().map(|name| self.path(target, name)).collect()).collect::<Result<_>>()?,
            input: way.input.as_ref().map(|input| self.path(target, input)).transpose()?,
            steps: self.steps(target, &way.steps, needed)?,
        })
    }
}

/// The variables what `a` states refers to as given by the recipes run before it
/// ([`crate::plan::RecipeVariables::takes`]): its steps, what its recipe gives, and the
/// defaults of those in turn.
pub(crate) fn variables_taken(a: &ArtefactPlan) -> std::collections::BTreeSet<String> {
    let variables = &a.recipe_variables;
    let mut texts: Vec<String> = step_texts(&a.steps).into_iter().map(|(_, _, text)| text).collect();
    texts.extend(variables.gives.values().flatten().cloned());
    let mut taken = std::collections::BTreeSet::new();
    while let Some(text) = texts.pop() {
        for name in crate::plan::given_refs(&text).into_iter().map(str::trim_end) {
            if taken.insert(name.to_string()) {
                texts.extend(variables.takes.get(name).map(|one| one.default.clone()));
            }
        }
    }
    taken
}

/// `a` with every reference to a variable the recipes of a run give a value
/// ([`crate::plan::RecipeVariables::takes`]) replaced by the one in `given`, or, where
/// that has none, by the one `a` says it has then ([`Bound::steps`]).
pub(crate) fn bind_given_variables(
    a: &ArtefactPlan,
    given: &std::collections::BTreeMap<String, String>,
) -> Result<ArtefactPlan> {
    use crate::plan::{bind_given, given_refs, RecipeVariables};
    /// The value `reference` is to. One a value refers to in turn is another variable,
    /// so each is met once at most on the way.
    fn as_given(
        a: &ArtefactPlan,
        given: &std::collections::BTreeMap<String, String>,
        reference: &str,
        within: usize,
    ) -> Result<String> {
        let name = reference.trim_end();
        let value = match (given.get(name), a.recipe_variables.takes.get(name)) {
            (Some(value), Some(_)) => value.clone(),
            (None, Some(taken)) if within <= a.recipe_variables.takes.len() => {
                bind_given(&taken.default, &|r| as_given(a, given, r, within + 1))?
            }
            _ => bail!(
                "target `{}`: a step refers to `{}`, and the target says of no such variable that it takes it",
                a.target,
                crate::plan::given_ref(name, false)
            ),
        };
        Ok(if reference != name && !value.is_empty() { format!("{value} ") } else { value })
    }
    let value = |reference: &str| as_given(a, given, reference, 0);
    let line = |text: &str| bind_given(text, &value);
    let run = Bound {
        what: "variable",
        refs: &|text| given_refs(text).into_iter().map(str::to_string).collect(),
        value: &value,
        word: &|name| a.recipe_variables.takes.get(name.trim_end()).is_some_and(|taken| taken.word),
        may_be_a_word: &|_| true,
        line: &line,
    };
    let steps = run.steps(&a.target, &a.steps, &|_| false)?;
    let of_a_value = |value: &Option<String>| value.as_deref().map(line).transpose();
    let gives = a.recipe_variables.gives.iter().map(|(name, value)| Ok((name.clone(), of_a_value(value)?)));
    let recipe_variables = RecipeVariables { gives: gives.collect::<Result<_>>()?, ..a.recipe_variables.clone() };
    Ok(ArtefactPlan { steps, recipe_variables, ..a.clone() })
}

/// `plan` with each blank that is there because the value of a variable ends with it
/// ([`crate::plan::blank_ref`]) written out, or in its place the blank that the value which
/// `given` says this run gives one of those variables ends with, or none. A release version,
/// or a day, that ends with one stands there as this run gives it. `None` where the plan holds
/// none.
pub fn bind_blanks(plan: &Plan, given: &dyn Fn(&str) -> Option<String>, dir: &Path) -> Result<Option<Plan>> {
    fn bind(value: &mut serde_json::Value, bound: &mut bool, given: &dyn Fn(&str) -> Option<String>) -> Result<()> {
        use crate::plan::{bind_params, param_ref, param_refs, read_blank_ref};
        match value {
            serde_json::Value::String(s) if param_refs(s).into_iter().any(|r| read_blank_ref(r).is_some()) => {
                *bound = true;
                let blanks: Vec<String> = param_refs(s).into_iter().filter(|r| read_blank_ref(r).is_some()).map(str::to_string).collect();
                for (name, input) in [("VERSION", crate::plan::VERSION_REF), ("TODAY", crate::plan::VERSION_TODAY)] {
                    let Some(value) = given(name).filter(|value| value.ends_with([' ', '\t'])) else { continue };
                    let of_it = |blank: &&String| read_blank_ref(blank).is_some_and(|(names, _)| names.split(',').any(|n| n == name));
                    for blank in blanks.iter().filter(of_it) {
                        *s = s.replace(&format!("{input}{}", param_ref(blank)), &value);
                    }
                }
                *s = bind_params(s, &|reference| {
                    let Some((names, blank)) = read_blank_ref(reference) else { return Ok(param_ref(reference)) };
                    let value = names.split(',').find_map(given);
                    Ok(value.map_or(blank.to_string(), |value| value[value.trim_end_matches([' ', '\t']).len()..].to_string()))
                })?;
            }
            serde_json::Value::Array(a) => a.iter_mut().try_for_each(|v| bind(v, bound, given))?,
            serde_json::Value::Object(o) => o.values_mut().try_for_each(|v| bind(v, bound, given))?,
            _ => {}
        }
        Ok(())
    }
    let mut value = serde_json::to_value(OwlmakeSpec::from_plan(plan))
        .context("internal: a plan did not serialize while the blanks of its variables were bound")?;
    let mut bound = false;
    bind(&mut value, &mut bound, given)?;
    if !bound {
        return Ok(None);
    }
    let spec: OwlmakeSpec = serde_json::from_value(value)
        .context("internal: a plan did not read back while the blanks of its variables were bound")?;
    Ok(Some(spec.into_plan(dir)))
}

/// `plan` as a run builds it that `gives` a variable a value which is otherwise what a command
/// prints ([`crate::plan::step::Capture::given_by_command_line`]): what refers to the capture
/// refers to a parameter of the build. The command runs, and nothing reads what it prints.
/// `None` where the run gives none of them one.
pub fn give_captures(plan: &Plan, gives: &dyn Fn(&str) -> bool, dir: &Path) -> Result<Option<Plan>> {
    let given = plan.captures.iter().filter(|(name, capture)| capture.given_by_command_line && gives(name));
    let given: Vec<(String, bool)> = given.map(|(name, capture)| (name.clone(), capture.word)).collect();
    if given.is_empty() {
        return Ok(None);
    }
    let mut value = serde_json::to_value(OwlmakeSpec::from_plan(plan))
        .context("internal: a plan did not serialize while a run gave what its captures print")?;
    for (name, _) in &given {
        substitute(&mut value, &crate::plan::step::capture_ref(name), &crate::plan::param_ref(name));
    }
    let spec: OwlmakeSpec = serde_json::from_value(value)
        .context("internal: a plan did not read back while a run gave what its captures print")?;
    let mut plan = spec.into_plan(dir);
    for (name, word) in given {
        plan.assigned.remove(&name);
        plan.parameters.insert(name, crate::plan::Parameter { word, command_line_only: true, ..Default::default() });
    }
    Ok(Some(plan))
}

/// Leave out of the `imports` group, in a run that turns its switch off, each import module
/// whose recipe tests that switch itself (`if [ $(IMP) = true ]`). Such a rule stands under
/// either value, and the recipe says what it does then, so the module is made by it
/// ([`crate::plan::ImportPlan::by_its_rule`]) and not pinned.
fn modules_that_test_their_switch(plan: &mut Plan, values: &[(String, String)]) {
    use crate::plan::{param_refs, plain_name};
    let off = |flag: &str| values.iter().any(|(name, value)| name == flag && !plan.turned_on(flag, value));
    let Some(at) = plan.refresh_groups.iter().position(|g| g.name == "imports" && off(&g.flag)) else { return };
    let flag = plan.refresh_groups[at].flag.clone();
    let tests = |a: &&ArtefactPlan| {
        step_texts(&a.steps).iter().any(|(_, _, text)| param_refs(text).contains(&flag.as_str()))
    };
    let modules = plan.imports.iter().map(|i| &i.output).chain(&plan.merged_import);
    // The target a pattern target makes of a module is stated by that one.
    let by_a_pattern = |module: &str| -> Option<&ArtefactPlan> {
        crate::plan::stems::fits(&plan.pattern_targets, module).first().map(|(at, _)| &plan.pattern_targets[*at])
    };
    let made: Vec<String> = modules
        .filter(|module| {
            let own = plan.artefacts.iter().chain(&plan.prerequisites).find(|a| plain_name(&a.target) == plain_name(module));
            own.or_else(|| by_a_pattern(module)).as_ref().is_some_and(tests)
        })
        .cloned()
        .collect();
    let made: Vec<&str> = made.iter().map(|m| plain_name(m)).collect();
    plan.refresh_groups[at].targets.retain(|t| !made.contains(&plain_name(t)));
    let by_recipe = |i: &&mut crate::plan::ImportPlan| made.contains(&plain_name(&i.output));
    plan.imports.iter_mut().filter(by_recipe).for_each(|i| i.by_its_rule = true);
}

/// What the rule of its own a target has beside the pattern target that makes it needs:
/// all of it, and what of it is order-only.
fn of_its_own(rule: &mut Option<crate::plan::OwnRule>) -> [Option<&mut Vec<String>>; 2] {
    match rule {
        Some(rule) => [Some(&mut rule.needs), Some(&mut rule.order_only)],
        None => [None, None],
    }
}

/// `plan` with each target the configuration names by a parameter (`{param:X}.out`) named as
/// this run does, wherever the plan names it, where `given` is the value the run gives a
/// parameter: one that names no value has its default. `None` where there is none to name.
///
/// A name is one path in plain text, and no other target's: which of two rules makes a file,
/// where a run gives them one name, is stated by no plan.
///
/// A target that pattern targets alone make ([`has_no_rule_of_its_own`]) is no rule beside
/// another: it is a file that a target needs and a run names. What needs it is given the
/// name, and the run looks for that among the targets and the pattern targets as for any
/// other, the one that states the file under the default among them.
///
/// [`has_no_rule_of_its_own`]: crate::plan::stems::has_no_rule_of_its_own
pub fn name_targets(plan: &Plan, given: &dyn Fn(&str) -> Option<String>, dir: &Path) -> Result<Option<Plan>> {
    use crate::plan::{bind_params, is_plain_folder, param_refs, plain_name};
    let stated = || plan.artefacts.iter().chain(&plan.prerequisites).chain(&plan.pattern_targets);
    let targets = || stated().map(|a| a.target.as_str());
    let of_a_run: Vec<&str> = targets().filter(|target| !param_refs(target).is_empty()).collect();
    let mut looked_for: std::collections::BTreeSet<&str> = Default::default();
    for a in stated().filter(|a| !param_refs(&a.target).is_empty()) {
        if crate::plan::stems::has_no_rule_of_its_own(plan, a)? {
            looked_for.insert(&a.target);
        }
    }
    let stops_with = |name: &str, value: &str| {
        let is_it = |(of, case): &(String, crate::plan::Case)| match case {
            crate::plan::Case::Unnamed => of == name && given(name).is_none(),
            crate::plan::Case::Is(text) => of == name && text == value,
            _ => false,
        };
        plan.stops.iter().any(|stop| stop.of.cases().is_some_and(|cases| cases.iter().any(is_it)))
    };
    let default = |name: &str| plan.parameters.get(name).map_or(String::new(), |p| p.default.clone());
    let value = |name: &str| given(name).unwrap_or_else(|| default(name));
    let mut named: std::collections::BTreeMap<String, String> = Default::default();
    for target in &of_a_run {
        // A run that names no value needs no file by it.
        if looked_for.contains(target) && param_refs(target).into_iter().any(|name| given(name).is_none()) {
            named.insert(target.to_string(), bind_params(target, &|name| Ok(value(name)))?);
            continue;
        }
        let mut said = Vec::new();
        for name in param_refs(target) {
            let value = value(name);
            said.push(format!("`{name}={value}`"));
            if !stops_with(name, &value) && !(value.is_empty() || is_plain_folder(&value)) {
                bail!("{} is part of the name of the target `{target}`, and a name there is one path in plain text", said.join(", "));
            }
        }
        let bound = bind_params(target, &|name| Ok(value(name)))?;
        let bound = plain_name(&bound).to_string();
        // No target of a run that a line of the configuration stops is built, whatever it is
        // called there.
        if param_refs(target).into_iter().any(|name| stops_with(name, &value(name))) {
            named.insert(target.to_string(), bound);
            continue;
        }
        let said = said.join(", ");
        if bound.is_empty() || (bound.starts_with('.') && !bound.contains('/')) {
            bail!(
                "{said} names the target `{target}` `{bound}`: a plan states no target that a run gives an empty name, or \
                 one that opens with a `.`"
            );
        }
        let has_its_name = |(target, name): (&String, &String)| *name == bound && !looked_for.contains(target.as_str());
        let is_anothers = targets().any(|other| other == bound) || named.iter().any(has_its_name);
        if is_anothers && !looked_for.contains(target) {
            bail!(
                "{said} names the target `{target}` `{bound}`, which another rule of the build makes: give a value that names \
                 a file of its own"
            );
        }
        named.insert(target.to_string(), bound);
    }
    if named.is_empty() {
        return Ok(None);
    }
    let mut spec = OwlmakeSpec::from_plan(plan);
    spec.targets.retain(|target| !looked_for.contains(target.target.as_str()));
    // Which of them the run keeps is settled as it makes them, and one that the plan states
    // under the default is kept where a rule names it by what the run gives.
    let of_the_run = |target: &&&str| param_refs(target).into_iter().all(|name| given(name).is_some());
    let goes = |target: &str| {
        let of_cases = spec.transient_target_cases.iter().flat_map(|case| &case.targets);
        spec.transient_targets.iter().chain(of_cases).any(|name| name == target)
    };
    let kept: Vec<&String> =
        looked_for.iter().filter(of_the_run).filter(|target| !goes(target)).map(|target| &named[*target]).collect();
    let settle = |names: &mut Vec<String>| {
        names.retain(|name| !looked_for.contains(name.as_str()) && !kept.contains(&name));
    };
    settle(&mut spec.transient_targets);
    spec.transient_target_cases.iter_mut().for_each(|case| settle(&mut case.targets));
    for group in spec.refresh_groups.iter_mut().flatten() {
        group.targets.retain(|target| !looked_for.contains(target.as_str()));
    }
    let mut value =
        serde_json::to_value(spec).context("internal: a plan did not serialize while its targets were named")?;
    rewrite_strings(&mut value, &|text| named.get(text).cloned().unwrap_or_else(|| text.to_string()));
    let bound: OwlmakeSpec =
        serde_json::from_value(value).context("internal: a plan did not read back while its targets were named")?;
    Ok(Some(bound.into_plan(dir)))
}

/// `plan` with every reference to a parameter replaced by the value this run
/// gives it (`values`, one for each parameter the plan declares), and every
/// reference to the directory the build runs in by `dir` ([`Bound::steps`]).
pub fn bind_parameters(plan: Plan, values: &[(String, String)], dir: &Path) -> Result<Plan> {
    let bound = bind_what_targets_say(plan, values, dir)?;
    // A reference anywhere else has nothing to give it a value.
    let unbound = parameters_referred_to(&bound)?;
    if !unbound.is_empty() {
        bail!(
            "the plan refers to the parameter(s) {} outside the steps of a target, where no run gives a value",
            unbound.into_iter().collect::<Vec<_>>().join(", ")
        );
    }
    Ok(bound)
}

/// Hold to its default each folder a run may name ([`crate::plan::in_a_folder`]) that
/// `plan` refers to where no run gives a parameter its value, or that the configuration
/// goes on to assign: what one of owlmake's own engines makes something from, an import or a
/// mirror among them, is no target's. The plan names such a file itself, and says that it
/// was written under the default.
pub fn hold_folders_it_cannot_leave(plan: &mut Plan, dir: &Path) -> Result<()> {
    let folders: std::collections::BTreeSet<String> = {
        let needs = |a: &ArtefactPlan| -> Vec<String> {
            let of_branches = a.branches.iter().flat_map(|b| &b.needs);
            a.needs.iter().chain(of_branches).cloned().collect()
        };
        let targets = plan.artefacts.iter().chain(&plan.prerequisites).chain(&plan.pattern_targets).flat_map(needs);
        let of_mirrors = plan.imports.iter().flat_map(|i| {
            let of_branches = i.mirror_branches.iter().flat_map(|b| b.mirror_inputs.iter().chain(&b.mirror_order_only));
            i.mirror_inputs.iter().chain(&i.mirror_order_only).chain(of_branches).cloned()
        });
        targets.chain(of_mirrors).filter_map(|need| Some(crate::plan::in_a_folder(&need)?.0.to_string())).collect()
    };
    if folders.is_empty() {
        return Ok(());
    }
    let defaults: Vec<(String, String)> = plan.parameters.iter().map(|(n, p)| (n.clone(), p.default.clone())).collect();
    // What a default is refused for is said of the run that has it, and a default that
    // refers to another is made as a run starts.
    let Ok(mut bound) = bind_what_targets_say(OwlmakeSpec::from_plan(plan).into_plan(dir), &defaults, dir) else {
        return Ok(());
    };
    bound.parameters.clear();
    let mut left = parameters_referred_to(&bound)?;
    left.extend(folders.iter().filter(|name| plan.assigned.contains_key(*name)).cloned());
    left.retain(|name| folders.contains(name) && plan.parameters.contains_key(name));
    if left.is_empty() {
        return Ok(());
    }
    let mut value = serde_json::to_value(OwlmakeSpec::from_plan(plan))
        .context("internal: a plan did not serialize while its folders were held")?;
    for name in &left {
        let default = &plan.parameters[name].default;
        let held = |other: &str| Ok(if other == name { default.clone() } else { crate::plan::param_ref(other) });
        rewrite_strings(&mut value, &|text| crate::plan::bind_params(text, &held).unwrap_or_else(|_| text.to_string()));
        value["parameters"][name]["fixed"] = true.into();
    }
    let held: OwlmakeSpec =
        serde_json::from_value(value).context("internal: a plan did not read back while its folders were held")?;
    *plan = held.into_plan(dir);
    Ok(())
}

/// The parameters `plan` refers to anywhere, the directory the build runs in among them.
fn parameters_referred_to(plan: &Plan) -> Result<std::collections::BTreeSet<String>> {
    fn refs(v: &serde_json::Value, found: &mut std::collections::BTreeSet<String>) {
        match v {
            // One that says which value is of no use names the parameter as the plan does.
            serde_json::Value::String(s) if s.starts_with(BY_A_VALUE) => {}
            serde_json::Value::String(s) => {
                found.extend(crate::plan::param_refs(s).into_iter().map(str::to_string));
                if s.contains(crate::plan::BUILD_DIR_REF) {
                    found.insert("CURDIR".to_string());
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|v| refs(v, found)),
            serde_json::Value::Object(o) => o.values().for_each(|v| refs(v, found)),
            _ => {}
        }
    }
    let value = serde_json::to_value(OwlmakeSpec::from_plan(plan))
        .context("internal: a plan did not serialize while binding its parameters")?;
    let mut found = std::collections::BTreeSet::new();
    refs(&value, &mut found);
    Ok(found)
}

/// [`bind_parameters`], for what the targets of the plan, its captures and the variables it
/// exports say.
fn bind_what_targets_say(mut bound: Plan, values: &[(String, String)], dir: &Path) -> Result<Plan> {
    use crate::plan::{bind_params, param_refs, BUILD_DIR_REF};
    let parameters = bound.parameters.clone();
    let build_dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()).to_string_lossy().into_owned();
    let value = |name: &str| -> Result<String> {
        values.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).with_context(|| {
            format!(
                "a step refers to `{}`, and the plan declares no parameter `{name}`",
                crate::plan::param_ref(name)
            )
        })
    };
    let line = |text: &str| -> Result<String> { Ok(bind_params(text, &value)?.replace(BUILD_DIR_REF, &build_dir)) };
    let run = Bound {
        what: "parameter",
        refs: &|text| param_refs(text).into_iter().map(str::to_string).collect(),
        value: &value,
        word: &|name| parameters.get(name).is_some_and(|p| p.word),
        may_be_a_word: &|field| field == "args" || SETTING_FIELDS.contains(&field),
        line: &line,
    };
    modules_that_test_their_switch(&mut bound, values);
    bound.version = line(&bound.version)?;
    // What a recipe gives and takes is text its steps, and those of others, are given.
    let of_recipes = |variables: &mut crate::plan::RecipeVariables| -> Result<()> {
        for text in variables.gives.values_mut().flatten().chain(variables.takes.values_mut().map(|t| &mut t.default)) {
            *text = line(text)?;
        }
        Ok(())
    };
    // What a target needs, or a branch of one, and its steps, as this run names the files and
    // gives the values. Where it gives one that no step can take, or that names no file, the
    // target says so where it is made, and no other target is stopped by it.
    type Lists<'l> = [Option<&'l mut Vec<String>>; 4];
    type Ways = std::collections::BTreeMap<String, Vec<String>>;
    let build = |target: &str,
                 steps: &mut Vec<Step>,
                 if_one_file: &mut Vec<OneFile>,
                 ways: &Ways,
                 lists: Lists,
                 input: &mut Option<String>|
     -> Result<()> {
        let mut paths: Vec<&mut String> = lists.into_iter().flatten().flatten().chain(input).collect();
        let named: std::collections::BTreeSet<String> =
            paths.iter().filter(|path| !(run.refs)(path).is_empty()).map(|path| crate::plan::plain_name(path).to_string()).collect();
        let written = run.is_written_as_the_steps_hold(target, ways);
        let needed = |text: &str| named.contains(crate::plan::plain_name(text));
        let bound = written.and_then(|()| {
            let bound = if_one_file.iter().map(|way| run.way(target, way, &needed)).collect::<Result<Vec<_>>>()?;
            Ok((run.steps(target, steps, &needed)?, bound))
        });
        let each: Result<Vec<String>> = paths.iter().map(|path| run.path(target, path)).collect();
        match bound.and_then(|steps| Ok((steps, each?))) {
            Ok((bound, each)) => {
                (*steps, *if_one_file) = bound;
                paths.into_iter().zip(each).for_each(|(path, bound)| *path = bound);
            }
            Err(e) => {
                let OfAValue(why) = e.downcast()?;
                *steps = vec![Step::Refused { message: format!("{BY_A_VALUE}{why}") }];
                if_one_file.clear();
                for path in &mut paths {
                    **path = run.as_named(path)?;
                }
            }
        }
        Ok(())
    };
    for a in bound.artefacts.iter_mut().chain(bound.prerequisites.iter_mut()).chain(bound.pattern_targets.iter_mut()) {
        let [own, own_order_only] = of_its_own(&mut a.own_rule);
        let lists = [Some(&mut a.needs), Some(&mut a.order_only), own, own_order_only];
        build(&a.target, &mut a.steps, &mut a.if_one_file, &a.not_written_as, lists, &mut a.input)?;
        of_recipes(&mut a.recipe_variables)?;
        for branch in a.branches.iter_mut() {
            let [own, own_order_only] = of_its_own(&mut branch.own_rule);
            let lists = [Some(&mut branch.needs), Some(&mut branch.order_only), own, own_order_only];
            build(&a.target, &mut branch.steps, &mut branch.if_one_file, &branch.not_written_as, lists, &mut branch.input)?;
            of_recipes(&mut branch.recipe_variables)?;
        }
    }
    for goals in std::iter::once(&mut bound.default_targets).chain(bound.default_target_cases.iter_mut().map(|case| &mut case.targets)) {
        for goal in goals {
            *goal = run.path("the default build", goal)?;
        }
    }
    // An import's module and its mirror, which the engine makes, name files as a target does.
    for i in bound.imports.iter_mut() {
        i.steps = run.steps(&i.output, &i.steps, &|_| false)?;
        let mirror = format!("the mirror of `{}`", i.id);
        i.source = line(&i.source)?;
        let build = |steps: &mut Vec<Step>, inputs: &mut Vec<String>, order_only: &mut Vec<String>| -> Result<()> {
            let named: Vec<String> = inputs.iter().chain(&*order_only).cloned().collect();
            let bound: Vec<String> = named.iter().map(|path| run.path(&mirror, path)).collect::<Result<_>>()?;
            let there = run.steps(&mirror, steps, &|text| named.iter().any(|name| name == text))?;
            *steps = crate::plan::one_file::told_apart_in(&mirror, there, steps, &named, &bound);
            inputs.iter_mut().chain(order_only).zip(bound).for_each(|(path, bound)| *path = bound);
            Ok(())
        };
        build(&mut i.mirror_steps, &mut i.mirror_inputs, &mut i.mirror_order_only)?;
        for branch in &mut i.mirror_branches {
            branch.source = line(&branch.source)?;
            build(&mut branch.mirror_steps, &mut branch.mirror_inputs, &mut branch.mirror_order_only)?;
        }
    }
    if let Some(dosdp) = &mut bound.dosdp {
        let steps: Vec<Step> = std::mem::take(&mut dosdp.steps).into_iter().map(StepSpec::into_step).collect();
        dosdp.steps = run.steps(&dosdp.output, &steps, &|_| false)?.iter().map(StepSpec::from_step).collect();
    }
    for (_, capture) in bound.captures.iter_mut() {
        *capture = capture.rewritten(&line)?;
    }
    let exported = |exported: &mut crate::plan::Exported| -> Result<()> {
        *exported = exported.rewritten(&line)?;
        Ok(())
    };
    bound.exported.values_mut().try_for_each(exported)?;
    bound.exported_cases.iter_mut().flat_map(|case| case.exported.values_mut().flatten()).try_for_each(exported)?;
    for stop in &mut bound.stops {
        stop.text = line(&stop.text)?;
    }
    Ok(bound)
}

/// What `file`, a path from `dir`, the directory the build runs in, holds, for a
/// text of the plan that refers to it ([`crate::plan::file_ref`]).
///
/// A file that cannot be read is an error naming it: the plan says the build
/// reads it, and a step given the reference in place of the contents would
/// fetch, stamp or run something nobody wrote.
pub(crate) fn read_as_text(dir: &Path, file: &str) -> Result<String> {
    let path = dir.join(file);
    let text = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "this build reads what {} holds (the plan refers to it as `{}`), and it cannot be read",
            path.display(),
            crate::plan::file_ref(file)
        )
    })?;
    Ok(crate::plan::file_contents(&text))
}

/// Give `found` every text of `value`, a plan as its file states it, that is in no
/// step of it.
fn each_text_outside_steps(value: &mut serde_json::Value, found: &mut dyn FnMut(&mut String)) {
    match value {
        serde_json::Value::String(s) => found(s),
        serde_json::Value::Array(a) => a.iter_mut().for_each(|v| each_text_outside_steps(v, found)),
        serde_json::Value::Object(o) => {
            let outside = o.iter_mut().filter(|(key, _)| !matches!(key.as_str(), "steps" | "mirror_steps"));
            outside.for_each(|(_, v)| each_text_outside_steps(v, found));
        }
        _ => {}
    }
}

/// The files whose contents `plan` refers to outside its steps
/// ([`crate::plan::file_ref`]).
pub(crate) fn files_named_outside_steps(plan: &Plan) -> Result<std::collections::BTreeSet<String>> {
    let mut value = serde_json::to_value(OwlmakeSpec::from_plan(plan))
        .context("internal: a plan did not serialize while its files were looked for")?;
    let mut files = std::collections::BTreeSet::new();
    each_text_outside_steps(&mut value, &mut |text| {
        files.extend(crate::plan::file_refs(text).into_iter().map(str::to_string));
    });
    Ok(files)
}

/// The file whose contents `plan` stamps as its release version: the one an
/// annotate step's version IRI, or its `owl:versionInfo` annotation, refers to
/// the contents of. EFO writes `-V $(BASE)/releases/v`cat version.txt`/efo.owl`
/// and `-a owl:versionInfo `cat version.txt``, and names no `VERSION`.
///
/// `None` when the plan stamps no file's contents, and when it stamps those of
/// more than one: neither is then THE version, and each stays a reference to
/// its own file.
pub(crate) fn stamped_version_file(plan: &Plan) -> Option<String> {
    let value = serde_json::to_value(OwlmakeSpec::from_plan(plan)).ok()?;
    let mut texts = Vec::new();
    stamps(&value, &mut texts);
    let files: std::collections::BTreeSet<String> =
        texts.iter().flat_map(|text| crate::plan::file_refs(text)).map(str::to_string).collect();
    let mut files = files.into_iter();
    match (files.next(), files.next()) {
        (Some(file), None) => Some(file),
        _ => None,
    }
}

/// The texts of `value`, steps or a plan as its file states them, that a release
/// is stamped with as its version: the version IRI of an annotate step, and the
/// value of its `owl:versionInfo` annotation.
fn stamps(value: &serde_json::Value, found: &mut Vec<String>) {
    const VERSION_INFO: [&str; 2] = ["owl:versionInfo", "http://www.w3.org/2002/07/owl#versionInfo"];
    match value {
        serde_json::Value::Object(o) => {
            let text = |key: &str| o.get(key).and_then(|v| v.as_str());
            let version_info = text("property").is_some_and(|p| VERSION_INFO.contains(&p));
            let stamped = [text("version_iri"), text("value").filter(|_| version_info)];
            found.extend(stamped.into_iter().flatten().map(str::to_string));
            o.values().for_each(|v| stamps(v, found));
        }
        serde_json::Value::Array(a) => a.iter().for_each(|v| stamps(v, found)),
        _ => {}
    }
}

/// The texts `steps` stamp a release with as its version ([`stamps`]).
pub(crate) fn stamped_texts(steps: &[Step]) -> Vec<String> {
    let stated: Vec<StepSpec> = steps.iter().map(StepSpec::from_step).collect();
    let mut found = Vec::new();
    if let Ok(value) = serde_json::to_value(stated) {
        stamps(&value, &mut found);
    }
    found
}

/// `plan` with everything that is what `file` holds written as a reference to
/// the release version ([`crate::plan::VERSION_REF`]), or `None` where nothing in
/// it is: each reference to the file's contents, each `` `cat FILE` `` of a command
/// line, and what each capture that does nothing but read the file prints.
///
/// Over the serialized plan, as [`bind_version`] binds, so that a reference is
/// rewritten wherever a string holds one.
pub(crate) fn refer_to_version(plan: &Plan, file: &str, dir: &Path) -> Result<Option<Plan>> {
    let reference = crate::plan::file_ref(file);
    let mut value = serde_json::to_value(OwlmakeSpec::from_plan(plan))
        .context("internal: a plan did not serialize while its version file was settled")?;
    let before = value.clone();
    substitute(&mut value, &reference, crate::plan::VERSION_REF);
    // The version and the day under other values of the switches are what the file holds,
    // and not the version of the run.
    let inputs: Vec<_> = plan.switch_variables.iter().map(|case| case.inputs.clone()).collect();
    let reads = |command: &str| crate::odk::makefile::read_file_command(command) == Some(file);
    let named = captured_as_version(value.get_mut("captures"), "name", &reads);
    for name in &named {
        substitute(&mut value, &crate::plan::step::capture_ref(name), crate::plan::VERSION_REF);
    }
    read_as_version(&mut value, &reads)?;
    if value == before {
        return Ok(None);
    }
    let referred: OwlmakeSpec = serde_json::from_value(value)
        .context("internal: a plan did not read back while its version file was settled")?;
    let mut referred = referred.into_plan(dir);
    for (case, inputs) in referred.switch_variables.iter_mut().zip(inputs) {
        case.inputs = inputs;
    }
    Ok(Some(referred))
}

/// Select, for each target, the recipe this run's switches call for.
///
/// A target whose recipe differs by branch carries both; this swaps in the one
/// the run asked for and drops the target from that switch's refresh group,
/// because a target with a recipe under this value is BUILT, not pinned. Targets
/// the other branch leaves ruleless keep their group membership and are pinned as
/// before — one switch does both, and the plan says which per target. An import module
/// whose target takes another recipe is made by it ([`crate::plan::ImportPlan::by_its_rule`]).
///
/// `switches` is every switch this run resolved, with whether it has it on.
pub fn bind_switches(mut plan: Plan, switches: &[(String, bool)]) -> Plan {
    use crate::plan::chosen_by_switches;
    // A switch the run resolved no value of is one the plan is written under.
    let written: std::collections::BTreeMap<String, bool> =
        plan.gating_flags.keys().map(|flag| (flag.clone(), plan.written_on(flag) == Some(true))).collect();
    let on = |flag: &str| {
        let resolved = switches.iter().find(|(f, _)| f == flag).map(|(_, on)| on);
        resolved.or_else(|| written.get(flag)).is_some_and(|on| *on)
    };
    // Which files it makes on its way to something else and does not keep.
    let cases = std::mem::take(&mut plan.transient_target_cases);
    crate::plan::take_transient_cases(&mut plan.transient_targets, &cases, &on);
    crate::plan::take_precious_cases(&mut plan.precious, &cases, &on);
    // A file that a listing names has a line that names it, though the plan has a target of the
    // name that patterns alone give.
    crate::plan::take_listed_cases(&mut plan.listed_on_the_way, &cases, &on);
    let listed: std::collections::HashSet<&String> = plan.listed_on_the_way.iter().collect();
    for a in plan.artefacts.iter_mut().chain(plan.prerequisites.iter_mut()).filter(|a| listed.contains(&a.target)) {
        a.intermediate = false;
        a.branches.iter_mut().for_each(|branch| branch.intermediate = false);
    }
    let more: Vec<String> = plan.listed_on_the_way.iter().filter(|name| !plan.transient_targets.contains(name)).cloned().collect();
    plan.transient_targets.extend(more);
    let mut taken: Vec<(String, String)> = Vec::new();
    for a in plan.artefacts.iter_mut().chain(plan.prerequisites.iter_mut()).chain(plan.pattern_targets.iter_mut()) {
        let chosen = chosen_by_switches(&a.branches, |b| &b.of, &on).cloned();
        let stated = crate::plan::stated_under(&a.branches, &on);
        taken.extend(stated.into_iter().map(|flag| (flag.to_string(), a.target.clone())));
        a.branches.retain(|b| b.switches().is_none());
        let Some(b) = chosen else { continue };
        a.take(b);
        made_by_its_rule(&mut plan.imports, &a.target);
    }
    // And the rule that makes each mirror. The group of the mirrors holds every one, and the
    // import says whether `MIR` decides its rule.
    let mirrors = mirror_dir(&plan.variables).to_string();
    for i in plan.imports.iter_mut() {
        let (branches, of_cases): (Vec<_>, Vec<_>) =
            std::mem::take(&mut i.mirror_branches).into_iter().partition(|b| b.of.switches().is_some());
        i.mirror_branches = of_cases;
        let chosen = chosen_by_switches(&branches, |b| &b.of, &on).cloned();
        // Where the plan states no rule for the mirror of one, the run may have a rule for any
        // mirror that makes no file and says so (`@echo "Not refreshing $@"`).
        let (outside, intermediate) = chosen
            .as_ref()
            .map_or((i.mirror_outside_its_switch, i.mirror_intermediate), |b| (b.mirror_outside_its_switch, b.mirror_intermediate));
        let mirror = format!("{mirrors}/{}.owl", i.id);
        let is_out = !on("MIR") && !outside;
        let said = is_out.then(|| said_of_a_mirror(&plan.pattern_targets, &mirror, &plan.transient_targets, intermediate)).flatten();
        for branch in chosen.into_iter().chain(said) {
            let of_others = branch.of.switches().into_iter().flatten().map(|(flag, _)| flag).filter(|flag| *flag != "MIR");
            taken.extend(of_others.map(|flag| (flag.clone(), mirror.clone())));
            // The group of the imports has the mirror for what the recipe it replaces asks.
            if i.mirror_tests_imports && !branch.mirror_tests_imports {
                taken.push(("IMP".to_string(), mirror.clone()));
            }
            i.take_mirror(branch);
        }
    }
    for (flag, target) in taken {
        for g in plan.refresh_groups.iter_mut().filter(|g| g.flag == flag) {
            g.targets.retain(|t| crate::plan::plain_name(t) != crate::plan::plain_name(&target));
        }
    }
    // One whose recipe asks for a switch as it runs has its rule with the switch off, and does
    // then what the recipe says.
    for a in plan.artefacts.iter().chain(&plan.prerequisites) {
        for g in plan.refresh_groups.iter_mut().filter(|g| !g.flag.is_empty() && !on(&g.flag)) {
            if g.targets.contains(&a.target) && refers_to(&a.steps, &g.flag) {
                g.targets.retain(|t| *t != a.target);
            }
        }
    }
    // A plan written under a switch turned off states the rules there are with
    // it off. A run that leaves it off has every one of them, so its group
    // keeps only what the plan has no rule for.
    let off = |flag: &str| {
        written.get(flag) == Some(&false) && switches.iter().any(|(f, on)| f == flag && !on)
    };
    let with_a_rule: std::collections::HashSet<&str> = plan
        .artefacts
        .iter()
        .chain(&plan.prerequisites)
        .chain(&plan.pattern_targets)
        .filter(|a| !a.missing_rule)
        .map(|a| a.target.as_str())
        .collect();
    // A mirror and a module have theirs with their import, and so has the name that fetches a
    // mirror by a recipe the import states. Whether the switches of the two have a part in one is
    // what the import says besides.
    let of_imports: Vec<String> = plan
        .imports
        .iter()
        .flat_map(|i| {
            let mirror = (!i.has_no_mirror_rule()).then(|| format!("{mirrors}/{}.owl", i.id));
            let name = format!("mirror-{}", i.id);
            let name = (!i.mirror_steps.is_empty() && !i.mirror_inputs.contains(&name)).then_some(name);
            mirror.into_iter().chain(name).chain((!i.steps.is_empty()).then(|| i.output.clone()))
        })
        .collect();
    for g in plan.refresh_groups.iter_mut().filter(|g| off(&g.flag)) {
        let of_the_imports = matches!(g.flag.as_str(), "MIR" | "IMP");
        let by_an_import = |t: &String| !of_the_imports && of_imports.iter().any(|made| crate::plan::plain_name(made) == crate::plan::plain_name(t));
        g.targets.retain(|t| !with_a_rule.contains(t.as_str()) && !by_an_import(t));
    }
    // What is exported under the value this run gives a switch.
    plan.take_exports_of_switches(&on);
    // What runs as the build starts.
    plan.captures.retain(|(_, capture)| capture.under.iter().all(|(flag, value)| on(flag) == crate::plan::is_on(value)));
    // What a bare build makes under the value this run gives a switch.
    let (of_switches, of_cases): (Vec<_>, Vec<_>) =
        std::mem::take(&mut plan.default_target_cases).into_iter().partition(|g| g.switches().is_some());
    plan.default_target_cases = of_cases;
    if let Some(goal) = chosen_by_switches(&of_switches, |g| &g.of, &on) {
        plan.default_targets = goal.targets.clone();
    }
    let of_groups = plan.refresh_groups.iter().filter(|g| !g.flag.is_empty() && !on(&g.flag)).flat_map(|g| g.targets.iter().cloned());
    let of_groups: std::collections::HashSet<String> = of_groups.collect();
    leave_out_names_nothing_makes(&mut plan, |a| a.missing_rule || of_groups.contains(&a.target));
    // And the names whose targets say so for this run. One that a switch takes the rule of, with
    // no case for that, is none in it.
    let says_so = |a: &&ArtefactPlan| a.phony && !plan.is_phony(&a.target) && !of_groups.contains(&a.target);
    let in_this_run = plan.artefacts.iter().chain(&plan.prerequisites).filter(says_so);
    let in_this_run: Vec<String> = in_this_run.map(|a| a.target.clone()).collect();
    plan.phony.extend(in_this_run);
    plan
}

/// Have the names `plan` calls phony be those that are so in this run. The list is of every
/// name that is phony under some value of a switch or in some case, and the line that says so
/// may stand beside the rule, inside the same conditional. A target that the plan has for this
/// run as one with no rule (`is_out`), or in the group of a switch the run turns off, is no
/// phony name in it: nothing makes it, and what needs it fails for want of it. One that is
/// phony and has no rule is stated as a target with nothing to do.
fn leave_out_names_nothing_makes(plan: &mut Plan, is_out: impl Fn(&ArtefactPlan) -> bool) {
    let targets = plan.artefacts.iter().chain(&plan.prerequisites);
    let out: std::collections::HashSet<&str> = targets.filter(|a| is_out(a)).map(|a| a.target.as_str()).collect();
    plan.phony.retain(|name| !out.contains(name.as_str()));
}

/// Have the module of `imports` that `target` is be made by the recipe the run has for it, and
/// not by the pipeline the plan states of it ([`crate::plan::ImportPlan::by_its_rule`]).
fn made_by_its_rule(imports: &mut [crate::plan::ImportPlan], target: &str) {
    let module = imports.iter_mut().find(|i| crate::plan::plain_name(&i.output) == crate::plan::plain_name(target));
    module.into_iter().for_each(|module| module.by_its_rule = true);
}

/// Whether one of `steps` refers to the value a run gives the parameter `name`.
fn refers_to(steps: &[Step], name: &str) -> bool {
    let mut refers = false;
    let _ = rewrite_step_strings(steps, &mut |_, _, text| {
        refers |= crate::plan::param_refs(text).contains(&name);
        Ok(None)
    });
    refers
}

/// The way the first of `patterns` that `mirror` fits makes it, where that only says something.
/// The mirror is an intermediate where the plan is written with it as one (`intermediate`), and
/// where it is among the files the run does not keep (`transient`).
fn said_of_a_mirror(
    patterns: &[ArtefactPlan],
    mirror: &str,
    transient: &[String],
    intermediate: bool,
) -> Option<crate::plan::MirrorBranch> {
    let mirror = crate::plan::plain_name(mirror);
    let (at, stem) = crate::plan::stems::fits(patterns, mirror).into_iter().next()?;
    let made = crate::plan::stems::made_for(&patterns[at], &stem).ok().filter(|made| Step::say_alone(&made.steps))?;
    let (mirror_order_only, mirror_inputs) = made.needs.into_iter().partition(|need| made.order_only.contains(need));
    Some(crate::plan::MirrorBranch {
        of: crate::plan::BranchOf::switch("MIR", "false"),
        source: "<custom mirror script>".to_string(),
        mirror_steps: made.steps,
        mirror_inputs,
        mirror_order_only,
        mirror_intermediate: intermediate || transient.iter().any(|name| crate::plan::plain_name(name) == mirror),
        mirror_outside_its_switch: true,
        mirror_by_its_age: true,
        mirror_by_pattern: true,
        mirror_tests_imports: false,
        mirror_tests_its_switch: false,
    })
}

/// Select, for each target, the recipe the cases of this run's parameters call
/// for: `values` is the value the run gives each parameter the plan declares, and
/// `named` the parameters it names one for itself, with where it does.
///
/// A target that is built differently by the case of a parameter carries each
/// way; this swaps in the one whose cases are exactly the run's, and a target
/// with none for them is built as the plan's own entry says. What is left of the runs that
/// stop is this one, where it does. `bound` gives a text that a parameter is told by with the
/// release version and the day of the run in it.
pub fn bind_cases(
    mut plan: Plan,
    values: &[(String, String)],
    named: &std::collections::BTreeMap<String, crate::plan::Named>,
    bound: &dyn Fn(&str) -> String,
) -> Plan {
    use crate::plan::Case;
    let run: std::collections::BTreeMap<&str, Case> = values
        .iter()
        .filter_map(|(name, value)| Some((name.as_str(), plan.parameters.get(name)?.case(value, named.get(name).copied(), bound))))
        .collect();
    let is_the_runs = |cases: &[(String, Case)]| cases.iter().all(|(name, case)| run.get(name.as_str()) == Some(case));
    let selects = |of: &crate::plan::BranchOf| of.cases().is_some_and(is_the_runs);
    let of_cases = |of: &crate::plan::BranchOf| of.cases().is_some();
    for a in plan.artefacts.iter_mut().chain(plan.prerequisites.iter_mut()).chain(plan.pattern_targets.iter_mut()) {
        crate::plan::settle_sets(&mut a.branches, |b| &mut b.of, is_the_runs);
        if let Some(b) = crate::plan::select(&mut a.branches, |b| &mut b.of, of_cases, selects) {
            a.take(b);
            made_by_its_rule(&mut plan.imports, &a.target);
        }
    }
    for i in &mut plan.imports {
        if let Some(b) = crate::plan::select(&mut i.mirror_branches, |b| &mut b.of, of_cases, selects) {
            i.take_mirror(b);
        }
    }
    plan.take_exports(of_cases, selects);
    let held: Vec<String> =
        plan.assigned_cases.iter().filter(|case| selects(&case.of)).flat_map(|case| case.fixed.keys().cloned()).collect();
    // One it assigns in these runs is no parameter of them.
    for name in plan.take_assigned(selects) {
        plan.parameters.remove(&name);
    }
    // One held to a default in them, which the run gives a value the plan describes the build
    // under, is held to that one where the plan is bound to those.
    for name in held {
        let given = values.iter().find(|(of, _)| *of == name).filter(|_| named.get(&name) == Some(&crate::plan::Named::OnTheCommandLine));
        let is_described = given.is_some_and(|(_, value)| plan.recipe_assignments.iter().any(|entry| entry.get(&name) == Some(value)));
        if let Some(parameter) = plan.parameters.get_mut(&name).filter(|_| is_described) {
            parameter.fixed = true;
        }
    }
    crate::plan::settle_sets(&mut plan.default_target_cases, |g| &mut g.of, is_the_runs);
    let goal = crate::plan::select(&mut plan.default_target_cases, |g| &mut g.of, of_cases, selects);
    plan.stops.retain(|stop| selects(&stop.of));
    plan.captures.retain(|(_, capture)| {
        let runs = |given: &Vec<crate::plan::Given>| is_the_runs(&crate::plan::Given::cases(given.clone()));
        capture.given.is_empty() || capture.given.iter().any(runs)
    });
    if let Some(goal) = goal {
        plan.default_targets = goal.targets;
    }
    // A target there is no rule for under these cases is stated for the others, and here is
    // a name like any other the plan does not state: a pattern target may make it.
    let fits = |target: &str| {
        use crate::plan::stems::{Stem, STEM};
        plan.pattern_targets.iter().any(|p| p.only_for.is_none() && Stem::of(&p.target, STEM, target).is_some())
    };
    let is_out = |a: &ArtefactPlan| a.missing_rule && a.branches.is_empty();
    let left: Vec<bool> = plan.prerequisites.iter().map(|a| is_out(a) && fits(&a.target)).collect();
    leave_out_names_nothing_makes(&mut plan, is_out);
    let mut left = left.into_iter();
    plan.prerequisites.retain(|_| left.next() != Some(true));
    plan
}

/// Select, for each target, the recipe of the build under `run`, the entry of
/// [`Plan::recipe_assignments`] whose values this run gives, or of the build
/// the plan is written under where `run` is none.
///
/// A target that comes out differently under an entry carries it as a branch;
/// this swaps in the branch of `run`, and drops every other. What the variables of the
/// configuration are under it is taken before this ([`Plan::take_assigned`]).
pub fn bind_assignments(mut plan: Plan, run: Option<&std::collections::BTreeMap<String, String>>) -> Plan {
    let selects = |of: &crate::plan::BranchOf| of.assigned().is_some() && of.assigned() == run;
    let of_values = |of: &crate::plan::BranchOf| of.assigned().is_some();
    for a in plan.artefacts.iter_mut().chain(plan.prerequisites.iter_mut()).chain(plan.pattern_targets.iter_mut()) {
        if let Some(b) = crate::plan::select(&mut a.branches, |b| &mut b.of, of_values, selects) {
            a.take(b);
            made_by_its_rule(&mut plan.imports, &a.target);
        }
    }
    plan.take_exports(of_values, selects);
    if let Some(goal) = crate::plan::select(&mut plan.default_target_cases, |g| &mut g.of, of_values, selects) {
        plan.default_targets = goal.targets;
    }
    plan
}

/// Take out of `captures`, the list of a plan's captures or of a target's, each
/// whose command is one that `reads` the version file, and say which they were: by
/// the text under `key`.
fn captured_as_version(
    captures: Option<&mut serde_json::Value>,
    key: &str,
    reads: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let Some(captures) = captures.and_then(|v| v.as_array_mut()) else { return Vec::new() };
    let mut taken = Vec::new();
    captures.retain(|capture| {
        let is = capture.get("command").and_then(|c| c.as_str()).is_some_and(reads);
        if is {
            taken.extend(capture.get(key).and_then(|n| n.as_str()).map(str::to_string));
        }
        !is
    });
    taken
}

/// Write as a reference to the version what the steps of `value`, a plan as its
/// file states it, take from the version file by a command: one between backticks
/// of a command line, and a capture of the target.
fn read_as_version(value: &mut serde_json::Value, reads: &dyn Fn(&str) -> bool) -> Result<()> {
    match value {
        serde_json::Value::Array(a) => a.iter_mut().try_for_each(|v| read_as_version(v, reads))?,
        serde_json::Value::Object(o) => {
            for (key, v) in o.iter_mut() {
                if !matches!(key.as_str(), "steps" | "mirror_steps") {
                    read_as_version(v, reads)?;
                    continue;
                }
                let steps = v.as_array_mut().map(std::mem::take).unwrap_or_default();
                *v = steps_with_version(steps, reads)?.into();
            }
        }
        _ => {}
    }
    Ok(())
}

/// The steps of one target, `steps`, as [`read_as_version`] writes them.
fn steps_with_version(
    mut steps: Vec<serde_json::Value>,
    reads: &dyn Fn(&str) -> bool,
) -> Result<Vec<serde_json::Value>> {
    // A capture is referred to by where it stands among the target's, so those
    // that are left are numbered again.
    let mut numbers: Vec<Option<usize>> = Vec::new();
    let mut left = 0;
    for step in steps.iter_mut().filter(|s| s["op"] == "capture") {
        let Some(commands) = step["commands"].as_array_mut() else { continue };
        commands.retain(|capture| {
            let is = capture["command"].as_str().is_some_and(reads);
            left += usize::from(!is);
            numbers.push((!is).then_some(left));
            !is
        });
    }
    let renumbers = numbers.iter().any(Option::is_none);
    steps.retain(|s| s["op"] != "capture" || s["commands"].as_array().is_none_or(|c| !c.is_empty()));
    let mut stated = serde_json::Value::Array(steps);
    rewrite_texts(&mut stated, "", StepText::Other, &mut |position, _, text| {
        let mut out = text.to_string();
        if renumbers {
            out = crate::plan::step::bind_captures(&out, &|n| {
                let number = n.parse::<usize>().ok()?;
                Some(match numbers.get(number.checked_sub(1)?)? {
                    Some(left) => crate::plan::step::capture_ref(&left.to_string()),
                    None => crate::plan::VERSION_REF.to_string(),
                })
            });
        }
        if position == StepText::ShellLine {
            out = crate::odk::makefile::with_backticks(&out, &|command| {
                reads(command).then(|| crate::plan::VERSION_REF.to_string())
            });
        }
        Ok((out != text).then_some(out))
    })?;
    match stated {
        serde_json::Value::Array(steps) => Ok(steps),
        _ => bail!("internal: a target's steps did not read back while its version file was settled"),
    }
}

/// Replace every reference to the clock in every string of a value tree with the
/// time `at`, printed in the reference's format.
fn bind_clocks(value: &mut serde_json::Value, at: &jiff::Zoned) -> Result<()> {
    match value {
        serde_json::Value::String(s) => {
            if s.contains("{clock") {
                *s = crate::plan::bind_clock(s, at)?;
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().try_for_each(|v| bind_clocks(v, at))?,
        serde_json::Value::Object(o) => o.iter_mut().try_for_each(|(_, v)| bind_clocks(v, at))?,
        _ => {}
    }
    Ok(())
}

/// Replace every occurrence of `from` with `to` in every string of a value tree.
fn substitute(value: &mut serde_json::Value, from: &str, to: &str) {
    rewrite_strings(value, &|text| text.replace(from, to));
}

/// Replace every string of a value tree with what `written` makes of it.
fn rewrite_strings(value: &mut serde_json::Value, written: &dyn Fn(&str) -> String) {
    match value {
        serde_json::Value::String(s) => *s = written(s),
        serde_json::Value::Array(a) => a.iter_mut().for_each(|v| rewrite_strings(v, written)),
        serde_json::Value::Object(o) => o.iter_mut().for_each(|(_, v)| rewrite_strings(v, written)),
        _ => {}
    }
}

/// One of a plan's own captures: its name, and the command that is run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PlanCapture {
    pub name: String,
    #[serde(flatten)]
    pub capture: crate::plan::step::Capture,
}

impl PlanCapture {
    fn from_plan((name, capture): &(String, crate::plan::step::Capture)) -> PlanCapture {
        PlanCapture { name: name.clone(), capture: capture.clone() }
    }
}

/// Where a string of a step stands, for what may be written into it when the
/// step is about to run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StepText {
    /// A command line a shell reads: a `shell` or `or-else` step's command, a
    /// branch's condition. Text put into it is read by that shell as part of
    /// the line.
    ShellLine,
    /// Text a step takes as it stands and that names no file: an IRI, an
    /// annotation's value, a message, an argument handed to a command, a format, a
    /// reasoner.
    Data,
    /// Anything else, a path among them.
    Other,
}

/// The step fields that hold [`StepText::Data`].
const DATA_FIELDS: [&str; 18] = [
    "environment",
    "exported",
    "value",
    "version_iri",
    "ontology_iri",
    "output_iri",
    "message",
    "url",
    "base_iri",
    "drop_axiom_annotations",
    "args",
    "gives",
    "prefix",
    // The texts of a choice between two.
    "if",
    "then",
    "else",
    // What a build says as it starts.
    "info",
    "warning",
];

/// The step fields that say in one word how an ontology command does its work. Each holds
/// [`StepText::Data`] too.
const SETTING_FIELDS: [&str; 8] = [
    "clean_obo",
    "equivalent_classes_allowed",
    "exclude_tautologies",
    "format",
    "individuals",
    "intermediates",
    "reasoner",
    "threshold",
];

/// The step fields that hold a name the plan states: a path, a term, a method. No build
/// computes one.
///
/// `command` is listed for the steps that name a command without being a
/// shell's line; a `shell` or `or-else` step's command, and a branch's
/// condition, are [`StepText::ShellLine`] wherever they stand.
const STATED_FIELDS: [&str; 115] = [
    "add_annotation",
    "add_annotation_iri",
    "add_prefix",
    "add_prefixes",
    "allow_punning",
    "annotation_files",
    "annotation_properties",
    "annotation_properties_file",
    "as",
    "axiom_annotations",
    "axiom_generators",
    "axioms",
    "base_iris",
    "batch_file",
    "branch_from_term_files",
    "branch_from_terms",
    "catalog",
    "command",
    "comment_priority",
    "condition",
    "count",
    "datatype",
    "definition_priority",
    "dst",
    "dump_unsatisfiable",
    "each",
    "errors",
    "except",
    "exclude_term_files",
    "exclude_terms",
    "excluding",
    "expand_term_files",
    "expand_terms",
    "external_template",
    "fields",
    "file",
    "filename",
    "filter_prefix",
    "headers",
    "id_range_name",
    "id_ranges",
    "include_term_files",
    "include_terms",
    "included",
    "input",
    "inputs",
    "iri_priority",
    "items",
    "label_priority",
    "lang",
    "language_code",
    "lower_term_files",
    "lower_terms",
    "mappings",
    "matching",
    "max_id",
    "method",
    "min_id",
    "minted_from_property",
    "minted_id_prefix",
    "name",
    "names",
    "needs",
    "new",
    "newer",
    "no_expand_term_files",
    "no_expand_terms",
    "oak_adapter",
    "old",
    "ont_id",
    "options",
    "order_only",
    "output",
    "output_dir",
    "output_not_translated",
    "output_source_changed",
    "overrides",
    "pad_width",
    "parameter",
    "paths",
    "precious",
    "precious_files",
    "prefix_mappings",
    "prefixes",
    "preserve",
    "preserve_structure",
    "properties",
    "property",
    "queries",
    "query",
    "relations",
    "requires",
    "root_files",
    "roots",
    "second_input",
    "selects",
    "signature",
    "sources",
    "src",
    "stdout_file",
    "subset",
    "suffix",
    "taxon",
    "temp_id_prefix",
    "templates",
    "term_files",
    "term_list",
    "terms",
    "text_of",
    "trim",
    "under",
    "updates",
    "upper_term_files",
    "upper_terms",
    "words",
];

/// Whether `text` is the address of something fetched, as against a path.
fn is_address(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

/// `steps` with every string rewritten by `write`, which is told where the
/// string stands and the field that holds it. Over the steps as a plan states
/// them, so a field added to a step later is walked without being listed here.
pub(crate) fn rewrite_step_strings(
    steps: &[Step],
    write: &mut dyn FnMut(StepText, &str, &str) -> Result<Option<String>>,
) -> Result<Vec<Step>> {
    steps
        .iter()
        .map(|step| {
            let mut value = serde_json::to_value(StepSpec::from_step(step))
                .context("internal: a step did not serialize while its text was rewritten")?;
            rewrite_texts(&mut value, "", StepText::Other, write)?;
            let spec: StepSpec = serde_json::from_value(value)
                .context("internal: a step did not read back after its text was rewritten")?;
            Ok(spec.into_step())
        })
        .collect()
}

/// `step` with what it states for each word of a file made of the words the file holds now,
/// under `dir` ([`crate::plan::listing::expand_words`]): one step, or one for each word. A word
/// stands in the step as the plain text of it, so `is_plain` says why one is none.
pub(crate) fn step_with_words(step: &Step, dir: &Path, is_plain: &dyn Fn(&str) -> Option<String>) -> Result<Vec<Step>> {
    let mut value = serde_json::to_value([StepSpec::from_step(step)])
        .context("internal: a step did not serialize while the words of a file were put in it")?;
    crate::plan::listing::expand_words(&mut value, dir, is_plain)?;
    let steps: Vec<StepSpec> = serde_json::from_value(value)
        .context("internal: a step did not read back after the words of a file were put in it")?;
    Ok(steps.into_iter().map(StepSpec::into_step).collect())
}

/// Every string of `value`, a step or anything that holds steps as a plan
/// states them, rewritten by `write`, which is told where the string stands
/// and the field that holds it. `field` holds `value`, which stands as `text`.
fn rewrite_texts(
    value: &mut serde_json::Value,
    field: &str,
    text: StepText,
    write: &mut dyn FnMut(StepText, &str, &str) -> Result<Option<String>>,
) -> Result<()> {
    match value {
        serde_json::Value::String(s) => {
            if let Some(new) = write(text, field, s)? {
                *s = new;
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().try_for_each(|v| rewrite_texts(v, field, text, write))?,
        serde_json::Value::Object(o) => {
            let op = o.get("op").and_then(|v| v.as_str()).map(str::to_string);
            let shell = matches!(op.as_deref(), Some("shell" | "or-else"));
            for (key, v) in o.iter_mut() {
                let inner = match key.as_str() {
                    // The name of the operation is no text of the step.
                    "op" => continue,
                    "if" => StepText::ShellLine,
                    "command" if shell => StepText::ShellLine,
                    // The steps of a branch, of a command that may fail and
                    // of a list before an `||` are steps in their own right.
                    "then" | "else" => StepText::Other,
                    "steps" if matches!(op.as_deref(), Some("may-fail" | "or-else")) => StepText::Other,
                    _ if text == StepText::ShellLine => StepText::ShellLine,
                    // An input that is an address names no file of the build.
                    "input" if v.as_str().is_some_and(is_address) => StepText::Data,
                    key if DATA_FIELDS.contains(&key) || SETTING_FIELDS.contains(&key) => StepText::Data,
                    _ if text == StepText::Data => StepText::Data,
                    _ => StepText::Other,
                };
                rewrite_texts(v, key, inner, write)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Every string of `steps`: the field that holds it, whether it is an element
/// of a list the step states or a field of such an element (a query and the
/// file it writes, one pair of a list of them), and the string. A step is
/// itself an element of a list of steps, and its own fields are not.
pub(crate) fn step_texts(steps: &[Step]) -> Vec<(String, bool, String)> {
    fn walk(value: &serde_json::Value, field: &str, element: bool, out: &mut Vec<(String, bool, String)>) {
        match value {
            serde_json::Value::String(s) => out.push((field.to_string(), element, s.clone())),
            serde_json::Value::Array(a) => a.iter().for_each(|v| walk(v, field, true, out)),
            serde_json::Value::Object(o) => {
                let of_an_element = element && !o.contains_key("op");
                for (key, v) in o.iter().filter(|(key, _)| key.as_str() != "op") {
                    walk(v, key, of_an_element, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for step in steps {
        if let Ok(value) = serde_json::to_value(StepSpec::from_step(step)) {
            walk(&value, "", false, &mut out);
        }
    }
    out
}

// --- Conversions: Step ↔ StepSpec ---------------------------------------------

impl StepSpec {
    pub(crate) fn from_step(step: &Step) -> Self {
        match step {
            // An Op or a Partial both serialize by their operation; partial-ness
            // (the coverage gaps) is re-derived on load from the op's options.
            Step::Op(op) | Step::Partial { op, .. } => Self::from_op(op),
            Step::MayFail(cmd) => {
                StepSpec::MayFail { steps: cmd.iter().map(StepSpec::from_step).collect(), marked: cmd.marked }
            }
            Step::Boundary { input, catalog } => StepSpec::Boundary {
                input: match catalog.clone() {
                    Some(catalog) => Some(InvocationInput::ByCatalog { file: input.clone(), catalog }),
                    None => input.clone().map(InvocationInput::Named),
                },
            },
            Step::NextLine => StepSpec::NextLine,
            Step::Shell { command, requires, not_started_in_dry_run } => StepSpec::Shell {
                command: command.clone(),
                requires: requires.clone(),
                not_started_in_dry_run: *not_started_in_dry_run,
            },
            Step::OrElse { steps, command, requires } => StepSpec::OrElse {
                steps: steps.iter().map(StepSpec::from_step).collect(),
                command: command.clone(),
                requires: requires.clone(),
            },
            Step::Jq(args) => StepSpec::Jq { args: args.clone() },
            Step::Sssom(args) => StepSpec::Sssom { args: args.clone() },
            Step::File(op) => StepSpec::from_file_op(op),

            Step::Branch { condition, then_steps, else_steps } => StepSpec::Branch {
                r#if: ConditionSpec::from_condition(condition),
                then_steps: then_steps.iter().map(StepSpec::from_step).collect(),
                else_steps: else_steps.iter().map(StepSpec::from_step).collect(),
            },
            Step::UnsupportedSubcommand(c) => StepSpec::UnsupportedSubcommand { command: c.clone() },
            Step::UnsupportedOptions { command, options } => {
                StepSpec::UnsupportedOptions { command: command.clone(), options: options.clone() }
            }
            Step::Refused { message } => StepSpec::Refused { message: message.clone() },
            Step::Capture { commands } => StepSpec::Capture { commands: commands.clone() },
            Step::Export { exported } => StepSpec::Export { exported: exported.clone() },
            Step::Rule {
                needs,
                order_only,
                input,
                side_effect_only,
                stdout_file,
                gives,
                overrides,
                by_pattern,
                if_one_file,
            } => {
                StepSpec::Rule {
                    needs: needs.clone(),
                    order_only: order_only.clone(),
                    input: input.clone(),
                    side_effect_only: *side_effect_only,
                    stdout_file: stdout_file.clone(),
                    gives: gives.clone(),
                    overrides: overrides.clone(),
                    by_pattern: *by_pattern,
                    if_one_file: if_one_file.iter().map(OneFileSpec::from_plan).collect(),
                }
            }
            Step::OwlmakeCli { name, args, environment, not_started_in_dry_run } => {
                let command = match environment.is_empty() {
                    true => CliCommand::Named(name.clone()),
                    false => CliCommand::With { name: name.clone(), environment: environment.clone() },
                };
                let not_started_in_dry_run = *not_started_in_dry_run;
                StepSpec::OwlmakeCli { command, args: args.clone(), not_started_in_dry_run }
            }
        }
    }

    fn from_file_op(op: &FileOp) -> Self {
        match op {
            FileOp::Copy { src, dst, recursive, relative, rsync } => StepSpec::CopyFile {
                src: src.clone(),
                dst: dst.clone(),
                recursive: *recursive,
                relative: *relative,
                rsync: *rsync,
            },
            FileOp::Move { src, dst } => StepSpec::MoveFile { src: src.clone(), dst: dst.clone() },
            FileOp::Remove { paths, recursive, force } => StepSpec::RemoveFile {
                paths: paths.clone(),
                recursive: *recursive,
                force: *force,
            },
            FileOp::Mkdir { paths, parents } => StepSpec::Mkdir { paths: paths.clone(), parents: *parents },
            FileOp::Touch { paths } => StepSpec::Touch { paths: paths.clone() },
            FileOp::Fetch { url, dst, coding, headers, form, server_time, create_dirs, netrc, limits } => StepSpec::Fetch {
                url: url.clone(),
                dst: dst.clone(),
                coding: *coding,
                headers: headers.clone(),
                form: form.clone(),
                server_time: *server_time,
                create_dirs: *create_dirs,
                netrc: *netrc,
                limits: *limits,
            },
            // Both babelon table ops round-trip through the plan verbatim: the
            // spec mirrors the op field for field.
            FileOp::BabelonMerge {
                inputs,
                output,
                sort_tables,
                drop_unknown_columns,
                update_translations,
            } => StepSpec::BabelonMerge {
                inputs: inputs.clone(),
                output: output.clone(),
                sort_tables: *sort_tables,
                drop_unknown_columns: *drop_unknown_columns,
                update_translations: *update_translations,
            },
            FileOp::BabelonPrepare {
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
            } => StepSpec::BabelonPrepare {
                input: input.clone(),
                oak_adapter: oak_adapter.clone(),
                language_code: language_code.clone(),
                fields: fields.clone(),
                term_list: term_list.clone(),
                output: output.clone(),
                output_source_changed: output_source_changed.clone(),
                output_not_translated: output_not_translated.clone(),
                include_not_translated: *include_not_translated,
                update_translation_status: *update_translation_status,
                sort_tables: *sort_tables,
                drop_unknown_columns: *drop_unknown_columns,
            },
            FileOp::Concat { src, dst, append } => StepSpec::Append {
                src: src.clone(),
                dst: dst.clone(),
                overwrite: !*append,
            },
            FileOp::Sort { input, output, unique, reads_first } => StepSpec::Sort {
                input: input.clone(),
                output: output.clone(),
                unique: *unique,
                reads_first: *reads_first,
            },
            FileOp::Print { message, dst, append, newline } => StepSpec::Print {
                message: message.clone(),
                dst: dst.clone(),
                append: *append,
                no_newline: !*newline,
            },
        }
    }

    fn from_op(op: &Op) -> Self {
        match op {
            Op::Merge {
                inputs,
                inputs_matching,
                collapse_import_closure,
                include_annotations,
                annotate_defined_by,
                annotate_derived_from,
                catalog,
            } => StepSpec::Merge {
                inputs: inputs
                    .iter()
                    .cloned()
                    .map(MergeInput::Named)
                    .chain(inputs_matching.iter().cloned().map(|matching| MergeInput::Matching { matching }))
                    .collect(),
                collapse_import_closure: *collapse_import_closure,
                include_annotations: *include_annotations,
                annotate_defined_by: *annotate_defined_by,
                annotate_derived_from: *annotate_derived_from,
                catalog: catalog.clone(),
            },
            Op::Unmerge { second_input, matching, catalog } => {
                let matching = matching.clone().map(|matching| MergeInput::Matching { matching });
                StepSpec::Unmerge {
                    second_input: second_input.clone().map(MergeInput::Named).or(matching),
                    catalog: catalog.clone(),
                }
            }
            Op::Reason {
                reasoner,
                equivalent_classes_allowed,
                exclude_tautologies,
                annotate_inferred_axioms,
                allow_incoherent,
                exclude_external_entities,
                exclude_owl_thing,
                remove_redundant_subclass_axioms,
                create_new_ontology,
                create_new_ontology_with_annotations,
                exclude_duplicate_axioms,
                include_indirect,
                dump_unsatisfiable,
                axiom_generators,
                properties,
            } => StepSpec::Reason {
                reasoner: match (include_indirect, dump_unsatisfiable) {
                    (None, None) => reasoner.clone().map(ReasonerChoice::Named),
                    (include_indirect, dump_unsatisfiable) => Some(ReasonerChoice::With {
                        name: reasoner.clone(),
                        include_indirect: *include_indirect,
                        dump_unsatisfiable: dump_unsatisfiable.clone(),
                    }),
                },
                equivalent_classes_allowed: equivalent_classes_allowed.clone(),
                exclude_tautologies: exclude_tautologies.clone(),
                annotate_inferred_axioms: *annotate_inferred_axioms,
                allow_incoherent: *allow_incoherent,
                exclude_external_entities: *exclude_external_entities,
                exclude_owl_thing: *exclude_owl_thing,
                remove_redundant_subclass_axioms: *remove_redundant_subclass_axioms,
                create_new_ontology: *create_new_ontology,
                create_new_ontology_with_annotations: *create_new_ontology_with_annotations,
                exclude_duplicate_axioms: *exclude_duplicate_axioms,
                axiom_generators: axiom_generators.clone(),
                properties: properties.clone(),
            },
            Op::Relax { include_subclass_of } => {
                StepSpec::Relax { include_subclass_of: *include_subclass_of }
            }
            Op::Reduce { reasoner, include_subproperties, preserve_annotated_axioms, named_classes_only } => {
                StepSpec::Reduce {
                    reasoner: reasoner.clone(),
                    include_subproperties: *include_subproperties,
                    preserve_annotated_axioms: *preserve_annotated_axioms,
                    named_classes_only: *named_classes_only,
                }
            }
            Op::Materialize { reasoner, create_new_ontology, properties, term_files } => StepSpec::Materialize {
                reasoner: reasoner.clone(),
                create_new_ontology: *create_new_ontology,
                properties: properties.clone(),
                term_files: term_files.clone(),
            },
            Op::Remove(s) => {
                let s = s.clone();
                StepSpec::Remove {
                    terms: s.terms,
                    term_files: s.term_files,
                    include_terms: s.include_terms,
                    include_term_files: s.include_term_files,
                    exclude_terms: s.exclude_terms,
                    exclude_term_files: s.exclude_term_files,
                    selects: s.selects,
                    axioms: s.axioms,
                    base_iri: s.base_iri,
                    trim: s.trim.clone(),
                    signature: s.signature.clone(),
                    preserve_structure: s.preserve_structure.clone(),
                    allow_punning: s.allow_punning.clone(),
                    drop_axiom_annotations: s.drop_axiom_annotations,
                }
            }
            Op::Filter(s) => {
                let s = s.clone();
                StepSpec::Filter {
                    terms: s.terms,
                    term_files: s.term_files,
                    include_terms: s.include_terms,
                    include_term_files: s.include_term_files,
                    exclude_terms: s.exclude_terms,
                    exclude_term_files: s.exclude_term_files,
                    selects: s.selects,
                    axioms: s.axioms,
                    base_iri: s.base_iri,
                    trim: s.trim.clone(),
                    signature: s.signature.clone(),
                    preserve_structure: s.preserve_structure.clone(),
                    allow_punning: s.allow_punning.clone(),
                    drop_axiom_annotations: s.drop_axiom_annotations,
                    ontology_iri: s.ontology_iri,
                }
            }
            Op::Annotate(s) => StepSpec::Annotate {
                ontology_iri: s.ontology_iri.clone(),
                version_iri: s.version_iri.clone(),
                annotations: s.annotations.iter().map(AnnotationSpec::from_pair).collect(),
                link_annotations: s.link_annotations.iter().map(AnnotationSpec::from_pair).collect(),
                language_annotations: s
                    .language_annotations
                    .iter()
                    .map(|(property, value, lang)| LanguageAnnotationSpec {
                        property: property.clone(),
                        value: value.clone(),
                        lang: lang.clone(),
                    })
                    .collect(),
                typed_annotations: s
                    .typed_annotations
                    .iter()
                    .map(|(property, value, datatype)| TypedAnnotationSpec {
                        property: property.clone(),
                        value: value.clone(),
                        datatype: datatype.clone(),
                    })
                    .collect(),
                axiom_annotations: s.axiom_annotations.clone(),
                annotation_files: s.annotation_files.clone(),
                remove_annotations: s.remove_annotations,
                interpolate: s.interpolate,
                annotate_defined_by: s.annotate_defined_by,
                annotate_derived_from: s.annotate_derived_from,
            },
            Op::Convert { format, clean_obo, output, check } => StepSpec::Convert {
                format: format.clone(),
                clean_obo: clean_obo.clone(),
                output: output.clone(),
                check: *check,
            },
            Op::Template { templates, external_template, merge, collapse_import_closure, ancestors, force, errors } => StepSpec::Template {
                templates: templates.clone(),
                external_template: external_template.clone(),
                merge: *merge,
                collapse_import_closure: *collapse_import_closure,
                ancestors: *ancestors,
                force: *force,
                errors: errors.clone(),
            },
            Op::Rename { mappings, mapping, prefix_mappings, allow_missing, allow_duplicates } => StepSpec::Rename {
                mappings: mappings.clone(),
                mapping: mapping.iter().map(|(old, new)| RenameSpec { old: old.clone(), new: new.clone() }).collect(),
                prefix_mappings: prefix_mappings.clone(),
                allow_missing: *allow_missing,
                allow_duplicates: *allow_duplicates,
            },
            Op::Write { path } => StepSpec::Write { output: path.clone() },
            Op::Extract {
                method, terms, term_files, copy_ontology_annotations, individuals,
                branch_from_terms, branch_from_term_files, lower_terms, lower_term_files,
                upper_terms, upper_term_files, intermediates, force, exclude_imports, annotate_with_source,
                sources, output_iri,
            } => {
                let method = match *exclude_imports || *annotate_with_source || sources.is_some() {
                    true => ExtractMethod::With {
                        name: method.clone(),
                        exclude_imports: *exclude_imports,
                        annotate_with_source: *annotate_with_source,
                        sources: sources.clone(),
                    },
                    false => ExtractMethod::Named(method.clone()),
                };
                StepSpec::Extract {
                    method,
                    terms: terms.clone(),
                    term_files: term_files.clone(),
                    copy_ontology_annotations: *copy_ontology_annotations,
                    individuals: individuals.clone(),
                    branch_from_terms: branch_from_terms.clone(),
                    branch_from_term_files: branch_from_term_files.clone(),
                    lower_terms: lower_terms.clone(),
                    lower_term_files: lower_term_files.clone(),
                    upper_terms: upper_terms.clone(),
                    upper_term_files: upper_term_files.clone(),
                    intermediates: intermediates.clone(),
                    force: *force,
                    output_iri: output_iri.clone(),
                }
            }
            Op::Collapse { precious, precious_files, threshold } => StepSpec::Collapse {
                precious: precious.clone(),
                precious_files: precious_files.clone(),
                threshold: threshold.clone(),
            },
            Op::ExtractUphenoRelations { relations, terms, term_files, roots, root_files } => {
                StepSpec::ExtractUphenoRelations {
                    relations: relations.clone(),
                    terms: terms.clone(),
                    term_files: term_files.clone(),
                    roots: roots.clone(),
                    root_files: root_files.clone(),
                }
            }
            Op::Mint {
                temp_id_prefix,
                minted_id_prefix,
                min_id,
                max_id,
                pad_width,
                id_range_name,
                id_ranges,
                minted_from_property,
                keep_deprecated,
            } => StepSpec::Mint {
                temp_id_prefix: temp_id_prefix.clone(),
                minted_id_prefix: minted_id_prefix.clone(),
                min_id: min_id.clone(),
                max_id: max_id.clone(),
                pad_width: pad_width.clone(),
                id_range_name: id_range_name.clone(),
                id_ranges: id_ranges.clone(),
                minted_from_property: minted_from_property.clone(),
                keep_deprecated: *keep_deprecated,
            },
            Op::Prefixes { prefixes, noprefixes, add_prefixes, prefix, add_prefix } => StepSpec::Prefixes {
                prefixes: prefixes.clone(),
                noprefixes: *noprefixes,
                add_prefixes: add_prefixes.clone(),
                prefix: prefix.clone(),
                add_prefix: add_prefix.clone(),
            },
            Op::Normalize { base_iris, merge_axioms, subset_decls, synonym_decls, add_source } => StepSpec::Normalize {
                base_iris: base_iris.clone(),
                merge_axioms: *merge_axioms,
                subset_decls: *subset_decls,
                synonym_decls: *synonym_decls,
                add_source: *add_source,
            },
            Op::Query { updates, selects, constructs, queries, output_dir, format, use_graphs, tdb } => StepSpec::Query {
                updates: updates.clone(),
                selects: selects.iter().map(QueryResult::from_pair).collect(),
                constructs: constructs.iter().map(QueryResult::from_pair).collect(),
                queries: queries.clone(),
                output_dir: output_dir.clone(),
                format: format.clone(),
                use_graphs: *use_graphs,
                tdb: *tdb,
            },
            Op::Repair {
                invalid_references,
                merge_axiom_annotations,
                annotation_properties,
                annotation_properties_file,
                output_iri,
            } => {
                StepSpec::Repair {
                    invalid_references: *invalid_references,
                    merge_axiom_annotations: *merge_axiom_annotations,
                    annotation_properties: annotation_properties.clone(),
                    annotation_properties_file: annotation_properties_file.clone(),
                    output_iri: output_iri.clone(),
                }
            }
            Op::MergeEquivalentSets { iri_priority, label_priority, comment_priority, definition_priority, preserve, reasoner } => {
                StepSpec::MergeEquivalentSets {
                    iri_priority: iri_priority.clone(),
                    label_priority: label_priority.clone(),
                    comment_priority: comment_priority.clone(),
                    definition_priority: definition_priority.clone(),
                    preserve: preserve.clone(),
                    reasoner: reasoner.clone(),
                }
            }
            Op::Babelon { input, output, format } => {
                StepSpec::Babelon {
                    input: input.clone(),
                    output: output.clone(),
                    format: format.clone(),
                }
            }
            Op::Expand {
                expand_terms,
                expand_term_files,
                no_expand_terms,
                no_expand_term_files,
                create_new_ontology,
                annotate_expansion_axioms,
            } => StepSpec::Expand {
                expand_terms: expand_terms.clone(),
                expand_term_files: expand_term_files.clone(),
                no_expand_terms: no_expand_terms.clone(),
                no_expand_term_files: no_expand_term_files.clone(),
                create_new_ontology: *create_new_ontology,
                annotate_expansion_axioms: *annotate_expansion_axioms,
            },
            Op::Subset { subset, queries, terms, term_files, reasoner, ancestors, fill_gaps } => {
                StepSpec::Subset {
                    subset: subset.clone(),
                    queries: queries.clone(),
                    terms: terms.clone(),
                    term_files: term_files.clone(),
                    reasoner: reasoner.clone(),
                    ancestors: *ancestors,
                    fill_gaps: *fill_gaps,
                }
            }
            Op::MergeSpecies {
                batch_file, extended, gca_translate, gca_delete, remove_declarations,
                taxon, suffix, properties, included,
            } => StepSpec::MergeSpecies {
                batch_file: batch_file.clone(),
                extended: *extended,
                gca_translate: *gca_translate,
                gca_delete: *gca_delete,
                remove_declarations: *remove_declarations,
                taxon: taxon.clone(),
                suffix: suffix.clone(),
                properties: properties.clone(),
                included: included.clone(),
            },
            Op::RewriteDef(s) => StepSpec::RewriteDef {
                sub: s.sub,
                dot: s.dot,
                null_definitions: s.null_definitions,
                no_ids: s.no_ids,
                include_obsolete: s.include_obsolete,
                filter_prefix: s.filter_prefix.clone(),
                add_annotation: s.add_annotation.clone(),
                add_annotation_iri: s.add_annotation_iri.clone(),
            },
            Op::SimpleSubset { ont_id } => StepSpec::SimpleSubset { ont_id: ont_id.clone() },
            Op::ExtractOntologySubset { subset, fill_gaps } => {
                StepSpec::ExtractOntologySubset { subset: subset.clone(), fill_gaps: *fill_gaps }
            }
            Op::ExtractMingraph => StepSpec::ExtractMingraph,
            Op::RemoveAxiomAnnotations => StepSpec::RemoveAxiomAnnotations,
            Op::MakeSubsetByProperties { properties } => {
                StepSpec::MakeSubsetByProperties { properties: properties.clone() }
            }
        }
    }

    pub(crate) fn into_step(self) -> Step {
        match self {
            StepSpec::Boundary { input } => {
                let (input, catalog) = match input {
                    Some(InvocationInput::ByCatalog { file, catalog }) => (file, Some(catalog)),
                    Some(InvocationInput::Named(file)) => (Some(file), None),
                    None => (None, None),
                };
                Step::Boundary { input, catalog }
            }
            StepSpec::NextLine => Step::NextLine,
            StepSpec::Merge {
                inputs,
                collapse_import_closure,
                include_annotations,
                annotate_defined_by,
                annotate_derived_from,
                catalog,
            } => Step::Op(Op::Merge {
                inputs: inputs.iter().filter_map(MergeInput::named).collect(),
                inputs_matching: inputs.iter().filter_map(MergeInput::pattern).collect(),
                collapse_import_closure,
                include_annotations,
                annotate_defined_by,
                annotate_derived_from,
                catalog,
            }),
            StepSpec::Unmerge { second_input, catalog } => Step::Op(Op::Unmerge {
                second_input: second_input.as_ref().and_then(MergeInput::named),
                matching: second_input.as_ref().and_then(MergeInput::pattern),
                catalog,
            }),
            StepSpec::Reason {
                reasoner,
                equivalent_classes_allowed,
                exclude_tautologies,
                annotate_inferred_axioms,
                allow_incoherent,
                exclude_external_entities,
                exclude_owl_thing,
                remove_redundant_subclass_axioms,
                create_new_ontology,
                create_new_ontology_with_annotations,
                exclude_duplicate_axioms,
                axiom_generators,
                properties,
            } => {
                let (reasoner, include_indirect, dump_unsatisfiable) = match reasoner {
                    None => (None, None, None),
                    Some(ReasonerChoice::Named(name)) => (Some(name), None, None),
                    Some(ReasonerChoice::With { name, include_indirect, dump_unsatisfiable }) => {
                        (name, include_indirect, dump_unsatisfiable)
                    }
                };
                Step::Op(Op::Reason {
                    reasoner,
                    include_indirect,
                    dump_unsatisfiable,
                    equivalent_classes_allowed,
                    exclude_tautologies,
                    annotate_inferred_axioms,
                    allow_incoherent,
                    exclude_external_entities,
                    exclude_owl_thing,
                    remove_redundant_subclass_axioms,
                    create_new_ontology,
                    create_new_ontology_with_annotations,
                    exclude_duplicate_axioms,
                    axiom_generators,
                    properties,
                })
            }
            StepSpec::Relax { include_subclass_of } => {
                Step::Op(Op::Relax { include_subclass_of })
            }
            StepSpec::Reduce { reasoner, include_subproperties, preserve_annotated_axioms, named_classes_only } => {
                Step::Op(Op::Reduce { reasoner, include_subproperties, preserve_annotated_axioms, named_classes_only })
            }
            StepSpec::Materialize { reasoner, create_new_ontology, properties, term_files } => {
                Step::Op(Op::Materialize { reasoner, create_new_ontology, properties, term_files })
            }
            // remove/filter recompute their partial-ness from the option set.
            StepSpec::Remove {
                terms, term_files, include_terms, include_term_files, exclude_terms, exclude_term_files,
                selects, axioms, base_iri, trim, signature, preserve_structure, allow_punning,
                drop_axiom_annotations,
            } => step::remove_step(SelectionSpec {
                terms, term_files, include_terms, include_term_files, exclude_terms, exclude_term_files,
                selects, axioms, base_iri, trim, signature, preserve_structure, allow_punning,
                drop_axiom_annotations,
                ontology_iri: None,
            }),
            StepSpec::Filter {
                terms, term_files, include_terms, include_term_files, exclude_terms, exclude_term_files,
                selects, axioms, base_iri, trim, signature, preserve_structure, allow_punning,
                drop_axiom_annotations, ontology_iri,
            } => step::filter_step(SelectionSpec {
                terms, term_files, include_terms, include_term_files, exclude_terms, exclude_term_files,
                selects, axioms, base_iri, trim, signature, preserve_structure, allow_punning,
                drop_axiom_annotations, ontology_iri,
            }),
            StepSpec::Annotate {
                ontology_iri,
                version_iri,
                annotations,
                link_annotations,
                language_annotations,
                typed_annotations,
                axiom_annotations,
                annotation_files,
                remove_annotations,
                interpolate,
                annotate_defined_by,
                annotate_derived_from,
            } => Step::Op(Op::Annotate(AnnotateSpec {
                ontology_iri,
                version_iri,
                annotations: annotations.into_iter().map(AnnotationSpec::into_pair).collect(),
                link_annotations: link_annotations.into_iter().map(AnnotationSpec::into_pair).collect(),
                language_annotations: language_annotations
                    .into_iter()
                    .map(|a| (a.property, a.value, a.lang))
                    .collect(),
                typed_annotations: typed_annotations
                    .into_iter()
                    .map(|a| (a.property, a.value, a.datatype))
                    .collect(),
                axiom_annotations,
                annotation_files,
                remove_annotations,
                interpolate,
                annotate_defined_by,
                annotate_derived_from,
            })),
            StepSpec::Convert { format, clean_obo, output, check } => {
                Step::Op(Op::Convert { format, clean_obo, output, check })
            }
            StepSpec::Query { updates, selects, constructs, queries, output_dir, format, use_graphs, tdb } => Step::Op(Op::Query {
                updates,
                selects: selects.into_iter().map(QueryResult::into_pair).collect(),
                constructs: constructs.into_iter().map(QueryResult::into_pair).collect(),
                queries,
                output_dir,
                format,
                use_graphs,
                tdb,
            }),
            StepSpec::Collapse { precious, precious_files, threshold } => {
                Step::Op(Op::Collapse { precious, precious_files, threshold })
            }
            StepSpec::ExtractUphenoRelations { relations, terms, term_files, roots, root_files } => {
                Step::Op(Op::ExtractUphenoRelations {
                    relations,
                    terms,
                    term_files,
                    roots,
                    root_files,
                })
            }
            StepSpec::Mint {
                temp_id_prefix,
                minted_id_prefix,
                min_id,
                max_id,
                pad_width,
                id_range_name,
                id_ranges,
                minted_from_property,
                keep_deprecated,
            } => Step::Op(Op::Mint {
                temp_id_prefix,
                minted_id_prefix,
                min_id,
                max_id,
                pad_width,
                id_range_name,
                id_ranges,
                minted_from_property,
                keep_deprecated,
            }),
            StepSpec::Prefixes { prefixes, noprefixes, add_prefixes, prefix, add_prefix } => {
                Step::Op(Op::Prefixes { prefixes, noprefixes, add_prefixes, prefix, add_prefix })
            }
            StepSpec::Normalize { base_iris, merge_axioms, subset_decls, synonym_decls, add_source } => {
                Step::Op(Op::Normalize { base_iris, merge_axioms, subset_decls, synonym_decls, add_source })
            }
            StepSpec::Template { templates, external_template, merge, collapse_import_closure, ancestors, force, errors } => {
                Step::Op(Op::Template { templates, external_template, merge, collapse_import_closure, ancestors, force, errors })
            }
            StepSpec::Rename { mappings, mapping, prefix_mappings, allow_missing, allow_duplicates } => {
                Step::Op(Op::Rename {
                    mappings,
                    mapping: mapping.into_iter().map(|m| (m.old, m.new)).collect(),
                    prefix_mappings,
                    allow_missing,
                    allow_duplicates,
                })
            }
            StepSpec::Write { output } => Step::Op(Op::Write { path: output }),
            StepSpec::Extract {
                method, terms, term_files, copy_ontology_annotations, individuals,
                branch_from_terms, branch_from_term_files, lower_terms, lower_term_files,
                upper_terms, upper_term_files, intermediates, force, output_iri,
            } => {
                let (method, exclude_imports, annotate_with_source, sources) = match method {
                    ExtractMethod::Named(name) => (name, false, false, None),
                    ExtractMethod::With { name, exclude_imports, annotate_with_source, sources } => {
                        (name, exclude_imports, annotate_with_source, sources)
                    }
                };
                Step::Op(Op::Extract {
                    method, terms, term_files, copy_ontology_annotations, individuals,
                    branch_from_terms, branch_from_term_files, lower_terms, lower_term_files,
                    upper_terms, upper_term_files, intermediates, force, exclude_imports, annotate_with_source,
                    sources, output_iri,
                })
            }
            StepSpec::Repair {
                invalid_references,
                merge_axiom_annotations,
                annotation_properties,
                annotation_properties_file,
                output_iri,
            } => Step::Op(Op::Repair {
                invalid_references,
                merge_axiom_annotations,
                annotation_properties,
                annotation_properties_file,
                output_iri,
            }),
            StepSpec::Babelon { input, output, format } => Step::Op(Op::Babelon { input, output, format }),
            StepSpec::Expand {
                expand_terms,
                expand_term_files,
                no_expand_terms,
                no_expand_term_files,
                create_new_ontology,
                annotate_expansion_axioms,
            } => Step::Op(Op::Expand {
                expand_terms,
                expand_term_files,
                no_expand_terms,
                no_expand_term_files,
                create_new_ontology,
                annotate_expansion_axioms,
            }),
            StepSpec::Subset { subset, queries, terms, term_files, reasoner, ancestors, fill_gaps } => {
                Step::Op(Op::Subset {
                    subset,
                    queries,
                    terms,
                    term_files,
                    reasoner,
                    ancestors,
                    fill_gaps,
                })
            }
            StepSpec::MergeSpecies {
                batch_file, extended, gca_translate, gca_delete, remove_declarations,
                taxon, suffix, properties, included,
            } => Step::Op(Op::MergeSpecies {
                batch_file, extended, gca_translate, gca_delete, remove_declarations,
                taxon, suffix, properties, included,
            }),
            StepSpec::RewriteDef {
                sub, dot, null_definitions, no_ids, include_obsolete, filter_prefix,
                add_annotation, add_annotation_iri,
            } => Step::Op(Op::RewriteDef(step::RewriteDefSpec {
                sub, dot, null_definitions, no_ids, include_obsolete, filter_prefix,
                add_annotation, add_annotation_iri,
            })),
            StepSpec::SimpleSubset { ont_id } => Step::Op(Op::SimpleSubset { ont_id }),
            StepSpec::ExtractOntologySubset { subset, fill_gaps } => {
                Step::Op(Op::ExtractOntologySubset { subset, fill_gaps })
            }
            StepSpec::ExtractMingraph => Step::Op(Op::ExtractMingraph),
            StepSpec::RemoveAxiomAnnotations => Step::Op(Op::RemoveAxiomAnnotations),
            StepSpec::MakeSubsetByProperties { properties } => {
                Step::Op(Op::MakeSubsetByProperties { properties })
            }
            StepSpec::MergeEquivalentSets { iri_priority, label_priority, comment_priority, definition_priority, preserve, reasoner } => {
                Step::Op(Op::MergeEquivalentSets { iri_priority, label_priority, comment_priority, definition_priority, preserve, reasoner })
            }
            StepSpec::Shell { command, requires, not_started_in_dry_run } => {
                Step::Shell { command, requires, not_started_in_dry_run }
            }
            StepSpec::OrElse { steps, command, requires } => {
                Step::OrElse { steps: steps.into_iter().map(StepSpec::into_step).collect(), command, requires }
            }
            StepSpec::MayFail { steps, marked } => {
                let mut steps: step::Tolerated = steps.into_iter().map(StepSpec::into_step).collect::<Vec<_>>().into();
                steps.marked = marked;
                Step::MayFail(steps)
            }
            StepSpec::Jq { args } => Step::Jq(args),
            StepSpec::Sssom { args } => Step::Sssom(args),
            StepSpec::CopyFile { src, dst, recursive, relative, rsync } => {
                Step::File(FileOp::Copy { src, dst, recursive, relative, rsync })
            }
            StepSpec::MoveFile { src, dst } => Step::File(FileOp::Move { src, dst }),
            StepSpec::RemoveFile { paths, recursive, force } => {
                Step::File(FileOp::Remove { paths, recursive, force })
            }
            StepSpec::Mkdir { paths, parents } => Step::File(FileOp::Mkdir { paths, parents }),
            StepSpec::Touch { paths } => Step::File(FileOp::Touch { paths }),
            StepSpec::Fetch { url, dst, coding, headers, form, server_time, create_dirs, netrc, limits } => {
                Step::File(FileOp::Fetch { url, dst, coding, headers, form, server_time, create_dirs, netrc, limits })
            }
            StepSpec::BabelonMerge {
                inputs,
                output,
                sort_tables,
                drop_unknown_columns,
                update_translations,
            } => Step::File(FileOp::BabelonMerge {
                inputs,
                output,
                sort_tables,
                drop_unknown_columns,
                update_translations,
            }),
            StepSpec::BabelonPrepare {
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
            } => Step::File(FileOp::BabelonPrepare {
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
            }),
            StepSpec::Append { src, dst, overwrite } => {
                Step::File(FileOp::Concat { src, dst, append: !overwrite })
            }
            StepSpec::Sort { input, output, unique, reads_first } => {
                Step::File(FileOp::Sort { input, output, unique, reads_first })
            }
            StepSpec::Print { message, dst, append, no_newline } => {
                Step::File(FileOp::Print { message, dst, append, newline: !no_newline })
            }

            StepSpec::Branch { r#if, then_steps, else_steps } => Step::Branch {
                condition: r#if.into_condition(),
                then_steps: then_steps.into_iter().map(StepSpec::into_step).collect(),
                else_steps: else_steps.into_iter().map(StepSpec::into_step).collect(),
            },
            StepSpec::UnsupportedSubcommand { command } => Step::UnsupportedSubcommand(command),
            StepSpec::UnsupportedOptions { command, options } => Step::UnsupportedOptions { command, options },
            StepSpec::Refused { message } => Step::Refused { message },
            StepSpec::Capture { commands } => Step::Capture { commands },
            StepSpec::Export { exported } => Step::Export { exported },
            StepSpec::Rule {
                needs,
                order_only,
                input,
                side_effect_only,
                stdout_file,
                gives,
                overrides,
                by_pattern,
                if_one_file,
            } => Step::Rule {
                needs,
                order_only,
                input,
                side_effect_only,
                stdout_file,
                gives,
                overrides,
                by_pattern,
                if_one_file: if_one_file.into_iter().map(OneFileSpec::into_plan).collect(),
            },
            StepSpec::OwlmakeCli { command, args, not_started_in_dry_run } => {
                let (name, environment) = match command {
                    CliCommand::Named(name) => (name, Vec::new()),
                    CliCommand::With { name, environment } => (name, environment),
                };
                Step::OwlmakeCli { name, args, environment, not_started_in_dry_run }
            }
        }
    }
}

impl AnnotationSpec {
    fn from_pair((property, value): &(String, String)) -> Self {
        AnnotationSpec { property: property.clone(), value: value.clone() }
    }
    fn into_pair(self) -> (String, String) {
        (self.property, self.value)
    }
}

// --- Schema, validation, and file I/O -----------------------------------------

/// The JSON Schema for a plan file, derived from [`OwlmakeSpec`].
///
/// A file states a pattern where a build is given each file there is of one
/// ([`crate::plan::listing`]): an element of any list may be `each:` a pattern
/// with `as:` what is made for one name, and any text `each:` a pattern with
/// `first: true` and `as:` the text made from the first of its names. The
/// schema says so at every list and every text.
///
/// A file also states once what it makes for each of several names of its own
/// ([`crate::plan::names`]): an element of any list may be `each:` the names
/// with `as:` the element made for one.
///
/// The steps of a recipe of several lines are a list for each, and a step that is no more
/// than a command line a shell runs is that line ([`written`]).
pub fn schema_value() -> serde_json::Value {
    let root = schemars::schema_for!(OwlmakeSpec);
    let mut schema = serde_json::to_value(root).expect("owlmake schema serializes");
    states_each(&mut schema);
    let pattern = |of: &str| {
        serde_json::json!({
            "description": format!("A path from this file whose last part may hold `*`, `?` and `[…]`: {of}."),
            "type": "string"
        })
    };
    let left_out = serde_json::json!({
        "excluding": {
            "description": "Texts a name must not hold; a `.` stands for any one character.",
            "type": "array",
            "items": { "type": "string" }
        },
        "except": {
            "description": "Names left out as they are written.",
            "type": "array",
            "items": { "type": "string" }
        },
        "matching": {
            "description": "Where there are any, the names that are one of these as they are written, and no others. \
                            One that holds a `*` takes each name that has any text there.",
            "type": "array",
            "items": { "type": "string" }
        },
        "repeated": {
            "description": "A name that a run gives a parameter twice is there twice.",
            "type": "boolean"
        },
        "required": {
            "description": "The pattern is a prerequisite as a rule writes it: it names folders as well as files, \
                            and where it names nothing it stands for itself, a file that is not there.",
            "type": "boolean"
        },
        "only": {
            "description": "One of the names alone, once the ones left out are: the first of them, or the last.",
            "enum": ["first", "last"]
        }
    });
    let made = "`{each:path}` is the name, `{each:file}` its last part, `{each:stem}` its last part without \
                the extension the pattern ends in, `{each:match}` what the pattern's `*` stands for in it";
    let mut each = serde_json::json!({
        "description": "What is made for each file a pattern names when the plan is resolved, in the order of the names.",
        "type": "object",
        "required": ["each", "as"],
        "additionalProperties": false,
        "properties": {
            "each": pattern("the files the element is repeated for"),
            "as": { "description": format!("The element made for one name, or a list of them: {made}.") }
        }
    });
    let mut first = serde_json::json!({
        "description": "A text made from the first of the files a pattern names when the plan is resolved.",
        "type": "object",
        "required": ["each", "first", "as"],
        "additionalProperties": false,
        "properties": {
            "each": pattern("the files the first is taken of"),
            "first": { "const": true },
            "as": { "description": format!("The text: {made}."), "type": "string" }
        }
    });
    for definition in [&mut each, &mut first] {
        let properties = definition["properties"].as_object_mut().expect("an object");
        properties.extend(left_out.as_object().expect("an object").clone());
    }
    let each_name = serde_json::json!({
        "description": "What is made for each of the names, in their order.",
        "type": "object",
        "required": ["each", "as"],
        "additionalProperties": false,
        "properties": {
            "each": {
                "description": "The names the element is repeated for.",
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1
            },
            "as": {
                "description": format!(
                    "The element made for one name: `{}` is the name, and `{}` the name in capitals.",
                    crate::plan::names::NAME,
                    crate::plan::names::IN_CAPITALS
                )
            }
        }
    });
    let definitions = schema
        .as_object_mut()
        .expect("the schema is an object")
        .entry("definitions")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .expect("definitions are an object");
    definitions.insert(EACH_OF.to_string(), each);
    definitions.insert(FIRST_OF.to_string(), first);
    definitions.insert(EACH_NAME.to_string(), each_name);
    let line = serde_json::json!({
        "description": "The steps of one line of a recipe, where it has several. A run given `-i` leaves the \
                        rest of a line that fails undone and goes on with the next; any other stops there.",
        "type": "array",
        "items": { "anyOf": [
            { "$ref": "#/definitions/StepSpec" },
            { "$ref": format!("#/definitions/{EACH_OF}") },
            { "$ref": format!("#/definitions/{EACH_NAME}") },
            { "$ref": format!("#/definitions/{COMMAND}") }
        ] }
    });
    definitions.insert(LINE.to_string(), line);
    let command = serde_json::json!({
        "description": "A command line a shell runs: the step `{op: shell, command: …}` that says nothing else.",
        "type": "string"
    });
    definitions.insert(COMMAND.to_string(), command);
    schema
}

/// The schema's names for what a file states of a pattern's files: an element
/// for each, and a text from the first.
const EACH_OF: &str = "EachOf";
const FIRST_OF: &str = "FirstOf";
/// The schema's name for an element stated once for several names.
const EACH_NAME: &str = "EachName";
/// The schema's name for a line of a recipe.
const LINE: &str = "Line";
/// The schema's name for a step that is a command line.
const COMMAND: &str = "CommandLine";

/// Let every list of `schema` hold an [`EACH_OF`] or an [`EACH_NAME`] among its
/// elements, every list of steps a [`LINE`] and a [`COMMAND`], and every text be a
/// [`FIRST_OF`]. What a recipe lists as it runs states its patterns in words of its own,
/// and is left as it is.
fn states_each(schema: &mut serde_json::Value) {
    use serde_json::{json, Value};
    let Some(node) = schema.as_object_mut() else { return };
    for key in ["properties", "definitions"] {
        if let Some(Value::Object(named)) = node.get_mut(key) {
            for (name, inner) in named.iter_mut() {
                if key == "definitions" && ["Capture", "CaptureWord", "Choice"].contains(&name.as_str()) {
                    continue;
                }
                states_each(inner);
            }
        }
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(alternatives)) = node.get_mut(key) {
            alternatives.iter_mut().for_each(states_each);
        }
    }
    for key in ["items", "additionalProperties"] {
        if let Some(inner) = node.get_mut(key) {
            states_each(inner);
        }
    }
    let of_type = |node: &serde_json::Map<String, Value>, name: &str| match node.get("type") {
        Some(Value::String(t)) => t == name,
        Some(Value::Array(types)) => types.iter().any(|t| t == name),
        _ => false,
    };
    if of_type(node, "array") {
        if let Some(items) = node.get_mut("items") {
            let element = items.take();
            let is_step = element["$ref"] == "#/definitions/StepSpec";
            let mut forms = vec![
                element,
                json!({ "$ref": format!("#/definitions/{EACH_OF}") }),
                json!({ "$ref": format!("#/definitions/{EACH_NAME}") }),
            ];
            if is_step {
                forms.push(json!({ "$ref": format!("#/definitions/{LINE}") }));
                forms.push(json!({ "$ref": format!("#/definitions/{COMMAND}") }));
            }
            *items = json!({ "anyOf": forms });
        }
    }
    if of_type(node, "string") && !node.contains_key("enum") && !node.contains_key("const") {
        let text = node.remove("type").expect("a type");
        node.insert("anyOf".into(), json!([{ "type": text }, { "$ref": format!("#/definitions/{FIRST_OF}") }]));
    }
}

/// Leave out of `options`, those an ODK configuration states of the standard build, each
/// key inside one that is no part of it. Returns their names, with the options they stand in.
pub fn leave_out_unknown_keys(options: &mut serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    let mut document = serde_json::Value::Object(std::mem::take(options));
    let left_out = keys::leave_out_unknown(&schema_value(), &mut document);
    if let serde_json::Value::Object(kept) = document {
        *options = kept;
    }
    left_out
}

/// A stable digest of the emitted plan schema, so a change to `OwlmakeSpec` or
/// `StepSpec` cannot slip past the format-floor decision (see
/// `PLAN_FORMAT_MIN_VERSION`). FNV-1a — not cryptographic, and it does not need
/// to be: it only has to change when the schema does.
pub fn schema_digest() -> String {
    let text = schema_pretty();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// The derived JSON Schema, pretty-printed for writing to disk.
pub fn schema_pretty() -> String {
    serde_json::to_string_pretty(&schema_value()).expect("owlmake schema serializes")
}

// ---------------------------------------------------------------------------
// Paths: from the directory the build runs in, each spelled one way
// ---------------------------------------------------------------------------
//
// The plan file lives at the repository ROOT, and the build runs in the ONTOLOGY
// directory (`src/ontology`, where the repo has one). Every path of the file is from
// the directory the build runs in, whatever holds it: a target, a step's field and a
// command line name `imports/seed.txt` alike, and none has to be translated to be
// compared with another.

/// The directory a plan at `plan_path` is in, and the one its build runs in —
/// `src/ontology` where the repo has one, the plan's own directory otherwise. The build of
/// a plan that a make names by a file runs where that plan stands.
pub(crate) fn exec_dir(plan_path: &Path) -> (PathBuf, PathBuf) {
    let file_dir = plan_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let nested = file_dir.join("src/ontology");
    let exec = if !is_of_a_named_build(plan_path) && nested.is_dir() { nested } else { file_dir.clone() };
    (file_dir, exec)
}

/// The directory the build of a plan file in `dir` runs in.
pub(crate) fn build_dir_of(dir: &Path) -> PathBuf {
    exec_dir(&dir.join(PLAN_FILE)).1
}

/// The plan file, in `root`, of the build that a make names by `build_files`, or of the one
/// that a make runs when it names none, as a path of the directory that build runs in.
pub(crate) fn plan_file_of(root: &Path, build_files: &[PathBuf]) -> String {
    let path = root.join(PlanFormat::Yaml.file_name_for(build_files));
    relative_to(&path, &exec_dir(&path).1).to_string_lossy().into_owned()
}

/// Resolve `.`/`..` lexically (no filesystem, no symlink semantics), so a path
/// can be spelled without existing yet.
pub(crate) fn normalize(p: &Path) -> PathBuf {
    let mut out: Vec<std::ffi::OsString> = Vec::new();
    for c in p.components() {
        use std::path::Component::*;
        match c {
            CurDir => {}
            ParentDir => match out.last().map(|s| s.as_os_str()) {
                Some(last) if last != ".." => {
                    out.pop();
                }
                _ => out.push("..".into()),
            },
            other => out.push(other.as_os_str().to_os_string()),
        }
    }
    out.iter().collect()
}

/// `path` expressed relative to `base`, using `..` to climb where needed.
pub(crate) fn relative_to(path: &Path, base: &Path) -> PathBuf {
    let (p, b) = (normalize(path), normalize(base));
    let mut pc: Vec<_> = p.components().collect();
    let mut bc: Vec<_> = b.components().collect();
    let shared = pc.iter().zip(bc.iter()).take_while(|(a, b)| a == b).count();
    pc.drain(..shared);
    bc.drain(..shared);
    let mut out = PathBuf::new();
    for _ in &bc {
        out.push("..");
    }
    for c in &pc {
        out.push(c.as_os_str());
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// Known file suffixes, so a bare filename (`efo-edit.owl`, `catalog-v001.xml`)
/// is recognised as a path even without a `/`.
const PATH_SUFFIXES: [&str; 21] = [
    ".owl", ".obo", ".ofn", ".omn", ".ttl", ".json", ".jsonld", ".tsv", ".csv", ".txt", ".sparql",
    ".yaml", ".yml", ".xml", ".jar", ".py", ".pl", ".sh",
    // The SQLite database uPheno builds from `upheno.owl` and reads back to
    // match labels, and the two compressed forms a repo publishes it in.
    ".db", ".gz", ".ru",
];

/// Whether a token could name a file. Deliberately conservative: an IRI, a CURIE
/// (`rdfs:comment`, `NCBITaxon:9606`), a flag and a bare word are all rejected, so
/// only a token with a directory separator or a known suffix is even considered.
fn could_be_path(tok: &str) -> bool {
    !tok.is_empty()
        && !tok.starts_with('-')
        && !tok.contains(':')
        && !tok.contains('*')
        && tok != crate::plan::CATALOG_BESIDE_EACH
        && (tok.contains('/') || tok.contains(HELD_FILE) || PATH_SUFFIXES.iter().any(|s| tok.ends_with(s)))
}

/// A token made only of `.` and `..` components — `.`, `..`, `../..` (EFO's
/// `RELEASEDIR`). It cannot be anything but a directory, and it is the one path
/// shape `could_be_path` rejects: no separator in `.`, no suffix in either.
fn is_dot_path(tok: &str) -> bool {
    !tok.is_empty() && tok.split('/').all(|c| c == "." || c == "..")
}

/// The one spelling of `tok`, a path from `dir`, where it is one.
///
/// This is total and purely lexical. Probing the filesystem here would make a plan's
/// own bytes depend on which directories happen to be there: EFO's `.gitignore` lists
/// `build`, `mirror` and `tmp`, so a tree has them after a build and a fresh clone,
/// the case owlmake exists for, does not.
fn path_spelled(tok: &str, dir: &Path) -> Option<String> {
    if !could_be_path(tok) && !is_dot_path(tok) {
        return None;
    }
    // An ABSOLUTE path names a machine location, not a repo file — the reference
    // image's `/tools/obo.epm.json` is the case. Expressed from the build directory it
    // would encode where the repo happens to sit, so the same tree at two paths would
    // carry two different plans.
    if tok.starts_with('/') {
        return None;
    }
    // A path keeps the trailing `/` that says it is a directory; and one that no
    // longer LOOKS like a path — `imports/../tmp` becoming `tmp` — is written
    // `./tmp`, so that it is still told from a bare word, the name of a target.
    let mut out = relative_to(&normalize(&dir.join(tok)), dir).to_string_lossy().into_owned();
    if tok.ends_with('/') && !out.ends_with('/') {
        out.push('/');
    }
    if !could_be_path(&out) && !is_dot_path(&out) {
        out.insert_str(0, "./");
    }
    Some(out)
}

/// Split a command line into shell words: whitespace separates, but a `'…'` or
/// `"…"` region is one word however much whitespace it contains. Quotes are kept
/// on the word (the caller trims them, and needs them to reconstruct the match),
/// and an unterminated quote runs to the end of the line rather than being
/// dropped.
fn shell_words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let c = bytes[i];
            match quote {
                // What a backslash quotes ends no word.
                None | Some(b'"') if c == b'\\' => i += 1,
                Some(q) => {
                    if c == q {
                        quote = None;
                    }
                }
                None if c == b'\'' || c == b'"' => quote = Some(c),
                None if c.is_ascii_whitespace() => break,
                None => {}
            }
            i += 1;
        }
        out.push(&s[start..i.min(bytes.len())]);
    }
    out
}

/// Spell every path-like token in `s` one way, leaving the rest of the string byte for
/// byte intact: a declared value may name several paths, as a recorded
/// variable's list does. Tokens are located by splitting on whitespace — a quoted
/// region is one word however much whitespace is inside it — and stripping the
/// punctuation a shell puts around a filename.
///
/// Substitution is ONE left-to-right pass, taking the longest token that starts
/// at each position and skipping past what it wrote, and a match must sit on a
/// token boundary. A sequence of `String::replace` calls cannot do this even
/// ordered longest-first: that stops a token being rewritten before a longer one
/// containing it, but not inside the REPLACEMENT the longer one just produced.
fn paths_spelled(s: &str, dir: &Path) -> String {
    const EDGE: [char; 10] = ['\'', '"', '(', ')', ';', ',', '<', '>', '|', '`'];
    let mut subs: Vec<(String, String)> = Vec::new();
    for raw in shell_words(s) {
        let tok = raw.trim_matches(|c| EDGE.contains(&c));
        if tok.is_empty() || subs.iter().any(|(t, _)| t == tok) {
            continue;
        }
        if let Some(new) = path_spelled(tok, dir) {
            if new != tok {
                subs.push((tok.to_string(), new));
            }
        }
    }
    if subs.is_empty() {
        return s.to_string();
    }
    subs.sort_by_key(|(t, _)| std::cmp::Reverse(t.len()));
    let boundary = |c: char| c.is_whitespace() || EDGE.contains(&c);
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < s.len() {
        let rest = &s[i..];
        let before_ok = i == 0 || s[..i].chars().next_back().is_some_and(boundary);
        let hit = before_ok
            .then(|| {
                subs.iter().find(|(old, _)| {
                    rest.starts_with(old.as_str())
                        && rest[old.len()..].chars().next().is_none_or(boundary)
                })
            })
            .flatten();
        match hit {
            Some((old, new)) => {
                out.push_str(new);
                i += old.len();
            }
            None => {
                let c = rest.chars().next().expect("rest is non-empty");
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    out
}

/// Keys whose value is arbitrary text a human wrote rather than a path the schema
/// declares: a shell line, a `Print` message, a tool's argument vector. A path
/// inside such text can only be guessed at, so the text is written as it runs,
/// exactly as the step executes it. Everything else in the plan is a declared path
/// field and is spelled one way on shape alone.
///
/// `requires` is here with them: it lists command words of that text, each as
/// the command spells it, and the spelling says what kind of word it is —
/// `./check.sh` is a script of the directory the step runs in, `check.sh` a
/// program found on the search path. So is `words`, the words a recipe lists
/// as it runs: a pattern among them is listed from the directory the recipe
/// runs in, and its names are words of that command line. So is what a recipe gives
/// and takes (`recipe_variables`), and what one of a target's several rules gives those
/// after it (`gives`, `overrides`): it is text of the lines that read it.
///
/// `variables` is deliberately NOT here. A recorded variable's value is a path or
/// a list of them (`SRC`, `ROBOT`, `MIRRORDIR`, `VQUERIES`) — that is why it is
/// recorded at all — so it is spelled as every other declared path is.
fn is_free_text_key(key: &str) -> bool {
    matches!(
        key,
        "command" | "message" | "args" | "requires" | "words" | "recipe_variables" | "gives" | "overrides"
    )
}

/// Keys whose value is a LITERAL — an annotation's text, which may contain a `/`
/// or end in something that looks like a file suffix and is neither. A request
/// header (`Accept: text/turtle`) is one too, and so is a name: a form field's,
/// a pattern's, a refresh group's; and the values a branch is selected by,
/// which a command line gives in the configuration's own words.
fn is_literal_key(key: &str) -> bool {
    matches!(
        key,
        "value"
            | "assigned"
            | "exported"
            | "name"
            | "excluding"
            | "headers"
            | "annotations"
            | "language_annotations"
            | "typed_annotations"
            | "axiom_annotations"
            | "add_annotation"
            | "add_annotation_iri"
            | "drop_axiom_annotations"
            | "stem_values"
    )
}

/// Walk a serialized plan and spell every path it declares one way.
///
/// The walk is key-aware because the plan holds three different kinds of string
/// — a declared path, free text, a literal — and they cannot be told apart by
/// looking at one; only a declared path is touched. Defaulting an unrecognised
/// key to the path treatment is deliberate: a path field added later is spelled
/// without anyone remembering to list it, which is the direction the mistake
/// should fall.
fn spell_paths(value: &mut serde_json::Value, dir: &Path) {
    use crate::plan::listing::{FILE, MATCH, STEM};
    match value {
        serde_json::Value::String(s) => {
            use crate::plan::stem_values::{held, reference, spelled_values};
            // The last part of a listed name stands in a path as a name does, and so do
            // what its pattern stands for in it and what a pattern target computes from
            // its name.
            let text = held(&s.replace(FILE, HELD_FILE).replace(STEM, HELD_STEM).replace(MATCH, HELD_MATCH));
            let spelled =
                paths_spelled(&text, dir).replace(HELD_FILE, FILE).replace(HELD_STEM, STEM).replace(HELD_MATCH, MATCH);
            *s = spelled_values(&spelled, &reference);
        }
        serde_json::Value::Array(a) => {
            for v in a {
                spell_paths(v, dir);
            }
        }
        serde_json::Value::Object(o) => {
            // What is made for each file a pattern names: the pattern, and a
            // name it leaves out, are paths whatever characters they hold. So
            // is a pattern a step reads the files of when it runs.
            let states_each = o.contains_key("each") && o.contains_key("as");
            // A name left out of the words of a file is no path.
            let made_of_words = o.get("each").and_then(|each| each.as_str()).is_some_and(|each| crate::plan::Each::of(each, &[]).is_a_list_of_words());
            for (k, v) in o.iter_mut() {
                if states_each && made_of_words && matches!(k.as_str(), "except" | "matching") {
                } else if states_each && matches!(k.as_str(), "each" | "except" | "matching") {
                    match v {
                        serde_json::Value::String(pattern) => *pattern = pattern_spelled(pattern, dir),
                        serde_json::Value::Array(names) => {
                            for name in names.iter_mut() {
                                if let serde_json::Value::String(name) = name {
                                    *name = pattern_spelled(name, dir);
                                }
                            }
                        }
                        _ => {}
                    }
                } else if let ("matching", serde_json::Value::String(pattern)) = (k.as_str(), &mut *v) {
                    *pattern = pattern_spelled(pattern, dir);
                } else if !is_free_text_key(k) && !is_literal_key(k) {
                    spell_paths(v, dir);
                }
            }
        }
        _ => {}
    }
}

/// What stands for the words `{each:file}`, `{each:stem}` and `{each:match}` while the path
/// that holds them is spelled: one character each, part of no path, so that
/// the path is read as a path. A path with the first in it names a file
/// ([`could_be_path`]).
const HELD_FILE: &str = "\u{E010}";
const HELD_STEM: &str = "\u{E011}";
const HELD_MATCH: &str = "\u{E012}";

/// The one spelling of a pattern, or of a name a pattern leaves out: the directory it is
/// written in is a path, and its last part is kept as it is written. The names a run
/// gives (`{param:TSV}`) are spelled as it gives them.
fn pattern_spelled(pattern: &str, dir: &Path) -> String {
    let each = crate::plan::Each::of(pattern, &[]);
    if let Some(file) = each.words_of() {
        return crate::plan::Each::of_words(&pattern_spelled(file, dir)).pattern;
    }
    if pattern.starts_with('/') || each.parameter().is_some() {
        return pattern.to_string();
    }
    let (within, last) = match pattern.rfind('/') {
        Some(i) => (&pattern[..i], &pattern[i + 1..]),
        None => ("", pattern),
    };
    let folder = relative_to(&normalize(&dir.join(within)), dir).to_string_lossy().into_owned();
    if folder.is_empty() || folder == "." {
        last.to_string()
    } else {
        format!("{folder}/{last}")
    }
}

/// `plan` with every path it declares spelled the one way a plan spells a
/// path: from the directory the build runs in, with no `.` step and no step
/// into a directory and straight back out of it — `./mondo.owl` is
/// `mondo.owl`, `imports/../mondo.owl` is `mondo.owl`, `../patterns` stays.
///
/// It is the spelling a path has once it has been read from a file, so a plan
/// resolved from a build configuration and the plan resolved from the file written
/// from it name every path alike.
///
/// Each command line a shell reads ([`StepText::ShellLine`]) is spelled one
/// way too, with one blank between two words
/// ([`crate::plan::step::with_one_blank_between_words`]): a shell reads a run
/// of blanks there as it reads one, so however the rules spaced a line, every
/// plan of it says the same. What a step takes as it stands — a message, an
/// argument list, the command words it requires — stays as written, here as
/// in a file.
///
/// Every text is as `written` has it first.
pub fn spell_one_way(plan: &Plan, dir: &Path, written: &dyn Fn(&str) -> String) -> Result<Plan> {
    let mut value = serde_json::to_value(OwlmakeSpec::from_plan(plan))?;
    rewrite_strings(&mut value, written);
    // A pattern is a path too, spelled with the rest: the plan is spelled as
    // a file states it, each pattern once, and read back.
    crate::plan::listing::state(&mut value)?;
    spell_document(&mut value, dir);
    crate::plan::listing::read(&mut value);
    rewrite_texts(&mut value, "", StepText::Other, &mut |text, _, line| {
        if text != StepText::ShellLine {
            return Ok(None);
        }
        let spelled = crate::plan::step::with_one_blank_between_words(line);
        Ok((spelled != line).then_some(spelled))
    })?;
    let spelled: OwlmakeSpec = serde_json::from_value(value)
        .context("internal: a plan did not read back while its paths were spelled")?;
    Ok(spelled.into_plan(dir))
}

/// Spell the paths of a whole document one way, leaving the standard-build options as
/// written: an option is a setting, not a path.
fn spell_document(value: &mut serde_json::Value, dir: &Path) {
    let Some(map) = value.as_object_mut() else { return };
    for (key, v) in map.iter_mut() {
        if crate::odk::builtin::is_option(key) && !OwlmakeSpec::is_plan_key(key) {
            continue;
        }
        // A program with no `/` in its name is one of `PATH`, so the shell stays as it is named.
        if key == "shell" {
            continue;
        }
        // A variable's value, the default of one a run may give another among them, is
        // the text the build configuration gives it, which a command line gives in the
        // same words.
        if matches!(
            key.as_str(),
            "assigned"
                | "assigned_cases"
                | "parameters"
                | "recipe_assignments"
                | "exported"
                | "exported_cases"
                | "switch_variables"
                | "stops"
                | "build_file"
        ) {
            continue;
        }
        spell_paths(v, dir);
    }
}

/// Validate a parsed `owlmake.json` document against the derived schema,
/// reporting every violation with its JSON path.
fn validate(value: &serde_json::Value) -> Result<()> {
    let schema = schema_value();
    let compiled = jsonschema::JSONSchema::compile(&schema)
        .map_err(|e| anyhow::anyhow!("internal: owlmake schema is invalid: {e}"))?;
    if let Err(errors) = compiled.validate(value) {
        let mut msgs: Vec<String> = errors
            .map(|e| {
                let path = e.instance_path.to_string();
                let at = if path.is_empty() { "(root)".to_string() } else { path };
                format!("  at {at}: {e}")
            })
            .collect();
        msgs.sort();
        msgs.dedup();
        bail!("the plan failed schema validation:\n{}", msgs.join("\n"));
    }
    Ok(())
}

/// The oldest owlmake that can execute a plan in the CURRENT format.
///
/// Hand-maintained, and deliberately not `CARGO_PKG_VERSION`: it moves only when
/// a change to `OwlmakeSpec` or `StepSpec` makes an older binary unable to run a
/// new plan. Because a hand-maintained constant rots, `plan_schema_is_pinned`
/// below fails whenever the emitted schema changes without this being
/// reconsidered.
pub const PLAN_FORMAT_MIN_VERSION: &str = "0.6.0";

/// Load and validate a plan file (`owlmake.yaml` or `owlmake.json`).
pub fn load(path: &Path) -> Result<OwlmakeSpec> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;
    // Both spellings validate against the one JSON Schema: YAML is parsed to the
    // same value tree first. (YAML is a superset of JSON, so a `.yaml` file that
    // happens to contain JSON also loads.)
    let mut value: serde_json::Value = match PlanFormat::of_path(path) {
        PlanFormat::Json => serde_json::from_str(&text)
            .with_context(|| format!("{} is not valid JSON", path.display()))?,
        PlanFormat::Yaml => serde_yaml::from_str(&text)
            .with_context(|| format!("{} is not valid YAML", path.display()))?,
    };
    // The version gate runs BEFORE the strict parse. `OwlmakeSpec` carries
    // `#[serde(deny_unknown_fields)]`, so an older binary reading a newer plan
    // would otherwise die inside `from_value` with `unknown field 'x'` and never
    // reach the version message — which would make the "min_owlmake_version will
    // tell you to upgrade" promise vacuous for every field ever added.
    if let Some(req) = value.get("min_owlmake_version").and_then(serde_json::Value::as_str) {
        check_min_version(req, path)?;
    }
    // An `each` states what is made from each file a pattern names, wherever
    // an element of a list stands: the document is held to the schema as it
    // is written, and again as the elements it states.
    let checked = validate(&value).and_then(|()| {
        let mut stated = value.clone();
        crate::plan::names::read(&mut stated);
        crate::plan::listing::read(&mut stated);
        validate(&stated)
    });
    if let Err(refused) = checked {
        let unknown = keys::unknown(&schema_value(), &value, &text, PlanFormat::of_path(path));
        let refused = if unknown.is_empty() { refused } else { anyhow::anyhow!(unknown.join("\n")) };
        return Err(refused.context(format!("validating {}", path.display())));
    }
    as_the_plan_has_it(&mut value, &exec_dir(path).1).with_context(|| format!("in {}", path.display()))?;
    let mut spec: OwlmakeSpec = serde_json::from_value(value)
        .with_context(|| format!("interpreting {}", path.display()))?;
    spec.targets_by_name();
    spec.check().with_context(|| format!("in {}", path.display()))?;
    check_version(&spec, path)?;
    spec.check_emulation_versions()
        .with_context(|| format!("in {}", path.display()))?;
    Ok(spec)
}

/// Turn a document from what a file says into what the plan holds: the inverse of
/// [`to_value`]. `dir` is the directory the build runs in.
fn as_the_plan_has_it(document: &mut serde_json::Value, dir: &Path) -> Result<()> {
    // What the file states once for several names is one element for each from here on.
    crate::plan::names::read(document);
    written::read(document)?;
    // A file may spell a path several ways (`./mondo.owl`), and everything that reads
    // the plan compares names.
    spell_document(document, dir);
    written::read_inputs(document);
    crate::plan::listing::read(document);
    Ok(())
}

impl OwlmakeSpec {
    /// Put the targets in the order every plan lists them in: those that are
    /// not release artefacts, then those that are, each by name. Where a file
    /// states a target decides nothing, so two files that state the same
    /// targets are read alike.
    ///
    /// The pattern targets come last, in the order the file states them: of
    /// two that a name fits with stems of one length, the one stated first is
    /// used ([`crate::plan::stems`]).
    fn targets_by_name(&mut self) {
        use crate::plan::stems::holds_stem;
        self.targets.sort_by(|a, b| match (holds_stem(&a.target), holds_stem(&b.target)) {
            (false, false) => (a.artefact, &a.target).cmp(&(b.artefact, &b.target)),
            (a_pattern, b_pattern) => a_pattern.cmp(&b_pattern),
        });
    }

    /// A file stating `options` — the repository's options for the standard
    /// build, `id` among them — over the built-in rules or, with
    /// `use_builtin_rules` off, over nothing, and nothing else yet.
    pub fn for_options(
        options: serde_json::Map<String, serde_json::Value>,
        use_builtin_rules: bool,
    ) -> Result<OwlmakeSpec> {
        let mut document = serde_json::Map::new();
        document.insert("min_owlmake_version".into(), PLAN_FORMAT_MIN_VERSION.into());
        document.insert("use_builtin_rules".into(), use_builtin_rules.into());
        document.extend(options);
        serde_json::from_value(serde_json::Value::Object(document))
            .context("reading the repository's options")
    }

    /// The ODK release whose output conventions this file states, if it states
    /// one.
    pub fn emulated_odk_release(&self) -> Option<(u32, u32, u32)> {
        self.emulate_odk_version.as_deref().and_then(parse_version)
    }

    /// The releases of the ODK and of its ontology command whose conventions this file
    /// has its build follow, each where it says one.
    pub(crate) fn emulated_releases(&self) -> (Option<(u32, u32, u32)>, Option<(u32, u32, u32)>) {
        let odk = self.emulated_odk_release();
        let stated = self.emulate_robot_version.as_deref().and_then(parse_version);
        (odk, stated.or_else(|| implied_robot_version(odk)))
    }

    /// The options as one document: the keys this struct holds as fields of its
    /// own, and the rest as written.
    pub fn options(&self) -> serde_json::Value {
        let mut all = serde_json::Map::new();
        all.insert("id".into(), self.id.clone().into());
        if let Some(catalog) = &self.catalog_file {
            all.insert("catalog_file".into(), catalog.clone().into());
        }
        all.extend(self.options.clone());
        serde_json::Value::Object(all)
    }

    /// A key that is a field of the plan as well as an option, and is read as the
    /// field: both mean the same thing.
    fn is_plan_key(key: &str) -> bool {
        matches!(key, "id" | "catalog_file")
    }

    /// Refuse a file that holds a key nothing reads, or that says something its
    /// base cannot honour.
    ///
    /// With the standard build, the products are named after the ontology's `id`,
    /// so the file states it, and the merged import is decided by `import_group`,
    /// so the fields that would state it a second way are refused. Without it, an
    /// option of the standard build sets nothing and is refused by name, the
    /// release version has to be stated because nothing else can derive it, and
    /// an `id` is stated only where the build has one. In either, the ontology
    /// IRI is what the merged import's is made from, and is stated only where
    /// there is one.
    pub fn check(&self) -> Result<()> {
        if let Some(file) = self.version_file.as_ref().filter(|_| !self.version.is_empty()) {
            bail!(
                "the file states both a `version` and a `version_file`, and the version is what `{file}` holds \
                 when a build starts: nothing would read `version`. State one of them"
            );
        }
        if let Some(build) = self.standard_build.filter(|_| !self.use_builtin_rules) {
            bail!(
                "`standard_build: {}` names a standard build, and this file does not use its rules \
                 (`use_builtin_rules: false`): nothing would read it",
                build.name()
            );
        }
        for key in self.options.keys() {
            if let Some(reason) = crate::odk::builtin::tool_only_reason(key) {
                bail!("`{key}` sets {reason}; leave it out");
            }
            if !crate::odk::builtin::is_option(key) {
                bail!("unknown key `{key}`: it is neither part of a plan nor an option of the standard build");
            }
        }
        if self.use_builtin_rules {
            if self.id.is_empty() {
                bail!("the file names no `id`, which the built-in rules name the ontology's products after");
            }
            let stated = [
                ("use_base_merging", self.use_base_merging),
                ("exclude_iri_patterns", !self.exclude_iri_patterns.is_empty()),
                ("slme_individuals", self.slme_individuals.is_some()),
                ("merged_import", self.merged_import.is_some()),
                ("merged_import_iri", self.merged_import_iri.is_some()),
                ("merged_import_shards", self.merged_import_shards.is_some()),
                ("merged_import_shard_bytes", self.merged_import_shard_bytes.is_some()),
            ];
            if let Some((key, _)) = stated.iter().find(|(_, set)| *set) {
                bail!(
                    "`{key}` states the merged import, which the standard build decides from \
                     `import_group`: state it there, or state the whole build with \
                     `use_builtin_rules: false`"
                );
            }
        } else {
            if let Some(key) = self.options.keys().next() {
                bail!(
                    "`{key}` is an option of the standard build, and this file does not use \
                     its rules (`use_builtin_rules: false`): nothing would read it"
                );
            }
            if self.version.is_empty() && self.version_file.is_none() {
                bail!(
                    "a build of the repository's own (`use_builtin_rules: false`) must state `version`, or the \
                     `version_file` it is read from: there is no standard build to derive it from"
                );
            }
            if self.merged_import.is_some() && self.ontology_iri.is_empty() {
                bail!(
                    "a build of the repository's own (`use_builtin_rules: false`) that states a `merged_import` \
                     must state the `ontology_iri` its IRIs are made from: there is no standard build to derive \
                     it from"
                );
            }
        }
        let merges = self.merged_import.is_some()
            || self.options.get("import_group").and_then(|g| g.get("use_base_merging")).and_then(|m| m.as_bool())
                == Some(true);
        if !self.ontology_iri.is_empty() && !merges {
            bail!(
                "`ontology_iri` is what the IRIs of the merged import are made from, and this build merges no \
                 imports: nothing would read it. The IRI of a product is stated by the step that annotates it"
            );
        }
        // A pattern target names every target of one shape, so it is no one
        // release artefact. One that `extends` is used beside the standard ones
        // for its pattern, so there have to be some, and it has to do something.
        for t in self.targets.iter().filter(|t| crate::plan::stems::holds_stem(&t.target)) {
            if t.artefact {
                bail!(
                    "target `{}` says `artefact`, and a target whose name holds `{}` is one for every name \
                     of its shape: it is no one release artefact",
                    t.target,
                    crate::plan::stems::STEM
                );
            }
            if t.extends && !self.use_builtin_rules {
                bail!(
                    "target `{}` says `extends`, and this file does not use the standard build's rules \
                     (`use_builtin_rules: false`): there is no standard target for its pattern",
                    t.target
                );
            }
            if t.defined_again && (t.extends || !self.use_builtin_rules) {
                bail!(
                    "target `{}` says `defined_again`, which is of an entry that stands in place of the standard \
                     build's target for its pattern, and {}",
                    t.target,
                    match t.extends {
                        true => "says `extends`, which leaves that one there",
                        false => "this file does not use the standard build's rules (`use_builtin_rules: false`)",
                    }
                );
            }
            if t.extends && t.steps.is_empty() {
                bail!(
                    "target `{}` says `extends` but states no `steps`: a target whose name holds `{}` is \
                     used beside the standard one, not joined to it",
                    t.target,
                    crate::plan::stems::STEM
                );
            }
            if t.target.matches(crate::plan::stems::STEM).count() > 1 {
                bail!(
                    "target `{}` holds `{}` more than once: it stands for one text in a name",
                    t.target,
                    crate::plan::stems::STEM
                );
            }
        }
        if let Some(t) = self.targets.iter().find(|t| t.defined_again && !crate::plan::stems::holds_stem(&t.target)) {
            bail!(
                "target `{}` says `defined_again`, which only a target whose name holds `{}` may: it says which of \
                 those that fit a name comes first",
                t.target,
                crate::plan::stems::STEM
            );
        }
        // What an entry that `extends` says is added to what the standard build
        // has. Anything it says besides would be read nowhere.
        let unread = |entry: &dyn erased::Json, read: &[&str]| -> Vec<String> {
            let said = entry.json();
            let keys = said.iter().flat_map(|said| said.as_object()).flat_map(|said| said.keys());
            keys.filter(|key| !read.contains(&key.as_str())).map(|key| format!("`{key}`")).collect()
        };
        for t in self.targets.iter().filter(|t| t.extends && !crate::plan::stems::holds_stem(&t.target)) {
            let mut read = vec!["target", "extends", "needs", "order_only", "artefact"];
            // The switches are those the added `needs` stand under.
            if !t.needs.is_empty() {
                read.push("when");
            }
            let unread = unread(t, &read);
            if !unread.is_empty() {
                bail!(
                    "target `{}` says `extends` and also {}, which would be read nowhere: such an entry adds \
                     `needs` to the standard target, under the switches `when` names, or releases it \
                     (`artefact`). One that is built another way is stated whole, without `extends`",
                    t.target,
                    unread.join(", ")
                );
            }
        }
        for i in &self.imports {
            let unread = unread(i, &["id", "extends", "steps"]);
            if i.extends && !unread.is_empty() {
                bail!(
                    "import `{}` says `extends` and also {}, which would be read nowhere: such an entry adds \
                     `steps` to the end of the standard pipeline. One that is built another way is stated \
                     whole, without `extends`",
                    i.id,
                    unread.join(", ")
                );
            }
            if i.extends {
                if !self.use_builtin_rules {
                    bail!(
                        "import `{}` says `extends`, and this file does not use the standard \
                         build's rules (`use_builtin_rules: false`): there is no standard \
                         pipeline to extend",
                        i.id
                    );
                }
                if i.steps.is_empty() {
                    bail!("import `{}` says `extends` but states no `steps` to append", i.id);
                }
            } else if i.output.is_empty() && i.steps.is_empty() {
                // A mirror of the repository's own: fetched and kept, made into
                // no module.
                if i.mirror_steps.is_empty() {
                    bail!(
                        "import `{}` states neither a module (`output` and `steps`) nor a \
                         mirror (`mirror_steps`)",
                        i.id
                    );
                }
                if i.source.is_empty() {
                    bail!("import `{}` is a mirror and states no `source`", i.id);
                }
            } else {
                for (name, value) in [("source", &i.source), ("output", &i.output)] {
                    if value.is_empty() {
                        bail!(
                            "import `{}` states no `{name}`: an entry that is the whole \
                             pipeline states both, one that only appends steps says \
                             `extends`, and a mirror made into no module states `source` \
                             and `mirror_steps` alone",
                            i.id
                        );
                    }
                }
            }
        }
        for t in &self.targets {
            let terminal = t.terminal || t.branches.iter().any(|b| b.terminal);
            if terminal && !crate::plan::stems::holds_stem(&t.target) {
                bail!(
                    "target `{}` is `terminal`, which says of a target made for every name of a pattern (`{}`) \
                     which names it is used for, and it is a target of one name",
                    t.target,
                    crate::plan::stems::STEM
                );
            }
            let of_a_kind = t.not_for.iter().chain(t.branches.iter().flat_map(|b| &b.not_for));
            for name in of_a_kind {
                use crate::plan::stems::{holds_stem, STEM};
                if t.target != STEM || !holds_stem(name) {
                    bail!(
                        "target `{}` is `not_for` `{name}`, which says of the target made for any name at all (`{STEM}`) \
                         which patterns of names it makes none of",
                        t.target
                    );
                }
            }
            let with = t.made_with.iter().chain(t.branches.iter().flat_map(|b| &b.made_with));
            for name in with {
                use crate::plan::stems::{holds_stem, STEM};
                if holds_stem(name) != holds_stem(&t.target) {
                    let what = |name: &str| if holds_stem(name) { "a pattern target" } else { "a target of one name" };
                    bail!(
                        "target `{}` is {} and has `{name}`, {}, for one a recipe makes with it (`made_with`): a \
                         `{STEM}` stands in the names of all of them or of none",
                        t.target,
                        what(&t.target),
                        what(name),
                    );
                }
                if !holds_stem(name) && !self.targets.iter().any(|other| other.target == *name) {
                    bail!(
                        "target `{}` has `{name}` for one a recipe makes with it (`made_with`), and this file states \
                         no target of that name: each is stated with the steps that make it",
                        t.target
                    );
                }
            }
            if let Some(name) = &t.only_for {
                use crate::plan::stems::{Stem, STEM};
                if Stem::of(&t.target, STEM, name).is_none() {
                    bail!(
                        "target `{}` is `only_for` `{name}`, which is no name of its shape: the key says which one of \
                         the names of a pattern (`{STEM}`) an entry is for",
                        t.target
                    );
                }
            }
            t.stem_values_are_stated()?;
            let of_branches = t.branches.iter().map(|b| (&b.own_rule, &b.needs));
            for (own_rule, needs) in std::iter::once((&t.own_rule, &t.needs)).chain(of_branches) {
                let own = own_rule.iter().flat_map(|own| own.needs.iter().chain(&own.order_only));
                let of_its_needs = |n: &String| needs.iter().any(|m| crate::plan::listing::same_prerequisite(m, n));
                if let Some(need) = own.into_iter().find(|n| !of_its_needs(n)) {
                    let need = crate::plan::listing::shown(need);
                    bail!(
                        "target `{}` lists `{need}` under its `own_rule`, which says which of its `needs` a rule \
                         of its own gives it, and does not list it under `needs`",
                        t.target
                    );
                }
            }
        }
        for t in &self.targets {
            let of_branches = t.branches.iter().map(|b| (&b.steps, &b.needs));
            for (steps, needs) in std::iter::once((&t.steps, &t.needs)).chain(of_branches) {
                let is_rule = |s: &&StepSpec| matches!(s, StepSpec::Rule { .. });
                if steps.iter().any(|s| is_rule(&s)) && !steps.first().is_some_and(|s| is_rule(&s)) {
                    bail!(
                        "target `{}` has steps before its first `rule`: where a target has several, each of its \
                         steps is one rule's",
                        t.target
                    );
                }
                let among = |list: &[String], n: &String| {
                    list.iter().any(|m| crate::plan::listing::same_prerequisite(m, n))
                };
                let of_rules: Vec<&Vec<String>> = steps
                    .iter()
                    .filter_map(|step| match step {
                        StepSpec::Rule { needs, .. } => Some(needs),
                        _ => None,
                    })
                    .collect();
                if let Some(need) = needs.iter().find(|n| !of_rules.is_empty() && !of_rules.iter().any(|own| among(own, n))) {
                    bail!(
                        "target `{}` needs `{}` and none of its rules (`op: rule`) lists it: each thing \
                         such a target needs is made for the rule that needs it",
                        t.target,
                        crate::plan::listing::shown(need)
                    );
                }
                for step in steps {
                    let StepSpec::Rule { needs: own, order_only, .. } = step else { continue };
                    let unlisted = own.iter().find(|n| !among(needs, n));
                    if let Some(need) = unlisted.or(order_only.iter().find(|n| !among(own, n))) {
                        let (need, of) = (crate::plan::listing::shown(need), match unlisted {
                            Some(_) => "`needs`, which are those of all its rules",
                            None => "`needs` of that rule",
                        });
                        bail!("a `rule` of target `{}` lists `{need}`, and it is not among the {of}", t.target);
                    }
                }
            }
        }
        for t in &self.targets {
            let Some(maker) = &t.made_by else { continue };
            if !t.steps.is_empty() {
                bail!(
                    "target `{}` says it is `made_by` `{maker}` and states steps of its own: the file is written by that target's steps",
                    t.target
                );
            }
            if !self.targets.iter().any(|m| m.target == *maker && !m.steps.is_empty()) {
                bail!(
                    "target `{}` says it is `made_by` `{maker}`, and this file states no target `{maker}` with steps",
                    t.target
                );
            }
        }
        self.check_emulation_versions()
    }

    /// A plan states which ODK release it emulates, or which tool version, or
    /// both AGREEING. Both disagreeing is refused.
    ///
    /// The two are separate facts — a repo that ships its own tool runs a version
    /// its image never carried — so neither can be derived from the other in
    /// general. But when a plan names both, execution would have to pick one, and
    /// picking silently is how a build produces the older JSON nesting with the
    /// newer prefix map: a combination no release carries. Refusing says which two
    /// statements conflict, which is something a repo with no build configuration
    /// left can still act on.
    pub fn check_emulation_versions(&self) -> Result<()> {
        let (Some(odk), Some(robot)) =
            (self.emulate_odk_version.as_deref(), self.emulate_robot_version.as_deref())
        else {
            return Ok(());
        };
        let (Some(o), Some(r)) = (parse_version(odk), parse_version(robot)) else {
            return Ok(());
        };
        let implied = crate::odk::workflows::odk_robot_version(o);
        if implied != r {
            bail!(
                "emulate_odk_version {odk} and emulate_robot_version {robot} disagree: \
                 ODK {odk} carries {}.{}.{}. Record the one the repo actually states — \
                 the ODK release when it runs the image's own tool, the tool version \
                 when it ships its own — or make them agree.",
                implied.0,
                implied.1,
                implied.2
            );
        }
        Ok(())
    }

    /// State in this file what `mine` builds that `base` does not — `base` being
    /// the plan this file's options and `use_builtin_rules` resolve to with nothing
    /// else stated, and `mine` the build the repository actually has.
    ///
    /// This is the half of the file the graph is built from: its targets, with
    /// `artefact` where `mine` releases what `base` does not, `extends` where only
    /// prerequisites were added, and `when` for the switches each exists under;
    /// its imports and pattern products; its phony names, intermediates, switch
    /// values and variables; and, for a build of the repository's own, its
    /// identity. What the graph derives from these is stated afterwards, by
    /// [`state_rest`](Self::state_rest).
    ///
    /// `defined_again` are the standard pattern targets whose rule the repository
    /// defines again, by name.
    pub fn state_build(&mut self, mine: &Plan, base: &Plan, defined_again: &std::collections::BTreeSet<String>) {
        use std::collections::HashMap;
        let json = |v: &dyn erased::Json| v.json();
        // A branch for values a recipe gives is derived wherever the target is
        // planned from rules, so two targets that differ in those alone are
        // the same; a target stated whole keeps its own.
        let unvalued = |t: &ArtefactSpec| ArtefactSpec {
            branches: t.branches.iter().filter(|b| b.assigned.is_empty()).cloned().collect(),
            ..t.clone()
        };
        let same = |a: &ArtefactSpec, b: &ArtefactSpec| json(&unvalued(a)) == json(&unvalued(b));
        let base_targets: HashMap<&str, ArtefactSpec> = base
            .prerequisites
            .iter()
            .chain(base.artefacts.iter())
            .map(|t| (t.target.as_str(), ArtefactSpec::from_plan(t)))
            .collect();
        let base_artefacts: std::collections::HashSet<&str> =
            base.artefacts.iter().map(|a| a.target.as_str()).collect();
        let switches = |target: &str| groups_of(mine, target);
        let targets = mine
            .prerequisites
            .iter()
            .map(|t| (t, false))
            .chain(mine.artefacts.iter().map(|t| (t, true)));
        for (t, released) in targets {
            let mut own = ArtefactSpec::from_plan(t);
            // Said only where the base does not already release it.
            let artefact = released && !base_artefacts.contains(t.target.as_str());
            match base_targets.get(t.target.as_str()) {
                Some(theirs) if same(&own, theirs) => {
                    if !artefact {
                        continue;
                    }
                    // The standard target as it stands, released.
                    own = ArtefactSpec { extends: true, ..ArtefactSpec::named(&t.target) };
                }
                // The standard target with prerequisites added: record the
                // additions. They join after its own, so a target that has
                // them in another order, or is made from another first
                // prerequisite, is stated whole.
                Some(theirs) => {
                    let normal = |t: &ArtefactSpec| -> Vec<String> {
                        t.needs.iter().filter(|n| !t.order_only.contains(n)).cloned().collect()
                    };
                    let mut grown = theirs.clone();
                    grown.needs = own.needs.clone();
                    grown.order_only = own.order_only.clone();
                    if normal(theirs).is_empty() {
                        grown.input = own.input.clone();
                    }
                    let added = |all: &[String], had: &[String]| -> Vec<String> {
                        let had = |n: &String| had.iter().any(|h| crate::plan::listing::same_prerequisite(h, n));
                        all.iter().filter(|n| !had(n)).cloned().collect()
                    };
                    let joined = normal(&own).starts_with(&normal(theirs))
                        && own.order_only.starts_with(&theirs.order_only);
                    let additions = crate::plan::OwnRule {
                        needs: added(&own.needs, &theirs.needs),
                        order_only: added(&own.order_only, &theirs.order_only),
                    };
                    // Prerequisites added to a target a pattern target makes are
                    // a rule of the target's own.
                    let of_its_own = own.own_rule.as_ref().is_some_and(|own| own.says_what(&additions));
                    let told = own.own_rule == theirs.own_rule || of_its_own;
                    if of_its_own {
                        // They are all there is of the target under a switch that
                        // takes the pattern target away.
                        let alone = |b: &BranchSpec| {
                            let states =
                                crate::plan::OwnRule { needs: b.needs.clone(), order_only: b.order_only.clone() };
                            b.steps.is_empty() && states.says_what(&additions)
                        };
                        grown.branches.extend(own.branches.iter().filter(|b| alone(b)).cloned());
                    }
                    grown.own_rule = own.own_rule.clone();
                    if joined && told && same(&own, &grown) {
                        own = ArtefactSpec {
                            extends: true,
                            needs: additions.needs,
                            order_only: additions.order_only,
                            ..ArtefactSpec::named(&t.target)
                        };
                    }
                }
                None => {}
            }
            own.artefact = artefact;
            // One that extends a standard target exists under the switches that target
            // does, which goes without saying.
            own.when = switches(&t.target);
            if own.extends {
                let standard = groups_of(base, &t.target);
                own.when.retain(|group| !standard.contains(group));
            }
            self.targets.push(own);
        }
        // A pattern target the base does not have, or has built otherwise, is
        // stated whole. One the repository has besides the standard ones for its
        // pattern, which come first and are as they were, `extends` them, and
        // they are left to the standard build. Any other stands, with all there
        // are for its pattern, in place of the standard ones, and so does one whose
        // rule the repository defines again, however alike, for its place is another.
        let of_pattern = |plan: &Plan, pattern: &str| -> Vec<ArtefactSpec> {
            plan.pattern_targets.iter().filter(|t| t.target == pattern).map(ArtefactSpec::from_plan).collect()
        };
        let mut met: HashMap<&str, usize> = HashMap::new();
        for t in &mine.pattern_targets {
            let (all, standard) = (of_pattern(mine, &t.target), of_pattern(base, &t.target));
            let again = !standard.is_empty() && defined_again.contains(&t.target);
            let stands =
                !again && all.len() >= standard.len() && all.iter().zip(&standard).all(|(a, b)| same(a, b));
            let nth = met.entry(&t.target).or_default();
            *nth += 1;
            if stands && *nth <= standard.len() {
                continue;
            }
            self.targets.push(ArtefactSpec {
                extends: stands && !standard.is_empty(),
                defined_again: again,
                when: switches(&t.target),
                ..ArtefactSpec::from_plan(t)
            });
        }
        self.phony = mine.phony.iter().filter(|p| !base.phony.contains(p)).cloned().collect();
        self.precious = mine.precious.iter().filter(|p| !base.precious.contains(p)).cloned().collect();
        self.delete_on_error = mine.delete_on_error && !base.delete_on_error;
        // What its own rules decide beyond their targets: the switches they test,
        // with the values the repository gives them, and the targets they reach
        // only as intermediates.
        self.gating_flags = mine
            .gating_flags
            .iter()
            .filter(|(k, v)| base.gating_flags.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        // One the standard build tells apart otherwise is stated also where the
        // repository tells it apart as a file does that says nothing. The release version and
        // the day are told apart by no word where a file says nothing.
        let is_input = |flag: &str| matches!(flag, "VERSION" | "TODAY");
        self.switch_words = mine
            .gating_flags
            .keys()
            .filter(|flag| match is_input(flag) {
                true => mine.switch_words.get(*flag).is_some_and(|words| base.switch_words.get(*flag) != Some(words)),
                false => base.words_of(flag) != mine.words_of(flag),
            })
            .map(|flag| (flag.clone(), mine.words_of(flag).into_owned()))
            .collect();
        // The variables its own rules assign, and the standard ones it gives
        // another value.
        // One that is a parameter as well is stated as both.
        let differs = |name: &String| {
            base.assigned.get(name) != mine.assigned.get(name) || base.parameters.get(name) != mine.parameters.get(name)
        };
        self.assigned = mine
            .assigned
            .iter()
            .filter(|(k, _)| differs(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        // What it exports besides what the standard build does, and what of that
        // it does not.
        self.exported = mine
            .exported
            .iter()
            .filter(|(k, v)| base.exported.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), Some(v.clone())))
            .chain(base.exported.keys().filter(|k| !mine.exported.contains_key(*k)).map(|k| (k.clone(), None)))
            .collect();
        self.run_options = mine.run_options.iter().filter(|o| !base.run_options.contains(o)).copied().collect();
        if mine.shell != base.shell {
            self.shell = mine.shell.clone();
        }
        if mine.exported_cases != base.exported_cases {
            self.exported_cases = mine.exported_cases.iter().map(ExportCaseSpec::from_case).collect();
        }
        if mine.transient_target_cases != base.transient_target_cases {
            self.transient_target_cases = mine.transient_target_cases.iter().map(TransientCaseSpec::from_case).collect();
        }
        if mine.switch_variables != base.switch_variables {
            self.switch_variables = mine.switch_variables.iter().map(SwitchVariablesSpec::from_case).collect();
        }
        if mine.assigned_cases != base.assigned_cases {
            self.assigned_cases = mine.assigned_cases.iter().map(AssignedCaseSpec::from_case).collect();
        }
        self.captures = mine
            .captures
            .iter()
            .filter(|c| !base.captures.contains(c))
            .map(PlanCapture::from_plan)
            .collect();
        self.parameters = mine
            .parameters
            .iter()
            .filter(|(k, _)| differs(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        // A pattern target stated here replaces the standard rule for its
        // names, and what was said of that rule with it.
        let states = |t: &String| crate::plan::stems::holds_stem(t) && self.targets.iter().any(|own| own.target == *t);
        self.transient_targets = mine
            .transient_targets
            .iter()
            .filter(|t| !base.transient_targets.contains(t) || states(t))
            .cloned()
            .collect();
        let is_more = |listed: &&String| !base.listed_on_the_way.contains(listed);
        self.listed_on_the_way = mine.listed_on_the_way.iter().filter(is_more).cloned().collect();
        self.variables = mine
            .variables
            .iter()
            .filter(|(k, v)| base.variables.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        // The natively built products are not targets, so what the repository does
        // its own way with one shows up in the import, or in the pattern spec.
        for import in &mine.imports {
            let own = ImportSpec::from_plan(import);
            let standard =
                base.imports.iter().find(|i| i.id == import.id).map(ImportSpec::from_plan);
            if standard.map(|s| json(&s)) != Some(json(&own)) {
                self.imports.push(own);
            }
        }
        if mine.dosdp.as_ref().map(|d| json(d)) != base.dosdp.as_ref().map(|d| json(d)) {
            self.dosdp = mine.dosdp.clone();
        }
        if mine.edit_file != base.edit_file {
            self.edit_file = mine.edit_file.clone();
        }
        if mine.catalog_file != base.catalog_file {
            self.catalog_file = mine.catalog_file.clone();
        }
        if !self.use_builtin_rules {
            // Nothing derives these; the file is the whole build.
            self.version = mine.version.clone();
            self.version_file = mine.version_file.clone();
            self.ontology_iri = mine.ontology_iri.clone();
            self.use_base_merging = mine.use_base_merging;
            self.exclude_iri_patterns = mine.exclude_iri_patterns.clone();
            self.slme_individuals = mine.slme_individuals.clone();
            self.merged_import = mine.merged_import.clone();
            self.merged_import_iri = mine.merged_import_iri.clone();
            self.merged_import_shards = mine.merged_import_shards.clone();
            self.merged_import_shard_bytes = mine.merged_import_shard_bytes;
        }
    }

    /// State in this file what `mine` says that `derived` — the plan this file
    /// resolves to as it stands — does not: what a bare build makes, the switches
    /// the plan exposes, the natively built paths, the variables the build reads
    /// that no rule of the file reads, and the settings no rule decides. Each is
    /// written only where the derivation falls short, so the file carries what
    /// the repository decided and nothing that follows from it.
    pub fn state_rest(&mut self, mine: &Plan, derived: &Plan) {
        if mine.default_targets != derived.default_targets {
            self.default_targets = Some(mine.default_targets.clone());
        }
        // The values a recipe gives are derived only from rules that read the
        // variables: a build stated whole states them.
        if mine.recipe_assignments != derived.recipe_assignments {
            self.recipe_assignments = Some(mine.recipe_assignments.iter().map(recipe_values_spec).collect());
        }
        if mine.stops != derived.stops {
            self.stops = mine.stops.iter().map(StopSpec::from_case).collect();
        }
        if mine.default_target_cases != derived.default_target_cases {
            self.default_target_cases = mine.default_target_cases.iter().map(GoalCaseSpec::from_case).collect();
        }
        // A group's members are rebuilt in the order it lists them, so the order
        // is part of what is compared.
        let groups = |plan: &Plan| -> Vec<(String, String, Vec<String>, crate::plan::Freshness)> {
            plan.refresh_groups
                .iter()
                .map(|g| (g.name.clone(), g.flag.clone(), g.targets.clone(), g.default))
                .collect()
        };
        if groups(mine) != groups(derived) {
            self.refresh_groups = Some(mine.refresh_groups.clone());
        }
        self.native_targets = mine
            .native_targets
            .iter()
            .filter(|t| !derived.native_targets.contains(t))
            .cloned()
            .collect();
        // A target this file states holds the values of the variables its
        // steps were written from, not their names, so the build no longer
        // reads them there: `public_release` written out with its file list
        // holds `v{version}` where it read GHVERSION. A variable the build
        // reads only in such targets is read by no rule the file resolves to,
        // so the file states it with its value, and a run naming one is
        // answered as it is with the build configuration.
        for (name, value) in &mine.assigned {
            if derived.assigned.get(name) != Some(value) {
                self.assigned.insert(name.clone(), value.clone());
            }
        }
        // So it is of a parameter that only the steps of such targets refer to.
        for (name, parameter) in &mine.parameters {
            if derived.parameters.get(name) != Some(parameter) {
                self.parameters.insert(name.clone(), parameter.clone());
            }
        }
        // And of a switch that only the recipes of the imports test: a file that states
        // each import holds the steps of those recipes, and no test of the switch.
        for (flag, value) in &mine.gating_flags {
            if derived.gating_flags.get(flag) != Some(value) {
                self.gating_flags.insert(flag.clone(), value.clone());
            }
            if derived.gating_flags.contains_key(flag) && matches!(&**flag, "VERSION" | "TODAY") {
                continue;
            }
            if derived.words_of(flag) != mine.words_of(flag) {
                self.switch_words.insert(flag.clone(), mine.words_of(flag).into_owned());
            }
        }
        if (&mine.version, &mine.version_file) != (&derived.version, &derived.version_file) {
            self.version = mine.version.clone();
            self.version_file = mine.version_file.clone();
        }
        if mine.ontology_iri != derived.ontology_iri {
            self.ontology_iri = mine.ontology_iri.clone();
        }
        self.strict = mine.strict && !derived.strict;
        self.xml_entities = mine.xml_entities && !derived.xml_entities;
        self.emulate_odk_version = mine.emulate_odk_version.map(format_version);
        self.emulate_robot_version = mine
            .emulate_robot_version
            .filter(|_| mine.emulate_robot_version != implied_robot_version(mine.emulate_odk_version))
            .map(format_version);
    }

    /// Whether a target of the file exists, or is built another way, under the switch
    /// `flag` alone or with others: a conditional on it stands around a rule of the
    /// repository's own. A module is under the switch of the imports by what it is, so that
    /// says nothing of its rule.
    pub(crate) fn has_a_rule_under(&self, flag: &str) -> bool {
        let group = crate::plan::switch_group_name(flag);
        let is_a_module = |target: &str| self.imports.iter().any(|import| import.output == target);
        self.targets.iter().any(|t| {
            let of_branch = |b: &BranchSpec| b.group.as_deref() == Some(&*group) || b.groups.contains_key(&*group);
            t.when.iter().any(|name| *name == *group) && !is_a_module(&t.target) || t.branches.iter().any(of_branch)
        })
    }

    /// State each target and each import `mine` has that `resolved`, the plan this file
    /// resolves to, has otherwise, though the file says nothing of it, and each target
    /// that `mine` has only on the way to others and `resolved` keeps. What the file states
    /// beside a standard target can make it another: `components/x.owl`, stated
    /// for a pattern rule of the repository's own, names the stamp it needs, and a
    /// file a rule names is no intermediate. Returns whether there was any.
    pub fn state_what_came_out_otherwise(&mut self, mine: &Plan, resolved: &Plan) -> bool {
        let spelled = |t: &ArtefactPlan| serde_json::to_value(ArtefactSpec::from_plan(t)).ok();
        let there: std::collections::HashMap<&str, &ArtefactPlan> =
            resolved.prerequisites.iter().chain(&resolved.artefacts).map(|t| (t.target.as_str(), t)).collect();
        let is_stated = |name: &str| self.targets.iter().any(|t| t.target == name);
        let otherwise: Vec<ArtefactSpec> = mine
            .prerequisites
            .iter()
            .filter(|t| !is_stated(&t.target))
            .filter(|t| there.get(t.target.as_str()).is_some_and(|had| spelled(had) != spelled(t)))
            .map(|t| ArtefactSpec { when: groups_of(mine, &t.target), ..ArtefactSpec::from_plan(t) })
            .collect();
        // A module whose target is stated has no rule here that the steps of its import
        // are read from.
        let of = |plan: &Plan, id: &str| {
            let import = plan.imports.iter().find(|import| import.id == id)?;
            serde_json::to_value(ImportSpec::from_plan(import)).ok()
        };
        let is_stated = |id: &str| self.imports.iter().any(|import| import.id == id);
        let is_otherwise = |id: &str| of(resolved, id).is_some_and(|had| Some(had) != of(mine, id));
        let imports = mine.imports.iter().filter(|import| !is_stated(&import.id) && is_otherwise(&import.id));
        let imports: Vec<ImportSpec> = imports.map(ImportSpec::from_plan).collect();
        // Nor does a target stay on the way to others that the file states whole, unless it
        // says so.
        let is_kept = |t: &&String| !resolved.transient_targets.contains(*t) && !self.transient_targets.contains(*t);
        let on_the_way: Vec<String> = mine.transient_targets.iter().filter(is_kept).cloned().collect();
        let any = !otherwise.is_empty() || !imports.is_empty() || !on_the_way.is_empty();
        self.transient_targets.extend(on_the_way);
        self.targets.extend(otherwise);
        self.imports.extend(imports);
        any
    }

    /// State in this file, which is `whole` without the switches its targets
    /// exist under and without its variables, those of them that `implied`, the
    /// plan it resolves to as it stands, does not hold.
    pub fn state_what_is_not_implied(&mut self, whole: &OwlmakeSpec, implied: &Plan) {
        for (target, said) in self.targets.iter_mut().zip(&whole.targets) {
            let covered = |group: &String| {
                implied.refresh_groups.iter().any(|g| g.name == *group && g.targets.contains(&target.target))
            };
            target.when = said.when.iter().filter(|group| !covered(group)).cloned().collect();
        }
        self.variables = whole
            .variables
            .iter()
            .filter(|(name, value)| implied.variables.get(*name) != Some(*value))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
    }
}

/// Comparing two recorded things by what they would write.
mod erased {
    pub trait Json {
        fn json(&self) -> Option<serde_json::Value>;
    }
    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> Option<serde_json::Value> {
            serde_json::to_value(self).ok()
        }
    }
}

/// Refuse a plan that declares a minimum owlmake version this binary is below.
///
/// The check is a plain numeric comparison of dot-separated components, so
/// `0.10.0` beats `0.9.0`. An unparseable or absent declaration is accepted: the
/// field is optional, and a version string owlmake cannot read is not grounds to
/// refuse to build.
fn check_version(spec: &OwlmakeSpec, path: &Path) -> Result<()> {
    let Some(required) = spec.min_owlmake_version.as_deref() else { return Ok(()) };
    check_min_version(required, path)
}

/// The comparison itself, callable before the typed parse (see `load`).
fn check_min_version(required: &str, path: &Path) -> Result<()> {
    let running = env!("CARGO_PKG_VERSION");
    let (Some(req), Some(run)) = (version_key(required), version_key(running)) else {
        return Ok(());
    };
    if req > run {
        anyhow::bail!(
            "{} needs owlmake {required} or newer; this is {running}. \
             The plan was generated by a later version and may name steps this one \
             cannot execute — upgrade owlmake, or regenerate the plan with this version.",
            path.display()
        );
    }
    Ok(())
}

/// A dot-separated version as a comparable tuple. `None` when any component is
/// not a number (a pre-release tag, a git description, …).
fn version_key(v: &str) -> Option<Vec<u64>> {
    v.split('.').map(|c| c.parse::<u64>().ok()).collect()
}

/// The value [`save`] writes for `spec`.
fn to_value(spec: &OwlmakeSpec) -> Result<serde_json::Value> {
    let mut value = serde_json::to_value(spec)?;
    // What is made from each file a pattern names is stated once, under the pattern.
    crate::plan::listing::state(&mut value)?;
    written::state(&mut value);
    // One target made for several names is stated once, last: reading undoes this
    // first.
    if let Some(serde_json::Value::Array(targets)) = value.get_mut("targets") {
        crate::plan::names::state(targets, "target");
    }
    Ok(value)
}

/// Serialize a spec to `path`, in the format its extension names.
pub fn save(spec: &OwlmakeSpec, path: &Path) -> Result<()> {
    let value = to_value(spec)?;
    let mut text = match PlanFormat::of_path(path) {
        PlanFormat::Json => serde_json::to_string_pretty(&value)?,
        PlanFormat::Yaml => yaml::to_string(&value)?,
    };
    if !text.ends_with('\n') {
        text.push('\n');
    }
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a file says of a target is what the plan holds, and the plan is written as
    /// the file it was read from.
    #[test]
    fn a_file_is_written_as_it_was_read() {
        let path = crate::scratch::dir().join("as-read.yaml");
        let text = format!(
            "min_owlmake_version: {PLAN_FORMAT_MIN_VERSION}\n\
             use_builtin_rules: false\n\
             id: x\n\
             version: 1a\n\
             imports:\n\
             - each: [ro, cl]\n\
             \x20 as:\n\
             \x20   id: '{{each:name}}'\n\
             \x20   output: imports/{{each:name}}_import.owl\n\
             \x20   steps: [{{op: remove-terms, axioms: [external], base_iri: [\"http://purl.obolibrary.org/obo/{{each:NAME}}_\"]}}]\n\
             - {{id: ro, source: http://purl.obolibrary.org/obo/ro/releases/2025/ro-base.owl}}\n\
             - {{id: cl, source: ../cl.owl, mirror_inputs: [cl_version.txt]}}\n\
             targets:\n\
             - {{target: a.owl, needs: [a.txt, b.txt]}}\n\
             - {{target: a.tsv, input: b.txt, needs: [a.txt, b.txt]}}\n\
             - target: a.txt\n\
             \x20 steps:\n\
             \x20 - [{{op: copy-file, src: [b.txt], dst: c.txt}}]\n\
             \x20 - - {{op: copy-file, src: [c.txt], dst: d.txt}}\n\
             \x20   - {{op: touch, paths: [a.txt]}}\n\
             \x20 - [\"cut -f1 src/ontology/d.txt | sort > e.txt\"]\n\
             \x20 - [{{op: shell, command: \"yq . e.txt > a.txt\", requires: [yq]}}]\n\
             - {{target: b.owl, needs: [a.txt], input: null}}\n"
        );
        std::fs::write(&path, &text).unwrap();
        let spec = load(&path).unwrap();
        let held = serde_json::to_value(&spec).unwrap();
        let copy = |src: &str, dst: &str| serde_json::json!({ "op": "copy-file", "src": [src], "dst": dst });
        assert_eq!(
            held["targets"],
            serde_json::json!([
                { "target": "a.owl", "input": "a.txt", "needs": ["a.txt", "b.txt"] },
                { "target": "a.tsv", "input": "b.txt", "needs": ["a.txt", "b.txt"] },
                { "target": "a.txt", "steps": [
                    copy("b.txt", "c.txt"),
                    { "op": "next-line" },
                    copy("c.txt", "d.txt"),
                    { "op": "touch", "paths": ["a.txt"] },
                    { "op": "next-line" },
                    // A command line is as a shell has it, whatever a word of it looks like.
                    { "op": "shell", "command": "cut -f1 src/ontology/d.txt | sort > e.txt" },
                    { "op": "next-line" },
                    { "op": "shell", "command": "yq . e.txt > a.txt", "requires": ["yq"] },
                ] },
                { "target": "b.owl", "needs": ["a.txt"] },
            ])
        );
        let import = |id: &str, prefix: &str, source: &str| {
            let of_prefix = [format!("http://purl.obolibrary.org/obo/{prefix}_")];
            serde_json::json!({
                "id": id,
                "source": source,
                "output": format!("imports/{id}_import.owl"),
                "steps": [{ "op": "remove-terms", "axioms": ["external"], "base_iri": of_prefix }],
            })
        };
        let mut cl = import("cl", "CL", "../cl.owl");
        cl["mirror_inputs"] = serde_json::json!(["cl_version.txt"]);
        let ro = import("ro", "RO", "http://purl.obolibrary.org/obo/ro/releases/2025/ro-base.owl");
        assert_eq!(held["imports"], serde_json::json!([ro, cl]));
        save(&spec, &path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        std::fs::remove_file(&path).unwrap();
    }

    /// A target's input is told by what its needs are, and not by how a file spells them.
    #[test]
    fn a_need_that_is_only_waited_for_is_no_input_however_it_is_spelled() {
        let path = crate::scratch::dir().join("waited-for.yaml");
        let text = "id: x\nversion: 1a\nuse_builtin_rules: false\n\
                    targets:\n- {target: a.txt, needs: [./made.txt, ./b.txt], order_only: [made.txt], steps: [touch a.txt]}\n";
        std::fs::write(&path, text).unwrap();
        let spec = load(&path).unwrap();
        assert_eq!(spec.targets[0].input.as_deref(), Some("b.txt"));
        std::fs::remove_file(&path).unwrap();
    }

    /// A step that says where a line of a recipe ends is a list's to say.
    #[test]
    fn a_line_of_a_recipe_is_a_list_alone() {
        let path = crate::scratch::dir().join("lines.yaml");
        let of = |steps: &str| {
            let text = format!(
                "id: x\nversion: 1a\nuse_builtin_rules: false\n\
                 targets:\n- target: a.txt\n  steps: {steps}\n"
            );
            std::fs::write(&path, text).unwrap();
            load(&path).err().map(|e| format!("{e:#}")).unwrap_or_default()
        };
        assert_eq!(of("[[{op: relax}], [{op: relax}]]"), "");
        assert!(of("[{op: relax}, {op: next-line}, {op: relax}]").contains("next-line"));
        assert!(of("[[{op: relax}], {op: relax}]").contains("a list for each"), "{}", of("[[{op: relax}], {op: relax}]"));
        std::fs::remove_file(&path).unwrap();
    }

    /// A version stated in terms of the day or the clock is resolved before it
    /// is put in place, so the plan's own version and every string built from it
    /// carry the same one.
    #[test]
    fn a_version_stated_by_the_day_or_the_clock_is_bound_resolved() {
        let mut plan = Plan::default();
        plan.ontology_iri = "http://example.org/x/{version}".to_string();
        for (stated, resolved) in [("{clock:%Y%m%d}", "20010203"), ("v{today}", "v2001-02-04")] {
            plan.version = stated.to_string();
            let bound =
                bind_version(&plan, Some(stated), Some("2001-02-04"), Some("2001-02-03T04:05"), Path::new(".")).unwrap();
            assert_eq!(bound.version, resolved);
            assert_eq!(bound.ontology_iri, format!("http://example.org/x/{resolved}"));
        }
    }

    /// A version that has a shell run a command is that in a line a shell reads, whoever gives
    /// it. What takes it as text keeps the reference, by which its target is refused.
    #[test]
    fn a_version_that_holds_a_command_is_put_in_place_for_a_shell_alone() {
        let file = "id: x\nversion: '`cat day.txt`'\nuse_builtin_rules: false\n\
                    targets:\n- target: a.owl\n  steps: [{op: shell, command: 'echo {version} > day'}, {op: annotate, version_iri: 'http://x.org/{version}'}]\n";
        let plan = serde_yaml::from_str::<OwlmakeSpec>(file).unwrap().into_plan(Path::new("."));
        let bound = |version: &str| {
            let bound = bind_version(&plan, Some(version), Some("2001-02-04"), None, Path::new(".")).unwrap();
            serde_json::to_string(&OwlmakeSpec::from_plan(&bound).targets).unwrap()
        };
        for version in ["`cat day.txt`", "$(date)"] {
            let targets = bound(version);
            assert!(targets.contains(&format!("echo {version} > day")), "{targets}");
            assert!(targets.contains("http://x.org/{version}"), "{targets}");
        }
        assert!(bound("5").contains("http://x.org/5"));
    }

    /// A plan that stamps one file's contents as its version, and fetches from
    /// the address another holds: the shape EFO's release and its MONDO mirror
    /// have between them.
    fn plan_reading_two_files() -> Plan {
        use crate::build::recipe::FileOp;
        use crate::plan::step::{AnnotateSpec, Op};
        let target = |target: &str, steps: Vec<Step>| ArtefactPlan {
            target: target.to_string(),
            input: None,
            needs: vec![],
            order_only: vec![],
            steps,
            gaps: vec![],
            absent: Vec::new(),
            missing_rule: false,
            side_effect_only: false,
            stdout_file: None,
            made_by: None,
            own_rule: None,
            by_pattern: None,
            always: false,
            phony: false,
            terminal: false,
            not_for: Vec::new(),
            made_with: Vec::new(),
            only_for: None,
            own_variables: Default::default(),
            not_written_as: Default::default(),
            stem_values: Vec::new(),
            if_one_file: Vec::new(),
            recipe_variables: Default::default(),
            intermediate: false,
            branches: vec![],
        };
        let mut plan = Plan::default();
        plan.id = "x".to_string();
        plan.version = "{today}".to_string();
        plan.artefacts = vec![target(
            "x.owl",
            vec![Step::Op(Op::Annotate(AnnotateSpec {
                version_iri: Some("http://example.org/x/releases/v{file:version.txt}/x.owl".to_string()),
                annotations: vec![("owl:versionInfo".to_string(), "{file:version.txt}".to_string())],
                ..Default::default()
            }))],
        )];
        plan.prerequisites = vec![target(
            "mirror/up.owl",
            vec![Step::File(FileOp::Fetch {
                url: "{file:pin.txt}".to_string(),
                dst: "mirror/up.owl".to_string(),
                coding: crate::io::Coding::AsSent,
                headers: Vec::new(),
                form: Vec::new(),
                server_time: false,
                create_dirs: false,
                netrc: Default::default(),
                limits: Default::default(),
            })],
        )];
        plan
    }

    /// The file a plan stamps as its version is its version file, and every
    /// reference to what it holds becomes a reference to the version; a file it
    /// reads for anything else stays a reference to that file.
    #[test]
    fn the_file_stamped_as_the_version_is_referred_to_as_the_version() {
        let plan = plan_reading_two_files();
        assert_eq!(stamped_version_file(&plan).as_deref(), Some("version.txt"));
        let referred = refer_to_version(&plan, "version.txt", Path::new(".")).unwrap().expect("it refers to the file");
        let text = serde_yaml::to_string(&OwlmakeSpec::from_plan(&referred)).unwrap();
        assert!(text.contains("version_iri: http://example.org/x/releases/v{version}/x.owl"), "{text}");
        assert!(text.contains("value: '{version}'"), "{text}");
        assert!(text.contains("url: '{file:pin.txt}'"), "{text}");
        assert!(!text.contains("{file:version.txt}"), "{text}");
        assert_eq!(referred.version, "{today}", "the default version is what the references are to");
        // Nothing refers to the file any more, and nothing is stamped from one.
        assert!(refer_to_version(&referred, "version.txt", Path::new(".")).unwrap().is_none());
        assert_eq!(stamped_version_file(&referred), None);

        // Two files stamped: neither is THE version.
        let mut two = plan_reading_two_files();
        two.prerequisites[0].steps.push(Step::Op(crate::plan::step::Op::Annotate(crate::plan::step::AnnotateSpec {
            version_iri: Some("http://example.org/up/{file:pin.txt}".to_string()),
            ..Default::default()
        })));
        assert_eq!(stamped_version_file(&two), None);
    }

    /// A run starts with a reference to a file in a step as the plan states it: the
    /// step's target reads the file when its turn comes, and a build of another asks
    /// nothing of it. One outside the steps is bound then, and fails the run by the
    /// file's name where that is not there; and a version made of what a file holds
    /// is bound, or stays the reference it is.
    #[test]
    fn a_reference_to_a_file_is_bound_as_a_run_starts_only_outside_the_steps() {
        let dir = crate::scratch::dir().join("bind_files");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("version.txt"), "3.96.0\n").unwrap();
        std::fs::write(dir.join("needed.txt"), "a.owl\n\n").unwrap();
        let mut plan = plan_reading_two_files();
        plan.artefacts[0].needs = vec!["{file:needed.txt}".to_string()];
        let bound = |version: &str| bind_version(&plan, Some(version), None, None, &dir);

        let run = bound("9").unwrap();
        let text = serde_yaml::to_string(&OwlmakeSpec::from_plan(&run)).unwrap();
        assert_eq!(run.artefacts[0].needs, ["a.owl"]);
        assert!(text.contains("url: '{file:pin.txt}'"), "{text}");
        assert_eq!(bound("v{file:version.txt}").unwrap().version, "v3.96.0");
        assert_eq!(bound("v{file:nosuch.txt}").unwrap().version, "v{file:nosuch.txt}");

        std::fs::remove_file(dir.join("needed.txt")).unwrap();
        let Err(e) = bound("9") else { panic!("a missing file bound") };
        let message = format!("{e:#}");
        assert!(message.contains("needed.txt") && message.contains("cannot be read"), "{message}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every way a plan reads its version file is a reference to the version: what a
    /// command line's shell would read between backticks, and what a capture that
    /// does nothing else prints. The captures left are numbered as they then stand.
    #[test]
    fn what_reads_the_version_file_is_a_reference_to_the_version() {
        let mut plan = plan_reading_two_files();
        let capture = |command: &str| crate::plan::step::Capture {
            command: command.to_string(),
            words: Vec::new(),
            on_demand: false,
            requires: Vec::new(),
            as_assignment: None,
            expanded: false,
            strip: false,
            word: false,
            single_quoted: false,
            prints_nothing: false,
            given_by_command_line: false,
            message: None,
            under: Default::default(),
            given: Vec::new(),
            environment: Default::default(),
        };
        plan.captures = vec![("REL".into(), capture("cat version.txt")), ("ID".into(), capture("cat id.txt"))];
        let line = "echo {capture:1} {capture:2} {capture:3} {capture:REL} {capture:ID} `cat version.txt` '`cat version.txt`'";
        plan.prerequisites[0].steps = vec![
            Step::Capture { commands: vec![capture("date"), capture("cat version.txt"), capture("ls")] },
            Step::MayFail(vec![Step::Shell { command: line.to_string(), requires: Vec::new(), not_started_in_dry_run: false }].into()),
        ];
        let referred = refer_to_version(&plan, "version.txt", Path::new(".")).unwrap().expect("it refers to the file");
        assert_eq!(referred.captures.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["ID"]);
        let [Step::Capture { commands }, Step::MayFail(steps)] = &referred.prerequisites[0].steps[..] else {
            panic!("{:?}", referred.prerequisites[0].steps)
        };
        assert_eq!(commands.iter().map(|c| c.command.as_str()).collect::<Vec<_>>(), ["date", "ls"]);
        let [Step::Shell { command, .. }] = &steps[..] else { panic!("{steps:?}") };
        assert_eq!(
            command,
            "echo {capture:1} {version} {capture:2} {version} {capture:ID} {version} '`cat version.txt`'"
        );
    }

    /// A fetch's request headers and form survive the plan file. The file a
    /// form field reads is a path the plan names, from the directory the build runs in
    /// as every declared path is; a header, a field's name and a field's value are
    /// text, written as they are.
    #[test]
    fn a_fetch_with_a_form_survives_the_plan_file() {
        use crate::build::recipe::{FileOp, FormField};
        let dir = crate::scratch::dir().join("fetch_form");
        std::fs::create_dir_all(dir.join("src/ontology")).unwrap();
        let headers = vec!["Accept: text/turtle".to_string()];
        let form = vec![
            FormField { name: "query".into(), value: None, file: Some("tmp/q.sparql".into()) },
            FormField { name: "data.ttl".into(), value: Some("g/data.ttl".into()), file: None },
        ];
        let limits = crate::io::Limits {
            tries: Some(5),
            time: Some(std::time::Duration::from_secs(200)),
            connect: Some(std::time::Duration::from_millis(1500)),
            ..Default::default()
        };
        let mut plan = plan_reading_two_files();
        plan.prerequisites[0].steps = vec![Step::File(FileOp::Fetch {
            url: "https://example.org/sparql/".into(),
            dst: "tmp/q.ttl".into(),
            coding: crate::io::Coding::AsSent,
            headers: headers.clone(),
            form: form.clone(),
            server_time: true,
            create_dirs: true,
            netrc: crate::io::Netrc::Sent,
            limits,
        })];
        let path = dir.join("owlmake.yaml");
        save(&OwlmakeSpec::from_plan(&plan), &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for written in [
            "dst: tmp/q.ttl",
            "file: tmp/q.sparql",
            "name: data.ttl",
            "value: g/data.ttl",
            "Accept: text/turtle",
            "server_time: true",
            "create_dirs: true",
            "netrc: sent",
            "limits: {tries: 5, time: 200, connect: 1.5}",
        ] {
            assert!(text.contains(written), "{written}:\n{text}");
        }
        let back = load(&path).unwrap().into_plan(&dir.join("src/ontology"));
        let Some(Step::File(FileOp::Fetch {
            headers: h,
            form: f,
            dst,
            server_time: true,
            create_dirs: true,
            netrc: crate::io::Netrc::Sent,
            limits: l,
            ..
        })) = back
            .prerequisites
            .iter()
            .find(|p| p.target == "mirror/up.owl")
            .and_then(|p| p.steps.first())
        else {
            panic!("the fetch did not come back as one")
        };
        assert_eq!((h, f, dst.as_str(), l), (&headers, &form, "tmp/q.ttl", &limits));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A command that may fail is one step, holding the steps it is made of in
    /// order, and it survives a round trip through the plan file.
    #[test]
    fn a_command_that_may_fail_is_written_with_the_steps_it_is_made_of() {
        use crate::plan::step::Op;
        let steps = vec![
            Step::Boundary { input: Some("a.owl".into()), catalog: Some("other.xml".into()) },
            Step::Op(Op::Merge {
                inputs: vec!["a.owl".into(), "b.owl".into()],
                inputs_matching: Vec::new(),
                collapse_import_closure: None,
                include_annotations: false,
                annotate_defined_by: false,
                annotate_derived_from: false,
                catalog: None,
            }),
            Step::Op(Op::Write { path: "out.owl".into() }),
        ];
        let step = Step::MayFail(crate::plan::step::Tolerated { steps, marked: true });

        let yaml = serde_yaml::to_string(&StepSpec::from_step(&step)).unwrap();
        assert!(yaml.contains("op: may-fail"), "the command is one step that may fail: {yaml}");
        assert!(yaml.contains("marked: true"), "the mark of its line is what lets it fail: {yaml}");
        for op in ["op: boundary", "op: merge", "op: write"] {
            assert!(yaml.contains(op), "`{op}` is not among the command's steps: {yaml}");
        }

        let back: StepSpec = serde_yaml::from_str(&yaml).unwrap();
        assert!(
            matches!(back.into_step(), Step::MayFail(cmd) if cmd.marked && matches!(
                cmd.as_slice(),
                [Step::Boundary { .. }, Step::Op(Op::Merge { .. }), Step::Op(Op::Write { .. })]
            )),
            "a plan that says may-fail reads back as one command of the same steps"
        );
    }

    /// An import entry either states its whole pipeline (and with it its source
    /// and output) or says `extends` and appends steps to the standard one —
    /// `check` refuses the shapes in between, where the plan would silently
    /// build less than the file says.
    #[test]
    fn an_import_entry_is_whole_or_extends() {
        let yaml = |imports: &str| -> OwlmakeSpec {
            serde_yaml::from_str(&format!("id: tiny
imports:
{imports}")).unwrap()
        };
        let extends_no_steps = yaml("- id: ncit
  extends: true
");
        let err = extends_no_steps.check().unwrap_err().to_string();
        assert!(err.contains("no `steps` to append"), "{err}");

        let whole_without_source = yaml("- id: ncit
  output: imports/ncit_import.owl
");
        let err = whole_without_source.check().unwrap_err().to_string();
        assert!(err.contains("states no `source`"), "{err}");

        let extends: OwlmakeSpec = yaml(
            "- id: ncit
  extends: true
  steps:
  - op: remove-terms
    terms:
    - oboInOwl:SubsetProperty
    selects:
    - children
",
        );
        extends.check().expect("an extending entry with steps is well-formed");

        let mut own_build = yaml("- id: ncit
  extends: true
  steps:
  - op: relax
");
        own_build.use_builtin_rules = false;
        own_build.version = "2026-01-01".into();
        let err = own_build.check().unwrap_err().to_string();
        assert!(err.contains("no standard"), "{err}");
    }

    /// A target `made_by` another is refused where it states steps, or names one the file
    /// states no steps for, each in one plain sentence.
    #[test]
    fn a_target_made_by_another_is_refused_in_one_sentence() {
        for (target, says) in [
            ("{target: a, made_by: z, needs: [z], steps: [{op: relax}]}", "states steps of its own: the file"),
            ("{target: a, made_by: z, needs: [c]}", "states no target `z` with steps"),
        ] {
            let file: OwlmakeSpec = serde_yaml::from_str(&format!("id: tiny\ntargets: [{target}]\n")).unwrap();
            let said = file.check().expect_err(target).to_string();
            assert!(said.contains(says) && !said.contains("  "), "{target}: {said}");
        }
    }

    /// A target of several rules says which of them each of its steps and each of its
    /// `needs` is for, and is refused in one plain sentence where it does not.
    #[test]
    fn a_target_of_several_rules_says_what_each_is_for() {
        let check = |of_target: &str| -> Result<(), String> {
            let file: OwlmakeSpec =
                serde_yaml::from_str(&format!("id: tiny\ntargets: [{{target: a, {of_target}}}]\n")).unwrap();
            file.check().map_err(|e| e.to_string())
        };
        let step = "{op: touch, paths: [a]}";
        let taken = format!("needs: [b, c, d], order_only: [d], steps: [{{op: rule, needs: [b, c]}}, {step}, {{op: rule, needs: [c, d], order_only: [d]}}, {step}]");
        check(&taken).unwrap();
        for (refused, says) in [
            (format!("needs: [b], steps: [{step}, {{op: rule, needs: [b]}}, {step}]"), "steps before its first `rule`"),
            (format!("needs: [b, c], steps: [{{op: rule, needs: [b]}}, {step}]"), "needs `c` and none of its rules"),
            (format!("needs: [b], steps: [{{op: rule, needs: [b, c]}}, {step}]"), "lists `c`, and it is not among the `needs`, which"),
            (
                format!("needs: [b, c], steps: [{{op: rule, needs: [b, c], order_only: [z]}}, {step}]"),
                "lists `z`, and it is not among the `needs` of that rule",
            ),
        ] {
            let said = check(&refused).expect_err(&refused);
            assert!(said.contains(says) && !said.contains("  "), "{refused}: {said}");
        }
    }

    /// An entry that `extends` is refused, by name, where it says what nothing
    /// would read: a target adds `needs` or is released, and an import adds
    /// `steps`.
    #[test]
    fn an_entry_that_extends_says_no_more_than_is_read() {
        let check = |entry: &str| -> Result<(), String> {
            let file: OwlmakeSpec = serde_yaml::from_str(&format!("id: tiny\n{entry}\n")).unwrap();
            file.check().map_err(|e| e.to_string())
        };
        for taken in [
            "targets: [{target: test, extends: true, needs: [x]}]",
            "targets: [{target: test, extends: true, needs: [x, tmp], order_only: [tmp], when: [imports]}]",
            "targets: [{target: tiny-base.owl, extends: true, artefact: true}]",
            "targets: [{target: 'd-{stem}', extends: true, side_effect_only: true, steps: [{op: touch, paths: [a]}]}]",
            "imports: [{id: ro, extends: true, steps: [{op: relax}]}]",
        ] {
            check(taken).unwrap_or_else(|e| panic!("{taken}: {e}"));
        }
        for (refused, named) in [
            (
                "targets: [{target: test, extends: true, needs: [x], side_effect_only: true, stdout_file: q}]",
                "target `test` says `extends` and also `side_effect_only`, `stdout_file`",
            ),
            ("targets: [{target: test, extends: true, needs: [x], steps: [{op: relax}]}]", "`steps`"),
            ("targets: [{target: test, extends: true, needs: [x], input: x, always: true}]", "`input`, `always`"),
            ("targets: [{target: test, extends: true, when: [imports]}]", "also `when`"),
            (
                "imports: [{id: ro, extends: true, steps: [{op: relax}], source: 'http://example.org/ro.owl'}]",
                "import `ro` says `extends` and also `source`",
            ),
            ("imports: [{id: ro, extends: true, steps: [{op: relax}], mirror_steps: [{op: relax}]}]", "`mirror_steps`"),
        ] {
            let said = check(refused).expect_err(refused);
            assert!(said.contains(named), "{refused}: {said}");
        }
    }

    /// A pattern target is one for every name of its shape: `check` refuses
    /// one that says it is a release artefact, one that says it is used beside
    /// the standard one and does nothing or has none, and one whose name holds
    /// the stem twice. That its rule is defined again is said only of one that
    /// stands in place of a standard one.
    #[test]
    fn a_pattern_target_is_no_one_target() {
        let yaml = |targets: &str| -> OwlmakeSpec {
            serde_yaml::from_str(&format!("id: tiny\ntargets:\n{targets}")).unwrap()
        };
        let plain = yaml("- target: diffr-{stem}\n  steps:\n  - {op: shell, command: 'diff {stem}'}\n");
        plain.check().expect("a pattern target with steps is well-formed");
        for (says, refused) in [
            ("  artefact: true\n", "says `artefact`"),
            ("  extends: true\n", "says `extends`"),
        ] {
            let err = yaml(&format!("- target: diffr-{{stem}}\n{says}")).check().unwrap_err().to_string();
            assert!(err.contains(refused), "{err}");
        }
        let beside = "- target: diffr-{stem}\n  extends: true\n  steps:\n  - {op: shell, command: 'diff {stem}'}\n";
        let mut file = yaml(beside);
        file.check().expect("a pattern target beside the standard one is well-formed");
        (file.use_builtin_rules, file.version) = (false, "1".into());
        let err = file.check().unwrap_err().to_string();
        assert!(err.contains("no standard target"), "{err}");
        let again = "- target: diffr-{stem}\n  defined_again: true\n  steps:\n  - {op: shell, command: 'diff {stem}'}\n";
        let mut file = yaml(again);
        file.check().expect("a pattern target whose rule is defined again is well-formed");
        (file.use_builtin_rules, file.version) = (false, "1".into());
        let own_build = file.check().unwrap_err().to_string();
        let beside = yaml(&again.replace("defined_again", "extends: true\n  defined_again")).check().unwrap_err().to_string();
        let of_one_name = yaml("- target: diffr\n  defined_again: true\n").check().unwrap_err().to_string();
        for (err, why) in [
            (own_build, "does not use the standard build's rules"),
            (beside, "says `extends`"),
            (of_one_name, "only a target whose name holds `{stem}` may"),
        ] {
            assert!(err.contains("says `defined_again`") && err.contains(why), "{err}");
        }
        let err = yaml("- target: d-{stem}-{stem}\n").check().unwrap_err().to_string();
        assert!(err.contains("more than once"), "{err}");
    }

    /// A file states each value a pattern target computes from its name before what
    /// refers to it, and states none that nothing refers to.
    #[test]
    fn what_a_pattern_target_computes_is_stated_and_referred_to() {
        let check = |target: &str, values: &str, command: &str| -> Result<()> {
            let file = format!(
                "id: tiny\ntargets:\n- target: '{target}'\n  stem_values: [{values}]\n  steps:\n  - {{op: shell, command: '{command}'}}\n"
            );
            serde_yaml::from_str::<OwlmakeSpec>(&file).unwrap().check()
        };
        let folder = "{op: folder, of: '{stem}'}";
        let of_the_folder = "{op: file_name, of: '{stem:1}'}";
        check("by-{stem}", &format!("{folder}, {of_the_folder}"), "echo {stem:2}").expect("each is referred to");
        for (target, values, command, refused) in [
            ("by-name", folder, "echo {stem:1}", "its name holds none"),
            ("by-{stem}", folder, "echo {stem:2}", "it refers to `{stem:2}`, and states 1"),
            ("by-{stem}", folder, "echo {stem}", "nothing refers to `{stem:1}`"),
            ("by-{stem}", of_the_folder, "echo {stem:1}", "which is not stated before it"),
            ("by-{stem}", "{op: look_up, of: '{stem}', values: {}, variable: TAXON}", "echo {stem:1}", "with `{of}` where"),
        ] {
            let err = check(target, values, command).unwrap_err().to_string();
            assert!(err.contains(refused), "{values}: {err}");
        }
    }

    /// A path a pattern target makes of a value is spelled as any path is; a value that
    /// is the whole of one stands as it is, and so do the texts it is computed from,
    /// which are the build's own.
    #[test]
    fn spells_a_path_that_holds_a_computed_value() {
        let mut held = serde_json::json!({
            "stem_values": [{ "op": "file_name", "of": "./tmp/{stem}.owl" }],
            "needs": ["{stem:1}", "./tmp/{stem:1}.owl", "tmp/../tmp/{stem}.owl"],
        });
        spell_paths(&mut held, Path::new("/repo/src/ontology"));
        let spelled = serde_json::json!({
            "stem_values": [{ "op": "file_name", "of": "./tmp/{stem}.owl" }],
            "needs": ["{stem:1}", "tmp/{stem:1}.owl", "tmp/{stem}.owl"],
        });
        assert_eq!(held, spelled);
    }

    /// A path has one spelling, from the directory the build runs in, and spelling it
    /// again changes nothing: so a plan, its file and the plan read from the file agree.
    #[test]
    fn a_path_is_spelled_one_way() {
        let exec = Path::new("repo/src/ontology");
        for (written, spelled) in [
            ("./mondo.owl", "mondo.owl"),
            ("mondo.owl", "mondo.owl"),
            ("imports/../mondo.owl", "mondo.owl"),
            ("a/./b.txt", "a/b.txt"),
            ("./tmp", "./tmp"),
            ("./tmp/", "tmp/"),
            ("../patterns/data/default/x.ofn", "../patterns/data/default/x.ofn"),
            ("src/ontology/../patterns/x.ofn", "src/patterns/x.ofn"),
            ("./../scripts/check.py", "../scripts/check.py"),
            ("../../mappings", "../../mappings"),
            ("../..", "../.."),
            ("../../docs/terms.md", "../../docs/terms.md"),
        ] {
            let once = path_spelled(written, exec).unwrap_or_else(|| written.to_string());
            assert_eq!(once, spelled, "`{written}`");
            let again = path_spelled(&once, exec).unwrap_or_else(|| once.clone());
            assert_eq!(again, once, "`{written}`, spelled twice");
        }
    }

    /// A value naming both `../X` and `../X.tmp.obo` has each spelled exactly once: a
    /// sequence of `String::replace` calls would rewrite the one inside the replacement
    /// it had just produced for the other.
    #[test]
    fn spells_a_token_that_is_a_prefix_of_another_once() {
        let onto = Path::new("/repo/src/ontology");
        assert_eq!(
            paths_spelled("../ontology/../a.obo.tmp.obo ../ontology/../a.obo", onto),
            "../a.obo.tmp.obo ../a.obo"
        );
        // A quoted region is one word, not three path-shaped fragments.
        assert_eq!(
            paths_spelled("sed -i 's/  */ /g' ./reports/mondo_release_diff.md", onto),
            "sed -i 's/  */ /g' reports/mondo_release_diff.md"
        );
    }

    /// What is made for each file a pattern names is spelled with the rest: the pattern
    /// and the names it leaves out by their directory, and a text made from a name's
    /// last part as the path it is.
    #[test]
    fn spells_a_pattern_and_what_is_made_from_its_names() {
        let mut held = serde_json::json!({
            "needs": [
                { "each": "./../patterns/default/*.tsv", "except": ["../ontology/../patterns/default/skip.tsv"], "as": "{each:path}" },
                { "each": "../patterns/default/*.tsv", "as": "../ontology/../patterns/dosdp-patterns/{each:stem}.yaml" },
                { "each": "./*.md", "excluding": ["draft"], "as": ["-i", "./tmp/{each:file}"] },
                { "each": "./hp-*.tsv", "as": "../ontology/made/{each:match}.txt" },
                { "each": "{param:TSV}", "as": "{each:path}" },
                { "each": "{words:./names.txt}", "as": ["{each:path}", "{each:path}.txt", "../made/{each:path}.tsv", "--name {each:path}"] },
            ],
            "input": { "each": "../../docs/./*.md", "first": true, "as": "{each:path}" },
        });
        let spelled = serde_json::json!({
            "needs": [
                { "each": "../patterns/default/*.tsv", "except": ["../patterns/default/skip.tsv"], "as": "{each:path}" },
                { "each": "../patterns/default/*.tsv", "as": "../patterns/dosdp-patterns/{each:stem}.yaml" },
                { "each": "*.md", "excluding": ["draft"], "as": ["-i", "tmp/{each:file}"] },
                { "each": "hp-*.tsv", "as": "made/{each:match}.txt" },
                { "each": "{param:TSV}", "as": "{each:path}" },
                { "each": "{words:names.txt}", "as": ["{each:path}", "{each:path}.txt", "../made/{each:path}.tsv", "--name {each:path}"] },
            ],
            "input": { "each": "../../docs/*.md", "first": true, "as": "{each:path}" },
        });
        spell_paths(&mut held, Path::new("/repo/src/ontology"));
        assert_eq!(held, spelled);
    }

    /// **Every path in the plan file is from the directory the build runs in — and
    /// `load` must give back exactly what `save` was handed.**
    ///
    /// `plan_survives_a_spec_round_trip` goes `from_plan(…).into_plan(…)` in memory and
    /// touches neither. A path that did not come back would build into another folder
    /// and exit 0, and `../..`, which is EFO's `RELEASEDIR`, would publish the release
    /// into the ontology directory instead of the repository root.
    ///
    /// The fixture names, deliberately: a target under a directory that does NOT
    /// exist, `../..` as a copy destination, a bare filename, a path outside the
    /// repo in a recorded variable, a phony target that must not be touched, and
    /// an IRI.
    #[test]
    fn every_path_survives_a_save_and_load_unchanged() {
        use crate::plan::step::{Op, Step};

        let base = crate::scratch::dir().join("planpaths");
        let onto = base.join("src/ontology");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&onto).unwrap();
        // NOTE: `build/` is deliberately NOT created — that is the whole point.

        // A remove's term files are paths; the text of its
        // `--drop-axiom-annotations` is not, `/` and all.
        let remove = crate::plan::step::SelectionSpec {
            term_files: vec!["imports/x_terms.txt".into()],
            exclude_term_files: vec!["exclude.txt".into()],
            drop_axiom_annotations: vec!["oboInOwl:source=ZFIN curators/2020".into()],
            ..Default::default()
        };
        let artefact = ArtefactPlan {
            target: "build/tiny.owl".into(),
            input: Some("tiny-edit.owl".into()),
            needs: vec!["tiny-edit.owl".into(), "components/c.owl".into()],
            order_only: vec![],
            steps: vec![
                Step::Op(Op::plain_merge(vec!["tiny-edit.owl".into()])),
                Step::Op(Op::Remove(remove.clone())),
            ],
            gaps: vec![],
            absent: Vec::new(),
            missing_rule: false,
            side_effect_only: false,
            stdout_file: None,
            made_by: None,
            own_rule: None,
            by_pattern: None,
            always: false,
            phony: false,
            terminal: false,
            not_for: Vec::new(),
            made_with: Vec::new(),
            only_for: None,
            own_variables: Default::default(),
            not_written_as: Default::default(),
            stem_values: Vec::new(),
            if_one_file: Vec::new(),
            recipe_variables: Default::default(),
            intermediate: false,
            branches: vec![],
        };
        let release = ArtefactPlan {
            target: "release".into(),
            input: None,
            needs: vec!["build/tiny.owl".into()],
            order_only: vec![],
            steps: vec![Step::File(crate::build::recipe::FileOp::Copy {
                src: vec!["build/tiny.owl".into()],
                dst: "../..".into(),
                recursive: false,
                relative: false,
                rsync: false,
            })],
            gaps: vec![],
            absent: Vec::new(),
            missing_rule: false,
            side_effect_only: false,
            stdout_file: None,
            made_by: None,
            own_rule: None,
            by_pattern: None,
            always: false,
            phony: false,
            terminal: false,
            not_for: Vec::new(),
            made_with: Vec::new(),
            only_for: None,
            own_variables: Default::default(),
            not_written_as: Default::default(),
            stem_values: Vec::new(),
            if_one_file: Vec::new(),
            recipe_variables: Default::default(),
            intermediate: false,
            branches: vec![],
        };
        let plan = Plan {
            id: "tiny".into(),
            version: "1".into(),
            version_file: None,
            ontology_iri: "http://example.org/tiny.owl".into(),
            use_base_merging: false,
            exclude_iri_patterns: vec![],
            slme_individuals: None,
            imports: vec![],
            merged_import: Some("imports/merged_import.owl".into()),
            merged_import_iri: None,
            merged_import_shards: None,
            merged_import_shard_bytes: None,
            variables: [("ROBOT".to_string(), "../../bin/robot".to_string())]
                .into_iter()
                .collect(),
            component_gaps: vec![],
            prerequisites: vec![release],
            pattern_targets: vec![],
            artefacts: vec![artefact],
            default_targets: vec!["build/tiny.owl".into(), "release".into()],
            default_target_cases: vec![],
            stops: vec![],
            phony: vec!["release".into()],
            transient_targets: vec![],
            listed_on_the_way: vec![],
            transient_target_cases: vec![],
            delete_on_error: true,
            precious: vec!["src/ontology/imports/{stem}_import.owl".into()],
            captures: vec![],
            parameters: Default::default(),
            native_targets: vec![],
            edit_file: Some("tiny-edit.owl".into()),
            catalog_file: Some("catalog-v001.xml".into()),
            dosdp: None,
            emulate_odk_version: Some((1, 6, 0)),
            emulate_robot_version: Some((1, 9, 8)),
            strict: false,
            xml_entities: false,
            refresh_groups: vec![],
            gating_flags: Default::default(),
            switch_words: Default::default(),
            assigned: Default::default(),
            recipe_assignments: Vec::new(),
            exported: Default::default(),
            exported_cases: Vec::new(),
            run_options: Vec::new(),
            shell: Default::default(),
            switch_variables: Vec::new(),
            assigned_cases: Vec::new(),
        };

        let path = base.join("owlmake.yaml");
        save(&OwlmakeSpec::from_plan(&plan), &path).unwrap();

        // On disk, a path is what a command of the build calls it.
        let text = std::fs::read_to_string(&path).unwrap();
        for want in [
            "target: build/tiny.owl",
            "needs: [tiny-edit.owl, components/c.owl]",
            "catalog_file: catalog-v001.xml",
            "[imports/x_terms.txt]",
            "[exclude.txt]",
            "dst: \"../..\"",
            "oboInOwl:source=ZFIN curators/2020",
        ] {
            assert!(text.contains(want), "`{want}` is not in the file:\n{text}");
        }
        assert!(!text.contains("src/ontology/build"), "a path is not from the build's directory:\n{text}");
        // …and a phony target and an IRI are left exactly alone.
        assert!(text.contains("phony: [release]"), "a phony target was mangled:\n{text}");
        assert!(text.contains("http://example.org/tiny.owl"), "an IRI was mangled:\n{text}");

        let back = load(&path).unwrap().into_plan(&onto);
        assert_eq!(back.artefacts[0].target, plan.artefacts[0].target);
        assert_eq!(back.artefacts[0].input, plan.artefacts[0].input);
        assert_eq!(back.artefacts[0].needs, plan.artefacts[0].needs);
        match &back.artefacts[0].steps[..] {
            [Step::Op(Op::Merge { inputs, .. }), Step::Op(Op::Remove(back_remove))] => {
                assert_eq!(inputs, &vec!["tiny-edit.owl".to_string()], "a merge input did not survive");
                assert_eq!(back_remove, &remove, "a remove's options did not survive");
            }
            other => panic!("the merge and remove steps did not survive: {} step(s)", other.len()),
        }
        assert_eq!(back.edit_file, plan.edit_file);
        assert_eq!(back.catalog_file, plan.catalog_file);
        assert_eq!(back.default_targets, plan.default_targets);
        assert_eq!(back.phony, plan.phony);
        assert_eq!(back.variables, plan.variables, "a Makefile variable's path did not survive");
        match &back.prerequisites[0].steps[..] {
            [Step::File(crate::build::recipe::FileOp::Copy { src, dst, .. })] => {
                assert_eq!(src, &vec!["build/tiny.owl".to_string()]);
                assert_eq!(
                    dst, "../..",
                    "`cp … ../..` did not come back — the release would publish into the ontology dir"
                );
            }
            other => panic!("the copy step did not survive: {} step(s)", other.len()),
        }

        // And the spelling does not depend on what happens to be on disk: create
        // the directory that was missing and save again — byte-identical.
        std::fs::create_dir_all(onto.join("build")).unwrap();
        let second = base.join("owlmake2.yaml");
        save(&OwlmakeSpec::from_plan(&plan), &second).unwrap();
        assert_eq!(
            text,
            std::fs::read_to_string(&second).unwrap(),
            "the plan's bytes changed because a directory appeared"
        );

        std::fs::remove_dir_all(&base).ok();
    }

    /// A command, a message and a tool's argument vector are written as they run,
    /// in the build's working directory, and come back byte for byte.
    ///
    /// Only a declared path is spelled one way: a path inside free text can only be
    /// guessed at. UBERON's normalisation recipe names
    /// `../../src/ontology/imports/caro_import.owl`, which climbs out of the ontology
    /// directory and back in, and stands as it is. Nor may what is written depend on
    /// what is on disk: EFO's qc steps name `build/efo.owl`, and `build/` exists only
    /// once the ontology has built.
    /// A rule that makes a file for each of several names is one target for
    /// each in a plan, and the file states them once: the names, and the
    /// target made for one. Reading the file gives the targets back, in the
    /// order of their names, wherever the others stand among them.
    #[test]
    fn targets_made_for_several_names_are_stated_once_and_read_back() {
        let base = crate::scratch::dir().join("names");
        std::fs::create_dir_all(&base).unwrap();
        let terms = |name: &str| {
            serde_json::json!({
                "target": format!("imports/{name}_terms.txt"),
                "needs": ["imports/seed.txt"],
                "steps": [{
                    "op": "shell",
                    "command": format!("grep -hi {name} imports/seed.txt > imports/{name}_terms.txt"),
                    "requires": ["grep"]
                }],
                "intermediate": true
            })
        };
        let spec: OwlmakeSpec = serde_json::from_value(serde_json::json!({
            "min_owlmake_version": PLAN_FORMAT_MIN_VERSION,
            "emulate_odk_version": crate::odk::builtin::BEHAVIOUR_SET,
            "id": "tiny",
            "targets": [
                terms("bfo"),
                { "target": "imports/bfo_terms_combined.txt", "needs": ["imports/bfo_terms.txt"] },
                terms("chebi"),
                terms("cl"),
                { "target": "tiny.owl", "needs": ["imports/cl_terms.txt"], "artefact": true },
            ],
        }))
        .unwrap();

        let path = base.join("owlmake.yaml");
        save(&spec, &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("- each: [bfo, chebi, cl]\n  as:\n    target: imports/{each:name}_terms.txt\n"),
            "the three term files are not stated once:\n{text}"
        );
        assert_eq!(text.matches("op: shell").count(), 1, "the rule is stated more than once:\n{text}");
        let back = load(&path).unwrap();
        assert_eq!(
            serde_json::to_value(&back.targets).unwrap(),
            serde_json::to_value(&spec.targets).unwrap(),
            "the targets did not come back as they were"
        );

        std::fs::remove_dir_all(&base).ok();
    }

    /// A file states of an import's `product` what the repository says of it,
    /// and none of the fields it says nothing in; read back, it is the same
    /// product.
    #[test]
    fn an_import_product_states_only_what_it_says() {
        let base = crate::scratch::dir().join("product");
        std::fs::create_dir_all(&base).unwrap();
        let import = |id: &str, product: serde_json::Value| {
            serde_json::json!({
                "id": id,
                "source": format!("http://purl.obolibrary.org/obo/{id}.owl"),
                "output": format!("imports/{id}_import.owl"),
                "steps": [{ "op": "convert", "format": "ofn" }],
                "product": product
            })
        };
        let spec: OwlmakeSpec = serde_json::from_value(serde_json::json!({
            "min_owlmake_version": PLAN_FORMAT_MIN_VERSION,
            "emulate_odk_version": crate::odk::builtin::BEHAVIOUR_SET,
            "id": "tiny",
            "imports": [
                import("cl", serde_json::json!({ "id": "cl", "mirror_type": "custom" })),
                import("go", serde_json::json!({ "id": "go", "base_iris": ["http://purl.obolibrary.org/obo/GO"], "is_large": true })),
            ],
        }))
        .unwrap();
        let path = base.join("owlmake.yaml");
        save(&spec, &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("{id: cl, product: {id: cl, mirror_type: custom}}\n"), "{text}");
        for unsaid in ["mirror_from", "make_base", "use_base"] {
            assert!(!text.contains(unsaid), "`{unsaid}` says nothing of either import:\n{text}");
        }
        let back = load(&path).unwrap();
        let products = |spec: &OwlmakeSpec| spec.imports.iter().map(|i| i.product.clone().unwrap()).collect::<Vec<_>>();
        assert_eq!(products(&back), products(&spec));

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn free_text_is_written_as_it_runs() {
        let base = crate::scratch::dir().join("freetext");
        let onto = base.join("src/ontology");
        let _ = std::fs::remove_dir_all(&base);
        // The directories the commands climb into exist, as they do in the
        // repository; `build/` does not.
        std::fs::create_dir_all(onto.join("imports")).unwrap();
        std::fs::create_dir_all(base.join("src/scripts")).unwrap();

        let norm = "sh ../scripts/norm_rdfxml.sh ../../src/ontology/imports/caro_import.owl \
                    src/ontology/imports/fbbt_import.owl";
        let release = "sh ../scripts/norm_rdfxml.sh ../../tiny-base.owl";
        let qc = "python3 ../scripts/check.py build/efo.owl";
        let message = "normalised imports/caro_import.owl";
        let spec: OwlmakeSpec = serde_json::from_value(serde_json::json!({
            "min_owlmake_version": PLAN_FORMAT_MIN_VERSION,
            "emulate_odk_version": crate::odk::builtin::BEHAVIOUR_SET,
            "id": "tiny",
            "phony": ["normalise"],
            "targets": [{
                "target": "normalise",
                "steps": [
                    { "op": "shell", "command": norm, "requires": ["sh"] },
                    { "op": "shell", "command": release, "requires": ["sh"] },
                    { "op": "shell", "command": qc, "requires": ["python3"] },
                    { "op": "owlmake-cli", "command": "diff",
                      "args": ["--left", "build/efo.owl", "--right", "../../efo.owl"] },
                    { "op": "print", "message": message },
                ],
            }],
        }))
        .unwrap();

        let path = base.join("owlmake.yaml");
        save(&spec, &path).unwrap();
        let back = load(&path).unwrap();
        assert_eq!(
            serde_json::to_value(&back.targets).unwrap(),
            serde_json::to_value(&spec.targets).unwrap(),
            "free text did not come back byte for byte"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        for want in [norm, release, qc, "[--left, build/efo.owl, --right, ../../efo.owl]", message] {
            assert!(text.contains(want), "`{want}` is not written as it runs:\n{text}");
        }

        std::fs::remove_dir_all(&base).ok();
    }
}


#[cfg(test)]
mod step_text_tests {
    use super::*;

    /// The names of the fields of a step that hold text, read off the schema
    /// of a step as a plan states it: every property that is a string, or a
    /// list or map of strings, at any depth.
    fn text_fields() -> std::collections::BTreeSet<String> {
        fn holds_text(schema: &serde_json::Value, root: &serde_json::Value, depth: usize) -> bool {
            if depth > 6 {
                return false;
            }
            let Some(o) = schema.as_object() else { return false };
            if let Some(r) = o.get("$ref").and_then(|r| r.as_str()) {
                let name = r.rsplit('/').next().unwrap_or("");
                let target = root.pointer(&format!("/$defs/{name}")).or_else(|| root.pointer(&format!("/definitions/{name}")));
                // A reference to a structure is walked for its own properties.
                return target.is_some_and(|t| t.get("properties").is_none() && t.get("oneOf").is_none() && holds_text(t, root, depth + 1));
            }
            let is = |t: &str| match o.get("type") {
                Some(serde_json::Value::String(s)) => s == t,
                Some(serde_json::Value::Array(a)) => a.iter().any(|v| v == t),
                _ => false,
            };
            if is("string") && o.get("enum").is_none() {
                return true;
            }
            ["items", "additionalProperties"].iter().any(|k| o.get(*k).is_some_and(|i| holds_text(i, root, depth + 1)))
                || ["anyOf", "oneOf"].iter().any(|k| {
                    o.get(*k).and_then(|a| a.as_array()).is_some_and(|a| a.iter().any(|i| holds_text(i, root, depth + 1)))
                })
        }
        fn walk(schema: &serde_json::Value, root: &serde_json::Value, out: &mut std::collections::BTreeSet<String>) {
            match schema {
                serde_json::Value::Object(o) => {
                    if let Some(props) = o.get("properties").and_then(|p| p.as_object()) {
                        for (name, prop) in props {
                            if name != "op" && holds_text(prop, root, 0) {
                                out.insert(name.clone());
                            }
                        }
                    }
                    o.values().for_each(|v| walk(v, root, out));
                }
                serde_json::Value::Array(a) => a.iter().for_each(|v| walk(v, root, out)),
                _ => {}
            }
        }
        let schema = serde_json::to_value(schemars::schema_for!(StepSpec)).unwrap();
        let mut out = std::collections::BTreeSet::new();
        walk(&schema, &schema, &mut out);
        out
    }

    /// Every field of a step that holds text is classified, in one of the three
    /// tables beside [`StepText`]: text the step takes as it stands
    /// ([`DATA_FIELDS`]) or as one word of an option ([`SETTING_FIELDS`]), into
    /// which a build may write what a command printed, or a name the plan states
    /// ([`STATED_FIELDS`]), which no build computes. A field in none is a decision
    /// nobody took: it fails here, so that a field added to a step is classified
    /// when it is added.
    #[test]
    fn every_text_field_of_a_step_is_data_or_stated() {
        let fields = text_fields();
        assert!(fields.len() > 40, "the schema of a step was not read: {fields:?}");
        let unclassified: Vec<&String> = fields
            .iter()
            .filter(|f| [&DATA_FIELDS[..], &SETTING_FIELDS, &STATED_FIELDS].iter().all(|list| !list.contains(&f.as_str())))
            .collect();
        assert!(
            unclassified.is_empty(),
            "step fields that hold text and are in none of DATA_FIELDS, SETTING_FIELDS and STATED_FIELDS \
             (src/spec.rs): {unclassified:?}. Text a step takes as it stands and that names no file is data; \
             one word that says how an ontology command does its work is a setting; a path, or any name \
             the plan states, is stated."
        );
        let mut seen = std::collections::BTreeSet::new();
        let all = || DATA_FIELDS.iter().chain(&SETTING_FIELDS).chain(&STATED_FIELDS);
        let both: Vec<&&str> = all().filter(|f| !seen.insert(**f)).collect();
        assert!(both.is_empty(), "fields classified twice: {both:?}");
        let gone: Vec<&&str> = all().filter(|f| !fields.contains(**f)).collect();
        assert!(gone.is_empty(), "classified fields no step has: {gone:?}");
    }
}

#[cfg(test)]
mod format_floor_tests {
    /// Where a file has steps ([`super::written`]): each field that holds a list of them,
    /// and each key of the file they stand under.
    #[test]
    fn every_list_of_steps_is_read_as_one() {
        use serde_json::Value;
        use std::collections::BTreeSet;
        const STEP: &str = "#/definitions/StepSpec";
        fn lists_of_steps(node: &Value, found: &mut BTreeSet<String>) {
            match node {
                Value::Object(map) => {
                    for (key, field) in map.get("properties").and_then(Value::as_object).into_iter().flatten() {
                        let forms = field.pointer("/items/anyOf").and_then(Value::as_array);
                        if forms.is_some_and(|forms| forms.iter().any(|form| form["$ref"] == STEP)) {
                            found.insert(key.clone());
                        }
                    }
                    map.values().for_each(|inner| lists_of_steps(inner, found));
                }
                Value::Array(items) => items.iter().for_each(|inner| lists_of_steps(inner, found)),
                _ => {}
            }
        }
        fn leads_to_a_step(schema: &Value, node: &Value, met: &mut BTreeSet<String>) -> bool {
            match node {
                Value::Object(map) => match map.get("$ref").and_then(Value::as_str) {
                    Some(STEP) => true,
                    Some(definition) if met.insert(definition.to_string()) => {
                        let of = schema.pointer(definition.trim_start_matches('#')).expect("a definition");
                        leads_to_a_step(schema, of, met)
                    }
                    Some(_) => false,
                    None => map.values().any(|inner| leads_to_a_step(schema, inner, met)),
                },
                Value::Array(items) => items.iter().any(|inner| leads_to_a_step(schema, inner, met)),
                _ => false,
            }
        }
        let schema = super::schema_value();
        let mut fields = BTreeSet::new();
        lists_of_steps(&schema, &mut fields);
        assert_eq!(fields, super::written::OF_STEPS.iter().map(|field| field.to_string()).collect());
        let keys = schema["properties"].as_object().unwrap().iter();
        let with_steps: BTreeSet<&str> = keys
            .filter(|(_, key)| leads_to_a_step(&schema, key, &mut BTreeSet::new()))
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(with_steps, super::written::WITH_STEPS.into_iter().collect());
    }

    /// The plan format's minimum-version floor is hand-maintained (a generator
    /// version is the wrong thing to stamp — see `PLAN_FORMAT_MIN_VERSION`), so
    /// this test makes forgetting it impossible: any change to `OwlmakeSpec` or
    /// `StepSpec` changes the emitted JSON Schema and reddens this assertion.
    ///
    /// To fix a failure: decide whether the change is one an older owlmake could
    /// still execute. If it is not, raise `PLAN_FORMAT_MIN_VERSION`. Then update
    /// the digest below in the SAME commit.
    /// The text a variable gives a message is the one a shell reads out of double quotes.
    #[test]
    fn a_backslash_a_shell_leaves_is_text_of_a_message() {
        for (value, stands) in [
            ("p\\tq", true),
            ("plain 'text'", true),
            ("a\\\\b", false),
            ("ends in one\\", false),
            ("a \\$x", false),
            ("a \"b\"", false),
            ("`date`", false),
        ] {
            assert_eq!(super::stands_in_quotes(value), stands, "{value}");
        }
    }

    #[test]
    fn plan_schema_is_pinned() {
        // Updated deliberately, in the same commit as any schema change.
        //
        // `build_file` says which build a plan file named after another file is of
        // (`sub.mk.owlmake.yaml`). No older build looks for a plan file of such a name, and
        // one that is given it refuses the key, so PLAN_FORMAT_MIN_VERSION stays put.
        //
        // A list there is of a build that is read from several files. A build that knows the key
        // for one file alone refuses the list, so PLAN_FORMAT_MIN_VERSION stays put.
        //
        // `emulate_odk_version` arrives beside `emulate_robot_version`, both
        // `#[serde(default)]`, so a plan written before it still loads: neither
        // is present, and the current tool generation is read, which is what the
        // build did before the field existed. PLAN_FORMAT_MIN_VERSION stays put.
        //
        // The two are separate facts rather than one renamed. A repo built by the
        // ODK image states its RELEASE, and that settles the extended prefix map
        // as well as the tool — the two images' maps differ by 388 prefixes. A
        // repo shipping its own tool (EFO launches `../../bin/robot` at 1.9.7
        // inside a 1.6.1 image) states the TOOL and no release. Recording both is
        // refused unless they agree, because a plan saying two things about one
        // behaviour cannot be obeyed.
        //
        // `add-prefix` joins them: the launcher's own `--prefix`/`--add-prefix`,
        // which binds for a whole chain and which nothing else in the plan carried.
        // A plan written before the step existed still loads and still describes
        // the build it described — the step is simply absent — so
        // PLAN_FORMAT_MIN_VERSION stays put here too.
        //
        // `boundary` replaces `merge`'s `restart` flag. Where the pipeline starts
        // over is a fact about the invocation, not about one of the operations
        // inside it, so it is its own step and carries the invocation's `input`.
        // A plan carrying the old flag would lose the boundary rather than
        // mis-execute it, and there is nothing to migrate, so the floor stays put.
        // `version_file` arrived as an OPTIONAL field with a default, so a plan
        // written before it loads unchanged and one written with it is ignored by
        // a build that does not know it — only the frozen version comes back.
        // That is a format an older owlmake can still execute, so the floor stays.
        //
        // `merged_import_shards` and `merged_import_shard_bytes` are optional with
        // no default behaviour change: a plan without them is the single-file
        // merged import every owlmake wrote. A plan WITH them is executable only
        // by a build that shards and reads `rewriteURI` catalogs, and an older one
        // stops with an unresolved import rather than mis-executing — a repo that
        // opts in pins `min_owlmake_version` itself (EFO: 0.2.11). The floor stays.
        //
        // `may_fail` arrives as an optional field on every step, flattened beside
        // the `op` it applies to — the first setting that belongs to a step rather
        // than to an operation, which is why it is a field of `StepEntry` and not
        // of each op in turn. `owlmake-cli` and `unsupported-subcommand` are what
        // the two subcommand steps are called: a step naming the tool it runs —
        // `jq`, `sssom` — says which tool, and these two run owlmake's own CLI.
        //
        // The floor moves to 0.2.0 for both. A 0.1.0 build reading a 0.2.0 plan
        // does not fail on `may_fail`, it IGNORES it, and runs a step the plan
        // says may fail as one that may not — a silent change of what the build
        // does, which is the case the floor exists to refuse.
        //
        // `intermediate` (an artefact only pattern-rule chains name), the copy
        // step's `relative` (rsync -R) and `side_effect_only` (a recipe that
        // never writes its own target) all default off, and an older build
        // ignoring them over-builds rather than mis-builds, so the floor stays.
        //
        // A file that states no `version` or `ontology_iri` now asks for the standard build: its
        // top-level keys are the repository's options, `targets` holds what it
        // builds its own way (with `extends` and `when`), and the rest is
        // owlmake's built-in rules. A whole plan no longer carries `components`,
        // which nothing but the display read — the build merges `OTHER_SRC`.
        //
        // The floor moves to 0.3.0. An older build reads a standard file as a plan
        // with no artefacts and builds nothing, reporting success; that is the
        // silent case the floor exists to refuse.
        //
        // The options a repository states by the tool ODK runs them with are
        // now named for what they set (`report`, `relax_options`,
        // `reduce_options`, `dosdp_options`), and the ones that configure a tool
        // owlmake does not run are refused. Only the schema's description
        // changed with the option names; an older build refuses a file that
        // names `report` as an unknown key, loudly, so the floor stays.
        //
        // A reason step carries `axiom_generators` and `properties`: which
        // inference types it asserts, and which object properties its
        // property assertions are restricted to. A step's fields are not
        // refused when unknown, so a 0.3.1 build reading a plan that asks for
        // property assertions would reason without them and release an
        // ontology missing what the plan says it holds. That is the silent
        // case, so the floor moves to 0.3.2.
        //
        // One shape of file. `use_builtin_rules` says whether the standard build
        // underlies it; `artefacts` and `prerequisites` are one `targets` list
        // whose entries may say `artefact`; `default_targets` and
        // `refresh_groups` are stated or derived, so they are optional; and the
        // two emulation versions are plain options with defaults. A 0.3.2
        // build reading a file of this shape refuses it — `use_builtin_rules` and
        // `artefact` are unknown to it, loudly — and this build refuses the
        // old `artefacts` key the same way, so nothing is silently built
        // differently and the floor stays.
        // An import entry gains `extends` — append the entry's steps to the
        // standard pipeline — and with it `source` and `output` become optional,
        // since an extending entry derives both. An older build reading a plan
        // that uses either refuses it loudly (`ImportSpec` denies unknown fields,
        // and an old full entry still states source and output), so nothing is
        // silently built differently and the floor stays.
        //
        // A target's `when` and a branch's `group` name the rebuild group
        // (`mirrors`, `bridges`) where they named its switch (`MIR`, `BRI`), and
        // an import may be a mirror alone — `source` and `mirror_steps` with no
        // module. A 0.4.3 build reading `when: [mirrors]` would make a group of
        // that name beside the real one, so its `MIR=false` would not pin the
        // target: that is the silent case, so the floor moves to 0.4.4.
        //
        // A filter step gains `base_iri`, the namespaces `--axioms internal` and
        // `--axioms external` judge subjects by. A step's fields are not checked
        // for unknown ones, so a 0.4.7 build would drop it and select with no
        // namespace at all: that is the silent case, so the floor moves to 0.4.8.
        //
        // A target's description now says when its file is read as an ontology.
        // Only the text changed; every plan means what it meant, so the floor
        // stays.
        //
        // A dosdp module's `restrict_axioms` and `restrict_axioms_column` now say
        // which values they take. The fields are unchanged and carry the
        // options as the generator always read them, so the floor stays.
        //
        // A dosdp module carries the `--obo-prefixes` and `--prefixes` of the
        // invocation that generates it (`obo_prefixes`, `prefixes`), and the
        // pattern set no longer lists prefix files for every module. A module
        // states `obo_prefixes` whatever its value, so a 0.4.8 build refuses
        // any plan with a dosdp module, loudly (`DosdpPattern` denies unknown
        // fields), and nothing is silently built differently: the floor stays.
        //
        // `add-prefix` becomes `prefixes`, the prefix options in force from
        // where it stands — `--prefixes`, `--noprefixes`, `--add-prefixes` and
        // `--prefix` beside `--add-prefix` — and a command's own options are one
        // too, so a template step's `prefixes`, a filter step's `prefixes` and a
        // convert step's `add_prefixes` go. A 0.4.8 build refuses a plan with the
        // step as an unknown `op`, so nothing is silently built differently: the
        // floor stays.
        //
        // A template step carries `force`, and a row it cannot read fails it
        // unless the recipe asks otherwise. A 0.4.8 build forces every template
        // step and ignores the field, so it would write an ontology without the
        // rows a plan says must fail the build. That is the silent case, so the
        // floor moves to 0.4.9.
        //
        // An annotate step carries every option of the command: language and
        // typed annotations, axiom annotations, annotation files, interpolation,
        // defined-by and derived-from. A 0.4.9 build ignores the fields it does
        // not know and would annotate less than the plan says, so the floor
        // moves to 0.4.10.
        //
        // A materialize step carries the reasoner the ontology is checked with
        // and `create_new_ontology`, which keeps the input as it was once
        // checked. A 0.4.10 build ignores both: it would check with `elk` and
        // assert the restrictions a plan says to leave out, so the floor moves
        // to 0.4.11.
        //
        // A collapse step's `threshold` is the recipe's text, read as an integer
        // when the step runs, so a value that is not one of at least 2 fails the
        // step. A 0.4.11 build reads the field as a number and refuses the text,
        // loudly, so the floor stays.
        //
        // A remove and a filter step carry every option of the two commands:
        // include and exclude terms and term files, `allow_punning`, a filter's
        // `preserve_structure`, and every `drop_axiom_annotations` value as a
        // list. A 0.4.11 build refuses the list, but ignores the fields it does
        // not know and would select more or less than the plan says, so the
        // floor moves to 0.4.12.
        //
        // An extract step carries `force` and a reduce step
        // `preserve_annotated_axioms` and `named_classes_only`; a step lists the
        // options a recipe gives a command that it does not read, and a line its
        // commands cannot read is a step that fails. A 0.4.12 build ignores the
        // switches and would refuse a forced module and reduce what the plan
        // says to keep, so the floor moves to 0.4.13.
        //
        // A remove and a filter step's `trim`, `signature`, `preserve_structure`
        // and `allow_punning` may be the recipe's text where it is neither
        // `true` nor `false`, which fails the step where it reads the switch. A
        // 0.4.13 build refuses the text, loudly, so the floor stays.
        //
        // A merge step carries `include_annotations`, `annotate_defined_by` and
        // `annotate_derived_from`. A 0.4.13 build ignores them and would write
        // the merge without the inputs' annotations and provenance the plan
        // asks for, so the floor moves to 0.4.14.
        //
        // A rename step carries the recipe's `--mapping` pairs and
        // `allow_duplicates`. A 0.4.14 build ignores them and would rename fewer
        // entities than the plan says, or refuse a table the plan allows, so the
        // floor moves to 0.4.15.
        //
        // A repair step says what it does — `merge_axiom_annotations` merges
        // the annotations of axioms that are otherwise the same, and
        // `invalid_references` migrates references to deprecated entities —
        // and carries the annotation properties whose assertions it moves,
        // `annotation_properties` and `annotation_properties_file`. A 0.4.15
        // build ignores the properties and reads the switches as other repairs,
        // removing annotation assertions where the plan says to migrate, so the
        // floor moves to 0.4.16.
        //
        // `round-trip` becomes `write`: a command's `-o` part way through a
        // chain writes the model there and the chain goes on with the model
        // rather than with what the file reads back as. A 0.4.16 build refuses
        // `op: write` as an unknown `op`, loudly, so the floor stays.
        //
        // An expand step's description names the `OMO:0002000` macros it runs.
        // The format itself does not change, so the floor stays.
        //
        // A template step carries `collapse_import_closure`: under `merge`, the
        // input's imports come out of it. A 0.4.16 build ignores the field and
        // would write the merged ontology with the imports the plan says it
        // lacks, so the floor moves to 0.4.17.
        //
        // A template step carries `ancestors`, and an extract step a MIREOT's
        // lower and upper terms and term files and `intermediates`. A 0.4.17
        // build ignores them: it would write a template without its ancestors
        // and an untrimmed module, and refuse a MIREOT whose lower terms it
        // cannot see, so the floor moves to 0.4.18.
        //
        // An import's `mirror_inputs` are the files its mirror's rule is made
        // from, those the repository holds among them, and a mirror kept by
        // default is made again when one of them is newer than it. Only the
        // field's description changed here; with it a string anywhere in a plan
        // may refer to what a repository file holds, `{file:PATH}`, which a
        // run binds. A 0.4.24 build reads neither: it keeps a mirror its file
        // has outdated, and gives a step the reference where the plan says the
        // file's contents. That is the silent case, so the floor moves to
        // 0.4.25.
        //
        // A build of the repository's own whose configuration names no
        // ontology id records no `id`, and its simple-subset step names no
        // `ont_id`, keeping the ID space the ontology's own IRI names. A 0.4.26
        // build refuses a file without `id`, and a `simple-subset` step without
        // `ont_id` as a missing field, loudly, so the floor stays.
        //
        // A fetch carries the request `headers` and the `form` it POSTs, each
        // field a value or a file read when the step runs. A 0.4.26 build
        // ignores both and GETs the address, writing what a bare GET is
        // answered with where the plan says the answer to a query. That is the
        // silent case, so the floor moves to 0.4.27.
        //
        // A fetch step carries `coding`: what it asks the server for and what it
        // writes of a coded answer (`identity`, `decoded`,
        // `decoded_unless_gzip_file`; absent, it asks for no coding and writes
        // the bytes as sent). A step accepts fields it does not know, so an
        // older build runs the fetch without the field. 0.4.26 asks every server
        // for gzip and decodes every gzip-coded answer: a `decoded` fetch comes
        // out as the plan says, and the others differ whenever the server codes
        // its answer. That is the silent case, so the floor moves to 0.4.27.
        //
        // A plan declares its `parameters`, and a step refers to one as
        // `{param:NAME}`. A file that states the key is refused by a build that
        // does not know it, as any unknown key is, loudly, so the floor stays.
        //
        // A target one recipe makes together with others names the target whose
        // recipe that is (`made_by`). A target accepts no field it does not
        // know, so an older build refuses the file, and the floor stays.
        //
        // A conditional on a parameter is stated with every outcome: the cases
        // of the parameter (`cases`), the branch of a target
        // under them (`given`) and the default goal under them
        // (`default_target_cases`). A parameter, a branch and the file itself
        // accept no key they do not know, so an older build refuses the file,
        // and the floor stays.
        //
        // What is made for each file a pattern names is stated with the
        // pattern: an element of a list (`each`, `as`), one text made from the
        // first of the names (`first`), and the words a capture gives in place
        // of a command's output (`words`). A list of texts accepts no object,
        // a text is none, and a capture without a command is refused, so an
        // older build refuses the file, and the floor stays.
        //
        // What a bare build makes under the other value of a switch is stated
        // as a goal case of the switch's group and value. A goal case accepts
        // no key but the ones it has, so an older build refuses the file, and
        // the floor stays.
        //
        // The variables a build assigns and reads are stated with their values
        // (`assigned`), which is what tells a name a run gives that the build
        // never reads from one the plan is written under. The file accepts no
        // key it does not know, so an older build refuses a file that states
        // them, and the floor stays.
        //
        // A parameter the build assigns itself, where a recipe branches on its
        // value, says that only a command line gives it another
        // (`command_line_only`). A parameter accepts no key it does not know,
        // so an older build refuses a file that states one, and the floor
        // stays.
        //
        // A `copy-file` step says when it is an `rsync` (`rsync`), which
        // leaves a destination that is its own source where `cp` refuses it.
        // The field is optional with a default, and an older build reading a
        // step that states it runs the copy as its own `cp`, so the floor stays.
        //
        // The format of 0.5 is not the format of 0.4: nearly every file a
        // build writes states parameters, assigned variables, patterns or
        // captures, each of which a 0.4 build refuses as a key it does not
        // know. The version is read before the keys are, so with the floor at
        // 0.5.0 a 0.4 build names the version to move to instead. The schema
        // itself does not change with it.
        //
        // An element of a list may be `each:` several names with `as:` the
        // element made for one, which is how a file states once the targets
        // one rule makes for several names. An older build holds `each` to be
        // a pattern, which is a text: it refuses a list of names where the
        // file is validated, so the floor stays.
        //
        // A target with no steps writes no `steps`. The field was optional
        // already, and an older build reads a target without it as one with
        // no steps, so the floor stays.
        //
        // A dosdp module says what it is made from besides its template and
        // its table (`needs`). A module accepts no key it does not know, so an
        // older build refuses a file that states one, and the floor stays.
        //
        // A fetch step's URL may be an `ftp://` URL of one file; only the
        // descriptions say so, and no field changes. An older build given one
        // fails the step by the URL's scheme, so the floor stays.
        //
        // A command a recipe lets fail (`cmd || true`) is one step, `may-fail`,
        // holding the steps it is made of; the steps no longer carry a
        // `may_fail` flag each. The first of them to fail ends the command, so
        // which steps are one command has to be stated, and a flag on each
        // could not state it. An older build refuses a `may-fail` step as an
        // operation it does not know, loudly, so the floor stays.
        //
        // The values a recipe's own make gives variables the build assigns
        // (`$(MAKE) check TSV=data.tsv`) are declared parameter space: the
        // plan lists each set it describes (`recipe_assignments`), and a
        // branch or a goal case selected by one states it (`assigned`). An
        // older build refuses a file with either key as a key it does not
        // know, so the floor stays.
        //
        // A parameter the build assigns itself (`command_line_only`) is also
        // one only its recipes read, where every reading can be handed a run's
        // value. Only the descriptions change: an older build reads such a
        // parameter as this one does, so the floor stays.
        //
        // A value a recipe gives that is made of the names of the files a
        // pattern names (`TSV="$^"`) is stated as a list of its words, with an
        // `each` for the names. An older build refuses a list where it reads
        // a value's text, loudly, so the floor stays.
        //
        // An import's `term_files` are the paths its recipe names, a list the
        // build makes included, and no longer the lists that one is made from.
        // Only the description changes, and an older build reads the field as
        // this one does, so the floor stays.
        //
        // An input of a `merge` may be the files `matching` a pattern when the
        // step runs. An older build takes a text there and refuses the file, so
        // the floor stays; as a key of the step it would have been ignored, and
        // the merge would have left the files out.
        //
        // `default_targets` may name a source file the default goal needs. An
        // older build refuses such a plan where it reads the name, as a target
        // with no rule, so the floor stays.
        //
        // A `fetch` says in its description that one that fails writes no file.
        // Nothing else of it changes, so the floor stays.
        //
        // A mint step's `id_ranges` is a list, so that a command naming no
        // ID-range file states the pattern the one file is found by, where the
        // field was one path. An older build refuses the list and this one a
        // path standing alone, each loudly, so the floor stays.
        //
        // A fetch step says when it makes the folder its file goes in
        // (`create_dirs`), and fails where the folder is missing otherwise. A
        // step accepts fields it does not know, so an older build runs the
        // fetch without this one, and makes the folder every time: what it
        // fetches and where it lands are the same, so the floor stays.
        //
        // An import's `product` leaves out a field that says nothing: no
        // source of its own, no base, not a large import. Each was optional
        // already with that default, so the floor stays.
        //
        // A fetch step may log in with what `~/.netrc` gives its server
        // (`netrc`). A step's unknown keys are ignored, so 0.5.0 runs the step
        // and logs in as `anonymous`: a server that asks for a login refuses
        // it, and one that does not may serve another file. No released build
        // reads the field, and a floor above this build's own version would
        // refuse the plans it writes, so the floor stays; the release that ships
        // `netrc` is the version to raise it to. Its value says when the login is
        // given (`sent`, `when_asked`), and a value a build does not know is refused.
        //
        // `extends` may be said of a target whose name holds `{stem}`: one more
        // target for the names of that pattern, beside the standard one. The
        // field is as it was and its description says so. An older build refuses
        // such an entry by name, so the floor stays put.
        //
        // A recipe's `LIST || command` is one step, `or-else`, holding the steps
        // of the list and the command. It takes the place of `fallback`, which
        // stated the command alone and left which steps it answers for unsaid.
        // An older build refuses an `or-else` step as an operation it does not
        // know, loudly, and this one a `fallback`, so the floor stays.
        //
        // A target a pattern target makes says what a rule of its own gives it to
        // need (`own_rule`), and an entry that `extends` may add to what a pattern
        // target makes. A target accepts no field it does not know, so an older
        // build refuses a file that states the first. It reads the second as a
        // target with nothing to run, which is how it reads the rule in the
        // Makefile too, so the floor stays.
        //
        // A capture may say that what its command prints is used with one blank
        // between its words (`strip`). 0.5.0 ignores the key and uses the text as
        // it was printed, which is the same to a shell that reads it unquoted and
        // other text inside quotes. As for `netrc`, no released build reads the
        // field, so the floor stays, and the release that ships it is the version
        // to raise it to.
        //
        // An import's `mirror_inputs` may name a phony target that downloads what
        // the mirror is made from. An older build runs each target the field
        // names, as this one does, so the floor stays.
        //
        // The variables a build exports to its steps are stated with their
        // values (`exported`), and what is exported otherwise under a switch, a
        // parameter's case or a value a recipe gives (`exported_cases`). The
        // file accepts no key it does not know, so an older build refuses a file
        // that states them, and the floor stays.
        //
        // A variable may be among the `assigned` and the `parameters` both: one
        // the build also reads where it does not assign it. Only the description changes. An
        // older build keeps what it reads last, the parameter, as it wrote such a
        // plan itself, so the floor stays.
        //
        // A target says whether a pattern target makes it where its steps would
        // tell it wrong (`by_pattern`), and so does a branch of one. Neither
        // accepts a field it does not know, so an older build refuses a file that
        // states it, and the floor stays.
        //
        // `may-fail` is said of a command a `;` ends as well as of `cmd || true`:
        // the step is as it was and its description says so. An older build runs
        // such a step as this one does, so the floor stays.
        //
        // A file that names a `version_file` states no `version` beside it. An
        // older build refuses such a file of a repository's own build by name,
        // and reads the version from the file for a standard one, so the floor
        // stays. This build refuses a file that states both.
        //
        // A query step names queries whose results go to a folder (`queries`,
        // `output_dir`), where the plan named the file each one writes. A step's
        // unknown keys are ignored, so an older build runs none of them and says
        // nothing. As for `netrc`, no released build reads the fields, so the
        // floor stays, and the release that ships them is the version to raise it
        // to.
        //
        // `component_gaps` goes: which components have to be made is found where
        // the plan is resolved over the checkout. An older build reads a file
        // without the key, and this one refuses a file with it as an unknown
        // key, so the floor stays.
        //
        // `reasoner` is an option of the standard build and no field of a plan,
        // and `ontology_iri` is stated only where imports are merged. An older
        // build refuses a file of a repository's own build that leaves either
        // out, by name, so the floor stays.
        //
        // A target may be made each time a run reaches it (`always`), be used only
        // for a name whose needs are there (`terminal`), and be written under
        // variables of its own (`own_variables`); so may a branch. A target and a
        // branch accept no field they do not know, so an older build refuses a file
        // that states one, and the floor stays.
        //
        // A pattern target and its branches may state what they compute from the text of
        // the name (`stem_values`). Neither accepts a field it does not know, so an older
        // build refuses a file that states one, and the floor stays.
        //
        // The step of a release runner (`oort`) says of itself that it is refused.
        // Its fields are as they were, and an older build stops at the step too, so
        // the floor stays.
        //
        // What an `each` names may be a parameter (`{param:TSV}`): the names a run
        // gives it. An older build says that it cannot be left to a run and
        // refuses the file, so the floor stays.
        //
        // `emulate_robot_version` says that a stated version, whichever it is,
        // writes no OBO `[Instance]` frames, and a file states it also where it is
        // the generation a build that states none follows. The field is as it was.
        // An older build reads the file and writes the frames, which it does for
        // any stated version, so the floor stays.
        //
        // A branch, a goal and a case of what is exported may be for a run that
        // changes several switches (`groups`), and the file says what the variables
        // of the configuration are under other values of the switches
        // (`switch_variables`). A step may put variables in the environment of its
        // target's recipe (`op: export`), and an exported variable may be stated as
        // withheld (`false`) or as one that only stands in the place of the run's
        // own (`replaces`). An older build knows none of these and refuses a file
        // that states one, so the floor stays.
        //
        // `intermediate` is said of a target of any rule, where the configuration
        // says it of its file. The field is as it was, and an older build obeys it,
        // so the floor stays.
        //
        // An `each:` may say that its pattern is a prerequisite as a rule writes it
        // (`required`). An `each:` takes no key an older build does not know, so that
        // build refuses the file, and the floor stays.
        //
        // An import may say what is made before its mirror that the mirror is not
        // made from (`mirror_order_only`). An import takes no key an older build does
        // not know, so that build refuses the file, and the floor stays.
        //
        // A branch may say which of its needs a rule of the target's own gives
        // (`own_rule`), as a target does. A branch takes no key an older build does not
        // know, so that build refuses the file, and the floor stays.
        //
        // A release runner's command line is a command like any other, stated as it
        // is written, and there is no step of its own (`oort`) that says it is
        // refused. This build refuses a file that states one as an operation it
        // does not know. An older build has no command of the name the line starts
        // and stops at the step, as it stops at an `oort`, so the floor stays.
        //
        // A capture may state those of its words that name a file newer than the target
        // (`newer`). A word of a capture is one of the shapes a build knows, so an older
        // one refuses the file, and the floor stays.
        //
        // A sort step names every file it sorts (`input` is a list), and says
        // whether they are read before its output is opened (`reads_first`), which
        // `> OUT` opens first. An older build refuses the list, and this one a
        // single name, so the floor stays.
        //
        // `input` says that it is made first only where it is among `needs`. The
        // field is as it was. An older build makes it first all the same, and so
        // builds a target this one fails for want of the file, so the floor stays.
        //
        // An entry of `recipe_assignments` may name a parameter that is `fixed`.
        // An older build reads the entry and refuses, by name, a run that gives the
        // parameter a value, as it does without the entry, so the floor stays.
        //
        // An import may say that its mirror is an intermediate (`mirror_intermediate`).
        // An import takes no key an older build does not know, so that build refuses the
        // file, and the floor stays.
        //
        // An extraction's `method` may say, besides its name, that the module leaves
        // out what the ontology imports and which ontology defines each entity, and
        // an invocation's `input` may name the catalog it finds imports by. An older
        // build takes a text in both places and refuses the file, so the floor stays;
        // as keys of the step they would have been ignored.
        //
        // The file says how a build tells the values of a switch apart, where it is not
        // by the word `true` alone (`switch_words`). An older build does not know the key
        // and refuses a file that states it, so the floor stays.
        //
        // Of a switch and of a parameter, the file says which texts the value is compared
        // with once the blanks around it are taken off (`compared_stripped_with`,
        // `stripped_cases`), and holds apart the values that are one of the others but for
        // a blank. An older build knows neither key and refuses a file that states one. In
        // a file that states neither it takes `true` and a blank for `true`, as it does in
        // the files it writes, so the floor stays.
        //
        // A parameter says what the configuration adds to a value the environment gives
        // (`added`). An older build refuses the key by name, so the floor stays.
        //
        // The steps of a recipe of several lines are a list for each. An older build takes
        // a step in each place and refuses the file, and this one refuses the step that
        // says where a line ends (`next-line`), so the floor stays.
        //
        // A step that is no more than a command line a shell runs is that line. An older
        // build takes a map there and refuses the file, so the floor stays.
        //
        // A target's `input` is the first of its `needs` where the file does not say it.
        // An older build reads such a target as one with no input and says nothing. As for
        // `netrc`, the floor stays, and the release that ships it is the version to raise
        // it to.
        //
        // The entries of `imports` that have one `id` are one import, and `{each:NAME}` is
        // a name in capitals. An older build takes each entry for an import of its own and
        // the words for a text, and says nothing of either, so it is the same here.
        //
        // A `reason`'s `reasoner` may say, besides its name, that every superclass is
        // asserted and not the direct ones alone, and which file a module of the
        // unsatisfiable classes is written to. An older build takes a text there and
        // refuses the file, so the floor stays.
        //
        // A target and a branch may say which variables its recipe gives to the recipes
        // run after it and takes from those before it (`recipe_variables`), which its
        // steps refer to as `{given:NAME}`. Neither takes a key an older build does not
        // know, so that build refuses the file, and the floor stays.
        //
        // A parameter may say that it is a switch (`switch`), which the environment of a
        // run turns on or off. A parameter takes no key an older build does not know, so
        // that build refuses the file, and the floor stays.
        //
        // One may say that the configuration makes its default of something else
        // (`computed`), and a case that it is the one of a run that names no value
        // (`unnamed`). Neither takes a key an older build does not know, so that build
        // refuses the file, and the floor stays.
        //
        // The file may say which options every run of the build has (`run_options`), and a
        // parameter that a run's command line replaces the value a variable has of its own
        // (`replaced_by_command_line`), which a case then says it is (`command_line`). An
        // older build knows none of the three keys and refuses a file that states one, so
        // the floor stays.
        //
        // The `command` of an `owlmake-cli` step may say, besides its name, what the
        // command finds in its environment. An older build takes a text there and refuses
        // the file, so the floor stays.
        //
        // A target may have several rules, each opened by a `rule` step that says what
        // the rule needs. An older build knows no such step and refuses the file, so the
        // floor stays.
        //
        // The file names the shell its command lines run in (`shell`), for the plan and
        // for a case of what it exports. An older build refuses the key, and the floor
        // stays.
        //
        // The file says that a recipe which fails takes the file it was making with it
        // (`delete_on_error`), and which targets' files stay (`precious`). An older build
        // refuses either key, and the floor stays.
        //
        // A pattern target may say that its rule is defined again (`defined_again`), and
        // one that does not stands where the standard target does, and not behind them
        // all. An older build refuses a file that states the key, so the floor stays. It
        // reads one that does not as it did: a target it would try last is tried in its
        // place here, which tells only for a name two of them fit equally well.
        //
        // An invocation that opens no ontology may name the catalog the documents its
        // steps read find their imports by (`input: {catalog: FILE}`). An older build
        // wants a `file` beside it and refuses the file, so the floor stays.
        //
        // What a recipe lists as it runs may be one of two texts, by whether a third holds
        // anything (`if`, `then`, `else` among the `words` of a capture), and a capture may
        // run only where the text taken refers to it (`on_demand`). An older build knows no
        // such word and refuses the file, and only a file with one states the other, so the
        // floor stays.
        //
        // What a command prints is read as the text of an assignment, with what stands before
        // and after it there (`as_assignment`), and a form field has no file that is sent on
        // one line (`join_lines`): it has the text its recipe's own command prints. Each
        // build refuses the other's form of the first, and this one refuses the second. An
        // older build passes over a capture's `single_quoted` and stops, by name, at a text
        // that holds a `"`, a `$`, a backtick or a backslash, so the floor stays.
        //
        // An `unmerge` may name the files a pattern does, as a `merge` does. An older build
        // takes a text there and refuses the file, so the floor stays.
        //
        // What a capture prints may be the value of a variable (`expanded`). A capture's
        // unknown keys are ignored, so an older build runs the command, drops every newline
        // the output ends with where one is dropped, and takes a `$` in it as it stands. As for
        // `netrc`, no released build reads the field, so the floor stays, and the release
        // that ships it is the version to raise it to.
        //
        // A step, a command whose output one takes, an import's product and an option of the
        // standard build hold the keys they are given and no others. No file an older build
        // reads changes in that, and it reads every one this build does, so the floor stays.
        //
        // A `fetch` step may state the limits its recipe gives it (`limits`), and a `merge`
        // or an `unmerge` the catalog it opens its own documents by (`catalog`). A step's
        // unknown keys are ignored, so 0.5.0 runs the first with limits of its own and the
        // others by the catalog of their chain. As for `netrc`, no released build reads
        // these fields, so the floor stays, and the release that ships them is the version
        // to raise it to.
        //
        // A parameter may say what lines add to the value a run's environment gives it
        // (`added`). An older build refuses the key, so the floor stays.
        //
        // A file may name the standard build it is written against (`standard_build`), and
        // state the options only that one has. An older build refuses the key that names
        // it, so the floor stays.
        //
        // `merge-equivalent-sets` states its options under the names the command
        // has for them, `iri_priority` for `set_prefix` and the rest, with
        // `comment_priority`, `preserve` and `reasoner` among them. 0.5.0 ignores
        // the names it does not know and merges by no priority. As for `netrc`, a
        // floor above this build's own version would refuse the plans it writes, so
        // the floor stays, and the release that ships the names is the version to
        // raise it to.
        //
        // An import may say that the recipe of its mirror tests the switch of the imports
        // (`mirror_tests_imports`). An older build refuses the key, as it does
        // `mirror_intermediate`, so the floor stays.
        //
        // A pattern target may be for one name of its shape (`only_for`), which says how a
        // target with variables or needs of its own is made by each rule that may make it,
        // and an `own_rule` no longer says that only the first of them can. An older build
        // refuses the first key, and this one refuses the second, so the floor stays.
        //
        // A pattern target may name the others its recipe makes with it (`made_with`). An
        // older build refuses the key, so the floor stays.
        //
        // A capture says that it runs for what it does and is to print nothing
        // (`prints_nothing`), and the values of the switches it runs under (`under`).
        // An older build passes over both, and runs the command under every value. As for
        // `netrc`, the floor stays, and the release that ships them is the version to
        // raise it to.
        //
        // A capture may be a line the build prints as it starts (`message`), the files a
        // build makes on the way to others and keeps may be others under a value of a switch
        // (`transient_target_cases`), and a target of one name may be made with others by one
        // run of a recipe (`made_with`). An older build refuses the first two keys, and the
        // third where the name is no pattern target's, so the floor stays. So it does for an
        // exported variable that a process has only from a command line (`command_line_only`),
        // and for a parameter that says what no plan holds of a value a run's environment
        // gives it (`held_in_environment`: its `value`, or which `processes` have it).
        //
        // A parameter may say what its default is under values a recipe of the build gives
        // other variables (`defaults_given`). A parameter takes no key an older build does not
        // know, so that build refuses the file. Its default may refer to other parameters
        // (`{param:NAME}`): an older build puts that text into the steps, finds a reference
        // it gives no value, and stops by its name. So the floor stays.
        //
        // A file may state the runs the build stops itself (`stops`), and a parameter that
        // the release version or the day has to be some text (`defined`). An older build
        // knows neither key and refuses the file. The texts it compares those two with may
        // stand among `switch_words`: an older build reads them of a switch alone, and
        // refuses each value but the one stated. So the floor stays.
        //
        // A file may state that its recipes give no other values the build is described
        // under (`recipe_assignments: []`), where the standard build would derive some. An
        // older build reads that as nothing said and derives them, as it does from a file
        // that states every rule. As for `netrc`, the floor stays, and the release that
        // ships it is the version to raise it to.
        //
        // A `normalize` step may merge axioms that are the same but for their annotations
        // (`merge_axioms`), and leaves out what it does not do. An older build reads a key
        // that is not there as `false`, as this one does. A step's unknown keys are ignored,
        // so 0.5.0 leaves the axioms apart. As for `netrc`, no released build reads the
        // field, so the floor stays, and the release that ships it is the version to raise
        // it to.
        //
        // A group states the variable that switches it (`flag`) only where the
        // configuration tests one. Where a file states none, 0.5.0 takes `IMP` and `MIR` for
        // the switches of its groups, as it does with the file it writes itself: a run that
        // names neither builds the same, so the floor stays.
        //
        // A template step names the table that holds the template strings of its tables
        // (`external_template`). 0.5.0, which lists that table among the others, takes the
        // first row of data of each for its strings. As for `netrc`, no released build reads
        // the field, so the floor stays, and the release that ships it is the version to
        // raise it to.
        //
        // The default of a parameter is the text the configuration gives it, as a value of
        // `assigned` is, and no path of the repository. 0.5.0 takes one that reads as a path
        // to be named from the root, and writes it so: it reads the default of such a file as
        // another path, and this build one of its files. As for `netrc`, the floor stays, and
        // the release that ships it is the version to raise it to.
        //
        // A case that stops the build may say the values of the switches it does under
        // (`stops`: `under`), and a parameter that a value may have no `%` in it
        // (`no_pattern`). An older build knows neither key there and refuses the file. A
        // pattern target may be made in another way under values a recipe gives
        // (`branches`: `assigned`). 0.5.0 reads that and builds it in the first way, as it
        // does with the file it writes itself, which says nothing of the second. As for
        // `netrc`, the floor stays, and the release that ships it is the version to raise it
        // to.
        //
        // A target and a branch may name the parameters whose value they do not take written
        // with a `./` (`not_written_as`). Neither accepts a field it does not know, so an
        // older build refuses a file that states one, and the floor stays.
        //
        // An `extract` and a `repair` state their `output_iri`, and a `filter` the
        // `ontology_iri` of what it makes, which an `annotate` step after it stated. A
        // step's unknown keys are ignored, so 0.5.0 leaves a module and what a filter
        // keeps under the IRI of what they were made from. As for `netrc`, no released
        // build reads the fields, so the floor stays, and the release that ships them is
        // the version to raise it to.
        //
        // An `expand` states whether it keeps the expansions alone
        // (`create_new_ontology`) and whether it notes on each what made it
        // (`annotate_expansion_axioms`), which no step stated and a plan refused. 0.5.0
        // passes over both and keeps the whole ontology. As for `netrc`, the floor stays,
        // and the release that ships them is the version to raise it to.
        //
        // A make that a dry run prints and does not start says so (`not_started_in_dry_run`).
        // An older build ignores the key, and its `om make -n` says what that make would do
        // as well, as it does with the file it writes itself. It builds the same, so the floor
        // stays.
        //
        // A pattern states the ontology its labels come from (`ontology`). An older build
        // refuses the key by name, so the floor stays.
        //
        // An import may say that pattern rules alone make its mirror (`mirror_by_pattern`),
        // that a rule of its own does whose steps do not name it (`mirror_by_its_age`), or that
        // the rule stands outside `MIR` (`mirror_outside_its_switch`), or stands and has a recipe
        // that asks for `MIR` (`mirror_tests_its_switch`). An older build refuses each of the
        // keys. A target `made_by` another lists what it needs, and
        // not that one, which an older build refuses by name. So the floor stays.
        //
        // And how its mirror is made under other values of the switches (`mirror_branches`),
        // where another rule makes it there. An older build refuses the key too. A case that
        // says what the mirror needs and gives no steps is of a rule without a recipe. An older
        // build that knows the key takes it for no rule, and does not make what the mirror
        // needs. As for `netrc`, the floor stays, and the release that ships it is the version
        // to raise it to.
        //
        // A case of the files a run does not keep says which targets are precious to it and
        // which are not (`precious`, `not_precious`). An older build refuses either key.
        //
        // The pattern target for any name at all says which it makes none of (`not_for`), and
        // a case that stops the build may name no parameter (`stops` without `given`). An
        // older build knows no key of the first name, needs the second, and refuses either
        // file. A target may need a file that a run names (`{param:NAME}` anywhere in a path
        // of the repository): an older build finds no such file and stops by its name. So
        // the floor stays. A text a parameter is told apart by may hold the version of the
        // run (`cases: ['v{version}']`). An older build compares the value with that text as
        // it stands, and builds the case of every other value. As for `netrc`, the floor
        // stays, and the release that ships it is the version to raise it to.
        //
        // A line that its mark alone lets fail says so (`may-fail`: `marked`), and one that
        // make does not start in a dry run (`shell`: `not_started_in_dry_run`). An older
        // build ignores both, and its `om make -n` prints the first with `|| true` and notes
        // that it does not print the second. It builds the same, so the floor stays.
        //
        // A capture of the plan's own may say the cases of the parameters it runs under
        // (`given`). An older build knows no such key there and refuses the file, so the
        // floor stays.
        //
        // It may say that it is what a variable is, which a command line may give another
        // value (`given_by_command_line`), and a parameter that its value is the name of one
        // file (`one_file`). An older build refuses either key, so the floor stays.
        //
        // A repository's plugins are an option (`robot_plugins`), which `all_robot_plugins`
        // reads. An older build refuses the key by its name, so the floor stays.
        //
        // The text that describes the `tdb` of a `query` says that the document is asked as
        // a dataset holds it. The key is what it was, so the floor stays.
        // A branch, and what a bare build makes, may be for values of the switches in the runs
        // of a case of the parameters, or of values a recipe gives (`under`, beside `given` or
        // `assigned`), a `template` may keep the rows it cannot read in a file (`errors`), and
        // the pattern definitions may be merged with more than their modules (`merged_with`).
        // An older build refuses each of the keys, so the floor stays. So it does for a capture
        // that gives the text of a file (`text_of`).
        //
        // What is made of each name may be made of the words a file holds
        // (`each: '{words:names.txt}'`), and a name left out may hold a `*`. An older build takes
        // the first for the name of a file that is not there and the second for one name, makes
        // nothing or too much, and does not say so. As for `netrc`, the floor stays, and the
        // release that ships them is the version to raise it to.
        //
        // What the variables of the configuration are for a run of other cases of a parameter,
        // or for one that a recipe gives values, is stated in a key of its own
        // (`assigned_cases`), with how conditionals tell a value apart there (`told_by`) and which
        // switches are the run's to give (`left_to_the_run`). An older build refuses a file with a
        // key it does not know, so the floor stays.
        //
        // An `each:` may take one of a pattern's names (`only`), and a word of a capture may be
        // how many there are (`count`). Neither takes a key an older build does not know, so that
        // build refuses the file, and the floor stays. The names a run gives may leave some out
        // (`except`), which an `each:` had already: an older build leaves out the files of a
        // pattern among them as well.
        //
        // A capture of the plan's own may say what is otherwise in its environment than in a
        // recipe's (`environment`). An older build knows no such key there and refuses the
        // file, so the floor stays.
        //
        // Every path is from the directory the build runs in, as the commands of the file
        // name it. An older build takes it for one from the file's own directory, and finds
        // no file where the build runs in `src/ontology`. As for `netrc`, the floor stays,
        // and the release that ships it is the version to raise it to.
        //
        // A `mint` step may state its range (`minted_id_prefix`, `min_id`, `max_id`,
        // `pad_width`) and name nobody's (`id_range_name`), and an older build refuses one
        // that names none. It ignores that the step keeps the temporary terms
        // (`keep_deprecated`) and links the new ones to them (`minted_from_property`). As
        // for `netrc`, the floor stays, and the release that ships them is the version to
        // raise it to.
        //
        // What a line says is on the way to others by a listing, or of a file that is precious
        // too, has a key of its own (`listed_on_the_way`), and a case of the files a run does
        // not keep says which of those it has and has not (`listed`, `not_listed`). A target
        // says of itself that it is phony in the runs an entry is for, where a line says so
        // under a switch that its rule does not stand under (`phony`). An older build refuses
        // each of the keys, so the floor stays.
        //
        // A file may say `standard_build: odk-1.5`, and name the folder of a group of
        // components, mapping sets or translations (`directory`) there. An older build
        // knows no such standard build and refuses the file, so the floor stays.
        //
        // What is made of a name may be made of what the pattern's `*` stands for in it
        // (`{each:match}`). An older build takes the word for text, and a command that prints
        // it does not say so. As for `netrc`, the floor stays, and the release that ships it
        // is the version to raise it to.
        //
        // What a target does where names it needs are one file is stated in a key of its own
        // (`if_one_file`), and so are the variables whose value a run's environment does not
        // give in the runs of a case (`environment_ignored`). An older build refuses either key,
        // so the floor stays.
        //
        // A branch or a goal may be of values a recipe gives in the runs of a case of the
        // parameters (`assigned` with `given`), which an older build takes for every run that is
        // given those values. A parameter may be asked of the run (`origin NAME`,
        // `goals clean`), which an older build takes to have its default in every run. Neither says
        // so. As for `netrc`, the floor stays, and the release that ships them is the version to
        // raise it to.
        //
        // An `each` may take only the names like some texts (`matching`), and each name as often
        // as a run gives it (`repeated`). An older build refuses either key, so the floor stays.
        //
        // The mirror of an import may be another one by the case of a parameter
        // (`mirror_branches`: `given`), and an older build refuses the key. The steps of a mirror
        // may take what commands print (`capture`), at which an older build stops: it runs no
        // such step there. It refuses a script as the shell of the build (`shell`) by name. So
        // the floor stays.
        //
        // The format of 0.6 is not the format of 0.5: a 0.5 build ignores keys a file of
        // this one states (`netrc`, `queries`, `limits`, `expanded`, `merge_axioms` and the
        // others named above), takes a path to be from the file's own directory, and says
        // nothing of either. The version is read before the keys are, so with the floor at
        // 0.6.0 a 0.5 build names the version to move to instead. The schema itself does
        // not change with it.
        const PLAN_SCHEMA_DIGEST: &str = "dbe70be0be59e329";
        let actual = super::schema_digest();
        assert_eq!(
            actual, PLAN_SCHEMA_DIGEST,
            "the plan schema changed.\n\
             Decide whether an older owlmake could still execute the new format:\n\
             * it could  -> leave PLAN_FORMAT_MIN_VERSION alone;\n\
             * it could not -> raise PLAN_FORMAT_MIN_VERSION.\n\
             Then set PLAN_SCHEMA_DIGEST to {actual} in the same commit."
        );
    }
}

#[cfg(test)]
mod round_trip_tests {
    use super::*;
    use crate::plan::Exported;

    /// `Plan -> Spec -> Plan` must be the identity for everything the executor
    /// reads.
    ///
    /// This catches what the module boundary cannot: a field that ingest computes
    /// and execution reads but `spec.rs` forgets to carry. Such a field works
    /// perfectly while the repo can still be re-ingested, and silently reverts to
    /// its default once the plan is all there is. `ImportSpec::source` (serialized,
    /// then overwritten on load) and `on_release_path` (re-derived by position
    /// rather than read back) are both that shape.
    #[test]
    fn plan_survives_a_spec_round_trip() {
        let plan = Plan {
            id: "tiny".into(),
            version: "2026-08-07".into(),
            version_file: None,
            ontology_iri: "http://example.org/tiny.owl".into(),
            use_base_merging: true,
            exclude_iri_patterns: vec!["http://example.org/x*".into()],
            slme_individuals: Some("minimal".into()),
            imports: vec![crate::plan::ImportPlan {
                id: "hp".into(),
                source: "<custom mirror script>".into(),
                output: "imports/hp_import.owl".into(),
                steps: vec![Step::Op(Op::plain_merge(vec!["mirror/hp.owl".into()]))],
                cached: false,
                absent: None,
                product: None,
                mirror_steps: vec![Step::File(crate::build::recipe::FileOp::Touch { paths: vec!["mirror/hp.owl".into()] })],
                mirror_inputs: vec!["hp_version.txt".into()],
                mirror_order_only: vec!["tmp".into()],
                mirror_intermediate: true,
                mirror_outside_its_switch: true,
                mirror_by_its_age: true,
                mirror_by_pattern: true,
                mirror_tests_imports: true,
                mirror_tests_its_switch: true,
                mirror_branches: vec![crate::plan::MirrorBranch {
                    of: crate::plan::BranchOf::Switches(
                        [("BRI".to_string(), "false".to_string()), ("MIR".to_string(), "false".to_string())].into(),
                    ),
                    source: "https://example.org/hp.owl".into(),
                    mirror_steps: vec![Step::File(crate::build::recipe::FileOp::Touch { paths: vec!["mirror/hp.owl".into()] })],
                    mirror_inputs: vec!["other_version.txt".into()],
                    mirror_order_only: vec!["cache".into()],
                    mirror_intermediate: true,
                    mirror_outside_its_switch: true,
                    mirror_by_its_age: true,
                    mirror_by_pattern: true,
                    mirror_tests_imports: true,
                    mirror_tests_its_switch: true,
                }, crate::plan::MirrorBranch {
                    of: crate::plan::BranchOf::Parameters(vec![("WHO".to_string(), crate::plan::Case::Is("bob".into()))]),
                    source: "<custom mirror script>".into(),
                    mirror_steps: vec![Step::File(crate::build::recipe::FileOp::Touch { paths: vec!["mirror/bob.owl".into()] })],
                    mirror_inputs: vec!["bob_version.txt".into()],
                    mirror_order_only: vec![],
                    mirror_intermediate: false,
                    mirror_outside_its_switch: false,
                    mirror_by_its_age: false,
                    mirror_by_pattern: false,
                    mirror_tests_imports: false,
                    mirror_tests_its_switch: false,
                }],
                by_its_rule: false,
            }],
            merged_import: Some("imports/merged_import.owl".into()),
            merged_import_iri: None,
            merged_import_shards: None,
            merged_import_shard_bytes: None,
            variables: [("OTHER_SRC".to_string(), "components/c.owl".to_string())]
                .into_iter()
                .collect(),
            component_gaps: vec![],
            prerequisites: vec![ArtefactPlan {
                target: "tmp/seed.txt".into(),
                input: None,
                needs: vec![],
                order_only: vec![],
                steps: vec![Step::File(crate::build::recipe::FileOp::Touch {
                    paths: vec!["tmp/seed.txt".into()],
                })],
                gaps: vec![],
                absent: Vec::new(),
                missing_rule: false,
                side_effect_only: false,
                stdout_file: None,
                made_by: None,
                own_rule: Some(crate::plan::OwnRule {
                    needs: vec!["extra.txt".into(), "tmp".into()],
                    order_only: vec!["tmp".into()],
                }),
                by_pattern: None,
                always: true,
                phony: true,
                terminal: false,
                not_for: Vec::new(),
                made_with: Vec::new(),
                only_for: None,
                own_variables: [("V".to_string(), Some("one".to_string())), ("W".to_string(), None)].into_iter().collect(),
                not_written_as: [("DIR".to_string(), vec![".".to_string(), "./".to_string()])].into(),
                stem_values: vec![],
                if_one_file: vec![OneFile {
                    names: vec![vec!["{param:X}.txt".into(), "extra.txt".into()]],
                    input: Some("extra.txt".into()),
                    steps: vec![Step::File(FileOp::Touch { paths: vec!["tmp/seed.txt".into()] })],
                }],
                recipe_variables: crate::plan::RecipeVariables {
                    gives: [("L".to_string(), Some("{given:L }more".to_string())), ("M".to_string(), None)].into_iter().collect(),
                    overrides: ["L".to_string()].into_iter().collect(),
                    takes: [("L".to_string(), crate::plan::Taken { default: "base".into(), word: true })].into_iter().collect(),
                    holds: ["N".to_string()].into_iter().collect(),
                },
                intermediate: false,
                branches: vec![],
            }, ArtefactPlan {
                target: "tmp/log.txt".into(),
                needs: vec!["a.txt".into(), "tmp".into()],
                order_only: vec!["tmp".into()],
                steps: vec![
                    Step::Rule {
                        needs: vec!["a.txt".into(), "tmp".into()],
                        order_only: vec!["tmp".into()],
                        input: Some("a.txt".into()),
                        side_effect_only: true,
                        stdout_file: Some("tmp/said.txt".into()),
                        gives: [("V".to_string(), Some("1".to_string())), ("W".to_string(), None)].into(),
                        overrides: ["V".to_string()].into(),
                        by_pattern: false,
                        if_one_file: vec![OneFile {
                            names: vec![vec!["a.txt".into(), "{param:X}".into()]],
                            input: None,
                            steps: vec![Step::File(FileOp::Touch { paths: vec!["tmp/log.txt".into()] })],
                        }],
                    },
                    Step::Shell { command: "./say.sh a.txt".into(), requires: vec![], not_started_in_dry_run: false },
                    Step::Rule {
                        needs: vec![],
                        order_only: vec![],
                        input: None,
                        side_effect_only: false,
                        stdout_file: None,
                        gives: Default::default(),
                        overrides: Default::default(),
                        by_pattern: true,
                        if_one_file: vec![],
                    },
                    Step::File(FileOp::Touch { paths: vec!["tmp/log.txt".into()] }),
                    Step::NextLine,
                    Step::Shell { command: "date >> tmp/log.txt".into(), requires: vec![], not_started_in_dry_run: true },
                ],
                ..ArtefactSpec::named("tmp/log.txt").into_plan()
            }],
            artefacts: vec![ArtefactPlan {
                target: "tiny.owl".into(),
                input: Some("tiny-edit.ofn".into()),
                needs: vec!["tiny-edit.ofn".into()],
                order_only: vec![],
                steps: vec![Step::Op(Op::plain_merge(vec!["tiny-edit.ofn".into()]))],
                gaps: vec![],
                absent: Vec::new(),
                missing_rule: false,
                side_effect_only: false,
                stdout_file: None,
                made_by: None,
                own_rule: None,
                by_pattern: Some(true),
                always: false,
                phony: false,
                terminal: false,
                not_for: Vec::new(),
                made_with: Vec::new(),
                only_for: None,
                own_variables: Default::default(),
                not_written_as: Default::default(),
                stem_values: Vec::new(),
                if_one_file: Vec::new(),
                recipe_variables: Default::default(),
                intermediate: false,
                branches: vec![
                    crate::plan::Branch {
                        steps: vec![Step::File(crate::build::recipe::FileOp::Touch {
                            paths: vec!["tiny.owl".into()],
                        })],
                        by_pattern: Some(false),
                        always: true,
                        phony: true,
                        own_variables: [("V".to_string(), Some("kept".to_string()))].into_iter().collect(),
                        not_written_as: [("DIR".to_string(), vec!["./".to_string()])].into(),
                        recipe_variables: crate::plan::RecipeVariables {
                            gives: [("L".to_string(), Some("kept".to_string()))].into_iter().collect(),
                            ..Default::default()
                        },
                        ..crate::plan::Branch::of(
                            crate::plan::BranchOf::switch("BRI", "false"),
                            &ArtefactSpec::named("tiny.owl").into_plan(),
                        )
                    },
                    crate::plan::Branch {
                        missing_rule: true,
                        ..crate::plan::Branch::of(
                            crate::plan::BranchOf::Parameters(vec![
                                ("MODE".into(), crate::plan::Case::Is("fast".into())),
                                ("WHO".into(), crate::plan::Case::Other),
                            ]),
                            &ArtefactSpec::named("tiny.owl").into_plan(),
                        )
                    },
                    crate::plan::Branch {
                        needs: vec!["data.tsv".into()],
                        ..crate::plan::Branch::of(
                            crate::plan::BranchOf::Assigned(
                                [("TSV".to_string(), "data.tsv".to_string())].into_iter().collect(),
                            ),
                            &ArtefactSpec::named("tiny.owl").into_plan(),
                        )
                    },
                    crate::plan::Branch {
                        needs: vec!["data.tsv".into(), "more.tsv".into()],
                        ..crate::plan::Branch::of(
                            crate::plan::BranchOf::AssignedIn {
                                values: [("TSV".to_string(), "data.tsv".to_string())].into(),
                                cases: vec![("DEEP".to_string(), crate::plan::Case::Is("yes".to_string()))],
                            },
                            &ArtefactSpec::named("tiny.owl").into_plan(),
                        )
                    },
                    crate::plan::Branch {
                        needs: vec!["committed.tsv".into()],
                        ..crate::plan::Branch::of(
                            crate::plan::BranchOf::Together {
                                run: Box::new(crate::plan::BranchOf::Assigned(
                                    [("TSV".to_string(), "data.tsv".to_string())].into(),
                                )),
                                switches: [("BRI".to_string(), "false".to_string())].into(),
                            },
                            &ArtefactSpec::named("tiny.owl").into_plan(),
                        )
                    },
                ],
            }],
            pattern_targets: vec![ArtefactPlan {
                target: "out/{stem}.obo".into(),
                only_for: Some("out/a.obo".into()),
                needs: vec!["in/a.owl".into()],
                ..ArtefactSpec::named("out/{stem}.obo").into_plan()
            }, ArtefactPlan {
                target: "diffr-{stem}".into(),
                made_with: vec!["diffl-{stem}".into()],
                needs: vec!["tmp/left-{stem}".into()],
                steps: vec![Step::Shell { command: "diff tmp/left-{stem} {stem:1} > diff_{stem}.txt".into(), requires: vec![], not_started_in_dry_run: false }],
                stem_values: vec![crate::plan::stem_values::StemValue::LookUp {
                    of: "{stem}".into(),
                    values: [("human".to_string(), "NCBITaxon:9606".to_string())].into_iter().collect(),
                    variable: "TAXON_{of}".into(),
                }],
                ..ArtefactSpec::named("diffr-{stem}").into_plan()
            }],
            default_targets: vec!["tiny.owl".into(), "qc".into()],
            stops: vec![crate::plan::StopCase {
                of: crate::plan::BranchOf::Parameters(vec![("QUICK".into(), crate::plan::Case::Is(String::new()))]),
                under: [("MIR".to_string(), "true".to_string())].into(),
                text: "QUICK is not set, and FAST is {param:FAST}".into(),
            }],
            default_target_cases: vec![
                crate::plan::GoalCase {
                    of: crate::plan::BranchOf::switch("BRI", "false"),
                    targets: vec!["tiny.owl".into()],
                },
                crate::plan::GoalCase {
                    of: crate::plan::BranchOf::Parameters(vec![(
                        "MODE".into(),
                        crate::plan::Case::Is("fast".into()),
                    )]),
                    targets: vec!["qc".into()],
                },
                crate::plan::GoalCase {
                    of: crate::plan::BranchOf::Assigned(
                        [("TSV".to_string(), "data.tsv".to_string())].into_iter().collect(),
                    ),
                    targets: vec!["tmp/seed.txt".into()],
                },
                crate::plan::GoalCase {
                    of: crate::plan::BranchOf::Together {
                        run: Box::new(crate::plan::BranchOf::Parameters(vec![("MODE".into(), crate::plan::Case::Other)])),
                        switches: [("BRI".to_string(), "false".to_string()), ("MIR".to_string(), "false".to_string())].into(),
                    },
                    targets: vec!["qc".into(), "tiny.owl".into()],
                },
            ],
            phony: vec!["qc".into()],
            transient_targets: vec![],
            listed_on_the_way: vec!["c.y".into()],
            transient_target_cases: vec![crate::plan::TransientCase {
                of: crate::plan::BranchOf::switch("MIR", "false"),
                targets: vec!["a.mid".into()],
                kept: vec!["{stem}.mid".into()],
                precious: vec!["src/ontology/mirror/hp.owl".into()],
                not_precious: vec!["src/ontology/imports/{stem}_import.owl".into()],
                listed: vec!["b.y".into()],
                not_listed: vec!["c.y".into()],
            }],
            delete_on_error: true,
            precious: vec!["src/ontology/imports/{stem}_import.owl".into()],
            captures: vec![],
            parameters: [(
                "QUICK".to_string(),
                crate::plan::Parameter {
                    default: "false".into(),
                    no_pattern: true,
                    command_line_only: true,
                    held_in_environment: Some(crate::plan::HeldInEnvironment::Processes),
                    defaults_given: vec![crate::plan::DefaultGiven {
                        assigned: [("TSV".to_string(), "data.tsv".to_string())].into(),
                        default: "{param:SLOW} true".into(),
                        command_line_only: true,
                    }],
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            native_targets: vec![],
            edit_file: Some("tiny-edit.ofn".into()),
            catalog_file: Some("catalog-v001.xml".into()),
            dosdp: None,
            emulate_odk_version: Some((1, 6, 1)),
            emulate_robot_version: Some((1, 9, 10)),
            strict: true,
            xml_entities: true,
            refresh_groups: vec![crate::plan::RefreshGroup {
                name: "imports".into(),
                flag: "IMP".into(),
                targets: vec!["imports/merged_import.owl".into()],
                default: crate::plan::Freshness::Keep,
            }],
            gating_flags: [("BRI".to_string(), "true".to_string())].into_iter().collect(),
            switch_words: [(
                "BRI".to_string(),
                crate::plan::SwitchWords {
                    compared_with: ["false".to_string()].into(),
                    compared_stripped_with: ["yes".to_string()].into(),
                    held: ["true".to_string()].into(),
                },
            )]
            .into(),
            assigned: [
                ("SRC".to_string(), Some("x-edit.owl".to_string())),
                ("FILES".to_string(), None),
                ("TSV".to_string(), Some(String::new())),
            ]
            .into_iter()
            .collect(),
            recipe_assignments: vec![[("TSV".to_string(), "data.tsv".to_string())].into_iter().collect()],
            exported: [
                ("http_proxy".to_string(), Exported::Text("http://{param:QUICK}/".into())),
                (
                    "LINES".to_string(),
                    Exported::Made {
                        value: "{capture:1} of them".into(),
                        commands: vec![crate::plan::step::Capture {
                            command: "wc -l < a.txt".into(),
                            words: vec![],
                            on_demand: false,
                            requires: vec!["wc".into()],
                            as_assignment: Some(crate::plan::step::Assigned {
                                before: crate::plan::step::Beside::Text,
                                after: crate::plan::step::Beside::Nothing,
                            }),
                            expanded: false,
                            strip: false,
                            word: false,
                            single_quoted: true,
                            prints_nothing: true,
                            given_by_command_line: false,
                            message: Some(crate::plan::step::Message::Warning("{capture:1} lines".into())),
                            under: [("MIR".to_string(), "false".to_string())].into(),
                            given: vec![crate::plan::Given::of(&[("WHO".to_string(), crate::plan::Case::Other)])],
                            environment: [
                                ("LATE".to_string(), None),
                                ("EARLY".to_string(), Some(Exported::Text("{capture:DAY}".into()))),
                            ]
                            .into(),
                        }],
                        overrides: true,
                        replaces: false,
                    },
                ),
                (
                    "NAME".to_string(),
                    Exported::Made { value: "mine".into(), commands: vec![], overrides: false, replaces: true },
                ),
                ("SECRET".to_string(), Exported::Withheld(crate::plan::Withheld)),
                ("TOLD".to_string(), Exported::Given { command_line_only: true }),
            ]
            .into_iter()
            .collect(),
            run_options: vec![crate::plan::RunOption::DryRun, crate::plan::RunOption::KeepGoing],
            exported_cases: vec![
                crate::plan::ExportCase {
                    of: crate::plan::BranchOf::switch("BRI", "false"),
                    exported: [("http_proxy".to_string(), None)].into_iter().collect(),
                    shell: Some(crate::plan::RecipeShell::of("scripts/wrap.sh", "-c")),
                },
                crate::plan::ExportCase {
                    of: crate::plan::BranchOf::Parameters(vec![("MODE".into(), crate::plan::Case::Other)]),
                    exported: [("MODE".to_string(), Some(Exported::Text("other".into())))].into_iter().collect(),
                    shell: None,
                },
                crate::plan::ExportCase {
                    of: crate::plan::BranchOf::Parameters(vec![
                        ("LIST".into(), crate::plan::Case::Unnamed),
                        ("MODE".into(), crate::plan::Case::Replaced(None)),
                        ("WHO".into(), crate::plan::Case::Replaced(Some("me".into()))),
                    ]),
                    exported: [("MODE".to_string(), Some(Exported::Text("{param:MODE}".into())))].into_iter().collect(),
                    shell: None,
                },
                crate::plan::ExportCase {
                    of: crate::plan::BranchOf::Assigned(
                        [("TSV".to_string(), "data.tsv".to_string())].into_iter().collect(),
                    ),
                    exported: [("TABLE".to_string(), Some(Exported::Text("data.tsv".into())))].into_iter().collect(),
                    shell: None,
                },
            ],
            shell: crate::plan::RecipeShell::of("bash", "-eu -o pipefail -c"),
            switch_variables: vec![
                crate::plan::SwitchVariables {
                    of: crate::plan::BranchOf::switch("BRI", "false"),
                    assigned: [("TABLE".to_string(), Some("none.tsv".to_string())), ("STAMP".to_string(), None)].into(),
                    fixed: Default::default(),
                    inputs: [("VERSION".to_string(), crate::plan::Parameter { default: "4".into(), ..Default::default() })].into(),
                },
                crate::plan::SwitchVariables {
                    of: crate::plan::BranchOf::Switches(
                        [("BRI".to_string(), "false".to_string()), ("MIR".to_string(), "false".to_string())].into(),
                    ),
                    assigned: Default::default(),
                    fixed: [("EXTRA".to_string(), "a.txt".to_string())].into(),
                    inputs: Default::default(),
                },
            ],
            assigned_cases: {
                use crate::plan::{AssignedCase, BranchOf, Case};
                let given = || BranchOf::Parameters(vec![("MODE".to_string(), Case::Is("fast".to_string()))]);
                let by_a_recipe = BranchOf::Assigned([("TSV".to_string(), "data.tsv".to_string())].into());
                let switches = [("BRI".to_string(), "false".to_string())].into();
                let assigned = |value: Option<&str>| [("TABLE".to_string(), value.map(str::to_string))].into();
                let fixed = [("EXTRA".to_string(), "b.txt".to_string())];
                let told_by = [("EXTRA".to_string(), crate::plan::SwitchWords::default())];
                let together = BranchOf::Together { run: Box::new(given()), switches };
                vec![
                    AssignedCase {
                        fixed: fixed.into(),
                        told_by: told_by.into(),
                        left_to_the_run: ["QUICK".to_string()].into(),
                        environment_ignored: ["MODE".to_string()].into(),
                        assigned: assigned(Some("fast.tsv")),
                        ..AssignedCase::of(given())
                    },
                    AssignedCase { assigned: assigned(None), ..AssignedCase::of(together) },
                    AssignedCase { assigned: assigned(Some("data.tsv")), ..AssignedCase::of(by_a_recipe) },
                ]
            },
        };

        let spec = OwlmakeSpec::from_plan(&plan);
        let held = serde_json::to_value(&spec).unwrap();
        let mut said = to_value(&spec).unwrap();
        assert_ne!(said, held, "a file has every word of the plan as the plan has it");
        as_the_plan_has_it(&mut said, std::path::Path::new(".")).unwrap();
        assert_eq!(said, held, "what a file says is not what the plan holds");

        let back = spec.into_plan(std::path::Path::new("."));

        // Every field the executor reads must survive. Listed one by one rather
        // than compared wholesale so a NEW field forces a decision here.
        assert_eq!(back.id, plan.id);
        // A target's place in the release survives: the one list of targets says
        // which are artefacts, and the split comes back as it went.
        assert_eq!(back.artefacts.len(), 1, "the artefact was not read back as one");
        assert_eq!(back.artefacts[0].target, "tiny.owl");
        assert_eq!(
            back.artefacts[0].by_pattern,
            Some(true),
            "by_pattern was dropped: a target a pattern target makes would then have a rule while what it \
             is made from is not there"
        );
        assert_eq!(back.prerequisites.len(), 2, "the prerequisites were not read back as two");
        assert_eq!(back.prerequisites[0].target, "tmp/seed.txt");
        assert_eq!(
            back.prerequisites[0].own_rule, plan.prerequisites[0].own_rule,
            "own_rule was dropped: a target no pattern target can make would then fail, though its \
             own rule gives it nothing to run"
        );
        assert_eq!(
            format!("{:?}", back.prerequisites[1].steps),
            format!("{:?}", plan.prerequisites[1].steps),
            "what one of a target's rules says of itself was dropped: it would be run for the needs of another"
        );
        assert_eq!(
            (back.prerequisites[0].always && back.prerequisites[0].phony, &back.prerequisites[0].own_variables),
            (true, &plan.prerequisites[0].own_variables),
            "a target made on every run would be left as it is, or a run that gives a variable of its own \
             another value would be built under the plan's"
        );
        assert_eq!(
            (back.artefacts[0].branches[0].always && back.artefacts[0].branches[0].phony, &back.artefacts[0].branches[0].own_variables),
            (true, &plan.artefacts[0].branches[0].own_variables),
            "what a branch says of its target's making was dropped"
        );
        assert_eq!(
            (&back.prerequisites[0].recipe_variables, &back.artefacts[0].branches[0].recipe_variables),
            (&plan.prerequisites[0].recipe_variables, &plan.artefacts[0].branches[0].recipe_variables),
            "a target would be made with another value than the recipes run before it give it"
        );
        assert_eq!(
            back.artefacts[0].branches[0].by_pattern,
            Some(false),
            "by_pattern was dropped of a branch: a target that has a rule of its own under a switch would then \
             stand where what that rule needs is not there"
        );
        assert_eq!(
            back.pattern_targets.iter().map(ArtefactSpec::from_plan).map(|t| serde_json::to_value(t).unwrap()).collect::<Vec<_>>(),
            plan.pattern_targets.iter().map(ArtefactSpec::from_plan).map(|t| serde_json::to_value(t).unwrap()).collect::<Vec<_>>(),
            "a pattern target was dropped, or read back as a target of one name: a name of its shape \
             could then not be built once the plan is all there is"
        );
        assert_eq!(
            back.pattern_targets[0].stem_values, plan.pattern_targets[0].stem_values,
            "stem_values was dropped: a target made for a name would then hold `{{stem:1}}` as it is written"
        );
        assert_eq!(
            (&back.imports[0].mirror_inputs, &back.imports[0].mirror_order_only),
            (&plan.imports[0].mirror_inputs, &plan.imports[0].mirror_order_only),
            "what a mirror needs was dropped: its steps would run before it is there"
        );
        assert!(back.imports[0].mirror_intermediate, "a missing mirror would no longer make its module again");
        assert!(back.imports[0].mirror_outside_its_switch, "`MIR=false` would keep a mirror whose rule it leaves");
        assert!(back.imports[0].mirror_by_its_age, "a mirror that is there would be made again in every run");
        assert!(back.imports[0].mirror_by_pattern, "a mirror that is there would be made of a file that is not");
        assert!(back.imports[0].mirror_tests_imports, "`IMP=false` would fetch the mirror");
        assert_eq!(
            format!("{:?}", back.imports[0].mirror_branches),
            format!("{:?}", plan.imports[0].mirror_branches),
            "a run that turns a switch off would make the mirror by the rule there is with it on"
        );
        assert_eq!(back.version, plan.version);
        assert_eq!(back.ontology_iri, plan.ontology_iri);
        assert_eq!(back.use_base_merging, plan.use_base_merging);
        assert_eq!(back.exclude_iri_patterns, plan.exclude_iri_patterns);
        assert_eq!(back.slme_individuals, plan.slme_individuals);
        assert_eq!(back.merged_import, plan.merged_import);
        assert_eq!(back.variables, plan.variables);
        assert_eq!(back.default_targets, plan.default_targets, "default_targets was dropped");
        assert_eq!(back.phony, plan.phony, "phony was dropped");
        assert_eq!(back.edit_file, plan.edit_file, "edit_file was dropped");
        assert_eq!(back.catalog_file, plan.catalog_file, "catalog_file was dropped");
        assert_eq!(
            back.emulate_robot_version, plan.emulate_robot_version,
            "emulate_robot_version was dropped — every .json artefact changes shape, and \
             so does every artefact downstream of a `query --update`"
        );
        assert_eq!(back.strict, plan.strict, "strict was dropped");
        assert_eq!(back.xml_entities, plan.xml_entities, "xml_entities was dropped");
        assert_eq!(
            back.artefacts[0].branches.len(),
            plan.artefacts[0].branches.len(),
            "branches was dropped — flipping a switch would then leave the target with no \
             recipe at all, which is the fault the field exists to prevent"
        );
        for (was, is) in plan.artefacts[0].branches.iter().zip(&back.artefacts[0].branches) {
            assert_eq!(was.of, is.of, "what selects a branch changed");
            assert_eq!(was.missing_rule, is.missing_rule, "a branch with no rule gained one");
            assert_eq!(was.needs, is.needs, "what a branch needs changed");
        }
        assert_eq!(back.default_target_cases, plan.default_target_cases, "default_target_cases was dropped");
        assert_eq!(back.transient_target_cases, plan.transient_target_cases, "transient_target_cases was dropped");
        assert_eq!(back.listed_on_the_way, plan.listed_on_the_way, "listed_on_the_way was dropped");
        assert_eq!(back.stops, plan.stops, "stops was dropped: a run the build stops would build");
        assert_eq!(
            back.gating_flags, plan.gating_flags,
            "gating_flags was dropped — a switch the plan cannot vary would then \
             be silently accepted"
        );
        assert_eq!(
            back.switch_words, plan.switch_words,
            "switch_words was dropped: a run would be given the half of a switch its value sounds like"
        );
        assert_eq!(
            back.assigned, plan.assigned,
            "assigned was dropped: a variable the plan is written under would then be taken \
             for a name the build never reads"
        );
        assert_eq!(
            back.parameters, plan.parameters,
            "a parameter was dropped or changed: one only a command line gives would then be \
             read from the environment"
        );
        assert_eq!(
            back.recipe_assignments, plan.recipe_assignments,
            "recipe_assignments was dropped: a make a recipe starts with the values it gives \
             would then be refused"
        );
        assert_eq!(back.exported, plan.exported, "exported was dropped: no process a step starts would find it");
        assert_eq!(back.exported_cases, plan.exported_cases, "exported_cases was dropped");
        assert_eq!(back.run_options, plan.run_options, "run_options was dropped");
        assert_eq!(back.shell, plan.shell, "shell was dropped");
        assert_eq!(back.delete_on_error, plan.delete_on_error, "delete_on_error was dropped");
        assert_eq!(back.precious, plan.precious, "precious was dropped");
        assert_eq!(
            back.switch_variables, plan.switch_variables,
            "switch_variables was dropped: a run could give a variable a value its switches do not have it take"
        );
        assert_eq!(
            back.assigned_cases, plan.assigned_cases,
            "assigned_cases was dropped: a run could give a variable a value its parameters do not have it take"
        );
    }

    /// Every option of a `remove` and a `filter` survives the spec, and each
    /// comes back as the command it was.
    #[test]
    fn selection_options_survive_a_spec_round_trip() {
        let spec = SelectionSpec {
            terms: vec!["UBERON:1".into()],
            term_files: vec!["terms.txt".into()],
            include_terms: vec!["UBERON:2".into()],
            include_term_files: vec!["include.txt".into()],
            exclude_terms: vec!["BFO:0000050".into()],
            exclude_term_files: vec!["exclude.txt".into()],
            selects: vec!["self parents".into(), "object-properties".into()],
            axioms: vec!["internal".into()],
            base_iri: vec!["http://example.org/X_".into()],
            trim: Some(false.into()),
            signature: Some(crate::cmd::Switch::Text("TRUE".into())),
            preserve_structure: Some(false.into()),
            allow_punning: Some(true.into()),
            drop_axiom_annotations: vec!["oboInOwl:source=ZFIN curators/2020".into(), "all".into()],
            ontology_iri: None,
        };
        match StepSpec::from_op(&Op::Remove(spec.clone())).into_step() {
            Step::Op(Op::Remove(back)) => assert_eq!(back, spec),
            other => panic!("remove came back as {other:?}"),
        }
        let spec = SelectionSpec { ontology_iri: Some("http://example.org/kept.owl".into()), ..spec };
        match StepSpec::from_op(&Op::Filter(spec.clone())).into_step() {
            Step::Op(Op::Filter(back)) => assert_eq!(back, spec),
            other => panic!("filter came back as {other:?}"),
        }
    }

    /// A step's switches, the options it does not read and the line it
    /// refuses survive the spec.
    #[test]
    fn switches_and_refusals_survive_a_spec_round_trip() {
        let steps = [
            Step::Op(Op::Extract {
                method: "BOT".into(),
                terms: vec![],
                term_files: vec!["terms.txt".into()],
                copy_ontology_annotations: true,
                individuals: Some("exclude".into()),
                branch_from_terms: vec![],
                branch_from_term_files: vec![],
                lower_terms: vec![],
                lower_term_files: vec![],
                upper_terms: vec![],
                upper_term_files: vec![],
                intermediates: None,
                force: true,
                exclude_imports: true,
                annotate_with_source: true,
                sources: Some("sources.tsv".into()),
                output_iri: Some("http://example.org/module.owl".into()),
            }),
            Step::Op(Op::Extract {
                method: "MIREOT".into(),
                terms: vec![],
                term_files: vec![],
                copy_ontology_annotations: false,
                individuals: None,
                branch_from_terms: vec!["X:1".into()],
                branch_from_term_files: vec!["branch.txt".into()],
                lower_terms: vec!["X:2".into()],
                lower_term_files: vec!["lower.txt".into()],
                upper_terms: vec!["X:3".into()],
                upper_term_files: vec!["upper.txt".into()],
                intermediates: Some("minimal".into()),
                force: false,
                exclude_imports: false,
                annotate_with_source: false,
                sources: None,
                output_iri: None,
            }),
            Step::Op(Op::Reduce {
                reasoner: Some("ELK".into()),
                include_subproperties: Some(true),
                preserve_annotated_axioms: true,
                named_classes_only: true,
            }),
            Step::Op(Op::Merge {
                inputs: vec!["a.owl".into(), "http://example.org/b.owl".into()],
                inputs_matching: vec!["parts/*.owl".into()],
                collapse_import_closure: Some(false),
                include_annotations: true,
                annotate_defined_by: true,
                annotate_derived_from: true,
                catalog: Some("c.xml".into()),
            }),
            Step::Op(Op::Unmerge { second_input: Some("a.owl".into()), matching: None, catalog: Some("c.xml".into()) }),
            Step::Op(Op::Unmerge { second_input: None, matching: Some("parts/*.owl".into()), catalog: None }),
            Step::Op(Op::Template {
                templates: vec!["t.tsv".into()],
                external_template: Some("e.tsv".into()),
                merge: true,
                collapse_import_closure: true,
                ancestors: true,
                force: true,
                errors: Some("errors.tsv".into()),
            }),
            Step::UnsupportedOptions {
                command: "reason".into(),
                options: vec!["--preserve-annotated-axioms true".into()],
            },
            Step::Refused { message: "UNKNOWN ARG ERROR unknown command or option: --no-check".into() },
        ];
        for step in steps {
            let back = StepSpec::from_step(&step).into_step();
            assert_eq!(format!("{back:?}"), format!("{step:?}"));
        }
    }

    /// Every prefix option of a chain survives the spec.
    #[test]
    fn prefix_options_survive_a_spec_round_trip() {
        let op = Op::Prefixes {
            prefixes: Some("config/prefixes.json".into()),
            noprefixes: true,
            add_prefixes: vec!["config/context.json".into()],
            prefix: vec!["ex: http://example.org/ex#".into()],
            add_prefix: vec!["obo: http://purl.obolibrary.org/obo/".into()],
        };
        let back = StepSpec::from_op(&op).into_step();
        assert_eq!(format!("{back:?}"), format!("{:?}", Step::Op(op)));
    }

    /// What a step gives the command it starts in its environment is written into the
    /// plan and read back; a step that gives it nothing names the command alone.
    #[test]
    fn what_a_command_is_given_survives_a_spec_round_trip() {
        let step = |environment: &[&str]| Step::OwlmakeCli {
            name: "make".into(),
            args: vec!["notes".into()],
            environment: environment.iter().map(|given| given.to_string()).collect(),
            not_started_in_dry_run: false,
        };
        for (given, written) in [
            (&["WHO=me", "TEAM=a b"][..], r#""command":{"name":"make","environment":["WHO=me","TEAM=a b"]}"#),
            (&[], r#""command":"make""#),
        ] {
            let stated = serde_json::to_string(&StepSpec::from_step(&step(given))).unwrap();
            assert!(stated.contains(written), "{stated}");
            let back: StepSpec = serde_json::from_str(&stated).unwrap();
            assert!(matches!(back.into_step(), Step::OwlmakeCli { environment, .. } if environment == given), "{stated}");
        }
    }

    /// A fetch's coding is written into the plan and read back; one that asks
    /// for no coding and keeps the bytes as sent says nothing.
    #[test]
    fn a_fetch_coding_survives_a_spec_round_trip() {
        use crate::build::recipe::FileOp;
        use crate::io::Coding;
        for (coding, written) in [
            (Coding::AsSent, None),
            (Coding::Identity, Some("coding: identity")),
            (Coding::Decoded, Some("coding: decoded")),
            (Coding::DecodedUnlessGzipFile, Some("coding: decoded_unless_gzip_file")),
        ] {
            let step = Step::File(FileOp::Fetch { url: "http://x/a.owl.gz".into(), dst: "a.owl.gz".into(), coding, headers: Vec::new(), form: Vec::new(), server_time: false, create_dirs: false, netrc: Default::default(), limits: Default::default() });
            let spec = StepSpec::from_step(&step);
            let text = serde_yaml::to_string(&spec).unwrap();
            match written {
                Some(line) => assert!(text.contains(line), "{text}"),
                None => assert!(!text.contains("coding"), "{text}"),
            }
            let back = serde_yaml::from_str::<StepSpec>(&text).unwrap().into_step();
            assert_eq!(format!("{back:?}"), format!("{step:?}"));
        }
    }

    /// Every option of an annotate step survives the spec.
    #[test]
    fn annotate_options_survive_a_spec_round_trip() {
        let op = Op::Annotate(AnnotateSpec {
            ontology_iri: Some("http://example.org/x.owl".into()),
            version_iri: Some("http://example.org/v1/x.owl".into()),
            annotations: vec![("rdfs:comment".into(), "c".into())],
            link_annotations: vec![("rdfs:seeAlso".into(), "http://example.org/y".into())],
            language_annotations: vec![("rdfs:label".into(), "chien".into(), "fr".into())],
            typed_annotations: vec![("rdfs:comment".into(), "5".into(), "xsd:integer".into())],
            axiom_annotations: vec!["rdfs:comment".into(), "x".into()],
            annotation_files: vec!["extra.owl".into()],
            remove_annotations: true,
            interpolate: true,
            annotate_defined_by: true,
            annotate_derived_from: true,
        });
        let back = StepSpec::from_op(&op).into_step();
        assert_eq!(format!("{back:?}"), format!("{:?}", Step::Op(op)));
    }

    #[test]
    fn materialize_options_survive_a_spec_round_trip() {
        let op = Op::Materialize {
            reasoner: Some("hermit".into()),
            create_new_ontology: Some(true),
            properties: vec!["BFO:0000050".into()],
            term_files: vec!["terms.txt".into()],
        };
        let back = StepSpec::from_op(&op).into_step();
        assert_eq!(format!("{back:?}"), format!("{:?}", Step::Op(op)));
    }

    /// A collapse step's threshold travels as the text the recipe gave.
    #[test]
    fn collapse_threshold_survives_a_spec_round_trip() {
        let op = Op::Collapse {
            precious: vec!["EX:1".into()],
            precious_files: vec!["precious.txt".into()],
            threshold: Some("x".into()),
        };
        let back = StepSpec::from_op(&op).into_step();
        assert_eq!(format!("{back:?}"), format!("{:?}", Step::Op(op)));
    }

    /// A simple subset names its ID space, or names none and keeps the one the
    /// ontology's own IRI names; the file says which, and an absent `ont_id`
    /// stays absent.
    #[test]
    fn simple_subset_id_space_survives_a_spec_round_trip() {
        for ont_id in [Some("wbbt".to_string()), None] {
            let op = Op::SimpleSubset { ont_id };
            let text = serde_yaml::to_string(&StepSpec::from_op(&op)).unwrap();
            assert_eq!(text.contains("ont_id"), matches!(op, Op::SimpleSubset { ont_id: Some(_) }), "{text}");
            let back = serde_yaml::from_str::<StepSpec>(&text).unwrap().into_step();
            assert_eq!(format!("{back:?}"), format!("{:?}", Step::Op(op)));
        }
    }

    /// `into_plan` takes a `&Path`, not a repo. If this stops compiling because
    /// the parameter has widened to `&OdkRepo`, that is the failure it guards:
    /// loading a plan file must not be able to consult anything but the plan.
    #[test]
    fn loading_a_plan_needs_only_a_directory() {
        let spec = OwlmakeSpec::from_plan(&Plan {
            id: "x".into(),
            version: "1".into(),
            version_file: None,
            ontology_iri: "http://example.org/x.owl".into(),
            use_base_merging: false,
            exclude_iri_patterns: vec![],
            slme_individuals: None,
            imports: vec![],
            merged_import: None,
            merged_import_iri: None,
            merged_import_shards: None,
            merged_import_shard_bytes: None,
            variables: Default::default(),
            component_gaps: vec![],
            prerequisites: vec![],
            pattern_targets: vec![],
            artefacts: vec![],
            default_targets: vec![],
            default_target_cases: vec![],
            stops: vec![],
            phony: vec![],
            transient_targets: vec![],
            listed_on_the_way: vec![],
            transient_target_cases: vec![],
            delete_on_error: true,
            precious: vec!["src/ontology/imports/{stem}_import.owl".into()],
            captures: vec![],
            parameters: Default::default(),
            native_targets: vec![],
            edit_file: None,
            catalog_file: None,
            dosdp: None,
            emulate_odk_version: Some((1, 6, 0)),
            emulate_robot_version: Some((1, 9, 8)),
            strict: false,
            xml_entities: false,
            refresh_groups: vec![],
            gating_flags: Default::default(),
            switch_words: Default::default(),
            assigned: Default::default(),
            recipe_assignments: Vec::new(),
            exported: Default::default(),
            exported_cases: Vec::new(),
            run_options: Vec::new(),
            shell: Default::default(),
            switch_variables: Vec::new(),
            assigned_cases: Vec::new(),
        });
        let _: Plan = spec.into_plan(std::path::Path::new("/nonexistent"));
    }
}

#[cfg(test)]
mod parameter_tests {
    use super::*;

    fn plan(steps: &str) -> Plan {
        let text = format!(
            "min_owlmake_version: 0.4.27\nuse_builtin_rules: false\nversion: '{{today}}'\n\
             parameters:\n  WHO: {{}}\n  TAG:\n    word: true\n\
             targets:\n- target: out.txt\n  steps:\n{steps}"
        );
        let spec: OwlmakeSpec = serde_yaml::from_str(&text).expect("the plan reads");
        spec.into_plan(Path::new("."))
    }

    fn given(who: &str, tag: &str) -> Vec<(String, String)> {
        vec![("WHO".to_string(), who.to_string()), ("TAG".to_string(), tag.to_string())]
    }

    fn bound(steps: &str, who: &str, tag: &str) -> Result<String> {
        let plan = bind_parameters(plan(steps), &given(who, tag), Path::new("/build/dir"))?;
        Ok(serde_yaml::to_string(&OwlmakeSpec::from_plan(&plan)).unwrap())
    }

    const STEPS: &str = "  - op: print\n    message: who={param:WHO} tag={param:TAG}\n    dst: out.txt\n  \
                         - op: shell\n    command: echo {param:WHO} {param:TAG} in {curdir}\n";

    /// A shell's command line takes a value as part of the line, and text a
    /// step takes as it stands takes it as plain text.
    /// A target named by what a run gives has that name wherever the plan states it, and a value
    /// that gives it no name of its own is refused.
    #[test]
    fn a_target_is_named_by_what_a_run_gives() {
        let text = "use_builtin_rules: false\ndefault_targets: ['{param:X}.out']\nparameters: {X: {}}\n\
                    stops: [{given: [{parameter: X, unnamed: true}], text: set X}]\ntargets:\n\
                    - {target: '{param:X}.out', needs: [a.txt], steps: [{op: shell, command: 'cp a.txt {param:path X}.out'}]}\n\
                    - {target: other.out, needs: ['{param:X}.out'], steps: [{op: shell, command: 'cp {param:path X}.out other.out'}]}\n";
        let named = |value: Option<&str>| -> Result<Plan> {
            let plan = serde_yaml::from_str::<OwlmakeSpec>(text)?.into_plan(Path::new("."));
            Ok(name_targets(&plan, &|_| value.map(str::to_string), Path::new("."))?.unwrap_or(plan))
        };
        for (value, name) in [("q", "q.out"), ("./d/q", "d/q.out")] {
            let plan = named(Some(value)).unwrap();
            let of = |target: &str| plan.artefacts.iter().chain(&plan.prerequisites).find(|a| a.target == target);
            assert!(of(name).is_some(), "`{name}` is no target");
            assert_eq!(of("other.out").map(|a| a.needs.clone()), Some(vec![name.to_string()]));
            assert_eq!(plan.default_targets, [name]);
        }
        for (value, why) in [("other", "which another rule of the build makes"), ("a b", "one path in plain text"), ("%", "one path in plain text"), ("", "one that opens with a `.`")] {
            let refused = named(Some(value)).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(refused.contains(&format!("`X={value}`")) && refused.contains(why), "`X={value}`: {refused}");
        }
        // A run that names no value is stopped, whatever its targets are called.
        assert!(named(None).is_ok());
    }

    /// A file that a target needs and a run names, and that a pattern target makes, is what the
    /// plan has by that name: the target that states it under the default, one with a rule of its
    /// own, or what the pattern target makes. No run is refused for it, whether or not it names
    /// a value.
    #[test]
    fn a_file_a_pattern_target_makes_is_looked_for_by_what_a_run_gives() {
        let text = "use_builtin_rules: false\ndefault_targets: [out.txt]\nparameters: {X: {default: d}}\ntargets:\n\
                    - {target: d.in, steps: [{op: shell, command: 'echo d.in > d.in'}], branches: [{given: [{parameter: X}], missing_rule: true}]}\n\
                    - {target: '{param:X}.in', missing_rule: true, branches: [{given: [{parameter: X}], steps: [{op: shell, command: 'echo {param:path X}.in > {param:path X}.in'}], by_pattern: true}]}\n\
                    - {target: '{stem}.in', steps: [{op: shell, command: 'echo {stem}.in > {stem}.in'}]}\n\
                    - {target: own.in, steps: [{op: shell, command: 'echo own > own.in'}]}\n\
                    - {target: out.txt, needs: [d.in, e.in], steps: [{op: shell, command: 'cat d.in e.in > out.txt'}], \
                    branches: [{given: [{parameter: X}], needs: ['{param:X}.in', e.in], steps: [{op: shell, command: 'cat {param:path X}.in e.in > out.txt'}]}]}\n";
        let named = |value: Option<&str>| -> Result<Plan> {
            let plan = serde_yaml::from_str::<OwlmakeSpec>(text)?.into_plan(Path::new("."));
            Ok(name_targets(&plan, &|_| value.map(str::to_string), Path::new("."))?.unwrap_or(plan))
        };
        for value in [None, Some("d"), Some("own"), Some("other"), Some("./other"), Some("e")] {
            let plan = named(value).unwrap_or_else(|e| panic!("{value:?}: {e:#}"));
            let targets: Vec<&str> = plan.artefacts.iter().chain(&plan.prerequisites).map(|a| a.target.as_str()).collect();
            assert_eq!(targets, ["d.in", "own.in", "out.txt"], "{value:?}");
            let out = plan.prerequisites.iter().find(|a| a.target == "out.txt").unwrap();
            // What needs it is stated by the name in the case of a run that gives one.
            let needs = value.map_or(&out.needs, |_| &out.branches[0].needs);
            let name = crate::plan::plain_name(value.unwrap_or("d"));
            assert_eq!(*needs, [format!("{name}.in"), "e.in".to_string()], "{value:?}");
        }
    }

    #[test]
    fn a_step_is_given_the_value_of_each_parameter_it_refers_to() {
        let text = bound(STEPS, "bob smith", "v1").unwrap();
        assert!(text.contains("message: who=bob smith tag=v1"), "{text}");
        assert!(text.contains("command: echo bob smith v1 in /build/dir"), "{text}");
        assert!(!text.contains("{param:") && !text.contains("{curdir}"), "{text}");
    }

    /// A value a shell would have read as more than text is the shell's to
    /// read: in a command line it stands as given, and in text a step takes as
    /// it stands it is refused, by the parameter's name.
    #[test]
    fn a_value_a_shell_would_read_otherwise_is_refused_where_no_shell_reads_it() {
        let shell_only = "  - op: shell\n    command: echo {param:WHO}\n";
        assert!(bound(shell_only, "a\"b $(date)", "v1").unwrap().contains("echo a\"b $(date)"));
        // It is the target that is refused, and says so where a run comes to it.
        let refused = bound(STEPS, "a\"b", "v1").unwrap();
        assert!(refused.contains("op: refused") && !refused.contains("op: print"), "{refused}");
        assert!(refused.contains("WHO=a\"b") && refused.contains("message"), "{refused}");
        // One taken inside an unquoted word is one word, or the step is not
        // the step the line was.
        let refused = bound(STEPS, "bob", "two words").unwrap();
        assert!(refused.contains("TAG=two words") && refused.contains("one word"), "{refused}");
    }

    /// A plan names its paths, and refers only to parameters it declares.
    #[test]
    fn a_parameter_in_a_path_or_one_the_plan_does_not_declare_is_refused() {
        let in_path = "  - op: print\n    message: x\n    dst: '{param:WHO}.txt'\n";
        let refused = bound(in_path, "bob", "v1").unwrap_err().to_string();
        assert!(refused.contains("`dst`") && refused.contains("WHO"), "{refused}");
        let undeclared = "  - op: shell\n    command: echo {param:OTHER}\n";
        let refused = format!("{:#}", bound(undeclared, "bob", "v1").unwrap_err());
        assert!(refused.contains("declares no parameter `OTHER`"), "{refused}");
    }
}
