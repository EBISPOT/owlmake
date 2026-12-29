//! The files a build configuration reads out of the image it was generated in.
//!
//! A recipe names them where the image has them: `cp /tools/obo.epm.json $@`, or
//! `$(ODK_RESOURCES_DIR)/obo.epm.json`, whose folder is the run's to name. A machine that
//! builds with owlmake has no such folder, and there are two kinds of file in it.
//!
//! - DATA: the extended prefix map, and the profile of the standard report. owlmake has the
//!   bytes, so the file is never missing: it is written into a folder of the run when a
//!   recipe comes to read it, and the recipe reads it there. The map is that of the release
//!   the build writes as ([`Release`]).
//! - PLUGINS of the ontology command. owlmake has the commands of each as its own and loads
//!   no plugin, so there is nothing it could write in their place: a build that needs the
//!   file of one is refused by its name.
//!
//! A machine that has the file, as the image itself does, reads its own.

use std::path::{Path, PathBuf};

use crate::sssom::release::Release;

/// A file of the image that owlmake has the bytes of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Data {
    /// The extended prefix map.
    PrefixMap,
    /// The checks of the standard report, each with its level.
    ReportProfile,
}

/// Where an image has each: ODK 1.6 in folders of its own, and ODK 1.7 in the folder
/// `ODK_RESOURCES_DIR` names, which is the first by the default of its rules and the second
/// in its image.
const DATA: [(&str, Data); 6] = [
    ("/tools/obo.epm.json", Data::PrefixMap),
    ("/tools/resources/obo.epm.json", Data::PrefixMap),
    ("/odk/resources/obo.epm.json", Data::PrefixMap),
    ("/tools/templates/src/ontology/profile.txt", Data::ReportProfile),
    ("/tools/resources/robot/profile.txt", Data::ReportProfile),
    ("/odk/resources/robot/profile.txt", Data::ReportProfile),
];

impl Data {
    fn name(self) -> &'static str {
        match self {
            Data::PrefixMap => "obo.epm.json",
            Data::ReportProfile => "profile.txt",
        }
    }

    fn bytes(self) -> &'static str {
        match self {
            Data::PrefixMap => Release::current().image_prefix_map(),
            Data::ReportProfile => crate::report::PROFILE,
        }
    }
}

/// `path` with one `/` between its parts, however many it is written with: a run may name a
/// folder with one after it.
fn plain(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut plain = String::with_capacity(path.len());
    for c in path.chars() {
        if c != '/' || !plain.ends_with('/') {
            plain.push(c);
        }
    }
    plain
}

/// The file of [`DATA`] that `path` names. It names one from the root, or as a path from
/// the directory a build runs in that leaves the repository (`../../../tools/obo.epm.json`).
fn data(path: &str) -> Option<Data> {
    let path = plain(path);
    let names = |at: &str| path.strip_suffix(at).is_some_and(|before| before.split('/').all(|part| part.is_empty() || part == ".."));
    DATA.iter().find(|(at, _)| names(at)).map(|(_, data)| *data)
}

/// Whether `path` names a file of the image that owlmake has the bytes of. It is never a
/// missing input, whatever the machine has there.
pub fn is_served(path: &str) -> bool {
    data(path).is_some()
}

/// Whether `path` names a plugin of the ontology command where an image keeps them.
pub fn is_a_plugin(path: &str) -> bool {
    let path = plain(path);
    path.ends_with(".jar") && ["/robot-plugins/", "/robot/plugins/"].iter().any(|folder| path.contains(folder))
}

/// The targets of a generated configuration that install plugins of the ontology command.
const INSTALLS_PLUGINS: [&str; 3] = ["all_robot_plugins", "custom_robot_plugins", "extra_robot_plugins"];

/// Whether `target`, a prerequisite, is a plugin of the ontology command, or a target that
/// installs them. What is built with one is built by a command of owlmake's, so nothing
/// waits for it, unless it is the file the image has ([`is_a_plugin`]), which a recipe
/// reads.
pub fn is_left_out(target: &str) -> bool {
    INSTALLS_PLUGINS.contains(&target) || (target.ends_with(".jar") && !is_a_plugin(target))
}

/// Why nothing makes `target`, where it is a plugin or installs plugins.
pub fn why_no_rule(target: &str) -> Option<&'static str> {
    let path = plain(target);
    let is_installed = path.ends_with(".jar") && path.rsplit('/').nth(1) == Some("plugins");
    (is_installed || is_a_plugin(target) || INSTALLS_PLUGINS.contains(&target)).then_some(
        "owlmake installs no ROBOT plugin and loads none: it has the commands of ODK's plugins as its own",
    )
}

/// Where a recipe that runs in `dir` finds the file of the image that `path` names, where
/// owlmake has the bytes and the machine has no such file.
///
/// Every place that resolves what a recipe reads comes through here: a shell line and the
/// source of a copy are resolved by different code.
pub fn served(path: &str, dir: &Path) -> Option<PathBuf> {
    let data = data(path)?;
    if Path::new(path).exists() || dir.join(path).exists() {
        return None;
    }
    super::run_dirs::shared_file(dir, data.name(), |file| Ok(std::fs::write(file, data.bytes())?)).ok()
}

/// `line`, a recipe line that runs in `dir`, with each path of it that names a file of the
/// image where [`served`] has it.
pub fn serve_in(line: &str, dir: &Path) -> String {
    if !DATA.iter().any(|(at, _)| line.contains(at.rsplit('/').next().unwrap_or(at))) {
        return line.to_string();
    }
    let ends_a_path = |c: char| c.is_whitespace() || "'\"`=;|&<>()".contains(c);
    let mut out = String::with_capacity(line.len());
    for piece in line.split_inclusive(ends_a_path) {
        let word = piece.trim_end_matches(ends_a_path);
        match served(word, dir) {
            Some(file) => out.push_str(&file.to_string_lossy()),
            None => out.push_str(word),
        }
        out.push_str(&piece[word.len()..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_the_image_is_told_by_where_the_image_has_it() {
        for path in [
            "/tools/obo.epm.json",
            "../../../tools/obo.epm.json",
            "/odk/resources//obo.epm.json",
            "/tools/resources/robot/profile.txt",
        ] {
            assert!(is_served(path), "{path}");
        }
        for path in ["tmp/obo.epm.json", "src/tools/obo.epm.json", "/data/tools/obo.epm.json", "profile.txt", "/tools/x.json"] {
            assert!(!is_served(path), "{path}");
        }
    }

    #[test]
    fn a_plugin_an_image_has_is_no_prerequisite_to_pass_over() {
        for path in ["/tools/robot-plugins/odk.jar", "/odk/resources/robot/plugins/kgcl.jar"] {
            assert!(is_a_plugin(path) && !is_left_out(path) && why_no_rule(path).is_some(), "{path}");
        }
        for name in ["all_robot_plugins", "tmp/plugins/odk.jar"] {
            assert!(is_left_out(name) && why_no_rule(name).is_some(), "{name}");
        }
        assert!(why_no_rule("bin/x.jar").is_none() && why_no_rule("out.txt").is_none());
    }

    #[test]
    fn a_line_reads_owlmakes_own_bytes_wherever_it_names_the_file() {
        let dir = std::env::temp_dir().join(format!("owlmake-image-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (line, data) in [
            ("cut -f2 \"/tools/templates/src/ontology/profile.txt\" | sort", Data::ReportProfile),
            ("jq . --slurpfile=/odk/resources/obo.epm.json x", Data::PrefixMap),
            ("cat </tools/obo.epm.json>out.json", Data::PrefixMap),
        ] {
            let given = serve_in(line, &dir);
            let file = given.split(['"', '=', '<', '>', ' ']).find(|word| word.ends_with(data.name())).unwrap();
            assert_eq!(std::fs::read_to_string(file).unwrap(), data.bytes(), "{given}");
            assert_eq!(given.replace(file, "@"), line.replace(DATA.iter().find(|(at, _)| line.contains(at)).unwrap().0, "@"));
        }
        assert_eq!(serve_in("cat tmp/obo.epm.json", &dir), "cat tmp/obo.epm.json");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
