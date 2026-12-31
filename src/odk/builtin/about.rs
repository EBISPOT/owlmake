//! The targets a build says something of itself under: `odkversion`, `config_check`,
//! `help`, `update_repo` and those that provide plugins.
//!
//! None of them makes a file of the ontology, and a workflow or a person runs each by name.
//!
//! - `odkversion` says whose build it is and what the tools are: the release whose rules the
//!   standard build has, and owlmake's version for each tool ([`crate::cmd::config_check`]),
//!   since owlmake is every one of them. Every run of the checks opens with it.
//! - `config_check` says whether the build is in step with its configuration. The build is
//!   made out of the file each time it starts, so there is nothing that could be out of step
//!   with it.
//! - `help` prints the targets a repository of this configuration has, and what each is for.
//! - `update_repo` brings the files of the repository into step with its options, which is
//!   owlmake's `update-repo` ([`crate::odk::update`]).
//! - `all_robot_plugins` says which plugins of the ontology command owlmake runs the commands
//!   of itself ([`crate::cmd::plugins`]). It needs `extra_robot_plugins`, which
//!   names those the repository's options do, and `custom_robot_plugins`, for the rules the
//!   repository writes.

use super::{Build, Config};

/// `odkversion` and `config_check`, which `all_odk` opens with.
pub(super) fn versions(b: &mut Build, c: &Config) {
    let release = c.odk_version_makefile();
    let (said, tools) = match c.is_1_7() {
        true => (format!("@echo \"INFO: ODK Makefile {release}\""), "@odk-helper info --tools"),
        false => ("@echo \"ODK Makefile $(ODK_VERSION_MAKEFILE)\"".to_string(), "@odk-info --tools"),
    };
    b.phony("odkversion", "", "", &[&said, tools], &[]);
    let level = if c.is_1_7() { "INFO: " } else { "" };
    b.phony("config_check", "", "", &[&format!("@echo \"{level}Repository is up-to-date.\"")], &[]);
}

/// `update_repo`.
pub(super) fn update(b: &mut Build) {
    b.phony("update_repo", "", "", &[crate::odk::makefile::managed::UPDATE], &[]);
}

/// `custom_robot_plugins`, `extra_robot_plugins` and `all_robot_plugins`. The second is one
/// of the `odk-1.7` build only where the repository names a plugin.
pub(super) fn plugins(b: &mut Build, c: &Config) {
    let named: Vec<String> = c.robot_plugins.iter().map(|name| format!("$(ROBOT_PLUGINS_DIRECTORY)/{name}.jar")).collect();
    b.phony("custom_robot_plugins", "", "", &[], &[]);
    let mut needs = "custom_robot_plugins".to_string();
    if !c.is_1_7() || !named.is_empty() {
        b.phony("extra_robot_plugins", &named.join(" "), "", &[], &[]);
        needs.push_str(" extra_robot_plugins");
    }
    b.phony("all_robot_plugins", &needs, "", &[crate::odk::makefile::managed::PROVIDE_ALL], &[]);
}

/// `help`, and the variable it prints, which every process a step starts finds in its
/// environment.
pub(super) fn help(b: &mut Build, c: &Config) {
    let (name, text) = match c.is_1_7() {
        true => ("ODK_HELP_MESSAGE", help_of_1_7(c)),
        false => ("data", help_before_1_7(c)),
    };
    b.phony("help", "", "", &[&format!("@echo \"$${name}\"")], &[]);
    b.var(name, text);
    b.m.export(name);
}

/// The blocks of a text that are said, one after another.
fn said(blocks: Vec<(bool, String)>) -> String {
    blocks.into_iter().filter(|(said, _)| *said).map(|(_, text)| text).collect()
}

fn help_before_1_7(c: &Config) -> String {
    let id = &c.id;
    let is_1_5 = c.is_1_5();
    said(vec![
        (true, format!("Usage: [IMAGE=(odklite|odkfull)] [ODK_DEBUG=yes] sh run.sh make [(IMP|MIR|IMP_LARGE|PAT)=(false|true)] command

----------------------------------------
	Command reference
----------------------------------------

Core commands:
* prepare_release:	Run the entire release pipeline. Use make IMP=false prepare_release to avoid rerunning the imports
* prepare_release_fast:	Run the entire release pipeline without refreshing imports, recreating components or recompiling patterns.
* update_repo:		Update the ODK repository setup using the config file {id}-odk.yaml{}
* test:			Running all validation tests
* test_fast:		Runs the test suite, but without updating imports or components
* odkversion:		Show the current version of the ODK Makefile and ROBOT.
* clean:		Delete all temporary files
* help:			Print ODK Usage information
* public_release:	Uploads the release file to a release management system, such as GitHub releases. Must be configured.


Imports management:
* refresh-imports:			Refresh all imports and mirrors.
* recreate-components:			Recreate all components.
* no-mirror-refresh-imports:		Refresh all imports without downloading mirrors.
* refresh-imports-excluding-large:	Refresh all imports and mirrors, but skipping the ones labelled as 'is_large'.
* refresh-%:				Refresh a single import, i.e. refresh-go will refresh 'imports/go_import.owl'.
* no-mirror-refresh-%:			Refresh a single import without updating the mirror, i.e. refresh-go will refresh 'imports/go_import.owl'.
* mirror-%:				Refresh a single mirror.
", if is_1_5 { "" } else { " (DEPRECATED)" })),
        (c.use_dosdps, format!("
DOSDP templates
* dosdp:			Run the DOSDP patterns pipeline: Run tests, then build OWL files from the tables.
* patterns:			Alias of the 'dosdp' command
* pattern_clean:		Delete all temporary pattern files
* dosdp_validation:		Run all validation checks on DOSDP template files and tables
* pattern_schema_checks:	Alias of the 'dosdp_validation' command
* update_patterns:		Pull updated patterns listed in dosdp-patterns/external.txt
* dosdp-matches-%:		Run the DOSDP matches/query pipeline as configured in your {id}-odk.yaml file.
")),
        (c.use_dosdps && !is_1_5, "* dosdp-docs-%:                 Generate the documentation for a given DOSDP pipeline.
".to_string()),
        (true, format!("
Editor utilities:
* validate_idranges:	Make sure your ID ranges file is formatted correctly
* normalize_src:	Load and save your {id}-edit file after you to make sure its serialised correctly")),
        (c.edit_format.contains("obo"), format!("
* normalize_obo_src:	Load and save your {id}-edit.obo file after you to merge duplicate annotation assertions")),
        (true, format!("
* explain_unsat:	If you have unsatisfiable classes, this command will create a markdown file (tmp/explain_unsat.md) which will explain all your unsatisfiable classes
* validate-all-tsv:	Check all your tsv files for possible problems in syntax. Use ALL_TSV_FILES variable to list files
* validate-tsv:		Check a tsv file for syntactic problems with tsvalid. Use TSV variable to pass filepath, e.g. make TSV=../my.tsv validate-tsv.
* release_diff:	Create a diff between the current release and the new release

Additional build commands (advanced users)
* all:			Run the entire pipeline (like prepare_release), but without copying the release files to the release directory.
* all_subsets:		Build all subsets
* custom_reports:	Generate all custom sparql reports you have configured in your {id}-odk.yaml file.
* all_assets:		Build all assets
* show_assets:		Print a list of all assets that would be build by the release pipeline
* all_mappings:		Update all SSSOM mapping sets

Additional QC commands (advanced users)
* robot_reports:	Run all configured ROBOT reports
* validate_profile_%:	Run an OWL2 DL profile validation check, for example validate_profile_{id}-edit.owl.
* reason_test: Run a basic reasoning test

Examples: 
* sh run.sh make IMP=false prepare_release
{}* sh run.sh make test

Tricks:
{}* Use the IMAGE parameter to the run.sh script to use a different image like odklite
* Use ODK_DEBUG=yes sh run.sh make ... to print information about timing and debugging
",
            if is_1_5 { "* sh run.sh make update_repo\n" } else { "" },
            if is_1_5 {
                "* Add -B to the end of your command to force re-running it even if nothing has changed\n"
            } else {
                "* To forcefully rebuild a target even if nothing has changed, either
  invoke the 'clean' target (which will wipe out intermediate files)
  or touch a file that your target depends on (typically the -edit file).\n"
            }
        )),
        (!is_1_5, "
Updating the repository:
(to apply changes to the ODK configuration or switch to a newer ODK version)
* sh run.sh update_repo
".to_string()),
    ])
}

fn help_of_1_7(c: &Config) -> String {
    let id = &c.id;
    let group = c.import_group.as_ref();
    let one_by_one = group
        .is_some_and(|g| !g.use_base_merging || g.products.iter().any(|p| g.is_special(p, c.standard)));
    said(vec![
        (true, "Usage: [ODK_IMAGE=(odklite|odkfull)] [ODK_DEBUG=yes] sh run.sh make [(MIR|IMP|IMP_LARGE|COMP|PAT)=(false|true)] command

   or: odkrun [--lite] [--debug] make [(MIR|IMP|IMP_LARGE|COMP|PAT)=(false|true)] command

----------------------------------------
	Command reference
----------------------------------------

Core commands:
* prepare_release:	Run the entire release pipeline. Use make MIR=false prepare_release to
			avoid refreshing remote resources.
* prepare_release_fast:	Run the entire release pipeline without refreshing imports, recreating
			components or recompiling patterns.
* test:			Running all validation tests.
* test_fast:		Runs the test suite, but without updating imports or components.
* odkversion:		Show the current version of the ODK Makefile and ROBOT.
* clean:		Delete all temporary files.
* help:			Print ODK Usage information.
* public_release:	Uploads the release file to a release management system, such as GitHub
			releases. Must be configured.

".to_string()),
        (group.is_some(), "Imports management:
* refresh-imports:			Refresh all imports and mirrors.
* recreate-components:			Recreate all components.
* no-mirror-refresh-imports:		Refresh all imports without downloading mirrors.
* refresh-imports-excluding-large:	Refresh all imports and mirrors, but skipping the ones labelled
					as 'is_large'.
".to_string()),
        (group.is_some() && one_by_one, "* refresh-%:				Refresh a single import
					(i.e. refresh-go will refresh 'imports/go_import.owl').
* no-mirror-refresh-%:			Refresh a single import without updating the mirror
					(i.e. refresh-go will refresh 'imports/go_import.owl').
".to_string()),
        (group.is_some(), "* $(MIRRORDIR)/%.owl:				Refresh a single mirror.

".to_string()),
        (c.use_dosdps, "DOSDP templates
* dosdp:			Run the DOSDP patterns pipeline: Run tests, then build OWL files
				from the tables.
* patterns:			Alias of the 'dosdp' command.
* pattern_clean:		Delete all temporary pattern files.
* dosdp_validation:		Run all validation checks on DOSDP template files and tables.
* pattern_schema_checks:	Alias of the 'dosdp_validation' command.
* update_patterns:		Pull updated patterns listed in dosdp-patterns/external.txt.
* dosdp-matches-%:		Run the DOSDP matches/query pipeline as configured in your project.
* dosdp-docs-%:                 Generate the documentation for a given DOSDP pipeline.

".to_string()),
        (c.use_mappings, "SSSOM mappings
* validate_mappings:	Validate all mapping sets.
* validate-sssom-%:	Validate a single mapping set.
* check-sssom-%:	Check a single mapping set. Compared to validation, this may
			provide more details about why a set is invalid.
* normalize_mappings:	Ensure all mapping sets are in canonical SSSOM/TSV format.
* normalize-sssom-%:	Normalize a single mapping set.

".to_string()),
        (true, format!("Editor utilities:
* validate_idranges:	Make sure your ID ranges file is formatted correctly.
* normalize_src:	Load and save your {id}-edit file after you to make sure it is
			serialised correctly
")),
        (c.edit_format == "obo", format!("* normalize_obo_src:	Load and save your {id}-edit.obo file after you to merge
			duplicate annotation assertions.
")),
        (true, "* explain_unsat:	Produce explanations (in $(TMPDIR)/explain_unsat.md) for a random sample of
			unsatisfiable classes in your ontology (if any).
".to_string()),
        (c.use_dosdps, "* validate-all-tsv:	Check all your tsv files for possible problems in syntax.
".to_string()),
        (true, "* release_diff:		Create a diff between the current release and the new release
* apply_patches:	Apply any patch found in $(PATCHESDIR).

Additional build commands (advanced users):
* all:			Run the entire pipeline (like prepare_release), but without copying the
			release files to the release directory.
".to_string()),
        (c.subset_group.is_some(), "* all_subsets:		Build all subsets.
".to_string()),
        (c.use_mappings, "* all_mappings:		Update all SSSOM mapping sets.
".to_string()),
        (true, format!("* custom_reports:	Generate all custom sparql reports you have configured in your project.
* all_assets:		Build all assets.
* show_assets:		Print a list of all assets that would be build by the release pipeline.

Additional QC commands (advanced users):
* robot_reports:	Run all configured ROBOT reports.
* validate_profile_%:	Run an OWL2 DL profile validation check on an arbitrary file
			(i.e. validate_profile_{id}-edit.owl).
* reason_test:		Run a basic reasoning test.

Examples:
* sh run.sh make IMP=false prepare_release
* sh run.sh make test

Tricks:
* To forcefully rebuild a target even if nothing has changed, either
  invoke the 'clean' target (which will wipe out intermediate files)
  or touch a file that your target depends on (typically the -edit file).
* Use the ODK_IMAGE parameter to the run.sh script to use a different image like odklite
  (or use odkrun's --image option).
* Use ODK_DEBUG=yes sh run.sh make ... to print information about timing and debugging
  (or use odkrun's --debug option).

Updating the repository:
(to apply changes to the ODK configuration or switch to a newer ODK version)
* sh run.sh update_repo
  (or odkrun odk update)
")),
    ])
}
