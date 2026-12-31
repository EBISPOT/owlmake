//! A plan stands in for the build configuration it was written from, so a
//! build from the plan runs each command when the build needs it — and writing
//! the plan runs none of them. Where the build depends on which files there
//! are, the plan states the pattern and what is made from each file it names,
//! and the files are read when the plan is resolved or the recipe runs.
//!
//! Nor does a plan hold anything of whoever asked for it: what a run assigns on
//! its command line, or has in its environment, reaches the build that run
//! does and no plan.
//!
//! Every directory under `tests/fixtures/plan-time` is a small repository, and
//! every test here runs over all of them: a fixture added there is held to all
//! of them without a line written here. `scripts/gen_plan_time_fixture.sh`
//! describes a fixture's files and records, from GNU Make, what its build
//! writes and which files it leaves; that record is what owlmake is compared
//! with.

mod scratch;
mod spread;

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

/// Copy the files under `from` to `to`, each a microsecond newer than the one before it by
/// name: which of two is older, and so what a build makes again, is the same in every run,
/// whatever order a folder lists them in.
fn copy_tree(from: &Path, to: &Path) {
    fn copy(from: &Path, to: &Path, copied: &mut Vec<PathBuf>) {
        std::fs::create_dir_all(to).unwrap();
        let mut entries: Vec<_> = std::fs::read_dir(from).unwrap().flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let (src, dst) = (entry.path(), to.join(entry.file_name()));
            if src.is_dir() {
                copy(&src, &dst, copied);
            } else {
                std::fs::copy(&src, &dst).unwrap();
                copied.push(dst);
            }
        }
    }
    let mut copied = Vec::new();
    copy(from, to, &mut copied);
    let Some(last) = copied.last() else { return };
    let newest = std::fs::metadata(last).unwrap().modified().unwrap();
    for (before, file) in copied.iter().rev().enumerate() {
        let age = std::time::Duration::from_micros(before as u64);
        std::fs::File::open(file).unwrap().set_modified(newest - age).unwrap();
    }
}

/// A fresh copy of the fixture's repository, for `test`.
fn repository(fixture: &Path, test: &str) -> PathBuf {
    let dir = scratch::dir().join(format!("{test}_{}", name(fixture)));
    let _ = std::fs::remove_dir_all(&dir);
    copy_tree(&fixture.join("tree"), &dir);
    dir
}

/// Whether `file`, by its path in a repository, is part of its build configuration: its
/// Makefile, a file that one includes, or a script or a workflow whose lines give a make
/// values.
fn is_configuration(file: &str) -> bool {
    file.ends_with("Makefile") || file.ends_with(".mk") || file == "release.sh" || file.starts_with(".github/workflows/")
}

/// Leave the repository in `dir` its plan alone.
fn take_out_the_configuration(dir: &Path) {
    for file in files(dir).into_keys().filter(|f| is_configuration(f)) {
        std::fs::remove_file(dir.join(file)).unwrap();
    }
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

/// Whether `file` is a plan file: that of a folder's own build, or of one that a recipe
/// starts by the name of a file (`sub.mk.owlmake.yaml`).
fn is_a_plan(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    name == "owlmake.yaml" || name.ends_with(".owlmake.yaml")
}

/// What the plan files under `dir` hold, where the build in it has one.
fn plans(dir: &Path) -> Option<String> {
    let plans = files(dir).into_iter().filter(|(file, _)| is_a_plan(file));
    let plans: BTreeMap<String, String> = plans.map(|(file, text)| (file, String::from_utf8(text).unwrap())).collect();
    plans.contains_key("owlmake.yaml").then(|| plans.into_iter().map(|(file, text)| format!("# {file}\n{text}")).collect())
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

/// The patterns a plan file states something for each file of (`each:`), each
/// as a fixture's `plan-lists` writes it: the pattern, then ` without TEXT`
/// for each text it leaves names out by.
fn stated_patterns(plan: &str) -> Vec<String> {
    fn walk(value: &serde_yaml::Value, out: &mut Vec<String>) {
        match value {
            serde_yaml::Value::Sequence(items) => items.iter().for_each(|v| walk(v, out)),
            serde_yaml::Value::Mapping(fields) => {
                if let (Some(pattern), true) = (value.get("each").and_then(|e| e.as_str()), value.get("as").is_some()) {
                    let mut line = pattern.to_string();
                    for text in value.get("excluding").and_then(|e| e.as_sequence()).into_iter().flatten() {
                        line.push_str(&format!(" without {}", text.as_str().unwrap()));
                    }
                    out.push(line);
                }
                // A pattern whose files a step reads as it runs.
                if let Some(pattern) = value.get("matching").and_then(|m| m.as_str()) {
                    out.push(pattern.to_string());
                }
                fields.iter().for_each(|(_, v)| walk(v, out));
            }
            _ => {}
        }
    }
    let plan: serde_yaml::Value = serde_yaml::from_str(plan).expect("the plan file is YAML");
    let mut out = Vec::new();
    walk(&plan, &mut out);
    out.sort();
    out.dedup();
    out
}

/// The targets a fixture builds: none, for a run that names none, where its `targets` is empty.
fn targets(fixture: &Path) -> Vec<String> {
    match fixture.join("targets").is_file() {
        true => lines(fixture, "targets"),
        false => vec!["out.txt".to_string()],
    }
}

fn is_refused(fixture: &Path) -> bool {
    fixture.join("refused").is_file()
}

/// The fixtures that have a plan.
fn planned() -> Vec<PathBuf> {
    fixtures().into_iter().filter(|f| !is_refused(f)).collect()
}

/// The fixtures a build of was recorded.
fn built() -> Vec<PathBuf> {
    planned().into_iter().filter(|f| !f.join("no-build").is_file()).collect()
}

/// Showing a plan, listing its targets and writing its file run no command at
/// all: the tree is as it was, apart from the plan file where one was asked
/// for. Where the build depends on which files there are, the plan file
/// states the pattern and what is made from each file it names — the patterns
/// the fixture's `plan-lists` names, and no others, with nothing of how the
/// configuration spelled them, and never a name the pattern gave. Building an
/// unrelated target writes exactly what GNU Make writes for it.
#[test]
fn writing_a_plan_runs_only_what_its_shape_depends_on() {
    spread::over(&planned(), |fixture| {
        let mut expected = lines(fixture, "plan-lists");
        expected.sort();
        let first = targets(fixture).into_iter().next();
        let of_one_target = ["make", "--plan-only"].into_iter().chain(first.as_deref()).collect();
        for (label, args) in [
            ("plan-only", vec!["make", "--plan-only"]),
            ("plan-only-target", of_one_target),
            ("list-targets", vec!["make", "--list-targets"]),
            ("list-files", vec!["make", "--list-files"]),
            ("regenerate", vec!["make", "--regenerate", "--plan-only"]),
        ] {
            let dir = repository(fixture, label);
            let before = files(&dir);
            let (ok, _, stderr) = om(&dir, &args);
            assert!(ok, "{} {label}: {stderr}", name(fixture));
            let changed: Vec<String> = written(&before, &files(&dir))
                .into_keys()
                .filter(|f| !(label == "regenerate" && is_a_plan(f)))
                .collect();
            assert!(
                changed.is_empty(),
                "{} {label}: writing the plan wrote {changed:?}\n{stderr}",
                name(fixture)
            );
            assert!(!stderr.contains("make: ran `"), "{} {label}: a command was run\n{stderr}", name(fixture));
            if label == "regenerate" {
                let plan = std::fs::read_to_string(dir.join("owlmake.yaml")).expect("the plan file");
                assert_eq!(
                    stated_patterns(&plan),
                    expected,
                    "{}: the patterns the plan file states, against the fixture's `plan-lists`\n{plan}",
                    name(fixture)
                );
                assert!(!plan.contains("listings:"), "{}: the plan records names\n{plan}", name(fixture));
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
    });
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
    spread::over(&planned(), |fixture| {
        let plan = |test: &str, changed: bool| {
            let dir = repository(fixture, test);
            let mut args = vec!["make", "--regenerate", "--plan-only"];
            if changed {
                change_the_world(fixture, &dir);
                args.push("CLOCK=2001-02-03T04:05");
            }
            let (ok, _, stderr) = om(&dir, &args);
            assert!(ok, "{} {test}: {stderr}", name(fixture));
            let text = plans(&dir).expect("the plan file");
            let _ = std::fs::remove_dir_all(&dir);
            text
        };
        let (before, after) = (plan("data-before", false), plan("data-after", true));
        assert_eq!(before, after, "{}: the plan changed with the data", name(fixture));
    });
}

/// Names a build finds files by where its configuration names none: an edit
/// file, a component, a module, a mirror, a term list, an ID-range file, a
/// catalog, a version file, a query, a table.
const CONVENTIONAL: [&str; 13] = [
    "added-edit.obo",
    "added-edit.owl",
    "added-idranges.owl",
    "added.obo",
    "added.owl",
    "added.sparql",
    "added.tsv",
    "added_import.owl",
    "added_terms.txt",
    "catalog-v001.xml",
    "definitions.owl",
    "merged_import.owl",
    "version.txt",
];

/// Which files there are is no part of a plan. The plan file written with
/// nothing in the tree but the build configuration, and the one written with
/// every file of the tree and files of the names a build looks for in every
/// folder besides, are the same, byte for byte.
#[test]
fn a_plan_is_the_same_whatever_files_there_are() {
    spread::over(&planned(), |fixture| {
        let plan = |test: &str, change: &dyn Fn(&Path)| {
            let dir = repository(fixture, test);
            change(&dir);
            let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
            // The file is written from the configuration, and the plan it
            // resolves to over a tree without its files may be one no build runs.
            let text = plans(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            text.unwrap_or_else(|| panic!("{} {test}: no plan file, {ok}\n{stderr}", name(fixture)))
        };
        let without = plan("files-gone", &|dir| {
            for file in files(dir).into_keys().filter(|f| !is_configuration(f)) {
                std::fs::remove_file(dir.join(file)).unwrap();
            }
        });
        let with = plan("files-added", &|dir| {
            let mut folders: Vec<PathBuf> = files(dir).keys().filter_map(|f| dir.join(f).parent().map(Path::to_path_buf)).collect();
            folders.extend(["components", "imports", "mirror", "patterns", "tmp"].map(|f| dir.join(f)));
            for folder in folders {
                std::fs::create_dir_all(&folder).unwrap();
                for added in CONVENTIONAL.iter().map(|n| folder.join(n)).filter(|p| !p.exists()) {
                    std::fs::write(added, "added\n").unwrap();
                }
            }
        });
        assert_eq!(without, with, "{}: the plan changed with the files there are", name(fixture));
    });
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

/// A plan states a pattern and what is made from each file it names, and
/// never the names. So a file added where a pattern looks (`grown/`), or
/// taken away from there (`gone`), is no change to the plan: the plan file
/// written over the changed tree is the one written before, byte for byte,
/// and it names none of the files that came or went. Nor is one that gives a
/// pattern rule something to make a file of the repository from.
#[test]
fn a_plan_does_not_change_when_files_come_and_go() {
    let mut seen = 0;
    for change in ["grown", "gone"] {
        for fixture in fixtures().iter().filter(|f| f.join(change).exists()) {
            seen += 1;
            let label = format!("{} {change}", name(fixture));
            let plan = |test: &str, changed: bool| {
                let dir = repository(fixture, test);
                if changed {
                    change_the_tree(fixture, change, &dir);
                }
                let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
                assert!(ok, "{label} {test}: {stderr}");
                let text = plans(&dir).expect("the plan file");
                let _ = std::fs::remove_dir_all(&dir);
                text
            };
            let (before, after) = (plan(&format!("{change}-before"), false), plan(&format!("{change}-after"), true));
            assert_eq!(before, after, "{label}: the plan changed with the files there are");
            let lists = !lines(fixture, "plan-lists").is_empty();
            assert_eq!(lists, !stated_patterns(&before).is_empty(), "{label}: whether the plan states a pattern\n{before}");
            for file in changed_files(fixture, change) {
                assert!(!before.contains(&file), "{label}: the plan names `{file}`\n{before}");
            }
        }
    }
    assert!(seen > 0, "no fixture's files come or go");
}

/// The acceptance test with the files moved on: write the plan, take the
/// Makefile out of the tree, add a file where a pattern of the build looks
/// (`grown/`) or take one away (`gone`), build — and get the files GNU Make
/// writes for the changed tree, with no change to the plan file and no
/// request to regenerate it. With the Makefile still in the tree the build
/// writes the same.
#[test]
fn a_plan_alone_builds_what_make_builds_after_files_come_and_go() {
    let mut seen = BTreeMap::new();
    for change in ["grown", "gone"] {
        for fixture in fixtures().iter().filter(|f| f.join(change).exists()) {
            *seen.entry(change).or_insert(0) += 1;
            let label = format!("{} {change}", name(fixture));
            let mut build = vec!["make".to_string()];
            build.extend(targets(fixture));
            let build: Vec<&str> = build.iter().map(String::as_str).collect();
            let expected = files(&fixture.join(format!("expect-{change}")));
            assert!(!expected.is_empty(), "{label}: no recorded build; run scripts/gen_plan_time_fixture.sh");
            let holds = |built: &BTreeMap<String, Vec<u8>>, how: &str, stderr: &str| {
                for (file, bytes) in &expected {
                    assert_eq!(
                        built.get(file).map(|b| String::from_utf8_lossy(b).into_owned()),
                        Some(String::from_utf8_lossy(bytes).into_owned()),
                        "{label}: `{file}` built {how}, against GNU Make ({})\n{stderr}",
                        lines(fixture, "MAKE_VERSION").join(" ")
                    );
                }
            };

            // Planned before the change, built from the plan alone after it.
            let dir = repository(fixture, &format!("holds-{change}"));
            let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
            assert!(ok, "{label}: {stderr}");
            take_out_the_configuration(&dir);
            let plan = plans(&dir).unwrap();
            change_the_tree(fixture, change, &dir);
            let (ok, _, stderr) = om(&dir, &build);
            assert!(ok, "{label} from the plan alone: {stderr}");
            assert!(!stderr.to_lowercase().contains("regenerat"), "{label}: asks for a regeneration\n{stderr}");
            assert_eq!(plan, plans(&dir).unwrap(), "{label}: the build changed the plan file");
            holds(&files(&dir), "from the plan alone", &stderr);
            let _ = std::fs::remove_dir_all(&dir);

            // With the Makefile in the tree.
            let dir = repository(fixture, &format!("fresh-{change}"));
            change_the_tree(fixture, change, &dir);
            let (ok, _, stderr) = om(&dir, &build);
            assert!(ok, "{label} from a fresh plan: {stderr}");
            holds(&files(&dir), "from a fresh plan", &stderr);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(seen.get("grown").is_some_and(|n| *n >= 5), "fixtures that grow: {seen:?}");
    assert!(seen.get("gone").is_some_and(|n| *n >= 2), "fixtures that lose a file: {seen:?}");
}

/// The Makefile of a fixture with its listing spelled the other way, when it
/// has one: `as-wildcard/Makefile` or `as-ls/Makefile`.
fn respelled(fixture: &Path) -> Option<PathBuf> {
    ["as-wildcard", "as-ls"].iter().map(|d| fixture.join(d).join("Makefile")).find(|m| m.is_file())
}

/// A listing has two spellings, `$(shell ls PATTERN)` and `$(wildcard
/// PATTERN)`, and one meaning, wherever it stands: in a prerequisite list,
/// under a function, bare in a recipe line. A fixture's
/// `as-wildcard/Makefile` or `as-ls/Makefile` is its Makefile with the listing
/// spelled the other way. The two plan alike: where the plan states the
/// pattern (`each:`) the two plan files are the same bytes; where a recipe
/// line holds the listing bare, both capture it as the command it is, and the
/// plan files differ in nothing but the command each spelling lists the same
/// pattern with. And the other spelling, built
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
        fn listing_named(value: &mut serde_yaml::Value) {
            match value {
                serde_yaml::Value::Sequence(items) => items.iter_mut().for_each(listing_named),
                serde_yaml::Value::Mapping(fields) => {
                    for (key, inner) in fields.iter_mut() {
                        let command = (key.as_str() == Some("command")).then(|| inner.as_str()).flatten();
                        let patterns = command.and_then(|command| {
                            command.strip_prefix("ls ").or_else(|| {
                                command
                                    .strip_prefix("LC_ALL=C; for f in ")?
                                    .strip_suffix("; do [ -e \"$f\" ] && echo \"$f\"; done")
                            })
                        });
                        match patterns {
                            Some(patterns) => *inner = serde_yaml::Value::String(format!("(list {patterns})")),
                            None => listing_named(inner),
                        }
                    }
                }
                _ => {}
            }
        }
        let listed_alike = |plan: &str| -> serde_yaml::Value {
            let mut plan: serde_yaml::Value = serde_yaml::from_str(plan).expect("the plan file is YAML");
            listing_named(&mut plan);
            plan
        };
        let (as_written, other_way) = (plan("spelled", false), plan("respelled", true));
        let records = !stated_patterns(&as_written).is_empty();
        assert_eq!(
            records,
            !stated_patterns(&other_way).is_empty(),
            "{}: one spelling of its listing is stated as a pattern in the plan and the other is not",
            name(fixture)
        );
        if records {
            seen.0 += 1;
            assert_eq!(as_written, other_way, "{}: the two spellings of its listing plan differently", name(fixture));
        } else {
            seen.1 += 1;
            assert!(as_written.contains("op: capture"), "{}: neither stated nor captured\n{as_written}", name(fixture));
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
        take_out_the_configuration(&dir);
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
    spread::over(&built(), |fixture| {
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
        take_out_the_configuration(&dir);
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
        assert_leaves_what_make_leaves(fixture, &built, "from the plan alone", &stderr);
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
        assert_leaves_what_make_leaves(fixture, &fresh, "from a fresh plan", &stderr);
        let _ = std::fs::remove_dir_all(&dir);
    });
}

/// A switch given as an option is the switch given as its assignment: `--keep
/// imports` is `IMP=false`, for the build and for every make its recipes start,
/// each of which goes by its own command line first (`$(MAKE) IMP=true`). So
/// every fixture GNU Make was given switches for is built from its plan alone
/// under the options that say the same, and writes and leaves what it did.
#[test]
fn a_switch_given_as_an_option_builds_what_its_assignment_builds() {
    let option = |assignment: &str, older: bool| -> Option<[&'static str; 2]> {
        Some(match (assignment, older) {
            ("IMP=false", false) => ["--keep", "imports"],
            ("MIR=false", false) => ["--keep", "mirrors"],
            ("PAT=false", false) => ["--keep", "patterns"],
            ("BRI=false", false) => ["--keep", "bridges"],
            ("IMP=false", true) => ["--imports", "cached"],
            ("PAT=false", true) => ["--patterns", "cached"],
            _ => return None,
        })
    };
    let mut built = 0;
    for fixture in fixtures().iter().filter(|f| !is_refused(f) && !f.join("no-build").is_file()) {
        let given = lines(fixture, "build-args");
        for older in [false, true] {
            let Some(options) = given.iter().map(|a| option(a, older)).collect::<Option<Vec<_>>>() else { continue };
            if options.is_empty() {
                continue;
            }
            let dir = repository(fixture, "options");
            let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
            assert!(ok, "{}: {stderr}", name(fixture));
            take_out_the_configuration(&dir);
            // A switch no conditional reads is no switch of the build, and its
            // assignment says nothing.
            let plan: serde_yaml::Value =
                serde_yaml::from_str(&std::fs::read_to_string(dir.join("owlmake.yaml")).unwrap()).unwrap();
            let read = |a: &String| plan.get("gating_flags").and_then(|f| f.get(a.split('=').next().unwrap())).is_some();
            if !given.iter().all(read) {
                let _ = std::fs::remove_dir_all(&dir);
                continue;
            }
            change_the_world(fixture, &dir);
            let targets = targets(fixture);
            let args: Vec<&str> = ["make"]
                .into_iter()
                .chain(targets.iter().map(String::as_str))
                .chain(options.iter().flatten().copied())
                .collect();
            let (ok, _, stderr) = om(&dir, &args);
            assert!(ok, "{} under {options:?}: {stderr}", name(fixture));
            let after = files(&dir);
            for (file, bytes) in &files(&fixture.join("expect")) {
                assert_eq!(
                    after.get(file).map(|b| String::from_utf8_lossy(b).into_owned()),
                    Some(String::from_utf8_lossy(bytes).into_owned()),
                    "{}: `{file}` built under {options:?}, against GNU Make under {given:?}\n{stderr}",
                    name(fixture)
                );
            }
            assert_leaves_what_make_leaves(fixture, &after, &format!("under {options:?}"), &stderr);
            let _ = std::fs::remove_dir_all(&dir);
            built += 1;
        }
    }
    assert!(built >= 6, "builds under options: {built}");
}

/// The lines of a dry run, each one command line: a line that ends in a backslash
/// goes on with the next.
fn command_lines(said: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut goes_on = false;
    for line in said.lines() {
        match out.last_mut().filter(|_| goes_on) {
            Some(last) => *last = format!("{last}\n\t{line}"),
            None if line.trim().is_empty() => continue,
            None => out.push(line.to_string()),
        }
        goes_on = line.ends_with('\\');
    }
    out
}

/// What `lines` do, a command at a time, however each is spelled: the steps of the plan
/// of a build that has a target for each line. An ontology command that opens a file
/// says so, whether the plan has the file as what its target is made from or in a step
/// of its own. That a command may fail is left out: `make -n` prints a line without the
/// dash that says it of the line. So is the order files are removed in, which make takes
/// from no order of its own.
fn what_they_do(lines: &[String]) -> Result<Vec<String>, String> {
    use serde_yaml::Value;
    let dir = scratch::dir().join("dry_run");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let names: Vec<String> = (0..lines.len()).map(|i| format!("line-{i:04}")).collect();
    let mut makefile = format!("ROBOT = robot\nall: {0}\n.PHONY: all {0}\n", names.join(" "));
    for (name, line) in names.iter().zip(lines) {
        let line = line.replace(" || true", "").replace(" || :", "").replace('$', "$$");
        makefile.push_str(&format!("{name}:\n\t{line}\n"));
    }
    std::fs::write(dir.join("Makefile"), &makefile).unwrap();
    let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
    let plan = owlmake::spec::load(&dir.join("owlmake.yaml"));
    let _ = std::fs::remove_dir_all(&dir);
    if !ok {
        return Err(format!("{stderr}\n{makefile}"));
    }
    let plan = serde_yaml::to_value(plan.map_err(|e| format!("{e:#}\n{makefile}"))?).map_err(|e| e.to_string())?;

    let op = |step: &Value| step.get("op").and_then(Value::as_str).unwrap_or_default().to_string();
    let list = |value: Option<&Value>| value.and_then(Value::as_sequence).cloned().unwrap_or_default();
    let targets: BTreeMap<String, Value> =
        list(plan.get("targets")).into_iter().map(|t| (t["target"].as_str().unwrap().to_string(), t)).collect();
    let commands = |steps: Vec<Value>| -> Vec<Value> {
        let held = |step: Value| if op(&step) == "may-fail" { list(step.get("steps")) } else { vec![step] };
        steps.into_iter().flat_map(held).collect()
    };
    let mut out: Vec<String> = Vec::new();
    for target in names.iter().filter_map(|name| targets.get(name)) {
        // A line that only starts makes may be stated as what those makes build.
        let make = |goals: Vec<Value>| -> Option<String> {
            let goals: Vec<&str> = goals.iter().filter_map(Value::as_str).collect();
            (!goals.is_empty()).then(|| format!("make {}", goals.join(" ")))
        };
        out.extend(make(list(target.get("needs"))));
        let mut opens = target.get("input").cloned();
        for mut step in commands(list(target.get("steps"))) {
            if let Some(paths) = step.get_mut("paths").and_then(Value::as_sequence_mut) {
                paths.sort_by_key(|path| path.as_str().map(str::to_string));
            }
            let own = ["shell", "print", "touch", "mkdir", "sort", "append", "concat", "fetch", "branch", "or-else", "jq", "sssom"];
            let ontology = !own.contains(&op(&step).as_str()) && !op(&step).ends_with("-file");
            if op(&step) == "boundary" {
                opens = step.get("input").cloned();
            } else if op(&step) == "owlmake-cli" && step.get("command").and_then(Value::as_str) == Some("make") {
                out.extend(make(list(step.get("args"))));
            } else {
                if let Some(file) = opens.take_if(|_| ontology) {
                    // The file, or the file and the catalog it is read by.
                    out.push(match file.as_str() {
                        Some(file) => format!("opens {file}"),
                        None => format!("opens {}", serde_yaml::to_string(&file).unwrap().trim_end().replace('\n', " ")),
                    });
                }
                out.push(serde_yaml::to_string(&step).unwrap().trim_start_matches("---\n").replace('\n', " "));
            }
        }
    }
    Ok(out)
}

/// `om make -n`, from the plan alone and after the world has changed, says what GNU Make
/// says given the same (`dry-run`), and leaves the tree as `make -n` leaves it: it exits
/// as that does, and its lines are the same recipes, in the same order. A fixture with a
/// `dry-run-says` prints that instead, for the reason the file gives, with `{tree}` where it
/// names the directory it runs in.
///
/// The lines are not the same text. A plan holds what a line does and not how it was
/// written, so `robot merge -i a.owl` is said with `--input`, and each command of
/// `mkdir -p d && cp a d` has a line of its own. Both are read back as recipes, and the
/// recipes are compared.
#[test]
fn a_dry_run_says_what_make_says() {
    let check = |fixture: &Path| -> Result<(), String> {
        let recorded = std::fs::read_to_string(fixture.join("dry-run"))
            .map_err(|e| format!("{}: {e}: record it with scripts/gen_plan_time_fixture.sh", fixture.join("dry-run").display()))?;
        let (status, make_says) = recorded.split_once('\n').unwrap_or((&recorded, ""));
        let dir = repository(fixture, "dry-run");
        let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
        assert!(ok, "{}: {stderr}", name(fixture));
        take_out_the_configuration(&dir);
        change_the_world(fixture, &dir);
        let _ = std::fs::remove_file(dir.join("Makefile"));
        let before = files(&dir);
        let goals = targets(fixture);
        let args: Vec<&str> = ["make", "-n"].into_iter().chain(goals.iter().map(String::as_str)).collect();
        let (ok, said, stderr) = om_under(&dir, &args, &Assigned::of(fixture, "build-args"));
        let after = files(&dir);
        let place = std::fs::canonicalize(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let differs = |what: &str| Err(format!("{}: {what}\n-- make -n\n{make_says}-- om make -n\n{said}{stderr}", name(fixture)));
        if ok != (status == "exit 0") {
            return differs(&format!("`make -n` ends with {status}"));
        }
        // What a command whose output a line takes does, it does in a dry run too.
        let wrote: Vec<String> = written(&before, &after).into_keys().filter(|f| !f.starts_with("ran-in-") && f != "runs.txt").collect();
        if wrote != lines(fixture, "dry-run-writes") || before.keys().any(|f| !after.contains_key(f)) {
            return differs(&format!("a dry run changed other files of the tree than make's does: {wrote:?}"));
        }
        let own = lines(fixture, "dry-run-says");
        if !own.is_empty() {
            let own: Vec<String> = own.into_iter().filter(|l| !l.starts_with('#')).collect();
            let said = said.replace(place.to_str().unwrap(), "{tree}").replace(dir.to_str().unwrap(), "{tree}");
            return if said.lines().eq(own.iter().map(String::as_str)) { Ok(()) } else { differs("not what `dry-run-says` holds") };
        }
        let make_says = make_says.replace("{tree}", "/tree");
        let om_says = said.replace(place.to_str().unwrap(), "/tree").replace(dir.to_str().unwrap(), "/tree");
        let (make_does, om_does) = (what_they_do(&command_lines(&make_says))?, what_they_do(&command_lines(&om_says))?);
        if make_does != om_does {
            let only = |a: &[String], b: &[String]| -> String {
                a.iter().filter(|l| !b.contains(l)).map(|l| format!("  {l}\n")).collect()
            };
            return differs(&format!(
                "not the same recipes\n-- only make\n{}-- only om\n{}",
                only(&make_does, &om_does),
                only(&om_does, &make_does)
            ));
        }
        Ok(())
    };
    let all = built();
    let failed: Vec<String> = spread::over(&all, |fixture| check(fixture)).into_iter().filter_map(Result::err).collect();
    assert!(failed.is_empty(), "{} of {} fixtures:\n{}", failed.len(), all.len(), failed.join("\n"));
}

/// The files a build leaves are the ones GNU Make leaves (`expect-left`): a file
/// a recipe removes is gone, and owlmake leaves none of its own. The build
/// configuration, which a build from the plan alone runs without, and the plan files
/// are not counted.
/// A fixture recorded without the list is held to nothing here.
fn assert_leaves_what_make_leaves(fixture: &Path, built: &BTreeMap<String, Vec<u8>>, how: &str, stderr: &str) {
    let own = |f: &str| is_configuration(f) || is_a_plan(f);
    let make_left: Vec<String> = lines(fixture, "expect-left").into_iter().filter(|f| !own(f)).collect();
    if make_left.is_empty() {
        return;
    }
    let left: Vec<String> = built.keys().filter(|f| !own(f)).cloned().collect();
    assert_eq!(
        left,
        make_left,
        "{}: the files left {how}, against GNU Make ({})\n{stderr}",
        name(fixture),
        lines(fixture, "MAKE_VERSION").join(" ")
    );
}

/// Every variable a fixture's build configuration names, and every one its
/// files say a run assigns: the names a caller could set.
fn candidate_variables(fixture: &Path) -> Vec<String> {
    let reference = regex::Regex::new(r"\$[({]([A-Za-z_][A-Za-z0-9_]*)[)}]|(?m)^\s*ifn?def\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    let mut names = std::collections::BTreeSet::new();
    for (file, bytes) in files(&fixture.join("tree")) {
        if is_configuration(&file) {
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
/// a text nothing else holds. What a fixture's own files assign is something
/// the plan describes the build under — the other outcome of a conditional
/// among them — so those runs are taken, not refused. A run that gives a
/// variable the configuration assigns another value is refused once the plan
/// is written; the file is what is held to.
#[test]
fn a_plan_holds_nothing_a_caller_set() {
    spread::over(&planned(), |fixture| {
        let plan = |test: &str, under: &Assigned| {
            let dir = repository(fixture, test);
            let (ok, _, stderr) = om_under(&dir, &["make", "--regenerate", "--plan-only"], under);
            let text = std::fs::read_to_string(dir.join("owlmake.yaml"))
                .unwrap_or_else(|_| panic!("{} {test}: no plan was written\n{stderr}", name(fixture)));
            let _ = std::fs::remove_dir_all(&dir);
            (text, ok, stderr)
        };
        let (plain, ok, stderr) = plan("caller-none", &Assigned::default());
        assert!(ok, "{}: {stderr}", name(fixture));
        for file in ["plan-args", "build-args"] {
            let under = Assigned::of(fixture, file);
            let (written, ok, stderr) = plan(&format!("caller-{file}"), &under);
            // A fixture that says what is refused plans under some of it.
            assert!(
                ok || fixture.join("refused-args").is_file(),
                "{}: a run under its `{file}` is refused\n{stderr}",
                name(fixture)
            );
            assert_eq!(
                plain,
                written,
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
        let (tainted, _, _) = plan("caller-everything", &everything);
        for (variable, place) in everything.env.iter().flat_map(|(v, _)| [(v, "arg"), (v, "env")]) {
            assert!(
                !tainted.contains(&sentinel(variable, place)),
                "{}: the plan holds the value a caller gave `{variable}` ({place})\n{tainted}",
                name(fixture)
            );
        }
        assert_eq!(plain, tainted, "{}: the plan changed with what a caller set", name(fixture));
    });
}

/// `SRC` is what a build of an ontology calls its edit file, and any other build may call what
/// it likes by that name. A plan of one that has no ontology names no edit file.
#[test]
fn a_build_of_no_ontology_names_no_edit_file() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/plan-time/source-files-under-the-name-of-an-edit-file");
    let dir = repository(&fixture, "no-edit-file");
    let (ok, _, stderr) = om(&dir, &["make", "--regenerate", "--plan-only"]);
    assert!(ok, "{stderr}");
    let plan = std::fs::read_to_string(dir.join("owlmake.yaml")).expect("the plan");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(plan.contains("main.c"), "the plan has no step that reads `$(SRC)`:\n{plan}");
    assert!(!plan.contains("edit_file"), "the plan names an edit file:\n{plan}");
}

/// An assignment a plan cannot honour is refused, by the name assigned: one
/// that gives a variable the configuration assigns another value, and one to
/// a parameter the plan's shape was decided under — a conditional's test of
/// such a parameter included, since no case of it can then be told from the
/// plan. The refusal is the same with the build configuration in the tree and
/// without it, and nothing is built.
#[test]
fn an_assignment_a_plan_cannot_honour_is_refused_by_name() {
    let mut seen = 0;
    for fixture in fixtures().iter().filter(|f| f.join("refused-args").is_file()) {
        for line in lines(fixture, "refused-args") {
            seen += 1;
            let (given, named) = line.split_once(" :: ").expect("ARGS :: TEXT");
            let mut under = Assigned::default();
            given.split(" ; ").for_each(|one| under.add(one));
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

            take_out_the_configuration(&dir);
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
