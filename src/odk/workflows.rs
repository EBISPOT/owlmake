//! Read the toolchain a repo builds with, out of the repo's own CI.
//!
//! Ingest only. A hand-written Makefile names its own ROBOT — EFO's is
//! `ROBOT = ../../bin/robot` — and the version it names decides artefact BYTES:
//! from 1.9.9 on, a nested axiom annotation carries its own `meta`, so
//! `<ont>.json` has two different shapes depending on the version. A repo's
//! committed releases carry the shape of the version it pins, so ingest resolves
//! that version once and the plan records it.
//!
//! The repo states that version where every OBO repo states its toolchain: in
//! `.github/workflows/`. EFO's `copilot-setup-steps.yml` fetches
//! `ontodev/robot/releases/download/v1.9.7/robot.jar` — the jar its
//! `ROBOT = ../../bin/robot` launcher runs.
//!
//! An ODK repo pins ROBOT the other way — through the ODK image. Usually the
//! Makefile says so in `ODK_VERSION_MAKEFILE`, but MONDO's does not: it names
//! the image in `src/ontology/run.sh` (`IMAGE=${IMAGE:-odkfull:v1.6}`, the
//! script the generated Makefile itself tells you to run) and as the `container:`
//! of every workflow. Those are the repo's statement of its toolchain just as
//! much as the Makefile variable is, so `odk_image_version` reads them — the
//! wrapper first, since a workflow nobody has run for years still names the
//! image it was written for.
//!
//! Only an `odkfull`/`odklite` image maps to a ROBOT. EFO's workflows also carry
//! `obolibrary/odkfull:` containers, and neither provides the `robot` that
//! repo's `$(ROBOT)` resolves to — which is why the image is consulted only for
//! a repo whose Makefile the ODK generated, and for one whose recipes run plain
//! `robot` and is built by no workflow that installs one (`planner::declared_releases`).

use std::path::Path;

/// A dotted version, as a comparable tuple.
pub type Version = (u32, u32, u32);

/// The ROBOT release this repo's CI installs, if it names one.
pub fn ci_robot_version(root: &Path) -> Option<Version> {
    installed_by(root, |_| true)
}

/// The ROBOT release that a workflow this repo is built by installs: one that runs a make,
/// or that starts in an ODK image. Any other installs it for something else, such as an
/// assistant that is to call it by a path.
pub fn robot_its_builds_install(root: &Path) -> Option<Version> {
    installed_by(root, |workflow| ["odkfull", "odklite"].iter().any(|image| workflow.contains(image)) || super::lines::runs_a_make(workflow))
}

/// The ROBOT release installed by those workflows whose text `counts`.
fn installed_by(root: &Path, counts: impl Fn(&str) -> bool) -> Option<Version> {
    let mut found: Option<Version> = None;
    for entry in std::fs::read_dir(root.join(".github/workflows")).ok()?.flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|e| e == "yml" || e == "yaml") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for v in robot_releases(&text).into_iter().filter(|_| counts(&text)) {
            // The highest wins: a repo that pins one version for its build and an
            // older one somewhere incidental is built by the newer.
            if found.is_none_or(|f| v > f) {
                found = Some(v);
            }
        }
    }
    found
}

/// The ODK image this repo builds with, as the repo itself names it.
///
/// The wrapper script beside the Makefile wins — `run.sh`, or `odk.sh` — since
/// it is the entry point a person building this repo runs (`sh run.sh make …`),
/// so its default image is what that build actually gets. Failing that, the
/// `container:` of the workflows — the highest named, since a repo pinning one
/// version for its release and an older one for some incidental job is released
/// by the newer.
pub fn odk_image_version(root: &Path, dir: &Path) -> Option<Version> {
    for wrapper in ["run.sh", "odk.sh"] {
        if let Ok(text) = std::fs::read_to_string(dir.join(wrapper)) {
            if let Some(v) = odk_images(&text).into_iter().max() {
                return Some(v);
            }
        }
    }
    let mut found: Option<Version> = None;
    for entry in std::fs::read_dir(root.join(".github/workflows")).ok()?.flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|e| e == "yml" || e == "yaml") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for v in odk_images(&text) {
            if found.is_none_or(|f| v > f) {
                found = Some(v);
            }
        }
    }
    found
}

/// Every `odkfull:<tag>` / `odklite:<tag>` in one file, where the tag is
/// `v<version>` or a shell variable the file gives a default
/// (`ODK_TAG=${ODK_TAG:-v1.6.1}` … `odklite:$ODK_TAG`).
fn odk_images(text: &str) -> Vec<Version> {
    let mut out = Vec::new();
    for marker in ["odkfull:", "odklite:"] {
        let mut rest = text;
        while let Some(at) = rest.find(marker) {
            rest = &rest[at + marker.len()..];
            let tag = match rest.strip_prefix('$') {
                Some(var) => {
                    let var = var.trim_start_matches('{');
                    let end =
                        var.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(var.len());
                    shell_default(text, &var[..end])
                }
                None => {
                    let end = rest
                        .find(|c: char| !c.is_ascii_alphanumeric() && c != '.')
                        .unwrap_or(rest.len());
                    Some(&rest[..end])
                }
            };
            if let Some(v) = tag.and_then(|t| t.strip_prefix('v')).and_then(parse_version) {
                out.push(v);
            }
        }
    }
    out
}

/// What a shell script assigns `name` when its caller sets nothing: the value
/// of `name=VALUE`, or the default of `name=${name:-VALUE}`.
fn shell_default<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let value = line.trim().strip_prefix(name)?.strip_prefix('=')?;
        let value = value.trim_matches(|c| c == '"' || c == '\'');
        let value = match value.strip_prefix("${") {
            Some(inner) => inner.strip_prefix(name)?.strip_prefix(":-")?.strip_suffix('}')?,
            None => value,
        };
        (!value.is_empty()).then_some(value)
    })
}

/// The ROBOT an ODK image ships.
///
/// `odkfull:v1.5` ships ROBOT 1.9.5, `v1.5.1` to `v1.5.3` ship 1.9.6, `v1.5.4` ships
/// 1.9.7, `v1.6` ships 1.9.8, `v1.6.1` ships 1.9.10 and `v1.7` ships 1.9.11. An image
/// older than v1.5 is read as that one, and one newer than v1.7 as that, the oldest and
/// the newest ROBOT owlmake models.
pub fn odk_robot_version(odk: Version) -> Version {
    if odk > (1, 6, 1) {
        (1, 9, 11)
    } else if odk == (1, 6, 1) {
        (1, 9, 10)
    } else if odk >= (1, 6, 0) {
        (1, 9, 8)
    } else if odk > (1, 5, 3) {
        (1, 9, 7)
    } else if odk > (1, 5, 0) {
        (1, 9, 6)
    } else {
        (1, 9, 5)
    }
}

/// Every `ontodev/robot/releases/download/v<version>/…` in one workflow file.
fn robot_releases(text: &str) -> Vec<Version> {
    const MARKER: &str = "ontodev/robot/releases/download/v";
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(MARKER) {
        rest = &rest[at + MARKER.len()..];
        let end = rest.find('/').unwrap_or(rest.len());
        if let Some(v) = parse_version(&rest[..end]) {
            out.push(v);
        }
    }
    out
}

/// `1.9.10` → `(1, 9, 10)`; a missing component reads as zero.
fn parse_version(s: &str) -> Option<Version> {
    let core = s.split(['-', '_']).next()?;
    if core.is_empty() || !core.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut it = core.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    Some((it.next()?, it.next().unwrap_or(0), it.next().unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_robot_release_a_workflow_installs() {
        let text = "        run: |\n          curl -L \
             https://github.com/ontodev/robot/releases/download/v1.9.7/robot.jar \
             -o ~/.jar-cache/robot.jar\n";
        assert_eq!(robot_releases(text), vec![(1, 9, 7)]);
    }

    #[test]
    fn an_odk_container_is_not_a_robot_release() {
        assert!(robot_releases("    container: obolibrary/odkfull:v1.5.1\n").is_empty());
    }

    #[test]
    fn reads_the_odk_image_a_workflow_runs_in() {
        assert_eq!(odk_images("    container: obolibrary/odkfull:v1.6\n"), vec![(1, 6, 0)]);
        assert_eq!(odk_images("    container: obolibrary/odklite:v1.5.4\n"), vec![(1, 5, 4)]);
    }

    #[test]
    fn reads_the_odk_image_run_sh_defaults_to() {
        // MONDO's `src/ontology/run.sh`, which its Makefile documents as the way
        // to run the build — and the only place MONDO names a version.
        assert_eq!(odk_images("IMAGE=${IMAGE:-odkfull:v1.6}\n"), vec![(1, 6, 0)]);
    }

    #[test]
    fn reads_the_odk_image_a_wrapper_names_through_a_variable() {
        let text = "ODK_TAG=${ODK_TAG:-v1.6.1}\n\ndocker run -v $PWD/:/work --rm -ti \
                    obolibrary/odklite:$ODK_TAG \"$@\"\n";
        assert_eq!(odk_images(text), vec![(1, 6, 1)]);
        assert_eq!(odk_images("TAG=v1.5\nimage=obolibrary/odkfull:${TAG}\n"), vec![(1, 5, 0)]);
        // A tag that is no release names no version.
        assert!(odk_images("ODK_TAG=${ODK_TAG:-latest}\nobolibrary/odkfull:$ODK_TAG\n").is_empty());
        assert!(odk_images("obolibrary/odkfull:$UNSET\n").is_empty());
    }

    #[test]
    fn the_odk_image_decides_which_robot_a_repo_writes_as() {
        assert_eq!(odk_robot_version((1, 6, 0)), (1, 9, 8));
        assert_eq!(odk_robot_version((1, 6, 1)), (1, 9, 10));
        assert_eq!(odk_robot_version((1, 7, 0)), (1, 9, 11));
        assert_eq!(odk_robot_version((1, 5, 4)), (1, 9, 7));
        assert_eq!(odk_robot_version((1, 5, 3)), (1, 9, 6));
        assert_eq!(odk_robot_version((1, 5, 1)), (1, 9, 6));
        assert_eq!(odk_robot_version((1, 5, 0)), (1, 9, 5));
    }
}
