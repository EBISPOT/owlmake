//! A plan stands in for the build configuration it was written from, so a
//! build from the plan runs each command when the build needs it — and writing
//! the plan runs none of them, except where the plan's own shape depends on
//! the answer, which it then says.
//!
//! Nor does a plan hold anything of whoever asked for it: what a run assigns on
//! its command line, or has in its environment, reaches the build that run
//! does and no plan.
//!
//! Every directory under `tests/fixtures/plan-time` is a small repository, and
//! every test here runs over all of them: a fixture added there is held to all
//! of them without a line written here. `scripts/gen_plan_time_fixture.sh`
//! describes a fixture's files and records, from GNU Make, what its build
//! writes; that record is what owlmake is compared with.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_om"))
}

/// The fixtures, by name.
fn fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plan-time");
    let mut out: Vec<PathBuf> = std::fs::read_dir(&root)
        .expect("tests/fixtures/plan-time")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("tree").is_dir())
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no fixtures under {}", root.display());
    out
}

fn name(fixture: &Path) -> String {
    fixture.file_name().unwrap().to_string_lossy().into_owned()
}

/// The lines of a fixture's file `file`, or none when it has no such file.
fn lines(fixture: &Path, file: &str) -> Vec<String> {
    std::fs::read_to_string(fixture.join(file))
        .map(|t| t.lines().map(str::to_string).filter(|l| !l.trim().is_empty()).collect())
        .unwrap_or_default()
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if src.is_dir() {
            copy_tree(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

/// A fresh copy of the fixture's repository, for `test`.
fn repository(fixture: &Path, test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("owlmake_plan_time_{}_{test}_{}", std::process::id(), name(fixture)));
    let _ = std::fs::remove_dir_all(&dir);
    copy_tree(&fixture.join("tree"), &dir);
    dir
}

/// Lay what changed in the meantime over the repository.
fn change_the_world(fixture: &Path, dir: &Path) {
    if fixture.join("world").is_dir() {
        copy_tree(&fixture.join("world"), dir);
    }
}

/// Every file under `dir`, by its path from there.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// The files `after` holds that `before` lacks or holds differently.
fn written(before: &BTreeMap<String, Vec<u8>>, after: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<u8>> {
    after.iter().filter(|(k, v)| before.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn om(dir: &Path, args: &[&str]) -> (bool, String, String) {
    om_under(dir, args, &Assigned::default())
}

/// What a run is given besides its targets: assignments on its command line,
/// and variables in its environment.
#[derive(Default, Clone)]
struct Assigned {
    args: Vec<String>,
    env: Vec<(String, String)>,
}

impl Assigned {
    /// One line of a fixture's file: `NAME=value`, or `env NAME=value`.
    fn add(&mut self, line: &str) {
        match line.strip_prefix("env ") {
            Some(rest) => {
                let (name, value) = rest.split_once('=').expect("env NAME=value");
                self.env.push((name.to_string(), value.to_string()));
            }
            None => self.args.push(line.to_string()),
        }
    }

    /// What the fixture's `file` says a run is given.
    fn of(fixture: &Path, file: &str) -> Assigned {
        let mut out = Assigned::default();
        lines(fixture, file).iter().for_each(|l| out.add(l));
        out
    }
}

/// Run om with `args`, then the assignments of `under`, in its environment.
fn om_under(dir: &Path, args: &[&str], under: &Assigned) -> (bool, String, String) {
    let out = bin()
        .args(args)
        .args(&under.args)
        .envs(under.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .current_dir(dir)
        .env("RUST_BACKTRACE", "0")
        .output()
        .expect("running om");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The listings a plan file records, each as a fixture's `plan-lists` writes
/// it: the pattern, then ` without TEXT` for each text it leaves names out by.
fn recorded_listings(plan: &str) -> Vec<String> {
    let plan: serde_yaml::Value = serde_yaml::from_str(plan).expect("the plan file is YAML");
    let mut out: Vec<String> = plan
        .get("listings")
        .and_then(|l| l.as_sequence())
        .into_iter()
        .flatten()
        .map(|l| {
            let mut line = l["pattern"].as_str().expect("a listing's pattern").to_string();
            assert!(l["names"].is_sequence(), "a listing states its names: {l:?}");
            for text in l.get("excluding").and_then(|e| e.as_sequence()).into_iter().flatten() {
                line.push_str(&format!(" without {}", text.as_str().unwrap()));
            }
            line
        })
        .collect();
    out.sort();
    out
}

/// The listings a shown plan says it states files from, by their patterns.
fn shown_listings(stdout: &str) -> Vec<String> {
    let mut out: Vec<String> = stdout
        .lines()
        .filter_map(|l| {
            let (_, rest) = l.split_once(" file(s) there are of `")?;
            Some(rest.split_once('`')?.0.to_string())
        })
        .collect();
    out.sort();
    out
}

fn targets(fixture: &Path) -> Vec<String> {
    let named = lines(fixture, "targets");
    if named.is_empty() { vec!["out.txt".to_string()] } else { named }
}

fn is_refused(fixture: &Path) -> bool {
    fixture.join("refused").is_file()
}

/// Showing a plan, listing its targets and writing its file run no command at
/// all: the tree is as it was, apart from the plan file where one was asked
/// for. Where the plan's shape depends on a listing, owlmake reads the
/// directory itself, the shown plan says so, and the plan file records it by
/// its pattern and the names the pattern gave — the listings the fixture's
/// `plan-lists` names, and no others, with nothing of how the configuration
/// spelled them. Building an unrelated target writes exactly what GNU Make
/// writes for it.
#[test]
fn writing_a_plan_runs_only_what_its_shape_depends_on() {
    for fixture in fixtures().iter().filter(|f| !is_refused(f)) {
        let mut expected = lines(fixture, "plan-lists");
        expected.sort();
        let first = targets(fixture).remove(0);
        for (label, args) in [
            ("plan-only", vec!["make", "--plan-only"]),
            ("plan-only-target", vec!["make", "--plan-only", first.as_str()]),
            ("list-targets", vec!["make", "--list-targets"]),
            ("list-files", vec!["make", "--list-files"]),
            ("regenerate", vec!["make", "--regenerate", "--plan-only"]),
        ] {
            let dir = repository(fixture, label);
            let before = files(&dir);
            let (ok, stdout, stderr) = om(&dir, &args);
            assert!(ok, "{} {label}: {stderr}", name(fixture));
            let changed: Vec<String> = written(&before, &files(&dir))
                .into_keys()
                .filter(|f| !(label == "regenerate" && f == "owlmake.yaml"))
                .collect();
            assert!(
                changed.is_empty(),
                "{} {label}: writing the plan wrote {changed:?}\n{stderr}",
                name(fixture)
            );
            assert!(!stderr.contains("make: ran `"), "{} {label}: a command was run\n{stderr}", name(fixture));
            if label == "plan-only" {
                let patterns: Vec<String> =
                    expected.iter().map(|l| l.split(" without ").next().unwrap().to_string()).collect();
                assert_eq!(
                    shown_listings(&stdout),
                    patterns,
                    "{}: the listings the shown plan names, against the fixture's `plan-lists`\n{stdout}",
                    name(fixture)
                );
            }
            if label == "regenerate" {
                let plan = std::fs::read_to_string(dir.join("owlmake.yaml")).expect("the plan file");
                assert_eq!(
                    recorded_listings(&plan),
                    expected,
                    "{}: the listings the plan file records, against the fixture's `plan-lists`\n{plan}",
                    name(fixture)
                );
                for held in lines(fixture, "plan-holds") {
                    assert!(plan.contains(held.as_str()), "{}: the plan does not hold `{held}`\n{plan}", name(fixture));
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
        if let Some(unrelated) = lines(fixture, "unrelated").first() {
            let dir = repository(fixture, "unrelated");
            let before = files(&dir);
            let (ok, _, stderr) = om(&dir, &["make", unrelated]);
            assert!(ok, "{} unrelated: {stderr}", name(fixture));
            let wrote = written(&before, &files(&dir));
            let make_wrote = files(&fixture.join("expect-unrelated"));
            assert_eq!(
                wrote.keys().collect::<Vec<_>>(),
                make_wrote.keys().collect::<Vec<_>>(),
                "{}: building `{unrelated}` wrote other files than GNU Make does\n{stderr}",
                name(fixture)
            );
            assert_eq!(wrote, make_wrote, "{}: building `{unrelated}`", name(fixture));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// A configuration whose plan cannot be stated — it computes the plan's shape
/// from a file the build has yet to make, or reads at the start of a run a
/// file the run writes — is refused, the refusal names what it cannot state,
/// and nothing has been run to find that out.
#[test]
fn a_plan_that_cannot_be_stated_is_refused_by_name() {
    let mut seen = 0;
    for fixture in fixtures().iter().filter(|f| is_refused(f)) {
        seen += 1;
        let dir = repository(fixture, "refused");
        let before = files(&dir);
        for args in [vec!["make", "--plan-only"], vec!["make", "--list-targets"], vec!["make", "out.txt"]] {
            let (ok, _, stderr) = om(&dir, &args);
            assert!(!ok, "{} {args:?}: planned\n{stderr}", name(fixture));
            for named in lines(fixture, "refused") {
                assert!(stderr.contains(&named), "{} {args:?}: the refusal does not name `{named}`\n{stderr}", name(fixture));
            }
        }
        assert!(written(&before, &files(&dir)).is_empty(), "{}: a refused plan wrote files", name(fixture));
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(seen > 0, "no fixture is refused");
}

/// The plan written after what the build READS has changed — the contents of
/// its files, the time — is the plan written before, byte for byte. A
/// difference is a value taken while the plan was written and kept.
#[test]
fn a_plan_does_not_change_when_only_data_does() {
    for fixture in fixtures().iter().filter(|f| !is_refused(f)) {
        let plan = |test: &str, changed: bool| {
            let dir = repository(fixture, test);
            let mut args = vec!["make", "--regenerate", "--plan-only"];
            if changed {
                change_the_world(fixture, &dir);
                args.push("CLOCK=2001-02-03T04:05");
            }
            let (ok, _, stderr) = om(&dir, &args);
            assert!(ok, "{} {test}: {stderr}", name(fixture));
            let text = std::fs::read_to_string(dir.join("owlmake.yaml")).expect("the plan file");
            let _ = std::fs::remove_dir_all(&dir);
            text
        };
        let (before, after) = (plan("data-before", false), plan("data-after", true));
        assert_eq!(before, after, "{}: the plan changed with the data", name(fixture));
    }
}

/// A listing is the one thing a plan reads off the repository, and the plan
/// says which it read (`listings:`). So a file added where a recorded listing
/// looks is a change to what the build does, and it shows as a change of the
/// plan: a fixture's `grown/` adds such a file, and the plan written over it
/// differs from the plan written before. A fixture whose plan records no
/// listing has nothing a new file could change this way.
#[test]
fn a_plan_changes_when_a_listing_it_records_would() {
    let mut seen = 0;
    for fixture in fixtures().iter().filter(|f| f.join("grown").is_dir()) {
        seen += 1;
        let plan = |test: &str, grown: bool| {
            let dir = repository(fixture, test);
            if grown {
                copy_tree(&fixture.join("grown"), &dir);
            }
            let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
            assert!(ok, "{} {test}: {stderr}", name(fixture));
            let text = std::fs::read_to_string(dir.join("owlmake.yaml")).expect("the plan file");
            let _ = std::fs::remove_dir_all(&dir);
            text
        };
        let (before, after) = (plan("listing-before", false), plan("listing-after", true));
        assert!(before.contains("listings:"), "{}: the plan records no listing\n{before}", name(fixture));
        assert_ne!(before, after, "{}: a file its listing matches was added and the plan is the same", name(fixture));
    }
    assert!(seen > 0, "no fixture grows");
}

/// The files a fixture's change of the tree adds (`grown/`) or takes away
/// (`gone`), by their paths in the tree.
fn changed_files(fixture: &Path, change: &str) -> Vec<String> {
    if change == "gone" {
        return lines(fixture, "gone");
    }
    files(&fixture.join("grown")).into_keys().collect()
}

/// Make the fixture's `change` to the repository in `dir`.
fn change_the_tree(fixture: &Path, change: &str, dir: &Path) {
    if change == "gone" {
        for file in lines(fixture, "gone") {
            std::fs::remove_file(dir.join(file)).unwrap();
        }
    } else {
        copy_tree(&fixture.join("grown"), dir);
    }
}

/// A plan states the files a pattern named when it was written, and a build
/// from the plan alone reads each pattern again before it runs a step. Where
/// a file has appeared under one (`grown/`) or gone from under one (`gone`),
/// the build fails: it names the pattern, the file, and the plan file that
/// states the old names, writes nothing, and does not ask for the plan to be
/// regenerated from a build configuration that is no longer there. With the
/// Makefile still in the tree the plan is written afresh from the changed
/// tree, and the build writes what GNU Make writes for it.
#[test]
fn a_plan_alone_fails_by_name_when_a_listing_it_records_no_longer_holds() {
    let mut seen = BTreeMap::new();
    for change in ["grown", "gone"] {
        for fixture in fixtures().iter().filter(|f| f.join(change).exists()) {
            *seen.entry(change).or_insert(0) += 1;
            let label = format!("{} {change}", name(fixture));
            let mut build = vec!["make".to_string()];
            build.extend(targets(fixture));
            let build: Vec<&str> = build.iter().map(String::as_str).collect();

            // Planned before the change, built from the plan alone after it.
            let dir = repository(fixture, &format!("holds-{change}"));
            let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
            assert!(ok, "{label}: {stderr}");
            std::fs::remove_file(dir.join("Makefile")).unwrap();
            change_the_tree(fixture, change, &dir);
            let before = files(&dir);
            let (ok, _, stderr) = om(&dir, &build);
            assert!(!ok, "{label}: a build from the plan alone went ahead\n{stderr}");
            let patterns: Vec<String> = lines(fixture, "plan-lists")
                .iter()
                .map(|l| l.split(" without ").next().unwrap().to_string())
                .collect();
            assert!(
                patterns.iter().any(|p| stderr.contains(&format!("the files of `{p}`"))),
                "{label}: the build names none of the patterns {patterns:?}\n{stderr}"
            );
            for file in changed_files(fixture, change) {
                let said = format!("`{file}` is {}", if change == "gone" { "gone" } else { "new" });
                assert!(stderr.contains(&said), "{label}: the build does not say {said}\n{stderr}");
            }
            assert!(stderr.contains("`owlmake.yaml` states them under `listings`"), "{label}: {stderr}");
            assert!(!stderr.to_lowercase().contains("regenerat"), "{label}: asks for a regeneration\n{stderr}");
            assert!(written(&before, &files(&dir)).is_empty(), "{label}: the failed build wrote files");
            let _ = std::fs::remove_dir_all(&dir);

            // With the Makefile, the plan is the changed tree's.
            let expected = files(&fixture.join(format!("expect-{change}")));
            assert!(!expected.is_empty(), "{label}: no recorded build; run scripts/gen_plan_time_fixture.sh");
            let dir = repository(fixture, &format!("fresh-{change}"));
            change_the_tree(fixture, change, &dir);
            let (ok, _, stderr) = om(&dir, &build);
            assert!(ok, "{label} from a fresh plan: {stderr}");
            let built = files(&dir);
            for (file, bytes) in &expected {
                assert_eq!(
                    built.get(file).map(|b| String::from_utf8_lossy(b).into_owned()),
                    Some(String::from_utf8_lossy(bytes).into_owned()),
                    "{label}: `{file}` built from a fresh plan, against GNU Make ({})\n{stderr}",
                    lines(fixture, "MAKE_VERSION").join(" ")
                );
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(seen.get("grown").is_some_and(|n| *n >= 5), "fixtures that grow: {seen:?}");
    assert!(seen.get("gone").is_some_and(|n| *n >= 2), "fixtures that lose a file: {seen:?}");
}

/// The files a plan states because a pattern named them are compared with
/// the directory again before each target's steps. A fixture with a
/// `build-stops` has a step that writes a file under a pattern its plan
/// records: the target that step belongs to is built, and the build stops
/// before the next one, saying what `build-stops` holds — the pattern, the
/// file, that the files were the plan's when the build started, and the
/// target that was about to run. It stops the same way from the plan alone
/// and with the Makefile in the tree.
#[test]
fn a_build_stops_when_a_step_writes_a_file_under_a_recorded_pattern() {
    let mut seen = 0;
    for fixture in fixtures().iter().filter(|f| f.join("build-stops").is_file()) {
        seen += 1;
        let mut build = vec!["make".to_string()];
        build.extend(targets(fixture));
        let build: Vec<&str> = build.iter().map(String::as_str).collect();
        for alone in [false, true] {
            let label = format!("{} {}", name(fixture), if alone { "from the plan alone" } else { "with its Makefile" });
            let dir = repository(fixture, if alone { "stops-alone" } else { "stops" });
            if alone {
                let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
                assert!(ok, "{label}: {stderr}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            let (ok, _, stderr) = om(&dir, &build);
            assert!(!ok, "{label}: the build went on\n{stderr}");
            for said in lines(fixture, "build-stops") {
                assert!(stderr.contains(&said), "{label}: the build does not say `{said}`\n{stderr}");
            }
            for target in targets(fixture) {
                assert!(!dir.join(&target).exists(), "{label}: `{target}` was built from a list that no longer held");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(seen > 0, "no fixture's build stops");
}

/// The Makefile of a fixture with its listing spelled the other way, when it
/// has one: `as-wildcard/Makefile` or `as-ls/Makefile`.
fn respelled(fixture: &Path) -> Option<PathBuf> {
    ["as-wildcard", "as-ls"].iter().map(|d| fixture.join(d).join("Makefile")).find(|m| m.is_file())
}

/// A listing has two spellings, `$(shell ls PATTERN)` and `$(wildcard
/// PATTERN)`, and one meaning, wherever it stands: in a prerequisite list, in
/// a conditional, under a function, bare in a recipe line. A fixture's
/// `as-wildcard/Makefile` or `as-ls/Makefile` is its Makefile with the listing
/// spelled the other way. The two plan alike: where the plan states the files
/// (it records the listing) the two plan files are the same bytes; where the
/// build lists them when the recipe runs, both capture the listing and
/// neither records it, and the plan files differ in nothing but the command
/// each spelling lists the same pattern with. And the other spelling, built
/// from its plan alone after the world changed, writes what GNU Make writes.
#[test]
fn a_listing_plans_the_same_however_it_is_spelled() {
    let mut seen = (0, 0);
    for fixture in fixtures().iter().filter(|f| respelled(f).is_some()) {
        let other = respelled(fixture).unwrap();
        let plan = |test: &str, respell: bool| {
            let dir = repository(fixture, test);
            if respell {
                std::fs::copy(&other, dir.join("Makefile")).unwrap();
            }
            let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
            assert!(ok, "{} {test}: {stderr}", name(fixture));
            let text = std::fs::read_to_string(dir.join("owlmake.yaml")).expect("the plan file");
            let _ = std::fs::remove_dir_all(&dir);
            text
        };
        // The command a capture lists PATTERNS with, in either spelling.
        let listed_alike = |plan: &str| -> String {
            plan.lines()
                .map(|line| {
                    let Some((before, command)) = line.split_once("command: ") else { return line.to_string() };
                    let patterns = command.strip_prefix("ls ").or_else(|| {
                        command.strip_prefix("LC_ALL=C; for f in ")?.strip_suffix("; do [ -e \"$f\" ] && echo \"$f\"; done")
                    });
                    match patterns {
                        Some(patterns) => format!("{before}command: (list {patterns})"),
                        None => line.to_string(),
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let (as_written, other_way) = (plan("spelled", false), plan("respelled", true));
        let records = !recorded_listings(&as_written).is_empty();
        assert_eq!(
            records,
            !recorded_listings(&other_way).is_empty(),
            "{}: one spelling of its listing is recorded in the plan and the other is not",
            name(fixture)
        );
        if records {
            seen.0 += 1;
            assert_eq!(as_written, other_way, "{}: the two spellings of its listing plan differently", name(fixture));
        } else {
            seen.1 += 1;
            assert!(as_written.contains("op: capture"), "{}: neither recorded nor captured\n{as_written}", name(fixture));
            assert_eq!(
                listed_alike(&as_written),
                listed_alike(&other_way),
                "{}: the two spellings of its listing plan differently",
                name(fixture)
            );
        }

        // The other spelling, from its plan alone, after the world changed.
        let expected = files(&fixture.join("expect"));
        let mut build = vec!["make".to_string()];
        build.extend(targets(fixture));
        let build: Vec<&str> = build.iter().map(String::as_str).collect();
        let dir = repository(fixture, "respelled-alone");
        std::fs::copy(&other, dir.join("Makefile")).unwrap();
        let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
        assert!(ok, "{}: {stderr}", name(fixture));
        std::fs::remove_file(dir.join("Makefile")).unwrap();
        change_the_world(fixture, &dir);
        let (ok, _, stderr) = om_under(&dir, &build, &Assigned::of(fixture, "build-args"));
        assert!(ok, "{} respelled, from the plan alone: {stderr}", name(fixture));
        let built = files(&dir);
        for (file, bytes) in &expected {
            assert_eq!(
                built.get(file).map(|b| String::from_utf8_lossy(b).into_owned()),
                Some(String::from_utf8_lossy(bytes).into_owned()),
                "{}: `{file}` built from the other spelling's plan alone, against GNU Make ({})\n{stderr}",
                name(fixture),
                lines(fixture, "MAKE_VERSION").join(" ")
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(seen.0 >= 4, "fixtures whose listing the plan states, spelled both ways: {}", seen.0);
    assert!(seen.1 >= 2, "fixtures whose listing the build reads, spelled both ways: {}", seen.1);
}

/// The acceptance test with the world moved on: write the plan, take the
/// Makefile out of the tree, change what the build reads, build — and get the
/// files GNU Make writes for the changed tree, which are also what a build
/// from a plan written AFTER the change gives.
#[test]
fn a_plan_alone_builds_what_make_builds_after_the_world_changed() {
    for fixture in fixtures().iter().filter(|f| !is_refused(f) && !f.join("no-build").is_file()) {
        let expected = files(&fixture.join("expect"));
        assert!(!expected.is_empty(), "{}: no recorded build; run scripts/gen_plan_time_fixture.sh", name(fixture));
        let mut build = vec!["make".to_string()];
        build.extend(targets(fixture));
        let build: Vec<&str> = build.iter().map(String::as_str).collect();

        // What the plan is written under is one caller's, and what the build
        // runs under another's: GNU Make was given the second.
        let (planned_under, built_under) = (Assigned::of(fixture, "plan-args"), Assigned::of(fixture, "build-args"));

        // Planned before the change, built from the plan alone after it.
        let dir = repository(fixture, "plan-alone");
        let _ = om_under(&dir, &["make", "--regenerate", "--plan-only"], &planned_under);
        assert!(dir.join("owlmake.yaml").is_file(), "{}: no plan was written", name(fixture));
        std::fs::remove_file(dir.join("Makefile")).unwrap();
        change_the_world(fixture, &dir);
        let (ok, _, stderr) = om_under(&dir, &build, &built_under);
        assert!(ok, "{} from the plan alone: {stderr}", name(fixture));
        for said in lines(fixture, "build-says") {
            assert!(stderr.contains(&said), "{}: the build does not say `{said}`\n{stderr}", name(fixture));
        }
        let built = files(&dir);
        for (file, bytes) in &expected {
            assert_eq!(
                built.get(file).map(|b| String::from_utf8_lossy(b).into_owned()),
                Some(String::from_utf8_lossy(bytes).into_owned()),
                "{}: `{file}` built from the plan alone, against GNU Make ({})\n{stderr}",
                name(fixture),
                lines(fixture, "MAKE_VERSION").join(" ")
            );
        }
        let _ = std::fs::remove_dir_all(&dir);

        // Planned and built after the change.
        let dir = repository(fixture, "fresh-plan");
        change_the_world(fixture, &dir);
        let (ok, _, stderr) = om_under(&dir, &build, &built_under);
        assert!(ok, "{} from a fresh plan: {stderr}", name(fixture));
        let fresh = files(&dir);
        for file in expected.keys() {
            assert_eq!(
                fresh.get(file),
                built.get(file),
                "{}: `{file}` differs between the plan written before the change and one written after",
                name(fixture)
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Every variable a fixture's build configuration names, and every one its
/// files say a run assigns: the names a caller could set.
fn candidate_variables(fixture: &Path) -> Vec<String> {
    let reference = regex::Regex::new(r"\$[({]([A-Za-z_][A-Za-z0-9_]*)[)}]|(?m)^\s*ifn?def\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    let mut names = std::collections::BTreeSet::new();
    for (file, bytes) in files(&fixture.join("tree")) {
        if file == "Makefile" || file.ends_with(".Makefile") || file.ends_with(".mk") {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            for found in reference.captures_iter(&text) {
                names.extend(found.get(1).or(found.get(2)).map(|m| m.as_str().to_string()));
            }
        }
    }
    for file in ["plan-args", "build-args"] {
        let assigned = Assigned::of(fixture, file);
        names.extend(assigned.args.iter().filter_map(|a| a.split_once('=')).map(|(n, _)| n.to_string()));
        names.extend(assigned.env.iter().map(|(n, _)| n.clone()));
    }
    // What om itself is found and run by.
    names.remove("PATH");
    names.into_iter().collect()
}

/// A plan is written under the repository's configuration and nobody's
/// assignments: whatever a caller sets, on the command line or in the
/// environment, the plan file is the one written when nothing is set, byte for
/// byte, and holds no value a caller gave.
///
/// Each fixture's plan is written three ways besides the plain one: under its
/// `plan-args`, under its `build-args`, and with EVERY variable its
/// configuration names set — on the command line and in the environment — to
/// a text nothing else holds. A run that assigns a name the plan does not
/// declare is refused once the plan is written; the file is what is held to.
#[test]
fn a_plan_holds_nothing_a_caller_set() {
    for fixture in fixtures().iter().filter(|f| !is_refused(f)) {
        let plan = |test: &str, under: &Assigned| {
            let dir = repository(fixture, test);
            let (_, _, stderr) = om_under(&dir, &["make", "--regenerate", "--plan-only"], under);
            let text = std::fs::read_to_string(dir.join("owlmake.yaml"))
                .unwrap_or_else(|_| panic!("{} {test}: no plan was written\n{stderr}", name(fixture)));
            let _ = std::fs::remove_dir_all(&dir);
            text
        };
        let plain = plan("caller-none", &Assigned::default());
        for file in ["plan-args", "build-args"] {
            let under = Assigned::of(fixture, file);
            assert_eq!(
                plain,
                plan(&format!("caller-{file}"), &under),
                "{}: the plan written under its `{file}` is not the plan written under nothing",
                name(fixture)
            );
        }
        let mut everything = Assigned::default();
        let sentinel = |name: &str, place: &str| format!("zq{}{place}qz", name.to_lowercase());
        for variable in candidate_variables(fixture) {
            everything.args.push(format!("{variable}={}", sentinel(&variable, "arg")));
            everything.env.push((variable.clone(), sentinel(&variable, "env")));
        }
        let tainted = plan("caller-everything", &everything);
        for (variable, place) in everything.env.iter().flat_map(|(v, _)| [(v, "arg"), (v, "env")]) {
            assert!(
                !tainted.contains(&sentinel(variable, place)),
                "{}: the plan holds the value a caller gave `{variable}` ({place})\n{tainted}",
                name(fixture)
            );
        }
        assert_eq!(plain, tainted, "{}: the plan changed with what a caller set", name(fixture));
    }
}

/// An assignment a plan cannot honour is refused, by the name assigned: one to
/// a name the plan declares nothing under, and one to a parameter the plan's
/// shape was decided under. The refusal is the same with the build
/// configuration in the tree and without it, and nothing is built.
#[test]
fn an_assignment_a_plan_cannot_honour_is_refused_by_name() {
    let mut seen = 0;
    for fixture in fixtures().iter().filter(|f| f.join("refused-args").is_file()) {
        for line in lines(fixture, "refused-args") {
            seen += 1;
            let (given, named) = line.split_once(" :: ").expect("ARGS :: TEXT");
            let mut under = Assigned::default();
            under.add(given);
            let mut build = vec!["make".to_string()];
            build.extend(targets(fixture));
            let build: Vec<&str> = build.iter().map(String::as_str).collect();
            let refusal = |stderr: &str| stderr.lines().find(|l| l.starts_with("Error: ")).unwrap_or("").to_string();

            let dir = repository(fixture, "refused-args");
            let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
            assert!(ok, "{}: {stderr}", name(fixture));
            let before = files(&dir);
            let (ok, _, with_configuration) = om_under(&dir, &build, &under);
            assert!(!ok, "{} `{given}`, configuration in the tree: built\n{with_configuration}", name(fixture));
            assert!(
                refusal(&with_configuration).contains(named),
                "{} `{given}`: the refusal does not name `{named}`\n{with_configuration}",
                name(fixture)
            );
            assert!(written(&before, &files(&dir)).is_empty(), "{} `{given}`: a refused build wrote files", name(fixture));

            std::fs::remove_file(dir.join("Makefile")).unwrap();
            let before = files(&dir);
            let (ok, _, from_plan) = om_under(&dir, &build, &under);
            assert!(!ok, "{} `{given}`, from the plan alone: built\n{from_plan}", name(fixture));
            assert_eq!(
                refusal(&from_plan),
                refusal(&with_configuration),
                "{} `{given}`: refused differently from the plan alone",
                name(fixture)
            );
            assert!(written(&before, &files(&dir)).is_empty(), "{} `{given}`: a refused build wrote files", name(fixture));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(seen > 0, "no fixture refuses an assignment");
}
