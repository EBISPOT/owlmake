//! **The oracle for `update_repo`.**
//!
//! Each fixture under `tests/fixtures/odk-<version>-update/` is a repository
//! before ODK's own `odk.py update` ran on it (`before/`, its configuration
//! carried as an `owlmake.yaml`) and the files that command left (`after/`),
//! written by `scripts/gen_odk_update_fixture.sh` — never by hand. owlmake's
//! `update_repo` has to leave the same bytes, and nothing else.

mod scratch;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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

fn files(root: &Path) -> BTreeSet<PathBuf> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeSet<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                out.insert(path.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(&root.join("src"), root, &mut out);
    out
}

fn om(root: &Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_om")).args(args).arg("-C").arg(root).output().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let root = scratch::dir().join(name);
    let _ = std::fs::remove_dir_all(&root);
    root
}

/// Whether `file` says for a build what ODK 1.5 wrote. Its template leaves another number of
/// blank lines at the end of each placeholder and between the lines of a catalog, and gives
/// `semapv` another namespace than the vocabulary has, where owlmake writes the one it has.
fn says_what_odk_1_5_says(file: &Path, got: &[u8], want: &[u8]) -> bool {
    let (got, want) = (std::str::from_utf8(got).unwrap(), std::str::from_utf8(want).unwrap());
    if file.ends_with("catalog-v001.xml") {
        let entries = |text: &str| -> Vec<(String, String)> {
            let of = |line: &str, key: &str| line.split(&format!(" {key}=\"")).nth(1).and_then(|v| v.split('"').next()).unwrap().to_string();
            text.lines().filter(|line| line.contains("<uri ")).map(|line| (of(line, "name"), of(line, "uri"))).collect()
        };
        return entries(got) == entries(want);
    }
    got.trim_end() == want.replace("/semapv/\n", "/semapv/vocab/\n").trim_end()
}

#[test]
fn update_repo_leaves_what_odk_leaves() {
    let mut names = Vec::new();
    for (release, at_least) in [("odk-1.5.4-update", 3), ("odk-1.6.1-update", 4), ("odk-1.7-update", 1)] {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(release);
        let mut of_release: Vec<_> = std::fs::read_dir(&fixtures)
            .expect("the fixture directory")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join("before/owlmake.yaml").exists())
            .collect();
        of_release.sort();
        assert!(of_release.len() >= at_least, "fixtures under {}", fixtures.display());
        names.extend(of_release);
    }
    let mut problems = Vec::new();
    for fixture in &names {
        let name = fixture.file_name().unwrap().to_string_lossy().to_string();
        let root = scratch(&name);
        copy_tree(&fixture.join("before"), &root);
        let out = om(&root, &["update-repo"]);
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));

        let expected = files(&fixture.join("after"));
        for file in &expected {
            let (want, got) = (std::fs::read(fixture.join("after").join(file)).unwrap(), std::fs::read(root.join(file)));
            let is_1_5 = fixture.parent().unwrap().ends_with("odk-1.5.4-update");
            let alike = match &got {
                Ok(got) if is_1_5 => says_what_odk_1_5_says(file, got, &want),
                got => got.as_ref().ok() == Some(&want),
            };
            if !alike {
                problems.push(format!("{name}: {} differs from what ODK wrote", file.display()));
            }
        }
        let untouched = files(&fixture.join("before"));
        for file in files(&root) {
            if !expected.contains(&file) && !untouched.contains(&file) {
                problems.push(format!("{name}: {} was written and ODK writes no such file", file.display()));
            }
        }

        // A component that is still a placeholder is made by the next build:
        // its stamp is newer than it, as ODK dates the two.
        let stamps = files(&fixture.join("after")).into_iter().filter(|f| f.starts_with("src/ontology/tmp"));
        for stamp in stamps {
            let component = stamp.file_name().unwrap().to_string_lossy().replace("stamp-component-", "");
            let dated = |file: &Path| std::fs::metadata(root.join(file)).unwrap().modified().unwrap();
            if dated(&stamp) <= dated(&Path::new("src/ontology/components").join(&component)) {
                problems.push(format!("{name}: {} is no newer than its component", stamp.display()));
            }
        }

        // A second run has nothing left to do.
        let before: Vec<_> = files(&root).into_iter().map(|f| (std::fs::read(root.join(&f)).unwrap(), f)).collect();
        assert!(om(&root, &["make", "update_repo"]).status.success());
        for (bytes, file) in before {
            if std::fs::read(root.join(&file)).unwrap() != bytes {
                problems.push(format!("{name}: {} changed on a second run", file.display()));
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// What a repository has made its own is kept: a module, a component or a
/// template that exists is not replaced by its placeholder.
#[test]
fn update_repo_keeps_what_is_there() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/odk-1.6.1-update/sink/before");
    let root = scratch("keeps");
    copy_tree(&fixture, &root);
    let mine = [
        "src/ontology/components/plain.owl",
        "src/ontology/imports/ro_terms.txt",
        "src/templates/one.tsv",
        "src/ontology/sink-idranges.owl",
    ];
    for file in mine {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "the repository's own\n").unwrap();
    }
    assert!(om(&root, &["make", "update_repo"]).status.success());
    for file in mine {
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), "the repository's own\n", "{file}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A repository whose build is a Makefile has no options in a file of owlmake's to be
/// brought into step with, and is told so.
#[test]
fn update_repo_is_for_a_standard_file() {
    let root = scratch("not_standard");
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::write(ont.join("foo-odk.yaml"), "id: foo\n").unwrap();
    std::fs::write(ont.join("Makefile"), "foo.owl: foo-edit.owl\n\trobot merge -i $< -o $@\n").unwrap();
    std::fs::write(ont.join("foo-edit.owl"), "Ontology(<http://example.org/foo.owl>)\n").unwrap();
    let out = om(&root, &["update-repo"]);
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(!out.status.success() && said.contains("not built from one"), "{said}");
    assert!(!ont.join("../sparql").exists(), "and nothing was written");
    let _ = std::fs::remove_dir_all(&root);
}
