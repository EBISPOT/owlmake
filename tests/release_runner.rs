//! `ontology-release-runner` writes a whole release from one command, and each
//! file it writes is held here to the one the real runner writes.
//!
//! Every directory under `tests/fixtures/release-runner` is one run of the
//! command: `scripts/gen_release_runner_fixture.sh` describes a fixture's files
//! and records, from the runner of the ODK image, the exit status, every file
//! and every folder the run leaves in its output directory. A fixture added
//! there is held to that without a line written here.

mod scratch;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_om"))
}

fn lines(file: &Path) -> Vec<String> {
    std::fs::read_to_string(file).unwrap_or_default().lines().map(str::to_string).collect()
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

/// What the directory `root` holds, by path: a folder, whose path ends in a
/// `/`, with no bytes, and a file with its own. The day of the run is DATE in
/// both.
fn held(root: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn walk(at: &Path, prefix: &str, today: &str, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let path = format!("{prefix}{}", entry.file_name().to_string_lossy()).replace(today, "DATE");
            if entry.path().is_dir() {
                walk(&entry.path(), &format!("{path}/"), today, out);
                out.insert(path + "/", None);
            } else {
                let bytes = std::fs::read(entry.path()).unwrap();
                let bytes = match String::from_utf8(bytes) {
                    Ok(text) => text.replace(today, "DATE").into_bytes(),
                    Err(e) => e.into_bytes(),
                };
                out.insert(path, Some(bytes));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, "", &jiff::Zoned::now().strftime("%Y-%m-%d").to_string(), &mut out);
    out
}

/// `text`, a JSON document, with what each of its lists holds in one order: the
/// runner writes them in the order of its objects' identities, another in each
/// run.
fn unordered(text: &[u8]) -> serde_json::Value {
    fn sorted(value: serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Array(items) => {
                let mut items: Vec<_> = items.into_iter().map(sorted).collect();
                items.sort_by_key(|item| item.to_string());
                serde_json::Value::Array(items)
            }
            serde_json::Value::Object(fields) => {
                serde_json::Value::Object(fields.into_iter().map(|(k, v)| (k, sorted(v))).collect())
            }
            other => other,
        }
    }
    sorted(serde_json::from_slice(text).unwrap())
}

/// What is wrong with the run of the fixture `fixture`, line by line.
fn wrong(fixture: &Path, dir: &Path) -> Vec<String> {
    let _ = std::fs::remove_dir_all(dir);
    copy_tree(&fixture.join("tree"), dir);
    let out = bin()
        .args(["__emulate-robot-version=1.9.11", "__emulate-odk-version=1.7.0", "ontology-release-runner"])
        .args(lines(&fixture.join("args")))
        .args(["--outdir", "out"])
        .current_dir(dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    let mut wrong = Vec::new();
    let status = lines(&fixture.join("expect-exit"))[0].parse::<i32>().unwrap();
    if out.status.code() != Some(status) {
        wrong.push(format!("exit {:?}, not {status}:\n{said}", out.status.code()));
    }
    for text in lines(&fixture.join("says")) {
        if !said.contains(&text) {
            wrong.push(format!("does not say `{text}`:\n{said}"));
        }
    }
    let mut written = held(&dir.join("out"));
    for line in lines(&fixture.join("expect-list")) {
        let (path, stands_in) = line.split_once(" = ").unwrap_or((&line, &line));
        let Some(bytes) = written.remove(path) else {
            wrong.push(format!("{path} is not written"));
            continue;
        };
        let Some(bytes) = bytes else { continue };
        let expected = std::fs::read(fixture.join("expect").join(stands_in)).unwrap();
        let same = bytes == expected || (path.ends_with(".json") && unordered(&bytes) == unordered(&expected));
        if !same {
            wrong.push(format!("{path} is not the runner's: compare {}", dir.join("out").join(path).display()));
        }
    }
    wrong.extend(written.keys().map(|path| format!("{path} is written, and the runner writes none")));
    wrong
}

/// Every fixture's run leaves the files the runner of ODK 1.7 leaves where owlmake emulates
/// it, and no other, and ends as it ends.
#[test]
fn a_release_is_the_real_runners_file_for_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/release-runner");
    let mut fixtures: Vec<PathBuf> =
        std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| p.join("args").is_file()).collect();
    fixtures.sort();
    assert!(fixtures.len() > 30, "only {} fixtures under {}", fixtures.len(), root.display());
    let work = scratch::dir().join("release_runner");
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
            scope.spawn(|| {
                while let Some(fixture) = fixtures.get(next.fetch_add(1, std::sync::atomic::Ordering::SeqCst)) {
                    let name = fixture.file_name().unwrap().to_string_lossy().into_owned();
                    let found = wrong(fixture, &work.join(&name));
                    failed.lock().unwrap().extend(found.into_iter().map(|w| format!("{name}: {w}")));
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    let _ = std::fs::remove_dir_all(&work);
}

/// An option the command does not implement, a reasoner it does not have, a
/// second ontology and a line with none are refused by name, and nothing is
/// written.
#[test]
fn what_the_release_runner_does_not_implement_is_refused_by_name() {
    let dir = scratch::dir().join("release_runner_refused");
    std::fs::create_dir_all(&dir).unwrap();
    for (args, refusal) in [
        (&["--makeEL", "a.obo", "--justify"][..], "owlmake does not implement `--makeEL`, `--justify`"),
        (&["--reasoner", "jfact", "a.obo"], "owlmake does not implement `--reasoner jfact`"),
        (&["a.obo", "b.obo"], "beside `a.obo` the command names `b.obo`"),
        (&["--simple"], "no ontology is named"),
        (&["a.obo", "--outdir"], "`--outdir` is given no value"),
    ] {
        let out = bin().arg("ontology-release-runner").args(args).current_dir(&dir).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.code() == Some(255) && said.contains(refusal), "{args:?}: {:?}\n{said}", out.status);
        assert_eq!(held(&dir), BTreeMap::new(), "{args:?} wrote something");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
