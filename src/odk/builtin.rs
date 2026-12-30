//! The standard build, as rules.
//!
//! What a repository's configuration implies — its release artefacts, import
//! modules, components, subsets and checks — expressed as the rule model the
//! planner consumes. A repository says WHAT it builds in its configuration; HOW
//! each of those things is built is owlmake's, and lives here.
//!
//! The rules are data: [`model`] is one function from a [`Config`] to a
//! [`MakeModel`], adding each rule through [`MakeModel::add_rule`]. Where the
//! build has one rule per import, component or subset, this loops over them.
//! Recipes are written in owlmake's command language, and the variables they
//! name (`$(TMPDIR)`, `$(OTHER_SRC)`, `$(ANNOTATE_CONVERT_FILE)`, …) are the
//! vocabulary a repository's own rules are written against, so those rules read
//! the same whichever way the model was produced.
//!
//! There is one set of rules and three builds it gives ([`StandardBuild`]): the
//! one the releases of ODK 1.5 generate for a configuration, the one ODK 1.6 and
//! 1.6.1 generate, and the one ODK 1.7 generates. Where they differ, the function
//! that adds the rule asks which build it is adding it for ([`Config::is_1_5`],
//! [`Config::is_1_7`]) and states each there; every rule that asks nothing is the
//! same in all of them. What only the `odk-1.5` build has is in [`odk_1_5`].
//!
//! A configuration option these rules do not cover is refused by name
//! ([`Config::parse`]): a build that quietly ignored `use_dosdps: true` would
//! release an ontology without its pattern-derived classes.

use std::path::Path;

use anyhow::{bail, Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::makefile::{MakeModel, Rule};

mod about;
mod odk_1_5;

/// Options that change the standard build and have no built-in rules yet, as
/// paths into the configuration. A configuration that sets one is refused: built
/// without it, the result would differ from what the repository asked for, and
/// nothing would say so.
const UNPORTED: &[&str] = &[];

/// The standard builds there are, each the one an ODK release generates for a
/// configuration. An `owlmake.yaml` names the one it is written against
/// (`standard_build`): `odk-1.7`, the build ODK 1.7 generates, `odk-1.6`, the
/// one ODK 1.6 and 1.6.1 generate from one template, which is the one a file has
/// that names none, or `odk-1.5`, the one ODK 1.5, 1.5.1, 1.5.2 and 1.5.4 do.
///
/// They are in the order of their releases.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum StandardBuild {
    #[serde(rename = "odk-1.5")]
    Odk1_5,
    #[default]
    #[serde(rename = "odk-1.6")]
    Odk1_6,
    #[serde(rename = "odk-1.7")]
    Odk1_7,
}

impl StandardBuild {
    /// The build a repository's configuration is generated into by `release`:
    /// the newest there is that is no newer, the oldest where the release is
    /// older than any, and the one a file has that names none where the
    /// repository names no release. Whether that is the repository's build is
    /// what [`differences_from_generated`] tells.
    pub fn of_release(release: Option<(u32, u32, u32)>) -> StandardBuild {
        match release {
            Some(release) if release >= (1, 7, 0) => StandardBuild::Odk1_7,
            Some(release) if release < (1, 6, 0) => StandardBuild::Odk1_5,
            _ => StandardBuild::Odk1_6,
        }
    }

    /// Its name, as a file states it.
    pub fn name(self) -> &'static str {
        match self {
            StandardBuild::Odk1_5 => "odk-1.5",
            StandardBuild::Odk1_6 => "odk-1.6",
            StandardBuild::Odk1_7 => "odk-1.7",
        }
    }
}

/// Options some standard builds have and the others have not, as paths into the
/// configuration (a path goes into every element of a list): the builds that have
/// each, and what a file written against another is to state in its place, or why
/// there is nothing to state. Ingest leaves them out of the file, as an ODK release
/// that has no such option ignores it; a file that states one is refused.
const OPTIONS_OF_SOME_BUILDS: &[(&[StandardBuild], &str, &str)] = {
    use StandardBuild::{Odk1_5, Odk1_6, Odk1_7};
    &[
        (&[Odk1_5], "components.directory", "it keeps the components in `components`"),
        (&[Odk1_5], "sssom_mappingset_group.directory", "it keeps the mapping sets in `../mappings`"),
        (&[Odk1_5], "babelon_translation_group.directory", "it keeps the translations in `../translations`"),
        (&[Odk1_5, Odk1_6], "catalog_file", "its XML catalog is `catalog-v001.xml`"),
        (&[Odk1_5, Odk1_6], "gzip_main", "state the `compressions` of each of the `export_formats`"),
        (&[Odk1_5, Odk1_6], "public_release_assets", "it publishes every file of the release"),
        (
            &[Odk1_5, Odk1_6],
            "import_group.mirror_max_time_download",
            "it sets no limit to how long a download takes",
        ),
        (&[Odk1_5, Odk1_6], "import_group.products.use_base", "state `use_variant: base`"),
        (&[Odk1_6, Odk1_7], "relax_options", "it relaxes with the defaults of the command"),
        (&[Odk1_6, Odk1_7], "reduce_options", "it reduces with the defaults of the command"),
        (&[Odk1_6, Odk1_7], "manage_import_declarations", "it leaves the import declarations to the editors"),
        (&[Odk1_6, Odk1_7], "repo_url", "nothing reads it"),
        (&[Odk1_6, Odk1_7], "import_group.strip_annotation_properties", "state the module under `imports`"),
        (&[Odk1_6, Odk1_7], "import_group.scan_signature", "it always seeds the modules from the edit file"),
        (&[Odk1_6, Odk1_7], "report.upper_ontology", "it has no report of how the classes align"),
        (&[Odk1_6, Odk1_7], "sssom_mappingset_group.mapping_extractor", "it extracts with `sssom-py`"),
        (
            &[Odk1_6, Odk1_7],
            "sssom_mappingset_group.products.release_mappings",
            "state `release_mappings` of the whole group",
        ),
        (
            &[Odk1_6, Odk1_7],
            "sssom_mappingset_group.products.source_mappings",
            "state the merged set under `targets`",
        ),
        (&[Odk1_7], "bridge_group", "state each bridge under `targets`"),
        (&[Odk1_7], "enable_dependabot", "nothing reads it"),
        (&[Odk1_7], "export_formats.compressions", "state `gzip_main`"),
        (&[Odk1_7], "import_group.products.use_variant", "state `use_base`, or `mirror_from`"),
        (
            &[Odk1_7],
            "import_group.products.exclude_from_merge",
            "every import is merged into the one module, or none is",
        ),
    ]
};

/// Do `each` to what holds the last key of `path` in `value`, a list standing for
/// each of its elements, and to that key.
fn at_path(value: &mut serde_json::Value, path: &str, each: &mut dyn FnMut(&mut serde_json::Map<String, serde_json::Value>, &str)) {
    match value {
        serde_json::Value::Array(items) => items.iter_mut().for_each(|item| at_path(item, path, each)),
        serde_json::Value::Object(map) => match path.split_once('.') {
            Some((key, rest)) => {
                if let Some(inner) = map.get_mut(key) {
                    at_path(inner, rest, each);
                }
            }
            None => each(map, path),
        },
        _ => {}
    }
}

/// Take out of `options` those `build` has not, and say which they were, each with
/// what to state in its place ([`OPTIONS_OF_SOME_BUILDS`]).
fn take_options_of_another_build(
    options: &mut serde_json::Value,
    build: StandardBuild,
) -> Vec<(&'static str, &'static str)> {
    let mut taken = Vec::new();
    for (_, path, instead) in OPTIONS_OF_SOME_BUILDS.iter().filter(|(of, _, _)| !of.contains(&build)) {
        let mut found = false;
        at_path(options, path, &mut |map, key| found |= map.remove(key).is_some());
        if found {
            taken.push((*path, *instead));
        }
    }
    taken
}

/// Every option of the standard build, by its top-level name. Most shape the
/// build; the rest describe the repository (its title, where it is hosted, how
/// its documentation and CI are set up) and are accepted because a repository
/// states them in the same place.
const OPTIONS: &[&str] = &[
    "id", "title", "git_user", "repo", "repo_url", "github_org", "git_main_branch", "edit_format",
    "use_external_date", "remove_owl_nothing", "export_project_yaml", "reasoner",
    "exclude_tautologies", "primary_release", "license", "description", "use_dosdps",
    "use_templates", "use_mappings", "use_translations",
    "use_custom_import_module", "manage_import_declarations", "custom_makefile_header",
    "use_context", "public_release", "public_release_assets", "release_date", "allow_equivalents",
    "ci", "workflows", "import_pattern_ontology", "import_component_format", "create_obo_metadata",
    "gzip_main", "release_artefacts", "release_use_reasoner", "release_annotate_inferred_axioms",
    "release_materialize_object_properties", "release_property_assertions", "export_formats",
    "namespaces",
    "use_edit_file_imports", "dosdp_options", "obo_format_options",
    "relax_options", "reduce_options", "robot_plugins", "catalog_file", "uribase", "uribase_suffix",
    "contact", "creators", "contributors", "report", "ensure_valid_rdfxml",
    "extra_rdfxml_checks", "import_group", "components", "documentation",
    "subset_group", "pattern_pipelines_group", "sssom_mappingset_group",
    "babelon_translation_group", "release_diff", "bridge_group", "enable_dependabot",
];

/// Whether `key` names an option of the standard build.
pub fn is_option(key: &str) -> bool {
    OPTIONS.contains(&key)
}

/// Options an ODK configuration may state that configure a tool owlmake does
/// not run, each with what it sets. They have no meaning here: ingest leaves
/// them out of the plan file, and a plan file that states one is refused with
/// the reason, so that a setting nothing reads is never carried as if it were.
pub const TOOL_ONLY: &[(&str, &str)] = &[
    ("robot_java_args", "a Java heap size; owlmake runs no JVM"),
    ("owltools_memory", "a Java heap size; owlmake runs no JVM"),
    ("robot_version", "which ROBOT to install; owlmake's commands are its own"),
    ("robot_settings", "ROBOT's settings; owlmake's commands are its own"),
    ("config_hash", "a digest of the configuration, for the generated file to check"),
    ("run_as_root", "how the build container runs; owlmake runs in none"),
    ("use_env_file_docker", "how the build container runs; owlmake runs in none"),
    ("travis_emails", "Travis CI notifications; owlmake writes no Travis configuration"),
];

/// What a tool-only option sets, when `key` is one.
pub fn tool_only_reason(key: &str) -> Option<&'static str> {
    TOOL_ONLY.iter().find(|(k, _)| *k == key).map(|(_, reason)| *reason)
}

/// Options an ODK configuration names after the tool ODK runs them with, and
/// owlmake's name for the same option. Renamed at every depth, so the
/// per-pipeline `dosdp_tools_options` and a translation's
/// `include_robot_template_synonyms` follow the top-level keys.
pub const ODK_RENAMED: &[(&str, &str)] = &[
    ("robot_report", "report"),
    ("dosdp_tools_options", "dosdp_options"),
    ("include_robot_template_synonyms", "include_template_synonyms"),
];

/// Those that have such a name up to ODK 1.6: ODK 1.7 has them under `robot`, and
/// passes over these.
const ODK_1_6_RENAMED: &[(&str, &str)] =
    &[("robot_relax_options", "relax_options"), ("robot_reduce_options", "reduce_options")];

/// An ODK configuration's options as owlmake names them, as the ODK `release` that
/// generated the repository's build reads the configuration: an option with no value
/// left out, the tool-only options left out (each noted when `note` is set), those the
/// release has not left out too, and the tool-named ones renamed.
pub fn from_odk_options(
    mut value: serde_json::Value,
    release: Option<(u32, u32, u32)>,
    note: bool,
) -> serde_json::Value {
    let build = StandardBuild::of_release(release);
    without_nulls(&mut value);
    if release == Some((1, 5, 0)) {
        as_odk_1_5_reports(&mut value);
    }
    if build >= StandardBuild::Odk1_7 {
        as_odk_1_7_reads(&mut value);
    }
    if let Some(map) = value.as_object_mut() {
        for (key, reason) in TOOL_ONLY {
            if map.remove(*key).is_some() && note {
                status!("plan: `{key}` sets {reason}; left out");
            }
        }
    }
    name_plugins(&mut value);
    let older = if build < StandardBuild::Odk1_7 { ODK_1_6_RENAMED } else { &[] };
    rename_odk_keys(&mut value, &[ODK_RENAMED, older].concat());
    for (path, _) in take_options_of_another_build(&mut value, build) {
        if note {
            status!("plan: `{path}` is not an option of the {} standard build; left out", build.name());
        }
    }
    value
}

/// The plugins a configuration names, by their names alone: owlmake fetches none, so where
/// one is had from decides nothing.
fn name_plugins(options: &mut serde_json::Value) {
    let Some(options) = options.as_object_mut() else { return };
    let Some(stated) = options.remove("robot_plugins") else { return };
    let list = stated.get("plugins").unwrap_or(&stated);
    let names: Vec<serde_json::Value> =
        list.as_array().into_iter().flatten().filter_map(|plugin| plugin.get("name").cloned()).collect();
    if !names.is_empty() {
        options.insert("robot_plugins".into(), names.into());
    }
}

/// The options of the `standard` build, spelled as the planner reads them: each
/// export format by the endings of the files it is written to, and base merging
/// off where every module is kept out of it.
pub fn as_planned(mut options: serde_json::Value, standard: StandardBuild) -> serde_json::Value {
    if standard < StandardBuild::Odk1_7 {
        return options;
    }
    if let Some(formats) = options.get_mut("export_formats") {
        if let Ok(stated) = serde_json::from_value::<Vec<ExportFormat>>(formats.clone()) {
            *formats = stated.iter().flat_map(ExportFormat::endings).collect::<Vec<_>>().into();
        }
    }
    if let Some(group) = options.get_mut("import_group").and_then(|g| g.as_object_mut()) {
        if let Ok(mut settled) = serde_json::from_value::<ImportGroup>(group.clone().into()) {
            settled.derive(standard);
            group.insert("use_base_merging".into(), settled.use_base_merging.into());
        }
    }
    options
}

/// Leave out each option of `value` that is given no value (`products:` with nothing under
/// it): it is as one the configuration does not state.
fn without_nulls(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.retain(|_, v| !v.is_null());
            map.values_mut().for_each(without_nulls);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(without_nulls),
        _ => {}
    }
}

/// State the reports a configuration that says nothing of them has in release 1.5 of
/// ODK, where they are not those of the later releases of its series: it makes no
/// table of the classes each prefix has.
fn as_odk_1_5_reports(value: &mut serde_json::Value) {
    let Some(options) = value.as_object_mut() else { return };
    options.entry("robot_report").or_insert_with(|| {
        let exports: Vec<String> =
            default_sparql_exports().into_iter().filter(|name| name != "class-count-by-prefix").collect();
        serde_json::json!({
            "use_base_iris": true,
            "custom_sparql_checks": default_sparql_checks(),
            "custom_sparql_exports": exports,
        })
    });
}

/// Settle a configuration as ODK 1.7 does before it reads one: the options of the
/// ontology command stand together under `robot`, and each option under the name an
/// earlier release had for it is the one it is now. The older name wins where both are
/// there.
fn as_odk_1_7_reads(value: &mut serde_json::Value) {
    let Some(options) = value.as_object_mut() else { return };
    // Those `robot` holds are options of their own here.
    if let Some(serde_json::Value::Object(robot)) = options.remove("robot") {
        for (key, v) in robot {
            let key = match key.as_str() {
                "report" => "robot_report".to_string(),
                "plugins" => "robot_plugins".to_string(),
                "relax_options" | "reduce_options" | "obo_format_options" | "reasoner" => key,
                // No option of any release: left out by its name.
                _ => format!("robot.{key}"),
            };
            options.entry(key).or_insert(v);
        }
    }
    if let Some(level) = options.remove("report_fail_on") {
        let report = options.entry("robot_report").or_insert_with(|| serde_json::json!({}));
        if let Some(report) = report.as_object_mut() {
            report.insert("fail_on".into(), level);
        }
    }
    if let Some(products) = options.get_mut("import_group").and_then(|g| g.get_mut("products")) {
        for product in products.as_array_mut().into_iter().flatten().filter_map(|p| p.as_object_mut()) {
            if product.remove("use_base").is_some_and(|v| v.as_bool() == Some(true)) {
                product.insert("use_variant".into(), "base".into());
            }
        }
    }
    // Publishing had two ways of its own before the host's command did it.
    if let Some(host) = options.get_mut("public_release") {
        if matches!(host.as_str(), Some("github_curl" | "github_python")) {
            *host = "github".into();
        }
    }
    // A gzipped copy is asked for of each format, where they are listed by name.
    let zipped = options.remove("gzip_main").is_some_and(|v| v.as_bool() == Some(true));
    let formats = options.get_mut("export_formats").and_then(|f| f.as_array_mut());
    if let Some(formats) = formats.filter(|f| zipped && f.first().is_some_and(|f| f.is_string())) {
        for format in formats.iter_mut().filter(|f| f.as_str() != Some("db")) {
            *format = serde_json::json!({ "format": format, "compressions": ["none", "gz"] });
        }
    }
}

/// Rename the keys `names` gives another name throughout `value`, keeping every
/// key where it stood.
fn rename_odk_keys(value: &mut serde_json::Value, names: &[(&str, &str)]) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, mut v) in std::mem::take(map) {
                rename_odk_keys(&mut v, names);
                let key = names
                    .iter()
                    .find(|(from, _)| *from == key)
                    .map_or(key, |(_, to)| (*to).to_string());
                map.insert(key, v);
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|item| rename_odk_keys(item, names)),
        _ => {}
    }
}

/// The release artefacts the standard build knows how to make.
const VARIANTS: &[&str] = &[
    "base",
    "baselite",
    "full",
    "non-classified",
    "simple",
    "simple-non-classified",
    "international",
    "basic",
];

/// The ODK release whose generated build the rules of the `odk-1.6` standard
/// build reproduce, for the same configuration: the value its
/// `ODK_VERSION_MAKEFILE` carries for a repository's own rules that read it,
/// where the repository's file states no release.
pub const BEHAVIOUR_SET: &str = "1.6.1";

/// The same of the `odk-1.5` standard build: the last release of its series.
const LAST_OF_1_5: &str = "1.5.4";

// === Configuration ==========================================================

/// A repository's build configuration, as far as it decides what is built.
///
/// Read as ODK reads it: a key that is not an option is ignored, and so is an
/// option that shapes something other than the build (the repository's title, its
/// CI workflows, how its container is run). An option that DOES shape the build
/// and that these rules do not cover yet is refused by name — see [`UNPORTED`].
///
/// It is also the shape an `owlmake.yaml` gives its options
/// ([`crate::spec::OwlmakeSpec::options`]), and there each option holds the keys below
/// and no others: the file is refused with any other key inside one.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct Config {
    /// The ODK release whose output conventions the repository's file states
    /// (`emulate_odk_version`), where it states one. No option decides it: it is
    /// set by whoever reads the configuration ([`Config::emulating`]).
    #[serde(skip)]
    pub odk_release: Option<(u32, u32, u32)>,
    /// The standard build these options are for. No option decides it: it is the
    /// one the repository's file names (`standard_build`), or the one of the
    /// release that generated its build file.
    #[serde(skip)]
    pub standard: StandardBuild,
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_uribase")]
    pub uribase: String,
    #[serde(default)]
    pub uribase_suffix: Option<String>,
    #[serde(default = "default_edit_format")]
    pub edit_format: String,
    #[serde(default = "default_reasoner")]
    pub reasoner: String,
    #[serde(default = "default_release_artefacts")]
    pub release_artefacts: Vec<String>,
    #[serde(default = "default_primary_release")]
    pub primary_release: String,
    /// The formats the products are exported in. One given by name is written as
    /// it is, and `db` compressed in the `odk-1.7` standard build.
    #[serde(default = "default_export_formats")]
    pub export_formats: Vec<ExportFormat>,
    #[serde(default)]
    pub import_group: Option<ImportGroup>,
    #[serde(default)]
    pub subset_group: Option<SubsetGroup>,
    #[serde(default)]
    pub components: Option<ComponentGroup>,
    /// The report options as stated. The rules read [`Config::report`].
    #[serde(default, rename = "report")]
    stated_report: Option<StatedReport>,
    /// How the reports and checks are run: what the configuration states of them,
    /// and what the standard build gives the rest.
    #[serde(skip)]
    pub report: Report,
    #[serde(default = "default_catalog_file")]
    pub catalog_file: String,
    /// Read prefixes from `config/context.json` in every command.
    #[serde(default)]
    pub use_context: bool,
    /// The namespaces that are this ontology's own. Defaults to the one its id
    /// implies under `uribase`.
    #[serde(default)]
    pub namespaces: Option<Vec<String>>,
    #[serde(default = "default_allow_equivalents")]
    pub allow_equivalents: String,
    #[serde(default = "default_exclude_tautologies")]
    pub exclude_tautologies: String,
    /// Classify the release artefacts. Off, they are relaxed and cut, not reasoned.
    #[serde(default = "yes")]
    pub release_use_reasoner: bool,
    #[serde(default)]
    pub release_annotate_inferred_axioms: bool,
    #[serde(default)]
    pub release_materialize_object_properties: Option<Vec<String>>,
    /// Assert, in every reasoned release artefact, the entailed object
    /// property assertions between named individuals on these properties
    /// (IRIs or CURIEs). The reasoner decides what those are: an inverse or a
    /// symmetric property needs one that reads OWL 2 DL.
    #[serde(default)]
    pub release_property_assertions: Vec<String>,
    #[serde(default)]
    pub remove_owl_nothing: bool,
    /// Stamp `oboInOwl:date` on the artefacts.
    #[serde(default)]
    pub release_date: bool,
    /// Publish a gzipped copy of each export of the primary product.
    #[serde(default)]
    pub gzip_main: bool,
    /// Merge the imports the edit file declares; off, merge the import modules
    /// the configuration lists.
    #[serde(default = "yes")]
    pub use_edit_file_imports: bool,
    #[serde(default)]
    pub obo_format_options: String,
    /// The plugins of the ontology command the repository names, each by the name its
    /// commands open with.
    #[serde(default)]
    pub robot_plugins: Vec<String>,
    #[serde(default = "default_relax_options")]
    pub relax_options: String,
    #[serde(default = "default_reduce_options")]
    pub reduce_options: String,
    /// The serialization components and import modules are written in.
    #[serde(default = "default_import_component_format")]
    pub import_component_format: String,
    #[serde(default = "yes")]
    pub ensure_valid_rdfxml: bool,
    #[serde(default)]
    pub extra_rdfxml_checks: bool,
    /// Compare each release with the one published, as part of the build.
    #[serde(default)]
    pub release_diff: bool,
    /// Maintain translations of the ontology's labels and definitions.
    #[serde(default)]
    pub use_translations: bool,
    #[serde(default)]
    pub babelon_translation_group: Option<TranslationGroup>,
    /// Import terms listed in a table the repository keeps, as a module of its own.
    #[serde(default)]
    pub use_custom_import_module: bool,
    /// Assignments and rules the repository wants ahead of the standard ones.
    #[serde(default)]
    pub custom_makefile_header: String,
    /// Maintain mapping sets alongside the ontology.
    #[serde(default)]
    pub use_mappings: bool,
    #[serde(default)]
    pub sssom_mappingset_group: Option<MappingSetGroup>,
    /// Ontologies made from the mapping sets. Of the `odk-1.7` standard build.
    #[serde(default)]
    pub bridge_group: Option<BridgeGroup>,
    /// Generate classes from design patterns and their data tables.
    #[serde(default)]
    pub use_dosdps: bool,
    /// The edit file imports `pattern.owl` beside the pattern definitions.
    #[serde(default)]
    pub import_pattern_ontology: bool,
    /// The repository keeps its OBO registry metadata, in `src/metadata`.
    #[serde(default = "yes")]
    pub create_obo_metadata: bool,
    /// The repository holds ROBOT templates, in `src/templates`.
    #[serde(default)]
    pub use_templates: bool,
    /// `update_repo` keeps the edit file's import declarations and the XML
    /// catalog in step with the imports and components stated here.
    #[serde(default = "yes")]
    pub manage_import_declarations: bool,
    #[serde(default = "default_dosdp_options")]
    pub dosdp_options: String,
    #[serde(default)]
    pub pattern_pipelines_group: Option<PatternPipelineGroup>,
    /// Where the repository is hosted: the pattern documentation links its data
    /// tables there.
    #[serde(default)]
    pub repo_url: String,
    #[serde(default)]
    pub github_org: String,
    #[serde(default = "default_repo")]
    pub repo: String,
    #[serde(default = "default_git_main_branch")]
    pub git_main_branch: String,
    /// How a release is published to the repository's host: `none`,
    /// `github_curl` or `github_python`, and `github` in the `odk-1.7` standard
    /// build, which has no rule for any other.
    #[serde(default = "default_public_release")]
    pub public_release: String,
    /// The files published with it. Defaults to every asset.
    #[serde(default)]
    pub public_release_assets: Option<Vec<String>>,
    /// How the documentation is built. Only whether it is configured matters here.
    #[serde(default)]
    pub documentation: Option<Documentation>,
}

/// A format the products are exported in.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ExportFormat {
    /// `owl`, `obo`, `json`, `ttl` or `db`.
    Named(String),
    /// The format, and what each product is written in it as. Of the `odk-1.7`
    /// standard build.
    Compressed(CompressedFormat),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct CompressedFormat {
    pub format: String,
    /// `none` for the plain file, `gz` for a gzipped copy.
    #[serde(default)]
    pub compressions: Vec<String>,
}

impl ExportFormat {
    fn name(&self) -> &str {
        match self {
            ExportFormat::Named(name) => name,
            ExportFormat::Compressed(format) => &format.format,
        }
    }

    /// The endings of the files a product is written to in this format in the
    /// `odk-1.7` standard build: `owl` and `owl.gz`. A format that says nothing
    /// of compressions is written plain, and a database gzipped.
    fn endings(&self) -> Vec<String> {
        let (name, stated) = match self {
            ExportFormat::Named(name) => (name, &[][..]),
            ExportFormat::Compressed(format) => (&format.format, &format.compressions[..]),
        };
        let unstated = [String::from(if name == "db" { "gz" } else { "none" })];
        let compressions = if stated.is_empty() { &unstated[..] } else { stated };
        let ending = |c: &String| if c == "none" { name.clone() } else { format!("{name}.{c}") };
        compressions.iter().map(ending).collect()
    }
}

/// What a repository says of its documentation.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct Documentation {
    /// What builds the pages, such as `mkdocs`.
    #[serde(default)]
    pub documentation_system: Option<String>,
}

/// The translations, one product per language.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct TranslationGroup {
    /// Where the tables are kept, from the directory the build runs in. Of the
    /// `odk-1.5` standard build.
    #[serde(default)]
    pub directory: Option<String>,
    /// Publish every translation merged into one table.
    #[serde(default)]
    pub release_merged_translations: bool,
    /// The properties whose values are translated.
    #[serde(default)]
    pub predicates: Option<Vec<String>>,
    #[serde(default)]
    pub oak_adapter: Option<String>,
    #[serde(default)]
    pub translate_ontology: Option<String>,
    #[serde(default)]
    pub products: Option<Vec<Translation>>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct Translation {
    pub id: String,
    /// `manual`, or `mirror` to fetch the table.
    #[serde(default = "default_maintenance")]
    pub maintenance: String,
    #[serde(default)]
    pub mirror_babelon_from: Option<String>,
    #[serde(default)]
    pub mirror_synonyms_from: Option<String>,
    /// The language also has a table of synonyms, built as a template.
    #[serde(default)]
    pub include_template_synonyms: bool,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub include_not_translated: bool,
    #[serde(default = "yes")]
    pub update_translation_status: bool,
    #[serde(default = "yes")]
    pub drop_unknown_columns: bool,
    /// Fill in what is not yet translated by machine.
    #[serde(default)]
    pub auto_translate: bool,
}

impl TranslationGroup {
    fn languages(&self) -> &[Translation] {
        self.products.as_deref().unwrap_or(&[])
    }
}

/// The mapping sets, each kept up to date in the way its `maintenance` says.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct MappingSetGroup {
    /// Where the sets are kept, from the directory the build runs in. Of the
    /// `odk-1.5` standard build.
    #[serde(default)]
    pub directory: Option<String>,
    /// Publish every set with the release, not only those that ask for it.
    #[serde(default)]
    pub release_mappings: bool,
    /// What extracts a set from the ontology's cross-references: `sssom-py` or
    /// `sssom-java`.
    #[serde(default = "default_mapping_extractor")]
    pub mapping_extractor: String,
    #[serde(default)]
    pub products: Option<Vec<MappingSet>>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct MappingSet {
    pub id: String,
    /// `manual`, `extract`, `merged`, `mirror` or `custom`.
    #[serde(default = "default_maintenance")]
    pub maintenance: String,
    #[serde(default)]
    pub mirror_from: Option<String>,
    /// What an extracted set is read from. Defaults to the preprocessed edit file.
    #[serde(default)]
    pub source_file: Option<String>,
    #[serde(default)]
    pub sssom_tool_options: Option<String>,
    #[serde(default)]
    pub release_mappings: bool,
    /// The sets a merged set is made of. Defaults to every set that is not merged.
    #[serde(default)]
    pub source_mappings: Option<Vec<String>>,
}

impl MappingSetGroup {
    fn derive(&mut self) -> Result<()> {
        let Some(products) = &mut self.products else { return Ok(()) };
        let ids: Vec<String> = products.iter().map(|p| p.id.clone()).collect();
        let unmerged: Vec<String> =
            products.iter().filter(|p| p.maintenance != "merged").map(|p| p.id.clone()).collect();
        for p in products.iter_mut() {
            match p.maintenance.as_str() {
                "merged" => match &p.source_mappings {
                    None => p.source_mappings = Some(unmerged.clone()),
                    Some(sources) => {
                        if let Some(unknown) = sources.iter().find(|s| !ids.contains(s)) {
                            bail!("mapping set `{}` merges `{unknown}`, which is not a mapping set", p.id);
                        }
                    }
                },
                "extract" => {
                    p.source_file.get_or_insert_with(|| "$(EDIT_PREPROCESSED)".to_string());
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn sets(&self) -> &[MappingSet] {
        self.products.as_deref().unwrap_or(&[])
    }

    /// The sets published with a release.
    fn released(&self) -> Vec<&MappingSet> {
        self.sets().iter().filter(|p| self.release_mappings || p.release_mappings).collect()
    }
}

/// The bridges: ontologies made from the mapping sets.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct BridgeGroup {
    #[serde(default)]
    pub products: Vec<Bridge>,
    /// Bridge ids given bare.
    #[serde(default)]
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct Bridge {
    pub id: String,
    /// The mapping sets it is made from. Defaults to the one of its own name.
    #[serde(default)]
    pub sources: Option<Vec<String>>,
    /// `sssom`, or `custom` for one the repository builds itself.
    #[serde(default = "default_bridge_type")]
    pub bridge_type: String,
    /// The rules that make axioms of the mappings:
    /// `../scripts/bridge-<ruleset>.sssomt`.
    #[serde(default = "default_bridge_ruleset")]
    pub ruleset: String,
}

impl BridgeGroup {
    fn derive(&mut self, sets: Option<&MappingSetGroup>) -> Result<()> {
        for id in std::mem::take(&mut self.ids) {
            if !self.products.iter().any(|p| p.id == id) {
                self.products.push(Bridge {
                    id,
                    sources: None,
                    bridge_type: default_bridge_type(),
                    ruleset: default_bridge_ruleset(),
                });
            }
        }
        for p in self.products.iter_mut().filter(|p| p.bridge_type == "sssom") {
            let sources = p.sources.get_or_insert_with(|| vec![p.id.clone()]);
            let is_set = |s: &String| sets.is_some_and(|g| g.sets().iter().any(|set| set.id == *s));
            if let Some(unknown) = sources.iter().find(|s| !is_set(s)) {
                bail!("bridge `{}` is made from `{unknown}`, which is not a mapping set", p.id);
            }
        }
        Ok(())
    }
}

/// The pattern data directories beyond `default`, each generated on its own.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PatternPipelineGroup {
    #[serde(default)]
    pub products: Vec<PatternPipeline>,
    /// Pipelines that MATCH the patterns against an ontology rather than
    /// generating from them.
    #[serde(default)]
    pub matches: Option<Vec<PatternPipeline>>,
    #[serde(default)]
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PatternPipeline {
    pub id: String,
    #[serde(default = "default_dosdp_options")]
    pub dosdp_options: String,
    #[serde(default = "default_pipeline_ontology")]
    pub ontology: String,
}

impl PatternPipelineGroup {
    fn derive(&mut self) {
        for id in std::mem::take(&mut self.ids) {
            if !self.products.iter().any(|p| p.id == id) {
                self.products.push(PatternPipeline {
                    id,
                    dosdp_options: default_dosdp_options(),
                    ontology: default_pipeline_ontology(),
                });
            }
        }
    }
}

/// The import modules, and what holds for all of them unless a product says
/// otherwise.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ImportGroup {
    #[serde(default)]
    pub products: Vec<ImportProduct>,
    /// Product ids given bare; each is a product with every default.
    #[serde(default)]
    pub ids: Vec<String>,
    /// `slme`, `minimal`, `mirror`, `filter` or `custom`, `orcidio` for one
    /// product of the `odk-1.7` standard build, and `fast_slme` in the `odk-1.5`
    /// one: `slme` with nothing done to the mirror first.
    #[serde(default = "default_module_type")]
    pub module_type: String,
    /// The locality module kind: `BOT`, `TOP` or `STAR`.
    #[serde(default = "default_module_type_slme")]
    pub module_type_slme: String,
    #[serde(default = "default_slme_individuals")]
    pub slme_individuals: String,
    #[serde(default = "default_mirror_retry")]
    pub mirror_retry_download: u32,
    #[serde(default = "default_mirror_max_time")]
    pub mirror_max_time_download: u32,
    /// Copy the modules to the release directory with the artefacts.
    #[serde(default)]
    pub release_imports: bool,
    /// Merge every mirror, then cut ONE module from the merged whole.
    #[serde(default)]
    pub use_base_merging: bool,
    #[serde(default)]
    pub base_merge_drop_equivalent_class_axioms: bool,
    #[serde(default)]
    pub exclude_iri_patterns: Option<Vec<String>>,
    /// Write each module in OBO format as well.
    #[serde(default)]
    pub export_obo: bool,
    /// The annotation properties a module keeps. Defaults to `rdfs:label`,
    /// `IAO:0000115` and, but in the `odk-1.5` standard build, `OMO:0002000`.
    #[serde(default)]
    pub annotation_properties: Option<Vec<String>>,
    #[serde(default = "yes")]
    pub strip_annotation_properties: bool,
    #[serde(default)]
    pub annotate_defined_by: bool,
    /// Seed the modules from what the edit file refers to, not only from the
    /// committed term lists.
    #[serde(default = "yes")]
    pub scan_signature: bool,

}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ImportProduct {
    pub id: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Fetch the ontology from here instead of its OBO PURL.
    #[serde(default)]
    pub mirror_from: Option<String>,
    /// The namespaces that are this ontology's own. Defaults to its OBO one.
    #[serde(default)]
    pub base_iris: Option<Vec<String>>,
    /// Rebuilt only while `IMP_LARGE` is on.
    #[serde(default)]
    pub is_large: bool,
    /// Defaults to the group's.
    #[serde(default)]
    pub module_type: Option<String>,
    #[serde(default)]
    pub module_type_slme: Option<String>,
    /// The annotation properties a module keeps. Defaults to `rdfs:label`,
    /// `IAO:0000115` and, but in the `odk-1.5` standard build, `OMO:0002000`.
    #[serde(default)]
    pub annotation_properties: Option<Vec<String>>,
    #[serde(default)]
    pub slme_individuals: Option<String>,
    /// Mirror the ontology's published base product. Of the `odk-1.6` standard
    /// build.
    #[serde(default)]
    pub use_base: bool,
    /// Mirror this published variant of the ontology: `base`, `simple`. Of the
    /// `odk-1.7` standard build.
    #[serde(default)]
    pub use_variant: Option<String>,
    /// Keep this module out of the merged import, as one of its own. Of the
    /// `odk-1.7` standard build.
    #[serde(default)]
    pub exclude_from_merge: bool,
    /// Cut the mirror down to the ontology's own axioms.
    #[serde(default)]
    pub make_base: bool,
    #[serde(default)]
    pub use_gzipped: bool,
    /// `base`, `custom` or `no_mirror`.
    #[serde(default)]
    pub mirror_type: Option<String>,

}

impl ImportProduct {
    fn stub(id: &str) -> ImportProduct {
        ImportProduct {
            id: id.to_string(),
            description: None,
            mirror_from: None,
            base_iris: None,
            is_large: false,
            module_type: None,
            module_type_slme: None,
            annotation_properties: None,
            slme_individuals: None,
            use_base: false,
            use_variant: None,
            exclude_from_merge: false,
            make_base: false,
            use_gzipped: false,
            mirror_type: None,
        }
    }

    fn kind(&self) -> &str {
        self.module_type.as_deref().unwrap_or("slme")
    }

    /// The namespaces that are this ontology's own, as `remove` wants them. One the
    /// configuration states none of has the one its id implies.
    fn namespaces(&self) -> String {
        match &self.base_iris {
            Some(iris) => iris.iter().map(|i| format!("--base-iri {i} ")).collect(),
            None => format!("--base-iri $(OBOBASE)/{} ", self.id.to_uppercase()),
        }
    }

    /// Whether the mirror is cut down to the ontology's own axioms.
    fn mirrors_base(&self) -> bool {
        self.make_base || self.mirror_type.as_deref() == Some("base")
    }
}

impl ImportGroup {
    /// The group of a repository that configures none.
    fn empty() -> ImportGroup {
        ImportGroup {
            products: Vec::new(),
            ids: Vec::new(),
            module_type: default_module_type(),
            module_type_slme: default_module_type_slme(),
            slme_individuals: default_slme_individuals(),
            mirror_retry_download: default_mirror_retry(),
            mirror_max_time_download: default_mirror_max_time(),
            release_imports: false,
            use_base_merging: false,
            base_merge_drop_equivalent_class_axioms: false,
            exclude_iri_patterns: None,
            export_obo: false,
            annotation_properties: None,
            strip_annotation_properties: true,
            annotate_defined_by: false,
            scan_signature: true,
        }
    }

    /// Settle what each product inherits from the group.
    fn derive(&mut self, standard: StandardBuild) {
        for id in std::mem::take(&mut self.ids) {
            if !self.products.iter().any(|p| p.id == id) {
                self.products.push(ImportProduct::stub(&id));
            }
        }
        let products = self.products.iter_mut().map(|p| &mut p.annotation_properties);
        for stated in products.chain([&mut self.annotation_properties]) {
            stated.get_or_insert_with(|| default_annotation_properties(standard));
        }
        // What a product leaves open is settled by its own rule there.
        if standard == StandardBuild::Odk1_5 {
            return;
        }
        // One module cannot be merged of nothing.
        if self.products.iter().all(|p| p.exclude_from_merge) && standard >= StandardBuild::Odk1_7 {
            self.use_base_merging = false;
        }
        for p in &mut self.products {
            // The people an ontology's annotations name by ORCID are a module of
            // their own, cut from the ontology of them all.
            if standard >= StandardBuild::Odk1_7 {
                if p.id == "orcidio" {
                    p.module_type.get_or_insert_with(|| "orcidio".into());
                }
                if p.module_type.as_deref() == Some("orcidio") {
                    p.exclude_from_merge = true;
                    p.mirror_from.get_or_insert_with(|| "https://w3id.org/orcidio/orcidio.owl".into());
                }
            }
            match p.module_type.as_deref() {
                None => p.module_type = Some(self.module_type.clone()),
                Some("fast_slme") => p.module_type = Some("slme".into()),
                Some(_) => {}
            }
            if p.kind() == "slme" {
                p.module_type_slme.get_or_insert_with(|| self.module_type_slme.clone());
                p.slme_individuals.get_or_insert_with(|| self.slme_individuals.clone());
            }
            p.base_iris.get_or_insert_with(|| {
                vec![format!("http://purl.obolibrary.org/obo/{}", p.id.to_uppercase())]
            });
        }
    }

    /// A product the group's one rule does not build: a large one, one of
    /// another kind than the group's, or one kept out of the merged import. The
    /// `odk-1.7` standard build also has a rule for one that treats individuals
    /// another way than the group.
    fn is_special(&self, p: &ImportProduct, standard: StandardBuild) -> bool {
        p.is_large
            || p.kind() != self.module_type
            || (p.kind() == "slme"
                && (p.module_type_slme.as_deref() != Some(self.module_type_slme.as_str())
                    || (standard >= StandardBuild::Odk1_7
                        && p.slme_individuals.as_deref() != Some(self.slme_individuals.as_str()))))
            || (self.use_base_merging && p.exclude_from_merge)
    }

    /// The products the merged import is made of.
    fn merged(&self) -> impl Iterator<Item = &ImportProduct> {
        self.products.iter().filter(|p| self.use_base_merging && !p.exclude_from_merge)
    }

    /// The names of the modules the ontology imports: the merged one ahead of
    /// each kept out of it, or one for each product.
    pub(super) fn module_names(&self) -> Vec<&str> {
        let merged = self.use_base_merging.then_some("merged");
        let own = self.products.iter().filter(|p| !self.use_base_merging || p.exclude_from_merge);
        merged.into_iter().chain(own.map(|p| p.id.as_str())).collect()
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct SubsetGroup {
    #[serde(default)]
    pub products: Vec<SubsetProduct>,
    /// Subset ids given bare.
    #[serde(default)]
    pub ids: Vec<String>,
}

impl SubsetGroup {
    fn derive(&mut self) {
        for id in std::mem::take(&mut self.ids) {
            if !self.products.iter().any(|p| p.id == id) {
                self.products.push(SubsetProduct { id });
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct SubsetProduct {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ComponentGroup {
    /// Where the components are kept, from the directory the build runs in. Of
    /// the `odk-1.5` standard build.
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub products: Vec<ComponentProduct>,
}

impl ComponentGroup {
    /// Settle what a component's options imply when it does not spell them out.
    fn derive(&mut self, uribase: &str, id: &str) {
        for p in &mut self.products {
            let stem = p.filename.split('.').next().unwrap_or_default().to_string();
            p.base_iris.get_or_insert_with(|| vec![format!("{uribase}/{}", id.to_uppercase())]);
            if p.use_template {
                p.templates.get_or_insert_with(|| vec![format!("{stem}.tsv")]);
            } else if p.use_mappings {
                p.mappings.get_or_insert_with(|| vec![format!("{stem}.sssom.tsv")]);
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ComponentProduct {
    pub filename: String,
    /// Fetch the component from here.
    #[serde(default)]
    pub source: Option<String>,
    /// Build it from template tables. Defaults to `<stem>.tsv`.
    #[serde(default)]
    pub use_template: bool,
    /// Build it from mapping sets. Defaults to `<stem>.sssom.tsv`.
    #[serde(default)]
    pub use_mappings: bool,
    #[serde(default)]
    pub template_options: Option<String>,
    #[serde(default)]
    pub sssom_tool_options: Option<String>,
    #[serde(default)]
    pub templates: Option<Vec<String>>,
    #[serde(default)]
    pub mappings: Option<Vec<String>>,
    /// The namespaces that are a fetched component's own.
    #[serde(default)]
    pub base_iris: Option<Vec<String>>,
    /// Cut a fetched component down to its own axioms.
    #[serde(default)]
    pub make_base: bool,
}

/// How the QC report and the SPARQL checks are run.
///
/// A configuration that says nothing about the report gets every default below,
/// and in the `odk-1.7` standard build one that says anything gets the default of
/// each option it does not state. In an older one it gets defaults only for
/// the options the build falls back on by itself: the rest read as unset, so
/// `use_base_iris` is off unless stated and the default checks are the four that
/// do not include `dc-properties`.
#[derive(Debug, Clone)]
pub struct Report {
    pub fail_on: Option<String>,
    pub use_labels: bool,
    pub use_base_iris: bool,
    /// A repository's own report profile, `profile.txt`.
    pub custom_profile: bool,
    /// Publish the reports with the release.
    pub release_reports: bool,
    pub report_on: Vec<String>,
    pub sparql_test_on: Vec<String>,
    pub custom_sparql_checks: Vec<String>,
    pub custom_sparql_exports: Vec<String>,
    /// Check the released ontology against the OWL 2 DL profile as part of `test`.
    pub ensure_owl2dl_profile: bool,
    /// Report how the ontology's classes align with this upper ontology.
    pub upper_ontology: Option<String>,
    /// The report is configured and its checks are not: `update_repo` then
    /// installs every check query there is, not only the ones that run, in the
    /// builds before `odk-1.7`.
    pub checks_unstated: bool,
}

/// The report options as a configuration states them.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
struct StatedReport {
    fail_on: Option<String>,
    use_labels: Option<bool>,
    use_base_iris: Option<bool>,
    custom_profile: Option<bool>,
    release_reports: Option<bool>,
    report_on: Option<Vec<String>>,
    sparql_test_on: Option<Vec<String>>,
    custom_sparql_checks: Option<Vec<String>>,
    custom_sparql_exports: Option<Vec<String>>,
    ensure_owl2dl_profile: Option<bool>,
    upper_ontology: Option<String>,
}

impl Report {
    /// The report options of a configuration that states `stated`.
    fn of(stated: Option<StatedReport>, standard: StandardBuild) -> Report {
        let Some(s) = stated else { return Report::default() };
        let unset = match standard {
            StandardBuild::Odk1_5 | StandardBuild::Odk1_6 => Report {
                use_base_iris: false,
                custom_sparql_checks: strings(&[
                    "owldef-self-reference",
                    "iri-range",
                    "label-with-iri",
                    "multiple-replaced_by",
                ]),
                ..Report::default()
            },
            StandardBuild::Odk1_7 => Report::default(),
        };
        Report {
            checks_unstated: s.custom_sparql_checks.is_none() && standard < StandardBuild::Odk1_7,
            fail_on: s.fail_on,
            use_labels: s.use_labels.unwrap_or(unset.use_labels),
            use_base_iris: s.use_base_iris.unwrap_or(unset.use_base_iris),
            custom_profile: s.custom_profile.unwrap_or(unset.custom_profile),
            release_reports: s.release_reports.unwrap_or(unset.release_reports),
            report_on: s.report_on.unwrap_or(unset.report_on),
            sparql_test_on: s.sparql_test_on.unwrap_or(unset.sparql_test_on),
            custom_sparql_checks: s.custom_sparql_checks.unwrap_or(unset.custom_sparql_checks),
            custom_sparql_exports: s.custom_sparql_exports.unwrap_or(unset.custom_sparql_exports),
            ensure_owl2dl_profile: s.ensure_owl2dl_profile.unwrap_or(unset.ensure_owl2dl_profile),
            upper_ontology: s.upper_ontology,
        }
    }
}

impl Default for Report {
    fn default() -> Self {
        Report {
            fail_on: None,
            use_labels: true,
            use_base_iris: true,
            custom_profile: false,
            release_reports: false,
            report_on: default_on_edit(),
            sparql_test_on: default_on_edit(),
            custom_sparql_checks: default_sparql_checks(),
            custom_sparql_exports: default_sparql_exports(),
            ensure_owl2dl_profile: true,
            upper_ontology: None,
            checks_unstated: false,
        }
    }
}

fn yes() -> bool {
    true
}
fn default_uribase() -> String {
    "http://purl.obolibrary.org/obo".into()
}
fn default_edit_format() -> String {
    "owl".into()
}
fn default_reasoner() -> String {
    "ELK".into()
}
fn default_dosdp_options() -> String {
    "--obo-prefixes=true".into()
}
fn default_pipeline_ontology() -> String {
    "$(SRC)".into()
}
fn default_bridge_type() -> String {
    "sssom".into()
}
fn default_bridge_ruleset() -> String {
    "default".into()
}
fn default_language() -> String {
    "en".into()
}
fn default_mapping_extractor() -> String {
    "sssom-py".into()
}
fn default_maintenance() -> String {
    "manual".into()
}
fn default_public_release() -> String {
    "none".into()
}
fn default_repo() -> String {
    "noname".into()
}
fn default_git_main_branch() -> String {
    "main".into()
}
fn default_catalog_file() -> String {
    "catalog-v001.xml".into()
}
fn default_allow_equivalents() -> String {
    "asserted-only".into()
}
fn default_exclude_tautologies() -> String {
    "structural".into()
}
fn default_relax_options() -> String {
    "--include-subclass-of true".into()
}
fn default_reduce_options() -> String {
    "--include-subproperties true".into()
}
fn default_import_component_format() -> String {
    "ofn".into()
}
fn default_primary_release() -> String {
    "full".into()
}
fn default_module_type() -> String {
    "slme".into()
}
fn default_module_type_slme() -> String {
    "BOT".into()
}
fn default_slme_individuals() -> String {
    "include".into()
}
fn default_mirror_retry() -> u32 {
    4
}
fn default_mirror_max_time() -> u32 {
    200
}
fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}
fn default_release_artefacts() -> Vec<String> {
    strings(&["full", "base"])
}
fn default_export_formats() -> Vec<ExportFormat> {
    strings(&["owl", "obo"]).into_iter().map(ExportFormat::Named).collect()
}
fn default_annotation_properties(standard: StandardBuild) -> Vec<String> {
    match standard {
        StandardBuild::Odk1_5 => strings(&["rdfs:label", "IAO:0000115"]),
        _ => strings(&["rdfs:label", "IAO:0000115", "OMO:0002000"]),
    }
}
fn default_on_edit() -> Vec<String> {
    strings(&["edit"])
}
fn default_sparql_checks() -> Vec<String> {
    strings(&[
        "owldef-self-reference",
        "iri-range",
        "label-with-iri",
        "multiple-replaced_by",
        "dc-properties",
    ])
}
fn default_sparql_exports() -> Vec<String> {
    strings(&["basic-report", "class-count-by-prefix", "edges", "xrefs", "obsoletes", "synonyms"])
}

impl Config {
    /// Read an ODK configuration as the `release` that generated the repository's
    /// build does: its options, under owlmake's names.
    pub fn parse_odk(text: &str, release: Option<(u32, u32, u32)>) -> Result<Config> {
        let raw = serde_json::to_value(super::odk_document(text).context("not a YAML document")?)
            .context("not a document of options")?;
        let options = from_odk_options(raw, release, false);
        Ok(Self::from_options(options, StandardBuild::of_release(release))?.emulating(release))
    }

    /// Read a configuration held as JSON, as the options of `owlmake.yaml` are.
    pub fn from_options(mut options: serde_json::Value, standard: StandardBuild) -> Result<Config> {
        if let Some((path, instead)) = take_options_of_another_build(&mut options, standard).first() {
            bail!("`{path}` is not an option of the {} standard build: {instead}", standard.name());
        }
        Self::from_document(serde_yaml::to_value(options)?, standard)
    }

    /// Whether `update_repo` writes the import declarations of the edit file and the
    /// catalog. The `odk-1.5` standard build leaves both to the editors.
    pub(super) fn manages_import_declarations(&self) -> bool {
        self.manage_import_declarations && !self.is_1_5()
    }

    /// Whether these options are for the `odk-1.5` standard build. Each place
    /// where it differs from the later ones asks it.
    pub(super) fn is_1_5(&self) -> bool {
        self.standard == StandardBuild::Odk1_5
    }

    /// Whether these options are for the `odk-1.7` standard build. Each place
    /// where it differs from the older ones asks it.
    pub(super) fn is_1_7(&self) -> bool {
        self.standard >= StandardBuild::Odk1_7
    }

    /// This configuration under the output conventions of an ODK release.
    pub fn emulating(mut self, release: Option<(u32, u32, u32)>) -> Config {
        self.odk_release = release;
        self
    }

    /// What `ODK_VERSION_MAKEFILE` holds for a repository's own rules that read
    /// it: the release its file states, named as ODK names its releases (`v1.6`,
    /// `v1.6.1`), or the release these rules reproduce.
    fn odk_version_makefile(&self) -> String {
        match self.odk_release {
            Some((major, minor, 0)) => format!("v{major}.{minor}"),
            Some((major, minor, patch)) => format!("v{major}.{minor}.{patch}"),
            None if self.is_1_7() => "v1.7".to_string(),
            None if self.is_1_5() => format!("v{LAST_OF_1_5}"),
            None => format!("v{BEHAVIOUR_SET}"),
        }
    }

    /// Settle a configuration, refusing any option the built-in rules do not cover.
    fn from_document(raw: serde_yaml::Value, standard: StandardBuild) -> Result<Config> {
        for path in UNPORTED {
            let set = path.split('.').try_fold(&raw, |v, key| v.get(key));
            // An option spelled out at the value that leaves the build alone is
            // not a request for anything.
            let inert = |v: &serde_yaml::Value| {
                v.is_null() || v.as_bool() == Some(false) || v.as_str() == Some("")
            };
            if set.is_some_and(|v| !inert(v)) {
                bail!("the configuration sets `{path}`, which owlmake has no built-in rules for yet");
            }
        }
        let mut config: Config =
            serde_yaml::from_value(raw).context("reading the build configuration")?;
        config.standard = standard;
        config.report = Report::of(config.stated_report.take(), standard);
        if let Some(g) = &mut config.import_group {
            g.derive(standard);
        }
        if let Some(g) = &mut config.subset_group {
            g.derive();
        }
        if let Some(g) = config.components.as_mut().filter(|_| standard > StandardBuild::Odk1_5) {
            g.derive(&config.uribase, &config.id);
        }
        if let Some(g) = &mut config.pattern_pipelines_group {
            g.derive();
        }
        if let Some(g) = &mut config.sssom_mappingset_group {
            g.derive()?;
        }
        if let Some(g) = &mut config.bridge_group {
            g.derive(config.sssom_mappingset_group.as_ref())?;
        }
        if config.is_1_7() {
            // Every product is an OWL file, listed or not.
            if !config.exports("owl") {
                config.export_formats.push(ExportFormat::Named("owl".into()));
            }
            // With no mapping set there is nothing for the mapping rules to do.
            config.use_mappings &= config.sssom_mappingset_group.as_ref().is_some_and(|g| !g.sets().is_empty());
        }
        // An OBO export is always cleaned; a configuration may only add to that. The
        // `odk-1.5` build cleans it as the configuration says, or not at all.
        if !config.is_1_5() && !config.obo_format_options.contains("--clean-obo") {
            if !config.obo_format_options.is_empty() {
                config.obo_format_options.push(' ');
            }
            config.obo_format_options.push_str("--clean-obo \"strict drop-untranslatable-axioms\"");
        }
        config.check()?;
        Ok(config)
    }

    /// Options that parse but are covered for only some of their values, and the
    /// `id` the standard build names the ontology's products after.
    fn check(&self) -> Result<()> {
        if self.id.is_empty() {
            bail!("the configuration names no `id`, which the standard build names the ontology's products after");
        }
        // The primary release is named, not checked: the primary product is made
        // from `<id>-<name>.owl` whatever the name, so it may be an artefact the
        // repository builds itself (ZFA makes `zfa.owl` from its own `zfa-zfin.owl`).
        for a in &self.release_artefacts {
            if !VARIANTS.contains(&a.as_str()) && !a.starts_with("custom-") {
                bail!("release artefact `{a}` is not one of {VARIANTS:?} or `custom-<name>`");
            }
        }
        for f in &self.export_formats {
            if !matches!(f.name(), "owl" | "obo" | "json" | "ttl" | "db") {
                bail!("export format `{}` is not one of owl, obo, json, ttl, db", f.name());
            }
            if f.name() == "db" && self.is_1_5() {
                bail!("export format `db`: the odk-1.5 standard build has no rule for it");
            }
            if let ExportFormat::Compressed(format) = f {
                if let Some(c) = format.compressions.iter().find(|c| !matches!(c.as_str(), "none" | "gz")) {
                    bail!("export format `{}`: compression `{c}` is not one of none, gz", format.format);
                }
            }
        }
        for p in self.bridge_group.iter().flat_map(|g| &g.products) {
            if !matches!(p.bridge_type.as_str(), "sssom" | "custom") {
                bail!("bridge `{}`: bridge_type `{}` is not one of sssom, custom", p.id, p.bridge_type);
            }
        }
        let mut kinds = vec!["slme", "minimal", "mirror", "filter", "custom"];
        if self.is_1_5() {
            kinds.push("fast_slme");
        }
        if let Some(g) = &self.import_group {
            if !kinds.contains(&g.module_type.as_str()) {
                bail!("import_group.module_type `{}` is not one of {kinds:?}", g.module_type);
            }
            for p in &g.products {
                if !kinds.contains(&p.kind()) && !(self.is_1_7() && p.kind() == "orcidio") {
                    bail!("import `{}`: module_type `{}` is not one of {kinds:?}", p.id, p.kind());
                }
                if self.is_1_5() && p.use_base && p.use_gzipped && p.mirrors_base() && p.mirror_from.is_none() {
                    bail!(
                        "import `{}`: `use_gzipped` with `use_base` and `make_base`: the odk-1.5 standard \
                         build has no rule for it; `use_base` alone mirrors what is the ontology's own",
                        p.id
                    );
                }
            }
        }
        Ok(())
    }

    /// Whether the build makes this artefact, as a release or as the source of
    /// the primary product.
    fn makes(&self, variant: &str) -> bool {
        self.primary_release == variant || self.release_artefacts.iter().any(|a| a == variant)
    }

    /// Whether the products are exported in this format.
    fn exports(&self, format: &str) -> bool {
        self.export_formats.iter().any(|f| f.name() == format)
    }

    /// The names of the formats the products are exported in.
    fn export_names(&self) -> Vec<&str> {
        self.export_formats.iter().map(ExportFormat::name).collect()
    }

    /// The bridges this configuration makes, where it says anything of them.
    pub(super) fn bridges(&self) -> Option<&[Bridge]> {
        self.bridge_group.as_ref().map(|g| g.products.as_slice())
    }

    /// The namespaces that are this ontology's own, as `remove` wants them.
    fn own_namespaces(&self) -> String {
        match &self.namespaces {
            Some(ns) => ns.iter().map(|i| format!("--base-iri {i} ")).collect(),
            None => format!("--base-iri $(URIBASE)/{} ", self.id.to_uppercase()),
        }
    }

    /// Whether one of the artefacts is cut down to the ontology's own terms.
    fn cuts_to_own_terms(&self) -> bool {
        ["basic", "simple", "simple-non-classified"].iter().any(|v| self.makes(v))
    }

    /// The variable that lists the files of a release where the release puts
    /// them.
    fn released_assets(&self) -> &'static str {
        if self.is_1_7() { "RELEASED_ASSETS" } else { "RELEASE_ASSETS_AFTER_RELEASE" }
    }

    /// Whether the import modules are seeded from what the edit file refers to.
    /// The `odk-1.5` build has that seed whether or not there is a module.
    fn scans_signature(&self) -> bool {
        self.is_1_5() || self.import_group.as_ref().is_some_and(|g| g.scan_signature)
    }

    /// The reasoner, as a recipe names it.
    fn reasoner_named(&self) -> &str {
        if self.is_1_5() { &self.reasoner } else { "$(REASONER)" }
    }

    fn pipelines(&self) -> &[PatternPipeline] {
        self.pattern_pipelines_group.as_ref().map(|g| g.products.as_slice()).unwrap_or(&[])
    }

    /// Where a pattern pipeline's data tables can be browsed, as the option the
    /// documentation generator takes — nothing when the hosting is not configured.
    fn data_location(&self, pipeline: &str) -> String {
        if !self.repo_url.is_empty() {
            format!(" --data-location-prefix={}/src/patterns/data/{pipeline}", self.repo_url)
        } else if !self.github_org.is_empty() && !self.repo.is_empty() {
            format!(
                " --data-location-prefix=https://github.com/{}/{}/tree/{}/src/patterns/data/{pipeline}",
                self.github_org, self.repo, self.git_main_branch
            )
        } else {
            String::new()
        }
    }

    fn imports(&self) -> &[ImportProduct] {
        self.import_group.as_ref().map(|g| g.products.as_slice()).unwrap_or(&[])
    }

    /// The ids of the import modules this configuration builds.
    pub fn import_ids(&self) -> Vec<&str> {
        self.imports().iter().map(|p| p.id.as_str()).collect()
    }
    fn subsets(&self) -> &[SubsetProduct] {
        self.subset_group.as_ref().map(|g| g.products.as_slice()).unwrap_or(&[])
    }
    fn component_products(&self) -> &[ComponentProduct] {
        self.components.as_ref().map(|g| g.products.as_slice()).unwrap_or(&[])
    }
}

// === Agreement with a generated file ==========================================

/// A plan as comparable data: every top-level field, with its targets keyed by
/// name so that a difference names the target it is in, and the order the plan
/// lists them in as an entry of its own. A target's entry says whether it is a
/// release artefact, so a plan that releases what another only builds differs
/// there. Two pattern targets may have one name: its entry is then the list of
/// them, in the order the plan has them.
pub fn comparable(plan: &crate::plan::Plan) -> std::collections::BTreeMap<String, serde_json::Value> {
    use std::collections::btree_map::Entry;
    let spec = serde_json::to_value(crate::spec::OwlmakeSpec::from_plan(plan)).unwrap_or_default();
    let mut out = std::collections::BTreeMap::new();
    for (key, value) in spec.as_object().into_iter().flatten() {
        match (key.as_str(), value) {
            ("targets", serde_json::Value::Array(targets)) => {
                let mut order = Vec::new();
                for t in targets {
                    let name = t.get("target").and_then(|n| n.as_str()).unwrap_or_default();
                    match out.entry(format!("target {name}")) {
                        Entry::Vacant(entry) => {
                            entry.insert(t.clone());
                        }
                        Entry::Occupied(mut entry) => match entry.get_mut() {
                            serde_json::Value::Array(all) => all.push(t.clone()),
                            one => *one = serde_json::Value::Array(vec![one.take(), t.clone()]),
                        },
                    }
                    order.push(serde_json::Value::from(name));
                }
                out.insert("order of targets".to_string(), serde_json::Value::Array(order));
            }
            _ => {
                out.insert(format!("field {key}"), value.clone());
            }
        }
    }
    out
}

/// How two plans differ, each difference named. `a` and `b` say which is which.
pub fn differences(
    want: &std::collections::BTreeMap<String, serde_json::Value>,
    got: &std::collections::BTreeMap<String, serde_json::Value>,
    (a, b): (&str, &str),
) -> Vec<String> {
    let show = |v: &serde_json::Value| serde_yaml::to_string(v).unwrap_or_default();
    let mut out = Vec::new();
    for (name, w) in want {
        match got.get(name) {
            None => out.push(format!("MISSING from {b}: {name}")),
            Some(g) if g != w => {
                out.push(format!("DIFFERS: {name}\n--- {a}\n{}--- {b}\n{}", show(w), show(g)))
            }
            Some(_) => {}
        }
    }
    out.extend(got.keys().filter(|n| !want.contains_key(*n)).map(|n| format!("ONLY in {b}: {n}")));
    out
}

/// How the plan read from a repository's GENERATED build file differs from the
/// plan the built-in rules give for the same configuration, compared as the two
/// stand. Empty means the generated file says nothing the configuration does
/// not, which is what lets a repository commit its options in place of the
/// file.
pub fn differences_from_generated(
    generated: &crate::plan::Plan,
    builtin: &crate::plan::Plan,
) -> Vec<String> {
    differences(&comparable(generated), &comparable(builtin), ("the generated file", "the built-in rules"))
}

/// The targets the plan read from a repository's generated build file holds
/// otherwise than the plan the built-in rules give, or holds where that plan
/// holds none, compared as [`differences_from_generated`] compares them: the
/// targets whose rules the repository changed in that file, or added to it.
pub fn targets_changed_in_generated(
    generated: &crate::plan::Plan,
    builtin: &crate::plan::Plan,
) -> Vec<String> {
    let (theirs, ours) = (comparable(generated), comparable(builtin));
    theirs
        .iter()
        .filter(|(key, value)| ours.get(*key) != Some(*value))
        .filter_map(|(key, _)| key.strip_prefix("target "))
        .map(str::to_string)
        .collect()
}

// === The rules ==============================================================

/// A rule under construction. Targets and prerequisites are expanded against the
/// model as they are added, recipes when they run — as for any rule.
struct Build<'a> {
    m: &'a mut MakeModel,
    /// Whether the conditionals of the build compare a switch without the blanks
    /// around its value.
    strips: bool,
}

impl Build<'_> {
    fn var(&mut self, name: &str, value: impl Into<String>) {
        // What the run bound outranks the default.
        if !self.m.command_line_vars.contains(name) {
            self.m.vars.insert(name.to_string(), super::makefile::Variable::recursive(value));
        }
    }

    /// A variable a run may set, with what it is when the run does not.
    fn default_var(&mut self, name: &str, value: impl Into<String>) {
        self.m.assign_default(name, &value.into());
    }

    fn words(&self, s: &str) -> Vec<String> {
        self.m.expand(s).split_whitespace().map(str::to_string).collect()
    }

    /// The names a rule's line gives: its targets, or what they need. The
    /// rule reads the variables the line names, so one no assignment gives a
    /// value is a parameter the names were decided under.
    fn names(&self, line: &str, why: &dyn Fn() -> super::gate::Structural) -> Vec<String> {
        self.m.as_a_line(|| self.m.expand_words_for(line, why)).split_whitespace().map(str::to_string).collect()
    }

    /// The names a rule's line gives of what its `targets` need. A file of a folder
    /// outside the repository that a run may name is stated with the reference to its
    /// parameter ([`MakeModel::path_stated`]).
    fn needed(&self, line: &str, targets: &str) -> Vec<String> {
        let why = || super::gate::Structural::prerequisites(targets);
        let named = self.m.as_a_line(|| self.m.expand_needs_for(line, true, &why));
        named.split_whitespace().map(|name| self.m.path_stated(name)).collect()
    }

    /// `targets: needs | order_only`, built by `recipe`, existing only while every
    /// switch in `guards` is on.
    fn rule(&mut self, targets: &str, needs: &str, order_only: &str, recipe: &[&str], guards: &[&str]) {
        let made = self.names(targets, &|| super::gate::Structural::target_names(targets));
        let prereqs = match self.m.list_left_to_a_run(needs, &made) {
            Some(list) => list.split_whitespace().map(|name| self.m.path_stated(name)).collect(),
            None => self.needed(needs, targets),
        };
        let rule = Rule {
            targets: made,
            prereqs,
            order_only: self.needed(order_only, targets),
            recipe: recipe.iter().map(|l| l.to_string()).collect(),
            guards: guards.iter().map(|g| g.to_string()).collect(),
            ..Default::default()
        };
        self.m.add_rule(rule);
    }

    /// Files kept once built even where only a pattern reaches them, and so named
    /// outright: a build does not sweep what it lists here.
    fn precious(&mut self, targets: &str) {
        self.rule(".PRECIOUS", targets, "", &[], &[]);
    }

    /// A target that names no file: a group, a check, a command.
    fn phony(&mut self, target: &str, needs: &str, order_only: &str, recipe: &[&str], guards: &[&str]) {
        self.call_phony(target, guards);
        self.rule(target, needs, order_only, recipe, guards);
    }

    /// Say that each of `names` is no file, by a line that stands under the switches `guards`.
    fn call_phony(&mut self, names: &str, guards: &[&str]) {
        let guards: Vec<String> = guards.iter().map(|g| g.to_string()).collect();
        self.words(names).iter().for_each(|name| self.m.call_phony(name, &guards));
    }

    /// Whether a switch is on for this run, recording that the rules consult it.
    fn switch(&mut self, name: &str) -> bool {
        let value = self.m.value_compared(name);
        self.m.compare_switch_with(name, "true", self.strips);
        self.m.cond_vars.entry(name.to_string()).or_insert_with(|| value.clone());
        if self.strips { value.trim() == "true" } else { value == "true" }
    }

    /// Whether the switch `name` is on, asked for rules that are there only while
    /// the switch `outer` is on.
    fn switch_within(&mut self, outer: &str, name: &str) -> bool {
        self.m.inside_conditionals.entry(outer.to_string()).or_default().insert(name.to_string());
        self.switch(name)
    }
}

/// The standard build for `config`, as a rule model rooted at `dir`.
///
/// `overrides` and `flags` are the run's assignments and switches, bound before
/// any rule is added: a switched-off group (`IMP=false`) has no rules at all, so
/// its files on disk stand. The release version is left unbound, for the caller
/// to bind once the repository's own rules have been added.
pub fn model(
    config: &Config,
    dir: &Path,
    overrides: &[(String, String)],
    under: super::makefile::Under,
) -> Result<MakeModel> {
    let mut m = MakeModel::with_flags(dir, overrides, under);
    m.starts_a_make = true;
    m.reads_a_build_file("Makefile");
    let mut b = Build { m: &mut m, strips: config.is_1_5() };
    // What the repository wants said before anything else.
    if !config.custom_makefile_header.trim().is_empty() {
        b.m.overlay_text(&config.custom_makefile_header)?;
    }
    variables(&mut b, config);

    // --- Top level -----------------------------------------------------------
    // `.FORCE` names no file and has no rule: a rule that lists it is always out
    // of date, which is how a repository's own rules fetch something again on
    // every build.
    b.call_phony(".FORCE", &[]);
    b.phony("all", "all_odk", "", &[], &[]);
    b.phony(
        "all_odk",
        if config.release_diff {
            "odkversion config_check test custom_reports all_assets release_diff"
        } else {
            "odkversion config_check test custom_reports all_assets"
        },
        "",
        &[],
        &[],
    );
    // Of the `odk-1.7` build only: the mapping sets are checked with the rest, a
    // group exists where the configuration has something to put in it, and the
    // main products are checked to be RDF/XML where they are made.
    let (is_1_5, since_1_7) = (config.is_1_5(), config.is_1_7());
    b.phony(
        "test",
        &format!(
            "odkversion {}{}{}reason_test sparql_test robot_reports {}",
            if is_1_5 { "" } else { "validate_idranges " },
            if config.use_dosdps { "dosdp_validation " } else { "" },
            if since_1_7 && config.use_mappings { "validate_mappings " } else { "" },
            if config.report.ensure_owl2dl_profile {
                "$(REPORTDIR)/validate_profile_owl2dl_$(ONT).owl.txt"
            } else {
                ""
            }
        ),
        "",
        &[if since_1_7 {
            "@echo \"INFO: Finished running all tests successfully.\""
        } else {
            "echo \"Finished running all tests successfully.\""
        }],
        &[],
    );
    let command = if since_1_7 { Build::phony } else { Build::rule };
    command(&mut b, "test_fast", "", "", &["$(MAKE_FAST) test"], &[]);
    about::versions(&mut b, config);
    about::plugins(&mut b, config);
    b.rule(
        &format!(
            "$(TMPDIR) $(REPORTDIR) $(MIRRORDIR) $(IMPORTDIR) $(COMPONENTSDIR) $(SUBSETDIR){}",
            if config.bridges().is_some() { " $(BRIDGEDIR)" } else { "" }
        ),
        "",
        "",
        &["mkdir -p $@"],
        &[],
    );
    let check_rdfxml = match (config.ensure_valid_rdfxml, since_1_7) {
        (false, _) => "",
        (true, false) => " check_rdfxml_assets",
        (true, true) => " check_rdfxml_products",
    };
    b.phony("all_main", &format!("$(MAIN_FILES){}", if since_1_7 { check_rdfxml } else { "" }), "", &[], &[]);
    b.phony("all_imports", "$(IMPORT_FILES)", "", &[], &[]);
    if !since_1_7 || config.subset_group.is_some() {
        b.phony("all_subsets", "$(SUBSET_FILES)", "", &[], &[]);
    }
    if !since_1_7 || config.use_mappings {
        b.phony("all_mappings", "$(MAPPING_FILES)", "", &[], &[]);
    }
    b.phony("all_assets", &format!("$(ASSETS){check_rdfxml}"), "", &[], &[]);
    b.phony("show_assets", "", "", &["echo $(ASSETS)", "du -sh $(ASSETS)"], &[]);

    // Of two pattern rules that fit a name alike the first is used, so the order
    // of the rules is part of the build.
    let parts: &[fn(&mut Build, &Config)] = if since_1_7 {
        &[
            checks, reports, profile_check, release, seeds, mirrors, imports, components, component_commands,
            mappings, bridges, patterns, subsets, translations, rdfxml_checks, artefacts, publishing, utilities,
        ]
    } else {
        &[
            checks, profile_check, reports, rdfxml_checks, release, seeds, imports, component_commands, components,
            mirrors, subsets, patterns, mappings, translations, artefacts, publishing, utilities,
        ]
    };
    for part in parts {
        part(&mut b, config);
    }
    Ok(m)
}

fn variables(b: &mut Build, c: &Config) {
    let id = c.id.as_str();
    let (is_1_5, since_1_7) = (c.is_1_5(), c.is_1_7());
    b.var("OBOBASE", "http://purl.obolibrary.org/obo");
    b.var("URIBASE", c.uribase.as_str());
    b.var("ONT", id);
    b.var(
        "ONTBASE",
        format!("{}/{}", c.uribase, c.uribase_suffix.as_deref().unwrap_or(id)),
    );
    b.var("EDIT_FORMAT", c.edit_format.as_str());
    b.var("SRC", "$(ONT)-edit.$(EDIT_FORMAT)");
    b.var("MAKE_FAST", "$(MAKE) IMP=false PAT=false COMP=false MIR=false");
    b.var("CATALOG", c.catalog_file.as_str());
    // The ontology command is named `robot`, as every other program these
    // rules run is named by its own name: a step's shell finds owlmake's own
    // under each of them.
    if c.use_context {
        b.var("CONTEXT_FILE", "config/context.json");
        let read_by_all = if is_1_5 { "" } else { " --add-prefixes $(CONTEXT_FILE)" };
        b.var("ROBOT", format!("robot --catalog $(CATALOG){read_by_all}"));
        if c.exports("db") {
            b.var("CONTEXT_FILE_CSV", "$(TMPDIR)/context.csv");
        }
    } else {
        b.var("ROBOT", "robot --catalog $(CATALOG)");
    }
    // Kept for a repository's own rules that still call the older tool.
    b.var("OWLTOOLS", "owltools --use-catalog");
    if !is_1_5 {
        b.var("REASONER", c.reasoner.as_str());
        b.var("DOCSDIR", "../../docs");
    }
    b.var("RELEASEDIR", "../..");
    b.var("REPORTDIR", "reports");
    b.var("TEMPLATEDIR", "../templates");
    b.var("TMPDIR", "tmp");
    b.var("MIRRORDIR", "mirror");
    b.var("IMPORTDIR", "imports");
    b.var("SUBSETDIR", "subsets");
    b.var("SCRIPTSDIR", "../scripts");
    if since_1_7 {
        b.var("PATCHESDIR", "$(TMPDIR)/patches");
        b.default_var("ODK_RESOURCES_DIR", "/tools/resources");
    } else {
        b.var("UPDATEREPODIR", "target");
    }
    b.var("SPARQLDIR", "../sparql");
    b.var("COMPONENTSDIR", directory(c.components.as_ref().map(|g| &g.directory), "components"));
    if !is_1_5 {
        b.var("EXTENDED_PREFIX_MAP", "$(TMPDIR)/obo.epm.json");
        // The workflows a run may switch off, each on until it does. In the
        // `odk-1.5` build each is assigned below the rules that read it.
        for flag in MakeModel::WORKFLOW_FLAGS {
            b.var(flag, "true");
        }
    }
    // Where a reasoner tool would look for plugins. owlmake loads none — every
    // command one supplies is its own — so nothing installs any; the variable
    // stays for a repository's rules that name it.
    b.var("ROBOT_PLUGINS_DIRECTORY", "$(TMPDIR)/plugins");
    b.m.export("ROBOT_PLUGINS_DIRECTORY");
    b.var("REPORT_FAIL_ON", c.report.fail_on.as_deref().unwrap_or("None"));
    let labels = if since_1_7 { "--labels true" } else { "-l true" };
    b.var("REPORT_LABEL", if c.report.use_labels { labels } else { "" });
    // A repository's own report profile, kept beside the edit file.
    match (c.report.custom_profile, since_1_7) {
        (false, _) => b.var("REPORT_PROFILE_OPTS", ""),
        (true, false) => {
            b.var("ROBOT_PROFILE", "profile.txt");
            b.var("REPORT_PROFILE_OPTS", "--profile $(ROBOT_PROFILE)");
        }
        (true, true) => b.var("REPORT_PROFILE_OPTS", "--profile profile.txt"),
    }
    b.var("OBO_FORMAT_OPTIONS", c.obo_format_options.as_str());
    b.var("SPARQL_VALIDATION_CHECKS", c.report.custom_sparql_checks.join(" "));
    b.var("SPARQL_EXPORTS", c.report.custom_sparql_exports.join(" "));
    if !since_1_7 {
        b.var("ODK_VERSION_MAKEFILE", c.odk_version_makefile());
    }
    if !is_1_5 {
        b.var("RELAX_OPTIONS", c.relax_options.as_str());
        b.var("REDUCE_OPTIONS", c.reduce_options.as_str());
    }
    b.default_var("TODAY", "$(shell date +%Y-%m-%d)");
    if !since_1_7 || c.release_date {
        b.default_var("OBODATE", "$(shell date +'%d:%m:%Y %H:%M')");
    }
    b.var("VERSION", "$(TODAY)");
    let format = c.import_component_format.as_str();
    if since_1_7 {
        b.var(
            "ANNOTATE_ONTOLOGY_VERSION",
            "annotate --version-iri $(ONTBASE)/releases/$(VERSION)/$@ --annotation owl:versionInfo $(VERSION)",
        );
        b.var(
            "ANNOTATE_CONVERT_FILE",
            format!(
                "$(ANNOTATE_ONTOLOGY_VERSION) --ontology-iri $(ONTBASE)/$@ convert --format {format} --output $@"
            ),
        );
    } else {
        b.var(
            "ANNOTATE_ONTOLOGY_VERSION",
            "annotate -V $(ONTBASE)/releases/$(VERSION)/$@ --annotation owl:versionInfo $(VERSION)",
        );
        // Staged through a temporary file, as a repository's own rules that end in
        // this variable expect: they may go on to edit the target in place.
        b.var(
            "ANNOTATE_CONVERT_FILE",
            format!(
                "annotate --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) \
                 convert -f {format} --output $@.tmp.owl && mv $@.tmp.owl $@"
            ),
        );
    }
    let mut other_src: Vec<String> = c
        .component_products()
        .iter()
        .map(|p| format!("$(COMPONENTSDIR)/{}", p.filename))
        .collect();
    if c.use_dosdps {
        b.var("PATTERNDIR", "../patterns");
        b.var("PATTERN_TESTER", "dosdp validate -i");
        b.var("DOSDPT", "dosdp-tools");
        b.var("PATTERN_RELEASE_FILES", "$(PATTERNDIR)/definitions.owl $(PATTERNDIR)/pattern.owl");
        other_src.insert(0, "$(PATTERNDIR)/definitions.owl".to_string());
    }
    b.var("OTHER_SRC", other_src.join(" "));
    if !since_1_7 {
        b.var("ONTOLOGYTERMS", "$(TMPDIR)/ontologyterms.txt");
    }
    b.var("EDIT_PREPROCESSED", "$(TMPDIR)/$(ONT)-preprocess.owl");
    b.var("SRCMERGED", if is_1_5 { "$(TMPDIR)/merged-$(SRC)" } else { "$(TMPDIR)/merged-$(ONT)-edit.ofn" });
    // A seed the configuration turns off is not an empty file but no file: the
    // recipes that name it then name nothing.
    if c.scans_signature() {
        b.var("PRESEED", "$(TMPDIR)/pre_seed.txt");
    }
    if c.use_custom_import_module {
        b.var("IMPORT_MODULE_TEMPLATE", "$(TEMPLATEDIR)/external_import.tsv");
        b.var("IMPORT_MODULE_SIGNATURE", "$(TMPDIR)/external_import_terms.txt");
        b.var("IMPORT_MODULE", "$(IMPORTDIR)/external_import.owl");
    }
    if c.scans_signature() || c.use_custom_import_module {
        b.var("IMPORTSEED", "$(TMPDIR)/seed.txt");
        if !is_1_5 {
            b.var("T_IMPORTSEED", "--term-file $(IMPORTSEED)");
        }
    }
    if is_1_5 {
        // Everything the modules must cover beyond their own term lists.
        let mut seeds = "$(PRESEED)".to_string();
        if c.use_dosdps {
            seeds.push_str("  $(TMPDIR)/all_pattern_terms.txt");
        }
        if c.use_custom_import_module {
            seeds.push_str(" $(IMPORT_MODULE_SIGNATURE)");
        }
        b.var("ALLSEED", seeds);
    }
    if !(since_1_7 || is_1_5) || c.cuts_to_own_terms() {
        b.var("SIMPLESEED", "$(TMPDIR)/simple_seed.txt");
    }

    // The lists every group is written against. Each is defined in terms of the
    // one before and expanded only when a rule reads it, so a repository's own
    // rules can add an artefact or an import and every list that follows from it
    // follows.
    let mut formats = c.export_names();
    if since_1_7 {
        formats.sort_unstable();
        b.var("FORMATS", formats.join(" "));
    } else {
        b.var("FORMATS", format!("$(sort {} owl)", formats.join(" ")));
        b.var("FORMATS_INCL_TSV", "$(sort $(FORMATS) tsv)");
    }
    let roots: Vec<String> = c
        .release_artefacts
        .iter()
        .map(|a| match a.strip_prefix("custom-") {
            Some(name) => name.to_string(),
            None => format!("$(ONT)-{a}"),
        })
        .collect();
    b.var(
        "RELEASE_ARTEFACTS",
        if since_1_7 { roots.join(" ") } else { format!("$(sort {})", roots.join(" ")) },
    );
    b.var("MAIN_PRODUCTS", "$(sort $(foreach r,$(RELEASE_ARTEFACTS), $(r)) $(ONT))");
    // `ODK_DEBUG` is a parameter of the standard build: a run that gives it
    // `yes` names the shell of every recipe as the script that times a command.
    if b.m.parameter_is("ODK_DEBUG", "yes") {
        b.var("ODK_DEBUG_FILE", "debug.log");
        b.var("SHELL", "$(SCRIPTSDIR)/run-command.sh");
    }
    if since_1_7 {
        // Each product in the formats as the configuration lists them, each
        // compressed as it says.
        let files: Vec<String> = c
            .export_formats
            .iter()
            .flat_map(ExportFormat::endings)
            .map(|ending| format!("$(p).{ending}"))
            .collect();
        b.var("MAIN_FILES", format!("$(foreach p, $(MAIN_PRODUCTS), {} )", files.join(" ")));
    } else {
        if c.gzip_main {
            b.var("MAIN_GZIPPED", "$(foreach f,$(FORMATS), $(ONT).$(f).gz)");
        } else {
            b.var("MAIN_GZIPPED", "");
        }
        b.var(
            "MAIN_FILES",
            "$(foreach n,$(MAIN_PRODUCTS), $(foreach f,$(FORMATS), $(n).$(f))) $(MAIN_GZIPPED)",
        );
    }
    if c.makes("basic") {
        b.var("KEEPRELATIONS", "keeprelations.txt");
    }
    b.var("SHARED_ROBOT_COMMANDS", if c.remove_owl_nothing { "remove --term owl:Nothing" } else { "" });

    let import_ids: Vec<String> = c.imports().iter().map(|p| p.id.clone()).collect();
    let group = c.import_group.as_ref();
    b.var("IMPORTS", import_ids.join(" "));
    if since_1_7 {
        // The modules are named one by one: an import a repository's own rules
        // add to `IMPORTS` is none of them.
        let names = group.map(|g| g.module_names()).unwrap_or_default();
        let roots: Vec<String> = names.iter().map(|name| format!("$(IMPORTDIR)/{name}_import")).collect();
        b.var("IMPORT_ROOTS", roots.join(" "));
        let obo = if group.is_some_and(|g| g.export_obo) { " $(foreach r, $(IMPORT_ROOTS), $(r).obo)" } else { "" };
        b.var("IMPORT_FILES", format!("$(foreach r, $(IMPORT_ROOTS), $(r).owl){obo}"));
    } else {
        b.var(
            "IMPORT_ROOTS",
            if group.is_some_and(|g| g.use_base_merging) {
                "$(IMPORTDIR)/merged_import"
            } else {
                "$(patsubst %, $(IMPORTDIR)/%_import, $(IMPORTS))"
            },
        );
        b.var("IMPORT_OWL_FILES", "$(foreach n,$(IMPORT_ROOTS), $(n).owl)");
        if group.is_some_and(|g| g.export_obo) {
            b.var("IMPORT_OBO_FILES", "$(foreach n,$(IMPORT_ROOTS), $(n).obo)");
            b.var("IMPORT_FILES", "$(IMPORT_OWL_FILES) $(IMPORT_OBO_FILES)");
        } else {
            b.var("IMPORT_FILES", "$(IMPORT_OWL_FILES)");
        }
        annotation_properties(b, group);
    }

    let subset_ids: Vec<String> = c.subsets().iter().map(|p| p.id.clone()).collect();
    if !since_1_7 {
        b.var("SUBSETS", subset_ids.join(" "));
        b.var("SUBSET_ROOTS", "$(patsubst %, $(SUBSETDIR)/%, $(SUBSETS))");
        b.var("SUBSET_FILES", "$(foreach n,$(SUBSET_ROOTS), $(foreach f,$(FORMATS_INCL_TSV), $(n).$(f)))");
    } else if c.subset_group.is_some() {
        b.var("SUBSETS", subset_ids.join(" "));
        b.var("SUBSET_FILES", "$(foreach s, $(SUBSETS), $(foreach f, $(sort $(FORMATS) tsv), $(SUBSETDIR)/$(s).$(f)))");
    }

    if c.use_translations {
        let languages = c.babelon_translation_group.as_ref().map(|g| g.languages()).unwrap_or(&[]);
        b.var("TRANSLATIONSDIR", match is_1_5 {
            true => c.babelon_translation_group.as_ref().map_or("", |g| directory(Some(&g.directory), "../translations")),
            false => "../translations",
        });
        b.var("BABELONPY", "babelon -q");
        if !since_1_7 || c.babelon_translation_group.is_some() {
            // A language's synonyms follow its translations after two blanks, and
            // after one in the `odk-1.7` build.
            let blanks = if since_1_7 { " " } else { "  " };
            b.var(
                "TRANSLATIONS_OWL",
                languages
                    .iter()
                    .map(|t| {
                        let synonyms = if t.include_template_synonyms {
                            format!("{blanks}$(TRANSLATIONSDIR)/{}.synonyms.owl", t.id)
                        } else {
                            String::new()
                        };
                        format!("$(TRANSLATIONSDIR)/{}.babelon.owl{synonyms}", t.id)
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            b.var(
                "TRANSLATIONS_TSV",
                languages
                    .iter()
                    .map(|t| format!("$(TRANSLATIONSDIR)/{}-preprocessed.babelon.tsv", t.id))
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            b.var(
                "TRANSLATION_FILES",
                if c.babelon_translation_group.as_ref().is_some_and(|g| g.release_merged_translations) {
                    "$(TRANSLATIONSDIR)/$(ONT)-all.babelon.tsv $(TRANSLATIONSDIR)/$(ONT)-all.babelon.json"
                } else {
                    ""
                },
            );
        }
    }
    let mapping_group = c.sssom_mappingset_group.as_ref();
    if if since_1_7 { mapping_group.is_some() } else { c.use_mappings } {
        b.var("MAPPINGDIR", match is_1_5 {
            true => mapping_group.map_or("", |g| directory(Some(&g.directory), "../mappings")),
            false => "../mappings",
        });
    }
    if c.use_mappings {
        b.var("MAPPING_TESTER", "sssom validate");
        b.var("SSSOMPY", "sssom");
        if !since_1_7 {
            b.var("MAPPING_RELEASE_FILES", "$(foreach n,$(MAPPINGS), $(MAPPINGDIR)/$(n).sssom.tsv)");
        }
    }
    let set_ids = |sets: Vec<&MappingSet>| sets.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(" ");
    let released = mapping_group.map(|g| g.released()).unwrap_or_default();
    // The `odk-1.5` build releases every set with the other files, or none.
    let releases_mappings = !is_1_5 && !released.is_empty();
    if !since_1_7 || c.use_mappings {
        b.var("MAPPINGS", set_ids(mapping_group.map(|g| g.sets().iter().collect()).unwrap_or_default()));
    }
    if is_1_5 {
        b.var("MAPPING_FILES", "$(patsubst %, $(MAPPINGDIR)/%.sssom.tsv, $(MAPPINGS))");
    } else if !since_1_7 || c.use_mappings {
        if since_1_7 || releases_mappings {
            b.var("RELEASED_MAPPINGS", set_ids(released));
        }
        b.var("MAPPING_FILES", "$(foreach p, $(MAPPINGS), $(MAPPINGDIR)/$(p).sssom.tsv)");
        b.var("RELEASED_MAPPING_FILES", "$(foreach p, $(RELEASED_MAPPINGS), $(MAPPINGDIR)/$(p).sssom.tsv)");
    }
    if let Some(bridges) = c.bridges() {
        b.var("BRIDGEDIR", "bridges");
        b.var("BRIDGES", bridges.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(" "));
        b.var("BRIDGE_FILES", "$(foreach b, $(BRIDGES), $(BRIDGEDIR)/$(b).owl)");
    }

    let report_of = |x: &String| if x == "edit" { "$(SRC)".to_string() } else { x.clone() };
    let obo_reports: Vec<String> =
        c.report.report_on.iter().map(|x| format!("{}-obo-report", report_of(x))).collect();
    let align_reports: Vec<String> =
        c.report.report_on.iter().map(|x| format!("{}-align-report", report_of(x))).collect();
    let aligned = c.report.upper_ontology.as_deref().is_some_and(|u| !u.is_empty());
    b.var("OBO_REPORT", obo_reports.join(" "));
    if !(since_1_7 || is_1_5) || aligned {
        b.var("ALIGNMENT_REPORT", align_reports.join(" "));
    }
    b.var("REPORTS", if aligned { "$(OBO_REPORT) $(ALIGNMENT_REPORT)" } else { "$(OBO_REPORT)" });
    b.var("REPORT_FILES", "$(patsubst %, $(REPORTDIR)/%.tsv, $(REPORTS))");
    // Made from the lists of checks and exports when a recipe reads them, so
    // that a repository's own rules that reassign a list (PHIPO keeps two of the
    // checks) change the queries that run. In the `odk-1.7` build the recipes
    // make them, and these variables are not there.
    if !since_1_7 {
        b.var("SPARQL_VALIDATION_QUERIES", format!("$(foreach V,$(SPARQL_VALIDATION_CHECKS),{CHECK_QUERY})"));
        b.var(
            "SPARQL_EXPORTS_ARGS",
            "$(foreach V,$(SPARQL_EXPORTS),-s $(SPARQLDIR)/$(V).sparql $(REPORTDIR)/$(V).tsv)",
        );
    }
    if since_1_7 {
        // Each list names what the configuration has.
        let some = |there: bool, files: &str| if there { format!(" {files}") } else { String::new() };
        let imports = some(group.is_some(), "$(IMPORT_FILES)");
        let subsets = some(c.subset_group.is_some(), "$(SUBSET_FILES)");
        let bridges = some(c.bridges().is_some(), "$(BRIDGE_FILES)");
        b.var(
            "ASSETS",
            format!(
                "$(MAIN_FILES){imports}{}{}{subsets}{}{bridges} $(REPORT_FILES)",
                some(c.use_dosdps, "$(PATTERN_RELEASE_FILES)"),
                some(c.use_translations, "$(TRANSLATION_FILES)"),
                some(c.use_mappings, "$(MAPPING_FILES)"),
            ),
        );
        b.var(
            "RELEASE_ASSETS",
            format!(
                "$(MAIN_FILES){}{subsets}{bridges}{}",
                if group.is_some_and(|g| g.release_imports) { imports.as_str() } else { "" },
                some(c.report.release_reports, "$(REPORT_FILES)"),
            ),
        );
        b.var("CLEANFILES", "$(MAIN_FILES)");
    } else {
        let pattern_files = if c.use_dosdps { "$(PATTERN_RELEASE_FILES) " } else { "" };
        let translation_files = if c.use_translations { "$(TRANSLATION_FILES) " } else { "" };
        b.var(
            "ASSETS",
            format!(
                "$(IMPORT_FILES) $(MAIN_FILES) {pattern_files}{translation_files}$(REPORT_FILES) $(SUBSET_FILES) $(MAPPING_FILES)"
            ),
        );
        let released_imports =
            if group.is_some_and(|g| g.release_imports) { "$(IMPORT_FILES) " } else { "" };
        let released_reports = if c.report.release_reports { " $(REPORT_FILES)" } else { "" };
        let mappings = if is_1_5 && mapping_group.is_some_and(|g| g.release_mappings) { " $(MAPPING_FILES)" } else { "" };
        b.var(
            "RELEASE_ASSETS",
            format!("$(MAIN_FILES) {released_imports}$(SUBSET_FILES){released_reports}{mappings}"),
        );
        b.var("CLEANFILES", "$(MAIN_FILES) $(SRCMERGED) $(EDIT_PREPROCESSED)");
    }
    let mut released =
        format!("$(foreach n,$(RELEASE_ASSETS), {}/$(n))", if is_1_5 { "../.." } else { "$(RELEASEDIR)" });
    if releases_mappings {
        released.push_str(" $(foreach n,$(RELEASED_MAPPINGS), $(RELEASEDIR)/mappings/$(n).sssom.tsv)");
    }
    b.var(c.released_assets(), released);
    b.var("CURRENT_RELEASE", "$(ONTBASE).owl");
    // The tables a run checks with `validate-tsv`: none, or in the `odk-1.7`
    // build a parameter of the run.
    if !since_1_7 {
        b.var("TSV", "");
    }
    let mut tables: Vec<String> = Vec::new();
    if c.use_dosdps {
        tables.extend(c.pipelines().iter().map(|p| format!("$(DOSDP_TSV_FILES_{})", p.id.to_uppercase())));
        let default = "$(DOSDP_TSV_FILES_DEFAULT)".to_string();
        tables.insert(if since_1_7 { 0 } else { tables.len() }, default);
    }
    if !since_1_7 || c.use_dosdps {
        b.var("ALL_TSV_FILES", tables.join(" "));
    }
}

/// The folder a group of the configuration names for its files, or `default`.
fn directory<'a>(stated: Option<&'a Option<String>>, default: &'a str) -> &'a str {
    stated.and_then(Option::as_deref).unwrap_or(default)
}

/// The query a check of `SPARQL_VALIDATION_CHECKS` is, by its name.
const CHECK_QUERY: &str = "$(SPARQLDIR)/$(V)-violation.sparql";

/// The annotation properties every import module keeps, where the configuration
/// strips a module of the others.
fn annotation_properties(b: &mut Build, group: Option<&ImportGroup>) {
    if let Some(g) = group.filter(|g| g.strip_annotation_properties) {
        b.var("ANNOTATION_PROPERTIES", g.annotation_properties.iter().flatten().cloned().collect::<Vec<_>>().join(" "));
    }
}

/// The QC a release must pass: reasoning, the ID policy, the SPARQL checks —
/// and beside them the report ([`reports`]), the OWL 2 DL profile
/// ([`profile_check`]) and that each product is valid RDF/XML
/// ([`rdfxml_checks`]).
fn checks(b: &mut Build, c: &Config) {
    let id = c.id.as_str();
    let since_1_7 = c.is_1_7();
    b.phony(
        "reason_test",
        "$(EDIT_PREPROCESSED)",
        "",
        &[&format!(
            "$(ROBOT) reason --input $< --reasoner {} --equivalent-classes-allowed {} \
             --exclude-tautologies {}{}",
            c.reasoner_named(),
            c.allow_equivalents,
            c.exclude_tautologies,
            if since_1_7 { "" } else { " --output test.owl && rm test.owl" }
        )],
        &[],
    );
    if !c.is_1_5() {
        b.phony(
            "validate_idranges",
            "",
            "",
            &[&format!(
                "if [ -f {id}-idranges.owl ]; then \
                 dicer-cli policy --assume-manchester --show-owlapi-error {id}-idranges.owl ; fi"
            )],
            &[],
        );
    }

    // The edit file is checked with its components, and without them in the
    // `odk-1.5` build.
    let edit = if c.is_1_5() { "$(EDIT_PREPROCESSED)" } else { "$(SRCMERGED)" };
    let on: Vec<String> =
        c.report.sparql_test_on.iter().map(|x| if x == "edit" { edit.to_string() } else { x.clone() }).collect();
    // The checks run where their queries name any, asked as a conditional
    // asks it, so that the plan says the list is one it is written under.
    let (list, queries) = if since_1_7 {
        ("SPARQL_VALIDATION_CHECKS", format!("$(foreach V, $(SPARQL_VALIDATION_CHECKS), {CHECK_QUERY})"))
    } else {
        ("SPARQL_VALIDATION_QUERIES", "$(SPARQL_VALIDATION_QUERIES)".to_string())
    };
    let verify: Vec<String> = if !b.m.holds_text(list) {
        Vec::new()
    } else {
        on.iter().map(|x| format!("$(ROBOT) verify -i {x} --queries {queries} -O $(REPORTDIR)")).collect()
    };
    let verify: Vec<&str> = verify.iter().map(String::as_str).collect();
    b.rule("sparql_test", &on.join(" "), "$(REPORTDIR)", &verify, &[]);

}

/// The check against the OWL 2 DL profile, of any file.
fn profile_check(b: &mut Build, c: &Config) {
    let since_1_7 = c.is_1_7();
    // Merged first: a profile check over a document with unresolved imports
    // reports every imported entity as undeclared.
    let (made_in, check): (&str, &[&str]) = if since_1_7 {
        ("$(REPORTDIR)", &["$(ROBOT) merge -i $< validate-profile --profile DL -o $@ || { cat $@ && exit 1; }"])
    } else {
        (
            "$(REPORTDIR) $(TMPDIR)",
            &[
                "$(ROBOT) merge -i $< convert -f ofn -o $(TMPDIR)/validate.ofn",
                "$(ROBOT) validate-profile --profile DL -i $(TMPDIR)/validate.ofn -o $@ || { cat $@ && exit 1; }",
            ],
        )
    };
    b.rule("$(REPORTDIR)/validate_profile_owl2dl_%.txt", "%", made_in, check, &[]);
    b.precious("$(REPORTDIR)/validate_profile_owl2dl_%.txt");
    b.rule(
        "validate_profile_%",
        "$(REPORTDIR)/validate_profile_owl2dl_%.txt",
        "",
        &[if since_1_7 {
            "@echo \"INFO: $* profile validation completed.\""
        } else {
            "echo \"$* profile validation completed.\""
        }],
        &[],
    );

}

/// The report on each file the configuration lists, and the reports the
/// repository's own queries give.
fn reports(b: &mut Build, c: &Config) {
    let upper = c.id.to_uppercase();
    let id = c.id.as_str();
    let since_1_7 = c.is_1_7();
    // What the report treats as this ontology's own terms.
    let base_iris = match (&c.namespaces, c.report.use_base_iris) {
        (_, false) => String::new(),
        (Some(ns), true) => ns.iter().map(|i| format!("--base-iri {i} ")).collect(),
        (None, true) => format!("--base-iri $(URIBASE)/{upper}_ --base-iri $(URIBASE)/{id} "),
    };
    let report = format!(
        "$(ROBOT) report -i $< $(REPORT_LABEL) $(REPORT_PROFILE_OPTS) --fail-on $(REPORT_FAIL_ON) \
         {base_iris}--print 5 -o $@"
    );
    // The report on the edit file is one on it merged with its components.
    if !since_1_7 || c.report.report_on.iter().any(|x| x == "edit") {
        b.rule("$(REPORTDIR)/$(SRC)-obo-report.tsv", "$(SRCMERGED)", "$(REPORTDIR)", &[&report], &[]);
    }
    b.rule("$(REPORTDIR)/%-obo-report.tsv", "%", "$(REPORTDIR)", &[&report], &[]);
    if let Some(upper) = c.report.upper_ontology.as_deref().filter(|u| !u.is_empty()) {
        let detail = if since_1_7 && c.report.use_base_iris { "--detail BASE-ROOT " } else { "" };
        let input = if since_1_7 { "--input" } else { "-i" };
        let align = format!(
            "$(ROBOT) odk:check-align {input} $< --reasoner $(REASONER) --upper-ontology-iri {upper} \
             {detail}{base_iris}--report-output $@"
        );
        // The `odk-1.7` build aligns the edit file as it stands.
        if !since_1_7 {
            b.rule("$(REPORTDIR)/$(SRC)-align-report.tsv", "$(SRCMERGED)", "$(REPORTDIR)", &[&align], &[]);
        }
        b.rule("$(REPORTDIR)/%-align-report.tsv", "%", "$(REPORTDIR)", &[&align], &[]);
    }
    b.phony("robot_reports", "$(REPORT_FILES)", "", &[], &[]);
    b.phony("all_reports", "custom_reports robot_reports", "", &[], &[]);

    // Which checks of the standard report the repository's own profile leaves out, for
    // whoever asks. The standard profile is a file of the image, which owlmake has the
    // bytes of ([`crate::build::image`]).
    let standard_profile =
        if c.is_1_5() { "/tools/robot_report_profile.txt" } else { "/tools/templates/src/ontology/profile.txt" };
    let missing: &[&str] = match (since_1_7, c.report.custom_profile) {
        (true, true) => &["@odk-helper check-robot-profile"],
        (true, false) => &[],
        (false, true) => &[
            &format!("@cut -f2 \"{standard_profile}\" | sort > $(TMPDIR)/sorted_tsv2.txt"),
            "@cut -f2 \"$(ROBOT_PROFILE)\" | sort > $(TMPDIR)/sorted_tsv1.txt",
            "@comm -23 $(TMPDIR)/sorted_tsv2.txt $(TMPDIR)/sorted_tsv1.txt > $(TMPDIR)/missing.txt",
            "@echo \"Missing tests:\"",
            "@cat $(TMPDIR)/missing.txt",
            "@rm $(TMPDIR)/sorted_tsv1.txt $(TMPDIR)/sorted_tsv2.txt $(TMPDIR)/missing.txt $(TMPDIR)/report_profile_robot.txt",
        ],
        (false, false) => {
            &["echo \"You are not using a custom profile, so you are getting the joy of the latest ROBOT report!\""]
        }
    };
    if !missing.is_empty() {
        b.rule("check_for_robot_updates", "", "", missing, &[]);
    }

    let (list, query) = if since_1_7 {
        (
            "SPARQL_EXPORTS",
            "$(ROBOT) query --input $< --use-graphs true \
             --queries $(foreach V, $(SPARQL_EXPORTS), $(SPARQLDIR)/$(V).sparql) \
             --format tsv --output-dir $(REPORTDIR)",
        )
    } else {
        ("SPARQL_EXPORTS_ARGS", "$(ROBOT) query -f tsv --use-graphs true -i $< $(SPARQL_EXPORTS_ARGS)")
    };
    let exports: &[&str] = if b.m.holds_text(list) { &[query] } else { &[] };
    b.phony("custom_reports", "$(EDIT_PREPROCESSED)", "$(REPORTDIR)", exports, &[]);
}

/// That each main product is a valid RDF/XML document.
fn rdfxml_checks(b: &mut Build, c: &Config) {
    let since_1_7 = c.is_1_7();
    if since_1_7 && !c.ensure_valid_rdfxml {
        return;
    }
    let check = if since_1_7 { "odk-helper check-rdfxml" } else { "check-rdfxml" };
    let readers = if c.extra_rdfxml_checks { "--jena --rdflib " } else { "" };
    b.rule("check_rdfxml_%", "%", "", &[&format!("@{check} {readers}$<")], &[]);
    b.phony(
        if since_1_7 { "check_rdfxml_products" } else { "check_rdfxml_assets" },
        "$(foreach product,$(MAIN_PRODUCTS),check_rdfxml_$(product).owl)",
        "",
        &[],
        &[],
    );
}

/// Publishing a release: copy the release files to the repository root, and the
/// comparison against the release currently published.
fn release(b: &mut Build, c: &Config) {
    let since_1_7 = c.is_1_7();
    if c.is_1_5() {
        odk_1_5::prepared_releases(b, c);
        b.phony("release_diff", "$(REPORTDIR)/release-diff.md", "", &[], &[]);
        published_release(b, c);
        return;
    }
    let done: &[&str] = if since_1_7 {
        &[
            "@echo \"INFO: Release files are now in $(RELEASEDIR); now you should commit,\"",
            "@echo \"      push and make release on your Git hosting site.\"",
        ]
    } else {
        // One message, which runs on across the blanks that indent its
        // second half.
        &[concat!(
            "@echo \"Release files are now in $(RELEASEDIR) - now you should commit, push and make a release ",
            "        on your git hosting site such as GitHub or GitLab\"",
        )]
    };
    let recipe = [&["$(MAKE) copy_release_files", "rm -f $(CLEANFILES)"], done].concat();
    b.phony("prepare_release", "all_odk", "", &recipe, &[]);
    b.phony(
        "prepare_release_fast",
        "",
        "",
        &[if since_1_7 {
            "$(MAKE_FAST) prepare_release"
        } else {
            "$(MAKE) prepare_release IMP=false PAT=false MIR=false COMP=false"
        }],
        &[],
    );
    let mut copy = vec!["rsync -R $(RELEASE_ASSETS) $(RELEASEDIR)"];
    if c.sssom_mappingset_group.as_ref().is_some_and(|g| !g.released().is_empty()) {
        copy.push("mkdir -p $(RELEASEDIR)/mappings");
        copy.push("cp -rf $(RELEASED_MAPPING_FILES) $(RELEASEDIR)/mappings");
    }
    b.phony("copy_release_files", "", "", &copy, &[]);
    b.phony("show_release_assets", "", "", &[&format!("@echo $({})", c.released_assets())], &[]);
    b.phony("release_diff", "$(REPORTDIR)/release-diff.md", "", &[], &[]);
    published_release(b, c);
}

/// The release currently published, and how this one differs from it.
fn published_release(b: &mut Build, c: &Config) {
    b.rule("$(TMPDIR)/current-release.owl", "", "", &["wget $(CURRENT_RELEASE) -O $@"], &[]);
    b.rule(
        "$(REPORTDIR)/release-diff.md",
        "$(ONT).owl $(TMPDIR)/current-release.owl",
        "",
        &[if c.is_1_7() {
            "$(ROBOT) diff --left $(TMPDIR)/current-release.owl --right $(ONT).owl \
             --labels true --format markdown --output $@"
        } else {
            "$(ROBOT) diff --labels true --left $(TMPDIR)/current-release.owl --right $(ONT).owl -f markdown -o $@"
        }],
        &[],
    );
}

/// Publishing a release on the repository's host.
fn publishing(b: &mut Build, c: &Config) {
    if c.is_1_7() {
        // With the host's own command-line client, where the configuration names
        // the host. GitHub is the one there is a rule for.
        if c.public_release == "github" {
            b.var("GHVERSION", "v$(VERSION)");
        }
        let unset = format!("@echo \"       public release workflow {}\"", super::makefile::published_under());
        let recipe: &[&str] = if c.public_release == "github" {
            &[
                "@echo \"Pushing public release $(GHVERSION) to GitHub...\"",
                "@echo \"Assets to be pushed:\"",
                "@ls -alt $(RELEASED_ASSETS)",
                "@gh release create $(GHVERSION) --title \"$(VERSION) Release\" --generate-notes $(RELEASED_ASSETS)",
            ]
        } else {
            &[
                "@echo \"ERROR: No release management system configured (or system unsupported).\"",
                "@echo \"       Fix your configuration or override this target with a custom\"",
                &unset,
                "@false",
            ]
        };
        b.phony("public_release", "", "", recipe, &[]);
        return;
    }
    if c.public_release != "none" {
        b.var(
            "RELEASEFILES",
            match &c.public_release_assets {
                Some(files) => files.join(" "),
                None => "$(ASSETS)".to_string(),
            },
        );
        b.var("TAGNAME", "v$(TODAY)");
    }
    if c.public_release == "github_curl" {
        // Through the host's API: find or create the release, then upload each file.
        b.var("USER", "unknown");
        b.var("GH_ASSETS", "$(patsubst %, $(TMPDIR)/gh_release_asset_%.txt, $(RELEASEFILES))");
        b.var("GITHUB_REPO", format!("{}/{}", c.github_org, c.repo));
        b.rule(
            "$(TMPDIR)/release_get.txt",
            "",
            "$(TMPDIR)",
            &["curl -s https://api.github.com/repos/${GITHUB_REPO}/releases/tags/${TAGNAME} > $@"],
            &[],
        );
        b.rule(
            "$(TMPDIR)/release_op.txt",
            "$(TMPDIR)/release_get.txt",
            "$(TMPDIR)",
            &[
                "$(eval RELEASEID=$(shell cat $(TMPDIR)/release_get.txt | jq '.id'))",
                "if ! [ \"$(RELEASEID)\" -eq \"$(RELEASEID)\" ] ; then \
                 curl -s -X POST \
                 https://api.github.com/repos/${GITHUB_REPO}/releases \
                 -H 'Accept: */*' \
                 -H 'Content-Type: application/json' \
                 -u ${USER} \
                 -d '{ \"tag_name\": \"${TAGNAME}\", \"target_commitish\": \"master\", \"name\": \"${TAGNAME}\", \"body\": \"Ontology release ${TODAY}\", \"draft\": false, \"prerelease\": false }' > $@; \
                 else \
                 cp $< $@; \
                 fi;",
            ],
            &[],
        );
        b.rule(
            "$(TMPDIR)/gh_release_id.txt",
            "$(TMPDIR)/release_op.txt",
            "$(TMPDIR)",
            &["echo $(shell cat $(TMPDIR)/release_op.txt | jq '.id') > $@;"],
            &[],
        );
        b.rule(
            "$(TMPDIR)/gh_release_asset_%.txt",
            "$(TMPDIR)/gh_release_id.txt %",
            "$(TMPDIR)",
            &["curl -X POST \
               \"https://uploads.github.com/repos/${GITHUB_REPO}/releases/$(shell cat $(TMPDIR)/gh_release_id.txt)/assets?name=$*&label=$*\" \
               --data-binary @$* \
               -u ${USER} \
               -H 'Accept: */*' \
               -H 'Cache-Control: no-cache' \
               -H 'Connection: keep-alive' \
               -H 'Content-Type: application/octet-stream' > $@"],
            &[],
        );
        b.rule("public_release", "$(TMPDIR)/gh_release_id.txt $(GH_ASSETS)", "$(TMPDIR)", &[], &[]);
    }
    if c.public_release == "github_python" {
        b.var("GITHUB_RELEASE_PYTHON", "make-release-assets.py");
        b.phony(
            "public_release",
            "",
            "",
            &["ls -alt $(ASSETS)", "$(GITHUB_RELEASE_PYTHON) --release $(TAGNAME) $(RELEASEFILES)"],
            &[],
        );
    } else {
        // With the host's own command-line client.
        b.var("GHVERSION", "v$(VERSION)");
        b.phony(
            "public_release",
            "",
            "",
            &[
                "@test $(GHVERSION)",
                "ls -alt $(RELEASE_ASSETS_AFTER_RELEASE)",
                "gh release create $(GHVERSION) --title \"$(VERSION) Release\" --draft $(RELEASE_ASSETS_AFTER_RELEASE) --generate-notes",
            ],
            &[],
        );
    }
}

/// The term lists the import modules and the simple artefact are cut against,
/// each derived from the edit file merged with its components.
fn seeds(b: &mut Build, c: &Config) {
    b.rule(
        "$(EDIT_PREPROCESSED)",
        "$(SRC)",
        "",
        &["$(ROBOT) convert --input $< --format ofn --output $@"],
        &[],
    );
    let (is_1_5, since_1_7) = (c.is_1_5(), c.is_1_7());
    let merged = if is_1_5 {
        "merge  $(patsubst %, -i %, $(OTHER_SRC)) -o $@"
    } else if since_1_7 {
        "merge $(foreach src, $(OTHER_SRC), --input $(src)) convert --format ofn --output $@"
    } else {
        "merge $(foreach src, $(OTHER_SRC), --input $(src)) --output $@"
    };
    b.rule(
        "$(SRCMERGED)",
        "$(EDIT_PREPROCESSED) $(OTHER_SRC)",
        "",
        &[&format!("$(ROBOT) remove --input $< --select imports --trim false {merged}")],
        &[],
    );
    // The terms a file refers to, each once.
    let terms_of_a_file =
        "$(ROBOT) query -f csv -i $< --query ../sparql/terms.sparql $@.tmp && cat $@.tmp | sort | uniq >  $@";
    // Import modules are cut against everything the edit file and its components
    // refer to; a repository with no imports has no use for that list.
    if c.scans_signature() {
        b.rule(
            "$(PRESEED)",
            "$(SRCMERGED)",
            if since_1_7 { "$(TMPDIR)" } else { "" },
            &[if is_1_5 {
                terms_of_a_file
            } else {
                "$(ROBOT) query --input $< --format --csv --query $(SPARQLDIR)/terms.sparql $@"
            }],
            &[],
        );
    }
    // The seed is everything the modules must cover beyond their own term lists:
    // what the edit file refers to, what the patterns refer to, and what the
    // repository's own import table lists.
    if is_1_5 {
        b.rule(
            "$(IMPORTSEED)",
            "$(ALLSEED)",
            "$(TMPDIR)",
            &["if [ $(IMP) = true ]; then cat $(ALLSEED) | sort | uniq > $@; fi"],
            &[],
        );
    } else if c.scans_signature() || c.use_custom_import_module {
        let mut from: Vec<&str> = Vec::new();
        if c.scans_signature() {
            from.push("$(PRESEED)");
            if c.use_dosdps {
                from.push("$(TMPDIR)/all_pattern_terms.txt");
            }
        }
        if c.use_custom_import_module {
            from.push("$(IMPORT_MODULE_SIGNATURE)");
        }
        b.rule("$(IMPORTSEED)", &from.join(" "), "$(TMPDIR)", &["cat $^ | sort | uniq > $@"], &[]);
    }
    if !since_1_7 {
        b.rule(
            "$(ONTOLOGYTERMS)",
            "$(SRCMERGED)",
            "",
            &["$(ROBOT) query -f csv -i $< --query ../sparql/$(ONT)_terms.sparql $@"],
            &[],
        );
    }
    // Terms listed in a table of the repository's own, imported as a module that
    // is built from the table and seeds the other modules.
    if c.use_custom_import_module && since_1_7 {
        // The module and its seed are made by one command.
        b.m.add_rule(Rule {
            targets: b.words("$(IMPORT_MODULE_SIGNATURE) $(IMPORT_MODULE)"),
            prereqs: b.words("$(IMPORT_MODULE_TEMPLATE)"),
            order_only: b.words("$(TMPDIR)"),
            recipe: vec![format!(
                "$(ROBOT) template --template $< --ontology-iri \"$(ONTBASE)/external_import.owl\" \
                 convert --format {} --output $(IMPORT_MODULE) \
                 query --format csv --query $(SPARQLDIR)/terms.sparql $(IMPORT_MODULE_SIGNATURE)",
                c.import_component_format
            )],
            grouped: true,
            ..Default::default()
        });
    } else if c.use_custom_import_module {
        let context = if c.use_context { "--add-prefixes $(CONTEXT_FILE) " } else { "" };
        b.rule(
            "$(IMPORT_MODULE)",
            "$(IMPORT_MODULE_TEMPLATE)",
            "$(TMPDIR)",
            &[&format!(
                "$(ROBOT) template --template $< {context}\
                 --ontology-iri \"$(ONTBASE)/external_import.owl\" \
                 convert -f {} --output $@",
                c.import_component_format
            )],
            &[],
        );
        b.rule(
            "$(IMPORT_MODULE_SIGNATURE)",
            "$(IMPORT_MODULE)",
            "$(TMPDIR)",
            &[terms_of_a_file],
            &[],
        );
    }
    // The ontology's own terms and what they need, which only the artefacts cut
    // down to them read.
    if !c.cuts_to_own_terms() {
        return;
    }
    if since_1_7 {
        b.rule(
            "$(SIMPLESEED)",
            "$(SRCMERGED)",
            "",
            &[
                &format!(
                    "$(ROBOT) query --input $< --format csv \
                     --query $(SPARQLDIR)/simple-seed.sparql $@.1.tmp \
                     --query $(SPARQLDIR)/{}_terms.sparql $@.2.tmp",
                    c.id
                ),
                "cat $@.1.tmp $@.2.tmp | sort | uniq > $@",
                "echo \"http://www.geneontology.org/formats/oboInOwl#SubsetProperty\" >> $@",
                "echo \"http://www.geneontology.org/formats/oboInOwl#SynonymTypeProperty\" >> $@",
            ],
            &[],
        );
        return;
    }
    b.rule(
        "$(SIMPLESEED)",
        "$(SRCMERGED) $(ONTOLOGYTERMS)",
        "",
        &["$(ROBOT) query -f csv -i $< --query ../sparql/simple-seed.sparql $@.tmp &&\
           cat $@.tmp $(ONTOLOGYTERMS) | sort | uniq >  $@ &&\
           echo \"http://www.geneontology.org/formats/oboInOwl#SubsetProperty\" >> $@ &&\
           echo \"http://www.geneontology.org/formats/oboInOwl#SynonymTypeProperty\" >> $@"],
        &[],
    );
}

/// The recipe that turns a mirror into a module of `kind`. `terms` names the
/// module's committed term list and `own` the extra properties and namespaces a
/// product of its own brings; the group's one rule has neither.
fn module_recipe(
    g: &ImportGroup,
    standard: StandardBuild,
    uribase: &str,
    kind: &str,
    terms: &str,
    own: Option<&ImportProduct>,
) -> Vec<String> {
    let normalize = format!("normalize --base-iri {uribase} --subset-decls true --synonym-decls true");
    let own_properties: String = own
        .map(|p| p.annotation_properties.iter().flatten().map(|a| format!("--term {a} ")).collect())
        .unwrap_or_default();
    let kept = format!(
        "remove $(foreach p, $(ANNOTATION_PROPERTIES), --term $(p)) {own_properties}\
         --term-file {terms} $(T_IMPORTSEED) --select complement"
    );
    // A product's own namespaces, or the one its id implies.
    let external = match own {
        Some(p) => format!(
            "remove --axioms external --preserve-structure false --trim false {}",
            p.base_iris.iter().flatten().map(|i| format!("--base-iri {i} ")).collect::<String>()
        ),
        None => "remove --base-iri $(OBOBASE)\"/$(shell echo $* | tr a-z A-Z)_\" \
                 --axioms external --preserve-structure false --trim false"
            .to_string(),
    };
    let extract = |individuals: Option<&str>, method: &str| {
        let individuals = individuals.map(|i| format!("--individuals {i} ")).unwrap_or_default();
        format!(
            "extract --term-file {terms} $(T_IMPORTSEED) --force true \
             --copy-ontology-annotations true {individuals}--method {method}"
        )
    };
    let open = "$(ROBOT) annotate --input $< --remove-annotations normalize --add-source true";
    match kind {
        "slme" => {
            let (individuals, method) = match own {
                Some(p) => (p.slme_individuals.clone(), p.module_type_slme.clone()),
                None => (Some(g.slme_individuals.clone()), Some(g.module_type_slme.clone())),
            };
            let strip = if g.strip_annotation_properties {
                format!("{kept} --select annotation-properties ")
            } else {
                String::new()
            };
            vec![format!(
                "{open} {} {strip}{normalize} repair --merge-axiom-annotations true $(ANNOTATE_CONVERT_FILE)",
                extract(individuals.as_deref(), method.as_deref().unwrap_or("BOT"))
            )]
        }
        "minimal" => {
            let select = if own.is_some() && standard == StandardBuild::Odk1_6 {
                "classes individual annotation-properties"
            } else {
                "classes individuals annotation-properties"
            };
            vec![format!(
                "{open} {} {external} {normalize} repair --merge-axiom-annotations true \
                 {kept} --select \"{select}\" $(ANNOTATE_CONVERT_FILE)",
                extract(None, "BOT")
            )]
        }
        "mirror" => vec![format!(
            "$(ROBOT) annotate --input $< --remove-annotations {normalize} --add-source true \
             repair --merge-axiom-annotations true $(ANNOTATE_CONVERT_FILE)"
        )],
        "filter" => match own {
            Some(_) => vec![format!(
                "{open} {} {external} {kept} {normalize} \
                 repair --merge-axiom-annotations true $(ANNOTATE_CONVERT_FILE)",
                extract(None, "BOT")
            )],
            None => vec![format!(
                "$(ROBOT) merge --input $< annotate --remove-annotations normalize --add-source true \
                 {external} {kept} {normalize} \
                 repair --merge-axiom-annotations true $(ANNOTATE_CONVERT_FILE)"
            )],
        },
        _ => unreachable!("module kind `{kind}` passed Config::check"),
    }
}

/// A rule that can only say it has to be written: the configuration declares
/// this the repository's own to build.
fn must_be_overridden(what: &str, key: &str) -> Vec<String> {
    vec![
        format!("@echo \"ERROR: You have configured {what};\""),
        format!("@echo \"       This rule {}\"", super::makefile::stated_under(key)),
        "@false".to_string(),
    ]
}

/// The import modules: one per import, each cut from its mirror according to its
/// kind — or, with base merging, a single module cut from every mirror merged.
fn imports(b: &mut Build, c: &Config) {
    if c.is_1_5() {
        odk_1_5::modules(b, c);
        return;
    }
    // With no import group there are no modules, but the switch and the refresh
    // commands are part of every build.
    let Some(g) = c.import_group.as_ref() else {
        if b.switch("IMP") && c.is_1_7() {
            b.precious("$(IMPORTDIR)/%_import.owl");
        }
        refresh_targets(b, c);
        return;
    };
    let since_1_7 = c.is_1_7();
    let uribase = c.uribase.as_str();
    let id = c.id.as_str();
    fn lines(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    if b.switch("IMP") {
        if since_1_7 {
            annotation_properties(b, Some(g));
        }
        if g.use_base_merging {
            // In the `odk-1.7` build, those of the products merged, one by one.
            let terms = |p: &ImportProduct| format!("$(IMPORTDIR)/{}_terms.txt", p.id);
            b.var(
                "ALL_TERMS",
                if since_1_7 {
                    g.merged().map(terms).collect::<Vec<_>>().join(" ")
                } else {
                    "$(foreach imp, $(IMPORTS), $(IMPORTDIR)/$(imp)_terms.txt)".to_string()
                },
            );
            let recipe = if g.module_type == "slme" {
                let excluded: String = g
                    .exclude_iri_patterns
                    .iter()
                    .flatten()
                    .map(|p| format!("remove --select \"{p}\" "))
                    .collect();
                let strip = if g.strip_annotation_properties {
                    "remove $(foreach p, $(ANNOTATION_PROPERTIES), --term $(p)) \
                     $(foreach f, $(ALL_TERMS), --term-file $(f)) $(T_IMPORTSEED) \
                     --select complement --select annotation-properties "
                } else {
                    ""
                };
                vec![format!(
                    "$(ROBOT) merge --input $< {excluded}\
                     extract $(foreach f, $(ALL_TERMS), --term-file $(f)) $(T_IMPORTSEED) \
                     --force true --copy-ontology-annotations false \
                     --individuals {} --method {} {strip}\
                     normalize --base-iri {uribase} --subset-decls true --synonym-decls true \
                     repair --merge-axiom-annotations true $(ANNOTATE_CONVERT_FILE)",
                    g.slme_individuals, g.module_type_slme
                )]
            } else {
                must_be_overridden("the merged import as a custom module", "imports")
            };
            b.rule(
                "$(IMPORTDIR)/merged_import.owl",
                "$(MIRRORDIR)/merged.owl $(ALL_TERMS) $(IMPORTSEED)",
                "",
                &lines(&recipe),
                &["IMP"],
            );
        } else {
            // The group's one rule, for every product of the group's kind…
            let (needs, recipe) = match g.module_type.as_str() {
                "mirror" => (
                    "$(MIRRORDIR)/%.owl",
                    module_recipe(g, c.standard, uribase, "mirror", "", None),
                ),
                "custom" => (
                    "$(MIRRORDIR)/%.owl",
                    must_be_overridden("the default module type to be custom", "imports"),
                ),
                kind => (
                    "$(MIRRORDIR)/%.owl $(IMPORTDIR)/%_terms.txt $(IMPORTSEED)",
                    module_recipe(g, c.standard, uribase, kind, "$(IMPORTDIR)/$*_terms.txt", None),
                ),
            };
            b.rule("$(IMPORTDIR)/%_import.owl", needs, "", &lines(&recipe), &["IMP"]);
        }
        if since_1_7 || !g.use_base_merging {
            b.precious("$(IMPORTDIR)/%_import.owl");
        }

        // …and a rule of its own for each product that is not. The merged module
        // stands alone in the `odk-1.6` build.
        for p in g.products.iter().filter(|p| g.is_special(p, c.standard) && (since_1_7 || !g.use_base_merging)) {
            let large = p.is_large;
            if large && !b.switch_within("IMP", "IMP_LARGE") {
                continue;
            }
            let guards: &[&str] = if large { &["IMP", "IMP_LARGE"] } else { &["IMP"] };
            let target = format!("$(IMPORTDIR)/{}_import.owl", p.id);
            let mirror = format!("$(MIRRORDIR)/{}.owl", p.id);
            let terms = format!("$(IMPORTDIR)/{}_terms.txt", p.id);
            let (needs, recipe) = match p.kind() {
                "mirror" => (mirror, module_recipe(g, c.standard, uribase, "mirror", "", Some(p))),
                "custom" => (
                    if p.mirror_type.as_deref() == Some("no_mirror") { String::new() } else { mirror },
                    must_be_overridden(&format!("{} as a custom module", p.id), "imports"),
                ),
                // The people the ontology names by ORCID: in every annotation, or
                // in those of the properties a repository's own rules list.
                "orcidio" => {
                    b.var("ORCIDIO_PROPERTIES", "");
                    let recipe = format!(
                        "$(ROBOT) odk:extract-orcids --input $(SRCMERGED) --orcid-file {mirror} \
                         $(foreach p, $(ORCIDIO_PROPERTIES), --property $(p)) $(ANNOTATE_CONVERT_FILE)"
                    );
                    (format!("$(SRCMERGED) {mirror}"), vec![recipe])
                }
                kind => (
                    format!("{mirror} {terms} $(IMPORTSEED)"),
                    module_recipe(g, c.standard, uribase, kind, &terms, Some(p)),
                ),
            };
            b.rule(&target, &needs, "", &lines(&recipe), guards);
        }
        if g.export_obo {
            b.rule(
                "$(IMPORTDIR)/%_import.obo",
                "$(IMPORTDIR)/%_import.owl",
                "",
                &["$(ROBOT) convert --input $< --check false --format obo --output $@"],
                &["IMP"],
            );
        }
    }

    refresh_targets(b, c);
}

/// Rebuilding the modules on request, with or without fetching their mirrors.
fn refresh_targets(b: &mut Build, c: &Config) {
    b.phony(
        "refresh-imports",
        "",
        "",
        &["$(MAKE) IMP=true MIR=true PAT=false IMP_LARGE=true clean all_imports"],
        &[],
    );
    b.phony(
        "no-mirror-refresh-imports",
        "",
        "",
        &["$(MAKE) --assume-new=$(SRC) \
           $(foreach imp,$(IMPORTS),--assume-new=$(IMPORTDIR)/$(imp)_terms.txt) \
           IMP=true MIR=false PAT=false IMP_LARGE=true all_imports"],
        &[],
    );
    b.phony(
        "refresh-imports-excluding-large",
        "",
        "",
        &["$(MAKE) IMP=true MIR=true PAT=false IMP_LARGE=false clean all_imports"],
        &[],
    );
    // One module at a time: none where all of them are one, though the `odk-1.6`
    // build has the commands all the same.
    let since_1_7 = c.is_1_7();
    let merged_alone = |g: &ImportGroup| {
        g.use_base_merging && !g.products.iter().any(|p| g.is_special(p, c.standard))
    };
    if since_1_7 && c.import_group.as_ref().is_some_and(merged_alone) {
        return;
    }
    let mut refresh = vec![
        "$(MAKE) --assume-new=$(SRC) --assume-new=$(IMPORTDIR)/$*_terms.txt \
         IMP=true IMP_LARGE=true MIR=true PAT=false $(IMPORTDIR)/$*_import.owl",
    ];
    if since_1_7 {
        // What is known of the last download goes, so that it is made again.
        refresh.insert(0, "rm -f $(TMPDIR)/download-mirror-$*.owl.info");
    }
    b.phony("refresh-%", "", "", &refresh, &[]);
    b.phony(
        "no-mirror-refresh-%",
        "",
        "",
        &["$(MAKE) --assume-new=$(SRC) --assume-new=$(IMPORTDIR)/$*_terms.txt \
           IMP=true IMP_LARGE=true MIR=false PAT=false $(IMPORTDIR)/$*_import.owl"],
        &[],
    );
}

/// Files merged into the release whole. One built from templates has its own
/// rule; any other is kept as committed, and created empty if it is missing.
fn components(b: &mut Build, c: &Config) {
    if c.components.is_none() {
        return;
    }
    let since_1_7 = c.is_1_7();
    if c.is_1_5() {
        odk_1_5::components(b, c);
        return;
    }
    if !b.switch("COMP") {
        return;
    }
    let g = &["COMP"];
    b.rule(
        "$(COMPONENTSDIR)/%.owl",
        "$(TMPDIR)/stamp-component-%.owl",
        "$(COMPONENTSDIR)",
        &["test -f $@ || touch $@"],
        g,
    );
    b.precious("$(COMPONENTSDIR)/%.owl");
    b.rule("$(TMPDIR)/stamp-component-%.owl", "", "$(TMPDIR)", &["touch $@"], g);
    b.precious("$(TMPDIR)/stamp-component-%.owl");

    for p in c.component_products() {
        let file = p.filename.as_str();
        let target = format!("$(COMPONENTSDIR)/{file}");
        let stamp = format!("$(TMPDIR)/stamp-component-{file}");
        if let Some(source) = &p.source {
            // Fetched, and replaced only when what was fetched has changed.
            if !b.switch_within("COMP", "MIR") {
                continue;
            }
            let guards = &["COMP", "MIR"];
            let own_axioms = if p.make_base {
                format!(
                    "remove {}--axioms external --preserve-structure false --trim false ",
                    p.base_iris.iter().flatten().map(|i| format!("--base-iri {i} ")).collect::<String>()
                )
            } else {
                String::new()
            };
            if since_1_7 {
                let download = format!("download-component-{file}");
                b.phony(
                    &download,
                    "",
                    "$(TMPDIR)",
                    &[&format!("@odk-helper download --output $(TMPDIR)/$@ --reference {target} {source}")],
                    guards,
                );
                b.rule(
                    &target,
                    &format!("{stamp} {download}"),
                    "",
                    &[&format!(
                        "@if [ -f $(TMPDIR)/{download} ]; then \
                         $(ROBOT) merge --input $(TMPDIR)/{download} {own_axioms}$(ANNOTATE_CONVERT_FILE) ; fi"
                    )],
                    guards,
                );
                b.precious(&target);
                continue;
            }
            let download = format!("component-download-{file}");
            b.phony(
                &download,
                "",
                "$(TMPDIR)",
                &[&format!(
                    "$(ROBOT) merge -I {source} {own_axioms}\
                     annotate --annotation owl:versionInfo $(VERSION) --output $(TMPDIR)/$@.owl"
                )],
                guards,
            );
            b.rule(
                &target,
                &format!("{download} {stamp}"),
                "",
                &[&format!(
                    "@if cmp -s $(TMPDIR)/{download}.owl $(TMPDIR)/{download}.tmp.owl ; then \
                     echo \"Component identical.\" ; \
                     else \
                     echo \"Component different, updating.\" && \
                     cp $(TMPDIR)/{download}.owl $(TMPDIR)/{download}.tmp.owl && \
                     $(ROBOT) annotate --input $(TMPDIR)/{download}.owl \
                     --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) \
                     --output $@ ; \
                     fi"
                )],
                guards,
            );
            b.precious(&target);
        } else if p.use_template {
            let templates: Vec<String> =
                p.templates.iter().flatten().map(|t| format!("$(TEMPLATEDIR)/{t}")).collect();
            let args: Vec<String> = templates.iter().map(|t| format!("--template {t}")).collect();
            let templates = templates.join(" ");
            b.rule(
                &target,
                &if since_1_7 { format!("{stamp} {templates}") } else { format!("{templates} {stamp}") },
                "",
                &[&format!(
                    "$(ROBOT) template {} {} $(ANNOTATE_CONVERT_FILE)",
                    p.template_options.as_deref().unwrap_or(""),
                    args.join(" ")
                )],
                g,
            );
            b.precious(&target);
        } else if p.use_mappings {
            let sets: Vec<String> =
                p.mappings.iter().flatten().map(|m| format!("$(MAPPINGDIR)/{m}")).collect();
            let args: Vec<String> = sets.iter().map(|m| format!("--sssom {m}")).collect();
            let sets = sets.join(" ");
            // The address of the vocabulary, as each build has it.
            let scheme = if since_1_7 { "https" } else { "http" };
            b.rule(
                &target,
                &if since_1_7 { format!("{stamp} {sets}") } else { format!("{sets} {stamp}") },
                "",
                &[&format!(
                    "$(ROBOT) --add-prefix 'sssom: https://w3id.org/sssom/' \
                     --add-prefix 'semapv: {scheme}://w3id.org/semapv/vocab/' \
                     sssom:inject {} --create --direct $(ANNOTATE_CONVERT_FILE)",
                    args.join(" ")
                )],
                g,
            );
            b.precious(&target);
        }
    }
}

/// Rebuilding the components on request, with or without fetching anything.
/// They are there only while components are built, and always in the `odk-1.7`
/// build.
fn component_commands(b: &mut Build, c: &Config) {
    let since_1_7 = c.is_1_7();
    if c.is_1_5() && c.components.is_some() {
        odk_1_5::component_commands(b);
        return;
    }
    if c.components.is_none() || !since_1_7 && !b.switch("COMP") {
        return;
    }
    let g: &[&str] = if since_1_7 { &[] } else { &["COMP"] };
    let stamps: Vec<String> = c
        .component_products()
        .iter()
        .map(|p| format!("--assume-new=$(TMPDIR)/stamp-component-{}", p.filename))
        .collect();
    let stamps = stamps.join(" ");
    b.phony("all_components", "$(OTHER_SRC)", "", &[], g);
    b.phony(
        "recreate-components",
        "",
        "",
        &[&format!("$(MAKE) {stamps} COMP=true IMP=false MIR=true PAT=true all_components")],
        g,
    );
    b.phony(
        "no-mirror-recreate-components",
        "",
        "",
        &[&format!("$(MAKE) {stamps} COMP=true IMP=false MIR=false PAT=true all_components")],
        g,
    );
    let mut recreate = vec![
        "$(MAKE) --assume-new=$(TMPDIR)/stamp-component-$*.owl \
         COMP=true IMP=false MIR=true PAT=true $(COMPONENTSDIR)/$*.owl",
    ];
    if since_1_7 {
        // What is known of the last download goes, so that it is made again.
        recreate.insert(0, "rm -f $(TMPDIR)/download-component-$*.owl.info");
    }
    b.phony("recreate-%", "", "", &recreate, g);
    b.phony(
        "no-mirror-recreate-%",
        "",
        "",
        &["$(MAKE) --assume-new=$(TMPDIR)/stamp-component-$*.owl \
           COMP=true IMP=false MIR=false PAT=true $(COMPONENTSDIR)/$*.owl"],
        g,
    );
}

/// Each import's upstream ontology, fetched and kept unless it has changed.
fn mirrors(b: &mut Build, c: &Config) {
    if c.is_1_5() {
        for flag in ["IMP", "MIR", "IMP_LARGE"] {
            b.var(flag, odk_1_5::ON);
        }
    }
    if !b.switch("MIR") {
        if c.is_1_5() {
            b.rule(
                "$(MIRRORDIR)/%.owl",
                "",
                "",
                &["@echo \"Not refreshing $@ because the mirrorring pipeline is disabled (MIR=$(MIR)).\""],
                &["MIR"],
            );
        }
        return;
    }
    let no_group = ImportGroup::empty();
    let g = c.import_group.as_ref().unwrap_or(&no_group);
    if c.is_1_7() {
        for p in g.products.iter().filter(|p| p.mirror_type.as_deref() != Some("no_mirror")) {
            downloaded_mirror(b, g, p);
        }
        merged_mirror(b, c, g);
        return;
    }
    let curl = format!(
        "--retry {} --max-time {}",
        g.mirror_retry_download, g.mirror_max_time_download
    );
    for p in &g.products {
        let id = p.id.as_str();
        let large = p.is_large;
        let mirror = format!("mirror-{id}");
        // What the switch of the large imports turns off is the fetching alone.
        if p.mirror_type.as_deref() != Some("no_mirror") {
            b.call_phony(&mirror, &["MIR"]);
            b.precious(&format!("$(MIRRORDIR)/{id}.owl"));
        }
        let guards: &[&str] = if large { &["MIR", "IMP_LARGE"] } else { &["MIR"] };
        if large && !b.switch_within("MIR", "IMP_LARGE") {
            if c.is_1_5() {
                let left = format!(
                    "@echo \"Not refreshing {id} because refreshing large imports is disabled (IMP_LARGE=$(IMP_LARGE)).\""
                );
                b.rule(&mirror, "", "", &[&left], guards);
            }
            continue;
        }
        // The mirror is the ontology as published, or only what is its own.
        let namespaces = p.namespaces();
        let keep = |input: &str| {
            if p.mirrors_base() {
                format!(
                    "$(ROBOT) remove {input} {namespaces}--axioms external --preserve-structure false --trim false -o $(TMPDIR)/$@.owl"
                )
            } else {
                format!("$(ROBOT) convert {input} -o $(TMPDIR)/$@.owl")
            }
        };
        let fetch = |url: &str, to: &str| format!("curl -L {url} --create-dirs -o {to} {curl}");
        let recipe = if let Some(from) = &p.mirror_from {
            Some(keep(&format!("-I {from}")))
        } else if p.use_base && p.use_gzipped {
            let gz = format!("$(MIRRORDIR)/{id}-base.owl.gz");
            Some(format!(
                "{} && {}",
                fetch(&format!("$(OBOBASE)/{id}/{id}-base.owl.gz"), &gz),
                keep(&format!("-i {gz}"))
            ))
        } else if p.use_base {
            let download = format!("$(TMPDIR)/{id}-download.owl");
            Some(format!(
                "{} && $(ROBOT) convert -i {download} -o $(TMPDIR)/$@.owl",
                fetch(&format!("$(OBOBASE)/{id}/{id}-base.owl"), &download)
            ))
        } else if p.use_gzipped {
            let gz = format!("$(MIRRORDIR)/{id}.owl.gz");
            Some(format!(
                "{} && {}",
                fetch(&format!("$(OBOBASE)/{id}.owl.gz"), &gz),
                keep(&format!("-i {gz}"))
            ))
        } else {
            match p.mirror_type.as_deref() {
                Some("custom") => {
                    b.rule(
                        &format!("$(MIRRORDIR)/{id}.owl"),
                        "",
                        "",
                        &[&format!(
                            "echo \"ERROR: You have configured your default mirror type to be custom; \
                             this behavior {}\" && false",
                            super::makefile::stated_under("imports")
                        )],
                        guards,
                    );
                    None
                }
                Some("no_mirror") => None,
                _ => {
                    let download = format!("$(TMPDIR)/{id}-download.owl");
                    Some(format!(
                        "{} && {}",
                        fetch(&format!("$(OBOBASE)/{id}.owl"), &download),
                        keep(&format!("-i {download}"))
                    ))
                }
            }
        };
        if let Some(recipe) = recipe {
            b.rule(&mirror, "", "$(TMPDIR)", &[&recipe], guards);
        }
    }
    merged_mirror(b, c, g);
    b.rule(
        "$(MIRRORDIR)/%.owl",
        "mirror-%",
        "$(MIRRORDIR)",
        &["if [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then \
           echo \"Mirror identical, ignoring.\"; else echo \"Mirrors different, updating.\" && \
           cp $(TMPDIR)/mirror-$*.owl $@; fi; fi"],
        &["MIR"],
    );
}

/// A mirror of the `odk-1.7` build: the ontology is fetched where the server has
/// another than the mirror was made from, and the mirror made from what was
/// fetched, if anything was.
fn downloaded_mirror(b: &mut Build, g: &ImportGroup, p: &ImportProduct) {
    let id = p.id.as_str();
    let mirror = format!("$(MIRRORDIR)/{id}.owl");
    let download = format!("download-mirror-{id}");
    let zipped = if p.use_gzipped { ".gz" } else { "" };
    let from = match (&p.mirror_from, &p.use_variant) {
        (Some(from), _) => from.clone(),
        (None, Some(variant)) => format!("$(OBOBASE)/{id}/{id}-{variant}.owl{zipped}"),
        (None, None) => format!("$(OBOBASE)/{id}.owl{zipped}"),
    };
    b.phony(
        &download,
        "",
        "$(TMPDIR)",
        &[&format!(
            "odk-helper download --output $(TMPDIR)/$@.owl --reference {mirror} --max-retry {} {from}",
            g.mirror_retry_download
        )],
        &["MIR"],
    );
    if p.mirror_type.as_deref() == Some("custom") {
        let recipe = [
            "@echo \"ERROR: You have configured your default mirror type to be custom;\"".to_string(),
            format!("@echo \"       this behavior {}\"", super::makefile::stated_under("imports")),
            "@false".to_string(),
        ];
        let recipe: Vec<&str> = recipe.iter().map(String::as_str).collect();
        b.rule(&mirror, "", "", &recipe, &["MIR"]);
        b.precious(&mirror);
        return;
    }
    // The fetching is not under the switch of the large ones: only the mirror is.
    if !p.is_large || b.switch_within("MIR", "IMP_LARGE") {
        let made = if p.mirrors_base() {
            let namespaces: String =
                p.base_iris.iter().flatten().map(|i| format!("--base-iri {i} ")).collect();
            format!(
                "remove --input $(TMPDIR)/{download}.owl {namespaces}\
                 --axioms external --preserve-structure false --trim false convert"
            )
        } else {
            format!("convert --input $(TMPDIR)/{download}.owl")
        };
        b.rule(
            &mirror,
            &download,
            "",
            &[&format!(
                "@if [ -f $(TMPDIR)/{download}.owl ]; then $(ROBOT) {made} --format ofn --output $@ ; fi"
            )],
            if p.is_large { &["MIR", "IMP_LARGE"] } else { &["MIR"] },
        );
    }
    b.precious(&mirror);
}

/// Every mirror merged, which the one module of base merging is cut from.
fn merged_mirror(b: &mut Build, c: &Config, g: &ImportGroup) {
    if !g.use_base_merging {
        return;
    }
    let since_1_7 = c.is_1_7();
    // In the `odk-1.7` build, those of the products merged, one by one.
    let mirror = |p: &ImportProduct| format!("$(MIRRORDIR)/{}.owl", p.id);
    b.var(
        "ALL_MIRRORS",
        if since_1_7 {
            g.merged().map(mirror).collect::<Vec<_>>().join(" ")
        } else {
            "$(patsubst %, $(MIRRORDIR)/%.owl, $(IMPORTS))".to_string()
        },
    );
    b.var("MERGE_MIRRORS", "true");
    let defined_by = if g.annotate_defined_by { "--annotate-defined-by true " } else { "" };
    let drop_equivalents = if g.base_merge_drop_equivalent_class_axioms {
        "remove --axioms equivalent --preserve-structure false "
    } else {
        ""
    };
    let written = if since_1_7 { "convert --format ofn --output $@" } else { "-o $@" };
    // Switched off, the merged mirror is whatever its own `mirror-merged`
    // rule makes it: a repository that assembles it some other way.
    if b.switch_within("MIR", "MERGE_MIRRORS") {
        b.rule(
            "$(MIRRORDIR)/merged.owl",
            "$(ALL_MIRRORS)",
            "",
            &[&format!("$(ROBOT) merge $(patsubst %, -i %, $^) {defined_by}{drop_equivalents}{written}")],
            &["MIR", "MERGE_MIRRORS"],
        );
        b.precious("$(MIRRORDIR)/merged.owl");
    }
}

/// Classes generated from design patterns: each pipeline's data tables become
/// one module per pattern, and the modules together become `definitions.owl`, a
/// source of the release.
fn patterns(b: &mut Build, c: &Config) {
    if !c.use_dosdps {
        return;
    }
    if c.is_1_5() {
        b.var("PAT", odk_1_5::ON);
    }
    b.var("ALL_PATTERN_FILES", "$(wildcard $(PATTERNDIR)/dosdp-patterns/*.yaml)");
    b.var(
        "ALL_PATTERN_NAMES",
        "$(strip $(patsubst %.yaml,%, $(notdir $(wildcard $(PATTERNDIR)/dosdp-patterns/*.yaml))))",
    );
    // `default` first, then the configured pipelines: (directory, variable suffix, options).
    let mut pipelines: Vec<(String, String, String)> =
        vec![("default".into(), "DEFAULT".into(), c.dosdp_options.clone())];
    pipelines.extend(
        c.pipelines().iter().map(|p| (p.id.clone(), p.id.to_uppercase(), p.dosdp_options.clone())),
    );
    let each = |what: &str| -> String {
        pipelines.iter().map(|(_, v, _)| format!("$(DOSDP_{what}_FILES_{v}) ")).collect()
    };
    // A blank ends the list in the `odk-1.6` build.
    let made: Vec<String> =
        pipelines.iter().map(|(_, v, _)| format!("$(DOSDP_OWL_FILES_{v}) $(DOSDP_TERM_FILES_{v})")).collect();
    let end = if c.is_1_7() { "" } else { " " };
    b.var("PATTERN_CLEAN_FILES", format!("../patterns/all_pattern_terms.txt {}{end}", made.join(" ")));
    b.phony("pattern_clean", "", "", &["rm -f $(PATTERN_CLEAN_FILES)"], &[]);
    if c.is_1_5() {
        odk_1_5::patterns(b, c, &pipelines);
        return;
    }
    let since_1_7 = c.is_1_7();
    if since_1_7 {
        // The patterns are checked whether or not anything is made of them.
        b.var(
            "EXTERNAL_PATTERN_URLS",
            "$(strip $(shell test -f $(PATTERNDIR)/dosdp-patterns/external.txt && \
             grep -v ^\\# $(PATTERNDIR)/dosdp-patterns/external.txt))",
        );
        pattern_checks(b, c, &[]);
    }

    if !b.switch("PAT") {
        // Generation is off, but the committed definitions still name terms the
        // imports have to bring in.
        b.rule(
            "$(TMPDIR)/all_pattern_terms.txt",
            "$(PATTERNDIR)/definitions.owl",
            "",
            &["$(ROBOT) query --use-graphs true -f csv -i $< --query $(SPARQLDIR)/terms.sparql $@"],
            &["PAT"],
        );
        if !since_1_7 {
            b.rule("dosdp_validation", "", "", &[], &["PAT"]);
        }
        return;
    }
    // The per-pipeline file lists, read off the data directory, exist only while
    // patterns are generated. With `PAT` off they are undefined, so
    // `pattern_clean` removes `all_pattern_terms.txt` alone and the pattern
    // modules stay, and `validate-all-tsv` checks no table.
    for (dir, v, _) in &pipelines {
        b.var(&format!("DOSDP_TSV_FILES_{v}"), format!("$(wildcard $(PATTERNDIR)/data/{dir}/*.tsv)"));
        b.var(
            &format!("DOSDP_PATTERN_NAMES_{v}"),
            format!("$(strip $(patsubst %.tsv, %, $(notdir $(DOSDP_TSV_FILES_{v}))))"),
        );
        for (what, ext, under) in [
            ("OWL", "ofn", format!("data/{dir}")),
            ("TERM", "txt", format!("data/{dir}")),
            ("YAML", "yaml", "dosdp-patterns".to_string()),
        ] {
            b.var(
                &format!("DOSDP_{what}_FILES_{v}"),
                format!("$(foreach name, $(DOSDP_PATTERN_NAMES_{v}), $(PATTERNDIR)/{under}/$(name).{ext})"),
            );
        }
    }
    let g = &["PAT"];
    b.call_phony("patterns", g);
    if since_1_7 {
        b.call_phony("dosdp", g);
        b.rule(
            "patterns dosdp",
            "dosdp_validation $(PATTERNDIR)/pattern.owl $(PATTERNDIR)/definitions.owl",
            "",
            &[],
            g,
        );
        fetched_patterns(b);
    } else {
        b.rule(
            "patterns dosdp",
            "",
            "",
            &[
                "echo \"Validating all DOSDP templates\"",
                "$(MAKE) dosdp_validation",
                "echo \"Building $(PATTERNDIR)/definitions.owl\"",
                "$(MAKE) $(PATTERNDIR)/pattern.owl $(PATTERNDIR)/definitions.owl",
            ],
            g,
        );
        pattern_checks(b, c, g);
        b.phony(
            "update_patterns",
            "download_patterns",
            "",
            &["if [ -n \"$$(find $(TMPDIR) -type f -path '$(TMPDIR)/dosdp/*.yaml')\" ]; then \
               cp -r $(TMPDIR)/dosdp/*.yaml $(PATTERNDIR)/dosdp-patterns; fi"],
            g,
        );
        // The patterns a repository takes from elsewhere, listed in `external.txt`.
        b.phony(
            "download_patterns",
            "",
            "",
            &[
                "rm -f $(TMPDIR)/dosdp/*.yaml.1 || true",
                "if [ -s $(PATTERNDIR)/dosdp-patterns/external.txt ]; then \
                 wget -i $(PATTERNDIR)/dosdp-patterns/external.txt --backups=1 -P $(TMPDIR)/dosdp; fi",
                "rm -f $(TMPDIR)/dosdp/*.yaml.1 || true",
            ],
            g,
        );
        b.rule(
            "$(PATTERNDIR)/dospd-patterns/%.yml",
            "download_patterns",
            "",
            &["if cmp -s $(TMPDIR)/dosdp-$*.yml $@ ; then echo \"DOSDP templates identical.\"; \
               else echo \"DOSDP templates different, updating.\" && cp $(TMPDIR)/dosdp-$*.yml $@; fi"],
            g,
        );
    }

    for (dir, v, options) in &pipelines {
        // One `generate` writes every module of the pipeline.
        let slash = if dir == "default" { "/" } else { "" };
        let template_slash = if dir == "default" { "" } else { "/" };
        b.rule(
            &format!("$(DOSDP_OWL_FILES_{v})"),
            &format!("$(EDIT_PREPROCESSED) $(DOSDP_TSV_FILES_{v}) $(ALL_PATTERN_FILES)"),
            "",
            &[&format!(
                "if [ \"${{DOSDP_PATTERN_NAMES_{v}}}\" ]; then $(DOSDPT) generate --catalog=$(CATALOG) \
                 --infile=$(PATTERNDIR)/data/{dir}{slash} --template=$(PATTERNDIR)/dosdp-patterns{template_slash} \
                 --batch-patterns=\"$(DOSDP_PATTERN_NAMES_{v})\" \
                 --ontology=$< {options} --outfile=$(PATTERNDIR)/data/{dir}; fi"
            )],
            g,
        );
        b.phony(
            &format!("dosdp-docs-{dir}"),
            &format!("$(EDIT_PREPROCESSED) $(DOSDP_TSV_FILES_{v}) $(DOSDP_YAML_FILES_{v})"),
            "",
            &[
                &format!("mkdir -p $(DOCSDIR)/patterns/{dir}"),
                &format!(
                    "$(DOSDPT) docs {options} --catalog=$(CATALOG) --ontology=$< \
                     --infile=$(PATTERNDIR)/data/{dir} --template=$(PATTERNDIR)/dosdp-patterns \
                     --batch-patterns=\"$(DOSDP_PATTERN_NAMES_{v})\"{}",
                    if since_1_7 {
                        format!("{} --outfile=$(DOCSDIR)/patterns/{dir}", c.data_location(dir))
                    } else {
                        format!(" --outfile=$(DOCSDIR)/patterns/{dir}{}", c.data_location(dir))
                    }
                ),
            ],
            g,
        );
    }
    // The terms each data table refers to.
    for (dir, _, _) in &pipelines {
        b.rule(
            &format!("$(PATTERNDIR)/data/{dir}/%.txt"),
            &format!("$(PATTERNDIR)/dosdp-patterns/%.yaml $(PATTERNDIR)/data/{dir}/%.tsv"),
            "",
            &[&if since_1_7 {
                format!(
                    "$(DOSDPT) terms --infile=$(PATTERNDIR)/data/{dir}/$*.tsv --template $< \
                     --obo-prefixes=true --outfile=$@"
                )
            } else {
                "$(DOSDPT) terms --infile=$(word 2, $^) --template=$< --obo-prefixes=true --outfile=$@".to_string()
            }],
            g,
        );
    }
    for m in c.pattern_pipelines_group.iter().flat_map(|g| g.matches.iter().flatten()) {
        b.rule(
            &format!("dosdp-matches-{}", m.id),
            &format!("{} $(ALL_PATTERN_FILES)", m.ontology),
            "",
            &[&format!(
                "$(DOSDPT) query {} \
                 --batch-patterns=\"$(ALL_PATTERN_NAMES)\" --template=\"$(PATTERNDIR)/dosdp-patterns\" \
                 --outfile=\"$(PATTERNDIR)/data/{}/\"",
                if since_1_7 {
                    format!("{} --ontology=$< --catalog=$(CATALOG) --reasoner=elk", m.dosdp_options)
                } else {
                    format!("--ontology=$< --catalog=$(CATALOG) --reasoner=elk {}", m.dosdp_options)
                },
                m.id
            )],
            g,
        );
    }
    b.rule(
        "$(TMPDIR)/all_pattern_terms.txt",
        &format!("{}$(TMPDIR)/pattern_owl_seed.txt", each("TERM")),
        "",
        &["cat $^ | sort | uniq > $@"],
        g,
    );
    b.rule(
        "$(TMPDIR)/pattern_owl_seed.txt",
        "$(PATTERNDIR)/pattern.owl",
        "",
        &["$(ROBOT) query --use-graphs true -f csv -i $< --query ../sparql/terms.sparql $@"],
        g,
    );
    // Every pattern as an ontology of its own…
    b.rule(
        "$(PATTERNDIR)/pattern.owl",
        "$(ALL_PATTERN_FILES)",
        "",
        &["$(DOSDPT) prototype --obo-prefixes true --template=$(PATTERNDIR)/dosdp-patterns --outfile=$@"],
        g,
    );
    // …and every generated module merged into the one file the release reads.
    let any_names: String = pipelines
        .iter()
        .map(|(_, v, _)| format!("[ \"${{DOSDP_PATTERN_NAMES_{v}}}\" ]"))
        .collect::<Vec<_>>()
        .join(" || ");
    b.rule(
        "$(PATTERNDIR)/definitions.owl",
        each("OWL").trim_end(),
        "",
        &[&format!(
            "if {any_names}{}; then $(ROBOT) merge $(addprefix -i , $^) \
             annotate --ontology-iri $(ONTBASE)/patterns/definitions.owl \
             --version-iri $(ONTBASE)/releases/$(TODAY)/patterns/definitions.owl \
             --annotation owl:versionInfo $(VERSION) {} ; fi",
            if since_1_7 { "" } else { " && [ $(PAT) = true ]" },
            if since_1_7 { "convert --format ofn --output $@" } else { "-o definitions.ofn && mv definitions.ofn $@" }
        )],
        g,
    );
}

/// The check that every pattern is one, made once and again when one changes.
fn pattern_checks(b: &mut Build, c: &Config, g: &[&str]) {
    let (checked, folder) = if c.is_1_7() {
        b.call_phony("dosdp_validation", g);
        ("$(TMPDIR)/stamp-pattern-schema-checks", "$(PATTERNDIR)/dosdp-patterns")
    } else {
        ("$(TMPDIR)/pattern_schema_checks", "$(PATTERNDIR)/dosdp-patterns/")
    };
    let check = format!("$(PATTERN_TESTER) {folder}");
    let recipe: &[&str] = if c.is_1_7() { &[&check, "touch $@"] } else { &[&format!("{check} && touch $@")] };
    b.rule(checked, "$(ALL_PATTERN_FILES)", "$(TMPDIR)", recipe, g);
    b.call_phony("pattern_schema_checks", g);
    b.rule("pattern_schema_checks dosdp_validation", checked, "", &[], g);
}

/// The patterns a repository takes from elsewhere in the `odk-1.7` build, listed
/// in `external.txt`: each fetched where the server has another than the one
/// here, and put in its place with `update_patterns` or where a build makes the
/// pattern.
fn fetched_patterns(b: &mut Build) {
    let g = &["PAT"];
    b.phony(
        "download_patterns",
        "",
        "$(TMPDIR)",
        &[
            "mkdir -p $(TMPDIR)/dosdp",
            "@status=0 ; \
             for url in $(EXTERNAL_PATTERN_URLS) ; do \
             odk-helper download --output $(TMPDIR)/dosdp/$${url##*/} \
             --reference $(PATTERNDIR)/dosdp-patterns/$${url##*/} \
             $$url || status=1 ; \
             done ; \
             if [ $$status -ne 0 ]; then \
             rm -f $(TMPDIR)/dosdp/*.info ; \
             fi ; \
             exit $$status",
        ],
        g,
    );
    b.phony(
        "update_patterns",
        "download_patterns",
        "",
        &["@for f in $$(find $(TMPDIR) -type f -path '$(TMPDIR)/dosdp/*.yaml') ; do \
           cp $$f $(PATTERNDIR)/dosdp-patterns ; done"],
        g,
    );
    if b.switch_within("PAT", "MIR") {
        b.rule(
            "$(PATTERNDIR)/dosdp-patterns/%.yaml",
            "download_patterns",
            "",
            &["@if [ -f $(TMPDIR)/dosdp/$*.yaml ]; then cp $(TMPDIR)/dosdp/$*.yaml $@ ; fi"],
            &["PAT", "MIR"],
        );
    }
}

/// Translations of the ontology's labels and definitions: each language's table
/// brought up to date against the ontology, then turned into an ontology of its
/// own for the international artefact.
fn translations(b: &mut Build, c: &Config) {
    if !c.use_translations {
        return;
    }
    if let Some(g) = c.babelon_translation_group.as_ref() {
        b.var("TRANSLATIONS_ADAPTER", g.oak_adapter.as_deref().unwrap_or("pronto:$(ONT).obo"));
        b.var("TRANSLATIONS_ONTOLOGY", g.translate_ontology.as_deref().unwrap_or("$(ONT).obo"));
        let predicates = match &g.predicates {
            Some(p) if !p.is_empty() => p.join(" "),
            _ => "IAO:0000115 rdfs:label".to_string(),
        };
        b.var("TRANSLATE_PREDICATES", predicates);
        let since_1_7 = c.is_1_7();
        for t in g.languages() {
            let id = t.id.as_str();
            let table = format!("$(TRANSLATIONSDIR)/{id}.babelon.tsv");
            let synonyms = format!("$(TRANSLATIONSDIR)/{id}.synonyms.tsv");
            // Fetched, or curated by hand and only required to be there.
            if t.maintenance == "mirror" {
                let from = |u: &Option<String>| u.clone().unwrap_or_else(|| "None".into());
                b.rule(&table, "", "", &[&format!("wget \"{}\" -O $@", from(&t.mirror_babelon_from))], &[]);
                if t.include_template_synonyms {
                    b.rule(&synonyms, "", "", &[&format!("wget \"{}\" -O $@", from(&t.mirror_synonyms_from))], &[]);
                }
            } else {
                b.rule(&table, "", "", &["test -f $@"], &[]);
                if t.include_template_synonyms {
                    b.rule(&synonyms, "", "", &["test -f $@"], &[]);
                }
            }
            let mut recipe: Vec<String> = Vec::new();
            if t.auto_translate && since_1_7 {
                recipe.push(
                    "@if [ -z \"$(OPENAI_API_KEY)\" ] ; then \
                     echo \"ERROR: OPENAI_API_KEY must be set as as part of the make command,\" ; \
                     echo \"       e.g. sh run.sh make OPENAI_API_KEY=\\\"sk-123\\\" my_command.\" ; \
                     false ; \
                     fi"
                        .to_string(),
                );
            } else if t.auto_translate {
                recipe.push(
                    "@if [ -z \"$(OPENAI_API_KEY)\" ]; then echo \"OPENAI_API_KEY must be set as as part of the make command, \
                     e.g. sh run.sh make OPENAI_API_KEY=\\\"sk-123\\\" my_command\" && exit 1; fi"
                        .to_string(),
                );
            }
            recipe.push(format!(
                "$(BABELONPY) prepare-translation $(TRANSLATIONSDIR)/{id}.babelon.tsv \
                 --oak-adapter $(TRANSLATIONS_ADAPTER) --language-code {} \
                 $(foreach n,$(TRANSLATE_PREDICATES), --field $(n)) \
                 --output-source-changed $(TRANSLATIONSDIR)/{id}-changed.babelon.tsv \
                 --output-not-translated $(TRANSLATIONSDIR)/{id}-not-translated.babelon.tsv \
                 --include-not-translated {} --update-translation-status {} --drop-unknown-columns {} -o $@",
                t.language, t.include_not_translated, t.update_translation_status, t.drop_unknown_columns
            ));
            if t.auto_translate {
                let warnings: &[&str] = if since_1_7 {
                    &[
                        "@echo \"Warning: By default, the toolkit employs LLM-mediated translations\"",
                        "@echo \"         using the OpenAI API. This default may change at any time.\"",
                        "@echo \"Warning: Never store API keys or other secrets in Makefiles or\"",
                        "@echo \"         scripts you have in version control.\"",
                    ]
                } else {
                    &[
                        "echo \"Warning: By default, the toolkit employs LLM-mediated translations using the OpenAI API. This default may change at any time\"",
                        "echo \"Warning: Never store API keys or other secrets in Makefiles or scripts you have in version control.\"",
                    ]
                };
                recipe.extend(warnings.iter().map(|line| line.to_string()));
                recipe.push(format!(
                    "export OPENAI_API_KEY=\"$(OPENAI_API_KEY)\" && \
                     $(BABELONPY) translate $(TRANSLATIONSDIR)/{id}-not-translated.babelon.tsv -o $(TRANSLATIONSDIR)/{id}-translated.babelon.tsv"
                ));
                recipe.push(format!(
                    "$(BABELONPY) merge $(TRANSLATIONSDIR)/{id}-preprocessed.babelon.tsv $(TRANSLATIONSDIR)/{id}-translated.babelon.tsv -o $@"
                ));
            }
            let lines: Vec<&str> = recipe.iter().map(String::as_str).collect();
            b.rule(
                &format!("$(TRANSLATIONSDIR)/{id}-preprocessed.babelon.tsv"),
                &format!("$(TRANSLATIONS_ONTOLOGY) {table}"),
                "",
                &lines,
                &[],
            );
        }
    }
    let since_1_7 = c.is_1_7();
    let format = if since_1_7 { "ofn" } else { "owl" };
    let stamp = |what: &str| {
        format!(
            "annotate --ontology-iri $(ONTBASE)/translations/$*.{what}.owl \
             -V $(ONTBASE)/releases/$(VERSION)/translations/$*.{what}.owl \
             --annotation owl:versionInfo $(VERSION) convert -f {format} --output $@"
        )
    };
    b.rule(
        "$(TRANSLATIONSDIR)/%.synonyms.owl",
        "$(TRANSLATIONSDIR)/%.synonyms.tsv",
        "",
        &[&format!("$(ROBOT) template --template $< {}", stamp("synonyms"))],
        &[],
    );
    b.precious("$(TRANSLATIONSDIR)/%.synonyms.owl");
    if since_1_7 {
        b.rule(
            "$(TMPDIR)/%.babelon.owl",
            "$(TRANSLATIONSDIR)/%-preprocessed.babelon.tsv",
            "$(TMPDIR)",
            &["$(BABELONPY) convert $< --output-format owl -o $@"],
            &[],
        );
        b.rule(
            "$(TRANSLATIONSDIR)/%.babelon.owl",
            "$(TMPDIR)/%.babelon.owl",
            "",
            &[&format!("$(ROBOT) merge -i $< {}", stamp("babelon"))],
            &[],
        );
    } else {
        b.rule(
            "$(TRANSLATIONSDIR)/%.babelon.owl",
            "$(TRANSLATIONSDIR)/%-preprocessed.babelon.tsv",
            "",
            &[
                "$(BABELONPY) convert $< --output-format owl -o $@.tmp",
                &format!("$(ROBOT) merge -i $@.tmp {}", stamp("babelon")),
                "@rm $@.tmp",
            ],
            &[],
        );
    }
    b.precious("$(TRANSLATIONSDIR)/%.babelon.owl");
    b.rule(
        "$(TRANSLATIONSDIR)/$(ONT)-all.babelon.tsv",
        "$(TRANSLATIONS_TSV)",
        "",
        &["$(BABELONPY) merge $^ -o $@"],
        &[],
    );
    b.rule(
        "$(TRANSLATIONSDIR)/%.babelon.json",
        "$(TRANSLATIONSDIR)/%.babelon.tsv",
        "",
        &["$(BABELONPY) convert $< --output-format json -o $@"],
        &[],
    );
}

/// The mapping sets: checked, normalised, and each kept up to date in its own way.
fn mappings(b: &mut Build, c: &Config) {
    if !c.use_mappings {
        return;
    }
    let since_1_7 = c.is_1_7();
    if since_1_7 {
        b.call_phony("validate_mappings normalize_mappings", &[]);
    }
    b.rule(
        if since_1_7 { "check-sssom-%" } else { "validate-sssom-%" },
        "",
        "",
        &[
            "tsvalid $(MAPPINGDIR)/$*.sssom.tsv --comment \"#\"",
            if since_1_7 {
                "$(MAPPING_TESTER) $(MAPPINGDIR)/$*.sssom.tsv"
            } else {
                "sssom validate $(MAPPINGDIR)/$*.sssom.tsv"
            },
        ],
        &[],
    );
    if since_1_7 {
        b.rule("validate-sssom-%", "", "", &["sssom-cli --no-stdout $(MAPPINGDIR)/$*.sssom.tsv"], &[]);
    }
    b.rule(
        "validate_mappings",
        "",
        "",
        &["$(MAKE_FAST) $(foreach n,$(MAPPINGS),validate-sssom-$(n))"],
        &[],
    );
    if !c.is_1_5() {
        b.rule(
            "normalize-sssom-%",
            "",
            "",
            &["sssom-cli --output $(MAPPINGDIR)/$*.sssom.tsv $(MAPPINGDIR)/$*.sssom.tsv"],
            &[],
        );
        b.rule(
            "normalize_mappings",
            "",
            "",
            &["$(MAKE_FAST) $(foreach n,$(MAPPINGS),normalize-sssom-$(n))"],
            &[],
        );
    }
    let Some(g) = c.sssom_mappingset_group.as_ref() else { return };
    for p in g.sets() {
        let id = p.id.as_str();
        let set = format!("$(MAPPINGDIR)/{id}.sssom.tsv");
        match p.maintenance.as_str() {
            // Read off the ontology's own cross-references.
            "extract" if g.mapping_extractor == "sssom-py" => {
                let graph = format!("$(TMPDIR)/{id}.obographs.json");
                b.rule(
                    &graph,
                    p.source_file.as_deref().unwrap_or_default(),
                    "",
                    &[&put_in_place(
                        c,
                        "$(ROBOT) annotate --input $< --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) \
                         convert --check false --format json --output ",
                        ".tmp.json",
                    )],
                    &[],
                );
                b.rule(
                    &set,
                    &graph,
                    "",
                    &[&if since_1_7 {
                        format!(
                            "$(SSSOMPY) parse $< --input-format obographs-json {} --output $@",
                            p.sssom_tool_options.as_deref().unwrap_or_default()
                        )
                    } else {
                        format!(
                            "sssom parse $< -I obographs-json {} -o $@",
                            p.sssom_tool_options.as_deref().unwrap_or_default()
                        )
                    }],
                    &[],
                );
            }
            "extract" if g.mapping_extractor == "sssom-java" => b.rule(
                &set,
                p.source_file.as_deref().unwrap_or_default(),
                "",
                &["$(ROBOT) sssom:xref-extract --input $< --replace --ignore-treat-xrefs --all-xrefs --mapping-file $@"],
                &[],
            ),
            // Curated by hand: all the build can do is insist that it is there.
            "manual" => b.rule(&set, "", "", &["test -f $@"], &[]),
            "merged" if !c.is_1_5() => {
                let sources: Vec<String> = p
                    .source_mappings
                    .iter()
                    .flatten()
                    .map(|s| format!("$(MAPPINGDIR)/{s}.sssom.tsv"))
                    .collect();
                b.rule(&set, &sources.join(" "), "", &["sssom-cli --output $@ $^"], &[]);
            }
            "mirror" if since_1_7 => {
                if b.switch("MIR") {
                    let download = format!("download-sssom-{id}");
                    let fetched = format!("$(TMPDIR)/{download}.sssom.tsv");
                    b.phony(
                        &download,
                        "",
                        "$(TMPDIR)",
                        &[&format!(
                            "odk-helper download --output {fetched} --reference {set} {}",
                            p.mirror_from.as_deref().unwrap_or("None")
                        )],
                        &["MIR"],
                    );
                    b.rule(
                        &set,
                        &download,
                        "",
                        &[&format!("@if [ -f {fetched} ]; then cp {fetched} $@ ; fi")],
                        &["MIR"],
                    );
                }
            }
            "mirror" => {
                // The `odk-1.5` build fetches it whatever its switches are.
                let guards: &[&str] = if c.is_1_5() { &[] } else { &["MIR"] };
                if c.is_1_5() || b.switch("MIR") {
                    let recipe = format!("wget \"{}\" -O $@", p.mirror_from.as_deref().unwrap_or("None"));
                    b.rule(&set, "", "", &[&recipe], guards);
                }
            }
            "custom" if !c.is_1_5() => {
                let recipe = must_be_overridden(&format!("{id} as a custom mapping set"), "targets");
                let lines: Vec<&str> = recipe.iter().map(String::as_str).collect();
                b.rule(&set, "", "", &lines, &[]);
            }
            _ => {}
        }
    }
}

/// The bridges: each an ontology of the axioms its rules make of mapping sets.
fn bridges(b: &mut Build, c: &Config) {
    let Some(products) = c.bridges() else { return };
    b.phony("all_bridges", "$(BRIDGE_FILES)", "", &[], &[]);
    for p in products {
        let id = p.id.as_str();
        let target = format!("$(BRIDGEDIR)/{id}.owl");
        if p.bridge_type == "custom" {
            let recipe = must_be_overridden(&format!("{id} as a custom bridge"), "targets");
            let lines: Vec<&str> = recipe.iter().map(String::as_str).collect();
            b.rule(&target, "", "", &lines, &[]);
            continue;
        }
        let rules = format!("$(SCRIPTSDIR)/bridge-{}.sssomt", p.ruleset);
        let sets: Vec<String> =
            p.sources.iter().flatten().map(|s| format!("$(MAPPINGDIR)/{s}.sssom.tsv")).collect();
        let args: String = sets.iter().map(|s| format!("--sssom {s} ")).collect();
        b.rule(
            &target,
            &format!("{rules} {}", sets.join(" ")),
            "$(BRIDGEDIR)",
            &[&format!(
                "$(ROBOT) sssom:inject {args}--ruleset {rules} --create \
                 annotate --ontology-iri $(ONTBASE)/bridges/{id}.owl \
                 --version-iri $(ONTBASE)/releases/$(VERSION)/bridges/{id}.owl \
                 --annotation owl:versionInfo $(VERSION) \
                 convert --format ofn --output $@"
            )],
            &[],
        );
    }
}

/// A subset is the slice of the release tagged with it, in every export format
/// and as a table of its classes.
fn subsets(b: &mut Build, c: &Config) {
    if c.is_1_7() && c.subset_group.is_none() {
        return;
    }
    let has = |f: &str| c.exports(f);
    let table = if c.is_1_5() {
        "$(ROBOT) query -f tsv -i $< -s ../sparql/labels.sparql $@"
    } else {
        "$(ROBOT) export -i $< --include classes --header \"ID [IRI]|LABEL\" --format tsv --export $@"
    };
    b.rule("$(SUBSETDIR)/%.tsv", "$(SUBSETDIR)/%.owl", "", &[table], &[]);
    let slice = if c.is_1_5() {
        "$(OWLTOOLS) $< --extract-ontology-subset --fill-gaps --subset $* -o $@.tmp.owl && mv $@.tmp.owl $@ && \
         $(ROBOT) annotate --input $@ --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) \
         -o $@.tmp.owl && mv $@.tmp.owl $@"
    } else {
        "$(ROBOT) subset -i $< --subset $* --fill-gaps true \
         annotate --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) -o $@"
    };
    b.rule("$(SUBSETDIR)/%.owl", "$(ONT).owl", "$(SUBSETDIR)", &[slice], &[]);
    b.precious("$(SUBSETDIR)/%.tsv");
    b.precious("$(SUBSETDIR)/%.owl");
    if has("obo") {
        b.rule(
            "$(SUBSETDIR)/%.obo",
            "$(SUBSETDIR)/%.owl",
            "",
            &[obo_export(c)],
            &[],
        );
    }
    for format in ["ttl", "json"] {
        if has(format) {
            let made = format!("$(ROBOT) convert --input $< --check false -f {format} -o ");
            b.rule(
                &format!("$(SUBSETDIR)/%.{format}"),
                "$(SUBSETDIR)/%.owl",
                "",
                &[&put_in_place(c, &made, &format!(".tmp.{format}"))],
                &[],
            );
        }
    }
}

/// An export to OBO, of the file a rule needs first. The `odk-1.5` build takes the
/// axioms OBO has no clause for out of the header, where the later ones ask the
/// command to.
fn obo_export(c: &Config) -> &'static str {
    match c.is_1_5() {
        true => {
            "$(ROBOT) convert --input $< --check false -f obo $(OBO_FORMAT_OPTIONS) -o $@.tmp.obo && \
             grep -v ^owl-axioms $@.tmp.obo > $@ && rm $@.tmp.obo"
        }
        false => "$(ROBOT) convert --input $< --check false -f obo $(OBO_FORMAT_OPTIONS) -o $@",
    }
}

/// `command`, which ends at the name of the file it writes, writing the target: at
/// once, or in the `odk-1.5` build under the name with `ending` first.
fn put_in_place(c: &Config, command: &str, ending: &str) -> String {
    match c.is_1_5() {
        true => format!("{command}$@{ending} && mv $@{ending} $@"),
        false => format!("{command}$@"),
    }
}

/// The release artefacts and their export formats.
fn artefacts(b: &mut Build, c: &Config) {
    let id = c.id.as_str();
    let uribase = c.uribase.as_str();
    let since_1_7 = c.is_1_7();
    let has = |f: &str| c.exports(f);
    let obo = obo_export(c);
    let export = |iri_base: &str, format: &str| {
        let made = format!(
            "$(ROBOT) annotate --input $< --ontology-iri {iri_base}/$@ $(ANNOTATE_ONTOLOGY_VERSION) \
             convert --check false -f {format} -o "
        );
        put_in_place(c, &made, &format!(".tmp.{format}"))
    };

    // Each artefact in each export format.
    for a in &c.release_artefacts {
        let root = match a.strip_prefix("custom-") {
            Some(name) => name.to_string(),
            None => format!("$(ONT)-{a}"),
        };
        if has("obo") {
            b.rule(&format!("{root}.obo"), &format!("{root}.owl"), "", &[obo], &[]);
        }
        for format in ["ttl", "json"] {
            if has(format) {
                b.rule(
                    &format!("{root}.{format}"),
                    &format!("{root}.owl"),
                    "",
                    &[&export("$(ONTBASE)", format)],
                    &[],
                );
            }
        }
    }
    if has("db") {
        let context = if c.use_context { " $(CONTEXT_FILE_CSV)" } else { "" };
        let prefixes = if c.use_context { " -P $(CONTEXT_FILE_CSV)" } else { "" };
        if c.use_context {
            let table = if since_1_7 { "@odk-helper context2csv $< > $@" } else { "context2csv < $< > $@" };
            b.rule("$(CONTEXT_FILE_CSV)", "$(CONTEXT_FILE)", "$(TMPDIR)", &[table], &[]);
        }
        b.rule(
            "%.db",
            &format!("%.owl{context}"),
            "",
            &[
                "@rm -f $*.db $*-relation-graph.tsv.gz .template.db .template.db.tmp",
                &format!("semsql make $*.db{prefixes}"),
                "@rm -f $*-relation-graph.tsv.gz .template.db .template.db.tmp",
                "@test -f $*.db || (echo \"SQLite/SemSQL generation failed\" && exit 1)",
            ],
            &[],
        );
    }

    // The primary product is one of the artefacts under the ontology's own IRI.
    let primary = format!("$(ONT)-{}.owl", c.primary_release);
    b.rule(
        "$(ONT).owl",
        &primary,
        "",
        &[&format!(
            "$(ROBOT) annotate --input $< --ontology-iri $(URIBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) {}",
            if since_1_7 { "--output $@".to_string() } else { put_in_place(c, "convert -o ", ".tmp.owl") }
        )],
        &[],
    );
    if has("obo") {
        b.rule("$(ONT).obo", "$(ONT).owl", "", &[obo], &[]);
    }
    for format in ["ttl", "json"] {
        if has(format) {
            b.rule(&format!("$(ONT).{format}"), "$(ONT).owl", "", &[&export("$(URIBASE)", format)], &[]);
        }
    }
    // In the `odk-1.7` build any product is gzipped, by one rule for each format
    // written so; where OWL is the only format there is no such rule.
    if since_1_7 && c.export_names() != ["owl"] {
        for format in &c.export_formats {
            if format.endings().iter().any(|ending| ending.ends_with(".gz")) {
                let format = format.name();
                b.rule(&format!("%.{format}.gz"), &format!("%.{format}"), "", &["gzip -c $< > $@"], &[]);
            }
        }
    }
    if c.gzip_main {
        let mut zipped = c.export_names();
        if !has("owl") {
            zipped.push("owl");
        }
        for format in zipped {
            b.rule(
                &format!("$(ONT).{format}.gz"),
                &format!("$(ONT).{format}"),
                "",
                &["gzip -c $< > $@.tmp && mv $@.tmp $@"],
                &[],
            );
        }
    }
    // A build that does not export OWL still makes the primary product: a copy.
    if !has("owl") {
        b.rule("$(ONT).owl", &primary, "", &["cp $< $@"], &[]);
    }

    // How an artefact starts: the edit file with what it imports, either as it
    // declares its imports or as the configuration lists them…
    // The components are merged whether or not there are any: with none the list
    // is empty and the merge adds nothing. The `odk-1.7` build merges them, and
    // the modules, where the configuration has a word of them.
    let has_components = !since_1_7 || c.use_dosdps || c.components.is_some();
    let has_imports = !since_1_7 || c.import_group.is_some();
    let merge_each = |files: &str| match since_1_7 {
        true => format!(" merge $(foreach file, $({files}), --input $(file))"),
        false => format!(" merge $(patsubst %, -i %, $({files}))"),
    };
    let remove = "$(ROBOT) remove --input $< --select imports --trim false";
    let merge_components = if has_components { merge_each("OTHER_SRC") } else { String::new() };
    // A blank ends each in the `odk-1.6` build but the list of modules.
    let blank = if since_1_7 { "" } else { " " };
    let open = if c.use_edit_file_imports {
        let defined_by = c
            .import_group
            .as_ref()
            .is_some_and(|g| !g.use_base_merging && g.annotate_defined_by);
        match defined_by {
            true => "$(ROBOT) merge --input $< --annotate-defined-by true".to_string(),
            false => format!("$(ROBOT) merge --input $<{blank}"),
        }
    } else {
        let merge_imports = if has_imports { merge_each("IMPORT_FILES") } else { String::new() };
        format!("{remove}{merge_components}{merge_imports}")
    };
    // …or without its imports at all.
    let open_base = format!("{remove}{merge_components}{blank}");
    b.var("ROBOT_RELEASE_IMPORT_MODE", open.as_str());
    b.var("ROBOT_RELEASE_IMPORT_MODE_BASE", open_base.as_str());

    let reason = |annotated: bool| {
        let annotate = if annotated {
            format!(" --annotate-inferred-axioms {}", c.release_annotate_inferred_axioms)
        } else {
            String::new()
        };
        let assertions = if c.release_property_assertions.is_empty() {
            String::new()
        } else {
            format!(
                " --axiom-generators SubClass,PropertyAssertion --properties {}",
                c.release_property_assertions.join(",")
            )
        };
        format!(
            "reason --reasoner {} --equivalent-classes-allowed {} --exclude-tautologies {}{annotate}{assertions}",
            c.reasoner_named(),
            c.allow_equivalents,
            c.exclude_tautologies
        )
    };
    let materialize: String = match &c.release_materialize_object_properties {
        Some(props) if !props.is_empty() => format!(
            "materialize {} ",
            props.iter().map(|p| format!("--term {p} ")).collect::<String>()
        ),
        _ => String::new(),
    };
    // The `odk-1.5` build relaxes and reduces with the defaults of the command.
    let (relax, reduce) = match c.is_1_5() {
        true => ("relax", format!("reduce -r {}", c.reasoner)),
        false => ("relax $(RELAX_OPTIONS)", "reduce -r $(REASONER) $(REDUCE_OPTIONS)".to_string()),
    };
    let reduce = reduce.as_str();
    let date = if c.release_date { "--annotation oboInOwl:date \"$(OBODATE)\" " } else { "" };
    let written = put_in_place(c, "--output ", ".tmp.owl");
    let close = format!(
        "$(SHARED_ROBOT_COMMANDS) annotate --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) {date}{written}"
    );
    // What an artefact is made from: the edit file, the seeds it is cut against,
    // the components, the modules. The `odk-1.6` build has the components ahead
    // of the seeds.
    let made_from = |seeds: &str| {
        let components = if has_components { " $(OTHER_SRC)" } else { "" };
        match since_1_7 {
            true => format!("$(EDIT_PREPROCESSED){seeds}{components}"),
            false => format!("$(EDIT_PREPROCESSED){components}{seeds}"),
        }
    };
    let modules = if has_imports { " $(IMPORT_FILES)" } else { "" };
    let reasoned = c.release_use_reasoner;

    // Nothing that belongs to another ontology.
    if c.makes("base") {
        let classify = if reasoned { format!("{} {materialize}", reason(true)) } else { String::new() };
        let reduced = if reasoned { reduce } else { "" };
        b.rule(
            "$(ONT)-base.owl",
            &format!("{}{modules}", made_from("")),
            "",
            &[&format!(
                "$(ROBOT_RELEASE_IMPORT_MODE) {classify}{relax} {reduced} \
                 remove {}--axioms external --preserve-structure false --trim false \
                 $(SHARED_ROBOT_COMMANDS) \
                 annotate --link-annotation http://purl.org/dc/elements/1.1/type http://purl.obolibrary.org/obo/IAO_8000001 \
                 --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) {date}{written}",
                c.own_namespaces()
            )],
            &[],
        );
    }
    // The edit file and its components as written: no imports, no reasoning.
    if c.makes("baselite") {
        b.rule(
            "$(ONT)-baselite.owl",
            &made_from(""),
            "",
            &[&format!("$(ROBOT_RELEASE_IMPORT_MODE_BASE) {close}")],
            &[],
        );
    }
    // Imports merged in, classified.
    if c.makes("full") {
        b.rule(
            "$(ONT)-full.owl",
            &format!("{}{modules}", made_from("")),
            "",
            &[&format!(
                "$(ROBOT_RELEASE_IMPORT_MODE) {} {materialize}{relax} {reduce} {close}",
                reason(false)
            )],
            &[],
        );
    }
    // Imports merged in, nothing inferred.
    if c.makes("non-classified") {
        b.rule(
            "$(ONT)-non-classified.owl",
            &format!("{}{modules}", made_from("")),
            "",
            &[&format!("$(ROBOT_RELEASE_IMPORT_MODE) {close}")],
            &[],
        );
    }
    // The `odk-1.5` build relaxes what is left of the equivalences once more, and
    // declares the subsets and synonym types with the repository's own updates.
    let relaxed_again = if c.is_1_5() { "relax " } else { "" };
    let declared = match c.is_1_5() {
        true => {
            "query --update ../sparql/inject-subset-declaration.ru \
             --update ../sparql/inject-synonymtype-declaration.ru"
                .to_string()
        }
        false => format!(
            "normalize --base-iri {uribase} --subset-decls true --synonym-decls true \
             repair --merge-axiom-annotations true"
        ),
    };
    // Classified, then cut down to the ontology's own terms and the plain
    // hierarchy between them.
    if c.makes("simple") {
        let classify = if reasoned { reason(true) } else { String::new() };
        let reduced = if reasoned { reduce } else { "" };
        b.rule(
            "$(ONT)-simple.owl",
            &format!("{}{modules}", made_from(" $(SIMPLESEED)")),
            "",
            &[&format!(
                "$(ROBOT_RELEASE_IMPORT_MODE) {classify} {relax} \
                 remove --axioms equivalent {relaxed_again}\
                 filter --term-file $(SIMPLESEED) --select \"annotations ontology anonymous self\" --trim true --signature true \
                 {reduced} {declared} {close}"
            )],
            &[],
        );
    }
    // The same cut, without classifying first.
    if c.makes("simple-non-classified") {
        let reduced = if reasoned { reduce } else { "" };
        b.rule(
            "$(ONT)-simple-non-classified.owl",
            // It takes nothing from the modules, though the `odk-1.6` build has
            // them made first.
            &format!("{}{}", made_from(" $(SIMPLESEED)"), if since_1_7 { "" } else { modules }),
            "",
            &[&format!(
                "$(ROBOT_RELEASE_IMPORT_MODE_BASE) remove --axioms equivalent {reduced} \
                 filter --select ontology --term-file $(SIMPLESEED) --trim false {close}"
            )],
            &[],
        );
    }
    // The primary product with its translations merged in.
    if c.makes("international") {
        b.rule(
            "$(ONT)-international.owl",
            "$(ONT).owl $(TRANSLATIONS_OWL)",
            "",
            &[&format!("$(ROBOT) merge $(patsubst %, -i %, $^) {close}")],
            &[],
        );
    }
    // The simple cut, keeping only relationships over the listed relations.
    if c.makes("basic") {
        let classify = if reasoned { reason(true) } else { String::new() };
        b.rule(
            "$(ONT)-basic.owl",
            &format!("{}{modules}", made_from(" $(SIMPLESEED) $(KEEPRELATIONS)")),
            "",
            &[&format!(
                "$(ROBOT_RELEASE_IMPORT_MODE) {classify} {relax} \
                 remove --axioms equivalent \
                 remove --axioms disjoint \
                 remove --term-file $(KEEPRELATIONS) --select complement --select object-properties --trim true \
                 {relaxed_again}filter --term-file $(SIMPLESEED) --select \"annotations ontology anonymous self\" --trim true --signature true \
                 {reduce} {close}"
            )],
            &[],
        );
    }
    // An artefact the repository builds itself.
    for a in c.release_artefacts.iter().filter_map(|a| a.strip_prefix("custom-")) {
        if since_1_7 {
            let stated = format!("@echo \"       this artefact {}\"", super::makefile::stated_under("targets"));
            let recipe =
                ["@echo \"ERROR: You have configured a custom release artefact ($@);\"", &stated, "@false"];
            b.rule(&format!("{a}.owl"), "", "", &recipe, &[]);
            continue;
        }
        b.rule(
            &format!("{a}.owl"),
            "",
            "",
            &[&format!(
                "echo \"ERROR: You have configured a custom release artefact ($@); \
                 this release artefact {}\" && false",
                super::makefile::stated_under("targets")
            )],
            &[],
        );
    }
}

/// Commands for the people editing the ontology rather than for the release.
fn utilities(b: &mut Build, c: &Config) {
    let since_1_7 = c.is_1_7();
    // Some of them are not said to name no file in the `odk-1.6` build.
    let command = if since_1_7 { Build::phony } else { Build::rule };
    if since_1_7 {
        // The packages the repository's own scripts need, where it lists any.
        b.phony(
            "install_python_dependencies",
            "$(wildcard config/python-packages.txt)",
            "",
            &["@if [ -n \"$<\" ]; then python3 -m pip install --quiet --requirement $< ; fi"],
            &[],
        );
        b.phony(
            "apply_patches",
            "",
            "",
            &[&format!(
                "@if [ -d $(PATCHESDIR) ]; then \
                 odk-helper apply-patches --catalog $(CATALOG) {}--format {} $(SRC) $(PATCHESDIR) ; fi",
                if c.use_context { "--context $(CONTEXT_FILE) " } else { "" },
                if c.edit_format == "owl" { "ofn" } else { c.edit_format.as_str() }
            )],
            &[],
        );
    }
    command(
        b,
        "explain_unsat",
        "$(EDIT_PREPROCESSED)",
        "",
        &["$(ROBOT) explain -i $< -M unsatisfiability --unsatisfiable random:10 --explanation $(TMPDIR)/$@.md"],
        &[],
    );
    // Rewriting the edit file in its own serialization, so a diff shows only what
    // an editor changed.
    if if since_1_7 { c.edit_format == "obo" } else { c.edit_format.contains("obo") } {
        let (written, source) =
            if since_1_7 { ("$(TMPDIR)/normalized-$<", "$<") } else { ("$(TMPDIR)/NORM.tmp.obo", "$(SRC)") };
        b.phony(
            "normalize_obo_src",
            "$(SRC)",
            "",
            &[&if c.is_1_5() {
                format!(
                    "$(OWLTOOLS) $< --merge-axiom-annotations -o -f obo $(TMPDIR)/NORM.obo && \
                     $(ROBOT) convert -i $(TMPDIR)/NORM.obo -o {written} && mv {written} {source}"
                )
            } else {
                format!(
                    "$(ROBOT) repair -i $< --merge-axiom-annotations true \
                     convert -o {written} && mv {written} {source}"
                )
            }],
            &[],
        );
    }
    let format = if c.edit_format == "obo" { "obo --check false" } else { "ofn" };
    let written = if since_1_7 { "$(TMPDIR)/normalized-$<" } else { "$(TMPDIR)/normalise" };
    b.phony(
        "normalize_src",
        "$(SRC)",
        "",
        &[&format!("$(ROBOT) convert -i $< -f {format} -o {written} && mv {written} $<")],
        &[],
    );
    if c.documentation.is_some() {
        command(b, "update_docs", "", "", &["mkdocs gh-deploy --config-file ../../mkdocs.yaml"], &[]);
    }
    if c.is_1_5() {
        b.phony(
            "validate_idranges",
            "",
            "",
            &[&format!("amm $(SCRIPTSDIR)/validate_id_ranges.sc {}-idranges.owl", c.id)],
            &[],
        );
    } else {
        // The extended prefix map, for a repository's own rules to name as
        // `$(EXTENDED_PREFIX_MAP)`.
        let map = if since_1_7 { "$(ODK_RESOURCES_DIR)/obo.epm.json" } else { "/tools/obo.epm.json" };
        b.rule("$(EXTENDED_PREFIX_MAP)", map, "", &["cp $< $@"], &[]);
    }
    command(
        b,
        "validate-tsv",
        "$(TSV)",
        "$(TMPDIR)",
        &[if since_1_7 {
            "for FILE in $< ; do \
             tsvalid $$FILE > $(TMPDIR)/validate-tsv.txt ; \
             [ ! -s $(TMPDIR)/validate-tsv.txt ] || (cat $(TMPDIR)/validate-tsv.txt ; false) ; \
             done"
        } else {
            "for FILE in $< ; do \
             tsvalid $$FILE > $(TMPDIR)/validate.txt; \
             if [ -s $(TMPDIR)/validate.txt ]; then cat $(TMPDIR)/validate.txt && exit 1; fi ; \
             done"
        }],
        &[],
    );
    if !since_1_7 || c.use_dosdps {
        command(b, "validate-all-tsv", "$(ALL_TSV_FILES)", "", &["$(MAKE) validate-tsv TSV=\"$^\""], &[]);
    }
    let mut clean: Vec<&str> = Vec::new();
    if c.use_dosdps {
        clean.push("$(MAKE) pattern_clean");
    }
    let folders = if since_1_7 { "$(MIRRORDIR) $(TMPDIR)" } else { "$(MIRRORDIR) $(TMPDIR) $(UPDATEREPODIR)" };
    let empty = format!(
        "for dir in {folders} ; do \
         reldir=$$(realpath --relative-to=$$(pwd) $$dir) ; \
         case $$reldir in .*|\"\") ;; *) rm -rf $$reldir/* ;; esac \
         done"
    );
    clean.push(&empty);
    clean.push("rm -f $(CLEANFILES)");
    about::update(b);
    b.phony("clean", "", "", &clean, &[]);
    about::help(b, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two pattern targets of one name are both compared: plans that differ in
    /// the first alone differ, and the name is said once.
    #[test]
    fn two_targets_of_one_name_are_both_compared() {
        let pattern = |need: &str, command: &str| {
            let mut t = crate::spec::ArtefactSpec::named("{stem}.res").into_plan();
            t.needs = vec![need.to_string()];
            t.steps = vec![crate::plan::step::Step::Shell { command: command.to_string(), requires: Vec::new(), not_started_in_dry_run: false }];
            t
        };
        let plan = |first: &str| crate::plan::Plan {
            pattern_targets: vec![pattern("{stem}.one", first), pattern("{stem}.two", "second")],
            ..Default::default()
        };
        let (a, b) = (plan("first"), plan("other"));
        assert_eq!(differences(&comparable(&a), &comparable(&a), ("a", "a")), Vec::<String>::new());
        let found = differences(&comparable(&a), &comparable(&b), ("a", "b"));
        assert!(matches!(&found[..], [one] if one.starts_with("DIFFERS: target {stem}.res")), "{found:?}");
        assert_eq!(targets_changed_in_generated(&a, &b), ["{stem}.res"]);
    }
}
