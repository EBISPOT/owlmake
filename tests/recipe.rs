//! End-to-end tests for the recipe interpreter ([`owlmake::build::recipe`]): a
//! recipe line, with its variables already expanded, is decomposed and executed
//! in-process. A tool name such as `robot` or `jq` at command position is
//! rewritten to the owlmake binary's matching subcommand, and file operations
//! run natively, so such a name never resolves to a system `robot` or `jq`. A
//! script the recipe shells out to reaches those same subcommands through a
//! shim directory prepended to the shell's `PATH`.

mod scratch;

use std::path::{Path, PathBuf};

use owlmake::build::recipe;

const BIN: &str = env!("CARGO_BIN_EXE_om");

fn workdir(name: &str) -> PathBuf {
    let dir = scratch::dir().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(line: &str, dir: &Path) {
    recipe::run_line(line, dir, Path::new(BIN), "robot", &Default::default()).expect(line);
}

/// A small mixed recipe: a `robot` chain (dispatched to the owlmake binary), a
/// native file copy, and a `jq` pipeline with a redirect (shell-rewritten to
/// owlmake's own `jq`). All three must run end-to-end.
#[test]
fn mixed_recipe_runs_end_to_end() {
    let dir = workdir("mixed");
    std::fs::write(
        dir.join("in.ofn"),
        "Prefix(:=<http://x/>)\nOntology(\nDeclaration(Class(:A))\nDeclaration(Class(:B))\nSubClassOf(:A :B)\n)\n",
    )
    .unwrap();

    // `robot` chain → owlmake binary (file in / file out, no PATH dependency).
    run("robot convert -i in.ofn -o out.ofn --format ofn", &dir);
    assert!(dir.join("out.ofn").is_file(), "robot convert produced no output");
    assert!(std::fs::read_to_string(dir.join("out.ofn")).unwrap().contains("SubClassOf"));

    // Native file copy (no shell).
    run("cp out.ofn final.ofn", &dir);
    assert_eq!(
        std::fs::read_to_string(dir.join("final.ofn")).unwrap(),
        std::fs::read_to_string(dir.join("out.ofn")).unwrap()
    );

    // jq pipeline with a redirect → owlmake's own `jq` via explicit-path rewrite.
    run("echo '{\"v\":42}' | jq -r .v > num.txt", &dir);
    assert_eq!(std::fs::read_to_string(dir.join("num.txt")).unwrap().trim(), "42");

    let _ = std::fs::remove_dir_all(&dir);
}

/// A recipe that shells out to an *external script* which itself calls bare
/// `jq` must still resolve `jq` to owlmake's own — via the shim dir the
/// interpreter prepends to the shell's PATH (the case the in-line rewrite can't
/// cover, since the call lives inside the script, not the recipe line).
#[test]
fn external_script_resolves_bundled_tool_via_shim() {
    let dir = workdir("shim");
    std::fs::write(
        dir.join("nested.sh"),
        "#!/bin/sh\necho '{\"k\":7}' | jq -r .k > out.txt\n",
    )
    .unwrap();
    // The shim dir is prepended to PATH, so it wins even if a system jq exists.
    run("sh nested.sh", &dir);
    assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap().trim(), "7");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `egrep` and `fgrep` are owlmake's `grep -E` and `grep -F`, on a recipe's line and in a
/// script it runs, whether or not the machine has either.
#[test]
fn egrep_and_fgrep_are_grep_with_its_syntax() {
    let dir = workdir("egrep");
    std::fs::write(dir.join("in.txt"), "id: X:1\nname: a\nxref: a|b\n").unwrap();
    std::fs::write(dir.join("nested.sh"), "#!/bin/sh\negrep '^(id|name):' in.txt\nfgrep 'a|b' in.txt\n").unwrap();
    // An `egrep` of the machine's, which would say so.
    let machines = dir.join("bin");
    std::fs::create_dir_all(&machines).unwrap();
    for name in ["egrep", "fgrep"] {
        std::fs::write(machines.join(name), "#!/bin/sh\necho the machine\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(machines.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let path = format!("{}:{}", machines.display(), std::env::var("PATH").unwrap());
    let run = |line: &str| {
        let environment = recipe::Environment { variables: vec![("PATH".to_string(), Some(path.clone()))], ..Default::default() };
        recipe::run_line(line, &dir, Path::new(BIN), "robot", &environment).expect(line);
    };
    run("egrep '^(id|name):' in.txt > line.txt; fgrep 'a|b' in.txt >> line.txt");
    run("sh nested.sh > script.txt");
    for out in ["line.txt", "script.txt"] {
        assert_eq!(std::fs::read_to_string(dir.join(out)).unwrap(), "id: X:1\nname: a\nxref: a|b\n", "{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `&&`/`;`-separated commands run in sequence, and a line that fails is an error.
#[test]
fn commands_run_in_sequence_and_a_line_that_fails_is_an_error() {
    let dir = workdir("seq");
    run("mkdir -p a/b && touch a/b/c.txt ; touch a/d.txt", &dir);
    assert!(dir.join("a/b/c.txt").exists());
    assert!(dir.join("a/d.txt").exists());

    assert!(recipe::run_line("rm does-not-exist", &dir, Path::new(BIN), "robot", &Default::default()).is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

/// `touch` of a file that is there dates it now, as it dates a file it makes.
/// A file written right after it, as a target made from it is, is dated no
/// earlier than it. MONDO's `wget URL -O $@ && touch $@` re-dates a download
/// the server dated. A directory is dated now too.
#[test]
fn touch_dates_a_file_that_is_there_now() {
    use std::time::{Duration, SystemTime};
    let dir = workdir("touch-dates");
    let day_ago = SystemTime::now() - Duration::from_secs(86_400);
    let date = |path: &Path| {
        let times = std::fs::FileTimes::new().set_accessed(day_ago).set_modified(day_ago);
        std::fs::File::open(path).unwrap().set_times(times).unwrap();
    };
    let dated = |name: &str| std::fs::metadata(dir.join(name)).unwrap().modified().unwrap();
    let recent = day_ago + Duration::from_secs(3_600);
    // Twenty times over. A file dated by a finer clock than the system's is
    // dated after the next file written only while both fall within one tick
    // of the system's clock, and a single try can fall across a tick.
    for i in 0..20 {
        let (stamp, made) = (format!("stamp{i}"), format!("made{i}"));
        std::fs::write(dir.join(&stamp), "s\n").unwrap();
        date(&dir.join(&stamp));
        run(&format!("touch {stamp}"), &dir);
        std::fs::write(dir.join(&made), "m\n").unwrap();
        assert!(dated(&stamp) > recent, "`touch {stamp}` left the file it touched dated a day ago");
        assert!(
            dated(&made) >= dated(&stamp),
            "`{made}`, written after `touch {stamp}`, is dated before it: {:?} < {:?}",
            dated(&made),
            dated(&stamp)
        );
        assert_eq!(std::fs::read_to_string(dir.join(&stamp)).unwrap(), "s\n", "`touch` changed what the file holds");
    }
    std::fs::create_dir(dir.join("sub")).unwrap();
    date(&dir.join("sub"));
    run("touch sub", &dir);
    assert!(dated("sub") > recent, "`touch sub` left the directory dated a day ago");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A line's redirections do what they do in `sh`, whichever of owlmake's own
/// commands the line runs. `2>&1` after `> FILE` puts standard error into the
/// file standard output is open on, after what standard output wrote there;
/// `2> FILE` makes the file however little the command says; `>&2` sends the
/// output to standard error and makes no file.
#[test]
fn a_lines_redirections_are_applied_as_the_shell_applies_them() {
    let dir = workdir("redirections");
    std::fs::write(dir.join("in.json"), "{\"a\":1}\n").unwrap();
    std::fs::write(dir.join("in.txt"), "b\na\n").unwrap();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));

    run("jq . in.json nosuch.json > both.txt 2>&1 || true", &dir);
    let both = read("both.txt");
    assert!(
        both.starts_with("{\n  \"a\": 1\n}\n") && both.contains("nosuch.json"),
        "standard output and then standard error, in one file: {both:?}"
    );

    run("echo hi > out.txt 2> err.log", &dir);
    assert_eq!((read("out.txt").as_str(), read("err.log").as_str()), ("hi\n", ""));

    run("echo note >&2", &dir);
    assert!(!dir.join("&2").exists(), "`>&2` wrote a file named `&2`");

    run("sort < in.txt > sorted.txt 2>&1", &dir);
    assert_eq!(read("sorted.txt"), "a\nb\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `robot … 2> FILE` makes FILE and writes there what the command says on
/// standard error: nothing when it has nothing to say, whatever progress it
/// would show a terminal, and otherwise the violations it finds and what the file it
/// writes leaves out, with no time of day. What the recipe builds is what it builds without the redirection, byte
/// for byte, whether it is one command or several and whichever of them is
/// redirected. Why a command failed is said on standard output, by the command
/// and by a script that calls it. Built from the plan alone, with the Makefile
/// gone.
#[test]
fn an_ontology_command_writes_its_errors_to_the_file_it_is_given() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/hermit_faithfulness/bfo.owl");
    let build = |name: &str, target: &str, recipe: &str| {
        let dir = workdir(name);
        std::fs::copy(&source, dir.join("in.owl")).unwrap();
        std::fs::write(dir.join("classes.rq"), "SELECT ?c WHERE { ?c a <http://www.w3.org/2002/07/owl#Class> }\n").unwrap();
        make_from_makefile(&dir, &format!("{target}: in.owl\n{recipe}"), &["--regenerate", "--plan-only"]);
        std::fs::remove_file(dir.join("Makefile")).unwrap();
        let out = std::process::Command::new(BIN).args(["make", target]).current_dir(&dir).output().unwrap();
        (dir, out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    // What an OBO graph of `in.owl` does not say.
    const NOT_IN_A_GRAPH: &str = "WARN: the OBO graph leaves out 19 axiom(s): 19 DisjointClasses (first: \
        DisjointClasses(<http://purl.obolibrary.org/obo/BFO_0000002> <http://purl.obolibrary.org/obo/BFO_0000003>))\n\
        WARN: the OBO graph leaves out the language or the datatype of 292 value(s)\n";
    // (the target, its recipe, how many error files the recipe makes)
    let cases = [
        ("one.owl", "\trobot convert -i in.owl -o $@ 2> 1.log\n", 1),
        ("appended.owl", "\trobot convert -i in.owl -o $@ 2>> 1.log\n", 1),
        ("printed.txt", "\trobot convert -i in.owl -o printed.owl > $@ 2> 1.log\n", 1),
        ("staged.owl", "\trobot convert -i in.owl -o $@.tmp.owl 2> 1.log && mv $@.tmp.owl $@\n", 1),
        ("last.obo", "\trobot annotate -i in.owl --annotation rdfs:comment hi -o t.owl\n\trobot remove -i t.owl --select individuals -o $@ 2> 1.log\n", 1),
        ("last.ttl", "\trobot annotate -i in.owl --annotation rdfs:comment hi -o t.owl && robot convert -i t.owl -o $@ 2> 1.log\n", 1),
        ("first.ttl", "\trobot annotate -i in.owl --annotation rdfs:comment hi -o t.owl 2> 1.log\n\trobot convert -i t.owl -o $@\n", 1),
        ("both.json", "\trobot convert -i in.owl -o t.ttl 2> 1.log && robot convert -i t.ttl -o $@ 2> 2.log\n", 2),
        ("branch.owl", "\tif [ -f in.owl ]; then robot convert -i in.owl -o $@ 2> 1.log; fi\n", 1),
    ];
    for (i, (target, recipe, logs)) in cases.into_iter().enumerate() {
        let (dir, ok, err) = build(&format!("errors-{i}"), target, recipe);
        assert!(ok, "`{recipe}`:\n{err}");
        for log in 1..=logs {
            let said = std::fs::read_to_string(dir.join(format!("{log}.log")));
            let expected = if (target, log) == ("both.json", 2) { NOT_IN_A_GRAPH } else { "" };
            assert_eq!(said.ok().as_deref(), Some(expected), "`{recipe}`: {log}.log\n{err}");
        }
        let plain = regex::Regex::new(r" 2>>? \d\.log").unwrap().replace_all(recipe, "").into_owned();
        let (plain_dir, ok, err) = build(&format!("errors-{i}-plain"), target, &plain);
        assert!(ok, "`{plain}`:\n{err}");
        assert!(
            std::fs::read(dir.join(target)).unwrap() == std::fs::read(plain_dir.join(target)).unwrap(),
            "`{recipe}` builds {target} differently from the recipe without the redirection"
        );
        for d in [dir, plain_dir] {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    let log = |dir: &Path| std::fs::read_to_string(dir.join("1.log")).unwrap_or_default();
    let (dir, ok, err) = build("errors-failed", "out.owl", "\trobot convert -i nosuch.owl -o $@ 2> 1.log\n");
    assert!(!ok && log(&dir).is_empty(), "the file holds the error: {:?}\n{err}", log(&dir));
    let _ = std::fs::remove_dir_all(&dir);
    for (i, recipe) in [
        "\trobot convert -i nosuch.owl -o x.owl > $@ || true\n",
        "\tprintf '#!/bin/sh\\nrobot convert -i nosuch.owl -o x.owl\\n' > say.sh\n\tsh say.sh > $@ || true\n",
        "\trobot query -i in.owl --format tsv --query things.rq x.tsv > $@ || true\n",
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("errors-printed-{i}");
        let construct = "CONSTRUCT { ?s a ?o } WHERE { ?s a ?o }";
        let recipe = format!("\techo '{construct}' > things.rq\n{recipe}");
        let (dir, ok, err) = build(&name, "out.txt", &recipe);
        let printed = std::fs::read_to_string(dir.join("out.txt")).unwrap_or_default();
        let why = if recipe.contains("--format tsv") { "No output format for Lang:TSV" } else { "nosuch.owl" };
        assert!(ok && printed.contains(why), "`{recipe}` prints {printed:?}\n{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    let recipe = "\trobot verify -i in.owl --queries classes.rq --output-dir . 2> 1.log || true\n\techo done > $@\n";
    let (dir, ok, err) = build("errors-verify", "out.txt", recipe);
    assert!(ok, "{err}");
    assert!(
        log(&dir).contains("http://purl.obolibrary.org/obo/BFO_0000001") && !log(&dir).starts_with('['),
        "the file does not hold the violations, or holds the time of day: {:?}\n{err}",
        log(&dir)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A line's parts share one shell, as make runs them: a `cd` reaches every
/// part after it, and so do a variable set or exported, and the status `$?`
/// reads.
#[test]
fn the_parts_of_a_line_share_one_shell() {
    let dir = workdir("one-shell");
    run("mkdir -p a/b && cd a && pwd > b/where.txt", &dir);
    let where_ = std::fs::read_to_string(dir.join("a/b/where.txt")).unwrap();
    assert_eq!(Path::new(where_.trim()), dir.join("a").canonicalize().unwrap());
    run("mkdir -p c; cd c; touch here.txt", &dir);
    assert!(dir.join("c/here.txt").is_file());
    run("export x=1 && sh -c 'echo x=$x' > exported.txt", &dir);
    assert_eq!(std::fs::read_to_string(dir.join("exported.txt")).unwrap().trim(), "x=1");
    run("y=2; echo y=$y > assigned.txt", &dir);
    assert_eq!(std::fs::read_to_string(dir.join("assigned.txt")).unwrap().trim(), "y=2");
    run("false; echo status=$? > status.txt", &dir);
    assert_eq!(std::fs::read_to_string(dir.join("status.txt")).unwrap().trim(), "status=1");
    // A parameter is expanded where it stands, as the shell expands it.
    let with_x = recipe::Environment { variables: vec![("X".into(), Some("1".into()))], ..Default::default() };
    recipe::run_line("echo x=$X > x.txt", &dir, Path::new(BIN), "robot", &with_x)
        .unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("x.txt")).unwrap().trim(), "x=1");
    run("echo '$X' > literal.txt", &dir);
    assert_eq!(std::fs::read_to_string(dir.join("literal.txt")).unwrap().trim(), "$X");
    // A part that fails still fails the line.
    assert!(recipe::run_line("cd a && ls not-in-a", &dir, Path::new(BIN), "robot", &Default::default()).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `make` the shell reaches inside a control construct — UBERON's
/// `if [ ! -f mirror/ncbitaxondisjoints.owl ]; then make mirror/ncbitaxondisjoints.owl
/// MIR=true IMP=true ; fi` — is owlmake's own, and builds the target from the
/// repository's plan. There is no Makefile for any other `make` to read.
#[test]
fn a_make_inside_a_shell_construct_builds_from_the_plan() {
    let root = workdir("submake");
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::write(
        root.join("owlmake.yaml"),
        "emulate_odk_version: 1.6.1\n\
         id: tiny\n\
         uribase: http://example.org\n\
         edit_format: ofn\n\
         targets:\n\
         - target: made.txt\n\
         \x20 steps:\n\
         \x20 - op: print\n\
         \x20   message: made-by-the-plan\n\
         \x20   dst: made.txt\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("tiny-edit.ofn"),
        "Prefix(:=<http://example.org/tiny/>)\nOntology(<http://example.org/tiny.owl>\n\
         Declaration(Class(<http://example.org/TINY_0000001>))\n)\n",
    )
    .unwrap();
    run("if [ ! -f made.txt ]; then make made.txt ; fi && cp made.txt copy.txt", &ont);
    assert_eq!(
        std::fs::read_to_string(ont.join("copy.txt")).unwrap().trim(),
        "made-by-the-plan"
    );
    let _ = std::fs::remove_dir_all(&root);
}


/// A plan-only repository whose one target is the shell command `command`, run
/// with `om make linked.owl` in its ontology directory next to `source.owl`.
fn build_linked(name: &str, command: &str) -> (PathBuf, bool) {
    let root = workdir(name);
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::write(
        root.join("owlmake.yaml"),
        format!(
            "emulate_odk_version: 1.6.1\n\
             id: tiny\n\
             uribase: http://example.org\n\
             edit_format: ofn\n\
             targets:\n\
             - target: linked.owl\n\
             \x20 steps:\n\
             \x20 - op: shell\n\
             \x20   command: {command}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        ont.join("tiny-edit.ofn"),
        "Prefix(:=<http://example.org/tiny/>)\nOntology(<http://example.org/tiny.owl>\n)\n",
    )
    .unwrap();
    std::fs::write(ont.join("source.owl"), SOURCE).unwrap();
    let ok = std::process::Command::new(BIN)
        .args(["make", "linked.owl"])
        .current_dir(&ont)
        .output()
        .expect("running om")
        .status
        .success();
    (root, ok)
}

const SOURCE: &str = "Prefix(:=<http://example.org/src/>)\nOntology(<http://example.org/src.owl>\n\
                      Declaration(Class(:A))\n)\n";

/// A rule whose command names its target and has no ontology before it — it
/// writes the target itself — leaves nothing behind when the command fails, so
/// the next build does not find the target made.
#[test]
fn a_failed_command_leaves_no_target_behind() {
    let (root, ok) = build_linked("failed-link", "false && ln -f -s source.owl linked.owl");
    assert!(!ok, "the build succeeded");
    let linked = root.join("src/ontology/linked.owl");
    assert!(
        std::fs::symlink_metadata(&linked).is_err(),
        "a failed command left `linked.owl` behind"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// …and when it succeeds, what it made is the target: the link, with the file it
/// links to untouched.
#[test]
fn a_command_that_makes_its_target_keeps_what_it_made() {
    let (root, ok) = build_linked("made-link", "ln -f -s source.owl linked.owl");
    assert!(ok, "the build failed");
    let ont = root.join("src/ontology");
    assert_eq!(std::fs::read_link(ont.join("linked.owl")).unwrap(), Path::new("source.owl"));
    assert_eq!(std::fs::read_to_string(ont.join("source.owl")).unwrap(), SOURCE);
    let _ = std::fs::remove_dir_all(&root);
}

/// `om make <goals>` over `makefile`, written at `dir`: whether the build
/// succeeded, and what it said.
fn make_from_makefile(dir: &Path, makefile: &str, goals: &[&str]) -> (bool, String) {
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    let out = std::process::Command::new(BIN)
        .arg("make")
        .args(goals)
        .current_dir(dir)
        .output()
        .expect("running om");
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// `om make <goals>` over `makefile`, written at `dir`, or where `alone` from the plan of it,
/// with the Makefile taken out: as [`make_from_makefile`] says it.
fn make_from(dir: &Path, makefile: &str, alone: bool, goals: &[&str]) -> (bool, String) {
    if !alone {
        return make_from_makefile(dir, makefile, goals);
    }
    let planned = make_from_makefile(dir, makefile, &["--plan-only", "--regenerate"]);
    if !planned.0 {
        return planned;
    }
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    let out = std::process::Command::new(BIN).arg("make").args(goals).current_dir(dir).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// `om make <goals>` from the plan of `makefile` alone, which says that the build writes as
/// ODK 1.7 does.
fn make_as_odk_1_7(dir: &Path, makefile: &str, goals: &[&str]) -> (bool, String) {
    let planned = make_from_makefile(dir, makefile, &["--plan-only", "--regenerate"]);
    if !planned.0 {
        return planned;
    }
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    let plan = std::fs::read_to_string(dir.join("owlmake.yaml")).unwrap();
    let release = "emulate_odk_version: 1.7.0\nemulate_robot_version: 1.9.11\n";
    std::fs::write(dir.join("owlmake.yaml"), format!("{release}{plan}")).unwrap();
    let out = std::process::Command::new(BIN).arg("make").args(goals).current_dir(dir).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// One class labelled `label`, in an ontology of that name.
fn labelled(label: &str) -> String {
    format!(
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://example.org/{label}.owl>\n\
         Declaration(Class(<http://example.org/C>))\n\
         AnnotationAssertion(rdfs:label <http://example.org/C> \"{label}\")\n)\n"
    )
}

/// `.PHONY` says that a target is made on every run, and nothing of what its recipe writes:
/// the file of its name where a command's `-o` names it, over an older one, for the target
/// that needs it, and the files beside it and no other where none does. A dry run prints
/// the write.
#[test]
fn a_phony_target_is_the_file_its_recipe_writes() {
    let cases: &[(&str, &str, &[&str], &[(&str, &str)], &[&str])] = &[
        ("convert", "o.ofn: a.ofn\n\trobot convert -i a.ofn -o o.ofn\n", &["o.ofn"], &[("o.ofn", "\"a\"")], &[]),
        (
            "annotate",
            "o.owl: a.ofn\n\trobot annotate -i a.ofn --ontology-iri http://example.org/x -o $@\n",
            &["o.owl"],
            &[("o.owl", "<owl:Ontology rdf:about=\"http://example.org/x\"")],
            &[],
        ),
        ("no-ending", "o: a.ofn\n\trobot convert -i a.ofn -f ofn -o o\n", &["o"], &[("o", "Ontology(")], &[]),
        ("moved", "o.ofn: a.ofn\n\trobot merge -i a.ofn -o t.ofn && mv t.ofn $@\n", &["o.ofn"], &[("o.ofn", "\"a\"")], &["t.ofn"]),
        (
            "edited",
            "o.ofn: a.ofn\n\trobot convert -i a.ofn -o $@\n\tsed -i 's/\"a\"/\"z\"/' $@\n",
            &["o.ofn"],
            &[("o.ofn", "\"z\"")],
            &[],
        ),
        (
            "needed",
            "final.ofn: o.ofn b.ofn\n\trobot merge -i o.ofn -i b.ofn -o $@\no.ofn: a.ofn\n\trobot convert -i a.ofn -o o.ofn\n",
            &["final.ofn"],
            &[("o.ofn", "\"a\""), ("final.ofn", "\"b\"")],
            &[],
        ),
        (
            "past-a-failure",
            "o.ofn: a.ofn\n\tfalse\n\trobot convert -i a.ofn -o $@\n\tfalse\n",
            &["-i", "o.ofn"],
            &[("o.ofn", "\"a\"")],
            &[],
        ),
        ("beside", "o.owl: a.ofn\n\trobot convert -i a.ofn -o side.ofn\n", &["o.owl"], &[("side.ofn", "\"a\"")], &["o.owl"]),
        ("nowhere", "o.owl: a.ofn\n\trobot reason -i a.ofn -r ELK\n", &["o.owl"], &[], &["o.owl"]),
        // A file of the target's name in another folder is another file.
        (
            "in-a-folder",
            "o.owl: a.ofn\n\tmkdir -p tmp\n\trobot convert -i a.ofn -f ofn -o tmp/o.owl\n",
            &["o.owl"],
            &[("tmp/o.owl", "Ontology(")],
            &["o.owl"],
        ),
        (
            "in-a-folder-too",
            "o.owl: a.ofn\n\tmkdir -p tmp\n\trobot convert -i a.ofn -f ofn -o tmp/o.owl merge -i b.ofn -o o.owl\n",
            &["o.owl"],
            &[("tmp/o.owl", "Ontology("), ("o.owl", "<rdf:RDF")],
            &[],
        ),
    ];
    let mut wrong = Vec::new();
    for (name, rules, goals, held, absent) in cases {
        for (from, alone) in [("makefile", false), ("plan", true)] {
            let dir = workdir(&format!("phony-{name}-{from}"));
            for label in ["a", "b"] {
                std::fs::write(dir.join(format!("{label}.ofn")), labelled(label)).unwrap();
            }
            if *name == "convert" {
                std::fs::write(dir.join("o.ofn"), "old\n").unwrap();
            }
            let (ok, err) = make_from(&dir, &format!(".PHONY: o o.ofn o.owl\n{rules}"), alone, goals);
            let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap_or_default();
            let lacks = held.iter().filter(|(file, text)| !read(file).contains(text)).map(|(file, _)| *file);
            let extra = absent.iter().filter(|file| dir.join(file).exists()).copied();
            let files: Vec<&str> = lacks.chain(extra).collect();
            if !ok || !files.is_empty() {
                wrong.push(format!("{name}, from the {from}: success {ok}, wrong {files:?}\n{err}"));
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    let dir = workdir("phony-dry-run");
    std::fs::write(dir.join("a.ofn"), labelled("a")).unwrap();
    std::fs::write(dir.join("Makefile"), ".PHONY: o.ofn\no.ofn: a.ofn\n\trobot convert -i a.ofn -o o.ofn\n").unwrap();
    let out = std::process::Command::new(BIN).args(["make", "-n", "o.ofn"]).current_dir(&dir).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(said.contains("convert --input a.ofn --output o.ofn"), "{said}");
    assert!(!dir.join("o.ofn").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `cp` or `mv` onto the target whose source is not there fails, and the target with it:
/// the ontology of the command before it is not the target, which stays as it was. A
/// source that a command of the recipe wrote is there, whatever its name.
#[test]
fn a_copy_onto_the_target_of_a_file_that_is_not_there_fails_the_target() {
    let merge = "robot merge -i a.ofn -o side.ofn";
    // Whether the target is made, and what it then holds: `old` where it stays as it was.
    let cases: &[(&str, String, bool, &str)] = &[
        ("cp", format!("{merge}\n\tcp sied.ofn $@"), false, "old"),
        ("mv", format!("{merge} && mv sied.ofn $@"), false, "old"),
        ("cp-f", format!("{merge}\n\tcp -f sied.ofn $@"), false, "old"),
        ("branch", format!("{merge}\n\tif [ -f side.ofn ]; then cp sied.ofn $@; fi"), false, "old"),
        ("let-fail", format!("{merge}\n\t-cp sied.ofn $@"), true, "old"),
        ("answered", format!("{merge}\n\tcp sied.ofn $@ || cp side.ofn $@"), true, "\"a\""),
        ("there", format!("{merge}\n\tmv side.ofn $@"), true, "\"a\""),
        (
            "of-its-name",
            "mkdir -p tmp\n\trobot convert -i a.ofn -f omn -o tmp/o.ofn && mv tmp/o.ofn $@".to_string(),
            true,
            "Ontology: ",
        ),
    ];
    let mut wrong = Vec::new();
    for (name, recipe, made, holds) in cases {
        for (from, alone) in [("makefile", false), ("plan", true)] {
            let dir = workdir(&format!("copied-{name}-{from}"));
            std::fs::write(dir.join("o.ofn"), "old\n").unwrap();
            std::fs::write(dir.join("a.ofn"), labelled("a")).unwrap();
            let (ok, err) = make_from(&dir, &format!("o.ofn: a.ofn\n\t{recipe}\n"), alone, &["-B", "o.ofn"]);
            let held = std::fs::read_to_string(dir.join("o.ofn")).unwrap_or_default();
            if ok != *made || !held.contains(holds) || (!made && !err.contains("sied.ofn")) {
                wrong.push(format!("{name}, from the {from}: success {ok}, holding {held}\n{err}"));
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A `convert` whose `--format` names no format fails where it stands and writes nothing,
/// whatever its `-o` names: the target, which stays as it was, or a file beside it. What
/// answers for it in the recipe answers for this. A format that exists is written under
/// any name.
#[test]
fn a_format_that_does_not_exist_fails_the_convert() {
    let convert = |rest: &str| format!("robot convert -i a.ofn {rest}");
    // Whether the target is made, what it then holds, and the file beside it that there is not.
    let cases: &[(&str, String, bool, &str, &str)] = &[
        ("target", convert("-f nosuch -o $@"), false, "old", ""),
        ("empty", convert("-f \"\" -o $@"), false, "old", ""),
        ("another-name", convert("-f turtle -o $@"), false, "old", ""),
        ("another-name-beside", convert("-o side.rdf\n\trobot merge -i a.ofn -o $@"), false, "old", "side.rdf"),
        ("beside", convert("-f nosuch -o side.ofn\n\trobot merge -i a.ofn -o $@"), false, "old", "side.ofn"),
        ("goes-on", convert("-f nosuch -o $@ convert -f owl -o side.owl"), false, "old", "side.owl"),
        ("then-next", convert("-f nosuch -o $@\n\ttouch side.txt"), false, "old", "side.txt"),
        ("branch", format!("if [ -f a.ofn ]; then {}; fi", convert("-f nosuch -o $@")), false, "old", ""),
        ("moved", "robot merge -i a.ofn -o $@.tmp && mv $@.tmp $@".to_string(), false, "old", "o.ofn.tmp"),
        ("let-fail", convert("-f nosuch -o $@ || true"), true, "old", ""),
        ("let-fail-beside", convert("-f nosuch -o side.ofn || true\n\trobot merge -i a.ofn -o $@"), true, "\"a\"", "side.ofn"),
        ("answered", convert("-f nosuch -o $@ || robot merge -i a.ofn -o $@"), true, "\"a\"", ""),
        ("exists", convert("-f OMN -o $@.tmp && mv $@.tmp $@"), true, "Ontology: ", "o.ofn.tmp"),
    ];
    let mut wrong = Vec::new();
    for (name, recipe, made, holds, absent) in cases {
        for (from, alone) in [("makefile", false), ("plan", true)] {
            let dir = workdir(&format!("format-{name}-{from}"));
            std::fs::write(dir.join("o.ofn"), "old\n").unwrap();
            std::fs::write(dir.join("a.ofn"), labelled("a")).unwrap();
            let (ok, err) = make_from(&dir, &format!("o.ofn: a.ofn\n\t{recipe}\n"), alone, &["-B", "o.ofn"]);
            let held = std::fs::read_to_string(dir.join("o.ofn")).unwrap_or_default();
            let left = !absent.is_empty() && dir.join(absent).exists();
            if ok != *made || !held.contains(holds) || left || (!made && !err.contains("unknown format")) {
                wrong.push(format!("{name}, from the {from}: success {ok}, {absent} there {left}, holding {held}\n{err}"));
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A recipe reads the file a check it lets fail leaves in the folder it runs in: from a
/// line of its own, a chain and a script, with the Makefile and from the plan alone. The
/// check that fails the target leaves its file too.
#[test]
fn a_check_with_no_output_folder_leaves_its_file_to_the_recipe() {
    const FOUND: &str = "s,o\r\nhttp://e.org/a,http://e.org/b\r\n";
    let makefile = ".PHONY: fails\n\
         line.txt: x.ofn\n\trobot verify -i $< --queries line.rq || true\n\tcp line.csv $@\n\
         chain.ofn: x.ofn\n\trobot merge -i $< verify --queries sub/chain.rq --fail-on-violation false annotate --ontology-iri http://e.org/o -o $@\n\
         script.txt: x.ofn\n\tsh check.sh\n\tcat script.csv > $@\n\
         fails: x.ofn\n\trobot verify -i $< --queries fails.rq\n";
    for alone in [false, true] {
        let dir = workdir(&format!("found-{alone}"));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("x.ofn"), "Ontology(\nSubClassOf(<http://e.org/a> <http://e.org/b>)\n)\n").unwrap();
        for name in ["line", "sub/chain", "script", "fails"] {
            let query = "SELECT ?s ?o WHERE { ?s <http://www.w3.org/2000/01/rdf-schema#subClassOf> ?o }";
            std::fs::write(dir.join(format!("{name}.rq")), query).unwrap();
        }
        std::fs::write(dir.join("check.sh"), "robot verify -i x.ofn --queries script.rq || true\n").unwrap();
        let (ok, said) = make_from(&dir, makefile, alone, &["line.txt", "chain.ofn", "script.txt"]);
        assert!(ok, "alone {alone}: {said}");
        let fails = std::process::Command::new(BIN).args(["make", "fails"]).current_dir(&dir).output().unwrap();
        assert!(!fails.status.success(), "alone {alone}");
        assert_eq!(dir.join("Makefile").exists(), !alone);
        for file in ["line.csv", "line.txt", "chain.csv", "script.csv", "script.txt", "fails.csv"] {
            let found = std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("alone {alone}: {file}: {e}"));
            assert_eq!(found, FOUND, "alone {alone}: {file}");
        }
        assert!(dir.join("chain.ofn").exists(), "alone {alone}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A recipe merges the equivalent classes of an ontology that imports another as
/// the command does: over what it imports, writing its own axioms and the import,
/// and leaving the classes renamed in the import for the commands after it. As
/// UBERON's plugin for ROBOT does (`scripts/gen_uberon_plugin_fixture.sh`). Where nothing is
/// emulated, the class a set is merged into has its `oboInOwl:id` too.
#[test]
fn a_recipe_merges_equivalent_sets_across_an_import() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uberon-plugin");
    let recipes = [
        ("imports", "-s UBERON=10 -s CL=9 -l UBERON=10 -l CL=9"),
        ("imports.merged", "-s UBERON=10 -s CL=9 merge"),
        ("imports.reasoned", "-s UBERON=10 -s CL=9 -l UBERON=10 reason -r ELK reduce relax"),
        ("imports.module", "-s UBERON=10 -s CL=9 extract -m BOT --term http://purl.obolibrary.org/obo/UBERON_1"),
        (
            "imports.climbed",
            "-s UBERON=10 -s CL=9 extract -m MIREOT --lower-term http://purl.obolibrary.org/obo/UBERON_3",
        ),
        (
            "imports.options",
            "--iri-priority UBERON --iri-priority CL --comment-priority CL --preserve ZFA --reasoner hermit",
        ),
    ];
    let makefile: String = recipes
        .iter()
        .map(|(name, options)| {
            format!("{name}.owl: imports.ofn\n\trobot uberon:merge-equivalent-sets -i $< {options} -o $@\n\n")
        })
        .collect();
    let goals: Vec<String> = recipes.iter().map(|(name, _)| format!("{name}.owl")).collect();
    let goals: Vec<&str> = goals.iter().map(String::as_str).collect();
    for emulated in [true, false] {
        let dir = workdir(&format!("equivalent-sets-import-{emulated}"));
        for file in ["imports.ofn", "imports-leaf.ofn", "catalog-v001.xml"] {
            std::fs::copy(fixtures.join(file), dir.join(file)).unwrap();
        }
        let make = if emulated { make_as_odk_1_7 } else { make_from_makefile };
        let (built, said) = make(&dir, &makefile, &goals);
        assert!(built, "{said}");
        for (name, _) in recipes {
            let expected = std::fs::read_to_string(fixtures.join(format!("{name}.robot.owl"))).unwrap();
            let written = std::fs::read_to_string(dir.join(format!("{name}.owl"))).unwrap();
            let kept = "        <oio:id>CL:2</oio:id>\n";
            let is_kept = !emulated && !["imports.module", "imports.climbed"].contains(&name);
            assert_eq!(written.matches(kept).count(), usize::from(is_kept), "{name}, emulated {emulated}");
            assert_eq!(written.replace(kept, ""), expected, "{name}, emulated {emulated}");
        }
    }
}

/// A command that reads an ontology's imports from files is given the axioms a merge
/// left them, an equivalence of classes that have all become one among them: `measure`
/// counts it, as it does in one command line and as ROBOT does with UBERON's plugin
/// (`scripts/gen_uberon_plugin_fixture.sh`), in a build that writes as ODK 1.7. The names it
/// counts for the ontology alone are not compared: ROBOT counts those of the imports among
/// them.
#[test]
fn a_recipe_measures_what_a_merge_left_of_an_import() {
    let dir = workdir("equivalent-sets-measured");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uberon-plugin");
    for file in ["imports.ofn", "imports-leaf.ofn", "catalog-v001.xml"] {
        std::fs::copy(fixtures.join(file), dir.join(file)).unwrap();
    }
    let makefile = "measured.csv: imports.ofn\n\trobot uberon:merge-equivalent-sets -i $< -s UBERON=10 -s CL=9 \
                    measure --metrics extended -o $@\n";
    let (built, said) = make_as_odk_1_7(&dir, makefile, &["measured.csv"]);
    assert!(built, "{said}");
    let compared = |file: std::path::PathBuf| -> Vec<String> {
        let names = |row: &str| row.starts_with("signature_entity_count,") || row.starts_with("namespace_entity_count,");
        std::fs::read_to_string(file).unwrap().lines().filter(|row| !names(row)).map(str::to_string).collect()
    };
    let expected = compared(fixtures.join("imports.measured.robot.csv"));
    assert!(expected.iter().any(|row| row.starts_with("axiom_count_incl,")));
    assert_eq!(compared(dir.join("measured.csv")), expected);
}

/// The unnamed individuals of an ontology keep their numbers through a command a build runs
/// in a process of its own, and what a later command reads is numbered on from them. So do
/// those of an import, which such a command reads again. As ROBOT 1.9.10 numbers them with
/// UBERON's plugin (`scripts/gen_uberon_plugin_fixture.sh`).
#[test]
fn unnamed_individuals_keep_their_numbers_through_a_recipe() {
    let dir = workdir("unnamed-through-a-recipe");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uberon-plugin");
    for file in ["unnamed.ofn", "unnamed-leaf.owl", "unnamed-more.ofn", "catalog-v001.xml"] {
        std::fs::copy(fixtures.join(file), dir.join(file)).unwrap();
    }
    let makefile = "\
APART = --collapse-import-closure false
SUBSET = robot merge -i $< $(APART) uberon:create-species-subset --taxon NCBITaxon:9606 --reasoner ELK \\
\t--root http://example.org/Root merge --input unnamed-more.ofn
unnamed.out.ofn: unnamed.ofn
\t$(SUBSET) $(APART) convert -o $@
unnamed.merged.out.ofn: unnamed.ofn
\t$(SUBSET) uberon:merge-equivalent-sets -s CL=9 merge --input unnamed-more.ofn convert -o $@
unnamed.opened.out.ofn: unnamed.ofn
\trobot uberon:merge-equivalent-sets -i $< -s CL=9 uberon:create-species-subset --taxon NCBITaxon:9606 \\
\t--reasoner ELK --root http://example.org/Root merge --input unnamed-more.ofn convert -o $@
";
    let names = ["unnamed", "unnamed.merged", "unnamed.opened"];
    let goals = names.map(|name| format!("{name}.out.ofn"));
    let (built, said) = make_from_makefile(&dir, makefile, &goals.each_ref().map(String::as_str));
    assert!(built, "{said}");
    for name in names {
        let expected = std::fs::read_to_string(fixtures.join(format!("{name}.robot.ofn"))).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(format!("{name}.out.ofn"))).unwrap(), expected, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// make's options for how it reports and when it starts a job change nothing of a build,
/// and a line that has one builds what it builds without it. What a recipe starts is told
/// of them in `MAKEFLAGS`. As GNU Make 4.3 has it for each line; the number of jobs, which
/// make states there too, is the run's own to say here.
#[test]
fn a_line_with_an_option_for_how_make_reports_builds_as_without_it() {
    let makefile = "show.txt other.txt:\n\techo \"[$$MAKEFLAGS]\" > $@\n";
    for (line, flags) in [
        ("-s show.txt", "s"),
        ("--silent --no-print-directory show.txt", "s --no-print-directory"),
        ("-w -r show.txt", "rw"),
        ("-R -k show.txt", "krR"),
        ("-kwB show.txt", "Bkw"),
        ("--trace show.txt", " --trace"),
        ("-l 4 show.txt", " -l4"),
        ("-l show.txt", ""),
        ("-l2.5 -s show.txt", "s -l2.5"),
        ("--max-load=3 show.txt", " -l3"),
        ("-Oline show.txt", " -Oline"),
        ("-b -m show.txt", ""),
        ("-d show.txt", "d"),
        ("--debug=b show.txt", " --debug=b"),
        ("--warn-undefined-variables show.txt", " --warn-undefined-variables"),
        ("-k -S show.txt", ""),
        ("-S -k show.txt", "k"),
        ("--what-if=nothing show.txt", ""),
        ("-s X=1 show.txt", "s -- X=1"),
        ("--no-builtin-rules --quiet show.txt", "rs"),
        ("-j show.txt other.txt", ""),
        ("-j 2 show.txt", ""),
    ] {
        let dir = workdir("reporting-options");
        let words: Vec<&str> = line.split_whitespace().collect();
        let (ok, said) = make_from_makefile(&dir, makefile, &words);
        assert!(ok, "`{line}`:\n{said}");
        assert_eq!(std::fs::read_to_string(dir.join("show.txt")).unwrap(), format!("[{flags}]\n"), "`{line}`:\n{said}");
        assert_eq!(dir.join("other.txt").exists(), line.contains("other.txt"), "`{line}`:\n{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    // `-S` undoes the `-k` of the make that started this one.
    let dir = workdir("stop-under-keep-going");
    let makefile = "all: bad.txt good.txt\nbad.txt:\n\ttest -f nowhere\ngood.txt:\n\ttouch $@\n";
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    for (line, goes_on) in [(&["make", "all"][..], true), (&["make", "-S", "all"], false)] {
        let out = std::process::Command::new(BIN).args(line).current_dir(&dir).env("MAKEFLAGS", "k").output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(dir.join("good.txt").exists(), goes_on, "{line:?}");
        let _ = std::fs::remove_file(dir.join("good.txt"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A line that leaves a variable as an `override` above it has it changes nothing, and the
/// command it runs is run all the same, once: from the Makefile and from the plan alone, as
/// GNU Make 4.3 has it.
#[test]
fn a_command_on_a_line_that_an_override_outranks_is_run() {
    for assigns in [":= $(shell echo ran >> log.txt; echo lost)", "!= echo ran >> log.txt; echo lost"] {
        for alone in [false, true] {
            let dir = workdir("command-below-an-override");
            let makefile = format!("override KEPT = kept\nKEPT {assigns}\nout.txt:\n\techo \"$(KEPT)\" > $@\n");
            let (ok, said) = make_from(&dir, &makefile, alone, &["out.txt"]);
            assert!(ok, "`KEPT {assigns}`, alone: {alone}\n{said}");
            let holds = ["out.txt", "log.txt"].map(|file| std::fs::read_to_string(dir.join(file)).unwrap_or_default());
            assert_eq!(holds, ["kept\n", "ran\n"], "`KEPT {assigns}`, alone: {alone}\n{said}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// A line that is a command alone is run for what it does. One whose command prints text
/// would be a line of the build configuration, which GNU Make 4.3 stops at too, and no build
/// goes on with it: from the Makefile and from the plan alone.
#[test]
fn a_line_that_is_a_command_which_prints_text_fails_the_build() {
    for (command, builds) in [("echo ran >> log.txt", true), ("echo ran >> log.txt; echo said", false)] {
        for alone in [false, true] {
            let dir = workdir("line-that-prints");
            let makefile = format!("$(shell {command})\nout.txt:\n\tcp log.txt $@\n");
            let (ok, said) = make_from(&dir, &makefile, alone, &["out.txt"]);
            assert_eq!(ok, builds, "`{command}`, alone: {alone}\n{said}");
            assert_eq!(said.contains("printed `said`"), !builds, "`{command}`, alone: {alone}\n{said}");
            let made = std::fs::read_to_string(dir.join("out.txt")).ok();
            assert_eq!(made.as_deref(), builds.then_some("ran\n"), "`{command}`, alone: {alone}\n{said}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// A command that copies, moves, makes or removes files and is given too few
/// names to do it is run, and fails its target: `cp $(SRCFILE) $@` where
/// `SRCFILE` is empty. As GNU Make 4.3 runs each recipe, from the Makefile and
/// from the plan alone. `rm -f` is the one that takes no name and succeeds.
#[test]
fn a_file_command_given_too_few_names_fails_its_target() {
    for (line, fails) in [
        ("cp $(NONE) $@", true),
        ("mv $(NONE) $@", true),
        ("mkdir -p $(NONE)", true),
        ("touch $(NONE)", true),
        ("rm $(NONE)", true),
        ("rm -f $(NONE)", false),
    ] {
        let dir = workdir("too-few-names");
        let (ok, said) = make_from_makefile(&dir, &format!("NONE =\nout.txt:\n\t{line}\n"), &["out.txt"]);
        assert_eq!(ok, !fails, "`{line}`:\n{said}");
        let (ok, said) = make_from_makefile(&dir, &format!("NONE =\nout.txt:\n\t{line}\n"), &["--plan-only", "--regenerate", "out.txt"]);
        assert!(ok, "`{line}` was not planned:\n{said}");
        std::fs::remove_file(dir.join("Makefile")).unwrap();
        let out = std::process::Command::new(BIN).args(["make", "out.txt"]).current_dir(&dir).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.success(), !fails, "`{line}`, from the plan alone:\n{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A recipe that comes to an `$(error …)` fails its target with what that says, once
/// what the target needs is made and before the first line of the recipe runs. A recipe
/// that calls a function owlmake does not implement fails its own target, by the name of
/// the function, and no other. From the Makefile and from the plan alone.
#[test]
fn a_recipe_that_cannot_be_read_out_fails_its_own_target() {
    let makefile = "need.txt:\n\techo need > $@\n\
                    out.txt: need.txt\n\techo begun > begun.txt\n\
                    \t$(if $(NAME),,$(error NAME is needed to make $@))echo \"$(NAME)\" > $@\n\
                    asks.txt:\n\techo \"$(flavor NAME)\" > $@\n";
    for alone in [false, true] {
        let built = |goals: &[&str]| {
            let dir = workdir("not-read-out");
            if alone {
                let (ok, said) = make_from_makefile(&dir, makefile, &["--plan-only", "--regenerate"]);
                assert!(ok, "{said}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            } else {
                std::fs::write(dir.join("Makefile"), makefile).unwrap();
            }
            let out = std::process::Command::new(BIN).arg("make").args(goals).current_dir(&dir).output().unwrap();
            let there = ["need.txt", "begun.txt", "out.txt", "asks.txt"].map(|file| dir.join(file).exists());
            let text = std::fs::read_to_string(dir.join("out.txt")).unwrap_or_default();
            let _ = std::fs::remove_dir_all(&dir);
            (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned(), there, text)
        };
        let (ok, said, there, _) = built(&["out.txt"]);
        assert!(!ok && said.contains("NAME is needed to make out.txt"), "alone: {alone}\n{said}");
        assert_eq!(there, [true, false, false, false], "alone: {alone}\n{said}");
        let (ok, said, there, text) = built(&["out.txt", "NAME=b"]);
        assert!(ok, "alone: {alone}\n{said}");
        assert_eq!((there, text.as_str()), ([true, true, true, false], "b\n"), "alone: {alone}\n{said}");
        let (ok, said, there, _) = built(&["asks.txt"]);
        assert!(!ok && said.contains("it calls `flavor`"), "alone: {alone}\n{said}");
        assert_eq!(there, [false; 4], "alone: {alone}\n{said}");
    }
}

/// A recipe that opens the files the configuration is read from (`$(MAKEFILE_LIST)`) fails
/// its own target, by name and whatever file has the target's name, and one that prints
/// their names is built. From the Makefile and from the plan alone.
#[test]
fn a_recipe_that_opens_the_makefile_fails_its_own_target() {
    let makefile = "SELF := $(firstword $(MAKEFILE_LIST))\n\
                    out.txt:\n\techo '$(MAKEFILE_LIST) $(SELF).bak' > $@\n\
                    direct:\n\tgrep -c txt $(MAKEFILE_LIST) > $@\n\
                    held:\n\tgrep -c txt $(SELF) > $@\n\
                    sorted:\n\tcat $(sort $(MAKEFILE_LIST)) > $@\n\
                    each:\n\t$(foreach file,$(MAKEFILE_LIST),wc -l < $(file) >> $@;)\n\
                    printed:\n\techo $(shell wc -l < $(SELF)) > $@\n\
                    quoted:\n\techo `wc -l < $(SELF)` > $@\n\
                    there:\n\tcp $(SELF) $@\n\
                    %.stem:\n\tcp $(SELF) $@\n";
    let dir = workdir("opens-the-makefile");
    std::fs::write(dir.join("there"), "there\n").unwrap();
    let (ok, said) = make_from_makefile(&dir, makefile, &["--plan-only", "--regenerate"]);
    assert!(ok, "{said}");
    for alone in [false, true] {
        if alone {
            std::fs::remove_file(dir.join("Makefile")).unwrap();
        }
        let built = |goal: &str| {
            let out = std::process::Command::new(BIN).args(["make", goal]).current_dir(&dir).output().unwrap();
            (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let (ok, said) = built("out.txt");
        assert!(ok, "alone: {alone}\n{said}");
        assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap(), "Makefile Makefile.bak\n", "alone: {alone}");
        std::fs::remove_file(dir.join("out.txt")).unwrap();
        for goal in ["direct", "held", "sorted", "each", "printed", "quoted", "there", "a.stem"] {
            let (ok, said) = built(goal);
            assert!(!ok && said.contains("(`$(MAKEFILE_LIST)`)"), "`{goal}`, alone: {alone}\n{said}");
            assert_eq!(dir.join(goal).exists(), goal == "there", "`{goal}`, alone: {alone}\n{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recipe that copies or moves a file onto itself fails its target and leaves
/// the file as it was; with several sources, every other source is still copied
/// or moved. An `rsync` onto itself finds the file up to date and goes on. As
/// GNU Make 3.81 runs each recipe with `cp` and `mv` of GNU coreutils 9.5.
#[test]
fn a_file_copied_or_moved_onto_itself_is_refused_and_kept() {
    // (recipe line, whether the build succeeds, what it says, a file the line
    // copies or moves besides the refused one)
    let cases: [(&str, bool, &str, Option<&str>); 6] = [
        ("cp a.txt ./a.txt", false, "cp: 'a.txt' and 'a.txt' are the same file", None),
        ("cp a.txt sub/b.txt .", false, "cp: 'a.txt' and './a.txt' are the same file", Some("b.txt")),
        ("cp -r d .", false, "cp: 'd' and './d' are the same file", None),
        ("mv a.txt ./a.txt", false, "mv: 'a.txt' and 'a.txt' are the same file", None),
        ("mv sub/b.txt a.txt .", false, "mv: 'a.txt' and './a.txt' are the same file", Some("b.txt")),
        ("rsync -R a.txt .", true, "", None),
    ];
    for (i, (line, succeeds, says, also)) in cases.into_iter().enumerate() {
        let dir = workdir(&format!("onto-itself-{i}"));
        std::fs::write(dir.join("a.txt"), "hello\n").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/b.txt"), "bee\n").unwrap();
        std::fs::create_dir_all(dir.join("d")).unwrap();
        std::fs::write(dir.join("d/x.txt"), "xx\n").unwrap();
        let makefile = format!("all: out.txt\n\nout.txt: a.txt\n\t{line}\n\tcp a.txt out.txt\n");
        let (ok, err) = make_from_makefile(&dir, &makefile, &[]);
        assert_eq!(ok, succeeds, "`{line}`: the build succeeded: {ok}\n{err}");
        assert!(err.contains(says), "`{line}`: no {says:?} in:\n{err}");
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "hello\n", "`{line}`: a.txt");
        assert_eq!(std::fs::read_to_string(dir.join("d/x.txt")).unwrap(), "xx\n", "`{line}`: d/x.txt");
        assert_eq!(dir.join("out.txt").exists(), succeeds, "`{line}`: out.txt");
        if let Some(also) = also {
            assert_eq!(std::fs::read_to_string(dir.join(also)).unwrap(), "bee\n", "`{line}`: {also}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `robot unmerge` that opens its command subtracts every other ontology it is
/// given from its first input, and one later in the command subtracts every
/// ontology it is given. An ontology to subtract that does not exist fails the
/// target, and nothing is written. As GNU Make 4.3 builds the same rules with
/// ROBOT 1.9.10.
#[test]
fn an_unmerge_keeps_its_first_input_and_subtracts_the_others() {
    let dir = workdir("unmerge-inputs");
    let sub = |class: &str| format!("SubClassOf(<http://example.org/{class}> <http://example.org/A>)");
    let ontology = |name: &str, classes: &[&str]| {
        let axioms: Vec<String> = classes.iter().map(|c| sub(c)).collect();
        format!("Ontology(<http://example.org/{name}>\n{}\n)\n", axioms.join("\n"))
    };
    std::fs::write(dir.join("a.ofn"), ontology("a", &["B", "C", "D"])).unwrap();
    std::fs::write(dir.join("b.ofn"), ontology("b", &["C"])).unwrap();
    std::fs::write(dir.join("c.ofn"), ontology("c", &["D"])).unwrap();
    let makefile = "ab.ofn: a.ofn b.ofn\n\trobot unmerge -i a.ofn -i b.ofn -o $@\n\n\
                    abc.ofn: a.ofn b.ofn c.ofn\n\trobot unmerge -i a.ofn -i b.ofn -i c.ofn -o $@\n\n\
                    chain.ofn: a.ofn b.ofn c.ofn\n\trobot merge -i a.ofn unmerge -i b.ofn -i c.ofn -o $@\n\n\
                    absent.ofn: a.ofn\n\trobot unmerge -i a.ofn -i missing.ofn -o $@\n";
    for (target, kept) in [("ab.ofn", &["B", "D"][..]), ("abc.ofn", &["B"]), ("chain.ofn", &["B"])] {
        let (ok, err) = make_from_makefile(&dir, makefile, &[target]);
        assert!(ok, "{target}: the build failed:\n{err}");
        let written = std::fs::read_to_string(dir.join(target)).unwrap();
        for class in ["B", "C", "D"] {
            assert_eq!(
                written.contains(&sub(class)),
                kept.contains(&class),
                "{target}: whether a.ofn's axiom on {class} is kept, of {kept:?}:\n{written}"
            );
        }
    }
    let (ok, err) = make_from_makefile(&dir, makefile, &["absent.ofn"]);
    assert!(!ok && err.contains("missing.ofn"), "absent.ofn: the build succeeded: {ok}\n{err}");
    assert!(!dir.join("absent.ofn").exists(), "absent.ofn was written");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recipe line opens over what its first command to name an input reads: that
/// command's first `--input`, or its first `--input-iri` where it is given no
/// `--input`. Every other input is merged into it or subtracted from it. The
/// first line of a recipe, a later one, and a command after another on one line
/// all open so, with the Makefile there and from the plan alone. As ROBOT
/// 1.9.10 (ODK v1.6.1) runs the same commands over the same two ontologies.
#[test]
fn a_robot_line_opens_over_its_input_file_before_an_input_iri() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    let dir = workdir("input-order");
    for name in ["input-order-a.ofn", "input-order-b.ofn"] {
        std::fs::copy(fixtures.join(name), dir.join(name)).unwrap();
    }
    std::fs::copy(fixtures.join("input-order-catalog.xml"), dir.join("catalog-v001.xml")).unwrap();
    let iri = "http://example.org/input-order/a.owl";
    let by_catalog = "robot --catalog catalog-v001.xml";
    let commands = [
        ("merge", format!("{by_catalog} merge -I {iri} -i input-order-b.ofn -o $@")),
        ("unmerge", format!("{by_catalog} unmerge -I {iri} --input=input-order-b.ofn -o $@")),
        ("chain", format!("{by_catalog} merge -I {iri} merge -i input-order-b.ofn -o $@")),
    ];
    let before = "robot convert -i input-order-b.ofn -o before.ofn";
    let mut makefile = String::from("all:");
    let mut rules = String::new();
    let mut targets = Vec::new();
    for (name, command) in &commands {
        for (at, recipe) in [
            ("first", format!("\t{command}\n")),
            ("later", format!("\t{before}\n\t{command}\n")),
            ("after", format!("\t{before} && {command}\n")),
            ("tolerated", format!("\t{before} && {command} || true\n")),
        ] {
            let target = format!("{name}-{at}.ofn");
            makefile += &format!(" {target}");
            rules += &format!("\n{target}: input-order-a.ofn input-order-b.ofn\n{recipe}");
            targets.push((target, format!("input-order.{name}.robot.ofn")));
        }
    }
    makefile += &format!("\n{rules}");
    std::fs::write(dir.join("Makefile"), &makefile).unwrap();
    let planned = std::process::Command::new(BIN)
        .args(["make", "--plan-only", "--regenerate"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    let built = std::process::Command::new(BIN).args(["make", "all"]).current_dir(&dir).output().expect("running om");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    for (target, robot) in &targets {
        assert_eq!(
            std::fs::read_to_string(dir.join(target)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{target}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hold what each of `commands` writes to a file of `fixture`'s `robot` folder, run as a
/// command and as the recipe of a build from the plan alone. A command is given with the
/// name of its output and that of the file it is held to; the fixture's other files are
/// where it runs. What `explain` writes is its report, unless the command names a file for
/// that itself. Returns that directory.
fn written_as_robot_writes(fixture: &str, commands: &[(String, String, String)]) -> PathBuf {
    written_following("", "", fixture, commands)
}

/// As [`written_as_robot_writes`], where the ROBOT of ODK 1.6.1 loses something: the commands
/// and the build follow that release.
fn written_as_odk_1_6_1_writes(fixture: &str, commands: &[(String, String, String)]) -> PathBuf {
    let options = "__emulate-robot-version=1.9.10 __emulate-odk-version=1.6.1 ";
    written_following(options, "ODK_VERSION_MAKEFILE = v1.6.1\n", fixture, commands)
}

/// [`written_as_robot_writes`] with `options` ahead of each command, and with `release` at the
/// top of the Makefile.
fn written_following(options: &str, release: &str, fixture: &str, commands: &[(String, String, String)]) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(fixture);
    let dir = workdir(&format!("{fixture}-{}", commands[0].1));
    for file in std::fs::read_dir(&fixtures).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()) {
        std::fs::copy(&file, dir.join(file.file_name().unwrap())).unwrap();
    }
    let same = |by: &str| {
        for (command, wrote, robot) in commands {
            let read = |path: PathBuf| std::fs::read_to_string(path).unwrap_or_default();
            let recorded = std::fs::read_to_string(fixtures.join("robot").join(robot)).unwrap();
            assert_eq!(read(dir.join(by).join(wrote)), recorded, "{by}: {command} -> {wrote}");
        }
    };
    let om = |line: &str| {
        let args: Vec<&str> = line.split(' ').collect();
        let out = std::process::Command::new(BIN).args(args).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "om {line}: {}", String::from_utf8_lossy(&out.stderr));
    };
    let writing = |command: &str| match command.contains("explain ") && !command.contains("--explanation ") {
        true => format!("{command} --explanation"),
        false => format!("{command} -o"),
    };
    std::fs::create_dir_all(dir.join("command")).unwrap();
    for (command, wrote, _) in commands {
        om(&format!("{options}{} command/{wrote}", writing(command)));
    }
    same("command");

    let targets: Vec<String> = commands.iter().map(|(_, wrote, _)| format!("build/{wrote}")).collect();
    let mut makefile = format!("{release}all: {}\n", targets.join(" "));
    for ((command, _, _), target) in commands.iter().zip(&targets) {
        makefile += &format!("\n{target}:\n\tmkdir -p build && robot {} $@\n", writing(command));
    }
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    om("make --plan-only --regenerate");
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    om("make all");
    same("build");
    dir
}

/// `repair` finds in the imports which terms are deprecated and what replaces them. The
/// ontology states each axiom it repairs itself, and each axiom it merges, whatever an
/// import states. As ROBOT 1.9.11 writes them
/// (`scripts/gen_repair_with_imports_fixture.sh`).
#[test]
fn a_repaired_axiom_is_the_ontologys_own_beside_an_import_that_states_it() {
    let both = "repair -i edit.ofn --invalid-references true --merge-axiom-annotations true";
    let commands = [
        ("repair -i edit.ofn", "references.ofn"),
        ("repair -i edit.ofn", "references.ttl"),
        ("repair -i edit.ofn --merge-axiom-annotations true", "annotations.ofn"),
        (both, "both.ofn"),
        (&format!("{both} remove --select imports"), "without-imports.ofn"),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("repair-with-imports", &commands));
}

/// `query --update` writes the ontology in the format `--format` names, whatever its file is
/// called, and the command after it writes in the format of its own file. As ROBOT 1.9.10
/// writes them (`scripts/gen_updated_ontologies_fixture.sh`).
#[test]
fn an_updated_ontology_is_written_in_the_format_the_query_names() {
    let update = "query -i edit.ofn --update namespace.ru";
    let commands = [
        (&format!("{update} --format ofn"), "functional.tmp"),
        (&format!("{update} -f ttl"), "turtle.owl"),
        (&format!("{update} --format obo"), "tagged.txt"),
        (
            &format!("{update} --format ofn -o part-way.tmp annotate --ontology-iri http://purl.obolibrary.org/obo/y.owl"),
            "goes-on.owl",
        ),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_odk_1_6_1_writes("updated-ontologies", &commands));
}

/// `explain` names every ontology that states an axiom: the examined one, where a `reason`
/// before it asserted what an import states as well, and each import that does. After
/// `reason --create-new-ontology true` the ontology has no import, so none is named; its
/// classes are still unsatisfiable by what the imports stated, but the roots among them are
/// looked for in the ontology alone, as every class is under `emr`. Whatever command follows
/// such a `reason` has what the imports stated, with what a command before added to them;
/// the ontology `explain` writes, and that of its explanations, hold nothing of it but the
/// classes they name. An entity is named by the label a document read gave it, in a report
/// and in a comment, though the ontology does not state it. As ROBOT 1.9.11 writes the
/// reports (`scripts/gen_explained_by_imports_fixture.sh`).
#[test]
fn explain_names_every_ontology_that_states_an_axiom() {
    let reasoned = "reason -i edit.ofn --reasoner structural";
    let unsatisfiable = "--mode unsatisfiability --unsatisfiable";
    let mut commands = vec![(format!("explain -i edit.ofn --reasoner hermit {unsatisfiable} all"), "read.md".to_string())];
    let new = format!("{reasoned} --create-new-ontology true");
    for reasoner in ["hermit", "elk"] {
        let explain = |classes: &str| format!("explain --reasoner {reasoner} {unsatisfiable} {classes}");
        commands.push((format!("{reasoned} {}", explain("root")), format!("{reasoner}-root.md")));
        commands.push((format!("{reasoned} {}", explain("all")), format!("{reasoner}-all.md")));
        commands.push((format!("{new} {}", explain("root")), format!("{reasoner}-new-root.md")));
        commands.push((format!("{new} {}", explain("all")), format!("{reasoner}-new-all.md")));
    }
    let explain = |reasoner: &str| format!("explain --reasoner {reasoner} {unsatisfiable} all");
    commands.push((format!("{new} {}", explain("emr")), "emr-new-all.md".to_string()));
    let materialized = "materialize -i whole.ofn --reasoner elk reason --reasoner structural";
    let materialized = format!("{materialized} --create-new-ontology true {}", explain("hermit"));
    commands.push((materialized, "materialized-new-all.md".to_string()));
    let explained = format!("{new} {} --explanation given.md", explain("hermit"));
    commands.push((explained.clone(), "given.ofn".to_string()));
    let explanations = format!("{explained} annotate --ontology-iri http://example.org/explanations.owl");
    commands.push((explanations, "explanations.ofn".to_string()));
    let unlabelled = format!("merge -i edit.ofn remove --axioms annotation {}", explain("hermit"));
    commands.push((unlabelled, "unlabelled.md".to_string()));
    let commands: Vec<_> = commands.into_iter().map(|(command, name)| (command, name.clone(), name)).collect();
    let dir = written_as_robot_writes("explained-by-imports", &commands);

    let robot = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/explained-by-imports/robot");
    let om = |args: Vec<&str>| std::process::Command::new(BIN).args(args).current_dir(&dir).output().unwrap();
    let axiom = ["--axiom", "A SubClassOf D", "--explanation", "axiom.md"];
    for (command, name) in [
        ("explain -i edit.ofn --reasoner hermit".to_string(), "read-entailed.md"),
        (format!("{reasoned} explain --reasoner hermit"), "hermit-entailed.md"),
        (format!("{reasoned} explain --reasoner elk"), "elk-entailed.md"),
    ] {
        let out = om(command.split(' ').chain(axiom).collect());
        assert!(out.status.success(), "{command}: {}", String::from_utf8_lossy(&out.stderr));
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
        assert_eq!(read(dir.join("axiom.md")), read(robot.join(name)), "{command}");
    }
    // The ontology is not in the profile, which fails the command.
    let validate = format!("{new} validate-profile --profile EL -o");
    let recipe = format!("profile.txt:\n\trobot {validate} $@ || true\n");
    let violations = std::fs::read_to_string(robot.join("profile.txt")).unwrap();
    assert!(!om(validate.split(' ').chain(["profile.txt"]).collect()).status.success());
    assert_eq!(std::fs::read_to_string(dir.join("profile.txt")).unwrap(), violations, "{validate}");
    std::fs::remove_file(dir.join("owlmake.yaml")).unwrap();
    std::fs::remove_file(dir.join("profile.txt")).unwrap();
    let (made, said) = make_from(&dir, &recipe, true, &["profile.txt"]);
    assert!(made, "{said}");
    assert_eq!(std::fs::read_to_string(dir.join("profile.txt")).unwrap(), violations, "build: {validate}");
    // Nothing is asserted here, so the new ontology names no class.
    let command = format!("{reasoned} --axiom-generators EquivalentClass --create-new-ontology true explain --reasoner hermit");
    let out = om(command.split(' ').chain(axiom).collect());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && error.contains("could not resolve class 'A'"), "{command}: {error}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `reason --axiom-generators PropertyAssertion` asserts what the named reasoner infers of
/// properties. `elk` and `emr` infer nothing of them, so nothing is asserted. The
/// structural reasoner gives the relations the ontology and its imports state, and gives
/// the values they state to each data property below the one stated. As ROBOT 1.9.11
/// writes them (`scripts/gen_property_assertions_fixture.sh`).
#[test]
fn a_reasoner_asserts_the_property_assertions_it_infers() {
    let mut commands = Vec::new();
    let mut reason = |input: &str, reasoner: &str, name: &str, options: &str| {
        let command = format!("reason -i {input} --reasoner {reasoner} --axiom-generators PropertyAssertion{options}");
        commands.push((command, format!("{name}.ofn"), format!("{name}.ofn")));
    };
    for reasoner in ["elk", "emr", "structural"] {
        reason("values.ofn", reasoner, reasoner, "");
        reason("values.ofn", reasoner, &format!("{reasoner}-new"), " --create-new-ontology true");
    }
    reason("edit.ofn", "elk", "elk-imports", "");
    reason("values.ofn", "elk", "elk-annotated", " --annotate-inferred-axioms true");
    reason("edit.ofn", "structural", "structural-imports", "");
    reason("edit.ofn", "structural", "structural-unstated", " --exclude-duplicate-axioms true");
    let _ = std::fs::remove_dir_all(written_as_robot_writes("property-assertions", &commands));
}

/// `hermit` gives an individual the values that it, or an individual that is the same, is
/// stated to have of a data property or of one below it, and none for an equivalent
/// property. A literal of a datatype it does not support is one of
/// `internal:anonymous-constants`. `jfact` gives no value. As ROBOT 1.9.11 writes them
/// (`scripts/gen_data_values_fixture.sh`).
#[test]
fn hermit_asserts_the_inferred_values_of_data_properties() {
    let mut commands = Vec::new();
    for (name, options) in [
        ("hermit", ""),
        ("hermit-new", " --create-new-ontology true"),
        ("hermit-unstated", " --exclude-duplicate-axioms true"),
        ("jfact", ""),
    ] {
        let reasoner = name.split('-').next().unwrap();
        let command = format!("reason -i edit.ofn --reasoner {reasoner} --axiom-generators PropertyAssertion{options}");
        commands.push((command, format!("{name}.ofn"), format!("{name}.ofn")));
    }
    let _ = std::fs::remove_dir_all(written_as_robot_writes("data-values", &commands));
}

/// Of explanations that are equally short, `explain` gives the one ROBOT 1.9.11 most often
/// gives, and `reason` with `elk` names eleven unsatisfiable classes in its order
/// (`scripts/gen_equal_explanations_fixture.sh`).
#[test]
fn explain_gives_the_usual_one_of_equally_short_explanations() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/equal-explanations");
    let recorded = |name: &str| std::fs::read_to_string(fixtures.join("robot").join(name)).unwrap();
    let dir = workdir("equal-explanations");
    let om = |args: &[&str]| {
        let out = std::process::Command::new(BIN).args(args).current_dir(&fixtures).output().unwrap();
        String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned()
    };
    for (name, sub, sup) in [("two", "C0", "C2"), ("routes", "S", "T")] {
        let axiom = format!("http://example.org/{sub} SubClassOf http://example.org/{sup}");
        let (input, wrote) = (format!("{name}.ofn"), dir.join(format!("{name}.md")));
        let said = om(&[
            "explain", "-i", &input, "--reasoner", "ELK", "--axiom", &axiom, "--explanation", wrote.to_str().unwrap(),
        ]);
        assert_eq!(std::fs::read_to_string(&wrote).expect(&said), recorded(&format!("{name}.md")), "{name}");
    }
    let output = dir.join("reasoned.ofn");
    let said = om(&["reason", "-i", "unsatisfiable.ofn", "--reasoner", "ELK", "-o", output.to_str().unwrap()]);
    let named: String =
        said.lines().filter_map(|l| l.split_once("    unsatisfiable: ")).map(|(_, c)| format!("{c}\n")).collect();
    assert_eq!(named, recorded("unsatisfiable.txt"), "{said}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The structural reasoner has a class told equal to `owl:Thing` or to `owl:Nothing` in
/// its node. `reduce` keeps an axiom the hierarchy does not lead to, MIREOT extraction
/// declares `owl:Thing` where a class equal to it brings it, and `materialize` refuses an
/// ontology with a class equal to `owl:Nothing` unless it has an object property to
/// materialize. As ROBOT 1.9.11 writes them (`scripts/gen_equal_to_the_ends_fixture.sh`).
#[test]
fn the_structural_reasoner_has_the_classes_equal_to_thing_and_nothing() {
    let mireot = |from: &str, terms: &[&str]| {
        let terms: String = terms.iter().map(|t| format!(" --lower-term {t}")).collect();
        format!("extract -i {from} --method MIREOT{terms}")
    };
    let (thing, nothing) = ("http://www.w3.org/2002/07/owl#Thing", "http://www.w3.org/2002/07/owl#Nothing");
    let commands = [
        ("reduce -i top.ofn --reasoner structural".to_string(), "top-reduced.ofn"),
        (mireot("top.ofn", &["http://example.org/P"]), "top-lower.ofn"),
        (mireot("top.ofn", &[thing]), "top-thing.ofn"),
        (mireot("top.ofn", &["http://example.org/R", thing]), "top-both.ofn"),
        (mireot("bottom.ofn", &["http://example.org/P"]), "bottom-lower.ofn"),
        (mireot("bottom.ofn", &[nothing]), "bottom-nothing.ofn"),
        ("materialize -i restricted.ofn --reasoner structural".to_string(), "restricted.ofn"),
    ];
    let commands = commands.map(|(command, name)| (command, name.to_string(), name.to_string()));
    let dir = written_as_robot_writes("equal-to-the-ends", &commands);
    for (command, refusal) in [
        ("materialize -i bottom.ofn --reasoner structural".to_string(), "unsatisfiable: http://example.org/X"),
        (mireot("below-nothing.ofn", &["http://example.org/X"]), "so its ancestors never end"),
    ] {
        let args = format!("{command} -o refused.ofn");
        let out = std::process::Command::new(BIN).args(args.split(' ')).current_dir(&dir).output().unwrap();
        let said = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        assert!(!out.status.success() && said.contains(refusal), "{command}: {said}");
        assert!(!dir.join("refused.ofn").exists(), "{command}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Why a class that has no members is below another is why it has none, and why every
/// class is below one that `owl:Thing` is below is why `owl:Thing` is. As ROBOT 1.9.11
/// writes them (`scripts/gen_reasoner_readings_fixture.sh`).
#[test]
fn explain_gives_the_reason_a_class_has_no_members() {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reasoner-readings");
    let dir = workdir("reasons-for-no-members");
    for name in ["unsatisfiable", "disjoint", "above-thing"] {
        for reasoner in ["elk", "emr", "whelk"] {
            let report = dir.join(format!("{name}.{reasoner}.md"));
            let out = std::process::Command::new(BIN)
                .args(["explain", "--reasoner", reasoner, "--axiom"])
                .arg("http://example.org/C SubClassOf http://example.org/D")
                .arg("-i")
                .arg(files.join(format!("{name}.ofn")))
                .arg("--explanation")
                .arg(&report)
                .output()
                .unwrap();
            assert!(out.status.success(), "{name}, {reasoner}: {}", String::from_utf8_lossy(&out.stderr));
            let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
            let robot = files.join("robot").join(report.file_name().unwrap());
            assert_eq!(read(report), read(robot), "{name}, {reasoner}");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// `materialize` leaves out a term that names no IRI, and says which. With no term left it
/// materializes every object property, and with one that is no property of the ontology
/// none. As ROBOT 1.9.11 writes them (`scripts/gen_reasoner_readings_fixture.sh`).
#[test]
fn materialize_leaves_out_a_term_it_cannot_read() {
    let commands = [
        ("--term nope:x", "unread-term.ofn"),
        ("--term-file unread-terms.txt", "unread-terms.ofn"),
        ("--term nope:x --term http://example.org/r", "read-term.ofn"),
        ("--term nope:x --term http://example.org/other", "other-term.ofn"),
    ];
    let commands = commands
        .map(|(terms, name)| (format!("materialize -i properties.ofn --reasoner elk {terms}"), name.to_string(), name.to_string()));
    let dir = written_as_robot_writes("reasoner-readings", &commands);
    let args = format!("{} -o out.ofn", commands[0].0);
    let out = std::process::Command::new(BIN).args(args.split(' ')).current_dir(&dir).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("term `nope:x` is left out"), "{said}");
    let _ = std::fs::remove_dir_all(dir);
}

/// jfact takes `owl:topDataProperty` in every axiom but a disjointness: every individual
/// has a value of it and none has all its values in one range. It reads past a key, and it
/// refuses an ontology that states a number too large for its datatype, naming the number.
/// As ROBOT 1.9.11 writes and refuses them (`scripts/gen_reasoner_readings_fixture.sh`).
#[test]
fn jfact_reads_the_top_data_property_keys_and_numbers_in_its_own_way() {
    let dir = workdir("jfact-readings");
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reasoner-readings");
    let reason = |input: &Path, reasoner: &str| {
        let output = dir.join("out.ofn");
        let _ = std::fs::remove_file(&output);
        let out = std::process::Command::new(BIN)
            .args(["reason", "--reasoner", reasoner, "--include-indirect", "true"])
            .args(["--equivalent-classes-allowed", "all"])
            .args(["--axiom-generators", "SubClass EquivalentClass ClassAssertion PropertyAssertion"])
            .arg("-i")
            .arg(input)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        std::fs::read_to_string(output).map_err(|_| said)
    };
    for name in ["top-data.ofn", "numbers.ofn"] {
        let robot = std::fs::read_to_string(files.join("robot").join(name)).unwrap();
        assert_eq!(reason(&files.join(name), "jfact").unwrap(), robot, "{name}");
    }
    let refused = reason(&files.join("top-data.ofn"), "hermit").unwrap_err();
    assert!(refused.contains("owl:topDataProperty is only allowed to occur"), "{refused}");

    let inconsistent = "ontology is inconsistent";
    let below = "SubDataPropertyOf(owl:topDataProperty :g) SubDataPropertyOf(:g :h)";
    for (axioms, refusal) in [
        ("FunctionalDataProperty(owl:topDataProperty)".to_string(), inconsistent),
        ("NegativeDataPropertyAssertion(owl:topDataProperty :a \"1\")".to_string(), inconsistent),
        (format!("{below} FunctionalDataProperty(:h)"), inconsistent),
        (format!("{below} NegativeDataPropertyAssertion(:h :a \"1\")"), inconsistent),
        (format!("{below} SubDataPropertyOf(:h owl:bottomDataProperty)"), inconsistent),
        ("EquivalentDataProperties(owl:topDataProperty :g) FunctionalDataProperty(:g)".to_string(), inconsistent),
        ("SubClassOf(:C DataExactCardinality(0 owl:topDataProperty))".to_string(), "ontology is incoherent"),
        ("DisjointDataProperties(:g owl:topDataProperty)".to_string(), "owl:topDataProperty is only allowed to occur"),
        ("DataPropertyAssertion(:g :a \"70000\"^^xsd:short)".to_string(), "\"70000\" is no value of datatype"),
        ("SubClassOf(:C DataHasValue(:g \"-1\"^^xsd:unsignedInt))".to_string(), "\"-1\" is no value of datatype"),
        ("DataPropertyRange(:g DataOneOf(\"0\"^^xsd:positiveInteger))".to_string(), "\"0\" is no value of datatype"),
    ] {
        let input = dir.join("in.ofn");
        let prefixes = "Prefix(:=<http://example.org/>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
                        Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n";
        std::fs::write(&input, format!("{prefixes}Ontology(<http://example.org/t.owl>\n{axioms}\n)\n")).unwrap();
        let said = reason(&input, "jfact").expect_err(&axioms);
        assert!(said.contains(refusal), "{axioms}: {said}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// `diff` compares what the ontology handed to it states itself, not what its imports
/// do. After `reason --create-new-ontology true`, which takes its imports out, `measure`
/// still counts what they state, but for the metrics of logical axioms alone. As ROBOT
/// 1.9.11 writes them (`scripts/gen_former_imports_fixture.sh`).
#[test]
fn a_command_is_handed_an_ontology_with_the_imports_robot_gives_it() {
    let reasoned = "reason -i edit.ofn --reasoner ELK";
    let new = format!("{reasoned} --create-new-ontology true");
    let commands = [
        (format!("{new} diff --right edit.ofn"), "new.txt"),
        (format!("{new} diff --right edit.ofn --labels true"), "new-labels.txt"),
        (format!("{reasoned} diff --right edit.ofn"), "reasoned.txt"),
        ("merge -i edit.ofn --collapse-import-closure false diff --right edit.ofn".to_string(), "merged.txt"),
        (format!("{new} measure --metrics all"), "new.tsv"),
        (format!("{reasoned} measure --metrics all"), "reasoned.tsv"),
    ];
    let commands = commands.map(|(command, name)| (command, name.to_string(), name.to_string()));
    let dir = written_as_robot_writes("former-imports", &commands);
    let _ = std::fs::remove_dir_all(dir);
}

/// An ontology `reason` or `materialize` asserts nothing in is written as it was read, with
/// a declaration of each entity only an import names. One the command changes is written
/// without them, and so is one that `elk` or `whelk` probes an object property of. A
/// class is asserted below no class equivalent to it. As ROBOT 1.9.11 writes them
/// (`scripts/gen_declared_by_reason_fixture.sh`).
#[test]
fn reason_leaves_an_ontology_it_asserts_nothing_in_as_it_was_read() {
    let equivalent = "--axiom-generators EquivalentClass";
    let unstated = "--exclude-duplicate-axioms true";
    let mut commands = vec![
        (format!("reason -i edit.ofn {unstated}"), "unstated.ofn".to_string()),
        ("reason -i edit.ofn".into(), "asserted.ofn".into()),
        (
            format!("reason -i edit.ofn {equivalent} annotate --version-iri http://example.org/v1"),
            "annotated.ofn".into(),
        ),
        (
            "materialize -i edit-related.ofn --reasoner whelk --term http://example.org/none".into(),
            "materialized.ofn".into(),
        ),
        (format!("reason -i mutual.ofn --reasoner hermit {unstated}"), "mutual.ofn".into()),
        (
            "reason -i mutual.ofn --reasoner hermit --annotate-inferred-axioms true".into(),
            "mutual-annotated.ofn".into(),
        ),
    ];
    for reasoner in ["elk", "emr", "whelk", "hermit"] {
        commands.push((format!("reason -i edit.ofn --reasoner {reasoner} {equivalent}"), format!("{reasoner}.ofn")));
        commands.push((
            format!("reason -i edit-related.ofn --reasoner {reasoner} {equivalent}"),
            format!("{reasoner}-related.ofn"),
        ));
    }
    let commands: Vec<_> = commands.into_iter().map(|(command, name)| (command, name.clone(), name)).collect();
    let dir = written_as_robot_writes("declared-by-reason", &commands);

    // An ontology with no IRI is given one for as long as its expressions are
    // materialized, so it is changed.
    for (command, declared) in [
        (format!("reason --reasoner elk {equivalent}"), true),
        (format!("reason --reasoner emr {equivalent}"), false),
        ("materialize".to_string(), false),
    ] {
        let line = format!("{command} -i anonymous.ofn -o anonymous-out.ofn");
        let out = std::process::Command::new(BIN).args(line.split(' ')).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "om {line}: {}", String::from_utf8_lossy(&out.stderr));
        let written = std::fs::read_to_string(dir.join("anonymous-out.ofn")).unwrap();
        assert_eq!(written.contains("Declaration(NamedIndividual(<http://example.org/lone>))"), declared, "{line}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The structural reasoner infers from what it is told, and is told what `reason` asserts:
/// with `--include-indirect` the superclasses further up stay. Of an ontology that
/// `--create-new-ontology` made over imports, the imports tell which classes are
/// equivalent and which are below `owl:Thing`, and the ontology alone what else a class is
/// below. As ROBOT 1.9.11 writes them (`scripts/gen_structural_hierarchy_fixture.sh`).
#[test]
fn the_structural_reasoner_infers_from_what_it_is_told() {
    let structural = "reason --reasoner structural";
    let indirect = "--include-indirect true";
    let new = "--create-new-ontology true";
    let term = "--term http://example.org";
    let only = "--trim false --axioms subclass --preserve-structure false";
    let commands = [
        (format!("{structural} -i chain.ofn {indirect}"), "chain-indirect.ofn"),
        (format!("{structural} -i cycles.ofn {new}"), "cycles.ofn"),
        (format!("{structural} -i edit.ofn {indirect}"), "edit-indirect.ofn"),
        (format!("reason -i edit.ofn {new} --exclude-owl-thing true remove {term}/D {structural}"), "untold-class.ofn"),
        (
            format!("reason -i edit.ofn {new} remove {term}/X {term}/Y {term}/E {only} {structural}"),
            "untold-cycle.ofn",
        ),
        (
            format!("reason -i edit.ofn {new} remove {term}/N {term}/N2 {term}/E {only} {structural} {indirect}"),
            "untold-parts.ofn",
        ),
    ];
    let commands = commands.map(|(command, name)| (command, name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("structural-hierarchy", &commands));
}

/// An imported document imports what its import statements name, in whatever syntax it is
/// and however the statement spells the address, and nothing that a comment or a quoted
/// text of it holds. As ROBOT 1.9.11 writes them
/// (`scripts/gen_imports_in_comments_fixture.sh`).
#[test]
fn a_comment_in_an_imported_document_names_no_import() {
    let commands = ["owl", "ofn", "ttl", "owx", "omn", "obo"].map(|syntax| {
        let name = format!("{syntax}.ofn");
        (format!("--catalog catalog-{syntax}.xml merge -i edit.ofn reason"), name.clone(), name)
    });
    let _ = std::fs::remove_dir_all(written_as_robot_writes("imports-in-comments", &commands));
}

/// What a merge writes has the identity of its first input and the prefixes that one
/// declares, and none of the others'. An empty file, whatever its name, is an ontology
/// with neither, first or on its own, and only an empty JSON file is refused. As ROBOT
/// 1.9.10 writes them (`scripts/gen_merge_first_input_fixture.sh`).
#[test]
fn a_merge_is_written_as_its_first_input() {
    let mut merges: Vec<(String, String, String)> = Vec::new();
    for first in ["empty.ttl", "bare.ofn"] {
        for format in ["ttl", "ofn", "owl", "obo", "owx"] {
            let file = format!("{first}.{format}");
            merges.push((format!("merge -i {first} -i second.ttl"), file.clone(), file));
        }
    }
    for first in ["stamp", "blank.ofn"] {
        let merge = format!("merge -i {first} -i second.ttl");
        merges.push((merge, format!("{first}.ttl"), "empty.ttl.ttl".to_string()));
    }
    merges.push(("merge -i empty.ttl -i stamp".into(), "nothing.ttl".into(), "nothing.ttl".into()));
    let dir = written_as_odk_1_6_1_writes("merge-first-input", &merges);
    let refused = ["merge", "-i", "empty.json", "-i", "second.ttl", "-o", "none.ttl"];
    let out = std::process::Command::new(BIN).args(refused).current_dir(&dir).output().unwrap();
    assert!(!out.status.success() && !dir.join("none.ttl").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The strings of a merge keep the datatype their own document gives them, which their
/// order goes by, whichever input is the Turtle one, and so do those of an import. An
/// axiom both inputs state is there once under either typing, wherever its strings
/// stand, and `unmerge` takes it out again. As ROBOT 1.9.10 writes them
/// (`scripts/gen_strings_fixture.sh`).
#[test]
fn a_merge_keeps_the_datatype_of_each_inputs_strings() {
    let case = |command: &str, name: &str| (command.to_string(), name.to_string(), name.to_string());
    let mut commands = vec![
        case("merge -i a.ofn -i c.ttl unmerge -i c.ttl", "unmerged.ofn"),
        case("merge -i a.ofn -i c.ttl --annotate-derived-from true", "derived.ofn"),
    ];
    for format in ["ttl", "ofn", "owl", "omn"] {
        commands.push(case("merge -i a.ofn -i c.ttl", &format!("typed-second.{format}")));
        commands.push(case("merge -i a.ttl -i c.ofn", &format!("typed-first.{format}")));
    }
    for format in ["ttl", "ofn"] {
        commands.push(case("reason -i root.ofn", &format!("typed-import.{format}")));
    }
    let _ = std::fs::remove_dir_all(written_as_robot_writes("strings", &commands));
}

/// An axiom is two, one in each typing of its strings, where the typing puts its
/// annotations, or the members of an expression, in another order: a merge holds both
/// and `unmerge` leaves the one it is not given. Where the order is the same it is one.
/// A new ontology made of axioms of a Turtle document has strings of the datatype they
/// have there. As ROBOT 1.9.10 writes them (`scripts/gen_strings_fixture.sh`).
#[test]
fn an_ontologys_strings_are_told_apart_by_their_datatype() {
    let commands = [
        ("merge -i twice.ofn -i twice.ttl", "twice-merged.ofn"),
        ("unmerge -i twice.ofn -i twice.ttl", "twice-plain-left.ofn"),
        ("unmerge -i twice.ttl -i twice.ofn", "twice-typed-left.ofn"),
        ("filter -i notes.ttl --axioms annotation", "filtered.ofn"),
        ("filter -i notes.ttl --term http://example.org/B --trim false", "filtered-term.ttl"),
        ("extract -i notes.ttl --method subset --term http://example.org/B", "subset.ofn"),
        (
            "extract -i notes.ttl --method MIREOT --lower-term http://example.org/C --upper-term http://example.org/A",
            "mireot.ofn",
        ),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("strings", &commands));
}

/// Axioms that differ only in the order they state the members of a set in are one: a
/// document that states both, a merge and an imports closure hold it once, `unmerge`
/// takes it out by either, `diff` finds no difference and `measure` counts one. The
/// operands of an expression inside an axiom are such a set, and so are the atoms of a
/// rule, which are written in the order of the copy that is held: the first a document
/// states, or the first of the closure's ontologies by their IRIs, but that of the
/// ontology a command is given first before any other. As ROBOT 1.9.11 writes them
/// (`scripts/gen_set_order_fixture.sh`).
#[test]
fn axioms_that_differ_in_the_order_of_a_set_are_one() {
    let commands = [
        ("merge -i left.ofn -i right.ofn", "merged.ofn"),
        ("merge -i left.ofn -i right.ofn", "merged.owl"),
        ("merge -i right.ofn -i left.ofn", "merged-right.ofn"),
        ("merge -i left.ofn -i right.ofn measure --metrics extended", "merged.tsv"),
        ("convert -i twice.ofn", "twice.ofn"),
        ("convert -i twice.ofn", "twice.owl"),
        ("measure -i twice.ofn --metrics extended", "twice.tsv"),
        ("unmerge -i left.ofn -i right.ofn", "left-only.ofn"),
        ("unmerge -i right.ofn -i left.ofn", "right-only.ofn"),
        ("diff --left left.ofn --right right.ofn", "diff.txt"),
        ("merge -i edit.ofn", "closure.ofn"),
        ("merge -i twice.ofn -i edit.ofn", "closure-second.ofn"),
        ("merge -i edit.ofn -i twice.ofn --collapse-import-closure false", "closure-kept.ofn"),
        ("extract -i edit.ofn --method STAR --term http://example.org/A", "module.ofn"),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("set-order", &commands));
}

/// `odk:normalize` makes the normalizations its options ask for and no other: with
/// `--add-source true` alone, as the ODK's import modules and the ChEBI slim open, it
/// declares no subset and no synonym type. `--all` is every one but `--add-source`, less
/// what a switch beside it turns off. What an import states is neither declared nor merged.
/// As ROBOT 1.9.10 and the plugin of `odkfull:v1.6.1` write them
/// (`scripts/gen_normalize_fixture.sh`).
#[test]
fn normalize_makes_the_normalizations_it_is_asked_for() {
    let lines = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/normalize/lines.txt");
    let lines = std::fs::read_to_string(lines).unwrap();
    let commands: Vec<(String, String, String)> = lines
        .lines()
        .map(|line| {
            let (name, command) = line.split_once('\t').unwrap();
            (command.to_string(), format!("{name}.ofn"), format!("{name}.ofn"))
        })
        .collect();
    assert_eq!(commands.len(), 13);
    let dir = written_as_robot_writes("normalize", &commands);
    let plan = std::fs::read_to_string(dir.join("owlmake.yaml")).unwrap();
    for step in [
        "- {op: normalize, add_source: true}",
        "- {op: normalize, merge_axioms: true, synonym_decls: true}",
    ] {
        assert!(plan.contains(step), "the plan does not say `{step}`:\n{plan}");
    }
    for (options, said) in [
        ("--subset-decls yes", "arg for subset-decls must be true or false"),
        ("--subset-decls true --base-iri foo", "INVALID IRI ERROR base-iri \"foo\" is not a valid CURIE or IRI"),
    ] {
        let args = format!("odk:normalize -i edit.ofn {options} -o refused.ofn");
        let out = std::process::Command::new(BIN).args(args.split(' ')).current_dir(&dir).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && stderr.contains(said), "{options}: {stderr}");
        assert!(!dir.join("refused.ofn").exists(), "{options}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An ontology that is subtracted takes out what it imports states too, at any depth, and
/// whether it is named by its file or its IRI. The imports of the ontology it is taken
/// from stay. As ROBOT 1.9.11 writes them (`scripts/gen_unmerge_imports_fixture.sh`).
#[test]
fn an_unmerge_subtracts_what_an_ontology_imports() {
    let commands = [
        ("unmerge -i base.ofn -i part.ofn", "nested.ofn"),
        ("unmerge -i base.ofn -i deep.ofn -i part.ofn", "both.ofn"),
        ("unmerge -i base.ofn -i back.ofn", "back.ofn"),
        ("unmerge -i base.ofn --catalog catalog-v001.xml -I http://example.org/part.owl", "iri.ofn"),
        ("merge -i base.ofn --collapse-import-closure false unmerge -i part.ofn", "chain.ofn"),
        ("unmerge -i base.ofn -i part.ofn merge", "after.ofn"),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("unmerge-imports", &commands));
}

/// Each ontology an import closure holds is materialized before the one that imports it, as
/// an ontology of its own, and what it comes to state is the import's: the ontology that
/// imports it does not state it again, and a later command of the chain finds it there. As
/// ROBOT 1.9.11 writes them (`scripts/gen_materialize_imports_fixture.sh`).
#[test]
fn a_materialization_leaves_an_import_what_it_entails() {
    let commands = [
        ("materialize -i edit.ofn", "all.ofn"),
        ("materialize -i edit.ofn --term http://example.org/r", "one.ofn"),
        ("materialize -i edit.ofn --reasoner hermit", "hermit.ofn"),
        ("materialize -i ring.ofn", "ring.ofn"),
        ("materialize -i edit.ofn materialize", "twice.ofn"),
        ("materialize -i edit.ofn reduce", "reduced.ofn"),
        ("materialize -i edit.ofn merge", "merged.owl"),
        ("materialize -i edit.ofn merge --annotate-defined-by true", "merged-defined-by.ofn"),
        ("materialize -i edit.ofn measure", "measured.tsv"),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("materialize-imports", &commands));
    let new = "materialize -i edit.ofn --create-new-ontology true".to_string();
    let commands = [(new, "new.ofn".to_string(), "new.ofn".to_string())];
    let _ = std::fs::remove_dir_all(written_as_odk_1_6_1_writes("materialize-imports", &commands));
}

/// What an import names in the annotations of itself is of its signature, though none of
/// its axioms names it: the ontology that has the import states no type for it, and in
/// functional syntax declares it where no ontology does. As ROBOT 1.9.11 writes them
/// (`scripts/gen_undeclared_in_imports_fixture.sh`).
#[test]
fn an_import_has_the_entities_its_own_annotations_name() {
    let commands = [
        ("convert -i edit.ofn", "kept.owl", "kept.owl"),
        ("convert -i edit.ofn", "kept.ttl", "kept.ttl"),
        ("convert -i edit.ofn", "kept.ofn", "kept.ofn"),
        ("reason -i edit.ofn", "reasoned.owl", "reasoned.owl"),
        ("query -i edit.ofn --update insert.ru", "updated.owl", "updated.owl"),
        ("convert -i edit.ofn -o part-way.owl convert", "after.ofn", "kept.ofn"),
    ];
    let commands = commands.map(|(command, wrote, robot)| (command.to_string(), wrote.to_string(), robot.to_string()));
    let dir = written_as_robot_writes("undeclared-in-imports", &commands);
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/undeclared-in-imports/robot/kept.owl");
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    assert_eq!(read(&dir.join("part-way.owl")), read(&kept), "what the build writes part way through a chain");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An ontology that a merge has given the axioms of its imports imports nothing, whatever
/// command before the merge read them: it states the type of each entity it names that no
/// ontology declares. One that keeps its imports keeps what a command gave them, for a
/// later merge to find. As ROBOT 1.9.11 writes them
/// (`scripts/gen_undeclared_in_imports_fixture.sh`).
#[test]
fn a_merge_after_another_command_types_what_the_imports_name() {
    let commands = [
        ("reason -i edit.ofn merge", "reasoned-merged.owl"),
        ("reduce -i edit.ofn merge", "reduced-merged.ttl"),
        ("materialize -i edit.ofn merge --annotate-defined-by true", "materialized-merged.owl"),
        ("query -i edit.ofn --update insert.ru merge -i other.ofn", "updated-merged.owl"),
        ("materialize -i edit.ofn merge -i other.ofn --collapse-import-closure false merge", "kept-then-merged.owl"),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("undeclared-in-imports", &commands));
}

/// A filter makes an ontology that has read none of the imports of the one it was given:
/// it states the type of each entity it names and does not declare, those an import
/// declares among them, whether it keeps the import declarations or not. As ROBOT 1.9.11
/// writes them (`scripts/gen_undeclared_in_imports_fixture.sh`).
#[test]
fn a_filter_types_what_the_imports_declare() {
    let filter = "filter -i edit.ofn --term http://example.org/A --trim false";
    let kept = "filter -i edit.ofn --term http://example.org/A --select imports --select self --trim false";
    let commands = [
        (filter, "filtered.owl"),
        (filter, "filtered.ttl"),
        (filter, "filtered.ofn"),
        (kept, "filtered-imports.owl"),
        (kept, "filtered-imports.ttl"),
        (kept, "filtered-imports.ofn"),
        ("reason -i edit.ofn filter --term http://example.org/A --trim false", "reasoned-filtered.owl"),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("undeclared-in-imports", &commands));
}

/// The ontology `reason --create-new-ontology` makes imports nothing and still has the
/// imports closure of the one it was made from: a merge merges it and a module takes from
/// it, whatever commands stand between that leave it be. A command that reasons, repairs
/// or updates the ontology, gives it an IRI or makes another of it ends that closure, and
/// a merge after it finds none. As ROBOT 1.9.11 writes them
/// (`scripts/gen_undeclared_in_imports_fixture.sh`).
#[test]
fn a_merge_finds_the_closure_a_new_ontology_was_made_over() {
    let new = "reason -i edit.ofn --create-new-ontology true";
    let commands = [
        ("merge", "new-merged.owl"),
        ("reduce annotate --annotation http://example.org/own new merge -i other.ofn", "new-annotated-merged.ofn"),
        ("remove --select imports merge", "new-removed-merged.ofn"),
        ("extract --method BOT --term http://example.org/A", "new-module.ofn"),
        ("reason merge", "new-reasoned.ofn"),
        ("materialize merge", "new-materialized.ofn"),
        ("repair merge", "new-repaired.ofn"),
        ("query --update insert.ru merge", "new-updated.ofn"),
        ("annotate --ontology-iri http://example.org/new.owl merge", "new-named.ofn"),
        ("filter --term http://example.org/A --trim false merge", "new-filtered.ofn"),
    ];
    let mut commands = commands.map(|(then, name)| (format!("{new} {then}"), name.to_string(), name.to_string())).to_vec();
    let annotated = "reason -i edit.ofn --create-new-ontology-with-annotations true";
    let kept = format!("{annotated} relax merge -i other.ofn --collapse-import-closure false merge");
    commands.push((kept, "new-kept-merged.ofn".to_string(), "new-kept-merged.ofn".to_string()));
    // What an import states is still in it where the ontology stated the same.
    for (reason, name) in [
        ("--create-new-ontology true merge", "new-of-both.ofn"),
        ("--create-new-ontology-with-annotations true", "new-of-both-annotated.ofn"),
        ("--create-new-ontology true --exclude-duplicate-axioms true", "new-without-duplicates.ofn"),
    ] {
        commands.push((format!("reason -i both.ofn {reason}"), name.to_string(), name.to_string()));
    }
    let _ = std::fs::remove_dir_all(written_as_robot_writes("undeclared-in-imports", &commands));
}

/// The closure of the ontology `reason --create-new-ontology` makes gives a type to what it
/// declares, and to no entity it only names, whether a command takes out the imports or not.
/// A merge gives the ontology what the closure states and attributes none of it to an
/// import. As ROBOT 1.9.11 writes them (`scripts/gen_undeclared_in_imports_fixture.sh`).
#[test]
fn the_closure_a_new_ontology_was_made_over_types_what_it_declares_and_defines_nothing() {
    let mut commands = Vec::new();
    for (name, option) in [("new", "--create-new-ontology"), ("annotated", "--create-new-ontology-with-annotations")] {
        let both = "--annotate-derived-from true --annotate-defined-by true";
        let mut then = vec![
            ("merge --annotate-defined-by true".to_string(), "-defined.ofn".to_string()),
            (format!("merge -i other.ofn {both}"), "-attributed.ofn".to_string()),
            (format!("merge {both} --collapse-import-closure false merge"), "-kept.ofn".to_string()),
        ];
        for format in ["owl", "ttl", "ofn"] {
            then.push((String::new(), format!(".{format}")));
            then.push(("remove --select imports".to_string(), format!("-removed.{format}")));
        }
        for (then, wrote) in then {
            let wrote = format!("{name}-names{wrote}");
            let command = format!("reason -i named.ofn {option} true {then}").trim_end().to_string();
            commands.push((command, wrote.clone(), wrote));
        }
    }
    let _ = std::fs::remove_dir_all(written_as_robot_writes("undeclared-in-imports", &commands));
}

/// A command changes the ontology and leaves its imports as they are, for the last command
/// of a chain to find: an axiom of an import is still the import's where a reasoner finds
/// it redundant, and where the ontology came to state it too and then lost it. As ROBOT
/// 1.9.11 writes them (`scripts/gen_imports_in_a_chain_fixture.sh`).
#[test]
fn an_import_keeps_its_axioms_through_a_chain() {
    let removed = "remove --term http://example.org/B";
    let commands = [
        ("reason -i edit.ofn merge".to_string(), "reasoned.ofn"),
        (format!("reason -i edit.ofn {removed} merge"), "reasoned-removed.ofn"),
        (
            "reason -i edit.ofn rename --mapping http://example.org/B http://example.org/BB merge".to_string(),
            "reasoned-renamed.ofn",
        ),
        (format!("reason -i edit.ofn --reasoner emr {removed} merge"), "expressions-removed.ofn"),
        ("remove -i edit.ofn --term http://example.org/B merge".to_string(), "removed.ofn"),
    ];
    let commands = commands.map(|(command, name)| (command, name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("imports-in-a-chain", &commands));
}

/// An equivalence that a rename makes of one name is the ontology's after a command that is
/// given it as a file too: OWL/XML has the set of one, and functional syntax only the axiom
/// that the source states of a name and itself, as after the rename alone.
#[test]
fn an_equivalence_a_rename_makes_of_one_name_is_handed_on_as_one_nobody_stated() {
    let dir = workdir("made-of-one");
    let source = "Prefix(:=<http://example.org/t/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
                  Ontology(<http://example.org/t>\nDeclaration(Class(:A))\nDeclaration(Class(:B))\n\
                  Declaration(Class(:C))\nAnnotationAssertion(rdfs:label :A \"a\")\n\
                  EquivalentClasses(:A :A)\nEquivalentClasses(:B :C)\n)\n";
    std::fs::write(dir.join("in.ofn"), source).unwrap();
    std::fs::write(dir.join("names.tsv"), "Old IRI\tNew IRI\nhttp://example.org/t/C\thttp://example.org/t/B\n").unwrap();
    let makefile = "ROBOT=robot\n\
                    RENAME=$(ROBOT) rename -i $< --mappings names.tsv --allow-duplicates true\n\
                    CHANGE=kgcl:apply -k 'create synonym \"b\" for <http://example.org/t/A>'\n\
                    all: alone.owx alone.ofn handed.owx handed.ofn\n\n\
                    alone.%: in.ofn\n\t$(RENAME) convert -o $@\n\n\
                    handed.%: in.ofn\n\t$(RENAME) $(CHANGE) convert -o $@\n";
    let (done, said) = make_from_makefile(&dir, makefile, &["all"]);
    assert!(done, "{said}");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    for name in ["alone", "handed"] {
        assert_eq!(read(&format!("{name}.owx")).matches("<EquivalentClasses>").count(), 2, "{name}.owx");
        let ofn = read(&format!("{name}.ofn"));
        let stated: Vec<&str> = ofn.lines().filter(|l| l.starts_with("EquivalentClasses")).collect();
        assert_eq!(stated, ["EquivalentClasses(<http://example.org/t/A> <http://example.org/t/A>)"], "{name}.ofn");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Of an axiom that two imports state in two ways, a merge has the copy of the import whose
/// IRI is first, though a command before it in the chain read them: `"definition"` and
/// `"definition"^^xsd:string` are one label, and which of them is held decides its place
/// among the others. As ROBOT 1.9.11 writes them
/// (`scripts/gen_imports_in_a_chain_fixture.sh`).
#[test]
fn a_merge_after_a_command_has_the_first_import_s_copy_of_an_axiom() {
    let commands = [
        ("merge -i labelled.ofn", "labels.owl"),
        ("materialize -i labelled.ofn --create-new-ontology true merge", "labels-materialized.owl"),
        ("reason -i labelled.ofn merge", "labels-reasoned.owl"),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("imports-in-a-chain", &commands));
}

/// A merge that keeps the imports leaves the ontology each of them once, though a command
/// before it in the chain read them. As ROBOT 1.9.11 writes them
/// (`scripts/gen_imports_in_a_chain_fixture.sh`).
#[test]
fn a_merge_that_keeps_the_imports_has_each_once() {
    let kept = "annotate -i edit.ofn --annotation rdfs:comment x merge -i other.ofn --collapse-import-closure false";
    let commands = ["kept.json", "kept.ofn"].map(|name| (kept.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("imports-in-a-chain", &commands));
}

/// The comment over a class in functional syntax takes its label from the ontology and what
/// is opened with it. Another input of a merge is opened on its own: its labels are the
/// ontology's by then, and those of what it imports are asked for nowhere else. As ROBOT
/// 1.9.11 writes it (`scripts/gen_merge_labels_fixture.sh`).
#[test]
fn a_merge_names_a_class_by_no_label_of_another_input_s_imports() {
    let commands = [("merge -i first.ofn -i second.ofn".to_string(), "merged.ofn".to_string(), "merged.ofn".to_string())];
    let _ = std::fs::remove_dir_all(written_as_robot_writes("merge-labels", &commands));
}

/// Of two labels of a class that share a slot of its hash table, the comment over the class
/// has the one the ontology had first: another input of a merge, a template and the imports
/// a merge takes in give it theirs later. An input and all it imports give theirs at once,
/// in the order one set of their axioms holds them. As ROBOT 1.9.11 writes them
/// (`scripts/gen_labels_in_a_slot_fixture.sh`).
#[test]
fn a_class_keeps_the_name_it_had_before_a_label_that_shares_its_slot_came() {
    let renamed = "rename -i first.ofn --mapping http://example.org/t#C60 http://example.org/t#D60 merge -i second.ofn";
    let commands = [
        ("merge -i first.owl -i second.ofn", "rdf.ofn"),
        ("convert -i first.ofn -o first-again.ofn merge -i second.ofn", "written.ofn"),
        ("reason -i first.ofn merge -i second.ofn", "reasoned.ofn"),
        (renamed, "renamed.ofn"),
        ("template -i first.owl --merge-before --template template.tsv", "template.ofn"),
        ("convert -i importing.ofn -o importing-again.ofn merge", "imported.ofn"),
        ("convert -i base.ofn -o base-again.ofn merge -i both.ofn", "both.ofn"),
        ("reason -i root.ofn merge", "root.ofn"),
    ];
    let commands = commands.map(|(command, name)| (command.to_string(), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("labels-in-a-slot", &commands));
}

/// `diff` after another command says where the ontology that command hands on was loaded
/// from: the first document of the line, or, where a command made a new ontology, that
/// one's IRI, or the one an option of the command gives for it. One without an IRI has the
/// name it was opened or made under, which counts what was read or made before it: the
/// imports, and the ontologies a command reads or makes for itself. As ROBOT 1.9.11 writes them
/// (`scripts/gen_diff_in_a_chain_fixture.sh`), as commands and as the recipe of a build
/// from the plan alone.
#[test]
fn a_diff_after_a_command_names_the_ontology_it_is_handed() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/diff-in-a-chain");
    let dir = workdir("diff-in-a-chain");
    for file in std::fs::read_dir(&fixtures).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()) {
        std::fs::copy(&file, dir.join(file.file_name().unwrap())).unwrap();
    }
    let a = "--term http://example.org/A";
    let module = format!("extract -i edit.ofn --method BOT {a}");
    let mireot = "extract -i edit.ofn --method MIREOT";
    let unnamed = "extract -i unnamed.ofn --method MIREOT";
    let climb = "--lower-term http://example.org/A";
    let descend = "--branch-from-term http://example.org";
    let repaired = |option: &str| format!("repair -i edit.ofn {option} http://example.org/repaired.owl");
    let reports = [
        ("merge.md", "merge -i edit.ofn".to_string()),
        ("merge-two.md", "merge -i right.ofn -i edit.ofn".to_string()),
        ("annotate.md", "annotate -i edit.ofn --ontology-iri http://example.org/new.owl".to_string()),
        ("reason.md", "reason -i edit.ofn".to_string()),
        ("remove.md", "remove -i edit.ofn --term http://example.org/B".to_string()),
        ("extract.md", module.clone()),
        ("extract-named.md", format!("{module} --output-iri http://example.org/module.owl")),
        ("filter.md", format!("filter -i edit.ofn {a}")),
        ("filter-named.md", format!("filter -i edit.ofn {a} --ontology-iri http://example.org/kept.owl")),
        ("repair.md", "repair -i edit.ofn".to_string()),
        ("repair-named.md", repaired("--output-iri")),
        ("repair-named-remove.md", format!("{} remove --term http://example.org/B", repaired("-O"))),
        ("climb.md", format!("{mireot} {climb}")),
        ("climb-named.md", format!("{mireot} {climb} -O http://example.org/module.owl")),
        ("descend.md", format!("{mireot} {descend}/A")),
        ("descend-named.md", format!("{mireot} {descend}/A -O module.owl")),
        ("update.md", "query -i edit.ofn --update update.ru".to_string()),
        ("merge.html", "merge -i edit.ofn".to_string()),
        ("unnamed-ofn.txt", "merge -i unnamed.ofn".to_string()),
        ("unnamed-omn.txt", "merge -i unnamed.omn".to_string()),
        ("unnamed-two.txt", "merge -i unnamed.ofn -i unnamed.omn".to_string()),
        ("unnamed-filter.txt", format!("filter -i unnamed.ofn {a}")),
        ("descend.txt", format!("{mireot} {descend}/A")),
        ("unnamed-climb.txt", format!("{unnamed} {climb}")),
        ("unnamed-climb-filter.txt", format!("{unnamed} {climb} filter {a}")),
        ("unnamed-both.txt", format!("{unnamed} {climb} {descend}/B")),
        ("unnamed-both-filter.txt", format!("{unnamed} {climb} {descend}/B filter {a}")),
        ("unnamed-update.txt", "query -i unnamed.ofn --update update.ru".to_string()),
        ("unnamed-template.txt", "template --template terms.tsv".to_string()),
        ("unnamed-template-input.txt", "template -i unnamed.ofn --template terms.tsv".to_string()),
        ("unnamed-right.txt", "merge -i edit.ofn".to_string()),
        ("importing-filter.txt", format!("filter -i importing.ofn {a} filter {a}")),
        ("importing-reason.txt", format!("reason -i importing.ofn filter {a}")),
        ("importing-reduce.txt", format!("reduce -i importing.ofn filter {a}")),
        ("importing-reduce-named.txt", format!("reduce -i importing.ofn --named-classes-only true filter {a}")),
        ("importing-unmerge.txt", format!("unmerge -i importing.ofn -i right.ofn -i unnamed.ofn filter {a}")),
        ("importing-merge.txt", format!("merge -i importing.ofn -i edit.ofn filter {a}")),
        ("importing-update.txt", format!("query -i importing.ofn --update update.ru filter {a}")),
        ("importing-template.txt", "template -i importing.ofn --template terms.tsv".to_string()),
        ("importing-merge-before.txt", "template -i importing.ofn --merge-before --template terms.tsv".to_string()),
    ];
    let here = dir.canonicalize().unwrap().display().to_string();
    let same = |by: &str, reports: &[(&str, String)]| {
        let mut wrong = Vec::new();
        for (name, command) in reports {
            let written = std::fs::read_to_string(dir.join(by).join(name)).unwrap_or_default();
            let recorded = std::fs::read_to_string(fixtures.join("robot").join(name)).unwrap();
            if written.replace(&format!("file:{here}/"), "file:/files/") != recorded {
                wrong.push(format!("{by}: {command} -> {name}\nROBOT:\n{recorded}\nom:\n{written}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    };
    let line = |by: &str, name: &str, command: &str| {
        let right = if name == "unnamed-right.txt" { "unnamed.ofn" } else { "right.ofn" };
        let format = match name.rsplit_once('.').unwrap().1 {
            "md" => " --format markdown",
            "html" => " --format html",
            _ => "",
        };
        format!("{command} diff --right {right}{format} -o {by}/{name}")
    };
    std::fs::create_dir_all(dir.join("command")).unwrap();
    for (name, command) in &reports {
        let line = line("command", name, command);
        let out = std::process::Command::new(BIN).args(line.split(' ')).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "om {line}: {}", String::from_utf8_lossy(&out.stderr));
    }
    same("command", &reports);

    let targets: Vec<String> = reports.iter().map(|(name, _)| format!("build/{name}")).collect();
    let mut makefile = format!("all: {}\n", targets.join(" "));
    for (name, command) in &reports {
        makefile += &format!("\nbuild/{name}:\n\tmkdir -p build && robot {}\n", line("build", name, command));
    }
    let (built, said) = make_from(&dir, &makefile, true, &["all"]);
    assert!(built, "{said}");
    same("build", &reports);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fetch says what it comes from where its line does (`curl -A`, `wget -U`), a header of the
/// line that says so taking its place, and sends the user a line names with no password
/// (`curl -u me`) with an empty one where nobody is there to be asked for it.
#[test]
#[cfg(unix)]
fn a_fetch_says_what_it_comes_from_and_names_a_user_without_a_password() {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::process::CommandExt as _;
    let dir = workdir("fetch-agent-and-user");
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in server.incoming().flatten() {
            let mut said = Vec::new();
            for line in BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok) {
                if line.is_empty() {
                    break;
                }
                let of_interest = ["user-agent:", "authorization:"].iter().any(|name| line.to_ascii_lowercase().starts_with(name));
                said.extend(of_interest.then(|| line.split_once(':').unwrap().1.trim().to_string()));
            }
            let said = said.join(" | ");
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len());
        }
    });
    let lines = [
        ("agent", "curl -s -A 'Mozilla 5' ADDRESS -o $@", "Mozilla 5"),
        ("long", "curl -s --user-agent $(AGENT) ADDRESS -o $@", "of-the-run"),
        ("wget", "wget -q -U wanted ADDRESS -O $@", "wanted"),
        ("header", "curl -s -A not-this -H 'User-Agent: this' ADDRESS -o $@", "this"),
        // `me:` in base 64.
        ("user", "curl -s -A x -u me ADDRESS -o $@", "x | Basic bWU6"),
        ("both", "curl -s -A x -u me:pw ADDRESS -o $@", "x | Basic bWU6cHc="),
    ];
    let rules: String = lines.iter().map(|(name, line, _)| format!("{name}:\n\t{}\n", line.replace("ADDRESS", &address))).collect();
    std::fs::write(dir.join("Makefile"), format!("AGENT ?= default\n{rules}")).unwrap();
    let mut om = std::process::Command::new(BIN);
    om.args(["make", "AGENT=of-the-run"]).args(lines.iter().map(|(name, ..)| name)).current_dir(&dir);
    om.env("no_proxy", "127.0.0.1").env("NO_PROXY", "127.0.0.1").stdin(std::process::Stdio::null());
    // The password is asked for at the terminal of the session, and this one has none.
    unsafe {
        om.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let run = om.output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    for (name, line, said) in lines {
        // The two headers in either order.
        let mut sent: Vec<String> = std::fs::read_to_string(dir.join(name)).unwrap().split(" | ").map(str::to_string).collect();
        sent.sort_by_key(|header| header.starts_with("Basic"));
        assert_eq!(sent.join(" | "), said, "{line}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The `diff` of a recipe reads what the ontology it is handed imports where the build's
/// catalog says, and asks no server for it: the import stands at an address that hangs up
/// on whoever asks, and nobody does.
#[test]
fn a_diff_in_a_recipe_finds_the_imports_of_what_it_is_handed_by_the_catalog() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/diff-in-a-chain");
    let dir = workdir("diff-by-the-catalog");
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for _ in server.incoming() {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    for file in ["importing.ofn", "part.ofn", "right.ofn", "terms.tsv", "catalog-v001.xml"] {
        let text = std::fs::read_to_string(fixtures.join(file)).unwrap();
        std::fs::write(dir.join(file), text.replace("http://example.org/part.owl", &format!("{address}/part.owl"))).unwrap();
    }
    let recipe = "robot template -i importing.ofn --merge-before --template terms.tsv diff --right right.ofn -o $@";
    std::fs::write(dir.join("Makefile"), format!("report.txt:\n\t{recipe}\n")).unwrap();
    let run = std::process::Command::new(BIN)
        .args(["make", "report.txt"])
        .env("http_proxy", &address)
        .env_remove("no_proxy")
        .env_remove("NO_PROXY")
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert!(std::fs::read_to_string(dir.join("report.txt")).unwrap().contains("Anonymous-3"));
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0, "requests for the import at its address");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recipe's `expand` keeps the expansions alone where `--create-new-ontology` says so, and
/// notes on each the property whose macro made it where `--annotate-expansion-axioms` does.
/// Either is on for `true` in any case, and off for anything else. Built from the plan
/// alone, and as ROBOT 1.9.11 expands `expand-macros.ofn`.
#[test]
fn a_recipe_s_expand_makes_a_new_ontology_and_annotates_what_it_adds() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    let dir = workdir("expand-options");
    std::fs::copy(fixtures.join("expand-macros.ofn"), dir.join("expand-macros.ofn")).unwrap();
    let cases = [
        ("new.ofn", "--create-new-ontology true -a TRUE", "expand-macros.new.robot.ofn"),
        ("whole.ofn", "--create-new-ontology yes --annotate-expansion-axioms false", "expand-macros.robot.ofn"),
    ];
    let mut makefile = String::from("all: new.ofn whole.ofn\n");
    for (target, options, _) in &cases {
        makefile += &format!("{target}: expand-macros.ofn\n\trobot expand -i $< {options} -o $@\n");
    }
    let (built, said) = make_from(&dir, &makefile, true, &["all"]);
    assert!(built, "{said}");
    for (target, options, robot) in &cases {
        let recorded = std::fs::read_to_string(fixtures.join(robot)).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(target)).unwrap(), recorded, "expand {options}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The ontology `reason --create-new-ontology` makes imports nothing, and states what a
/// command asserts in it though the closure it was made over states the same. A reasoner
/// still reads that closure, and infers of the classes, the individuals and the properties
/// the ontology itself names: the structural one reads only which classes
/// are equivalent and which are below `owl:Thing`, and `emr` and `materialize` none of
/// it. As ROBOT 1.9.11 writes them (`scripts/gen_imports_in_a_chain_fixture.sh`).
#[test]
fn a_new_ontology_is_reasoned_over_with_the_closure_it_was_made_over() {
    let term = "--term http://example.org";
    let commands = [
        (format!("remove {term}/C"), "new-bridged.ofn"),
        (format!("remove {term}/D reason"), "new-class.ofn"),
        (
            format!("remove {term}/B {term}/C {term}/C2 reason --axiom-generators EquivalentClass"),
            "new-equivalents.ofn",
        ),
        (
            format!("--axiom-generators ClassAssertion remove {term}/j reason --reasoner structural --axiom-generators ClassAssertion"),
            "new-individual.ofn",
        ),
        (
            "--axiom-generators ClassAssertion reason --reasoner hermit --axiom-generators PropertyAssertion".to_string(),
            "new-property.ofn",
        ),
        (
            format!("remove {term}/C reason --exclude-duplicate-axioms true --axiom-generators EquivalentClass"),
            "new-duplicates.ofn",
        ),
        (format!("remove {term}/C reason --reasoner structural"), "new-structural-equivalent.ofn"),
        (format!("remove {term}/K reason --reasoner structural"), "new-structural.ofn"),
        (format!("remove {term}/C reason --reasoner emr"), "new-expressions.ofn"),
        (format!("remove {term}/C materialize"), "new-materialized.ofn"),
    ];
    let new = "reason -i edit.ofn --reasoner hermit --create-new-ontology true";
    let commands = commands.map(|(then, name)| (format!("{new} {then}"), name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("imports-in-a-chain", &commands));
}

/// `odk:extract-orcids` writes what one ontology says of the people another names: in its
/// own annotations, in those of an entity and in those of an axiom, its imports' included,
/// and with `--property` in annotations of those properties alone. As the ROBOT 1.9.11 and
/// the plugin of ODK 1.7 write them (`scripts/gen_extract_orcids_fixture.sh`).
#[test]
fn the_people_an_ontology_names_are_described_from_orcidio() {
    let extract = "odk:extract-orcids -i edit.ofn --orcid-file orcidio.ofn";
    let commands = [
        (extract.to_string(), "any.ofn"),
        (extract.to_string(), "any.owl"),
        (format!("{extract} --property dc:creator"), "creators.ofn"),
        (
            format!("{extract} --property http://purl.org/dc/terms/contributor --property rdfs:seeAlso"),
            "two-properties.ofn",
        ),
        (format!("{extract} --property dc:publisher"), "nobody.ofn"),
        (format!("{extract} annotate --ontology-iri http://example.org/people.owl"), "named.ofn"),
        (
            "merge -i edit.ofn odk:extract-orcids --orcid-file orcidio.ofn --property dc:creator".to_string(),
            "after-a-merge.ofn",
        ),
    ];
    let commands = commands.map(|(command, name)| (command, name.to_string(), name.to_string()));
    let dir = written_as_robot_writes("extract-orcids", &commands);

    let refused = "odk:extract-orcids -i edit.ofn --orcid-file orcidio.ofn --property nowhere:creator -o refused.ofn";
    let out = std::process::Command::new(BIN).args(refused.split(' ')).current_dir(&dir).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("\"nowhere:creator\" is not a valid CURIE or IRI"), "{said}");
    assert!(!dir.join("refused.ofn").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// `extract --method subset` takes the options of every module: the ontology's
/// annotations copied, the ontology IRI given, and the ontology that defines each entity
/// stated, which it is not of a property only the copied annotations name. As ROBOT 1.9.10
/// writes them (`scripts/gen_strings_fixture.sh`).
#[test]
fn a_subset_module_takes_the_options_of_every_module() {
    let subset = "extract -i notes.ttl --method subset --term http://example.org/B --copy-ontology-annotations true";
    let commands = [
        (format!("{subset} --output-iri http://example.org/part.owl"), "subset-header.ofn"),
        (format!("{subset} --annotate-with-source true"), "subset-sources.ofn"),
    ];
    let commands = commands.map(|(command, name)| (command, name.to_string(), name.to_string()));
    let _ = std::fs::remove_dir_all(written_as_robot_writes("strings", &commands));
}

/// `extract --method subset` takes the axioms the ontology states itself and those that it
/// and its imports entail: a union is what each of its members is, or is stated to have a
/// link to, in a restriction the ontology asks about and not in one that is only what
/// another restriction leads to, and a class may be linked to itself. A disjoint union,
/// and an axiom with a minimum or an exact cardinality or an inverse property in it,
/// entails nothing, by none of its parts. An `only` or an at-most-one restriction is a
/// class of its own, which every class stated with it is below. A union is followed to what
/// a "not" denies as well, and nothing is written to be below a class that contradicts
/// itself. A link to `owl:Nothing` is one to each class an axiom names. A term is left out
/// that names two entities, as an individual with an entailed type does. Nothing is stated
/// anew across a term that is left out, and a class that only a declaration names is
/// linked to none, though every class is below one or linked to itself. An entity the
/// language defines is written in the section of its kind where something is stated of it.
/// As ROBOT 1.9.10 and 1.9.11 write them (`scripts/gen_subset_module_fixture.sh`).
#[test]
fn a_subset_module_and_the_built_in_entities_are_written_as_robot_writes_them() {
    let subset = |ontology: &str, terms: &str| format!("extract -i {ontology}.ofn --method subset --term-file {terms}.txt");
    let mut commands = vec![
        (subset("root", "property"), "property.ofn".to_string()),
        (format!("{} --imports exclude", subset("root", "property")), "property-excluded.ofn".to_string()),
        (format!("{} --annotate-with-source true", subset("root", "root")), "sources.owl".to_string()),
    ];
    commands.extend(["root", "individuals", "unions", "itself", "unread", "only", "nested", "nothing", "left-out", "everything", "reflexive"].map(|name| (subset(name, name), format!("{name}.ofn"))));
    commands.extend(["ttl", "owl"].map(|format| ("convert -i built-in.ofn".to_string(), format!("built-in.{format}"))));
    let commands: Vec<_> = commands.into_iter().map(|(command, name)| (command, name.clone(), name)).collect();
    let _ = std::fs::remove_dir_all(written_as_robot_writes("subset-module", &commands));
    // Of a class that contradicts itself, a statement of what it is below is left out.
    let commands = [(subset("denied", "denied"), "denied.ofn".to_string(), "denied.ofn".to_string())];
    let _ = std::fs::remove_dir_all(written_as_odk_1_6_1_writes("subset-module", &commands));
}

/// A merge reads each input once for each time the command names it. The input
/// the recipe opens on is the one reading the pipeline made of it: an IRI at the
/// start of the first line or of a later one brings its anonymous individuals
/// once. A document named twice, or named beside an ontology that imports it,
/// brings them twice, and so does one named again after another command has
/// worked on it. After a template it is read whole. As ROBOT 1.9.11 runs the
/// same commands.
#[test]
fn a_merge_reads_an_input_once_for_each_time_it_is_named() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    let dir = workdir("merge-mentions");
    for name in ["merge-mentions-a.owl", "merge-mentions-b.owl", "merge-mentions.tsv"] {
        std::fs::copy(fixtures.join(name), dir.join(name)).unwrap();
    }
    std::fs::copy(fixtures.join("merge-mentions-catalog.xml"), dir.join("catalog-v001.xml")).unwrap();
    let iri = |name: &str| format!("http://example.org/merge-mentions/{name}.owl");
    let file = "merge-mentions-b.owl";
    let by_catalog = "robot --catalog catalog-v001.xml";
    let commands = [
        ("iri", format!("{by_catalog} merge -I {} -o $@", iri("b"))),
        ("iri-twice", format!("{by_catalog} merge -I {0} -I {0} -o $@", iri("b"))),
        ("file-twice", format!("robot merge -i {file} -i {file} -o $@")),
        ("imported", format!("{by_catalog} merge -I {} -i {file} -o $@", iri("a"))),
        ("after-remove", format!("robot merge -i {file} remove --term http://example.org/B merge -i {file} -o $@")),
        ("after-template", format!("robot template --template merge-mentions.tsv merge -i {file} -o $@")),
    ];
    let mut makefile = String::from("all:");
    let mut rules = String::new();
    let mut targets = Vec::new();
    for (name, command) in &commands {
        for (at, recipe) in [
            ("first", format!("\t{command}\n")),
            ("later", format!("\trobot convert -i {file} -o before.ofn\n\t{command}\n")),
        ] {
            let target = format!("{name}-{at}.ofn");
            makefile += &format!(" {target}");
            rules += &format!("\n{target}:\n{recipe}");
            targets.push((target, format!("merge-mentions.{name}.robot.ofn")));
        }
    }
    let (built, said) = make_from_makefile(&dir, &format!("{makefile}\n{rules}"), &["all"]);
    assert!(built, "{said}");
    // A recipe that opens with a template has read the file once before the merge
    // does, so its anonymous individuals are compared by their order alone.
    let in_order = |text: String| {
        let mut ids: Vec<&str> = Vec::new();
        let mut out = String::new();
        for (i, part) in text.split("_:genid").enumerate() {
            let digits = part.find(|c: char| !c.is_ascii_digit()).unwrap_or(part.len());
            if i == 0 {
                out += part;
                continue;
            }
            let at = ids.iter().position(|id| *id == &part[..digits]).unwrap_or_else(|| {
                ids.push(&part[..digits]);
                ids.len() - 1
            });
            out += &format!("_:{at}{}", &part[digits..]);
        }
        out
    };
    for (target, robot) in &targets {
        let mut texts =
            [dir.join(target), fixtures.join(robot)].map(|file| std::fs::read_to_string(file).unwrap());
        if target.starts_with("after-template") {
            texts = texts.map(in_order);
        }
        assert_eq!(texts[0], texts[1], "{target}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `om make <args>` in `dir`, given `secs` seconds to finish: whether the build
/// succeeded and what it said, or `None` where it was still running then and
/// was stopped. A build that never ends fails a test instead of holding it up. An
/// argument `env NAME=value` is a variable of the environment it has.
fn make_within(dir: &Path, args: &[&str], secs: u64) -> Option<(bool, String)> {
    use std::time::{Duration, Instant};
    let said = PathBuf::from(format!("{}.stderr", dir.display()));
    let environment = args.iter().filter_map(|arg| arg.strip_prefix("env ")?.split_once('='));
    let mut child = std::process::Command::new(BIN)
        .arg("make")
        .args(args.iter().filter(|arg| !arg.starts_with("env ")))
        .envs(environment)
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(&said).unwrap())
        .spawn()
        .expect("running om");
    let deadline = Instant::now() + Duration::from_secs(secs);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let err = std::fs::read_to_string(&said).unwrap_or_default();
    let _ = std::fs::remove_file(&said);
    status.map(|s| (s.success(), err))
}

/// A step that reads the target it builds reads the file as it stands: where
/// the file is absent the build fails at once, naming it, and writes nothing;
/// where it is there, it is read and then written over. So does a step of a
/// prerequisite that reads the target it is built for, on the thread that
/// builds the target or on one of its own.
#[test]
fn a_step_that_reads_its_own_target_reads_it_as_it_stands() {
    use std::time::{Duration, SystemTime};
    let sub = |class: &str| format!("SubClassOf(<http://example.org/{class}> <http://example.org/A>)");
    let ontology = |name: &str, classes: &[&str]| {
        let axioms: Vec<String> = classes.iter().map(|c| sub(c)).collect();
        format!("Ontology(<http://example.org/{name}>\n{}\n)\n", axioms.join("\n"))
    };
    let makefile = "m.ofn: a.ofn\n\trobot merge -i a.ofn -i m.ofn -o $@\n\n\
                    u.ofn: a.ofn\n\trobot merge -i a.ofn unmerge -i u.ofn -o $@\n\n\
                    x.ofn: p.ofn q.ofn\n\trobot merge -i p.ofn -i q.ofn -o $@\n\n\
                    p.ofn: a.ofn\n\trobot merge -i a.ofn -i x.ofn -o $@\n\n\
                    q.ofn: a.ofn\n\trobot convert -i a.ofn -o $@\n";
    // Each goal, with what a.ofn and the goal's own file as it stands make of it.
    let cases: [(&str, &[&str]); 3] = [("m.ofn", &["B", "C", "D"]), ("u.ofn", &["C"]), ("x.ofn", &["B", "C", "D"])];
    for jobs in ["-j1", "-j2"] {
        for (target, kept) in cases {
            for there in [false, true] {
                let case = format!("{target}{jobs}{}", if there { " (there)" } else { " (absent)" });
                let dir = workdir(&format!("own-target{jobs}-{}-{there}", target.replace('.', "-")));
                std::fs::write(dir.join("Makefile"), makefile).unwrap();
                std::fs::write(dir.join("a.ofn"), ontology("a", &["B", "C"])).unwrap();
                if there {
                    std::fs::write(dir.join(target), ontology("old", &["B", "D"])).unwrap();
                    let day_ago = SystemTime::now() - Duration::from_secs(86_400);
                    let file = std::fs::File::options().write(true).open(dir.join(target)).unwrap();
                    file.set_modified(day_ago).unwrap();
                }
                let (ok, err) = make_within(&dir, &[jobs, target], 30)
                    .unwrap_or_else(|| panic!("{case}: the build was still running after 30 seconds"));
                if there {
                    assert!(ok, "{case}: the build failed:\n{err}");
                    let written = std::fs::read_to_string(dir.join(target)).unwrap();
                    for class in ["B", "C", "D"] {
                        assert_eq!(
                            written.contains(&sub(class)),
                            kept.contains(&class),
                            "{case}: whether the axiom on {class} is written, of {kept:?}:\n{written}"
                        );
                    }
                } else {
                    assert!(!ok, "{case}: the build succeeded with nothing to read:\n{err}");
                    assert!(err.contains(&format!("`{target}` does not exist")), "{case}: the file is not named:\n{err}");
                    assert!(!dir.join(target).exists(), "{case}: {target} was written");
                }
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
}

/// `-B` runs the recipe of a file the run takes as new (`-W`) as it runs any other,
/// and so is a file made again that such a recipe is made from. As GNU Make 4.3
/// builds each, from the Makefile and from the plan alone.
#[test]
fn a_file_taken_as_new_is_made_again_under_always_make() {
    let makefile = "a.txt:\n\techo a $(TAKE) > $@\nb.txt: a.txt\n\techo b $(TAKE) > $@\nTAKE = 1\n";
    for alone in [false, true] {
        let dir = workdir(&format!("new-under-always-{alone}"));
        let (ok, said) = make_from_makefile(&dir, makefile, &["b.txt"]);
        assert!(ok, "{said}");
        if alone {
            let written = std::process::Command::new(BIN)
                .args(["make", "--regenerate", "--plan-only"])
                .current_dir(&dir)
                .output()
                .unwrap();
            assert!(written.status.success(), "{}", String::from_utf8_lossy(&written.stderr));
            std::fs::remove_file(dir.join("Makefile")).unwrap();
        }
        for (args, a, b) in [
            (["-W", "b.txt", "b.txt", "TAKE=2"].as_slice(), 1, 1),
            (&["-B", "-W", "b.txt", "b.txt", "TAKE=3"], 3, 3),
            (&["-B", "-W", "a.txt", "b.txt", "TAKE=4"], 4, 4),
            (&["-W", "a.txt", "b.txt", "TAKE=5"], 4, 5),
        ] {
            let out = std::process::Command::new(BIN).arg("make").args(args).current_dir(&dir).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            let holds = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
            assert_eq!((holds("a.txt"), holds("b.txt")), (format!("a {a}\n"), format!("b {b}\n")), "{args:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A merged import the run takes as new is left as it is, there or not, and its mirror
/// and its term list are brought up to date, as make does for any file.
#[test]
fn a_merged_import_taken_as_new_is_left_and_what_it_is_made_from_is_made() {
    let dir = workdir("new-merged-import");
    for (file, text) in [
        (
            "owlmake.yaml",
            "use_builtin_rules: false\nid: x\nversion: '1'\nedit_file: x-edit.ofn\nontology_iri: http://e.org/x.owl\n\
             gating_flags: {IMP: 'true'}\nuse_base_merging: true\nmerged_import: imports/merged_import.owl\nimports:\n\
             - id: a\n  source: http://e.org/a.owl\n  output: imports/a_import.owl\n\
             \x20 steps: [{op: extract, method: BOT, term_files: [terms.txt]}]\n\
             \x20 product: {id: a, mirror_from: 'http://e.org/a.owl'}\n\
             \x20 mirror_steps: [{op: shell, command: 'mkdir -p tmp && cp a.ofn tmp/mirror-a.owl'}]\n\
             targets:\n- target: terms.txt\n  needs: [a.txt]\n  steps: [{op: shell, command: 'cp a.txt terms.txt'}]\n\
             refresh_groups:\n- {name: mirrors, flag: MIR, targets: [mirror/a.owl], default: keep}\n\
             - {name: imports, flag: IMP, targets: [imports/merged_import.owl], default: keep}\n",
        ),
        ("x-edit.ofn", "Ontology(<http://e.org/x.owl>)\n"),
        ("a.ofn", "Ontology(<http://e.org/a.owl>\nDeclaration(Class(<http://e.org/A>))\n)\n"),
        ("a.txt", "http://e.org/A\n"),
    ] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let build = |args: &[&str]| {
        let out = std::process::Command::new(BIN).arg("make").args(args).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    let module = dir.join("imports/merged_import.owl");
    build(&["IMP=false", "-W", "imports/merged_import.owl", "imports/merged_import.owl"]);
    assert!(!dir.join("mirror/a.owl").exists() && !dir.join("terms.txt").exists());
    build(&["-W", "imports/merged_import.owl", "imports/merged_import.owl"]);
    assert!(!module.exists());
    for (made, from) in [("mirror/a.owl", "a.ofn"), ("terms.txt", "a.txt")] {
        assert_eq!(std::fs::read(dir.join(made)).ok(), std::fs::read(dir.join(from)).ok(), "{made}");
    }
    build(&["imports/merged_import.owl"]);
    assert!(std::fs::read_to_string(&module).unwrap().contains("http://e.org/A"));
    std::fs::write(&module, "kept").unwrap();
    build(&["-W", "imports/merged_import.owl", "imports/merged_import.owl"]);
    assert_eq!(std::fs::read_to_string(&module).unwrap(), "kept");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `IMP=false` keeps the merged import of a plan that has no rule for it, as it keeps
/// every import: what is there stands, under `-B` too, and without one the build fails
/// by the switch's name. Nothing it is made from is made either way.
#[test]
fn a_merged_import_with_no_rule_is_kept_when_the_imports_are_off() {
    let dir = workdir("kept-merged-import");
    for (file, text) in [
        (
            "owlmake.yaml",
            "use_builtin_rules: false\nid: x\nversion: '1'\nedit_file: x-edit.ofn\nontology_iri: http://e.org/x.owl\n\
             gating_flags: {IMP: 'true'}\nuse_base_merging: true\nmerged_import: imports/merged_import.owl\nimports:\n\
             - id: a\n  source: http://e.org/a.owl\n  output: imports/a_import.owl\n\
             \x20 steps: [{op: extract, method: BOT, term_files: [terms.txt]}]\n\
             \x20 product: {id: a, mirror_from: 'http://e.org/a.owl'}\n\
             \x20 mirror_steps: [{op: shell, command: 'mkdir -p tmp && cp a.ofn tmp/mirror-a.owl'}]\n\
             refresh_groups:\n- {name: mirrors, flag: MIR, targets: [mirror/a.owl], default: keep}\n\
             - {name: imports, flag: IMP, targets: [imports/merged_import.owl], default: keep}\n",
        ),
        ("x-edit.ofn", "Ontology(<http://e.org/x.owl>)\n"),
        ("a.ofn", "Ontology(<http://e.org/a.owl>\nDeclaration(Class(<http://e.org/A>))\n)\n"),
        ("terms.txt", "http://e.org/A\n"),
    ] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let build = |args: &[&str]| {
        let out = std::process::Command::new(BIN).arg("make").args(args).current_dir(&dir).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let module = dir.join("imports/merged_import.owl");
    let (built, said) = build(&["IMP=false", "imports/merged_import.owl"]);
    assert!(!built && said.contains("`imports/merged_import.owl` is pinned by IMP=false but is not present"), "{said}");
    std::fs::create_dir_all(dir.join("imports")).unwrap();
    std::fs::write(&module, "kept").unwrap();
    for args in [&["IMP=false", "imports/merged_import.owl"][..], &["-B", "IMP=false", "imports/merged_import.owl"]] {
        let (built, said) = build(args);
        assert!(built, "{args:?}: {said}");
        assert_eq!(std::fs::read_to_string(&module).unwrap(), "kept", "{args:?}");
    }
    assert!(!dir.join("mirror/a.owl").exists());
    let (built, said) = build(&["IMP=true", "imports/merged_import.owl"]);
    assert!(built, "{said}");
    assert!(std::fs::read_to_string(&module).unwrap().contains("http://e.org/A"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A prerequisite whose build is under way for the target that needs it is
/// dropped from that target's prerequisites, and the build goes on, as GNU Make
/// 4.3 does: `Circular y <- x dependency dropped.`, and the files it writes. With
/// two jobs the prerequisites are built on threads of their own, and the same
/// goes for them.
#[test]
fn a_circular_prerequisite_is_dropped_as_make_drops_it() {
    let makefile = "x: y z\n\techo x-from-$$(cat y 2>/dev/null) > x\n\
                    y: x\n\techo y-from-$$(cat x 2>/dev/null) > y\n\
                    z:\n\techo z > z\n";
    for jobs in ["-j1", "-j2"] {
        let dir = workdir(&format!("circular{jobs}"));
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        let (ok, err) = make_within(&dir, &[jobs, "x"], 30)
            .unwrap_or_else(|| panic!("{jobs}: the build was still running after 30 seconds"));
        assert!(ok, "{jobs}: the build failed:\n{}", err.lines().take(20).collect::<Vec<_>>().join("\n"));
        assert!(err.contains("make: Circular y <- x dependency dropped."), "{jobs}: the cycle is not named:\n{err}");
        for (file, made) in [("x", "x-from-y-from-\n"), ("y", "y-from-\n"), ("z", "z\n")] {
            assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(), made, "{jobs}: {file}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A missing `.INTERMEDIATE` file is no reason to make again what needs it, unless a
/// file behind it is to be made: one that is missing, or older than what it is made
/// from, is newer than the target once it is made. As GNU Make 4.3 does, with the
/// files of each case dated as given, in hours before now.
#[test]
fn a_change_behind_a_missing_declared_intermediate_makes_its_target_again() {
    let makefile = ".INTERMEDIATE: mid\n\
                    top: mid\n\tcat $< > $@\n\
                    mid: part\n\tcat $< > $@\n\
                    part: src\n\tcat $< > $@\n";
    let cases: [(&str, &[(&str, u64)], bool); 4] = [
        ("nothing is newer", &[("src", 3), ("part", 2), ("top", 1)], false),
        ("the file it is made from is missing", &[("src", 3), ("top", 1)], true),
        ("that file is older than its source", &[("part", 3), ("src", 2), ("top", 1)], true),
        ("that file is newer", &[("src", 3), ("top", 2), ("part", 1)], true),
    ];
    for (case, files, remade) in cases {
        let dir = workdir("behind-an-intermediate");
        for (file, hours) in files {
            let path = dir.join(file);
            std::fs::write(&path, format!("committed {file}\n")).unwrap();
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
            std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(at).unwrap();
        }
        let (ok, said) = make_from_makefile(&dir, makefile, &["top"]);
        assert!(ok, "{case}:\n{said}");
        let top = std::fs::read_to_string(dir.join("top")).unwrap();
        assert_eq!(top != "committed top\n", remade, "{case}: `top` holds {top:?}\n{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A rule for one target that repeats what a pattern rule does for its name, as
/// UBERON's `composite-metazoan.owl` does, is a rule all the same: without the file
/// it needs the build fails, where a file only the pattern rule makes stands. As GNU
/// Make 4.3 does, from the Makefile and from the plan alone.
#[test]
fn a_rule_that_repeats_a_pattern_rule_fails_for_want_of_what_it_needs() {
    let dir = workdir("repeated-rule");
    let makefile = "made-%.txt: src-%.txt\n\tcat $< > $@\n\
                    made-own.txt: src-own.txt\n\tcat $< > $@\n\
                    own: made-own.txt\n\
                    other: made-other.txt\n";
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    for file in ["made-own.txt", "made-other.txt"] {
        std::fs::write(dir.join(file), "committed\n").unwrap();
    }
    let (ok, said) = make_within(&dir, &["--regenerate", "--plan-only"], 30).expect("planning");
    assert!(ok, "{said}");
    for how in ["with the Makefile", "from the plan alone"] {
        if how == "from the plan alone" {
            std::fs::remove_file(dir.join("Makefile")).unwrap();
        }
        let (ok, said) = make_within(&dir, &["other"], 30).expect("building `other`");
        assert!(ok, "{how}: `made-other.txt` did not stand:\n{said}");
        let (ok, said) = make_within(&dir, &["own"], 30).expect("building `own`");
        assert!(!ok, "{how}: `made-own.txt` stood without `src-own.txt`:\n{said}");
        assert!(said.contains("no rule to make target `src-own.txt`, needed by `made-own.txt`"), "{how}:\n{said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `%.y: a.y` makes `a.y` too, without itself, where something names `a.y`: a rule of
/// the build, or the command line. Reached only through another pattern rule, it has
/// no rule, and nor has what is made from it. As GNU Make 4.3 does, from the Makefile
/// and from the plan alone.
#[test]
fn a_pattern_rule_that_needs_its_own_target_makes_it_only_where_it_is_named() {
    let rules = "%.z: %.y\n\techo made-$@ > $@\n%.y: a.y\n\techo made-$@ > $@\n";
    // What the first rule names, what is asked for, and the files that leaves or
    // what is missing.
    let cases: [(&str, &[&str], Result<&[&str], &str>); 6] = [
        ("a.z", &["all"], Err("no rule to make target `a.z`")),
        ("b.y", &["all"], Err("no rule to make target `b.y`")),
        ("a.y", &["all"], Ok(&["a.y"])),
        ("a.y b.y", &["all"], Ok(&["a.y", "b.y"])),
        ("a.z", &["a.y"], Ok(&["a.y"])),
        ("other.txt", &["a.y"], Ok(&["a.y"])),
    ];
    for (named, asked, made) in cases {
        let dir = workdir("own-target");
        std::fs::write(dir.join("Makefile"), format!("all: {named}\n{rules}")).unwrap();
        std::fs::write(dir.join("other.txt"), "").unwrap();
        let (ok, said) = make_within(&dir, &["--regenerate", "--plan-only"], 30).expect("planning");
        assert!(ok, "{said}");
        for how in ["with the Makefile", "from the plan alone"] {
            let (ok, said) = make_within(&dir, asked, 30).expect("building");
            let how = format!("`all: {named}`, asked for {asked:?}, {how}");
            assert_eq!(ok, made.is_ok(), "{how}:\n{said}");
            for file in ["a.y", "a.z", "b.y"] {
                let there = std::fs::remove_file(dir.join(file)).is_ok();
                assert_eq!(there, made.is_ok_and(|m| m.contains(&file)), "{how}: {file}\n{said}");
            }
            if let Err(missing) = made {
                assert!(said.contains(missing), "{how}:\n{said}");
            }
            let _ = std::fs::remove_file(dir.join("Makefile"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Targets of one pattern that each need a file and write it again have no rule while it
/// is not there, however many of them there are, and the run says at once which file that
/// is. With the file there each is made. As GNU Make 4.3 does, from the Makefile and from
/// the plan alone.
#[test]
fn targets_that_rewrite_one_missing_file_are_told_from_ones_that_can_be_made() {
    let names: Vec<String> = ('a'..='z').map(String::from).collect();
    let makefile = format!(
        "all: $(addprefix fix_,{})\n\ncopy_%.txt: eqs.txt\n\tcat eqs.txt > $@\n\n\
         fix_%: copy_%.txt\n\tcat $< > eqs.new && echo $* >> eqs.new && mv eqs.new eqs.txt\n",
        names.join(" ")
    );
    let dir = workdir("rewritten-file");
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    let within = |args: &[&str], how: &str| {
        make_within(&dir, args, 60).unwrap_or_else(|| panic!("{how}: still running after 60 seconds"))
    };
    let (ok, said) = within(&["--regenerate", "--plan-only"], "planning");
    assert!(ok, "{said}");
    for how in ["with the Makefile", "from the plan alone"] {
        let (ok, said) = within(&["-j1", "all"], how);
        assert!(!ok, "{how}: `all` was built without `eqs.txt`:\n{said}");
        let missing = "no rule to make target `fix_a`: it would be made from `eqs.txt`, which is not there and which nothing makes";
        assert!(said.contains(missing), "{how}:\n{said}");
        std::fs::write(dir.join("eqs.txt"), "first\n").unwrap();
        let (ok, said) = within(&["-j1", "fix_c"], how);
        assert!(ok, "{how}:\n{said}");
        assert_eq!(std::fs::read_to_string(dir.join("eqs.txt")).unwrap(), "first\nc\n", "{how}");
        std::fs::remove_file(dir.join("eqs.txt")).unwrap();
        let _ = std::fs::remove_file(dir.join("Makefile"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a build leaves of `files`, each written an hour later than the one before it:
/// `om make` with `args` over `makefile`, and then from the plan alone. Each build has the
/// files afresh, and both have to succeed. A file in a folder is named with it.
fn left_of_dated_files(name: &str, makefile: &str, files: &[(&str, &str)], args: &[&str]) -> [Vec<(String, String)>; 2] {
    use std::time::{Duration, SystemTime};
    let dir = workdir(name);
    // The files there are, but for the build's own.
    let there = || {
        let mut there: Vec<std::path::PathBuf> = Vec::new();
        let mut folders = vec![dir.clone()];
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
                match path.is_dir() {
                    true => folders.push(path),
                    false if path.ends_with("Makefile") || path.ends_with("owlmake.yaml") => {}
                    false => there.push(path),
                }
            }
        }
        there
    };
    let lay_out = || {
        there().iter().for_each(|file| std::fs::remove_file(file).unwrap());
        for (file, age) in files.iter().zip((1..=files.len() as u64).rev()) {
            std::fs::create_dir_all(dir.join(file.0).parent().unwrap()).unwrap();
            std::fs::write(dir.join(file.0), file.1).unwrap();
            let dated = std::fs::File::options().write(true).open(dir.join(file.0)).unwrap();
            dated.set_modified(SystemTime::now() - Duration::from_secs(3600 * age)).unwrap();
        }
    };
    let left = || {
        let mut left: Vec<(String, String)> = there()
            .iter()
            .map(|file| (file.strip_prefix(&dir).unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(file).unwrap()))
            .collect();
        left.sort();
        left
    };
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    lay_out();
    let (ok, said) = make_within(&dir, &["--regenerate", "--plan-only"], 30).expect("planning");
    assert!(ok, "{name}: {said}");
    let made = ["with the Makefile", "from the plan alone"].map(|how| {
        lay_out();
        let (ok, said) = make_within(&dir, args, 30).expect("building");
        assert!(ok, "{name}, {how}:\n{said}");
        let _ = std::fs::remove_file(dir.join("Makefile"));
        left()
    });
    let _ = std::fs::remove_dir_all(&dir);
    made
}

/// A file that is there is a target like any other where a pattern rule makes it: one
/// a target made for a goal of the command line needs is made again when what it is
/// made from is newer, and so is what that needs. The files are GNU Make 4.3's.
#[test]
fn a_file_a_goal_is_made_from_is_made_again_when_it_is_old() {
    let rules = "all: other\n%.out: %.txt\n\tcp $< $@\n%.txt: %.tsv\n\tcp $< $@\n%.tsv: %.raw\n\tcp $< $@\n";
    let left = |files: &[&str]| -> Vec<(String, String)> {
        files.iter().map(|f| (f.to_string(), "new".to_string())).chain([("other".to_string(), String::new())]).collect()
    };
    for (name, files, made) in [
        ("old-file", &[("other", ""), ("a.txt", "old"), ("a.tsv", "new")][..], left(&["a.out", "a.tsv", "a.txt"])),
        (
            "old-files",
            &[("other", ""), ("a.txt", "old"), ("a.tsv", "old"), ("a.raw", "new")],
            left(&["a.out", "a.raw", "a.tsv", "a.txt"]),
        ),
        ("old-goal", &[("other", ""), ("a.txt", "old"), ("a.out", "old"), ("a.tsv", "new")], left(&["a.out", "a.tsv", "a.txt"])),
    ] {
        for (how, left) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, rules, files, &["a.out"])) {
            assert_eq!(left, made, "{name}, {how}");
        }
    }
    // So is one a target of the plan needs, where a rule for any name makes it. `all` is
    // made by none: nothing is there to make `all.gen` from.
    let rules = "all: b\n%.gen: %.txt\n\tcp $< $@\n%: %.gen\n\tcp $< $@\n";
    let files = [("b.txt", "old"), ("b.txt.gen", "new")];
    let made: Vec<(String, String)> = ["b", "b.txt", "b.txt.gen"].map(|f| (f.to_string(), "new".to_string())).into();
    for (how, left) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files("old-for-any-name", rules, &files, &["all"])) {
        assert_eq!(left, made, "for any name, {how}");
    }
}

/// A file `.SECONDARY` names is no reason to make again what needs it while it is
/// missing, and stays when it is made: `.SECONDARY` alone says so of every file. One
/// `.INTERMEDIATE` names goes once the build is done, also where the default goal asks
/// for it, and stays where the command line does. A pattern among the names of either is
/// no name of a file. The files are GNU Make 4.3's.
#[test]
fn secondary_files_stay_and_are_no_reason_to_build() {
    let chain = "all: out\nout: mid\n\tcp $< $@\nmid: a\n\tcp $< $@\n";
    let by_pattern = "all: a.out\n%.out: %.mid\n\tcp $< $@\n%.mid: %.in\n\tcp $< $@\n";
    let up_to_date = &[("a", "new"), ("out", "old")][..];
    let stale = &[("out", "old"), ("a", "new")][..];
    let one = &[("a", "new")][..];
    let of_pattern = &[("a.in", "new")][..];
    for (name, says, rules, files, goal, made) in [
        ("secondary", ".SECONDARY: mid", chain, up_to_date, "all", up_to_date),
        ("secondary-stale", ".SECONDARY: mid", chain, stale, "all", &[("a", "new"), ("mid", "new"), ("out", "new")]),
        ("secondary-goal", ".SECONDARY: mid", chain, up_to_date, "mid", &[("a", "new"), ("mid", "new"), ("out", "old")]),
        ("all-secondary", ".SECONDARY:", chain, up_to_date, "all", up_to_date),
        ("all-secondary-pattern", ".SECONDARY:", by_pattern, of_pattern, "all", &[("a.in", "new"), ("a.mid", "new"), ("a.out", "new")]),
        ("secondary-named-as-a-pattern", ".SECONDARY: %.mid", by_pattern, of_pattern, "all", &[("a.in", "new"), ("a.out", "new")]),
        ("intermediate", ".INTERMEDIATE: mid out", chain, one, "all", one),
        ("intermediate-goal", ".INTERMEDIATE: mid out", chain, one, "out", &[("a", "new"), ("out", "new")]),
        ("intermediate-named-as-a-pattern", ".INTERMEDIATE: %id", chain, one, "all", &[("a", "new"), ("mid", "new"), ("out", "new")]),
        ("intermediate-and-secondary", ".INTERMEDIATE: mid\n.SECONDARY: mid", chain, one, "all", &[("a", "new"), ("mid", "new"), ("out", "new")]),
    ] {
        let made: Vec<(String, String)> = made.iter().map(|(file, text)| (file.to_string(), text.to_string())).collect();
        let makefile = format!("{rules}{says}\n");
        for (how, left) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, &makefile, files, &[goal])) {
            assert_eq!(left, made, "{name}, {how}");
        }
    }
}

/// A rule for any name at all (`%: %.gen`) that stands under a switch gives a name one
/// more to be made from without end, and a plan that names such a target is written.
/// With the switch on it makes the file `all` names, which is of no kind the build knows by
/// how it ends, and not `all`, for which there is no such file.
#[test]
fn a_plan_is_written_with_a_rule_for_any_name_under_a_switch() {
    let dir = workdir("any-name-under-a-switch");
    let makefile = "X = false\nall: a.dat\nifeq ($(X),true)\n%: %.gen\n\tcp $< $@\nendif\n";
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    std::fs::write(dir.join("a.dat.gen"), "gen").unwrap();
    let planned = make_within(&dir, &["--regenerate", "--plan-only"], 30);
    let (ok, said) = planned.expect("the plan is not written after 30 seconds");
    assert!(ok, "{said}");
    for how in ["with the Makefile", "from the plan alone"] {
        let (ok, said) = make_within(&dir, &["all", "X=true"], 30).expect("building");
        assert!(ok, "{how}:\n{said}");
        assert_eq!(std::fs::read_to_string(dir.join("a.dat")).unwrap(), "gen", "{how}");
        assert!(!dir.join("all").exists(), "{how}");
        std::fs::remove_file(dir.join("a.dat")).unwrap();
        let _ = std::fs::remove_file(dir.join("Makefile"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// There is nothing to be done for a goal that is a file no rule makes, as GNU Make 4.3
/// says of it. A name nothing makes and that is no file is refused, and so is what an
/// option or a command of owlmake's own asks for: a folder `test` is not the
/// repository's QC.
#[test]
fn nothing_is_to_be_done_for_a_file_no_rule_makes() {
    let dir = workdir("no-rule-goal");
    std::fs::write(dir.join("Makefile"), "out.txt: in.txt\n\tcp $< $@\n").unwrap();
    std::fs::write(dir.join("in.txt"), "in\n").unwrap();
    std::fs::create_dir(dir.join("test")).unwrap();
    let (ok, said) = make_within(&dir, &["--regenerate", "--plan-only"], 30).expect("planning");
    assert!(ok, "{said}");
    let nothing = |name: &str| format!("nothing to be done for `{name}`");
    for how in ["with the Makefile", "from the plan alone"] {
        for (args, said_of) in [(&["in.txt", "out.txt"][..], "in.txt"), (&["./test"], "test")] {
            let (ok, said) = make_within(&dir, args, 30).expect("building");
            assert!(ok && said.contains(&nothing(said_of)), "`om make {args:?}` {how}:\n{said}");
        }
        assert!(std::fs::remove_file(dir.join("out.txt")).is_ok(), "`out.txt` {how}");
        for args in [&["absent.txt"][..], &["-a", "in.txt"]] {
            let (ok, said) = make_within(&dir, args, 30).expect("building");
            assert!(!ok && said.contains("no rule to make target"), "`om make {args:?}` {how}:\n{said}");
        }
        let test = std::process::Command::new(BIN).arg("test").current_dir(&dir).output().expect("running om");
        let said = String::from_utf8_lossy(&test.stderr);
        assert!(!test.status.success() && said.contains("no rule to make target `test`"), "`om test` {how}:\n{said}");
        let _ = std::fs::remove_file(dir.join("Makefile"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `MIR=true` on the command line of a repository that sets `MIR = true` itself changes
/// nothing: a mirror is made again where its rule says so. The files are GNU Make 4.3's.
#[test]
fn a_switch_given_the_value_it_has_makes_no_mirror_again() {
    let rules = |needs: &str| {
        format!(
            "MIR = true\nall: made\n.PHONY: all ph\nmade: mirror.txt\n\tcp $< $@\nifeq ($(MIR),true)\n\
             mirror.txt: {needs}\n\techo fetched > $@\nendif\nph:\n\t@:\n"
        )
    };
    let files = [("pin", "pin"), ("mirror.txt", "old"), ("made", "made")];
    let kept = [("made", "made"), ("mirror.txt", "old"), ("pin", "pin")];
    let fetched = [("made", "fetched\n"), ("mirror.txt", "fetched\n"), ("pin", "pin")];
    for (name, needs, made) in [("no-needs", "", kept), ("of-a-file", "pin", kept), ("of-a-phony", "ph", fetched)] {
        let made: Vec<(String, String)> = made.iter().map(|(file, text)| (file.to_string(), text.to_string())).collect();
        for args in [&["all"][..], &["all", "MIR=true"]] {
            for (how, left) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, &rules(needs), &files, args)) {
                assert_eq!(left, made, "{name}, {args:?}, {how}");
            }
        }
    }
}

/// A mirror that only a pattern rule makes, and makes in every build, goes once what
/// needs it is made. One that was there, that another rule names, that the caller asked
/// for or that `.PRECIOUS` covers stays. The files are GNU Make 4.3's.
#[test]
fn a_mirror_only_a_pattern_rule_makes_goes_when_the_build_is_done() {
    let rules = |more: &str| {
        format!(
            "all: n.txt\n%.txt: mirror/%.owl\n\tcp $< $@\nmirror/%.owl: mirror-%\n\tmkdir -p mirror\n\techo made > $@\n\
             mirror-n:\n\t@:\n.PHONY: all mirror-n\n{more}"
        )
    };
    let made = |files: &[&str]| -> Vec<(String, String)> {
        files.iter().map(|file| (file.to_string(), "made\n".to_string())).collect()
    };
    for (name, more, files, args, left) in [
        ("goes", "", &[][..], &["all"][..], &["n.txt"][..]),
        ("was-there", "", &[("mirror/n.owl", "old")], &["all"], &["mirror/n.owl", "n.txt"]),
        ("asked-for", "", &[], &["all", "mirror/n.owl"], &["mirror/n.owl", "n.txt"]),
        ("named", "other: mirror/n.owl\n\tcp $< $@\n", &[], &["all"], &["mirror/n.owl", "n.txt"]),
        ("precious", ".PRECIOUS: mirror/%.owl\n", &[], &["all"], &["mirror/n.owl", "n.txt"]),
    ] {
        for (how, there) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, &rules(more), files, args)) {
            assert_eq!(there, made(left), "{name}, {how}");
        }
    }
}

/// `mirror-<id>` runs its own recipe, and `mirror/<id>.owl` is made from what that leaves
/// when it is asked for: by a rule of the repository's own and by the standard one. The
/// files are GNU Make 4.3's.
#[test]
fn a_mirror_name_asked_for_puts_no_mirror_in_place() {
    let download = "all: a\nmirror-n: a\n\tmkdir -p tmp\n\techo ran >> log\n\tcp a tmp/mirror-n.owl\n.PHONY: all mirror-n\n";
    let own = "mirror/n.owl: mirror-n\n\tmkdir -p mirror\n\tcp tmp/mirror-n.owl $@\n";
    let standard = "TMPDIR = tmp\nmirror/%.owl: mirror-%\n\tmkdir -p mirror\n\tif cmp -s $(TMPDIR)/mirror-$*.owl $@; then echo same; \
                    else cp $(TMPDIR)/mirror-$*.owl $@; fi\n.PRECIOUS: mirror/%.owl\n";
    let (a, log, copy, mirror) = (("a", "a"), ("log", "ran\n"), ("tmp/mirror-n.owl", "a"), ("mirror/n.owl", "a"));
    for (kind, rule) in [("own", own), ("standard", standard)] {
        for (args, left) in [
            (&["mirror-n"][..], &[a, log, copy][..]),
            (&["mirror/n.owl"], &[a, log, mirror, copy]),
            (&["mirror-n", "mirror/n.owl"], &[a, log, mirror, copy]),
        ] {
            let left: Vec<(String, String)> = left.iter().map(|(file, text)| (file.to_string(), text.to_string())).collect();
            let name = format!("{kind}-{}", args.len());
            for (how, there) in
                ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(&name, &format!("{download}{rule}"), &[a], args))
            {
                assert_eq!(there, left, "{kind}, {args:?}, {how}");
            }
        }
    }
}

/// A mirror that a pattern rule makes from files, with `mirror-<id>` only made before it, is
/// a file on the way to another: it goes once that is made, and is not made again while
/// what needs it is newer than the files. The files are GNU Make 4.3's.
#[test]
fn a_mirror_made_from_files_is_a_file_like_any_other() {
    let rules = "all: n.txt\n%.txt: mirror/%.owl\n\tcp $< $@\nmirror/%.owl: %.src | mirror-%\n\tmkdir -p mirror\n\tcp $< $@\n\
                 mirror-n:\n\techo ran >> log\n.PHONY: all mirror-n\n";
    let (src, made, old) = (("n.src", "new"), ("n.txt", "new"), ("n.txt", "old"));
    for (name, files, left) in [
        ("mirror-of-files", &[src][..], &[("log", "ran\n"), src, made][..]),
        ("mirror-of-older-files", &[src, old], &[("log", "ran\n"), src, old]),
        ("mirror-of-newer-files", &[old, src], &[("log", "ran\n"), src, made]),
    ] {
        let left: Vec<(String, String)> = left.iter().map(|(file, text)| (file.to_string(), text.to_string())).collect();
        for (how, there) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, rules, files, &["all"])) {
            assert_eq!(there, left, "{name}, {how}");
        }
    }
}

/// A mirror that is not made leaves no folder that a build of its own rules would not: where
/// what it is made from is not there, where its recipe fails, and where a switch turned off
/// takes its rule. A rule that makes the folder makes it. The folders are GNU Make 4.3's.
#[test]
fn a_mirror_that_is_not_made_leaves_no_folder() {
    let module = "MIR = true\nIMPORTS = z\nimports/%_import.owl: mirror/%.owl\n\tcat $< > $@\n";
    let there = [("x.txt", "x"), ("imports/z_terms.txt", "z")];
    for (name, rules, args, is_left) in [
        ("folder-no-input", "mirror/z.owl: gone.txt\n\tcat $< > $@\n", &["mirror/z.owl"][..], false),
        ("folder-recipe-fails", "mirror/z.owl: x.txt\n\tfalse\n", &["imports/z_import.owl"], false),
        ("folder-of-a-rule", "mirror/z.owl: x.txt | mirror\n\tfalse\nmirror:\n\tmkdir -p $@\n", &["mirror/z.owl"], true),
        ("folder-no-rule", "ifeq ($(MIR),true)\nmirror/z.owl: x.txt\n\tcat $< > $@\nendif\n", &["MIR=false", "mirror/z.owl"], false),
    ] {
        let dir = workdir(name);
        for (file, text) in there {
            std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
            std::fs::write(dir.join(file), text).unwrap();
        }
        std::fs::write(dir.join("Makefile"), format!("{module}{rules}")).unwrap();
        let out = std::process::Command::new(BIN).arg("make").args(args).current_dir(&dir).output().unwrap();
        assert!(!out.status.success(), "{name}: the build makes no mirror and says that it did");
        assert_eq!(dir.join("mirror").exists(), is_left, "{name}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

/// The test of a recipe's `if` is its shell's to run where an ontology command follows,
/// so a run gives its variable another value: in a rule of any name, and in the one that
/// fetches a mirror and that another target needs.
#[test]
fn a_test_beside_an_ontology_command_is_answered_by_the_run() {
    let recipe = "if [ $(MIR) = true ]; then cp a.ofn b.ofn && robot convert -i b.ofn -o c.ofn; fi";
    let ontology = "Ontology(<http://x.org/a>)\n";
    let kept = |name: &str| (name.to_string(), "kept".to_string());
    for (name, rules) in [
        ("any-name", format!("all: fetched\nfetched:\n\t{recipe}\n.PHONY: all fetched\n")),
        (
            "mirror-name",
            format!(
                "all: c.txt mirror/n.owl\nc.txt: mirror-n\n\techo made > $@\nmirror/n.owl: mirror-n\n\
                 \tif [ $(MIR) = true ]; then cp c.ofn $@; fi\nmirror-n:\n\t{recipe}\n.PHONY: all mirror-n\n"
            ),
        ),
    ] {
        let makefile = format!("MIR = true\n{rules}");
        let files = [("a.ofn", ontology), ("c.ofn", "kept"), ("mirror/n.owl", "kept")];
        for (how, left) in
            ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, &makefile, &files, &["all", "MIR=false"]))
        {
            assert!(left.contains(&kept("c.ofn")) && left.contains(&kept("mirror/n.owl")), "{name}, {how}: {left:?}");
        }
        for (how, left) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, &makefile, &files, &["all"])) {
            assert!(!left.contains(&kept("c.ofn")), "{name}, {how}: {left:?}");
        }
    }
}

/// The recipe of a `mirror-<id>` runs for any target that needs the name, once in a
/// build, and the mirror is made from what it leaves. The files are GNU Make 4.3's.
#[test]
fn a_mirror_name_another_target_needs_runs_for_it() {
    let download = "mirror-n: n.src\n\tmkdir -p tmp\n\techo ran >> log\n\tcp $< tmp/$@.owl\n";
    let mirror = "mirror/%.owl: mirror-%\n\tmkdir -p mirror\n\tcp tmp/$<.owl $@\n";
    let phony = ".PHONY: all mirrors mirror-n\n.PRECIOUS: mirror/%.owl\n";
    let copy = "made.txt: mirror-n\n\tcp tmp/mirror-n.owl $@\n";
    let module = "imports/n_import.owl: mirror/n.owl\n\tmkdir -p imports\n\tcp $< $@\n";
    let src = ("n.src", "new");
    let staged = ("tmp/mirror-n.owl", "new");
    let ran = ("log", "ran\n");
    for (name, makefile, files, args, left) in [
        ("roll-up", format!("all: mirrors\nmirrors: mirror-n\n{mirror}{download}{phony}"), vec![src], &["all"][..], vec![ran, src, staged]),
        ("no-mirror", format!("all: made.txt\n{copy}{download}{phony}"), vec![src], &["all"], vec![ran, ("made.txt", "new"), src, staged]),
        (
            "once",
            format!("all: made.txt imports/n_import.owl\n{copy}{module}{mirror}{download}{phony}"),
            vec![src],
            &["all"],
            vec![("imports/n_import.owl", "new"), ran, ("made.txt", "new"), ("mirror/n.owl", "new"), src, staged],
        ),
        (
            "kept",
            format!("MIR = true\nall: made.txt\n{copy}ifeq ($(MIR),true)\n{mirror}{download}endif\n{phony}"),
            vec![src, ("tmp/mirror-n.owl", "old")],
            &["all", "MIR=false"],
            vec![("made.txt", "old"), src, ("tmp/mirror-n.owl", "old")],
        ),
    ] {
        let left: Vec<(String, String)> = left.iter().map(|(file, text)| (file.to_string(), text.to_string())).collect();
        for (how, there) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, &makefile, &files, args)) {
            assert_eq!(there, left, "{name}, {how}");
        }
    }
}

/// No pattern rule is for a phony name, and nothing is to be done for one that has no
/// rule: as a goal, as a prerequisite and as the default goal's only one. The files are
/// GNU Make 4.3's.
#[test]
fn no_pattern_rule_is_for_a_phony_name() {
    let rules = "get-%: n.src\n\tcp n.src $@.txt\n.PHONY: get-n\n";
    for (name, first, args, made) in [
        ("only-one", "all: get-n\n", &[][..], &[][..]),
        ("beside-another", "all: get-n get-k\n", &["all"], &["get-k.txt"]),
        ("asked-for", "all: n.src\n", &["get-n"], &[]),
        ("needed-by-a-file", "all: out\nout: get-n\n\tcp n.src $@\n", &["all"], &["out"]),
        ("needs-of-its-own", "all: get-n\nget-n: a\na:\n\tcp n.src $@\n", &["all"], &["a"]),
        ("needed-by-a-pattern-rule", "all: n.out\n%.out: get-%\n\tcp n.src $@\n", &["all"], &["n.out"]),
    ] {
        let mut left: Vec<(String, String)> = made.iter().chain(&["n.src"]).map(|file| (file.to_string(), "n".to_string())).collect();
        left.sort();
        for (how, there) in
            ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, &format!("{first}{rules}"), &[("n.src", "n")], args))
        {
            assert_eq!(there, left, "{name}, {how}");
        }
    }
}

/// A build given no goal makes what the first rule's recipe makes where that does
/// nothing but run make.
#[test]
fn a_first_rule_that_only_runs_make_has_what_it_makes_built() {
    let makefile = "all: b\n\t$(MAKE) out\n\t$(MAKE) two\nout: a\n\tcp $< $@\ntwo: a\n\tcp $< $@\nb: a\n\tcp $< $@\n";
    let made: Vec<(String, String)> = ["a", "b", "out", "two"].map(|file| (file.to_string(), "a".to_string())).into();
    for (how, left) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files("only-runs-make", makefile, &[("a", "a")], &[])) {
        assert_eq!(left, made, "{how}");
    }
}

/// A `.IGNORE` that names no target is `-i` for the whole run, and so for a make a recipe
/// starts over another Makefile, which says nothing of it. As GNU Make 4.3 builds the same.
#[test]
fn a_make_over_another_makefile_is_told_to_go_on_past_errors() {
    let dir = workdir("ignore-told");
    let makefile = "out.txt:\n\t$(MAKE) -C sub made.txt\n\tcat sub/made.txt > $@\n";
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/Makefile"), "made.txt:\n\tfalse\n\tfalse && echo never > $@\n\techo made > $@\n").unwrap();
    std::fs::write(dir.join("Makefile"), format!(".IGNORE:\n{makefile}")).unwrap();
    let (planned, said) = make_within(&dir, &["--regenerate", "--plan-only"], 60).expect("planning");
    assert!(planned, "{said}");
    for how in ["with the Makefile", "from the plan alone"] {
        let (ok, said) = make_within(&dir, &["out.txt"], 60).expect("building");
        assert!(ok, "{how}: {said}");
        assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap(), "made\n", "{how}: {said}");
        for made in ["Makefile", "out.txt", "sub/made.txt"] {
            std::fs::remove_file(dir.join(made)).unwrap_or_default();
        }
    }
    // Without it both makes stop at the line that fails.
    let _ = std::fs::remove_file(dir.join("owlmake.yaml"));
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    assert!(!make_within(&dir, &["out.txt"], 60).expect("building").0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// make starts `pwd` itself, and the program names the folder a build runs in and not the
/// link that led there. As GNU Make 4.3 with GNU coreutils.
#[cfg(unix)]
#[test]
fn a_folder_reached_by_a_link_is_named_as_make_names_it() {
    let dir = workdir("pwd-by-a-link").canonicalize().unwrap();
    std::fs::create_dir_all(dir.join("there")).unwrap();
    std::os::unix::fs::symlink("there", dir.join("link")).unwrap();
    std::fs::write(dir.join("there/Makefile"), "out.txt:\n\techo '$(shell pwd)' '$(shell cd . && pwd)' > $@\n").unwrap();
    let line = format!("cd '{}' && '{}' make out.txt && cat out.txt", dir.join("link").display(), env!("CARGO_BIN_EXE_om"));
    let ran = std::process::Command::new("sh").args(["-c", &line]).output().unwrap();
    let there = dir.join("there").display().to_string();
    let link = dir.join("link").display().to_string();
    let said = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(String::from_utf8_lossy(&ran.stdout).lines().last(), Some(format!("{there} {link}").as_str()), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A make a recipe starts reads no ontology: it is given its targets and options and
/// nothing else, and what an ontology command of the recipe hands on is written for it
/// nowhere.
#[test]
fn a_make_is_handed_no_ontology() {
    let dir = workdir("make-is-handed-no-ontology");
    std::fs::write(dir.join("a.ofn"), "Ontology(<http://example.org/a.owl>)\n").unwrap();
    std::fs::write(dir.join("catalog-v001.xml"), "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"/>\n").unwrap();
    let makefile = "ROBOT = robot --catalog catalog-v001.xml\nout.ofn: a.ofn\n\t$(MAKE) b.txt\n\t$(ROBOT) merge -i $< -o $@\n\
                    \t$(MAKE) c.txt\nb.txt c.txt:\n\tls -A .owlmake-odk-tmp > $@ || true\n";
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    for how in ["with the Makefile", "from the plan alone"] {
        let (ok, said) = make_within(&dir, &["--regenerate", "out.ofn"][usize::from(how != "with the Makefile")..], 60).expect("building");
        assert!(ok, "{how}: {said}");
        assert!(!said.contains("make-chain-in"), "{how}: an ontology was written for the make:\n{said}");
        for file in ["b.txt", "c.txt"] {
            assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(), "", "{how}: {file}");
        }
        for file in ["out.ofn", "b.txt", "c.txt"] {
            std::fs::remove_file(dir.join(file)).unwrap();
        }
        let _ = std::fs::remove_file(dir.join("Makefile"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An intermediate behind a missing one is no reason to make a target that is newer than
/// all of them, though it is older than what it is made from itself. One the target
/// needs itself is. The files are GNU Make 4.3's.
#[test]
fn an_old_intermediate_behind_a_missing_one_is_no_reason_to_build() {
    let rules = "all: out\n.PHONY: all\n.INTERMEDIATE: mid low\nout: mid\n\tcp $< $@\nmid: low\n\tcp $< $@\nlow: src\n\tcp $< $@\n";
    for (name, files, made) in [
        ("behind-a-missing-one", &["low", "src", "out"][..], &[("low", "low"), ("out", "out"), ("src", "src")][..]),
        ("behind-a-missing-one-newer", &["low", "out", "src"], &[("low", "src"), ("out", "src"), ("src", "src")]),
        ("needed-itself", &["src", "mid", "low", "out"], &[("low", "low"), ("mid", "low"), ("out", "low"), ("src", "src")]),
    ] {
        let files: Vec<(&str, &str)> = files.iter().map(|file| (*file, *file)).collect();
        let made: Vec<(String, String)> = made.iter().map(|(file, text)| (file.to_string(), text.to_string())).collect();
        for (how, left) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, rules, &files, &["all"])) {
            assert_eq!(left, made, "{name}, {how}");
        }
    }
}

/// `$?` is the prerequisites that are newer than the target as its recipe is about to
/// run: all of them where the target is not there or is made under `-B`, each once, and
/// always a phony one and one that names no file. The texts are GNU Make 4.3's.
#[test]
fn newer_prerequisites_are_told_when_the_recipe_runs() {
    let rules = "all: out\n.PHONY: all ph\nout: a b a none ph | c\n\t@echo \"[$?]\" >> $@\n\t@echo \"[$?]\" >> $@\nph none c:\n\t@:\n";
    let plain = "all: out\n.PHONY: all\nout: a b\n\tcat $? >> $@\n";
    let by_pattern = "all: x.o\n.PHONY: all\n%.o: %.c $(wildcard *.h)\n\techo \"$?\" >> $@\n";
    for (name, makefile, files, args, file, made) in [
        ("missing", rules, &[("a", ""), ("b", "")][..], &["all"][..], "out", "[a b none ph]\n[a b none ph]\n"),
        ("one-newer", rules, &[("a", ""), ("out", ""), ("b", "")], &["all"], "out", "[b none ph]\n[b none ph]\n"),
        ("one-newer-read", plain, &[("a", "a"), ("out", "out "), ("b", "b")], &["all"], "out", "out b"),
        ("none-newer", plain, &[("a", "a"), ("b", "b"), ("out", "out ")], &["all"], "out", "out "),
        ("all-again", plain, &[("a", "a"), ("b", "b"), ("out", "out ")], &["-B", "all"], "out", "out ab"),
        ("assumed-new", plain, &[("a", "a"), ("b", "b"), ("out", "out ")], &["-W", "b", "all"], "out", "out b"),
        ("listed", by_pattern, &[("a.h", ""), ("x.c", ""), ("x.o", ""), ("b.h", "")], &["all"], "x.o", "b.h\n"),
        ("goal", by_pattern, &[("a.h", ""), ("y.c", ""), ("y.o", ""), ("b.h", "")], &["y.o"], "y.o", "b.h\n"),
    ] {
        for (how, left) in ["with the Makefile", "from the plan alone"].iter().zip(left_of_dated_files(name, makefile, files, args)) {
            let text = left.iter().find(|(name, _)| name == file).map(|(_, text)| text.as_str());
            assert_eq!(text, Some(made), "{name}, {how}: {left:?}");
        }
    }
}

/// A function of what `date` prints is a function of the time the build runs at, which
/// `CLOCK=` names here as no option of GNU Make does.
#[test]
fn a_function_of_a_date_is_one_of_the_time_the_build_runs() {
    let dir = workdir("function-of-a-date");
    let makefile = "D = $(shell date +%Y-%m-%d)\nT = $(shell date +'%d:%m:%Y %H:%M')\nout.txt:\n\
                    \techo \"$(subst -,,$(D)) $(subst -,/,$(D)) $(words $(T)) $(lastword $(T))\" > $@\n\
                    \techo \"$(subst 0,o,$(D)) $(basename x-$(D).owl) $(foreach t,$(T),<$(t)>)\" >> $@\n";
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    let (ok, said) = make_within(&dir, &["--regenerate", "--plan-only"], 30).expect("planning");
    assert!(ok, "{said}");
    for how in ["with the Makefile", "from the plan alone"] {
        let (ok, said) = make_within(&dir, &["out.txt", "CLOCK=2020-01-02T03:04"], 30).expect("building");
        assert!(ok, "{how}:\n{said}");
        let made = std::fs::read_to_string(dir.join("out.txt")).unwrap();
        let of_that_time = "20200102 2020/01/02 2 03:04\n2o2o-o1-o2 x-2020-01-02 <02:01:2020> <03:04>\n";
        assert_eq!(made, of_that_time, "{how}");
        std::fs::remove_file(dir.join("out.txt")).unwrap();
        let _ = std::fs::remove_file(dir.join("Makefile"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The `%` of a date's format is none of a pattern's, wherever the date stands in a name.
/// `CLOCK=` names the time here, as no option of GNU Make does; the files are the ones
/// GNU Make 4.3 leaves for the day it runs on.
#[test]
fn the_percent_of_a_dates_format_is_none_of_a_patterns() {
    let cases = [
        ("alone", "r-$(D).txt: a\n\techo \"$@ $^\" > $@\nall: r-$(D).txt\n", "r-20200102.txt a", &["all", "r-20200102.txt"][..]),
        (
            "before-the-pattern",
            "$(D)-%.txt: %.in\n\techo \"$@ $^\" > $@\nall: $(D)-x.txt\n",
            "20200102-x.txt x.in",
            &["20200102-x.txt", "20200102-{stem}.txt", "all"],
        ),
        (
            "of-a-pattern-rule",
            "%.txt: r-$(D).in %.in\n\techo \"$@ $^\" > $@\nr-%.in: a\n\tcp a $@\nall: x.txt\n",
            "x.txt r-20200102.in x.in",
            &["all", "r-20200102.in", "r-{stem}.in", "x.txt", "{stem}.txt"],
        ),
        (
            "static",
            "x-$(D).txt: %-$(D).txt: %.in\n\techo \"$@ $^\" > $@\nall: x-$(D).txt\n",
            "x-20200102.txt x.in",
            &["all", "x-20200102.txt"],
        ),
    ];
    let clock = "CLOCK=2020-01-02T03:04";
    for (name, rules, made, targets) in cases {
        let makefile = format!(".DEFAULT_GOAL = all\nD = $(shell date +%Y%m%d)\n{rules}");
        let file = made.split(' ').next().unwrap();
        let mut left: Vec<(String, String)> =
            vec![("a".into(), "a".into()), ("x.in".into(), "x".into()), (file.into(), format!("{made}\n"))];
        left.sort();
        for (how, there) in ["with the Makefile", "from the plan alone"]
            .iter()
            .zip(left_of_dated_files(name, &makefile, &[("a", "a"), ("x.in", "x")], &["all", clock]))
        {
            assert_eq!(there, left, "{name}, {how}");
        }
        let dir = workdir(name);
        for (file, text) in [("Makefile", makefile.as_str()), ("a", "a"), ("x.in", "x")] {
            std::fs::write(dir.join(file), text).unwrap();
        }
        let listed = std::process::Command::new(BIN).args(["make", "--list-targets", clock]).current_dir(&dir).output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(String::from_utf8_lossy(&listed.stdout).lines().collect::<Vec<_>>(), targets, "{name}");
    }
}

/// A prerequisite with a wildcard that names no file is a file of that name, as it is
/// for GNU Make 4.3: what needs it fails, and nothing else does.
#[test]
fn a_wildcard_that_names_no_file_is_a_prerequisite_that_is_not_there() {
    let dir = workdir("wildcard-of-nothing");
    std::fs::write(dir.join("Makefile"), "out.txt: in.txt *.none\n\tcp $< $@\nother.txt: in.txt\n\tcp $< $@\n").unwrap();
    std::fs::write(dir.join("in.txt"), "in\n").unwrap();
    let (ok, said) = make_within(&dir, &["--regenerate", "--plan-only"], 30).expect("planning");
    assert!(ok, "{said}");
    for how in ["with the Makefile", "from the plan alone"] {
        let (ok, said) = make_within(&dir, &["out.txt"], 30).expect("building");
        assert!(!ok && said.contains("no rule to make target `*.none`, needed by `out.txt`"), "{how}:\n{said}");
        assert!(!dir.join("out.txt").exists(), "{how}");
        let (ok, said) = make_within(&dir, &["other.txt"], 30).expect("building");
        assert!(ok && std::fs::remove_file(dir.join("other.txt")).is_ok(), "{how}:\n{said}");
        let _ = std::fs::remove_file(dir.join("Makefile"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name no rule makes is looked for when its turn comes, since the recipe of a goal
/// before it may write the file. What comes before one that is not there is made, and
/// under `-k` what comes after it too. As GNU Make 4.3 has it.
#[test]
fn a_goal_may_be_a_file_that_a_goal_before_it_writes() {
    let makefile = "a.out:\n\techo a | tee log.txt > $@\nb.out:\n\techo b > $@\n";
    for (name, args, ok, made) in [
        ("written", &["a.out", "log.txt"][..], true, &["a.out", "log.txt"][..]),
        ("not-yet", &["log.txt", "a.out"], false, &[]),
        ("absent", &["a.out", "absent.txt", "b.out"], false, &["a.out", "log.txt"]),
        ("absent-and-going-on", &["-k", "absent.txt", "a.out"], false, &["a.out", "log.txt"]),
    ] {
        let dir = workdir(&format!("goal-in-its-turn-{name}"));
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        let (planned, said) = make_within(&dir, &["--regenerate", "--plan-only"], 30).expect("planning");
        assert!(planned, "{said}");
        for how in ["with the Makefile", "from the plan alone"] {
            let (built, said) = make_within(&dir, args, 30).expect("building");
            assert_eq!(built, ok, "`om make {args:?}` {how}:\n{said}");
            assert!(ok || said.contains("no rule to make target"), "`om make {args:?}` {how}:\n{said}");
            for file in ["a.out", "b.out", "log.txt"] {
                let there = std::fs::remove_file(dir.join(file)).is_ok();
                assert_eq!(there, made.contains(&file), "`{file}` after `om make {args:?}` {how}:\n{said}");
            }
            let _ = std::fs::remove_file(dir.join("Makefile"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A target whose build fails is not built again in that run, and nothing that
/// needs it is built either: the file of its name on disk is not this run's,
/// however much newer than what needs it. As GNU Make 4.3 builds `all` here, with
/// and without `-k`: `No rule to make target 'input.txt', needed by
/// 'product.owl'`, the build fails, and `product.obo` is left as it was though
/// the `product.owl` beside it is newer. The same with two jobs, and from the
/// plan alone.
#[test]
fn a_target_that_needs_one_that_failed_is_not_remade() {
    use std::time::{Duration, SystemTime};
    let makefile = "all: product.owl product.obo\n\n\
                    product.owl: input.txt\n\tcp input.txt product.owl\n\n\
                    product.obo: product.owl\n\tcp product.owl product.obo\n";
    // A release made before: `product.owl` is newer than `product.obo`, and
    // `input.txt` is gone.
    let lay_out = |dir: &Path| {
        let dated = |file: &str, text: &str, age: u64| {
            std::fs::write(dir.join(file), text).unwrap();
            let file = std::fs::File::options().write(true).open(dir.join(file)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        };
        dated("product.obo", "old obo\n", 7200);
        dated("product.owl", "stale owl\n", 3600);
    };
    let runs: [&[&str]; 4] = [&["all"], &["-k", "all"], &["-j2", "all"], &["-j2", "-k", "all"]];
    for args in runs {
        let case = args.join(" ");
        for plan_alone in [false, true] {
            let case = format!("`om make {case}`{}", if plan_alone { " from the plan alone" } else { "" });
            let dir = workdir(&format!("needs-failed-{}-{plan_alone}", args.join("").replace('-', "")));
            std::fs::write(dir.join("Makefile"), makefile).unwrap();
            if plan_alone {
                let wrote = std::process::Command::new(BIN)
                    .args(["make", "--plan-only", "--regenerate"])
                    .current_dir(&dir)
                    .output()
                    .expect("running om");
                assert!(wrote.status.success(), "{case}: writing the plan failed:\n{}", String::from_utf8_lossy(&wrote.stderr));
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            lay_out(&dir);
            let (ok, err) =
                make_within(&dir, args, 30).unwrap_or_else(|| panic!("{case}: the build was still running after 30 seconds"));
            assert!(!ok, "{case}: the build succeeded:\n{err}");
            assert!(
                err.contains("no rule to make target `input.txt`, needed by `product.owl`"),
                "{case}: the failure is not named:\n{err}"
            );
            assert_eq!(
                std::fs::read_to_string(dir.join("product.obo")).unwrap(),
                "old obo\n",
                "{case}: `product.obo` was made from a `product.owl` this run failed to make:\n{err}"
            );
            // Without `-k` the run ends there, as make's does; with it, the run comes
            // to `product.obo` and says why it is not made.
            let why = match args.contains(&"-k") {
                true => "`product.owl` failed earlier in this run",
                false => "make: stopping here",
            };
            assert!(err.contains(why), "{case}: the build does not say why `product.obo` is not made:\n{err}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// A command that opens the edit file reads the modules that file imports, which no rule
/// says. A file made by one after a module is made in the sequence of the run is made of that
/// module, and not of the one there was, with two jobs as with one. So is one made by a line
/// that names the command only as it runs.
#[test]
fn a_file_made_from_the_edit_file_has_the_modules_of_the_run() {
    let makefile = |robot: &str| {
        format!(
            "ONT = x\nSRC = x-edit.ofn\nIMPORTS = a\nASSETS = first.owl merged.ofn\nexport R = ../bin/robot\n\n\
             first.owl: imports/a_import.owl\n\tcp imports/a_import.owl first.owl\n\n\
             merged.ofn: x-edit.ofn\n\t{robot} merge -i x-edit.ofn -o merged.ofn\n\n\
             imports/a_import.owl: mirror/a.owl\n\tsleep 1\n\tcat mirror/a.owl > imports/a_import.owl\n"
        )
    };
    let module = |class: &str| {
        format!("Ontology(<http://example.org/imports/a_import.owl>\nDeclaration(Class(<http://example.org/{class}>))\n)\n")
    };
    for (jobs, robot) in [("-j1", "robot"), ("-j2", "robot"), ("-j1", "$$R"), ("-j2", "$$R")] {
        let dir = workdir(&format!("modules-of-the-run{jobs}-{}", robot.trim_start_matches('$')));
        std::fs::create_dir(dir.join("imports")).unwrap();
        std::fs::create_dir(dir.join("mirror")).unwrap();
        for (file, text) in [
            ("Makefile", makefile(robot)),
            ("x-edit.ofn", "Ontology(<http://example.org/x.owl>\nImport(<http://example.org/imports/a_import.owl>)\n)\n".to_string()),
            (
                "catalog-v001.xml",
                "<?xml version=\"1.0\"?>\n<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
                 <uri name=\"http://example.org/imports/a_import.owl\" uri=\"imports/a_import.owl\"/>\n</catalog>\n"
                    .to_string(),
            ),
            ("imports/a_import.owl", module("Old")),
        ] {
            std::fs::write(dir.join(file), text).unwrap();
        }
        let old = std::fs::File::options().write(true).open(dir.join("imports/a_import.owl")).unwrap();
        old.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
        std::fs::write(dir.join("mirror/a.owl"), module("New")).unwrap();
        let (ok, said) = make_within(&dir, &[jobs, "first.owl", "merged.ofn"], 60).expect("building");
        assert!(ok, "{robot} {jobs}:\n{said}");
        let merged = std::fs::read_to_string(dir.join("merged.ofn")).unwrap();
        let is_of_the_run = merged.contains("example.org/New") && !merged.contains("example.org/Old");
        assert!(is_of_the_run, "{robot} {jobs}:\n{merged}\n{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Two targets that share a prerequisite whose recipe fails: under `-k` the
/// first fails for want of it, and the second is not made from the file of its
/// name on disk either, with one job or two, and from the plan alone. As GNU
/// Make 4.3 builds `-k ex.owl ex.obo` here: both are `not remade because of
/// errors`, and both files are left as they were.
#[test]
fn targets_that_share_a_failed_prerequisite_are_not_remade() {
    use std::time::{Duration, SystemTime};
    let makefile = "ex.owl: shared.ofn\n\trobot convert -i shared.ofn -o ex.owl\n\n\
                    ex.obo: shared.ofn\n\trobot convert -i shared.ofn --check false -o ex.obo\n\n\
                    shared.ofn: src.ofn\n\tfalse\n";
    let ontology = |iri: &str| format!("Ontology(<http://example.org/{iri}>\nDeclaration(Class(<http://example.org/A>))\n)\n");
    for jobs in ["-j1", "-j2"] {
        for plan_alone in [false, true] {
            let case = format!("{jobs}{}", if plan_alone { " from the plan alone" } else { "" });
            let dir = workdir(&format!("share-failed{jobs}-{plan_alone}"));
            std::fs::write(dir.join("Makefile"), makefile).unwrap();
            if plan_alone {
                let wrote = std::process::Command::new(BIN)
                    .args(["make", "--plan-only", "--regenerate"])
                    .current_dir(&dir)
                    .output()
                    .expect("running om");
                assert!(wrote.status.success(), "{case}: writing the plan failed:\n{}", String::from_utf8_lossy(&wrote.stderr));
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            // A release made before, whose source has changed since.
            let dated = |file: &str, text: &str, age: u64| {
                std::fs::write(dir.join(file), text).unwrap();
                let file = std::fs::File::options().write(true).open(dir.join(file)).unwrap();
                file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
            };
            dated("ex.owl", "old owl\n", 7200);
            dated("ex.obo", "old obo\n", 7200);
            dated("shared.ofn", &ontology("stale.owl"), 3600);
            dated("src.ofn", &ontology("src.owl"), 0);
            let (ok, err) = make_within(&dir, &[jobs, "-k", "ex.owl", "ex.obo"], 30)
                .unwrap_or_else(|| panic!("{case}: the build was still running after 30 seconds"));
            assert!(!ok, "{case}: the build succeeded:\n{err}");
            for (file, old) in [("ex.owl", "old owl\n"), ("ex.obo", "old obo\n")] {
                assert_eq!(
                    std::fs::read_to_string(dir.join(file)).unwrap(),
                    old,
                    "{case}: `{file}` was made from a `shared.ofn` this run failed to make:\n{err}"
                );
            }
            assert!(
                err.contains("`shared.ofn` failed earlier in this run"),
                "{case}: the build does not say why the second target is not made:\n{err}"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// An ontology with one labelled class, in RDF/XML.
const A_OWL: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns="http://example.org/a#"
     xml:base="http://example.org/a"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
    <owl:Ontology rdf:about="http://example.org/a.owl"/>
    <owl:Class rdf:about="http://example.org/a#A">
        <rdfs:label>a thing</rdfs:label>
    </owl:Class>
</rdf:RDF>
"#;

/// A command the recipe lets fail (`cmd || true`) is one command: the first of
/// its steps to fail ends it, nothing it had still to do is done, its target
/// included, and the build goes on. A command whose input is missing fails for
/// want of it, on the first line or a later one, and one whose input is there
/// writes what it names. The commands of a list (`a && b || true`) are one that
/// may fail: where the first fails, the second does not run and the build goes
/// on. The same from the plan alone, with the Makefile gone.
///
/// As GNU Make 4.3 builds each goal with ROBOT 1.9.8 (odkfull v1.6) and ROBOT
/// 1.9.10 (odklite v1.6.1), which agree, three runs each, and c36 to c42 with
/// the second alone: whether the build succeeds, and the files it leaves.
#[test]
fn a_command_that_may_fail_fails_whole_and_the_build_goes_on() {
    let makefile = "\
c20.owl: a.owl
\trobot merge -i a.owl -i missing.owl -o $@ || true
c26.owl:
\trobot convert -i missing.owl -o $@ || true
c27.owl:
\trobot convert -i a.owl -o $@ || true
c28.owl: a.owl
\trobot merge -i a.owl -o $@ || true
c30.owl: a.owl
\trobot convert -i a.owl -o $@
\trobot convert -i missing.owl -o other30.owl || true
c31.owl: a.owl
\trobot merge -i a.owl -o $@ || true
\trobot annotate -i $@ --version-iri http://example.org/v1.owl -o $@
c32.owl: a.owl
\trobot merge -i a.owl -i missing.owl -o $@ || true
\trobot annotate -i $@ --version-iri http://example.org/v1.owl -o $@
c33.owl: a.owl
\trobot convert -i a.owl -o tmp33.owl && robot convert -i missing.owl -o $@ || true
c34.owl: a.owl
\trobot merge -i a.owl -i missing.owl -o tmp34.owl || true
\trobot convert -i a.owl -o $@ || true
c35.owl: a.owl
\trobot convert -i a.owl -o $@.tmp.owl
\trobot query -i $@.tmp.owl -q missing.sparql $@.tsv 2>/dev/null || true
\trobot convert -i $@.tmp.owl -o $@
c36.owl:
\trobot convert -i missing.owl -o tmp36.owl && robot convert -i a.owl -o $@ || true
c37.owl: a.owl
\trobot convert -i a.owl -o tmp37.owl && robot merge -i tmp37.owl -i missing.owl -o $@ || true
c38.owl: a.owl
\trobot convert -i a.owl -o $@ && robot convert -i missing.owl -o other38.owl || true
c39.owl: a.owl
\tmkdir none/d39 && robot convert -i a.owl -o $@ || true
c40.owl: a.owl
\trobot convert -i a.owl -o $@
\trobot convert -i missing.owl -o one40.owl && robot convert -i a.owl -o two40.owl || true
c42.owl: a.owl
\trobot convert -i missing.owl -o tmp42.owl && mv tmp42.owl $@ || true
\trobot convert -i a.owl -o $@
";
    // (goal, whether the build succeeds, the files it leaves besides its inputs)
    let cases: [(&str, bool, &[&str]); 16] = [
        ("c20.owl", true, &[]),
        ("c26.owl", true, &[]),
        ("c27.owl", true, &["c27.owl"]),
        ("c28.owl", true, &["c28.owl"]),
        ("c30.owl", true, &["c30.owl"]),
        ("c31.owl", true, &["c31.owl"]),
        ("c32.owl", false, &[]),
        ("c33.owl", true, &["tmp33.owl"]),
        ("c34.owl", true, &["c34.owl"]),
        ("c35.owl", true, &["c35.owl", "c35.owl.tmp.owl"]),
        ("c36.owl", true, &[]),
        ("c37.owl", true, &["tmp37.owl"]),
        ("c38.owl", true, &["c38.owl"]),
        ("c39.owl", true, &[]),
        ("c40.owl", true, &["c40.owl"]),
        ("c42.owl", true, &["c42.owl"]),
    ];
    let left = |dir: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !matches!(n.as_str(), "a.owl" | "Makefile" | "owlmake.yaml") && !n.starts_with('.'))
            .collect();
        names.sort();
        names
    };
    for (goal, succeeds, leaves) in cases {
        let dir = workdir(&format!("may-fail-{goal}"));
        std::fs::write(dir.join("a.owl"), A_OWL).unwrap();
        let (ok, err) = make_from_makefile(&dir, makefile, &[goal]);
        assert_eq!(ok, succeeds, "`{goal}`: the build succeeded: {ok}, where make's succeeds: {succeeds}\n{err}");
        assert_eq!(left(&dir), leaves, "`{goal}`: the build left other files than make does\n{err}");
        for made in leaves.iter().filter(|f| f.ends_with(".owl")) {
            let text = std::fs::read_to_string(dir.join(made)).unwrap();
            assert!(text.contains("http://example.org/a#A"), "`{goal}`: {made} is not the ontology:\n{text}");
        }

        // The plan alone: written from the Makefile, which then goes.
        let plan_only = workdir(&format!("may-fail-plan-{goal}"));
        std::fs::write(plan_only.join("a.owl"), A_OWL).unwrap();
        std::fs::write(plan_only.join("Makefile"), makefile).unwrap();
        let wrote = std::process::Command::new(BIN)
            .args(["make", "--plan-only", "--regenerate"])
            .current_dir(&plan_only)
            .output()
            .expect("running om");
        assert!(wrote.status.success(), "writing the plan failed:\n{}", String::from_utf8_lossy(&wrote.stderr));
        std::fs::remove_file(plan_only.join("Makefile")).unwrap();
        let out = std::process::Command::new(BIN)
            .args(["make", goal])
            .current_dir(&plan_only)
            .output()
            .expect("running om");
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.success(), succeeds, "`{goal}` from the plan alone: the build succeeded: {}\n{err}", out.status.success());
        assert_eq!(left(&plan_only), leaves, "`{goal}` from the plan alone: the build left other files than make does\n{err}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&plan_only);
    }
}

/// An ontology command whose input is not there fails its target and writes
/// nothing, wherever it stands in its recipe and whatever else the rule needs:
/// after a command that makes no file, and in an `if`. As GNU Make 4.3 builds
/// each goal with ROBOT 1.9.10 (odklite v1.6.1), from the Makefile and from the
/// plan alone.
#[test]
fn an_ontology_command_whose_input_is_not_there_writes_nothing() {
    let makefile = "\
after-a-folder.owl:
\tmkdir d && robot convert -i missing.owl -o $@
in-an-if.owl: a.owl
\tif [ -f a.owl ]; then robot convert -i missing.owl -o $@; fi
in-an-else.owl: a.owl
\tif [ -f missing.owl ]; then echo there; else robot merge -i missing.owl -i a.owl -o $@; fi
";
    for goal in ["after-a-folder.owl", "in-an-if.owl", "in-an-else.owl"] {
        let dir = workdir(&format!("absent-input-{goal}"));
        std::fs::write(dir.join("a.owl"), A_OWL).unwrap();
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        for from in ["the Makefile", "the plan alone"] {
            if from == "the plan alone" {
                let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
                assert!(wrote, "writing the plan failed:\n{err}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
                let _ = std::fs::remove_dir_all(dir.join("d"));
            }
            let (ok, err) = make_within(&dir, &[goal], 60).expect("a build that ends");
            assert!(!ok, "`{goal}` from {from}: the build succeeded\n{err}");
            assert!(!dir.join(goal).exists(), "`{goal}` from {from}: the target was written\n{err}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The command after an `||` answers for the list before it and for nothing
/// else: where an earlier line of the recipe fails, make stops there and runs
/// neither. Its own failure is the line's. As GNU Make 4.3 builds each goal
/// with ROBOT 1.9.10 (odklite v1.6.1), from the Makefile and from the plan
/// alone: the build fails, and leaves these files.
#[test]
fn a_command_after_or_answers_for_no_line_before_its_own() {
    let makefile = "\
shell.txt:
\tfalse
\ttest -f nosuch || echo caught > $@
ontology.owl: a.owl
\trobot convert -i missing.owl -o $@
\ttest -f nosuch || echo caught > side.txt
in-an-if.txt:
\tif [ -f a.owl ]; then false; fi
\ttest -f nosuch || echo caught > $@
raised.txt:
\ttest -f nosuch || { echo caught > $@ && false; }
";
    let cases: [(&str, &[&str]); 4] =
        [("shell.txt", &[]), ("ontology.owl", &[]), ("in-an-if.txt", &[]), ("raised.txt", &["raised.txt"])];
    for (goal, leaves) in cases {
        let dir = workdir(&format!("or-else-{goal}"));
        std::fs::write(dir.join("a.owl"), A_OWL).unwrap();
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        for from in ["the Makefile", "the plan alone"] {
            if from == "the plan alone" {
                let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
                assert!(wrote, "writing the plan failed:\n{err}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            let (ok, err) = make_within(&dir, &[goal], 60).expect("a build that ends");
            assert!(!ok, "`{goal}` from {from}: the build succeeded\n{err}");
            for file in ["shell.txt", "ontology.owl", "side.txt", "in-an-if.txt", "raised.txt"] {
                let left = dir.join(file).exists();
                assert_eq!(left, leaves.contains(&file), "`{goal}` from {from}: {file} left: {left}\n{err}");
                let _ = std::fs::remove_file(dir.join(file));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What a line of commands with `;` between them comes to is its last command's
/// to say, and an `exit` ends the line's shell wherever it stands. As GNU Make 4.3
/// builds each goal with ROBOT 1.9.10 (odklite v1.6.1), from the Makefile and
/// from the plan alone: the build fails, and leaves these files.
#[test]
fn a_line_with_semicolons_fails_where_its_last_command_does() {
    let makefile = "\
last.txt:
\techo made > $@ ; false
\techo late > side.txt
exit.txt:
\techo made > $@ ; exit 1 ; echo late > side.txt
group.txt:
\tfalse || { echo made > $@; exit 1; } ; echo late > side.txt
in-an-if.txt:
\tif [ -f a.owl ]; then echo made > $@ ; false ; fi
\techo late > side.txt
ontology.owl: a.owl
\trobot convert -i a.owl -o $@ ; robot convert -i missing.owl -o side.owl
\techo late > side.txt
";
    let goals = ["last.txt", "exit.txt", "group.txt", "in-an-if.txt", "ontology.owl"];
    for goal in goals {
        let dir = workdir(&format!("semicolons-{goal}"));
        std::fs::write(dir.join("a.owl"), A_OWL).unwrap();
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        for from in ["the Makefile", "the plan alone"] {
            if from == "the plan alone" {
                let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
                assert!(wrote, "writing the plan failed:\n{err}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            let (ok, err) = make_within(&dir, &[goal], 60).expect("a build that ends");
            assert!(!ok, "`{goal}` from {from}: the build succeeded\n{err}");
            for file in goals.into_iter().chain(["side.txt", "side.owl"]) {
                let left = dir.join(file).exists();
                assert_eq!(left, file == goal, "`{goal}` from {from}: {file} left: {left}\n{err}");
                let _ = std::fs::remove_file(dir.join(file));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A shell reads the whole of a line before it runs any of it, so one with a quote
/// or a substitution left open, or a command missing beside an operator, runs
/// nothing and fails its target. As GNU Make 4.3 builds each goal with the `sh` of
/// odklite v1.6.1, from the Makefile and from the plan alone: the build fails, and
/// the goal's file and the one its line would move are as they were.
#[test]
fn a_line_the_shell_refuses_runs_none_of_its_commands() {
    let refused = [
        ("single", "echo 'a > $@"),
        ("double", "echo \"a > $@"),
        ("backtick", "echo `echo a > $@"),
        ("substitution", "echo $$(echo a > $@"),
        ("apostrophe", "echo it's > $@"),
        ("variable", "echo $(CUT) > $@"),
        ("before", "echo a > $@; echo 'b"),
        ("tolerated", "echo 'a > $@ || true"),
        ("copied", "cp 'kept.txt $@"),
        ("moved", "mv kept.txt $@ ; echo \"moved"),
        ("ontology", "robot annotate -i a.owl --ontology-iri \"http://example.org/x -o $@"),
        ("and-nothing", "echo a > $@ &&"),
        ("or-nothing", "echo a > $@ ||"),
        ("nothing-and", "&& echo a > $@"),
        ("nothing-semicolon", "; echo a > $@"),
        ("and-semicolon", "echo a > $@ && ; echo b"),
        ("two-semicolons", "echo a > $@ ;; echo b"),
    ];
    let mut makefile = "CUT = '# cut short'\n".to_string();
    for (goal, line) in refused {
        makefile += &format!("{goal}.txt:\n\t{line}\n");
    }
    let dir = workdir("lines-the-shell-refuses");
    std::fs::write(dir.join("a.owl"), A_OWL).unwrap();
    std::fs::write(dir.join("kept.txt"), "kept\n").unwrap();
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    for from in ["the Makefile", "the plan alone"] {
        if from == "the plan alone" {
            let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
            assert!(wrote, "writing the plan failed:\n{err}");
            std::fs::remove_file(dir.join("Makefile")).unwrap();
        }
        for (goal, line) in refused {
            let goal = format!("{goal}.txt");
            let (ok, err) = make_within(&dir, &[&goal], 60).expect("a build that ends");
            assert!(!ok, "`{line}` from {from}: the build succeeded\n{err}");
            assert!(!dir.join(&goal).exists(), "`{line}` from {from} wrote its target\n{err}");
            assert!(dir.join("kept.txt").exists(), "`{line}` from {from} moved a file\n{err}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recipe that reads a file its rule does not name reads it as it stands. One that
/// is not there fails the recipe, though another rule makes it, and nothing is made in
/// its place; one that is there and newer is no reason to make the target again; and
/// one that something the target does need has made is read. As GNU Make 4.3 and ROBOT
/// 1.9.10 build each goal, from the Makefile and from the plan alone.
#[test]
fn a_file_a_target_does_not_need_is_read_as_it_stands() {
    let makefile = "\
opened.ofn: a.ofn
\trobot annotate -i tmp/conv.owl --ontology-iri http://example.org/x -o $@
bare.ofn:
\trobot annotate -i tmp/conv.owl --ontology-iri http://example.org/x -o $@
later.ofn: a.ofn
\techo begun > begun.txt
\trobot annotate -i tmp/conv.owl --ontology-iri http://example.org/x -o $@
merged.ofn: a.ofn
\trobot merge -i $< -i tmp/conv.owl -o $@
unmerged.ofn: a.ofn
\trobot unmerge -i $< -i tmp/conv.owl -o $@
branched.ofn: a.ofn
\tif [ -f a.ofn ]; then robot merge -i a.ofn -i tmp/conv.owl -o $@; fi
filtered.ofn: a.ofn
\trobot filter -i $< -T tmp/seed.txt -o $@
queried.csv: a.ofn
\trobot query -i tmp/conv.owl --query q.sparql $@
together.txt: opened.ofn tmp/conv.owl
\techo made > $@
tolerated.txt: a.ofn
\t-robot annotate -i tmp/conv.owl --ontology-iri http://example.org/x -o side.ofn
\techo made > $@
needed.ofn: tmp/conv.owl
\trobot annotate -i $< --ontology-iri http://example.org/x -o $@
ordered.ofn: a.ofn | tmp/conv.owl
\trobot merge -i $< -i tmp/conv.owl -o $@
through.ofn: needed.ofn
\trobot annotate -i tmp/conv.owl --ontology-iri http://example.org/x -o $@
seeded.ofn: a.ofn tmp/seed.txt
\trobot filter -i $< -T tmp/seed.txt -o $@
kept.ofn: a.ofn
\trobot annotate -i newer.ofn --ontology-iri http://example.org/x -o $@
uses-kept.txt: kept.ofn
\techo made > $@
newer.ofn:
\trobot convert -i a.ofn -o $@
tmp/conv.owl: a.ofn
\trobot convert -i $< -o $@
tmp/seed.txt: a.ofn
\trobot query -i $< --query q.sparql $@
";
    let set_up = |name: &str| {
        let dir = workdir(name);
        std::fs::create_dir_all(dir.join("tmp")).unwrap();
        for (file, held) in [("a.ofn", SOURCE), ("kept.ofn", "kept\n"), ("newer.ofn", SOURCE)] {
            std::fs::write(dir.join(file), held).unwrap();
        }
        std::fs::write(dir.join("q.sparql"), "SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> }\n").unwrap();
        for (file, age) in [("a.ofn", 3000), ("kept.ofn", 2000), ("newer.ofn", 1000)] {
            let then = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options().write(true).open(dir.join(file)).unwrap().set_modified(then).unwrap();
        }
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        dir
    };
    let not_there = [
        ("opened.ofn", "tmp/conv.owl"),
        ("bare.ofn", "tmp/conv.owl"),
        ("later.ofn", "tmp/conv.owl"),
        ("merged.ofn", "tmp/conv.owl"),
        ("unmerged.ofn", "tmp/conv.owl"),
        ("branched.ofn", "tmp/conv.owl"),
        ("filtered.ofn", "tmp/seed.txt"),
        ("queried.csv", "tmp/conv.owl"),
    ];
    let read = ["needed.ofn", "ordered.ofn", "through.ofn", "seeded.ofn"];
    for from in ["Makefile", "plan"] {
        let build = |goal: &str| {
            let dir = set_up(&format!("not-needed-{from}-{goal}"));
            if from == "plan" {
                let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
                assert!(wrote, "writing the plan failed:\n{err}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            let (ok, err) = make_within(&dir, &[goal], 60).expect("a build that ends");
            (dir, ok, err)
        };
        for (goal, file) in not_there {
            let (dir, ok, err) = build(goal);
            assert!(!ok, "`{goal}` from the {from} was built without `{file}`:\n{err}");
            assert!(err.contains(&format!("`{file}`")), "`{goal}` from the {from} does not name `{file}`:\n{err}");
            assert!(!dir.join(goal).exists(), "`{goal}` from the {from} was written:\n{err}");
            let made: Vec<_> = std::fs::read_dir(dir.join("tmp")).unwrap().map(|f| f.unwrap().file_name()).collect();
            assert!(made.is_empty(), "`{goal}` from the {from} made {made:?}:\n{err}");
            assert_eq!(dir.join("begun.txt").exists(), goal == "later.ofn", "{goal}: the lines before the one that fails");
            let _ = std::fs::remove_dir_all(&dir);
        }
        for goal in read {
            let (dir, ok, err) = build(goal);
            assert!(ok && dir.join(goal).exists(), "`{goal}` from the {from}:\n{err}");
            let _ = std::fs::remove_dir_all(&dir);
        }
        let (dir, ok, err) = build("together.txt");
        assert!(!ok && !dir.join("opened.ofn").exists(), "made before the file the first is made from, from the {from}:\n{err}");
        let _ = std::fs::remove_dir_all(&dir);
        let (dir, ok, err) = build("tolerated.txt");
        assert!(ok && dir.join("tolerated.txt").exists(), "the line may fail, from the {from}:\n{err}");
        assert!(!dir.join("side.ofn").exists() && !dir.join("tmp/conv.owl").exists(), "from the {from}:\n{err}");
        let _ = std::fs::remove_dir_all(&dir);
        let (dir, ok, err) = build("uses-kept.txt");
        assert!(ok, "from the {from}:\n{err}");
        assert_eq!(std::fs::read_to_string(dir.join("kept.ofn")).unwrap(), "kept\n", "made again, from the {from}:\n{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The goals of each run in one tree, what each target then holds, and the target the last
/// run refuses.
type InOneTree<'a> = (&'a [&'a [&'a str]], &'a [(&'a str, &'a str)], Option<&'a str>);

/// Build each of `cases` under `makefile`, from it and from the plan alone, which is
/// written before `in.txt` holds what it does then.
fn hold_after_the_runs(name: &str, makefile: &str, cases: &[InOneTree]) {
    for &(runs, held, refused) in cases {
        for from in ["the Makefile", "the plan alone"] {
            let dir = workdir(name);
            std::fs::write(dir.join("Makefile"), makefile).unwrap();
            std::fs::write(dir.join("in.txt"), "").unwrap();
            if from == "the plan alone" {
                let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate", "all"], 60).expect("a plan");
                assert!(wrote, "writing the plan failed:\n{err}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            std::fs::write(dir.join("in.txt"), "what the\nfile holds\n").unwrap();
            for (nth, goals) in runs.iter().enumerate() {
                let (ok, err) = make_within(&dir, goals, 60).expect("a build that ends");
                match refused.filter(|_| nth + 1 == runs.len()) {
                    None => assert!(ok, "{goals:?} from {from} failed:\n{err}"),
                    Some(target) => {
                        let named = [
                            format!("no plan can state how `{target}` is made after"),
                            format!("asks for a build of `{target}` this plan does not describe"),
                        ];
                        assert!(!ok && named.iter().any(|named| err.contains(named)), "{goals:?} from {from} did not refuse `{target}`:\n{err}");
                        assert!(!dir.join(target).exists(), "{goals:?} from {from} made `{target}`");
                    }
                }
            }
            for (file, text) in held {
                assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap().trim_end(), *text, "{file} after {runs:?} from {from}");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// A variable one recipe assigns (`$(eval NAME := …)`) holds that value for every recipe
/// the run runs after it. A target whose recipe reads one is made with what the recipes
/// run before it have left there, as GNU Make makes it, one that does nothing but assign
/// among them. It has the value the configuration gives where none has run, was needed
/// again, or was run by an earlier make.
///
/// A target whose recipe takes the value apart, or expands one that is left to it, is
/// refused by name once a recipe has given one.
#[test]
fn a_recipe_takes_what_the_recipes_before_it_assign() {
    let makefile = "\
all: reads.txt
L = base
give:
\t$(eval L := given)
give-too:
\t$(eval L := given too)
reads.txt:
\techo \"$(L)\" > $@
needs.txt: give
\techo $(L) > $@
both.txt: give reads.txt
\tif [ \"$(L)\" = given ]; then echo yes > $@; else echo no > $@; fi
command.txt: in.txt
\t$(eval C := $(shell cat in.txt))
\techo $(C) > $@
reads-command.txt: command.txt
\techo \"$(C)\" > $@
quoted:
\t$(eval Q := it's \"two\"  words)
reads-quoted.txt: quoted
\techo \"$(Q)\" > $@
chained: give
\t$(eval D := $(L) twice $(L))
reads-chained.txt: chained
\techo $(D) > $@
starts-a-make.txt: give
\t$(MAKE) -s reads.txt
\techo $(L) >> reads.txt
\tmv reads.txt $@
counts.txt:
\techo $(words $(L)) > $@
lazy:
\t$(eval Z = $$@ is $$(L))
reads-lazy.txt:
\techo $(Z) > $@
";
    hold_after_the_runs("takes-anothers-assignment", makefile, &[
        (&[&["reads.txt"]], &[("reads.txt", "base")], None),
        (&[&["give", "reads.txt"]], &[("reads.txt", "given")], None),
        (&[&["reads.txt", "give"]], &[("reads.txt", "base")], None),
        (&[&["give"], &["reads.txt"]], &[("reads.txt", "base")], None),
        (&[&["give", "give-too", "reads.txt"]], &[("reads.txt", "given too")], None),
        (&[&["give-too", "needs.txt"]], &[("needs.txt", "given")], None),
        (&[&["both.txt"]], &[("reads.txt", "given"), ("both.txt", "yes")], None),
        (&[&["reads-command.txt"]], &[("reads-command.txt", "what the file holds")], None),
        (&[&["command.txt"], &["reads-command.txt"]], &[("reads-command.txt", "")], None),
        (&[&["reads-quoted.txt"]], &[("reads-quoted.txt", "it's two  words")], None),
        (&[&["reads-chained.txt"]], &[("reads-chained.txt", "given twice given")], None),
        (&[&["starts-a-make.txt"]], &[("starts-a-make.txt", "base\ngiven")], None),
        (&[&["counts.txt"]], &[("counts.txt", "1")], None),
        (&[&["give-too", "counts.txt"]], &[], Some("counts.txt")),
        (&[&["reads-lazy.txt"]], &[("reads-lazy.txt", "")], None),
        (&[&["lazy", "reads-lazy.txt"]], &[], Some("reads-lazy.txt")),
    ]);
}

/// A recipe that assigns a variable may read it first, or add to it: it reads what the
/// recipes before it have assigned. So does one a pattern makes for several names.
#[test]
fn a_recipe_that_assigns_a_variable_reads_what_the_ones_before_it_assign() {
    let makefile = "\
ACC = start
all: add-one.txt
add-one.txt:
\t$(eval ACC += one)
\techo \"$(ACC)\" > $@
add-two.txt:
\t$(eval ACC += two)
\techo \"$(ACC)\" > $@
none-one.txt:
\t$(eval NONE += one)
\techo \"$(NONE)\" > $@
none-two.txt:
\t$(eval NONE += two)
\techo \"$(NONE)\" > $@
before-one.txt:
\techo n$(B) > $@
\t$(eval B := one)
before-two.txt:
\techo n$(B) > $@
\t$(eval B := two)
%.made:
\techo n$(N) > $@
\t$(eval N := $*)
";
    hold_after_the_runs("adds-to-anothers-assignment", makefile, &[
        (&[&["add-one.txt"]], &[("add-one.txt", "start one")], None),
        (&[&["add-one.txt", "add-two.txt"]], &[("add-one.txt", "start one"), ("add-two.txt", "start one two")], None),
        (&[&["add-two.txt", "add-one.txt"]], &[("add-two.txt", "start two"), ("add-one.txt", "start two one")], None),
        (&[&["none-one.txt", "none-two.txt"]], &[("none-one.txt", "one"), ("none-two.txt", "one two")], None),
        (&[&["before-one.txt", "before-two.txt"]], &[("before-one.txt", "n"), ("before-two.txt", "none")], None),
        (&[&["before-two.txt", "before-one.txt"]], &[("before-two.txt", "n"), ("before-one.txt", "ntwo")], None),
        (&[&["a.made", "b.made"]], &[("a.made", "n"), ("b.made", "na")], None),
        (&[&["-j4", "b.made", "a.made", "c.made"]], &[("b.made", "n"), ("a.made", "nb"), ("c.made", "na")], None),
    ]);
}

/// A variable the command line names is what it names it in every recipe, whatever one
/// assigns, but where that says `override`; and what the environment names it only until
/// one assigns it. A make a recipe starts has its own command line. A target whose steps
/// hold the value its own recipe assigns is refused by name under another.
#[test]
fn a_command_line_stands_over_what_recipes_assign() {
    let makefile = "\
all: reads.txt
V = base
D ?= default
give:
\t$(eval V := given)
force:
\t$(eval override V := forced)
default:
\t$(eval D := given)
reads.txt:
\techo \"$(V) $(D)\" > $@
own.txt:
\t$(eval V := own)
\techo \"$(V)\" > $@
starts-a-make.txt: force
\t$(MAKE) -s give reads.txt V=named
\techo \"$(V)\" >> reads.txt
\tmv reads.txt $@
";
    hold_after_the_runs("under-a-command-line", makefile, &[
        (&[&["V=named", "give", "reads.txt"]], &[("reads.txt", "named default")], None),
        (&[&["V=base", "give", "reads.txt"]], &[("reads.txt", "base default")], None),
        (&[&["V=named", "force", "give", "reads.txt"]], &[("reads.txt", "forced default")], None),
        (&[&["give", "force", "give", "reads.txt"]], &[("reads.txt", "forced default")], None),
        (&[&["D=named", "reads.txt"]], &[("reads.txt", "base named")], None),
        (&[&["D=named", "default", "reads.txt"]], &[("reads.txt", "base named")], None),
        (&[&["D=default", "default", "reads.txt"]], &[("reads.txt", "base default")], None),
        (&[&["default", "reads.txt"]], &[("reads.txt", "base given")], None),
        (&[&["starts-a-make.txt"]], &[("starts-a-make.txt", "named default\nforced")], None),
        (&[&["V=own", "own.txt", "reads.txt"]], &[("own.txt", "own"), ("reads.txt", "own default")], None),
        (&[&["V=named", "own.txt"]], &[], Some("own.txt")),
        (&[&["force", "own.txt"]], &[], Some("own.txt")),
    ]);
}

/// A process has in its environment what a recipe assigned a variable, itself or a value
/// made of it, as the recipe's text has it: where the configuration exports the variable,
/// and in the place of one the run's environment has. One it has not no process does.
#[test]
fn a_process_has_in_its_environment_what_recipes_assign() {
    let makefile = "\
all: t.txt
X = a
Y = $(X)z
t.txt:
\t$(eval X := b)
\techo \"$$X $$Y\" > $@
u.txt:
\techo \"$$X $$Y\" > $@
";
    let (x, y) = ("env X=run", "env Y=run");
    hold_after_the_runs("environment-one-recipe-assigns", makefile, &[
        (&[&[x, y, "t.txt", "u.txt"]], &[("t.txt", "b bz"), ("u.txt", "b bz")], None),
        (&[&[x, y, "u.txt", "t.txt"]], &[("t.txt", "b bz"), ("u.txt", "a az")], None),
        (&[&[x, "t.txt", "u.txt"]], &[("t.txt", "b"), ("u.txt", "b")], None),
        (&[&["t.txt", "u.txt"]], &[("t.txt", ""), ("u.txt", "")], None),
    ]);
    let makefile = "\
all: reads.txt
V = base
W = from $(V)
export E = has $(V)
give:
\t$(eval V := given)
force:
\t$(eval override V := forced)
assigns.txt:
\t$(eval V := assigned)
\techo \"[$$V] [$$W] [$$E]\" > $@
reads.txt:
\techo \"[$$V] [$$W] [$$E]\" > $@
own.txt: V = its own
own.txt:
\techo \"[$$V] [$$W] [$$E]\" > $@
";
    let (v, w) = ("env V=run", "env W=run");
    hold_after_the_runs("environment-recipes-assign", makefile, &[
        (&[&["reads.txt"]], &[("reads.txt", "[] [] [has base]")], None),
        (&[&[v, "reads.txt"]], &[("reads.txt", "[base] [] [has base]")], None),
        (
            &[&[v, "assigns.txt", "reads.txt"]],
            &[("assigns.txt", "[assigned] [] [has assigned]"), ("reads.txt", "[assigned] [] [has assigned]")],
            None,
        ),
        (
            &[&[v, "reads.txt", "assigns.txt"]],
            &[("assigns.txt", "[assigned] [] [has assigned]"), ("reads.txt", "[base] [] [has base]")],
            None,
        ),
        (&[&[v, w, "give", "reads.txt"]], &[("reads.txt", "[given] [from given] [has given]")], None),
        (&[&[w, "give", "reads.txt"]], &[("reads.txt", "[] [from given] [has given]")], None),
        (&[&["give", "reads.txt"]], &[("reads.txt", "[] [] [has given]")], None),
        (&[&[v, "assigns.txt", "give", "reads.txt"]], &[("reads.txt", "[given] [] [has given]")], None),
        (&[&[v, "V=named", "give", "reads.txt"]], &[("reads.txt", "[named] [] [has named]")], None),
        (&[&["V=named", "force", "reads.txt"]], &[("reads.txt", "[] [] [has forced]")], None),
        (&[&[v, "V=named", "force", "give", "reads.txt"]], &[("reads.txt", "[forced] [] [has forced]")], None),
        (&[&["own.txt", "reads.txt"]], &[("own.txt", "[] [] [has its own]"), ("reads.txt", "[] [] [has base]")], None),
        (
            &[&[v, "give", "own.txt", "reads.txt"]],
            &[("own.txt", "[its own] [] [has its own]"), ("reads.txt", "[given] [] [has given]")],
            None,
        ),
        (&[&[v, "give"], &[v, "reads.txt"]], &[("reads.txt", "[base] [] [has base]")], None),
        (&[&["V=named", "assigns.txt"]], &[], Some("assigns.txt")),
    ]);
    // One that has no value but what a recipe assigns it, of a configuration that exports
    // every variable or that one, and one an exported value is made of at one remove.
    for makefile in [
        ".EXPORT_ALL_VARIABLES:\nall: b.txt\na.txt:\n\t$(eval X := 1)\n\techo $$X > $@\nb.txt:\n\techo $$X > $@\n",
        "export X\nall: b.txt\na.txt:\n\t$(eval X := 1)\n\techo $$X > $@\nb.txt:\n\techo $$X > $@\n",
        "export SHOWN = $(PART)\nPART = $(X)\nall: b.txt\na.txt:\n\t$(eval X := 1)\n\techo $$SHOWN > $@\nb.txt:\n\techo $$SHOWN > $@\n",
    ] {
        hold_after_the_runs("environment-recipes-alone-assign", makefile, &[
            (&[&["a.txt", "b.txt"]], &[("a.txt", "1"), ("b.txt", "1")], None),
            (&[&["b.txt", "a.txt"]], &[("a.txt", "1"), ("b.txt", "")], None),
        ]);
    }
}

/// A run that says what it would do (`-n`) gives each recipe what the ones before it
/// would have assigned.
#[test]
fn a_dry_run_says_what_the_recipes_before_it_assign() {
    let dir = workdir("dry-run-takes-anothers-assignment");
    let makefile = "L = base\ngive:\n\t$(eval L := given)\nreads.txt:\n\techo \"$(L)\" > $@\n\t$(eval L += more)\nlast.txt:\n\techo \"$(L)\" > $@\n";
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    let args = ["make", "-n", "give", "reads.txt", "last.txt"];
    let out = std::process::Command::new(BIN).args(args).current_dir(&dir).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(said, "echo \"given\" > reads.txt\necho \"given more\" > last.txt\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What recipes give each other depends on the order they run in, so a build that reaches
/// one makes each target where its goals reach it: the artefacts of a release apart, where
/// a check stands between them, as a bare build of it.
#[test]
fn recipes_that_give_each_other_variables_run_in_the_order_the_goals_reach_them() {
    let makefile = "\
ONT = tiny
MAIN_FILES = tiny-b.owl tiny-a.owl
V = base
.PHONY: all all_assets prepare_release check
all: prepare_release
all_assets: $(MAIN_FILES)
prepare_release: tiny-b.owl check all_assets
\techo done $(V) > released.txt
tiny-b.owl: a.ofn
\trobot convert -i $< -o $@
\techo $(V) > b.txt
\t$(eval V := b)
tiny-a.owl: a.ofn
\trobot annotate -i $< --ontology-iri http://x.org/$(V) -o $@
\techo $(V) > a.txt
check:
\techo $(V) > check.txt
\t$(eval V := check)
";
    for from in ["the Makefile", "the plan alone"] {
        for (goals, held) in [
            (&["prepare_release"][..], &[("b.txt", "base"), ("check.txt", "b"), ("a.txt", "check"), ("released.txt", "done check")][..]),
            (&[], &[("b.txt", "base"), ("check.txt", "b"), ("a.txt", "check"), ("released.txt", "done check")]),
            (&["-j4", "check", "prepare_release"], &[("b.txt", "check"), ("check.txt", "base"), ("a.txt", "b"), ("released.txt", "done b")]),
            (&["-j4", "tiny-b.owl", "tiny-a.owl"], &[("b.txt", "base"), ("a.txt", "b")]),
        ] {
            let dir = workdir("release-in-order");
            std::fs::write(dir.join("Makefile"), makefile).unwrap();
            std::fs::write(dir.join("a.ofn"), "Ontology(<http://x.org/a>)\n").unwrap();
            if from == "the plan alone" {
                let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
                assert!(wrote, "writing the plan failed:\n{err}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            let (ok, err) = make_within(&dir, goals, 120).expect("a build that ends");
            assert!(ok, "{goals:?} from {from} failed:\n{err}");
            for (file, text) in held {
                assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap().trim_end(), *text, "{file} of {goals:?} from {from}");
            }
            let given = held.iter().find(|(file, _)| *file == "a.txt").unwrap().1;
            let a = std::fs::read_to_string(dir.join("tiny-a.owl")).unwrap();
            assert!(a.contains(&format!("http://x.org/{given}\"")), "{goals:?} from {from}:\n{a}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// A bare build of a configuration whose first target has nothing to do and nothing it
/// needs does nothing, and succeeds.
#[test]
fn a_default_goal_with_nothing_to_do_succeeds() {
    for (name, all) in [("empty-recipe", "all: ;"), ("no-recipe", "all:"), ("phony", ".PHONY: all\nall:")] {
        let dir = workdir(&format!("nothing-to-do-{name}"));
        std::fs::write(dir.join("Makefile"), format!("{all}\nx.txt:\n\techo x > $@\n")).unwrap();
        for from in ["the Makefile", "the plan alone"] {
            if from == "the plan alone" {
                let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
                assert!(wrote, "`{all}`: writing the plan failed:\n{err}");
                std::fs::remove_file(dir.join("Makefile")).unwrap();
            }
            let (ok, err) = make_within(&dir, &[], 60).expect("a build that ends");
            assert!(ok, "`{all}` from {from} failed:\n{err}");
            assert!(!dir.join("x.txt").exists(), "`{all}` from {from} made another target");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A variable a recipe assigns is read through another one, and by no recipe but its
/// own, however many times a run plans the configuration: once for the whole of it and
/// again for each batch of release goals.
#[test]
fn a_variable_a_recipe_assigns_is_read_through_another() {
    let makefile = "\
SHOW = echo $(T)
all: out.owl one.txt two.txt
out.owl: a.ofn
\trobot annotate -i $< --ontology-iri http://example.org/out.owl -o $@
one.txt:
\t$(eval T := 1)
\t$(SHOW) > $@
two.txt:
\t$(eval T := 2)
\t$(SHOW) > $@
";
    for goals in [&["one.txt", "out.owl", "two.txt"][..], &["all"], &[]] {
        let dir = workdir("assigned-and-read-through-another");
        std::fs::write(dir.join("a.ofn"), SOURCE).unwrap();
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        let (ok, err) = make_within(&dir, goals, 60).expect("a build that ends");
        assert!(ok && dir.join("out.owl").exists(), "building {goals:?}:\n{err}");
        for (file, held) in [("one.txt", "1\n"), ("two.txt", "2\n")] {
            assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(), held, "{file}, building {goals:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What an `$(eval …)` does that no plan can state refuses the plan by name: one that
/// no recipe holds, one that does more than give a variable a value, and one whose value
/// the run decides. A command line's value for a variable a recipe assigns stands in the
/// recipe's place under make, so a build from the plan refuses it by name.
#[test]
fn an_eval_no_plan_can_state_is_refused_by_name() {
    let dir = workdir("an-eval-refused");
    for (makefile, named) in [
        ("$(eval X := 1)\na.txt:\n\techo $(X) > $@\n", "$(eval X := 1)"),
        ("Y := $(eval X := 1)y\na.txt:\n\techo $(X)$(Y) > $@\n", "$(eval X := 1)"),
        ("define rule\n$(1):\n\techo $(1) > $$@\nendef\n$(foreach n,a.txt b.txt,$(eval $(call rule,$(n))))\n", "$(call rule,$(n))"),
        ("a.txt:\n\t@$(eval export X := 1)\n\techo $$X > $@\n", "export X := 1"),
        ("X = 0\na.txt:\n\t$(eval undefine X)\n\techo a$(X) > $@\n", "undefine X"),
        ("a.txt:\n\t$(eval b.txt: X := 1)\n\techo a > $@\n", "b.txt: X := 1"),
        ("a.txt:\n\t$(eval X ?= 1)\n\techo $(X) > $@\n", "X ?= 1"),
    ] {
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        let (ok, err) = make_within(&dir, &["a.txt"], 60).expect("a build that ends");
        assert!(!ok && err.contains(named), "a build that names `{named}` was expected:\n{makefile}\n{err}");
        assert!(!dir.join("a.txt").exists(), "the build made its target:\n{makefile}");
    }
    let makefile = "\
X = 0
a.txt:
\t@$(eval X := 1)
\t@$(eval Y := 2)
\techo $(X) $(Y) > $@
b.txt:
\t$(eval override Z := 3)
\techo $(Z) > $@
c.txt:
\techo c$(Y3)$(eval Y3 := 3) > $@
";
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
    assert!(wrote, "writing the plan failed:\n{err}");
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    for (goal, given) in [("a.txt", "X=0"), ("a.txt", "Y=5"), ("c.txt", "Y3=5")] {
        let (ok, err) = make_within(&dir, &[goal, given], 60).expect("a build that ends");
        assert!(!ok && err.contains(&format!("`{given}`")), "`{given}` was not refused:\n{err}");
    }
    for (goal, given, held) in [("a.txt", "OTHER=5", "1 2\n"), ("b.txt", "Z=5", "3\n"), ("c.txt", "OTHER=5", "c\n")] {
        let (ok, err) = make_within(&dir, &[goal, given], 60).expect("a build that ends");
        assert!(ok, "`{goal} {given}` failed:\n{err}");
        assert_eq!(std::fs::read_to_string(dir.join(goal)).unwrap(), held, "{goal} {given}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a file holds is read when the recipe that uses it is about to run, so one
/// that is not there is no concern of any other target. A step that takes what it
/// holds as one word, an address or an IRI, fails by the file's name, and only the
/// line it is of where the recipe lets that line fail; so does one given a file that
/// holds several words. Built from the Makefile and from the plan alone.
#[test]
fn a_file_that_is_not_there_fails_only_the_target_that_reads_it() {
    let makefile = "\
NOW := $(shell cat pin.txt)
other.txt:
\techo other > $@
fetched.txt:
\techo begun > begun.txt
\tcurl -sfL `cat pin.txt` -o $@
named.owl: a.owl
\trobot annotate -i $< --ontology-iri http://example.org/`cat pin.txt`/a.owl -o $@
several.owl: a.owl
\trobot annotate -i $< --ontology-iri http://example.org/`cat several.in`/a.owl -o $@
tolerated.txt:
\t-curl -sfL `cat pin.txt` -o side.txt
\techo made > $@
";
    let dir = workdir("a-file-that-is-not-there");
    std::fs::write(dir.join("a.owl"), A_OWL).unwrap();
    std::fs::write(dir.join("several.in"), "a b\n").unwrap();
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    for from in ["the Makefile", "the plan alone"] {
        if from == "the plan alone" {
            let (wrote, err) = make_within(&dir, &["--plan-only", "--regenerate"], 60).expect("a plan");
            assert!(wrote, "writing the plan failed:\n{err}");
            std::fs::remove_file(dir.join("Makefile")).unwrap();
        }
        for (goal, says) in [
            ("other.txt", None),
            ("tolerated.txt", None),
            ("fetched.txt", Some("pin.txt")),
            ("named.owl", Some("pin.txt")),
            ("several.owl", Some("several.in holds several words")),
        ] {
            let (ok, err) = make_within(&dir, &[goal], 60).expect("a build that ends");
            assert_eq!(ok, says.is_none(), "`{goal}` from {from}:\n{err}");
            assert_eq!(dir.join(goal).exists(), says.is_none(), "`{goal}` from {from}:\n{err}");
            assert!(says.is_none_or(|text| err.contains(text)), "`{goal}` from {from} does not say `{says:?}`:\n{err}");
            let _ = std::fs::remove_file(dir.join(goal));
        }
        assert!(dir.join("begun.txt").exists(), "from {from}: the lines before the fetch did not run");
        std::fs::remove_file(dir.join("begun.txt")).unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file no rule makes is asked for when the turn of the target that needs it comes. A
/// release starts without it, says so, and makes the product where a recipe has written
/// the file by then; where none has, the product fails by the file's name with what comes
/// before it made.
#[test]
fn a_release_asks_for_a_file_no_rule_makes_when_its_turn_comes() {
    let release = |writes: &str| {
        format!(
            "- target: first.txt\n  artefact: true\n  steps:\n  - {{op: shell, command: '{writes}'}}\n  \
             - {{op: print, message: made, dst: first.txt}}\n\
             - target: second.ofn\n  artefact: true\n  input: side.ofn\n  needs: [side.ofn, first.txt]\n  \
             steps:\n  - {{op: annotate, ontology_iri: 'http://example.org/second.owl'}}\n"
        )
    };
    let says = "`second.ofn` needs `side.ofn`, which is not there and which no rule makes";
    for (what, script, writes, made) in [
        ("written", "cp source.ofn side.ofn", "sh write.sh", true),
        ("not written", ":", "sh write.sh", false),
        ("no recipe to write it", ":", "test -f source.ofn", false),
    ] {
        let dir = workdir(&format!("side-file-{}", what.replace(' ', "-")));
        std::fs::write(dir.join("write.sh"), format!("{script}\n")).unwrap();
        let (ok, err) = make_own_plan_stating(
            &dir,
            "default_targets: [first.txt, second.ofn]\n",
            &release(writes),
            &["first.txt", "second.ofn"],
        );
        assert_eq!(ok, made, "{what}:\n{err}");
        assert_eq!(dir.join("second.ofn").exists(), made, "{what}:\n{err}");
        assert!(dir.join("first.txt").exists(), "{what}:\n{err}");
        assert!(err.contains(says), "{what}:\n{err}");
        assert_eq!(err.contains("no rule to make target `side.ofn`, needed by `second.ofn`"), !made, "{what}:\n{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A comment at the end of an ontology command is no part of it: what it says
/// is neither an argument nor a command, and a target only it names is not
/// written. As GNU Make 4.3 builds each goal with ROBOT 1.9.10 (odklite v1.6.1):
/// the files it leaves.
#[test]
fn a_comment_after_an_ontology_command_is_no_part_of_it() {
    let makefile = "\
c1.owl: a.owl
\trobot convert -i a.owl -o $@ # && mv $@ moved1.owl
c2.owl: a.owl
\trobot convert -i a.owl -o other2.owl # -o $@
c3.owl: a.owl
\trobot convert -i a.owl -o $@ || true # it may fail
";
    for (goal, leaves) in [("c1.owl", "c1.owl"), ("c2.owl", "other2.owl"), ("c3.owl", "c3.owl")] {
        let dir = workdir(&format!("comment-{goal}"));
        std::fs::write(dir.join("a.owl"), A_OWL).unwrap();
        let (ok, err) = make_from_makefile(&dir, makefile, &[goal]);
        assert!(ok, "`{goal}`: {err}");
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".owl") && n != "a.owl")
            .collect();
        left.sort();
        assert_eq!(left, [leaves], "`{goal}`: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The command line of a step a plan states is read the same way.
    let dir = workdir("comment-in-a-step");
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    run("cp a.txt b.txt # && mv a.txt c.txt", &dir);
    assert!(dir.join("a.txt").is_file() && dir.join("b.txt").is_file() && !dir.join("c.txt").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recipe that copies a release artefact from the ontology directory to the
/// repository root (`cp`, `rsync -R`) leaves both names with the artefact, and
/// one that moves it there leaves it at the root alone. After a bare build the
/// two names are two files, the second made by the recipe's own copy, as GNU
/// Make 4.3 leaves them with GNU coreutils 9.4 and ROBOT 1.9.10. An artefact
/// built with the root as the output directory is one file under both names: each
/// recipe then copies it onto itself, and gives what it gives between two files.
#[test]
fn a_copy_onto_the_name_a_release_is_published_under_keeps_the_release() {
    let root = workdir("published-copy");
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::write(
        ont.join("x-edit.ofn"),
        "Prefix(:=<http://example.org/x/>)\nOntology(<http://example.org/x.owl>\nDeclaration(Class(:A))\n)\n",
    )
    .unwrap();
    let makefile = "ONT = x\nRELEASEDIR = ../..\n\nall: release\n\n\
                    x.owl: x-edit.ofn\n\trobot convert -i $< -o $@\n\n\
                    release: x.owl\n\tcp $^ $(RELEASEDIR)\n\n\
                    synced: x.owl\n\trsync -R x.owl $(RELEASEDIR)\n\n\
                    moved: x.owl\n\tmv x.owl $(RELEASEDIR)\n";
    let built = ont.join("x.owl");
    let published = root.join("x.owl");
    let kept = |what: &str, at: &Path| {
        let text = std::fs::read_to_string(at).unwrap_or_else(|e| panic!("{what}: {}: {e}", at.display()));
        assert!(text.contains("http://example.org/x/A"), "{what}: {} lost the artefact:\n{text}", at.display());
    };
    // Whether the two names are one file.
    #[cfg(unix)]
    let one_file = || {
        use std::os::unix::fs::MetadataExt;
        let (b, p) = (std::fs::metadata(&built).unwrap(), std::fs::metadata(&published).unwrap());
        (b.dev(), b.ino()) == (p.dev(), p.ino())
    };
    let recipes = |how: &str| {
        for (run, goals) in [("the build", &[][..]), ("`cp`", &["release"]), ("`rsync -R`", &["synced"])] {
            let (ok, err) = make_from_makefile(&ont, makefile, goals);
            assert!(ok, "{how}: {run} failed:\n{err}");
            kept(&format!("{how}: {run}"), &built);
            kept(&format!("{how}: {run}"), &published);
        }
    };
    let moved = |how: &str| {
        let (ok, err) = make_from_makefile(&ont, makefile, &["moved"]);
        assert!(ok, "{how}: the move failed:\n{err}");
        assert!(!built.exists(), "{how}: the move left x.owl in the ontology directory");
        kept(&format!("{how}: `mv`"), &published);
    };

    recipes("from nothing");
    #[cfg(unix)]
    assert!(!one_file(), "a bare build linked the release to the root, where its recipe copies it");
    recipes("over two files");
    moved("over two files");

    std::fs::remove_file(&published).unwrap();
    let (ok, err) = make_from_makefile(&ont, makefile, &["x.owl", "--output-dir", "../.."]);
    assert!(ok, "the build into the root failed:\n{err}");
    #[cfg(unix)]
    assert!(one_file(), "the build into the root did not leave one file");
    recipes("over one file");
    #[cfg(unix)]
    assert!(one_file(), "a copy of the release onto itself made a second file");
    moved("over one file");
    let _ = std::fs::remove_dir_all(&root);
}

/// A copy of a rule's target made after the command that writes the target, on
/// its own line, tolerated (`|| true`) or in a branch, is a copy of what that
/// command wrote, and a later step reads the copy. A target an earlier build
/// left behind is not what is copied. Built from the Makefile and from the plan
/// alone with the Makefile gone. As GNU Make 4.3 builds the same rules in
/// obolibrary/odklite:v1.6.1, where each copy is the target byte for byte.
#[test]
fn a_copy_of_the_target_is_what_the_command_before_it_wrote() {
    let dir = workdir("copy-of-target");
    std::fs::write(
        dir.join("x.ofn"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/x.owl>\n\
         Declaration(Class(<http://example.org/A>))\n\
         AnnotationAssertion(rdfs:label <http://example.org/A> \"a thing\")\n)\n",
    )
    .unwrap();
    let annotate = |t: &str| format!("robot annotate -i $< --ontology-iri http://example.org/{t}.owl -o $@");
    let makefile = format!(
        "all: e.owl q.owl r.owl\n\n\
         e.owl: x.ofn\n\t{}\n\tcp $@ e-side.owl\n\twc -c e-side.owl > e-count.txt\n\n\
         q.owl: x.ofn\n\t{}\n\tcp $@ q-side.owl || true\n\n\
         r.owl: x.ofn\n\t{}\n\tif [ -f x.ofn ]; then cp $@ r-side.owl; fi\n",
        annotate("e"),
        annotate("q"),
        annotate("r")
    );
    let check = |how: &str| {
        for t in ["e", "q", "r"] {
            let built = std::fs::read_to_string(dir.join(format!("{t}.owl"))).unwrap();
            assert!(built.contains(&format!("http://example.org/{t}.owl")), "{how}: {t}.owl:\n{built}");
            let side = std::fs::read_to_string(dir.join(format!("{t}-side.owl")))
                .unwrap_or_else(|e| panic!("{how}: no {t}-side.owl: {e}"));
            assert_eq!(side, built, "{how}: {t}-side.owl is not a copy of the {t}.owl this build wrote");
        }
        let count = std::fs::read_to_string(dir.join("e-count.txt")).unwrap();
        let len = std::fs::metadata(dir.join("e-side.owl")).unwrap().len();
        assert_eq!(count, format!("{len} e-side.owl\n"), "{how}: e-count.txt");
    };
    // What an earlier build left: the copies must not take it.
    let leave_stale = || {
        for t in ["e", "q", "r"] {
            std::fs::write(dir.join(format!("{t}.owl")), "an earlier build\n").unwrap();
            std::fs::write(dir.join(format!("{t}-side.owl")), "an earlier build\n").unwrap();
        }
    };
    leave_stale();
    let (ok, err) = make_from_makefile(&dir, &makefile, &["-B"]);
    assert!(ok, "the build from the Makefile failed:\n{err}");
    check("from the Makefile");

    let planned = std::process::Command::new(BIN)
        .args(["make", "--regenerate", "--plan-only"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    leave_stale();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build from the plan alone failed:\n{}", String::from_utf8_lossy(&out.stderr));
    check("from the plan alone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `convert` in a recipe writes the format it states, in any case, or else the one the name
/// of its output gives: the file a `mv` puts in the target's place, whatever the target is
/// called, and one in the middle of a chain among them. Where that is OBO, `--clean-obo` holds.
/// An `owltools … -o` goes by `-f` alone, and a name it does not know is RDF/XML. From the
/// Makefile and from the plan alone. The files are those of GNU Make with the ROBOT and the
/// OWLTools of ODK 1.7 (`scripts/gen_convert_in_recipes_fixture.sh`), which the Makefile
/// says it is written by: that OWLTools writes `R only X` as `R X`.
#[test]
fn a_convert_in_a_recipe_goes_by_the_name_of_its_output() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/convert-in-recipes");
    let dir = workdir("convert-in-recipes");
    for file in ["Makefile", "terms.ofn", "clean.ofn"] {
        std::fs::copy(fixture.join(file), dir.join(file)).unwrap();
    }
    let om = |args: &[&str]| {
        let out = std::process::Command::new(BIN).args(args).current_dir(&dir).output().expect("running om");
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    let holds = |how: &str| {
        let mut wrong = Vec::new();
        for made in std::fs::read_dir(fixture.join("made")).unwrap().map(|made| made.unwrap()) {
            let written = std::fs::read(dir.join(made.file_name())).unwrap_or_default();
            if written != std::fs::read(made.path()).unwrap() {
                wrong.push(made.file_name());
            }
        }
        assert!(wrong.is_empty(), "{how}: {wrong:?}");
    };
    om(&["make", "all"]);
    holds("from the Makefile");
    om(&["make", "--regenerate", "--plan-only"]);
    for made in std::fs::read_dir(fixture.join("made")).unwrap() {
        std::fs::remove_file(dir.join(made.unwrap().file_name())).unwrap();
    }
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    om(&["make", "all"]);
    holds("from the plan alone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a `convert` in a recipe is told of the OBO document it writes holds for
/// that document: the commands chained after it have the whole ontology and the
/// check of an OBO document's structure, from the Makefile and from the plan
/// alone. The files are ROBOT 1.9.10's (`scripts/gen_clean_obo_fixture.sh`), which the
/// Makefile says it is written by: that ROBOT leaves a domain out of `last.obo`.
#[test]
fn a_cleaned_document_is_one_file_of_its_recipe() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/clean-obo");
    let dir = workdir("clean-obo-chain");
    std::fs::copy(fixture.join("axioms.ofn"), dir.join("axioms.ofn")).unwrap();
    let clean = |option: &str, out: &str| {
        format!("robot convert -i $< --check false -f obo --clean-obo {option} -o {out}")
    };
    let makefile = format!(
        "ODK_VERSION_MAKEFILE = v1.6.1\n\
         all: last.obo drop-untranslatable-axioms.obo\n\n\
         last.obo: axioms.ofn\n\t{} convert --check false -o $@\n\n\
         drop-untranslatable-axioms.obo: axioms.ofn\n\t{} convert -o next.ofn\n\n\
         refused.obo: axioms.ofn\n\t{} annotate --annotation rdfs:comment x -o $@\n",
        clean("simple", "simple.obo"),
        clean("drop-untranslatable-axioms", "$@"),
        clean("drop-untranslatable-axioms", "side.obo"),
    );
    let made = [
        ("simple.obo", "simple.obo"),
        ("last.obo", "simple.next.obo"),
        ("drop-untranslatable-axioms.obo", "drop-untranslatable-axioms.obo"),
        ("next.ofn", "drop-untranslatable-axioms.next.ofn"),
    ];
    let make = |how: &str| {
        for (file, _) in made {
            let _ = std::fs::remove_file(dir.join(file));
        }
        for (goal, succeeds) in [("all", true), ("refused.obo", false)] {
            let out = std::process::Command::new(BIN)
                .args(["make", "-B", goal])
                .current_dir(&dir)
                .output()
                .expect("running om");
            let said = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), succeeds, "{how}: {goal}:\n{said}");
            assert_eq!(said.contains("multiple name tags not allowed"), !succeeds, "{how}: {goal}:\n{said}");
        }
        for (file, expected) in made {
            assert_eq!(
                std::fs::read_to_string(dir.join(file)).unwrap(),
                std::fs::read_to_string(fixture.join(expected)).unwrap(),
                "{how}: {file}"
            );
        }
    };
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    make("from the Makefile");
    let planned = std::process::Command::new(BIN)
        .args(["make", "--regenerate", "--plan-only"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    make("from the plan alone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A rule that writes its target, copies it and writes the target again from
/// the copy leaves the target as its last write made it, and the copy as the
/// first. A chain that goes on past its `-o $@` to write another file leaves
/// the target as that `-o` wrote it, copy or no copy.
#[test]
fn a_target_written_again_after_its_copy_holds_the_last_write() {
    let dir = workdir("written-again-after-copy");
    std::fs::write(
        dir.join("x.ofn"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/x.owl>\n\
         Declaration(Class(<http://example.org/A>))\n)\n",
    )
    .unwrap();
    let makefile = "all: c.owl d.owl\n\n\
         c.owl: x.ofn\n\
         \trobot annotate -i $< --ontology-iri http://example.org/c1.owl -o $@\n\
         \tcp $@ c-side.owl\n\
         \trobot annotate -i c-side.owl --ontology-iri http://example.org/c2.owl -o $@\n\n\
         d.owl: x.ofn\n\
         \trobot annotate -i $< --ontology-iri http://example.org/d1.owl -o $@ \
         annotate --ontology-iri http://example.org/d2.owl -o d-other.owl\n\
         \tcp $@ d-side.owl\n";
    let check = |how: &str| {
        for (file, iri) in [
            ("c.owl", "c2"),
            ("c-side.owl", "c1"),
            ("d.owl", "d1"),
            ("d-side.owl", "d1"),
            ("d-other.owl", "d2"),
        ] {
            let built = std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("{how}: no {file}: {e}"));
            assert!(
                built.contains(&format!("<owl:Ontology rdf:about=\"http://example.org/{iri}.owl\"")),
                "{how}: {file} is not the ontology {iri}:\n{built}"
            );
        }
    };
    let (ok, err) = make_from_makefile(&dir, makefile, &["-B"]);
    assert!(ok, "the build from the Makefile failed:\n{err}");
    check("from the Makefile");

    let planned = std::process::Command::new(BIN)
        .args(["make", "--regenerate", "--plan-only"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build from the plan alone failed:\n{}", String::from_utf8_lossy(&out.stderr));
    check("from the plan alone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An `owltools` command that opens a recipe reads the rule's `$<`, and writes
/// the file its `-o` names for the `mv` after it to take, whatever a robot
/// command goes on to do with the target: the standard subset rule of an ODK 1.5
/// release.
#[test]
fn an_owltools_command_writes_the_file_the_move_after_it_takes() {
    let dir = workdir("owltools-then-move");
    std::fs::write(
        dir.join("x.ofn"),
        "Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
         Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)\n\
         Ontology(<http://example.org/x.owl>\n\
         Declaration(Class(obo:X_1))\nDeclaration(Class(obo:X_2))\n\
         AnnotationAssertion(oio:inSubset obo:X_1 <http://purl.obolibrary.org/obo/x#slim>)\n)\n",
    )
    .unwrap();
    let makefile = "slim.owl: x.ofn\n\
         \towltools $< --extract-ontology-subset --fill-gaps --subset slim -o $@.tmp.owl && mv $@.tmp.owl $@ && \
         robot annotate --input $@ --ontology-iri http://example.org/slim.owl -o $@.tmp.owl && mv $@.tmp.owl $@\n";
    let check = |how: &str| {
        let built = std::fs::read_to_string(dir.join("slim.owl")).unwrap_or_else(|e| panic!("{how}: no slim.owl: {e}"));
        assert!(built.contains("obo/X_1\"") && !built.contains("obo/X_2\""), "{how}: not the subset:\n{built}");
        assert!(built.contains("<owl:Ontology rdf:about=\"http://example.org/slim.owl\""), "{how}: not annotated:\n{built}");
        assert!(!dir.join("slim.owl.tmp.owl").exists(), "{how}: the staging file is left behind");
    };
    let (ok, err) = make_from_makefile(&dir, makefile, &["-B", "slim.owl"]);
    assert!(ok, "the build from the Makefile failed:\n{err}");
    check("from the Makefile");

    let planned = std::process::Command::new(BIN)
        .args(["make", "--regenerate", "--plan-only"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    std::fs::remove_file(dir.join("slim.owl")).unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "slim.owl"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build from the plan alone failed:\n{}", String::from_utf8_lossy(&out.stderr));
    check("from the plan alone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A line that only reads a file, or goes to a directory, stops the recipe where
/// that is not there, as it stops make: the target is not made, and the build
/// fails, from the Makefile and from the plan alone.
#[test]
fn a_line_that_only_reads_stops_the_recipe_where_it_fails() {
    let dir = workdir("reading-lines");
    let lines = [
        ("cat", "cat missing.txt"),
        ("sort", "sort missing.txt"),
        ("head", "head -1 missing.txt"),
        ("tail", "tail -1 missing.txt"),
        ("cut", "cut -f1 missing.txt"),
        ("uniq", "uniq missing.txt"),
        ("cd", "cd missing-dir"),
        ("not", "! grep -q made here.txt"),
        ("cp", "cp here.txt"),
    ];
    std::fs::write(dir.join("here.txt"), "made here\n").unwrap();
    let rules: String = lines.iter().map(|(name, line)| format!("{name}.txt:\n\t{line}\n\techo made > $@\n\n")).collect();
    let readable = "read.txt:\n\tcat here.txt\n\tcd .\n\techo made > $@\n";
    let makefile = format!("all: {}read.txt\n\n{rules}{readable}", lines.map(|(n, _)| format!("{n}.txt ")).concat());
    let check = |how: &str, target: &str| {
        let out = std::process::Command::new(BIN).args(["make", target]).current_dir(&dir).output().expect("running om");
        let made = dir.join(target).exists();
        let _ = std::fs::remove_file(dir.join(target));
        let wanted = target == "read.txt";
        assert_eq!((out.status.success(), made), (wanted, wanted), "{how}: {target}\n{}", String::from_utf8_lossy(&out.stderr));
    };
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    let targets = || lines.iter().map(|(name, _)| format!("{name}.txt")).chain(["read.txt".to_string()]);
    targets().for_each(|t| check("from the Makefile", &t));

    let planned = std::process::Command::new(BIN)
        .args(["make", "--regenerate", "--plan-only"])
        .current_dir(&dir)
        .output()
        .expect("running om");
    assert!(planned.status.success(), "{}", String::from_utf8_lossy(&planned.stderr));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    targets().for_each(|t| check("from the plan alone", &t));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command that only shows the target leaves the ontology as the command before
/// it made it, and not as a reading of the file it was shown would have it: an
/// OBO document written unchecked holds both names of a class, and a reading of
/// it one.
#[test]
fn a_target_a_command_shows_is_written_as_its_ontology_stands() {
    let root = workdir("shown-target");
    std::fs::write(
        root.join("named.ofn"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/named.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/X_1>))\n\
         AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/X_1> \"one\")\n\
         AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/X_1> \"other\")\n)\n",
    )
    .unwrap();
    let build = |after: &str| {
        let targets = format!(
            "  - target: shown.obo\n    input: named.ofn\n    needs: [named.ofn]\n    steps:\n\
             \x20     - op: convert\n        format: obo\n        check: false\n{after}"
        );
        let (ok, err) = make_own_plan(&root, &targets, &["shown.obo"]);
        assert!(ok, "the build failed:\n{err}");
        std::fs::read_to_string(root.join("shown.obo")).unwrap()
    };
    let written = build("");
    assert!(written.contains("name: one\n") && written.contains("name: other\n"), "{written}");
    assert_eq!(build("      - op: shell\n        command: cat shown.obo\n"), written);
    let _ = std::fs::remove_dir_all(&root);
}

/// A class with an annotated definition, and an individual asserted to be one.
const EMULATED_SOURCE: &str = "Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
    Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
    Ontology(<http://example.org/source.owl>\n\
    Declaration(Class(obo:TINY_0000001))\n\
    Declaration(NamedIndividual(obo:TINY_0000002))\n\
    Declaration(AnnotationProperty(obo:IAO_0000115))\n\
    AnnotationAssertion(Annotation(rdfs:comment \"said so\") obo:IAO_0000115 obo:TINY_0000001 \"a thing\")\n\
    ClassAssertion(obo:TINY_0000001 obo:TINY_0000002)\n)\n";

/// An owlmake process a build starts writes as the build does.
///
/// A standard build emulates ODK 1.6.1 and so ROBOT 1.9.10: its OBO has no
/// `[Instance]` frame, and its OBO Graphs JSON nests a definition's axiom
/// annotations as the definition's own `meta`. Each target here converts
/// `source.ofn` in an owlmake process of its own, started by one of the three
/// routes a build has: the build spawning the command itself, the shell running
/// a line whose launcher is rewritten to the owlmake binary, and the shell
/// finding `robot` on `PATH`.
#[test]
fn a_process_the_build_starts_writes_as_the_plan_emulates() {
    const ROUTES: [(&str, &str); 3] = [
        ("spawned", "robot convert --input source.ofn -f FORMAT -o spawned.FORMAT"),
        (
            "rewritten",
            "robot --catalog catalog-v001.xml convert --input source.ofn -f FORMAT -o rewritten.FORMAT | cat",
        ),
        ("on-path", "if true; then robot convert --input source.ofn -f FORMAT -o on-path.FORMAT; fi"),
    ];
    let root = workdir("emulated-children");
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    let mut plan = String::from(
        "emulate_odk_version: 1.6.1\nid: tiny\nuribase: http://example.org\nedit_format: ofn\ntargets:\n",
    );
    let mut goals = Vec::new();
    for (route, command) in ROUTES {
        for format in ["obo", "json"] {
            plan.push_str(&format!(
                "- target: {route}.{format}\n  steps:\n  - op: shell\n    command: {}\n",
                command.replace("FORMAT", format)
            ));
            goals.push(format!("{route}.{format}"));
        }
    }
    std::fs::write(root.join("owlmake.yaml"), plan).unwrap();
    std::fs::write(
        ont.join("tiny-edit.ofn"),
        "Prefix(:=<http://example.org/tiny/>)\nOntology(<http://example.org/tiny.owl>\n)\n",
    )
    .unwrap();
    std::fs::write(ont.join("source.ofn"), EMULATED_SOURCE).unwrap();
    let out = std::process::Command::new(BIN)
        .arg("make")
        .args(&goals)
        .current_dir(&ont)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    for (route, _) in ROUTES {
        let obo = std::fs::read_to_string(ont.join(format!("{route}.obo"))).unwrap();
        assert!(
            obo.contains("[Term]") && !obo.contains("[Instance]"),
            "{route}: the OBO is not what ODK 1.6.1 writes:\n{obo}"
        );
        let json = std::fs::read_to_string(ont.join(format!("{route}.json"))).unwrap();
        assert!(
            json.contains("said so"),
            "{route}: the definition's axiom annotation is not nested as ROBOT 1.9.10 nests it:\n{json}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A plan that states a ROBOT version writes named individuals as that version
/// does, in the build's own process and in one the build starts: no `[Instance]`
/// frame in its OBO, and no edge in its OBO Graphs JSON for an individual's
/// existential. ROBOT 1.9.6 to 1.9.11 write one and the same document here
/// (`named-individuals.robot.*`), so whichever is stated decides it, the version
/// whose conventions a build that states none follows among them. A plan that
/// states none writes both.
#[test]
fn a_stated_robot_version_decides_how_named_individuals_are_written() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    let recorded = |name: &str| std::fs::read_to_string(fixtures.join(name)).unwrap();
    let mut targets = String::new();
    for format in ["obo", "json"] {
        targets.push_str(&format!(
            "- target: here.{format}\n  input: individuals.ofn\n  needs: [individuals.ofn]\n  steps:\n  \
             - {{op: convert, format: {format}, check: false, output: here.{format}}}\n\
             - target: there.{format}\n  needs: [individuals.ofn]\n  steps:\n  - op: shell\n    \
             command: if true; then robot convert --check false -i individuals.ofn -f {format} -o there.{format}; fi\n"
        ));
    }
    let goals = ["here.obo", "there.obo", "here.json", "there.json"];
    let built = |stated: &str| -> Vec<(&str, String)> {
        let root = workdir("stated-robot");
        std::fs::write(root.join("individuals.ofn"), recorded("named-individuals.ofn")).unwrap();
        let (ok, said) = make_own_plan_stating(&root, stated, &targets, &goals);
        assert!(ok, "`{stated}` did not build:\n{said}");
        let made = goals.map(|g| (g, std::fs::read_to_string(root.join(g)).unwrap())).to_vec();
        let _ = std::fs::remove_dir_all(&root);
        made
    };
    for version in ["1.9.6", "1.9.7", "1.9.10", "1.9.11"] {
        for (target, made) in built(&format!("emulate_robot_version: {version}\n")) {
            let format = target.rsplit('.').next().unwrap();
            assert_eq!(made, recorded(&format!("named-individuals.robot.{format}")), "{target} under ROBOT {version}");
        }
    }
    for (target, made) in built("") {
        let own = if target.ends_with(".obo") { "[Instance]" } else { "\"pred\" : \"http://purl.obolibrary.org/obo/TINY_0000009\"" };
        assert!(made.contains(own), "{target} of a plan that states no version lacks `{own}`:\n{made}");
    }
}

/// The ROBOT version a repository's workflows install is what its plan states,
/// whichever version that is, and a repository that names none states none.
#[test]
fn a_plan_states_the_robot_version_the_workflows_install() {
    for (installed, stated) in [(Some("1.9.7"), Some("1.9.7")), (Some("1.9.10"), Some("1.9.10")), (None, None)] {
        let root = workdir("installed-robot");
        let ont = root.join("src/ontology");
        std::fs::create_dir_all(&ont).unwrap();
        std::fs::write(ont.join("Makefile"), "x.obo: x-edit.ofn\n\trobot convert -i $< -f obo -o $@\n").unwrap();
        std::fs::write(ont.join("x-edit.ofn"), "Ontology(<http://example.org/x.owl>)\n").unwrap();
        if let Some(v) = installed {
            std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
            let step = format!("curl -L https://github.com/ontodev/robot/releases/download/v{v}/robot.jar -o robot.jar");
            std::fs::write(root.join(".github/workflows/qc.yml"), format!("jobs:\n  qc:\n    steps:\n    - run: {step}\n")).unwrap();
        }
        let out = std::process::Command::new(BIN)
            .args(["make", "--plan-only", "--regenerate", "-C"])
            .arg(&ont)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
        let line = plan.lines().find_map(|l| l.strip_prefix("emulate_robot_version: "));
        assert_eq!(line, stated, "installed {installed:?}:\n{plan}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A hand-written Makefile whose recipes run plain `robot` runs the one of the image the
/// repository is built in, which its wrapper script or its workflow names, so the plan states
/// that image's release and a build from the plan alone writes as it does: the OBO of
/// `named-individuals.robot.obo` is what ROBOT 1.9.10 of `odkfull:v1.6.1` wrote for the
/// recipe here, without an `[Instance]` frame. The image provides no program a recipe names
/// another way, and none where a workflow installs one.
#[test]
fn a_plan_states_the_release_of_the_image_whose_robot_its_recipes_run() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    let recorded = |name: &str| std::fs::read_to_string(fixtures.join(name)).unwrap();
    let wrapper = "docker run -v $PWD/:/work -w /work --rm -ti obolibrary/odkfull:v1.6.1 \"$@\"\n";
    let in_image = "jobs:\n  build:\n    container: obolibrary/odklite:v1.6\n    steps:\n    - run: make all\n";
    let installs = "jobs:\n  build:\n    container: obolibrary/odkfull:v1.6.1\n    steps:\n    \
                    - run: curl -L https://github.com/ontodev/robot/releases/download/v1.9.7/robot.jar -o robot.jar\n";
    let command = "$(ROBOT) convert --check false -i $< -f obo -o $@";
    let cases = [
        ("ROBOT = robot\n", command, Some(wrapper), None, "emulate_odk_version: 1.6.1"),
        ("ROBOT = robot --catalog catalog-v001.xml\n", command, None, Some(in_image), "emulate_odk_version: 1.6.0"),
        ("", "robot convert --check false -i $< -f obo -o $@", Some(wrapper), Some(in_image), "emulate_odk_version: 1.6.1"),
        ("ROBOT = robot\n", command, Some(wrapper), Some(installs), "emulate_robot_version: 1.9.7"),
        ("ROBOT = ../bin/robot\n", command, Some(wrapper), None, ""),
        ("ROBOT = java -jar ../robot.jar\n", command, Some(wrapper), None, ""),
    ];
    for (robot, recipe, script, workflow, stated) in cases {
        let root = workdir("image-robot");
        let write = |file: &str, text: &str| {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), text).unwrap();
        };
        write("Makefile", &format!("{robot}x.obo: x.ofn\n\t{recipe}\n"));
        write("x.ofn", &recorded("named-individuals.ofn"));
        if let Some(text) = script {
            write("odk.sh", text);
        }
        if let Some(text) = workflow {
            write(".github/workflows/build.yaml", text);
        }
        let om = |args: &[&str]| {
            let out = std::process::Command::new(BIN).arg("make").args(args).current_dir(&root).output().unwrap();
            assert!(out.status.success(), "{robot}{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
        };
        om(&["--plan-only", "--regenerate"]);
        let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
        let says: Vec<&str> = plan.lines().filter(|l| l.starts_with("emulate_")).collect();
        assert_eq!(says.join("\n"), stated, "{robot}{script:?} {workflow:?}:\n{plan}");
        std::fs::remove_file(root.join("Makefile")).unwrap();
        let _ = std::fs::remove_file(root.join("odk.sh"));
        let _ = std::fs::remove_dir_all(root.join(".github"));
        om(&["x.obo"]);
        let made = std::fs::read_to_string(root.join("x.obo")).unwrap();
        if stated.is_empty() {
            assert!(made.contains("[Instance]"), "{robot}:\n{made}");
        } else {
            assert_eq!(made, recorded("named-individuals.robot.obo"), "{robot}{script:?} {workflow:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A plan of the repository's own (`use_builtin_rules: false`) with `targets`,
/// written at `root` beside `source.ofn` and built there with `om make <goals>`;
/// whether the build succeeded, and what it reported.
fn make_own_plan(root: &Path, targets: &str, goals: &[&str]) -> (bool, String) {
    make_own_plan_stating(root, "", targets, goals)
}

/// As [`make_own_plan`], the plan stating `fields` besides its targets.
fn make_own_plan_stating(root: &Path, fields: &str, targets: &str, goals: &[&str]) -> (bool, String) {
    make_own_plan_under(root, fields, targets, goals, &[])
}

/// As [`make_own_plan_stating`], the build run with each of `env` in its
/// environment.
fn make_own_plan_under(root: &Path, fields: &str, targets: &str, goals: &[&str], env: &[(&str, String)]) -> (bool, String) {
    std::fs::write(
        root.join("owlmake.yaml"),
        format!(
            "id: ex\n\
             version: '2026-10-05'\n\
             use_builtin_rules: false\n\
             {fields}targets:\n{targets}"
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("source.ofn"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/source.owl>\n\
         Declaration(Class(<http://example.org/A>))\n\
         AnnotationAssertion(rdfs:label <http://example.org/A> \"a thing\")\n)\n",
    )
    .unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B"])
        .args(goals)
        .envs(env.iter().map(|(name, value)| (name, value)))
        .current_dir(root)
        .output()
        .expect("running om");
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// A target made by shell commands alone is the file they leave, whatever its
/// extension. A `.json` names OBO Graphs JSON as an ontology format, but a later
/// command that merely names the file (`cat`, `ls`) gives nothing a model to read,
/// so the file is not parsed as one, with `side_effect_only` as without, and
/// nothing is written beside it.
#[test]
fn a_shell_built_data_file_is_not_read_as_an_ontology() {
    let root = workdir("shell-json");
    let write = |file: &str, json: &str| format!("\"echo '{json}' > {file}\"");
    let targets = format!(
        "  - target: stats.json\n    steps:\n\
         \x20     - op: shell\n        command: {}\n\
         \x20     - op: shell\n        command: cat stats.json\n\
         \x20 - target: listed.json\n    steps:\n\
         \x20     - op: shell\n        command: {}\n\
         \x20     - op: shell\n        command: ls listed.json\n\
         \x20 - target: marked.json\n    side_effect_only: true\n    steps:\n\
         \x20     - op: shell\n        command: {}\n\
         \x20     - op: shell\n        command: cat marked.json\n\
         \x20 - target: graph.json\n    steps:\n\
         \x20     - op: shell\n        command: {}\n\
         \x20     - op: shell\n        command: echo s2\n",
        write("stats.json", r#"{\"widgets\": 3}"#),
        write("listed.json", r#"{\"widgets\": 4}"#),
        write("marked.json", r#"{\"widgets\": 5}"#),
        write("graph.json", r#"{\"graphs\": []}"#),
    );
    let (ok, err) = make_own_plan(&root, &targets, &["stats.json", "listed.json", "marked.json", "graph.json"]);
    assert!(ok, "the build failed:\n{err}");
    for (file, json) in [
        ("stats.json", r#"{"widgets": 3}"#),
        ("listed.json", r#"{"widgets": 4}"#),
        ("marked.json", r#"{"widgets": 5}"#),
        ("graph.json", r#"{"graphs": []}"#),
    ] {
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap().trim(), json, "{file}");
    }
    let mut left: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
    left.sort();
    assert_eq!(
        left,
        ["graph.json", "listed.json", "marked.json", "owlmake.yaml", "source.ofn", "stats.json"],
        "the build left files beside its targets"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A command that fails is reported by how it ended and as its step wrote it: the
/// exit status as a number, the signal by name when a signal ended it, and a
/// `jq` step as `jq …`, without the path of the program that ran it.
#[test]
fn a_failed_command_is_reported_by_its_exit_status_or_its_signal() {
    let root = workdir("exit-report");
    let targets = "  - target: a\n    steps:\n      - op: shell\n        command: exit 3\n\
                   \x20 - target: c\n    steps:\n      - op: shell\n        command: kill -9 $$\n\
                   \x20 - target: t\n    steps:\n      - op: shell\n        command: kill -TERM $$\n\
                   \x20 - target: s\n    steps:\n      - op: shell\n        command: kill -SEGV $$\n\
                   \x20 - target: i\n    steps:\n      - op: shell\n        command: kill -INT $$\n\
                   \x20 - target: j.json\n    steps:\n      - op: jq\n        args: ['.', missing.json]\n\
                   \x20 - target: k.json\n    steps:\n      - op: shell\n        command: jq . missing.json > k.json || exit 4\n";
    let (ok, err) = make_own_plan(&root, targets, &["-k", "a", "c", "t", "s", "i", "j.json", "k.json"]);
    assert!(!ok, "the build succeeded:\n{err}");
    for said in [
        "recipe command failed (exit 3):\n  exit 3",
        "recipe command failed (Killed):\n  kill -9 $$",
        "recipe command failed (Terminated):\n  kill -TERM $$",
        "recipe command failed (Segmentation fault",
        "recipe command failed (Interrupt):\n  kill -INT $$",
        "command failed (exit 2): jq . missing.json\n",
        "recipe command failed (exit 4):\n  jq . missing.json > k.json || exit 4",
    ] {
        assert!(err.contains(said), "no {said:?} in:\n{err}");
    }
    for unsaid in ["exit Some", "exit None", &format!("{BIN} jq")] {
        assert!(!err.contains(unsaid), "{unsaid:?} in:\n{err}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A build that fails exits 2, whatever it fails at, as GNU Make 4.3 does for
/// each of these; a recipe that starts a make reads that status. It is so from
/// the plan alone, and under the name of a target that is a command of its own.
/// An ontology command that fails exits 1.
#[test]
fn a_build_that_fails_exits_2() {
    let makefile = "x.txt:\n\tfalse\n\n\
                    seven:\n\texit 7\n\n\
                    nested:\n\t$(MAKE) x.txt\n\n\
                    told:\n\t$(MAKE) x.txt; echo $$? > told.txt\n\n\
                    ok:\n\ttrue\n\n\
                    two: x.txt ok\n\n\
                    test: x.txt\n\n\
                    lacks: absent.txt\n\ttrue\n\n\
                    .PHONY: seven nested told ok two test lacks\n";
    let runs: [(&[&str], i32); 13] = [
        (&["make", "x.txt"], 2),
        (&["make"], 2),
        (&[], 2),
        (&["make", "seven"], 2),
        (&["make", "nested"], 2),
        (&["make", "lacks"], 2),
        (&["make", "no-such-target"], 2),
        (&["make", "-k", "two"], 2),
        (&["make", "-j2", "two"], 2),
        (&["make", "-C", "no-such-directory"], 2),
        (&["test"], 2),
        (&["make", "ok"], 0),
        (&["convert", "-i", "absent.owl", "-o", "out.owl"], 1),
    ];
    for plan_alone in [false, true] {
        let dir = workdir(&format!("build-status-{plan_alone}"));
        std::fs::write(dir.join("Makefile"), makefile).unwrap();
        let om = |args: &[&str]| {
            let out = std::process::Command::new(BIN).args(args).current_dir(&dir).output().expect("running om");
            (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        if plan_alone {
            let (status, said) = om(&["make", "--plan-only", "--regenerate"]);
            assert_eq!(status, Some(0), "writing the plan failed:\n{said}");
            std::fs::remove_file(dir.join("Makefile")).unwrap();
        }
        for (args, expected) in runs {
            let (status, said) = om(args);
            assert_eq!(status, Some(expected), "`om {}`, plan alone {plan_alone}:\n{said}", args.join(" "));
        }
        let (status, said) = om(&["make", "told"]);
        assert_eq!(status, Some(0), "{said}");
        assert_eq!(std::fs::read_to_string(dir.join("told.txt")).unwrap(), "2\n", "the status a recipe's make gave:\n{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A target that failed is reported failed by every path that reaches it in the
/// same run, which goes on past it (`-k`), and is not built again. `broken.obo` is made by the recipe of
/// `broken.txt` (`made_by`), as chebi_obo_slim's `chebi_slim.obo` is by that of
/// `chebi_slim.owl`, so `all` reaches that recipe once for `broken.txt` and again for
/// `broken.obo`. The second is the same failure, not a pass.
#[test]
fn a_target_that_failed_is_reported_failed_wherever_it_is_reached_again() {
    let root = workdir("failed-reached-again");
    let targets = "  - target: broken.txt\n    steps:\n      - op: shell\n        command: echo tried >> tries.txt && exit 3\n\
                   \x20 - target: broken.obo\n    made_by: broken.txt\n\
                   \x20 - target: all\n    needs: [broken.txt, broken.obo]\n";
    let (ok, err) = make_own_plan_stating(&root, "phony: [all]\n", targets, &["-k", "all"]);
    assert!(!ok, "the build succeeded:\n{err}");
    assert!(!err.contains("[PASS] broken.txt"), "a target that failed was reported passed:\n{err}");
    let again = "[FAIL] broken.obo: one run of a recipe makes `broken.obo` with `broken.txt`, and it failed for `broken.txt`";
    assert!(err.contains(again), "the second path to the recipe that failed did not report it:\n{err}");
    assert_eq!(
        std::fs::read_to_string(root.join("tries.txt")).unwrap_or_default(),
        "tried\n",
        "a target that failed was built again in the same run:\n{err}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A file that needs a phony target is made again on every run of a release, as
/// GNU Make makes it: a release artefact (`forced.txt`), and a file one is made
/// from (`note.txt`, under a standard build's `tiny.owl`). One that needs the
/// phony target only to be there first is left as it is.
#[test]
fn a_release_makes_again_what_needs_a_phony_target() {
    let build = |dir: &Path, plan: &str, goals: &[&str]| -> String {
        std::fs::write(dir.join("owlmake.yaml"), plan).unwrap();
        let out = std::process::Command::new(BIN).arg("make").args(goals).current_dir(dir).output().expect("running om");
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "the build failed:\n{said}");
        said
    };
    let holds = |dir: &Path, file: &str| std::fs::read_to_string(dir.join(file)).unwrap();

    let dir = workdir("phony-need-of-an-artefact");
    for file in ["forced.txt", "kept.txt"] {
        std::fs::write(dir.join(file), "stale\n").unwrap();
    }
    let step = |file: &str| format!("  steps:\n  - {{op: shell, command: 'echo fresh > {file}'}}\n");
    let said = build(
        &dir,
        &format!(
            "id: ex\nversion: '2026-10-05'\n\
             use_builtin_rules: false\nphony: [.FORCE]\ntargets:\n- target: .FORCE\n\
             - target: forced.txt\n  artefact: true\n  needs: [.FORCE]\n{}\
             - target: kept.txt\n  artefact: true\n  needs: [.FORCE]\n  order_only: [.FORCE]\n{}",
            step("forced.txt"),
            step("kept.txt"),
        ),
        &["forced.txt", "kept.txt"],
    );
    assert_eq!(holds(&dir, "forced.txt"), "fresh\n", "{said}");
    assert_eq!(holds(&dir, "kept.txt"), "stale\n", "{said}");
    let _ = std::fs::remove_dir_all(&dir);

    let dir = workdir("phony-need-under-an-artefact");
    std::fs::write(dir.join("note.txt"), "stale\n").unwrap();
    std::fs::write(
        dir.join("tiny-edit.owl"),
        "Ontology(<http://purl.obolibrary.org/obo/tiny.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/TINY_1>))\n)\n",
    )
    .unwrap();
    let said = build(
        &dir,
        &format!(
            "id: tiny\nphony: [.FORCE]\ntargets:\n- target: .FORCE\n\
             - target: note.txt\n  needs: [.FORCE]\n{}\
             - target: tiny.owl\n  extends: true\n  needs: [note.txt]\n",
            step("note.txt"),
        ),
        &["tiny.owl"],
    );
    assert_eq!(holds(&dir, "note.txt"), "fresh\n", "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The prefix options a chain states before its first command bind for every
/// command of it, as a command line's own do: what `--add-prefixes` (read from
/// its file as the step runs) and `--add-prefix` bind is declared by the
/// document written — by a functional-syntax document, and not as an OBO
/// document's `idspace` — and what `--prefix` binds is not. A command that
/// builds its ontology afresh, as `filter` does, hands them on. As ROBOT 1.9.11
/// runs `robot --add-prefixes ctx.json --add-prefix "baz: …" --prefix "bar: …"
/// annotate -i source.ofn --annotation foo:p x --annotation bar:q y
/// --annotation baz:r z`, and `robot --add-prefixes ctx.json --add-prefix
/// "baz: …" filter -i source.ofn --term http://example.org/A annotate
/// --annotation foo:p x --annotation baz:r z`.
#[test]
fn a_chains_prefix_options_bind_for_each_of_its_commands() {
    let root = workdir("chain-prefixes");
    std::fs::write(root.join("ctx.json"), "{\"@context\": {\"foo\": \"http://example.org/foo#\"}}\n").unwrap();
    let mut targets: String = ["ofn", "obo"]
        .iter()
        .map(|format| {
            format!(
                "  - target: stamped.{format}\n    input: source.ofn\n    needs: [source.ofn, ctx.json]\n    steps:\n\
                 \x20     - op: prefixes\n        add_prefixes: [ctx.json]\n\
                 \x20       add_prefix: ['baz: http://example.org/baz#']\n\
                 \x20       prefix: ['bar: http://example.org/bar#']\n\
                 \x20     - op: annotate\n        annotations:\n\
                 \x20         - {{property: 'foo:p', value: x}}\n\
                 \x20         - {{property: 'bar:q', value: y}}\n\
                 \x20         - {{property: 'baz:r', value: z}}\n"
            )
        })
        .collect();
    targets.push_str(
        "  - target: filtered.ofn\n    input: source.ofn\n    needs: [source.ofn, ctx.json]\n    steps:\n\
         \x20     - op: prefixes\n        add_prefixes: [ctx.json]\n\
         \x20       add_prefix: ['baz: http://example.org/baz#']\n\
         \x20     - op: filter\n        terms: ['http://example.org/A']\n\
         \x20     - op: annotate\n        annotations:\n\
         \x20         - {property: 'foo:p', value: x}\n\
         \x20         - {property: 'baz:r', value: z}\n",
    );
    let built = ["stamped.ofn", "stamped.obo", "filtered.ofn"];
    // ROBOT writes the properties in OBO as `p`, `q` and `r`, so the plan names its release.
    let release = "emulate_odk_version: 1.7.0\nemulate_robot_version: 1.9.11\n";
    let (ok, err) = make_own_plan_stating(&root, release, &targets, &built);
    assert!(ok, "the build failed:\n{err}");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for (target, robot) in built.iter().zip([
        "chain-prefixes.robot.ofn",
        "chain-prefixes.robot.obo",
        "chain-prefixes-filtered.robot.ofn",
    ]) {
        assert_eq!(
            std::fs::read_to_string(root.join(target)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{target}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A `prefixes` step makes the context afresh: what one command's own options
/// added is gone once the step before the next command restates the chain's,
/// and stays when the chain stated it. As ROBOT 1.9.11 writes
/// `template --add-prefix "zz: …" --template own-prefix.tsv annotate
/// --annotation rdfs:comment x` and the same with `--add-prefix` stated first.
#[test]
fn a_prefixes_step_makes_the_context_afresh() {
    let root = workdir("prefix-scope");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    std::fs::copy(fixtures.join("own-prefix.tsv"), root.join("own-prefix.tsv")).unwrap();
    let target = |name: &str, between: &str| {
        format!(
            "  - target: {name}\n    needs: [own-prefix.tsv]\n    steps:\n\
             \x20     - op: prefixes\n        add_prefix: ['zz: http://example.org/zz#']\n\
             \x20     - op: template\n        templates: [own-prefix.tsv]\n\
             {between}\
             \x20     - op: annotate\n        annotations:\n\
             \x20         - {{property: 'rdfs:comment', value: x}}\n"
        )
    };
    let targets = target("own.ofn", "      - op: prefixes\n") + &target("chain.ofn", "");
    let (ok, err) = make_own_plan(&root, &targets, &["own.ofn", "chain.ofn"]);
    assert!(ok, "the build failed:\n{err}");
    for (built, robot) in [("own.ofn", "own-add-prefix.robot.ofn"), ("chain.ofn", "chain-add-prefix.robot.ofn")] {
        assert_eq!(
            std::fs::read_to_string(root.join(built)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{built}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A template step fails on a row it cannot read unless the recipe says
/// `--force true`, and with it reports the row and leaves it out. As ROBOT
/// 1.9.11 refuses `template --template template-force.tsv`, whose `ex:2` names
/// nothing, and writes the other two rows with `--force true`.
#[test]
fn a_template_step_fails_on_an_unreadable_row_unless_forced() {
    let root = workdir("template-force");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    std::fs::copy(fixtures.join("template-force.tsv"), root.join("template-force.tsv")).unwrap();
    let targets = "  - target: unforced.ofn\n    needs: [template-force.tsv]\n    steps:\n\
                   \x20     - op: template\n        templates: [template-force.tsv]\n\
                   \x20 - target: forced.ofn\n    needs: [template-force.tsv]\n    steps:\n\
                   \x20     - op: template\n        templates: [template-force.tsv]\n        force: true\n";
    let (ok, err) = make_own_plan(&root, targets, &["unforced.ofn"]);
    assert!(!ok && err.contains("could not interpret 'ex:2'"), "the build should refuse the row:\n{err}");
    let (ok, err) = make_own_plan(&root, targets, &["forced.ofn"]);
    assert!(ok, "the build failed:\n{err}");
    assert_eq!(
        std::fs::read_to_string(root.join("forced.ofn")).unwrap(),
        std::fs::read_to_string(fixtures.join("template-force.robot.ofn")).unwrap()
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned annotate step does everything its options say, as ROBOT 1.9.11
/// does it: merge an annotation file, annotate the axioms with where they are
/// derived from, assert what defines each entity, and, under a plan that emulates
/// it, replace the annotations of the axioms.
#[test]
fn a_planned_annotate_does_what_every_option_says() {
    let root = workdir("annotate-options");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in ["annotate-options.ofn", "annotate-options-extra.ofn", "annotate-options-subclasses.ofn"] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    let targets = "  - target: all.ofn\n    input: annotate-options.ofn\n\
                   \x20   needs: [annotate-options.ofn, annotate-options-extra.ofn]\n    steps:\n\
                   \x20     - op: annotate\n        annotations:\n\
                   \x20         - {property: 'dc:creator', value: me}\n\
                   \x20       annotation_files: [annotate-options-extra.ofn]\n\
                   \x20       annotate_derived_from: true\n        annotate_defined_by: true\n\
                   \x20 - target: axiom.ofn\n    input: annotate-options-subclasses.ofn\n\
                   \x20   needs: [annotate-options-subclasses.ofn]\n    steps:\n\
                   \x20     - op: annotate\n\
                   \x20       axiom_annotations: ['rdfs:comment', x, 'rdfs:comment', y, 'dc:source', s]\n";
    let (ok, err) = make_own_plan_stating(&root, "emulate_robot_version: 1.9.11\n", targets, &["all.ofn", "axiom.ofn"]);
    assert!(ok, "the build failed:\n{err}");
    for (target, robot) in [
        ("all.ofn", "annotate-options.all.robot.ofn"),
        ("axiom.ofn", "annotate-options-subclasses.axiom.robot.ofn"),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.join(target)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{target}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned repair does everything its options say, as ROBOT 1.9.11 does, which its
/// plan emulates: it moves the annotations of the properties a step names and of those
/// its file lists, and merges axiom annotations before it migrates. A file it names that
/// is not there fails the build.
#[test]
fn a_planned_repair_does_what_every_option_says() {
    let root = workdir("repair-options");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in ["repair-deprecated.ofn", "repair-deprecated.properties.txt"] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    let target = |name: &str, file: &str, options: &str| {
        format!(
            "  - target: {name}\n    input: repair-deprecated.ofn\n    needs: [repair-deprecated.ofn{file}]\n\
             \x20   steps:\n      - op: repair\n{options}"
        )
    };
    let targets = [
        target("migrate.ofn", "", "        invalid_references: true\n        annotation_properties: ['oboInOwl:hasDbXref']\n"),
        target(
            "file.ofn",
            ", repair-deprecated.properties.txt",
            "        invalid_references: true\n        annotation_properties_file: repair-deprecated.properties.txt\n",
        ),
        target("both.ofn", "", "        invalid_references: true\n        merge_axiom_annotations: true\n"),
        target("missing.ofn", "", "        invalid_references: true\n        annotation_properties_file: absent.txt\n"),
    ]
    .concat();
    let emulated = "emulate_robot_version: 1.9.11\n";
    let built = ["migrate.ofn", "file.ofn", "both.ofn"];
    let (ok, err) = make_own_plan_stating(&root, emulated, &targets, &built);
    assert!(ok, "the build failed:\n{err}");
    for target in built {
        let robot = format!("repair-deprecated.{}.robot.ofn", target.trim_end_matches(".ofn"));
        assert_eq!(
            std::fs::read_to_string(root.join(target)).unwrap(),
            std::fs::read_to_string(fixtures.join(&robot)).unwrap(),
            "{target}"
        );
    }
    let (ok, err) = make_own_plan_stating(&root, emulated, &targets, &["missing.ofn"]);
    assert!(!ok && err.contains("absent.txt"), "the build should fail on the missing file:\n{err}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A command's `-o` part way through a chain writes the ontology there as a
/// closing write would, and the chain goes on with the ontology itself rather
/// than with what the file reads back as: the anonymous individual keeps its
/// label. The file declares what its imports decide, and a functional one
/// written on the way to a target in another format banners each entity with
/// the label its imports give it. As ROBOT 1.9.11 writes
/// `closure-declarations.ofn` with `convert -o mid.owl convert -o mid.ofn
/// convert -o onwards.ofn`, and `diff-imports.ofn` with `convert -o
/// labelled.ofn convert -o onwards.owl`.
#[test]
fn a_write_part_way_through_a_chain_goes_on_with_the_ontology() {
    let root = workdir("write-part-way");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in [
        "closure-declarations.ofn",
        "closure-declarations-child.ofn",
        "diff-imports.ofn",
        "diff-imports-child.ofn",
    ] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    std::fs::write(
        root.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         \x20 <uri name=\"http://example.org/closure-declarations-child.owl\" uri=\"closure-declarations-child.ofn\"/>\n\
         \x20 <uri name=\"http://example.org/diff-imports-child\" uri=\"diff-imports-child.ofn\"/>\n\
         </catalog>\n",
    )
    .unwrap();
    std::fs::write(
        root.join("owlmake.yaml"),
        "id: ex\nversion: '2026-10-05'\n\
         use_builtin_rules: false\ncatalog_file: catalog-v001.xml\ntargets:\n\
         \x20 - target: onwards.ofn\n    input: closure-declarations.ofn\n\
         \x20   needs: [closure-declarations.ofn, closure-declarations-child.ofn]\n    steps:\n\
         \x20     - op: write\n        output: mid.owl\n\
         \x20     - op: write\n        output: mid.ofn\n\
         \x20 - target: onwards.owl\n    input: diff-imports.ofn\n\
         \x20   needs: [diff-imports.ofn, diff-imports-child.ofn]\n    steps:\n\
         \x20     - op: write\n        output: labelled.ofn\n",
    )
    .unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B", "onwards.ofn", "onwards.owl"])
        .current_dir(&root)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    for (built, robot) in [
        ("mid.owl", "closure-declarations.robot.owl"),
        ("mid.ofn", "closure-declarations.robot.ofn"),
        ("onwards.ofn", "closure-declarations.robot.ofn"),
        ("labelled.ofn", "diff-imports.robot.ofn"),
        ("onwards.owl", "diff-imports.robot.owl"),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.join(built)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{built}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned write, part way through a chain or closing it, declares as the
/// ontology stands where it is written: once a step has changed it, none of the
/// entities only its import names and nothing declares; while none has, those
/// too. A `reason` and a `merge` change it whatever they do, and a step that
/// fails where the recipe lets it leaves it as it was. As ROBOT 1.9.11 writes
/// `closure-declarations.ofn` with `remove --term … -o changed-mid.ofn convert
/// -o changed.ofn`, with `convert -o unchanged-mid.ofn convert -o
/// unchanged.ofn`, and with a `reason` and a `merge` that add nothing.
#[test]
fn a_planned_write_declares_as_the_ontology_stands() {
    let root = workdir("closure-declarations");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in ["closure-declarations.ofn", "closure-declarations-child.ofn"] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    std::fs::copy(fixtures.join("closure-declarations-catalog.xml"), root.join("catalog-v001.xml")).unwrap();
    let target = |name: &str, steps: &str| {
        format!(
            "  - target: {name}\n    input: closure-declarations.ofn\n\
             \x20   needs: [closure-declarations.ofn, closure-declarations-child.ofn]\n    steps:\n{steps}"
        )
    };
    let targets = target(
        "changed.ofn",
        "      - op: remove-terms\n        terms: ['http://example.org/c#A']\n\
         \x20     - op: write\n        output: changed-mid.ofn\n",
    ) + &target("unchanged.ofn", "      - op: write\n        output: unchanged-mid.ofn\n")
        + &target(
            "reasoned.ofn",
            "      - op: reason\n        reasoner: elk\n        axiom_generators: [ClassAssertion]\n\
             \x20       remove_redundant_subclass_axioms: false\n",
        )
        + &target("merged.ofn", "      - op: merge\n        collapse_import_closure: false\n")
        + &target(
            "tolerated.ofn",
            "      - op: may-fail\n        steps:\n\
             \x20       - op: reason\n          reasoner: no-such-reasoner\n\
             \x20     - op: convert\n",
        );
    std::fs::write(
        root.join("owlmake.yaml"),
        format!(
            "id: ex\nversion: '2026-10-05'\n\
             use_builtin_rules: false\ncatalog_file: catalog-v001.xml\ntargets:\n{targets}"
        ),
    )
    .unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B", "changed.ofn", "unchanged.ofn", "reasoned.ofn", "merged.ofn", "tolerated.ofn"])
        .current_dir(&root)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    for (built, robot) in [
        ("changed-mid.ofn", "closure-declarations.remove.robot.ofn"),
        ("changed.ofn", "closure-declarations.remove.robot.ofn"),
        ("unchanged-mid.ofn", "closure-declarations.robot.ofn"),
        ("unchanged.ofn", "closure-declarations.robot.ofn"),
        ("reasoned.ofn", "closure-declarations.as-changed.robot.ofn"),
        ("merged.ofn", "closure-declarations.as-changed.robot.ofn"),
        ("tolerated.ofn", "closure-declarations.robot.ofn"),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.join(built)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{built}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned template step that merges adds the generated axioms to its
/// input, which keeps its header and prefixes and counts as changed whatever
/// they add, and under `collapse_import_closure` its imports come out of it;
/// one that does not merge yields the generated axioms alone. As ROBOT 1.9.11's
/// `template` writes each over `closure-declarations.ofn`, with
/// `--merge-before`, `--collapse-import-closure true` or neither.
#[test]
fn a_planned_template_merges_as_robot_merges() {
    let root = workdir("template-merge");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in [
        "closure-declarations.ofn",
        "closure-declarations-child.ofn",
        "closure-declarations-template.tsv",
        "closure-declarations-template-same.tsv",
    ] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    std::fs::copy(fixtures.join("closure-declarations-catalog.xml"), root.join("catalog-v001.xml")).unwrap();
    let target = |name: &str, table: &str, fields: &str| {
        format!(
            "  - target: {name}\n    input: closure-declarations.ofn\n\
             \x20   needs: [closure-declarations.ofn, closure-declarations-child.ofn, {table}]\n    steps:\n\
             \x20     - op: template\n        templates: [{table}]\n{fields}"
        )
    };
    let table = "closure-declarations-template.tsv";
    let targets = target("merged.ofn", table, "        merge: true\n")
        + &target("same.ofn", "closure-declarations-template-same.tsv", "        merge: true\n")
        + &target("collapsed.ofn", table, "        merge: true\n        collapse_import_closure: true\n")
        + &target("alone.ofn", table, "");
    std::fs::write(
        root.join("owlmake.yaml"),
        format!(
            "id: ex\nversion: '2026-10-05'\n\
             use_builtin_rules: false\ncatalog_file: catalog-v001.xml\ntargets:\n{targets}"
        ),
    )
    .unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B", "merged.ofn", "same.ofn", "collapsed.ofn", "alone.ofn"])
        .current_dir(&root)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    for (built, robot) in [
        ("merged.ofn", "closure-declarations.template.robot.ofn"),
        ("same.ofn", "closure-declarations.as-changed.robot.ofn"),
        ("collapsed.ofn", "closure-declarations.template-collapse.robot.ofn"),
        ("alone.ofn", "closure-declarations.template-alone.robot.ofn"),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.join(built)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{built}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned MIREOT extract and a planned template with its ancestors write
/// what ROBOT 1.9.11 writes over `mireot.ofn` and the ontology it imports:
/// lower terms from a file with the input's header annotations, lower, upper
/// and branch terms collapsed to the minimal hierarchy, and a table's terms
/// with the ancestors the input gives them.
#[test]
fn a_planned_mireot_extracts_as_robot_extracts() {
    let root = workdir("mireot");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in ["mireot.ofn", "mireot-child.ofn", "mireot-lower.txt", "mireot-template.tsv"] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    std::fs::copy(fixtures.join("mireot-catalog.xml"), root.join("catalog-v001.xml")).unwrap();
    let target = |name: &str, needs: &str, step: &str| {
        format!("  - target: {name}\n    input: mireot.ofn\n    needs: [mireot.ofn, mireot-child.ofn{needs}]\n    steps:\n{step}")
    };
    let m = "http://example.org/mireot#";
    let targets = target(
        "copy.ofn",
        ", mireot-lower.txt",
        "      - op: extract\n        method: MIREOT\n        lower_term_files: [mireot-lower.txt]\n\
         \x20       copy_ontology_annotations: true\n",
    ) + &target(
        "minimal.ofn",
        "",
        &format!(
            "      - op: extract\n        method: MIREOT\n        lower_terms: ['{m}X', '{m}H']\n\
             \x20       upper_terms: ['{m}Z']\n        branch_from_terms: ['{m}Br']\n        intermediates: minimal\n"
        ),
    ) + &target(
        "template.ofn",
        ", mireot-template.tsv",
        "      - op: template\n        templates: [mireot-template.tsv]\n        ancestors: true\n",
    );
    std::fs::write(
        root.join("owlmake.yaml"),
        format!(
            "id: ex\nversion: '2026-10-10'\n\
             use_builtin_rules: false\ncatalog_file: catalog-v001.xml\ntargets:\n{targets}"
        ),
    )
    .unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B", "copy.ofn", "minimal.ofn", "template.ofn"])
        .current_dir(&root)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    for (built, robot) in [
        ("copy.ofn", "mireot.copy.robot.ofn"),
        ("minimal.ofn", "mireot.minimal.robot.ofn"),
        ("template.ofn", "mireot.template.robot.ofn"),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.join(built)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{built}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned remove and filter do everything their options say, as ROBOT 1.9.11
/// does: a punned term selects both its entities, include and exclude terms
/// and files change the selection, the hierarchy is not re-linked across what
/// goes, and the annotations a property names come off the axioms kept.
#[test]
fn a_planned_remove_and_filter_do_what_every_option_says() {
    let root = workdir("selection-options");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in ["selection-options.ofn", "selection-options-include.txt", "selection-options-exclude.txt"] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    let step = |op: &str, term: &str, exclude: &str, selects: &str| {
        format!(
            "    input: selection-options.ofn\n\
             \x20   needs: [selection-options.ofn, selection-options-include.txt, selection-options-exclude.txt]\n\
             \x20   steps:\n\
             \x20     - op: {op}\n\
             \x20       terms: ['http://example.org/s#{term}']\n\
             \x20       include_terms: ['http://example.org/s#P']\n\
             \x20       include_term_files: [selection-options-include.txt]\n\
             \x20       exclude_terms: ['http://example.org/s#{exclude}']\n\
             \x20       exclude_term_files: [selection-options-exclude.txt]\n\
             \x20       selects: ['{selects}']\n\
             \x20       allow_punning: true\n\
             \x20       preserve_structure: false\n\
             \x20       drop_axiom_annotations: ['oboInOwl:source']\n"
        )
    };
    let targets = format!(
        "  - target: removed.ofn\n{}  - target: filtered.ofn\n{}",
        step("remove-terms", "C", "E", "self descendants"),
        step("filter", "E", "C", "self ancestors annotations"),
    );
    let (ok, err) = make_own_plan(&root, &targets, &["removed.ofn", "filtered.ofn"]);
    assert!(ok, "the build failed:\n{err}");
    for (target, robot) in
        [("removed.ofn", "selection-options.remove.robot.ofn"), ("filtered.ofn", "selection-options.filter.robot.ofn")]
    {
        assert_eq!(
            std::fs::read_to_string(root.join(target)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{target}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned extract and reduce do what their switches say, as ROBOT 1.9.11
/// does: a forced extract builds the module of a term the ontology does not
/// name, and a reduce keeps a redundant axiom that carries an annotation, or
/// reduces only between named classes.
#[test]
fn a_planned_extract_and_reduce_do_what_their_switches_say() {
    let root = workdir("switches");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in ["selection-options.ofn", "reduce-annotated.ofn"] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    let reduce = |target: &str, switch: &str| {
        format!(
            "  - target: {target}\n    input: reduce-annotated.ofn\n    needs: [reduce-annotated.ofn]\n    steps:\n\
             \x20     - op: reduce\n        {switch}: true\n"
        )
    };
    let targets = format!(
        "  - target: extracted.ofn\n    input: selection-options.ofn\n    needs: [selection-options.ofn]\n    steps:\n\
         \x20     - op: extract\n        method: BOT\n        terms: ['http://example.org/s#Z']\n        force: true\n{}{}",
        reduce("preserved.ofn", "preserve_annotated_axioms"),
        reduce("named.ofn", "named_classes_only"),
    );
    let (ok, err) = make_own_plan(&root, &targets, &["extracted.ofn", "preserved.ofn", "named.ofn"]);
    assert!(ok, "the build failed:\n{err}");
    for (target, robot) in [
        ("extracted.ofn", "extract-missing.force.robot.ofn"),
        ("preserved.ofn", "reduce-annotated.preserve.robot.ofn"),
        ("named.ofn", "reduce-annotated.named.robot.ofn"),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.join(target)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{target}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned remove reads its switches where the command does: a `trim` that
/// is neither `true` nor `false` fails the step once something is selected,
/// and says nothing when nothing is, as ROBOT 1.9.11 does.
#[test]
fn a_planned_remove_reads_a_switch_where_the_command_does() {
    let root = workdir("switch-text");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    std::fs::copy(fixtures.join("selection-options.ofn"), root.join("selection-options.ofn")).unwrap();
    let step = |target: &str, term: &str| {
        format!(
            "  - target: {target}\n    input: selection-options.ofn\n    needs: [selection-options.ofn]\n    steps:\n\
             \x20     - op: remove-terms\n        terms: ['http://example.org/s#{term}']\n        trim: 'TRUE'\n"
        )
    };
    let (ok, err) = make_own_plan(&root, &step("kept.ofn", "Z"), &["kept.ofn"]);
    assert!(ok, "the build failed:\n{err}");
    assert_eq!(
        std::fs::read_to_string(root.join("kept.ofn")).unwrap(),
        std::fs::read_to_string(fixtures.join("switch-remove-empty.robot.ofn")).unwrap()
    );
    let (ok, err) = make_own_plan(&root, &step("removed.ofn", "C"), &["removed.ofn"]);
    assert!(!ok, "a step with `trim: TRUE` built");
    assert!(err.contains("BOOLEAN VALUE ERROR arg for trim must be true or false"), "{err}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned merge attributes what it merges and keeps the inputs' ontology
/// annotations as its step says, through each input's imports closure as the
/// plan's catalog resolves it. The expected files are ROBOT 1.9.11's merge
/// with the same options.
#[test]
fn a_planned_merge_attributes_what_it_merges() {
    let root = workdir("merge-provenance");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
    for f in ["merge-prov-p.ofn", "merge-prov-i.ofn", "merge-prov-s.ofn", "merge-prov-j.ofn", "merge-prov-catalog.xml"] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    let merge = |target: &str, options: &str| {
        format!(
            "  - target: {target}\n    input: merge-prov-p.ofn\n    needs: [merge-prov-p.ofn, merge-prov-s.ofn]\n    steps:\n\
             \x20     - op: merge\n        inputs: [merge-prov-p.ofn, merge-prov-s.ofn]\n{options}"
        )
    };
    std::fs::write(
        root.join("owlmake.yaml"),
        format!(
            "id: ex\nversion: '2026-10-05'\n\
             use_builtin_rules: false\ncatalog_file: merge-prov-catalog.xml\ntargets:\n{}{}",
            merge("defined-by.ofn", "        annotate_defined_by: true\n"),
            merge("kept.ofn", "        collapse_import_closure: false\n        include_annotations: true\n"),
        ),
    )
    .unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B", "defined-by.ofn", "kept.ofn"])
        .current_dir(&root)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    for (target, robot) in [
        ("defined-by.ofn", "merge-prov.defined-by.robot.ofn"),
        ("kept.ofn", "merge-prov.keep-imports.annotations.robot.ofn"),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.join(target)).unwrap(),
            std::fs::read_to_string(fixtures.join(robot)).unwrap(),
            "{target}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A build reads an input's imports closure at every depth by one rule: the
/// catalog the plan names, else the IRI itself — the file a `file:` IRI names.
/// An import nested in an imported module is no exception: when it exists, its
/// labels head the sections a functional write gives the entities it names, and
/// when it resolves nowhere, the build fails, naming it.
#[test]
fn a_build_resolves_every_import_of_a_closure_or_fails() {
    let root = workdir("closure-depth");
    std::fs::write(
        root.join("sub.ofn"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/sub>\n\
         Declaration(Class(<http://example.org/sub#S>))\n\
         AnnotationAssertion(rdfs:label <http://example.org/sub#S> \"from a nested import\")\n)\n",
    )
    .unwrap();
    std::fs::write(
        root.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         \x20 <uri name=\"http://example.org/mid.owl\" uri=\"mid.ofn\"/>\n</catalog>\n",
    )
    .unwrap();
    std::fs::write(
        root.join("edit.ofn"),
        "Ontology(<http://example.org/edit>\n\
         Import(<http://example.org/mid.owl>)\n\
         SubClassOf(<http://example.org/sub#S> <http://example.org/edit#A>)\n)\n",
    )
    .unwrap();
    std::fs::write(
        root.join("owlmake.yaml"),
        "id: ex\nversion: '2026-10-05'\n\
         use_builtin_rules: false\ncatalog_file: catalog-v001.xml\ntargets:\n\
         \x20 - target: out.ofn\n    input: edit.ofn\n    needs: [edit.ofn]\n    steps:\n\
         \x20     - op: convert\n",
    )
    .unwrap();
    let mid = |import: &str| format!("Ontology(<http://example.org/mid.owl>\nImport(<{import}>)\n)\n");
    let build = || {
        std::process::Command::new(BIN)
            .args(["make", "-B", "out.ofn"])
            .current_dir(&root)
            .output()
            .expect("running om")
    };
    let sub = root.join("sub.ofn").canonicalize().unwrap();
    std::fs::write(root.join("mid.ofn"), mid(&format!("file://{}", sub.display()))).unwrap();
    let out = build();
    assert!(out.status.success(), "the build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let written = std::fs::read_to_string(root.join("out.ofn")).unwrap();
    assert!(written.contains("# Class: <http://example.org/sub#S> (from a nested import)"), "{written}");
    let nowhere = "file:///nonexistent-owlmake-fixture/unresolvable-import.owl";
    std::fs::write(root.join("mid.ofn"), mid(nowhere)).unwrap();
    let out = build();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains(nowhere), "{stderr}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned conversion to OBO Graphs JSON writes a graph for each ontology of
/// its input's imports closure, read through the catalog the plan names, at
/// every depth. As ROBOT 1.9.11 converts the same three documents.
#[test]
fn a_planned_json_conversion_writes_a_graph_for_each_ontology_of_the_closure() {
    let root = workdir("json-closure");
    std::fs::write(
        root.join("sub.ofn"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/sub>\n\
         Declaration(Class(<http://example.org/sub#S>))\n\
         AnnotationAssertion(rdfs:label <http://example.org/sub#S> \"from a nested import\")\n)\n",
    )
    .unwrap();
    std::fs::write(
        root.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         \x20 <uri name=\"http://example.org/mid.owl\" uri=\"mid.ofn\"/>\n</catalog>\n",
    )
    .unwrap();
    std::fs::write(
        root.join("edit.ofn"),
        "Ontology(<http://example.org/edit>\n\
         Import(<http://example.org/mid.owl>)\n\
         SubClassOf(<http://example.org/sub#S> <http://example.org/edit#A>)\n)\n",
    )
    .unwrap();
    let sub = root.join("sub.ofn").canonicalize().unwrap();
    std::fs::write(
        root.join("mid.ofn"),
        format!("Ontology(<http://example.org/mid.owl>\nImport(<file://{}>)\n)\n", sub.display()),
    )
    .unwrap();
    std::fs::write(
        root.join("owlmake.yaml"),
        "id: ex\nversion: '2026-10-05'\n\
         use_builtin_rules: false\ncatalog_file: catalog-v001.xml\ntargets:\n\
         \x20 - target: out.json\n    input: edit.ofn\n    needs: [edit.ofn]\n    steps:\n\
         \x20     - op: convert\n",
    )
    .unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B", "out.json"])
        .current_dir(&root)
        .output()
        .expect("running om");
    assert!(out.status.success(), "the build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let expected = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/robot-1.9.11/obographs-closure-build.robot.json");
    assert_eq!(
        std::fs::read_to_string(root.join("out.json")).unwrap(),
        std::fs::read_to_string(expected).unwrap()
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe has a `query` leave the ontology in a folder, and a later one query it
/// there; a query beside an `--update` or `--create-tdb true` is not run. And a `query`
/// writes no ontology to its `-o`, so a recipe that moves that file on fails at the `mv`.
/// What is made is what make and ROBOT 1.9.11 make, the plan alone left in the tree.
#[test]
fn a_recipe_queries_an_ontology_an_earlier_one_left_in_a_folder() {
    let makefile = "\
all: out.tsv kept.tsv upd.ofn
db: in.ttl
\trobot query -i $< --create-tdb true --tdb-directory $@ --query q.rq never.tsv
out.tsv: db
\trobot query --tdb-directory $< --keep-tdb-mappings true --query q.rq $@
kept.tsv: in.ttl
\trobot query -i $< --tdb-directory db2 --query q.rq $@.tmp && mv $@.tmp $@
upd.ofn: in.ttl
\trobot query -i $< --update u.ru --query q.rq never.tsv -o $@
moved.ofn: in.ttl
\trobot query -i $< --query q.rq q.tsv -o moved.tmp.ofn && mv moved.tmp.ofn $@
moved-later.ofn: in.ttl
\trobot query -i $< --query q.rq q.tsv -o later.tmp.ofn
\tmv later.tmp.ofn $@
";
    for alone in [false, true] {
        let dir = workdir(&format!("query-folder-{alone}"));
        let ontology = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://x.org/o> a owl:Ontology .\n\
                        <http://x.org/A> a owl:Class .\n";
        std::fs::write(dir.join("in.ttl"), ontology).unwrap();
        std::fs::write(dir.join("q.rq"), "SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> }").unwrap();
        let update = "INSERT DATA { <http://x.org/A> <http://www.w3.org/2000/01/rdf-schema#label> \"new\" }";
        std::fs::write(dir.join("u.ru"), update).unwrap();
        let (built, said) = make_from(&dir, makefile, alone, &["all"]);
        assert!(built, "{said}");
        // The one is written to a file whose extension is no format, which gives CSV.
        for (table, rows) in [("out.tsv", "?s\n<http://x.org/A>\n"), ("kept.tsv", "s\r\nhttp://x.org/A\r\n")] {
            assert_eq!(std::fs::read_to_string(dir.join(table)).unwrap(), rows, "{table}");
        }
        assert!(std::fs::read_to_string(dir.join("upd.ofn")).unwrap().contains("\"new\""));
        assert!(dir.join("db").is_dir() && !dir.join("db2").exists() && !dir.join("never.tsv").exists());
        for target in ["moved.ofn", "moved-later.ofn"] {
            let (built, said) = make_from(&dir, makefile, alone, &[target]);
            assert!(!built && said.contains("mv ") && said.contains("tmp.ofn"), "{target}: {said}");
            assert!(!dir.join(target).exists(), "{target} was made");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A `query --create-tdb true` hands no ontology on, so the command after it on the line
/// opens one of its own, as the first of a line does, and is refused where it names none.
/// One that is handed an ontology, or that makes no folder, is followed as any other is.
/// Each target is made, or fails, as it is and does with make and ROBOT 1.9.11.
#[test]
fn a_command_after_a_query_that_makes_a_folder_opens_its_own_input() {
    let makefile = "\
other.owl: in.ttl other.ttl
\trobot query -i $< --create-tdb true --tdb-directory db convert -i other.ttl -o $@
named.owl: in.ttl other.ttl
\trobot query -i $< --create-tdb true --tdb-directory db2 query -i $< --create-tdb true --tdb-directory db3 \\
\t\tmerge -i other.ttl -i $< annotate --ontology-iri http://x.org/named -o $@
none.owl: in.ttl
\trobot query -i $< --create-tdb true --tdb-directory db4 convert -o $@
off.owl: in.ttl other.ttl
\trobot query -i $< --create-tdb false --query q.rq q.tsv convert -i other.ttl -o $@
";
    let ontology = |name: &str| {
        format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://x.org/{name}> a owl:Ontology .\n\
             <http://x.org/{name}/A> a owl:Class .\n"
        )
    };
    for alone in [false, true] {
        let dir = workdir(&format!("query-folder-then-{alone}"));
        std::fs::write(dir.join("in.ttl"), ontology("in")).unwrap();
        std::fs::write(dir.join("other.ttl"), ontology("other")).unwrap();
        std::fs::write(dir.join("q.rq"), "SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> }").unwrap();
        let (built, said) = make_from(&dir, makefile, alone, &["other.owl", "named.owl"]);
        assert!(built, "{said}");
        let made = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
        let has = |file: &str, name: &str| made(file).contains(&format!("rdf:about=\"http://x.org/{name}\""));
        assert!(has("other.owl", "other/A") && !has("other.owl", "in/A"), "{}", made("other.owl"));
        assert!(has("named.owl", "other/A") && has("named.owl", "in/A") && has("named.owl", "named"), "{}", made("named.owl"));
        assert!(["db", "db2", "db3"].iter().all(|folder| dir.join(folder).is_dir()));
        for (target, message) in [("none.owl", "MISSING INPUT ERROR"), ("off.owl", "CHAINED INPUT ERROR")] {
            let (built, said) = make_from(&dir, makefile, alone, &[target]);
            assert!(!built && said.contains(message), "{target}: {said}");
            assert!(!dir.join(target).exists(), "{target} was made");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A planned `query --use-graphs` reads its input's imports as every step of a
/// build does: through the catalog the plan names, else the IRI itself. A
/// document in the repository that merely shares an import's name is a path
/// the plan never names, and is not read.
#[test]
fn a_planned_union_query_reads_imports_through_the_plan_alone() {
    let root = workdir("use-graphs-imports");
    std::fs::write(
        root.join("sibling.owl"),
        "Ontology(<http://example.org/sibling>\nDeclaration(Class(<http://example.org/sibling#S>))\n)\n",
    )
    .unwrap();
    let import = "urn:example:imports/sibling.owl";
    std::fs::write(
        root.join("edit.ofn"),
        format!(
            "Ontology(<http://example.org/edit>\nImport(<{import}>)\n\
             Declaration(Class(<http://example.org/edit#A>))\n)\n"
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n</catalog>\n",
    )
    .unwrap();
    std::fs::write(
        root.join("classes.rq"),
        "SELECT ?c WHERE { ?c a <http://www.w3.org/2002/07/owl#Class> } ORDER BY ?c\n",
    )
    .unwrap();
    std::fs::write(
        root.join("owlmake.yaml"),
        "id: ex\nversion: '2026-10-05'\n\
         use_builtin_rules: false\ncatalog_file: catalog-v001.xml\ntargets:\n\
         \x20 - target: classes.csv\n    input: edit.ofn\n    needs: [edit.ofn, classes.rq]\n    steps:\n\
         \x20     - op: query\n        use_graphs: true\n        selects:\n\
         \x20         - {query: classes.rq, output: classes.csv}\n",
    )
    .unwrap();
    let out = std::process::Command::new(BIN)
        .args(["make", "-B", "classes.csv"])
        .current_dir(&root)
        .output()
        .expect("running om");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains(import), "{stderr}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A planned query reads its input with the input's imports closure, through
/// the catalog the plan names, as ROBOT's query does: an entity the input names
/// without declaring is typed unless an ontology it imports has it, and an
/// import that resolves nowhere fails the step, naming it.
#[test]
fn a_planned_query_reads_its_input_with_its_imports_closure() {
    let root = workdir("query-closure");
    std::fs::write(
        root.join("imp.ofn"),
        "Prefix(:=<http://example.org/c#>)\nOntology(<http://example.org/imp.owl>\n\
         Declaration(ObjectProperty(:bfo50))\nDeclaration(ObjectProperty(:bfo51))\n)\n",
    )
    .unwrap();
    let edit = |extra: &str| {
        format!(
            "Prefix(:=<http://example.org/c#>)\nOntology(<http://example.org/edit>\n\
             Import(<http://example.org/imp.owl>)\n{extra}Declaration(Class(:A))\nDeclaration(ObjectProperty(:p))\n\
             SubObjectPropertyOf(ObjectPropertyChain(:bfo50 :bfo51) :p)\nSubClassOf(:A ObjectSomeValuesFrom(:q :A))\n)\n"
        )
    };
    std::fs::write(root.join("edit.ofn"), edit("")).unwrap();
    std::fs::write(
        root.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         \x20   <uri name=\"http://example.org/imp.owl\" uri=\"imp.ofn\"/>\n</catalog>\n",
    )
    .unwrap();
    std::fs::write(
        root.join("properties.rq"),
        "SELECT ?p WHERE { ?p a <http://www.w3.org/2002/07/owl#ObjectProperty> } ORDER BY ?p\n",
    )
    .unwrap();
    std::fs::write(
        root.join("owlmake.yaml"),
        "id: ex\nversion: '2026-10-05'\n\
         use_builtin_rules: false\ncatalog_file: catalog-v001.xml\ntargets:\n\
         \x20 - target: properties.csv\n    input: edit.ofn\n    needs: [edit.ofn, properties.rq]\n    steps:\n\
         \x20     - op: query\n        selects:\n\
         \x20         - {query: properties.rq, output: properties.csv}\n",
    )
    .unwrap();
    let make = || {
        std::process::Command::new(BIN)
            .args(["make", "-B", "properties.csv"])
            .current_dir(&root)
            .output()
            .expect("running om")
    };
    let out = make();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        std::fs::read_to_string(root.join("properties.csv")).unwrap(),
        "p\r\nhttp://example.org/c#p\r\nhttp://example.org/c#q\r\n"
    );
    let import = "urn:example:imports/missing.owl";
    std::fs::write(root.join("edit.ofn"), edit(&format!("Import(<{import}>)\n"))).unwrap();
    let out = make();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains(import), "{stderr}");
    let _ = std::fs::remove_dir_all(&root);
}

/// What `om make` is given as `NAME=value` is in the environment of every
/// command a plan's step spawns — the shell a shell step runs, and the
/// owlmake command a step runs in its place — whether the plan declares a
/// parameter of that name or nothing under it. A variable the plan is
/// written under is given its own value or is refused, and nothing runs.
#[test]
fn a_parameter_on_the_command_line_reaches_every_command_a_step_spawns() {
    let root = workdir("run-env");
    let targets = "  - target: shell.txt\n    steps:\n\
         \x20     - op: shell\n        command: \"echo robot_env=$ROBOT_ENV > shell.txt\"\n\
         \x20 - target: jq.txt\n    steps:\n\
         \x20     - op: shell\n        command: \"jq -n -r '$ENV.ROBOT_ENV' > jq.txt\"\n";
    let goals = ["shell.txt", "jq.txt", "ROBOT_ENV=ROBOT_JAVA_ARGS=-Xmx6G"];
    let read = |f: &str| std::fs::read_to_string(root.join(f)).unwrap().trim().to_string();
    for stated in ["", "parameters:\n  ROBOT_ENV: {}\n", "assigned:\n  ROBOT_ENV: ROBOT_JAVA_ARGS=-Xmx6G\n"] {
        for file in ["shell.txt", "jq.txt"] {
            let _ = std::fs::remove_file(root.join(file));
        }
        let (ok, err) = make_own_plan_stating(&root, stated, targets, &goals);
        assert!(ok, "{stated:?}: the build failed:\n{err}");
        assert_eq!(read("shell.txt"), "robot_env=ROBOT_JAVA_ARGS=-Xmx6G", "{stated:?}");
        assert_eq!(read("jq.txt"), "ROBOT_JAVA_ARGS=-Xmx6G", "{stated:?}");
    }

    for file in ["shell.txt", "jq.txt"] {
        std::fs::remove_file(root.join(file)).unwrap();
    }
    let (ok, err) = make_own_plan_stating(&root, "assigned:\n  ROBOT_ENV: ROBOT_JAVA_ARGS=-Xmx2G\n", targets, &goals);
    assert!(
        !ok && err.contains("`ROBOT_ENV=ROBOT_JAVA_ARGS=-Xmx6G` asks for a build this plan does not describe")
            && err.contains("the value `ROBOT_JAVA_ARGS=-Xmx2G`"),
        "{err}"
    );
    assert!(!root.join("shell.txt").exists() && !root.join("jq.txt").exists(), "a refused run built");
    let (ok, err) = make_own_plan_stating(&root, "assigned:\n  ROBOT_ENV: null\n", targets, &goals);
    assert!(!ok && err.contains("a value it works out as it runs"), "{err}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A run may give the release version, or the day, a value with a blank in it. A line a shell
/// reads has it as it is, and so has a message that is the same whether or not a shell parts
/// its words. A target that takes it as one word, the name of a file, fails and says so. So
/// does one that takes as text a value that has a shell run a command.
#[test]
fn a_version_with_a_blank_is_one_word_of_no_step() {
    let root = workdir("version-with-a-blank");
    let targets = "- target: said.txt\n  steps:\n  - {op: shell, command: 'echo \"[{version}]\" > said.txt'}\n  \
                   - {op: print, message: 'of {version}.', dst: said.txt, append: true}\n\
                   - target: copy.txt\n  steps:\n  - {op: append, src: ['of-{version}.txt'], dst: copy.txt, overwrite: true}\n\
                   - target: day.txt\n  steps:\n  - {op: append, src: ['of-{today}.txt'], dst: day.txt, overwrite: true}\n";
    std::fs::write(root.join("of-2.txt"), "two\n").unwrap();
    let (ok, err) = make_own_plan(&root, targets, &["said.txt", "VERSION=2 "]);
    assert!(ok, "{err}");
    assert_eq!(std::fs::read_to_string(root.join("said.txt")).unwrap(), "[2 ]\nof 2 .\n");
    for (goal, given, says) in [
        ("copy.txt", "VERSION=2 ", "takes the release version as one word, and `VERSION=2 ` holds a blank"),
        ("copy.txt", "VERSION=2 3", "takes the release version as one word, and `VERSION=2 3` holds a blank"),
        ("day.txt", "TODAY=2 ", "takes the day as one word"),
        ("copy.txt", "VERSION=`echo 2`", "`VERSION=`echo 2`` holds what a shell would read as more than text"),
        ("day.txt", "TODAY=`echo 2`", "takes the day as one word of text"),
    ] {
        let (ok, err) = make_own_plan(&root, targets, &[goal, given]);
        assert!(!ok && err.contains(says), "{goal} under `{given}`:\n{err}");
        assert!(!root.join(goal).exists(), "{goal} under `{given}` was made");
    }
    let (ok, err) = make_own_plan(&root, targets, &["copy.txt", "VERSION=2"]);
    assert!(ok, "{err}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A program called `robot` is owlmake's ontology command, and one called
/// `owltools` is owlmake's `owltools`, however a step reaches one: named by a
/// path as a command word, handed to a script by an assignment ahead of its
/// command or by an assignment of the run, started by a script through the
/// launcher a repository holds, and in the test of a branch. A file of that
/// name in the repository is not what runs, and neither is the machine's
/// `java` for what a launcher starts; any other use of `java` is the
/// machine's.
#[test]
#[cfg(unix)]
fn a_program_called_robot_or_owltools_is_owlmakes_own_however_a_step_reaches_it() {
    use std::os::unix::fs::PermissionsExt;
    let root = workdir("robot-by-path");
    let script = |path: &str, body: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // A program of the repository's own under the name, which says that it ran.
    script("tools/robot", "#!/bin/sh\necho \"tools/robot $*\" >> ran.log\nexit 1\n");
    // The launcher a repository holds, and the jar it starts.
    script("bin/robot", "#!/bin/sh\nexec java $ROBOT_JAVA_ARGS -jar \"$(dirname \"$0\")/robot.jar\" \"$@\"\n");
    std::fs::write(root.join("bin/robot.jar"), "").unwrap();
    // The machine's `java`, which says what it was given.
    script("machine/java", "#!/bin/sh\necho \"java $*\" >> ran.log\n");
    script("named.sh", "\"$ROBOT\" convert --input source.ofn --output \"$1\"\n");
    script("held.sh", "bin/robot convert --input source.ofn --output \"$1\"\n");
    // The same for `owltools`, whose launcher starts its main class on a class path.
    script("tools/owltools", "#!/bin/sh\necho \"tools/owltools $*\" >> ran.log\nexit 1\n");
    script(
        "bin/owltools",
        "#!/bin/sh\nJAVA=`command -v java`\n\
         exec $JAVA -Xms2G -Xmx6G -Djava.awt.headless=true -classpath \"$0\" owltools.cli.CommandLineInterface \"$@\"\n",
    );
    script("ow-named.sh", "\"$OWLTOOLS\" source.ofn -o \"$1\"\n");
    script("ow-held.sh", "bin/owltools source.ofn -o \"$1\"\n");
    let path = format!("{}:{}", root.join("machine").display(), std::env::var("PATH").unwrap());
    let env = [("PATH", path), ("ROBOT_JAVA_ARGS", "-Xmx1G".to_string())];
    let convert = |to: &str| format!("convert --input source.ofn --output {to}");
    let targets = format!(
        "  - target: word.owl\n    steps:\n\
         \x20     - op: shell\n        command: tools/robot {}\n\
         \x20 - target: line.owl\n    steps:\n\
         \x20     - op: shell\n        command: ROBOT=tools/robot sh named.sh line.owl\n\
         \x20 - target: quoted.owl\n    steps:\n\
         \x20     - op: shell\n        command: ROBOT=\"tools/robot\" sh named.sh quoted.owl\n\
         \x20 - target: run.owl\n    steps:\n\
         \x20     - op: shell\n        command: sh named.sh run.owl\n\
         \x20 - target: held.owl\n    steps:\n\
         \x20     - op: shell\n        command: sh held.sh held.owl\n\
         \x20 - target: test.txt\n    steps:\n\
         \x20     - op: branch\n        if:\n          condition: shell\n          command: tools/robot {}\n\
         \x20       then:\n        - op: shell\n          command: echo held > test.txt\n\
         \x20       else:\n        - op: shell\n          command: echo failed > test.txt\n\
         \x20 - target: ow-word.owl\n    steps:\n\
         \x20     - op: shell\n        command: tools/owltools source.ofn -o ow-word.owl\n\
         \x20 - target: ow-line.owl\n    steps:\n\
         \x20     - op: shell\n        command: OWLTOOLS=tools/owltools sh ow-named.sh ow-line.owl\n\
         \x20 - target: ow-run.owl\n    steps:\n\
         \x20     - op: shell\n        command: sh ow-named.sh ow-run.owl\n\
         \x20 - target: ow-held.owl\n    steps:\n\
         \x20     - op: shell\n        command: sh ow-held.sh ow-held.owl\n\
         \x20 - target: other.txt\n    steps:\n\
         \x20     - op: shell\n        command: java -Xmx1G -jar bin/other.jar a b && touch other.txt\n",
        convert("word.owl"),
        convert("test.owl"),
    );
    let goals =
        ["word.owl", "line.owl", "quoted.owl", "held.owl", "test.txt", "ow-word.owl", "ow-line.owl", "ow-held.owl", "other.txt"];
    let (ok, err) = make_own_plan_under(&root, "", &targets, &goals, &env);
    assert!(ok, "the build failed:\n{err}");
    let named = ["run.owl", "ow-run.owl", "ROBOT=tools/robot", "OWLTOOLS=tools/owltools"];
    let (ok, err) = make_own_plan_under(&root, "", &targets, &named, &env);
    assert!(ok, "the build under the run's assignments failed:\n{err}");
    let written =
        ["word.owl", "line.owl", "quoted.owl", "run.owl", "held.owl", "test.owl", "ow-word.owl", "ow-line.owl", "ow-run.owl", "ow-held.owl"];
    for written in written {
        let text = std::fs::read_to_string(root.join(written)).unwrap_or_default();
        assert!(text.contains("http://example.org/source.owl"), "{written} is not what owlmake converts to:\n{text}");
    }
    assert_eq!(std::fs::read_to_string(root.join("test.txt")).unwrap().trim(), "held");
    assert_eq!(
        std::fs::read_to_string(root.join("ran.log")).unwrap_or_default(),
        "java -Xmx1G -jar bin/other.jar a b\n",
        "what ran besides owlmake"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Make `path` in `dir` a file that can be run and holds `body`.
#[cfg(unix)]
fn program(dir: &Path, path: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A directory with a `robot` and an `owltools` that are not owlmake's and say in `marker` that
/// they ran: in `tools` of the repository, in `machine`, which is on the `PATH` of the build
/// that the second answer gives, and in `other`, which is not. Each begins with `opens`.
#[cfg(unix)]
fn with_decoys(name: &str, opens: &str) -> (PathBuf, String) {
    let root = workdir(name);
    for place in ["tools", "machine", "other"] {
        for tool in ["robot", "owltools"] {
            let marker = root.join("marker");
            program(&root, &format!("{place}/{tool}"), &format!("{opens}echo \"$0 $*\" >> {}\n", marker.display()));
        }
    }
    let path = format!("{}:{}", root.join("machine").display(), std::env::var("PATH").unwrap());
    (root, path)
}

/// What `om make <goals>` comes to in `root` with `PATH` as `path`, and what it said.
#[cfg(unix)]
fn make_with_path(root: &Path, path: &str, goals: &[&str]) -> (bool, String) {
    let out = std::process::Command::new(BIN).arg("make").args(goals).current_dir(root).env("PATH", path).output().unwrap();
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

/// Whichever way a process that a step starts comes to a program called `robot` or
/// `owltools`, owlmake's own runs: a script may put a path together, read it from a file,
/// look a name up on a `PATH` of its own, or hand it to another program. The programs of
/// those names in the repository and on the machine never run, whatever they are.
#[test]
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn a_script_comes_to_owlmakes_robot_whatever_way_it_goes() {
    let (root, path) = with_decoys("decoys-in-scripts", "#!/bin/sh\n");
    std::fs::write(root.join("where"), "tools/robot\n").unwrap();
    // A program that is no script, called so: a copy of one of the machine's.
    std::fs::create_dir_all(root.join("compiled")).unwrap();
    std::fs::copy("/bin/ls", root.join("compiled/robot")).unwrap();
    std::fs::copy("/bin/ls", root.join("compiled/java")).unwrap();
    let ways = [
        ("path", "tools/robot --version"),
        ("absolute", "\"$PWD/tools/robot\" --version"),
        ("together", "T=tools; $T/robot --version"),
        ("name-together", "T=ro; tools/${T}bot --version"),
        ("read", "$(cat where) --version"),
        ("own-path", "PATH=$PWD/other:/usr/bin:/bin; robot --version"),
        ("own-path-for-one", "PATH=$PWD/other:$PATH robot --version"),
        ("command-v", "PATH=$PWD/other:/usr/bin:/bin; $(command -v robot) --version"),
        ("which", "PATH=$PWD/other:/usr/bin:/bin; \"$(command -v robot || which robot)\" --version"),
        ("env", "env PATH=$PWD/other:/usr/bin:/bin robot --version"),
        ("env-i", "/usr/bin/env -i \"$PWD/other/robot\" --version"),
        ("exec", "exec tools/robot --version"),
        ("command", "PATH=$PWD/other:/usr/bin:/bin; command robot --version"),
        ("xargs", "echo --version | xargs tools/robot"),
        ("find", "find tools -name robot -exec {} --version \\;"),
        ("find-execdir", "find tools -name robot -execdir ./robot --version \\;"),
        ("sh-c", "sh -c 'tools/robot --version'"),
        ("bash-c", "bash -c 'tools/robot --version'"),
        ("sh-file", "sh tools/robot --version"),
        ("bash-file", "bash -eu -o pipefail tools/robot --version"),
        ("eval", "eval \"$(cat where) --version\""),
        ("function", "f() { \"$@\"; }; f tools/robot --version"),
        ("in-the-background", "tools/robot --version & wait"),
        ("in-a-subshell", "(cd tools && ./robot --version)"),
        ("in-a-pipeline", "tools/robot --version | cat"),
        ("nohup", "nohup nice tools/robot --version 2>/dev/null"),
        ("timeout", "timeout 60 tools/robot --version"),
        ("a-link", "ln -sf ../tools/robot other/link; other/link --version"),
        ("another-script", "printf '#!/bin/sh\\nexec ../tools/robot \"$@\"\\n' > other/o.sh; chmod +x other/o.sh; cd other; ./o.sh --version"),
        ("compiled", "compiled/robot --version"),
        ("java-by-its-path", "compiled/java -Xmx1G -jar tools/robot.jar --version"),
        ("java-by-its-class", "compiled/java -cp a:b org.obolibrary.robot.CommandLineInterface --version"),
    ];
    let mut makefile = String::new();
    let mut goals = Vec::new();
    for (name, lines) in ways {
        for shell in ["sh", "bash"] {
            program(&root, &format!("{name}.{shell}"), &format!("#!/bin/{shell}\n{lines}\n"));
            makefile.push_str(&format!("{name}-{shell}.txt:\n\t./{name}.{shell} > $@\n"));
            goals.push(format!("{name}-{shell}.txt"));
        }
    }
    program(&root, "a.py", "#!/usr/bin/env python3\nimport subprocess\nsubprocess.run(['tools/' + 'robot', '--version'])\n");
    program(&root, "a.pl", "#!/usr/bin/perl\nsystem('tools/' . 'robot', '--version');\n");
    makefile.push_str("python.txt:\n\t./a.py > $@\nperl.txt:\n\t./a.pl > $@\n");
    // A recipe that leaves a process behind it, which comes to one once the recipe has ended.
    makefile.push_str("late.txt:\n\t(sleep 0.2; tools/robot --version > late.part; mv late.part $@) & sleep 1\n");
    goals.extend(["python.txt", "perl.txt", "late.txt"].map(str::to_string));
    std::fs::write(root.join("Makefile"), makefile).unwrap();
    let (ok, said) = make_with_path(&root, &path, &["--regenerate", "--plan-only"]);
    assert!(ok, "{said}");
    std::fs::remove_file(root.join("Makefile")).unwrap();
    let goals: Vec<&str> = goals.iter().map(String::as_str).chain(["-j4"]).collect();
    let (ok, said) = make_with_path(&root, &path, &goals);
    assert!(ok, "{said}");
    let own = format!("owlmake {}\n", env!("CARGO_PKG_VERSION"));
    for goal in goals.iter().filter(|goal| goal.ends_with(".txt")) {
        assert_eq!(std::fs::read_to_string(root.join(goal)).unwrap(), own, "{goal}");
    }
    let marker = std::fs::read_to_string(root.join("marker")).unwrap_or_default();
    assert_eq!(marker, "", "what ran that is not owlmake's");
    let _ = std::fs::remove_dir_all(&root);
}

/// A file called `robot` that names no program to run it is started by nothing: `sh` is given it
/// by whoever finds that out, and owlmake's runs. `bash` reads it by itself instead, which
/// nothing says, so a step that runs `bash` where there is one is refused by name, whatever the
/// recipe says of a line that fails.
#[test]
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn a_robot_that_bash_would_read_by_itself_is_refused() {
    let (root, path) = with_decoys("decoys-without-a-line", "");
    program(&root, "x.sh", "#!/bin/sh\ntools/robot --version\n");
    program(&root, "y.sh", "#!/bin/bash\ntools/robot --version\n");
    let makefile = "x.txt:\n\t./x.sh > $@\ny.txt:\n\t./y.sh > $@ || true\nz.txt:\n\t-./y.sh; echo z > $@\n";
    std::fs::write(root.join("Makefile"), makefile).unwrap();
    let (ok, said) = make_with_path(&root, &path, &["x.txt"]);
    assert!(ok && std::fs::read_to_string(root.join("x.txt")).unwrap().starts_with("owlmake "), "{said}");
    for goals in [&["y.txt"][..], &["z.txt"], &["-i", "z.txt"]] {
        let (ok, said) = make_with_path(&root, &path, goals);
        assert!(!ok && said.contains("machine/owltools` is there") && said.contains("`bash` would read it by itself"), "{goals:?}: {said}");
    }
    assert!(!root.join("marker").exists() && !root.join("z.txt").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// What `sudo` starts has more rights than owlmake, which is not told of it. It has those rights
/// all the same, it runs owlmake's command where that is what it is given, and a step that may
/// come to another is refused by name. Root has no more rights to gain, and nothing of this is
/// asked of a run as root.
#[test]
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn a_program_with_more_rights_keeps_them_and_starts_no_other_robot() {
    let answers = |args: &[&str]| {
        let out = std::process::Command::new(args[0]).args(&args[1..]).output();
        out.ok().filter(|out| out.status.success()).map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    if answers(&["id", "-u"]).as_deref() == Some("0") || answers(&["sudo", "-n", "id", "-u"]).as_deref() != Some("0") {
        return;
    }
    let (root, path) = with_decoys("decoys-with-sudo", "#!/bin/sh\n");
    program(&root, "own.sh", "#!/bin/sh\nsudo -n id -u\nT=tools; sudo -n $T/robot --version\n");
    program(&root, "w.sh", "#!/bin/sh\ntools/robot --version\n");
    let makefile = "own.txt:\n\t./own.sh > $@\nscript.txt:\n\tsudo -n ./w.sh > $@ || true\nline.txt:\n\tsudo -n sh -c 'robot --version' > $@\n";
    std::fs::write(root.join("Makefile"), makefile).unwrap();
    let (ok, said) = make_with_path(&root, &path, &["own.txt"]);
    let own = format!("0\nowlmake {}\n", env!("CARGO_PKG_VERSION"));
    assert!(ok && std::fs::read_to_string(root.join("own.txt")).unwrap() == own, "{said}");
    for goal in ["script.txt", "line.txt"] {
        let (ok, said) = make_with_path(&root, &path, &[goal]);
        assert!(!ok && said.contains("has more rights than owlmake"), "{goal}: {said}");
    }
    assert!(!root.join("marker").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// A path that something of a recipe has as text is the path: a program of that name is
/// owlmake's where it is started, and nowhere else.
#[test]
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn the_path_of_a_robot_is_itself_to_whatever_does_not_start_it() {
    let (root, path) = with_decoys("decoys-as-text", "#!/bin/sh\n");
    program(&root, "say.sh", "#!/bin/sh\necho \"$1 $R\"\n");
    let makefile = "export R = tools/robot\nout.txt:\n\tr=tools/robot; echo $$r > $@\n\t./say.sh tools/owltools >> $@\n\t\
                    R=other/robot ./say.sh $$R >> $@\n\twc -l < tools/robot >> $@\n";
    std::fs::write(root.join("Makefile"), makefile).unwrap();
    let (ok, said) = make_with_path(&root, &path, &["out.txt"]);
    assert!(ok, "{said}");
    let expected = "tools/robot\ntools/owltools tools/robot\ntools/robot other/robot\n2\n";
    assert_eq!(std::fs::read_to_string(root.join("out.txt")).unwrap(), expected);
    assert!(!root.join("marker").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// A program called `ontology-release-runner` is owlmake's own however a step
/// reaches it: bare, by a path, through an assignment ahead of a command, and
/// through a launcher the repository holds, which names its main class on a
/// class path or the jar of that class alone. Neither a file of that name in the
/// repository nor the machine's `java` runs.
#[test]
#[cfg(unix)]
fn a_program_called_ontology_release_runner_is_owlmakes_own_however_a_step_reaches_it() {
    use std::os::unix::fs::PermissionsExt;
    let root = workdir("release-runner-by-path");
    let script = |path: &str, body: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    script("tools/ontology-release-runner", "#!/bin/sh\necho \"tools/ontology-release-runner $*\" >> ran.log\nexit 1\n");
    script(
        "class/ontology-release-runner",
        "#!/bin/sh\nexec java -Xmx4G -cp /odk/tools/owltools.jar owltools.ontologyrelease.OboOntologyReleaseRunner \"$@\"\n",
    );
    script(
        "jar/ontology-release-runner",
        "#!/bin/sh\nexec java -Xms2G -DentityExpansionLimit=4086000 -jar \"$(dirname \"$0\")/owltools-oort-all.jar\" \"$@\"\n",
    );
    script("machine/java", "#!/bin/sh\necho \"java $*\" >> ran.log\nexit 1\n");
    std::fs::write(
        root.join("tiny.obo"),
        "format-version: 1.2\ndata-version: releases/2020-01-02\nontology: tiny\n\n[Term]\nid: TINY:0000001\nname: a\n",
    )
    .unwrap();
    let path = format!("{}:{}", root.join("machine").display(), std::env::var("PATH").unwrap());
    let routes = [
        ("bare", "ontology-release-runner ARGS"),
        ("path", "tools/ontology-release-runner ARGS"),
        ("named", "OORT=tools/ontology-release-runner sh -c '$OORT ARGS'"),
        ("class", "sh -c 'class/ontology-release-runner ARGS'"),
        ("jar", "sh -c 'jar/ontology-release-runner ARGS'"),
    ];
    let targets: String = routes
        .iter()
        .map(|(name, line)| {
            let line = line.replace("ARGS", &format!("tiny.obo --reasoner elk --skip-release-folder --outdir {name}"));
            format!("  - target: {name}-made\n    steps:\n      - op: shell\n        command: {line}\n")
        })
        .collect();
    let goals: Vec<String> = routes.iter().map(|(name, _)| format!("{name}-made")).collect();
    let goals: Vec<&str> = goals.iter().map(String::as_str).collect();
    let (ok, err) = make_own_plan_under(&root, "", &targets, &goals, &[("PATH", path)]);
    assert!(ok, "the build failed:\n{err}");
    let bare = std::fs::read(root.join("bare/tiny.owl")).unwrap();
    for (name, _) in routes {
        assert_eq!(std::fs::read(root.join(name).join("tiny.owl")).ok().as_ref(), Some(&bare), "{name}:\n{err}");
    }
    assert!(!root.join("ran.log").exists(), "ran besides owlmake: {}", std::fs::read_to_string(root.join("ran.log")).unwrap());
    let _ = std::fs::remove_dir_all(&root);
}

/// A script called `obo-grep.pl` that `perl` is handed is owlmake's
/// `obo-grep`: on a command line of a step, in each part of a pipeline, after
/// switches of `perl`'s own, and in a script the step starts. The file of that
/// name in the repository is not what runs, and neither is the machine's
/// `perl`; any other use of `perl` is the machine's, a program of its own
/// (`-e`) that reads the file included.
#[test]
#[cfg(unix)]
fn a_script_called_obo_grep_pl_is_owlmakes_own_when_perl_is_handed_it() {
    use std::os::unix::fs::PermissionsExt;
    let root = workdir("perl-obo-grep");
    let script = |path: &str, body: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // The repository's own file of the name, which is not what the filter does.
    script("scripts/obo-grep.pl", "#!/usr/bin/perl\nprint \"the repository's script ran\\n\";\n");
    // The machine's `perl`, which says what it was given.
    script("machine/perl", "#!/bin/sh\necho \"perl $*\" >> ran.log\n");
    script("held.sh", "perl scripts/obo-grep.pl --noheader -r two in.obo > \"$1\"\n");
    std::fs::write(root.join("in.obo"), "ontology: x\n\n[Term]\nid: X:1\nname: one\n\n[Term]\nid: X:2\nname: two\n\n[Typedef]\nid: part_of\n")
        .unwrap();
    let path = format!("{}:{}", root.join("machine").display(), std::env::var("PATH").unwrap());
    let env = [("PATH", path)];
    let targets = "  - target: word.obo\n    steps:\n\
         \x20     - op: shell\n        command: perl scripts/obo-grep.pl --noheader -r two in.obo > word.obo\n\
         \x20 - target: piped.obo\n    steps:\n\
         \x20     - op: shell\n        command: cat in.obo | perl ./scripts/obo-grep.pl --neg -r two - | perl scripts/obo-grep.pl -r Term - > piped.obo\n\
         \x20 - target: switch.obo\n    steps:\n\
         \x20     - op: shell\n        command: perl -w scripts/obo-grep.pl --noheader -r two in.obo > switch.obo\n\
         \x20 - target: held.obo\n    steps:\n\
         \x20     - op: shell\n        command: sh held.sh held.obo\n\
         \x20 - target: own.txt\n    steps:\n\
         \x20     - op: shell\n        command: perl -ne print scripts/obo-grep.pl && touch own.txt\n\
         \x20 - target: other.txt\n    steps:\n\
         \x20     - op: shell\n        command: perl scripts/other.pl a b && touch other.txt\n";
    let goals = ["word.obo", "piped.obo", "switch.obo", "held.obo", "own.txt", "other.txt"];
    let (ok, err) = make_own_plan_under(&root, "", targets, &goals, &env);
    assert!(ok, "the build failed:\n{err}");
    for kept in ["word.obo", "switch.obo", "held.obo"] {
        assert_eq!(std::fs::read_to_string(root.join(kept)).unwrap_or_default(), "[Term]\nid: X:2\nname: two\n\n", "{kept}");
    }
    assert_eq!(
        std::fs::read_to_string(root.join("piped.obo")).unwrap_or_default(),
        "ontology: x\n\n[Term]\nid: X:1\nname: one\n\n"
    );
    let mut ran: Vec<String> =
        std::fs::read_to_string(root.join("ran.log")).unwrap_or_default().lines().map(str::to_string).collect();
    ran.sort();
    assert_eq!(ran, ["perl -ne print scripts/obo-grep.pl", "perl scripts/other.pl a b"], "what ran besides owlmake");
    let _ = std::fs::remove_dir_all(&root);
}

/// A script called `validate_id_ranges.sc` that `amm` is handed is owlmake's own check of
/// the ranges a repository allocates: two that have a number in common fail the target, on
/// a command line of a step and in a script the step starts. The file of that name in the
/// repository is not what runs, and neither is the machine's `amm`; any other script takes
/// the machine's.
#[test]
#[cfg(unix)]
fn a_script_called_validate_id_ranges_sc_is_owlmakes_own_when_amm_is_handed_it() {
    use std::os::unix::fs::PermissionsExt;
    let root = workdir("amm-id-ranges");
    let script = |path: &str, body: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    script("scripts/validate_id_ranges.sc", "#!/usr/bin/env amm\nprintln(\"the repository's script ran\")\n");
    script("machine/amm", "#!/bin/sh\necho \"amm $*\" >> ran.log\n");
    script("held.sh", "amm ./scripts/validate_id_ranges.sc \"$1\"\n");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/id-ranges");
    for file in ["two-ranges.owl", "overlap.owl"] {
        std::fs::copy(fixtures.join(file), root.join(file)).unwrap();
    }
    let path = format!("{}:{}", root.join("machine").display(), std::env::var("PATH").unwrap());
    let env = [("PATH", path)];
    let target = |name: &str, line: &str| {
        format!("  - target: {name}\n    steps:\n      - op: shell\n        command: {line} && touch {name}\n")
    };
    let targets = target("apart", "amm scripts/validate_id_ranges.sc two-ranges.owl")
        + &target("held-apart", "sh held.sh two-ranges.owl")
        + &target("overlapping", "amm scripts/validate_id_ranges.sc overlap.owl")
        + &target("held-overlapping", "sh held.sh overlap.owl")
        + &target("other", "amm scripts/other.sc validate_id_ranges.sc");
    let (ok, err) = make_own_plan_under(&root, "", &targets, &["apart", "held-apart", "other"], &env);
    assert!(ok, "the build failed:\n{err}");
    for goal in ["overlapping", "held-overlapping"] {
        let (ok, err) = make_own_plan_under(&root, "", &targets, &[goal], &env);
        assert!(!ok, "{goal}: two ranges that overlap pass:\n{err}");
        assert!(err.contains("overlaps with Facet{<http://purl.obolibrary.org/obo/ro/idrange/1>}"), "{goal}:\n{err}");
        assert!(!root.join(goal).exists(), "{goal}");
    }
    let ran = std::fs::read_to_string(root.join("ran.log")).unwrap_or_default();
    assert_eq!(ran, "amm scripts/other.sc validate_id_ranges.sc\n", "what ran besides owlmake");
    let _ = std::fs::remove_dir_all(&root);
}

/// A run that is interrupted takes with it the file it was making, whatever the plan says
/// of a recipe that fails, and ends by the signal that interrupted it. A file the recipe
/// had not touched stays, and so does one the plan calls precious. So it is where a make a
/// recipe starts is the one that was making the file.
#[test]
#[cfg(unix)]
fn an_interrupted_run_leaves_no_target_half_made() {
    use std::os::unix::process::ExitStatusExt;
    let root = workdir("interrupted");
    std::fs::create_dir_all(&root).unwrap();
    let target = |name: &str, first: &str| {
        format!(
            "- target: {name}\n  needs: [in.txt]\n  steps:\n  - {{op: shell, command: \"{first}\"}}\n\
             \x20 - {{op: shell, command: \"echo begun >> begun.txt; sleep 20\"}}\n"
        )
    };
    let nested = "- target: outer.txt\n  steps:\n  - {op: owlmake-cli, command: make, args: [half.txt]}\n";
    let plan = "id: ex\nversion: '2026-10-05'\nuse_builtin_rules: false\nprecious: [kept.txt]\ntargets:\n".to_string()
        + &target("half.txt", "echo start > half.txt")
        + &target("kept.txt", "echo start > kept.txt")
        + &target("old.txt", "true")
        + nested;
    std::fs::write(root.join("owlmake.yaml"), plan).unwrap();
    let there = |name: &str| root.join(name).exists();
    for (signal, number) in [("INT", 2), ("TERM", 15), ("HUP", 1)] {
        for (goal, file, stays) in [
            ("half.txt", "half.txt", false),
            ("outer.txt", "half.txt", false),
            ("kept.txt", "kept.txt", true),
            ("old.txt", "old.txt", true),
        ] {
            for name in ["half.txt", "kept.txt", "begun.txt"] {
                let _ = std::fs::remove_file(root.join(name));
            }
            std::fs::write(root.join("old.txt"), "old\n").unwrap();
            std::fs::write(root.join("in.txt"), "in\n").unwrap();
            // Every process of the run is in one group, as those a terminal starts are.
            use std::os::unix::process::CommandExt;
            let mut run = std::process::Command::new(BIN)
                .args(["make", "-B", goal])
                .current_dir(&root)
                .stderr(std::process::Stdio::null())
                .process_group(0)
                .spawn()
                .unwrap();
            let waited = std::time::Instant::now();
            while !there("begun.txt") {
                assert!(waited.elapsed().as_secs() < 20, "{goal} was not begun");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let group = format!("-{}", run.id());
            assert!(std::process::Command::new("kill").args(["-s", signal, "--", &group]).status().unwrap().success());
            let ended = run.wait().unwrap();
            assert_eq!(ended.signal(), Some(number), "{goal}, {signal}: {ended:?}");
            assert_eq!(there(file), stays, "{file}, made for {goal} and ended by {signal}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The shell of a step is held back until owlmake is told what it starts. Where owlmake ends
/// before that, however it ends, the shell ends with it: nobody would let it go on, and it
/// would be there for good.
#[test]
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn a_shell_that_is_held_back_ends_with_the_run() {
    let root = workdir("held-back");
    std::fs::create_dir_all(&root).unwrap();
    // `sh` stands for the owlmake that started it, and ends once it is held back.
    let line = format!(
        "'{BIN}' __held-start $$ /bin/sh -c 'touch ran' > /dev/null 2>&1 & held=$!; \
         until grep -q '^State:.*stopped' /proc/$held/status; do sleep 0.01; done; echo $held"
    );
    let out = std::process::Command::new("sh").args(["-c", &line]).current_dir(&root).output().unwrap();
    let status = format!("/proc/{}/status", String::from_utf8_lossy(&out.stdout).trim());
    // One that has ended may be there still to be waited for.
    let ends = |status: &str| {
        let waited = std::time::Instant::now();
        let is_there = || std::fs::read_to_string(status).is_ok_and(|said| !said.contains("(zombie)"));
        while is_there() && waited.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let there = is_there();
        if there {
            let pid = status.split('/').nth(2).unwrap();
            let _ = std::process::Command::new("kill").args(["-9", pid]).status();
        }
        !there
    };
    assert!(ends(&status), "it was held back for good");
    // One that comes to be held back when its owlmake has ended is not held back.
    let mut late = std::process::Command::new(BIN);
    late.args(["__held-start", "1", "/bin/sh", "-c", "touch ran"]).current_dir(&root);
    let mut late = late.spawn().unwrap();
    assert!(ends(&format!("/proc/{}/status", late.id())), "it was held back for good");
    assert_eq!(late.wait().unwrap().code(), Some(127));
    assert!(!root.join("ran").exists(), "nothing let it go on");
    let _ = std::fs::remove_dir_all(&root);
}

/// A program that traces the processes it starts, as `strace` and `gdb` do, does so in a step
/// as it does anywhere: a process is traced by one other alone. owlmake is not told of what it
/// starts there, so the step is refused where a `robot` that is not owlmake's is there.
#[test]
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn a_program_that_traces_others_does_so_in_a_step() {
    use std::os::unix::fs::PermissionsExt;
    let root = workdir("traces-others");
    std::fs::create_dir_all(root.join("tools")).unwrap();
    // The system tells a program by its file, so this is an interpreter under that name.
    let mut python = std::process::Command::new("python3");
    python.args(["-c", "import os, sys; print(os.path.realpath(sys.executable)); print(sys.base_prefix)"]);
    let python = String::from_utf8(python.output().unwrap().stdout).unwrap();
    let (file, home) = python.trim().split_once('\n').unwrap();
    std::fs::copy(file, root.join("tools/strace")).unwrap();
    // Its child asks to be traced by it, and says whether it is.
    let script = "import ctypes, os, sys\npid = os.fork()\nif pid == 0:\n    os._exit(0 if ctypes.CDLL(None).ptrace(0, 0, 0, 0) == 0 else 7)\n\
                  sys.exit(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]))\n";
    std::fs::write(root.join("trace.py"), script).unwrap();
    let command = format!("PYTHONHOME={home} tools/strace trace.py && echo traced > traced.txt");
    let targets = format!("  - target: traced.txt\n    steps:\n      - op: shell\n        command: {command}\n");
    let (ok, err) = make_own_plan(&root, &targets, &["traced.txt"]);
    assert!(ok && root.join("traced.txt").exists(), "the step failed:\n{err}");
    std::fs::remove_file(root.join("traced.txt")).unwrap();
    std::fs::write(root.join("tools/robot"), "#!/bin/sh\necho decoy\n").unwrap();
    std::fs::set_permissions(root.join("tools/robot"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let (ok, err) = make_own_plan(&root, &targets, &["traced.txt"]);
    assert!(!ok && err.contains("runs `strace`, which traces what it starts itself") && err.contains("tools/robot"), "{err}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A plan's shell step runs its command line as one shell, so a `cd` in it
/// reaches the commands after it.
#[test]
fn a_shell_step_changes_directory_for_the_rest_of_its_line() {
    let root = workdir("shell-cd");
    let targets = "  - target: a/b/where.txt\n    steps:\n\
         \x20     - op: shell\n        command: \"mkdir -p a/b && cd a && pwd > b/where.txt\"\n";
    let (ok, err) = make_own_plan(&root, targets, &["a/b/where.txt"]);
    assert!(ok, "the build failed:\n{err}");
    let where_ = std::fs::read_to_string(root.join("a/b/where.txt")).unwrap();
    assert_eq!(Path::new(where_.trim()), root.join("a").canonicalize().unwrap());
    let _ = std::fs::remove_dir_all(&root);
}

/// …while a target a command edits in place, with an op after it that reads the
/// model, is read back: the op sees the edit. One target is put on disk from the
/// ontology an op before the command made, the other by a command of its own.
#[test]
fn a_target_edited_by_a_command_is_read_back_for_the_op_after_it() {
    let root = workdir("shell-edit");
    let targets = "  - target: edited.ofn\n    input: source.ofn\n    needs: [source.ofn]\n    steps:\n\
         \x20     - op: annotate\n        ontology_iri: http://example.org/edited.ofn\n\
         \x20     - op: shell\n        command: \"sed -i 's/a thing/a widget/' edited.ofn\"\n\
         \x20     - op: annotate\n        version_iri: http://example.org/ex/v1/edited.ofn\n\
         \x20 - target: copied.ofn\n    steps:\n\
         \x20     - op: shell\n        command: cp source.ofn copied.ofn\n\
         \x20     - op: shell\n        command: \"sed -i 's/a thing/a widget/' copied.ofn\"\n\
         \x20     - op: annotate\n        version_iri: http://example.org/ex/v1/copied.ofn\n";
    let (ok, err) = make_own_plan(&root, targets, &["edited.ofn", "copied.ofn"]);
    assert!(ok, "the build failed:\n{err}");
    for file in ["edited.ofn", "copied.ofn"] {
        let written = std::fs::read_to_string(root.join(file)).unwrap();
        assert!(
            written.contains("rdfs:label <http://example.org/A> \"a widget\")")
                && written.contains(&format!("<http://example.org/ex/v1/{file}>")),
            "{file} lost the edit or the annotation:\n{written}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The document [`serve_coded`] serves, before any coding.
const CODED_DOCUMENT: &str = "<?xml version=\"1.0\"?>\n\
<rdf:RDF xmlns:owl=\"http://www.w3.org/2002/07/owl#\"\n\
\x20    xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
\x20   <owl:Ontology rdf:about=\"http://example.org/up.owl\"/>\n\
\x20   <owl:Class rdf:about=\"http://example.org/up/UP_0000001\"/>\n\
</rdf:RDF>\n";

/// Serve [`CODED_DOCUMENT`] gzipped, as a server that codes `.gz` files does:
/// `GET /x-gzip/<name>` and `GET /gzip/<name>` answer with the gzip file and
/// that `Content-Encoding` whatever the request asked for, and
/// `GET /negotiate/<name>` codes the document with gzip only for a request
/// whose `Accept-Encoding` names gzip. The port, the gzip file, and each
/// request's path with the `Accept-Encoding` it carried (`-` for none).
fn serve_coded() -> (u16, Vec<u8>, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let gz = {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(CODED_DOCUMENT.as_bytes()).unwrap();
        enc.finish().unwrap()
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (record, served) = (asked.clone(), gz.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let mut accept = String::from("-");
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':') {
                    if name.trim().eq_ignore_ascii_case("accept-encoding") {
                        accept = value.trim().to_string();
                    }
                }
            }
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            let kind = path.split('/').nth(1).unwrap_or("");
            record.lock().unwrap().push(format!("{path} {accept}"));
            // `/to-gz/…` and `/to-owl/…` move to a URL whose file is, or is not,
            // a `.gz`.
            let moved = match kind {
                "to-gz" => Some("/gzip/up.owl.gz"),
                "to-owl" => Some("/gzip/up.owl"),
                _ => None,
            };
            if let Some(location) = moved {
                let _ = write!(
                    stream,
                    "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                continue;
            }
            let coding = match kind {
                "x-gzip" => Some("x-gzip"),
                "gzip" | "gzip-file" => Some("gzip"),
                "negotiate" if accept.contains("gzip") => Some("gzip"),
                _ => None,
            };
            // `/gzip-file/…` says its media type is gzip as well.
            let media_type = if kind == "gzip-file" { "application/gzip" } else { "application/rdf+xml" };
            let body: &[u8] = if coding.is_some() { &served } else { CODED_DOCUMENT.as_bytes() };
            let header = coding.map(|c| format!("Content-Encoding: {c}\r\n")).unwrap_or_default();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: {media_type}\r\n{header}\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
        }
    });
    (port, gz, asked)
}

/// An IRI a command opens is found by the catalog its line names. A line that names none
/// fetches it, in a build as by hand, though the repository's other lines name a catalog
/// that has a file for it. As ROBOT 1.9.7, 1.9.10 and 1.9.11 read them.
#[test]
fn an_iri_opened_by_no_catalog_is_fetched() {
    let (port, _, _) = serve_coded();
    let dir = workdir("iri_without_a_catalog");
    let url = format!("http://127.0.0.1:{port}/plain/up.owl");
    let write = |name: &str, text: String| std::fs::write(dir.join(name), text).unwrap();
    let ontology = |iri: &str, class: &str| {
        format!("Ontology(<http://example.org/{iri}>\nDeclaration(Class(<http://example.org/{class}>))\n)\n")
    };
    write("found.ofn", ontology("found", "InTheCatalog"));
    write("other.ofn", ontology("other", "InTheOther"));
    write(
        "catalog-v001.xml",
        format!(
            "<catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
             <uri name=\"{url}\" uri=\"found.ofn\"/>\n</catalog>\n"
        ),
    );
    let lines = [
        ("opened", format!("robot convert -I {url}"), false),
        ("merged", format!("robot merge -i other.ofn -I {url}"), false),
        ("in-a-chain", format!("robot relax -i other.ofn merge -I {url}"), false),
        ("ahead", format!("robot --catalog catalog-v001.xml convert -I {url}"), true),
        ("its-own", format!("robot convert --catalog catalog-v001.xml -I {url}"), true),
    ];
    let mut makefile = String::from("ROBOT = robot --catalog catalog-v001.xml\n");
    makefile += &format!("all: variable.ofn {}\n", lines.each_ref().map(|(name, ..)| format!("{name}.ofn")).join(" "));
    makefile += &format!("variable.ofn:\n\t$(ROBOT) convert -I {url} -o $@\n");
    for (name, line, _) in &lines {
        makefile += &format!("{name}.ofn:\n\t{line} -o $@\n");
    }
    write("Makefile", makefile);
    let found = |file: String| std::fs::read_to_string(dir.join(file)).unwrap().contains("InTheCatalog");
    for (name, line, by_catalog) in &lines {
        run(&format!("{line} -o by-hand-{name}.ofn"), &dir);
        assert_eq!(found(format!("by-hand-{name}.ofn")), *by_catalog, "by hand: {line}");
    }
    let om = |args: &[&str]| {
        let out = std::process::Command::new(BIN).args(args).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "om {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["make", "--plan-only", "--regenerate"]);
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    om(&["make", "all"]);
    assert!(found("variable.ofn".to_string()));
    for (name, line, by_catalog) in &lines {
        assert_eq!(found(format!("{name}.ofn")), *by_catalog, "in a build: {line}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A server that asks for a login by Digest is given one from `~/.netrc` or from the URL, once
/// it asks, and a wget line has a request hold the headers it gives. A login among those goes
/// where a redirect leads on the same server, and not to another one.
#[test]
fn a_wget_line_logs_in_by_digest_and_gives_headers() {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listeners = [0, 1].map(|_| std::net::TcpListener::bind("127.0.0.1:0").unwrap());
    let ports = [&listeners[0], &listeners[1]].map(|listener| listener.local_addr().unwrap().port());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    for (which, listener) in listeners.into_iter().enumerate() {
        let record = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
                let path = lines.next().unwrap_or_default().split(' ').nth(1).unwrap_or("/").to_string();
                let headers: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
                let held = |name: &str| headers.iter().find(|line| line.to_lowercase().starts_with(&format!("{name}:"))).cloned();
                let login = held("authorization").unwrap_or_default();
                let own: Vec<String> = ["authorization", "x-one", "accept"].into_iter().filter_map(held).collect();
                let own: Vec<String> = own.into_iter().filter(|header| header != "Accept: */*").collect();
                // The digest is one of what the server says and of a word the client makes up.
                let own = own.join(" ");
                let shown = own.split("response=").next().unwrap().to_string();
                record.lock().unwrap().push(format!("{which} {path} {shown}").trim_end().to_string());
                let by_digest = login.contains(&format!("Digest username=\"me\", realm=\"r\", nonce=\"n\", uri=\"{path}\""));
                let answer = match path.split('?').next().unwrap() {
                    "/locked" if !by_digest => {
                        "401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"r\", nonce=\"n\", qop=\"auth\"".to_string()
                    }
                    "/moved" => "302 Found\r\nLocation: /open".to_string(),
                    "/away" => format!("302 Found\r\nLocation: http://127.0.0.1:{}/open", ports[1]),
                    _ => "200 OK".to_string(),
                };
                let _ = write!(stream, "HTTP/1.1 {answer}\r\nContent-Length: 3\r\nConnection: close\r\n\r\nin\n");
            }
        });
    }
    let dir = workdir("wget_digest");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(".netrc"), "machine 127.0.0.1 login me password pw\n").unwrap();
    let at = |path: &str| format!("127.0.0.1:{}/{path}", ports[0]);
    let wget = |args: &[&str]| {
        let _ = std::fs::remove_file(dir.join("o"));
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_om"));
        for name in ["http_proxy", "https_proxy", "all_proxy", "no_proxy", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"] {
            cmd.env_remove(name);
        }
        let out = cmd.arg("wget").args(args).args(["-O", "o"]).current_dir(&dir).env("HOME", &home).output().unwrap();
        let read = std::fs::read_to_string(dir.join("o")).ok().filter(|_| out.status.success());
        (read, std::mem::take(&mut *asked.lock().unwrap()))
    };
    let (locked, given) = (format!("http://{}", at("locked?a=b%20c")), format!("http://me:pw@{}", at("locked?a=b%20c")));
    let digest = "Authorization: Digest username=\"me\", realm=\"r\", nonce=\"n\", uri=\"/locked?a=b%20c\",";
    for url in [&locked, &given] {
        let (read, said) = wget(&[url]);
        assert_eq!(read.as_deref(), Some("in\n"), "{url}: {said:?}");
        assert_eq!(said, ["0 /locked?a=b%20c".to_string(), format!("0 /locked?a=b%20c {digest}")]);
    }
    let headers = ["--header", "X-One: 1", "--header=Authorization: Bearer t", "--header=Accept: text/turtle"];
    let all = "Authorization: Bearer t X-One: 1 Accept: text/turtle";
    for (path, second) in [("moved", format!("0 /open {all}")), ("away", "1 /open X-One: 1 Accept: text/turtle".to_string())] {
        let url = format!("http://{}", at(path));
        let (read, said) = wget(&[&headers[..], &[&url]].concat());
        assert_eq!(read.as_deref(), Some("in\n"), "{path}: {said:?}");
        assert_eq!(said, [format!("0 /{path} {all}"), second]);
    }
    std::fs::remove_file(home.join(".netrc")).unwrap();
    let (read, said) = wget(&[&locked]);
    assert_eq!((read, said.len()), (None, 1));
}

/// A fetch to a file keeps the bytes the server sent. A `.gz` served with
/// `Content-Encoding: x-gzip`, as proconsortium.org serves PRO, is the gzip file
/// on the wire, so the file a `curl` or `wget` writes is that gzip file and the
/// convert that reads it next gunzips it. curl asks for no coding and wget for
/// the identity coding; only a fetch that asks for a compressed transfer
/// (`curl --compressed`) asks for gzip, and it writes the document the coding
/// wraps.
#[test]
fn a_fetch_to_a_file_keeps_the_bytes_the_server_sent() {
    let (port, gz, asked) = serve_coded();
    let dir = workdir("fetch_coded");
    let read = |rel: &str| std::fs::read(dir.join(rel)).unwrap();
    for coding in ["x-gzip", "gzip"] {
        let url = format!("http://127.0.0.1:{port}/{coding}/up.owl.gz");
        let gz_file = format!("mirror/{coding}/up.owl.gz");
        run(&format!("curl -L {url} --create-dirs -o {gz_file} --retry 4 --max-time 200"), &dir);
        assert!(
            read(&gz_file) == gz,
            "curl wrote what a `Content-Encoding: {coding}` answer decodes to, not the gzip file it sent"
        );
        run(&format!("wget {url} -O mirror/{coding}/wget.owl.gz"), &dir);
        assert!(read(&format!("mirror/{coding}/wget.owl.gz")) == gz, "wget did not keep the `{coding}` answer as sent");
        run(&format!("robot convert -i {gz_file} -o mirror/{coding}/up.owl"), &dir);
        let converted = String::from_utf8(read(&format!("mirror/{coding}/up.owl"))).unwrap();
        assert!(converted.contains("UP_0000001"), "{converted}");
        run(&format!("curl -L --compressed {url} -o mirror/{coding}/decoded.owl"), &dir);
        assert_eq!(
            String::from_utf8(read(&format!("mirror/{coding}/decoded.owl"))).unwrap(),
            CODED_DOCUMENT,
            "a compressed transfer is written as the document the `{coding}` coding wraps"
        );
    }
    // A server that codes only on request: asking for nothing gets the document,
    // and asking for a compressed transfer gets it gzipped and writes it decoded.
    let url = format!("http://127.0.0.1:{port}/negotiate/up.owl");
    run(&format!("curl -sSL {url} -o plain.owl"), &dir);
    run(&format!("curl -sSL --compressed {url} -o compressed.owl"), &dir);
    assert_eq!(String::from_utf8(read("plain.owl")).unwrap(), CODED_DOCUMENT);
    assert_eq!(String::from_utf8(read("compressed.owl")).unwrap(), CODED_DOCUMENT);
    assert_eq!(
        asked.lock().unwrap().clone(),
        [
            "/x-gzip/up.owl.gz -",
            "/x-gzip/up.owl.gz identity",
            "/x-gzip/up.owl.gz gzip",
            "/gzip/up.owl.gz -",
            "/gzip/up.owl.gz identity",
            "/gzip/up.owl.gz gzip",
            "/negotiate/up.owl -",
            "/negotiate/up.owl gzip",
        ],
        "curl asks for no coding, wget for identity, and only a compressed transfer for gzip"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a line does with a fetch that worked is what its shell does with it:
/// the answer arrives whole, every byte of it, in the pipe or the file, and a
/// file is truncated or appended to as the redirection says. Of a pipeline's
/// commands only a fetch is waited for: the status of any other but the last
/// counts for nothing.
#[test]
fn a_shell_line_is_given_what_its_fetch_got() {
    let (port, gz, _) = serve_coded();
    let dir = workdir("fetch_held");
    let read = |rel: &str| std::fs::read(dir.join(rel)).unwrap();
    let url = format!("http://127.0.0.1:{port}/gzip/up.owl.gz");
    let document = CODED_DOCUMENT.as_bytes();
    for (line, expected) in [
        (format!("curl -s {url} | cat > f"), gz.clone()),
        (format!("curl -s {url} | gunzip > f"), document.to_vec()),
        (format!("curl -s {url} | gunzip | tee f > g"), document.to_vec()),
        (format!("u={url}; curl -s $u > f"), gz.clone()),
        (format!("u={url}; echo one > f; curl -s $u | gunzip >> f"), [b"one\n", document].concat()),
        (format!("u={url}; echo one > f; curl -s $u >> f 2> log"), [b"one\n", &gz[..]].concat()),
        (format!("wget -q -O - {url} 2>&1 | gunzip > f"), document.to_vec()),
        (format!("for n in f g; do curl -s {url} | gunzip > $n; done"), document.to_vec()),
        (format!("curl -s {url} | gunzip | while read -r l; do echo \"$l\"; done | head -n 1 > f"), document.split_inclusive(|b| *b == b'\n').next().unwrap().to_vec()),
        (format!("curl -s {url} | gunzip | grep nosuch | sort > f"), Vec::new()),
        ("grep nosuch g | sort > f".to_string(), Vec::new()),
    ] {
        run(&line, &dir);
        assert!(read("f") == expected, "`{line}` wrote {:?}", String::from_utf8_lossy(&read("f")));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `wget --compression=auto` and `--compression=gzip` ask for gzip and write
/// the document a gzip coding wraps, unless the answer is a gzip file in its own
/// right: its media type is gzip, or the URL it came from, after redirects,
/// names a `.gz`. `--compression=none` asks for the identity coding and keeps
/// the bytes as sent, as a wget line without the option does.
#[test]
fn wget_compression_undoes_a_gzip_coding_unless_the_answer_is_a_gzip_file() {
    let (port, gz, asked) = serve_coded();
    let dir = workdir("wget_compression");
    let read = |rel: &str| std::fs::read(dir.join(rel)).unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let decoded = [
        ("--compression=auto", "gzip/up.owl", "auto.owl"),
        ("--compression=gzip", "x-gzip/up.owl", "gzip.owl"),
        ("--compression=auto", "to-owl/up.owl.gz", "moved.owl"),
    ];
    for (option, path, out) in decoded {
        run(&format!("wget -q {option} {base}/{path} -O {out}"), &dir);
        assert_eq!(String::from_utf8(read(out)).unwrap(), CODED_DOCUMENT, "wget {option} {path}");
    }
    let kept = [
        ("--compression=auto", "gzip/up.owl.gz", "named.owl.gz"),
        ("--compression=auto", "gzip-file/up.owl", "typed.owl.gz"),
        ("--compression=auto", "to-gz/up.owl", "moved.owl.gz"),
        ("--compression=none", "gzip/up.owl", "none.owl.gz"),
    ];
    for (option, path, out) in kept {
        run(&format!("wget -q {option} {base}/{path} -O {out}"), &dir);
        assert!(read(out) == gz, "wget {option} {path} did not keep the gzip file as sent");
    }
    assert_eq!(
        asked.lock().unwrap().clone(),
        [
            "/gzip/up.owl gzip",
            "/x-gzip/up.owl gzip",
            "/to-owl/up.owl.gz gzip",
            "/gzip/up.owl gzip",
            "/gzip/up.owl.gz gzip",
            "/gzip-file/up.owl gzip",
            "/to-gz/up.owl gzip",
            "/gzip/up.owl.gz gzip",
            "/gzip/up.owl identity",
        ],
        "wget asks for gzip with --compression=auto|gzip and for identity otherwise"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fetch into a folder that is not there makes it only where its line says
/// to: with `curl --create-dirs`, and for the folder a `wget -P` names. A
/// `wget -O`, a `curl -o` and the shell's `>` fail, make no folder and ask the
/// server for nothing. Each line does so as a step of the plan, with the
/// Makefile gone, and as a command of a shell line. As GNU Make 4.3 runs them
/// with wget 1.21.4 and curl 8.5.0.
#[test]
fn a_fetch_makes_a_missing_folder_only_where_its_line_says_to() {
    let (port, _, asked) = serve_coded();
    let url = format!("http://127.0.0.1:{port}/plain/up.owl");
    // (the line, whether it succeeds; what it fetches is `new/sub/up.owl`)
    let cases = [
        (format!("wget -q {url} -O new/sub/up.owl"), false),
        (format!("wget -q {url} {url} -O new/sub/up.owl"), false),
        (format!("wget -q {url} -P new/sub"), true),
        (format!("curl -sSL {url} -o new/sub/up.owl"), false),
        (format!("curl -sSL {url} > new/sub/up.owl"), false),
        (format!("curl -sSL {url} --create-dirs -o new/sub/up.owl"), true),
        (format!("curl -sSL --create-dirs {url} -o new/sub/up.owl {url} -o new/two/up.owl"), true),
    ];
    for (i, (line, succeeds)) in cases.iter().enumerate() {
        for recipe in [line.clone(), format!("if true; then {line}; fi")] {
            let dir = workdir(&format!("fetch-folder-{i}"));
            let makefile = format!("all: out.txt\n\nout.txt:\n\t{recipe}\n\techo done > $@\n");
            make_from_makefile(&dir, &makefile, &["--regenerate", "--plan-only"]);
            std::fs::remove_file(dir.join("Makefile")).unwrap();
            asked.lock().unwrap().clear();
            let out = std::process::Command::new(BIN).args(["make", "out.txt"]).current_dir(&dir).output().unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), *succeeds, "`{recipe}`:\n{err}");
            assert_eq!(dir.join("new/sub/up.owl").is_file(), *succeeds, "`{recipe}`:\n{err}");
            assert_eq!(dir.join("new").exists(), *succeeds, "`{recipe}` made the folder:\n{err}");
            if !succeeds {
                assert_eq!(asked.lock().unwrap().clone(), Vec::<String>::new(), "`{recipe}` asked the server");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// A plan's fetch steps do what they say with the Makefile gone: one keeps the
/// bytes as sent, and one whose coding is `decoded` writes the decoded
/// document.
#[test]
fn a_planned_fetch_keeps_the_bytes_unless_it_asks_for_a_compressed_transfer() {
    let (port, gz, _) = serve_coded();
    let root = workdir("fetch_planned");
    let url = format!("http://127.0.0.1:{port}/x-gzip/up.owl.gz");
    let targets = format!(
        "  - target: up.owl.gz\n    steps:\n\
         \x20     - op: fetch\n        url: {url}\n        dst: up.owl.gz\n\
         \x20 - target: decoded.owl\n    steps:\n\
         \x20     - op: fetch\n        url: {url}\n        dst: decoded.owl\n        coding: decoded\n"
    );
    let (ok, err) = make_own_plan(&root, &targets, &["up.owl.gz", "decoded.owl"]);
    assert!(ok, "the build failed:\n{err}");
    assert!(std::fs::read(root.join("up.owl.gz")).unwrap() == gz, "the fetch did not keep the gzip file as sent");
    assert_eq!(std::fs::read_to_string(root.join("decoded.owl")).unwrap(), CODED_DOCUMENT);
    let _ = std::fs::remove_dir_all(&root);
}

/// `reason --dump-unsatisfiable FILE` in a recipe writes the module the command
/// writes typed, where there is an unsatisfiable class, and then fails; where there
/// is none it writes no such file. The file may be the target, and the plan alone
/// says so.
#[test]
fn a_recipe_writes_the_module_of_the_unsatisfiable_classes() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recipe-lines/imports");
    let root = workdir("dump_unsatisfiable");
    for name in ["x.ofn", "imp.ofn", "bad.ofn", "apart.ofn", "catalog-v001.xml"] {
        std::fs::copy(fixture.join(name), root.join(name)).unwrap();
    }
    let om = |args: &[&str]| {
        let out = std::process::Command::new(BIN).args(args).current_dir(&root).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    assert!(!om(&["reason", "-i", "bad.ofn", "-D", "typed.owl"]).0);
    let module = std::fs::read_to_string(root.join("typed.owl")).unwrap();
    assert!(module.contains("http://e.org/x#A"), "{module}");
    std::fs::write(
        root.join("Makefile"),
        "beside.ofn: bad.ofn\n\trobot reason -i $< --dump-unsatisfiable beside.du.owl -o $@\n\
         target.owl: bad.ofn\n\trobot reason -i $< -D $@\n\
         none.ofn: x.ofn\n\trobot reason -i $< -D none.du.owl -o $@\n",
    )
    .unwrap();
    let (planned, said) = om(&["make", "--regenerate", "--plan-only"]);
    assert!(planned, "{said}");
    std::fs::remove_file(root.join("Makefile")).unwrap();
    for (target, dump) in [("beside.ofn", "beside.du.owl"), ("target.owl", "target.owl")] {
        let (made, said) = om(&["make", target]);
        assert!(!made && said.contains("1 unsatisfiable class"), "{target}: {said}");
        assert_eq!(std::fs::read_to_string(root.join(dump)).unwrap(), module, "{target}");
    }
    assert!(!root.join("beside.ofn").exists());
    let (made, said) = om(&["make", "none.ofn"]);
    assert!(made && root.join("none.ofn").exists() && !root.join("none.du.owl").exists(), "{said}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A recipe that makes no ontology reasons over what its ontology imports, as one
/// that makes one does: a `reason_test`, which throws away the file it reasons
/// into, fails where an import makes a class unsatisfiable, however its line is
/// put. The class is satisfiable by the ontology's own axioms alone.
#[test]
fn a_test_that_makes_no_ontology_fails_for_what_an_import_says() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recipe-lines/imports");
    let root = workdir("reason_test_imports");
    for name in ["x.ofn", "imp.ofn", "bad.ofn", "apart.ofn", "catalog-v001.xml"] {
        std::fs::copy(fixture.join(name), root.join(name)).unwrap();
    }
    std::fs::write(
        root.join("Makefile"),
        "SRC = bad.ofn\n\
         .PHONY: discarded unwritten branch second\n\
         discarded: $(SRC)\n\trobot reason --input $< --reasoner ELK --output test.owl && rm test.owl\n\
         unwritten: $(SRC)\n\trobot reason --input $< --reasoner ELK\n\
         branch: $(SRC)\n\tif [ -f $< ]; then robot reason --input $< --output branch.owl; fi\n\
         second: $(SRC)\n\trobot reason --input x.ofn --output first.owl\n\trobot reason --input $< --output second.owl\n",
    )
    .unwrap();
    for target in ["discarded", "unwritten", "branch", "second"] {
        let run = |src: &str| {
            std::process::Command::new(BIN).args(["make", target, src]).current_dir(&root).output().unwrap()
        };
        let bad = run("SRC=bad.ofn");
        let said = String::from_utf8_lossy(&bad.stderr);
        assert!(!bad.status.success(), "`{target}` passed over an unsatisfiable class:\n{said}");
        assert!(said.contains("1 unsatisfiable class"), "{target}: {said}");
    }
    assert!(!root.join("second.owl").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// `--strict`, `--input-format` and `-x` in the build configuration's `$(ROBOT)`
/// hold for every command of every recipe, in a target built by its name as in
/// any: the files are those a line that opens with the options writes, and a
/// document a strict reading leaves statements of fails its target.
#[test]
fn an_option_of_the_launcher_holds_for_every_command() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recipe-lines");
    let dir = workdir("launcher-options");
    let entities = fixtures.join("xml-entities");
    let options = fixtures.join("one-command");
    std::fs::copy(entities.join("more.ofn"), dir.join("more.ofn")).unwrap();
    std::fs::copy(options.join("loose.owl"), dir.join("loose.owl")).unwrap();
    std::fs::copy(options.join("text.txt"), dir.join("text.txt")).unwrap();
    for (launcher, target, line, written) in [
        ("robot --strict -x", "x16.owl", "convert -i more.ofn", Some(entities.join("robot/x16.owl"))),
        ("robot --strict", "s3.ofn", "convert -i loose.owl", None),
        ("robot --input-format ofn", "f2.ofn", "convert -i text.txt", Some(options.join("robot/f2.ofn"))),
        ("robot --input-format owl", "f9.ofn", "convert -i text.txt", None),
    ] {
        std::fs::write(dir.join("Makefile"), format!("ROBOT={launcher}\n{target}:\n\t$(ROBOT) {line} -o $@\n")).unwrap();
        let out = std::process::Command::new(BIN).args(["make", target]).current_dir(&dir).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.success(), written.is_some(), "{launcher}: {said}");
        let made = std::fs::read_to_string(dir.join(target)).ok();
        assert_eq!(made, written.map(|file| std::fs::read_to_string(file).unwrap()), "{launcher}: {said}");
    }
}

/// An ontology command does the same on the command line and as the line of a
/// recipe: `extract` with its options over an ontology that imports, under the
/// catalog beside it or the one the line names, `template` with the names its
/// input's imports give, every command that reasons over an ontology with what
/// that imports, whether the line writes an ontology or something else,
/// `query --use-graphs`, which finds nothing of the imports in the ontology
/// `reason --create-new-ontology` makes and leaves them for a merge to find,
/// `query --use-graphs` ahead of commands that go on with the ontology alone, its
/// imports the query's to read and no more,
/// `report --labels`, which names an entity by the label an import gives, and
/// `measure`, alone and at the end of a chain, options given by a short name
/// ahead of the first command, a command that names an input where the one
/// before it hands it an ontology, commands of one chain that open their
/// documents by different catalogs, prefixes given only to read names by and
/// ones given to be declared, `--strict` and `--input-format`, which hold for the
/// command they are given to, or for every command where they lead the line, and
/// XML written with its namespaces as entities. An ontology that cannot be read,
/// or that imports one that cannot, stops every command but a `template`, which
/// is built without it. `robot/` holds every file ROBOT 1.9.11 writes for the lines of `lines.txt`, each after
/// the file it is for; a line that writes no such file fails, and one marked
/// `fails` fails having written it. The lines of `given-prefixes`, whose OBO loses a
/// declaration, those of `undeclared`, where an ontology refused as OBO leaves an empty
/// file, and those of `template`, whose graph has one text definition of two, follow ODK 1.7.
/// A line marked `refused` is one no plan can
/// state, and its target fails by name. A module of unsatisfiable classes has the
/// ontology's IRI, where ROBOT gives it another one each time, so the files of
/// `unsatisfiable` have the ontology's.
#[test]
fn a_line_gives_the_same_in_a_recipe_as_on_the_command_line() {
    fn files(dir: &Path) -> std::collections::BTreeMap<String, String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_file())
            .map(|path| {
                (path.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(path).unwrap())
            })
            .collect()
    }
    for set in [
        "extract",
        "template",
        "imports",
        "report",
        "unread",
        "module",
        "undeclared",
        "labels",
        "unsatisfiable",
        "short-names",
        "chained-input",
        "chain-catalogs",
        "measure-strings",
        "given-prefixes",
        "one-command",
        "xml-entities",
        "graph-queries",
    ] {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recipe-lines").join(set);
        let (inputs, robot) = (files(&fixture), files(&fixture.join("robot")));
        let lines: Vec<(&str, &str, &str)> = inputs["lines.txt"]
            .lines()
            .map(|line| {
                let mut parts = line.split('\t');
                (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap_or_default())
            })
            .collect();
        let (typed, made) = (workdir(&format!("lines-{set}-typed")), workdir(&format!("lines-{set}-made")));
        for dir in [&typed, &made] {
            for (name, text) in &inputs {
                std::fs::write(dir.join(name), text).unwrap();
            }
        }
        let (options, release) = match set {
            "given-prefixes" | "undeclared" | "template" => ("__emulate-robot-version=1.9.11 __emulate-odk-version=1.7.0 ", "ODK_VERSION_MAKEFILE=v1.7\n"),
            _ => ("", ""),
        };
        let mut makefile = format!("{release}ROBOT=robot\nall: {}\n\n", lines.iter().map(|l| l.0).collect::<Vec<_>>().join(" "));
        for (target, line, how) in &lines {
            let ran = std::process::Command::new("sh")
                .args(["-c", &format!("{BIN} {options}{line}")])
                .current_dir(&typed)
                .output()
                .unwrap();
            assert_eq!(ran.status.success(), robot.contains_key(*target) && *how != "fails", "{line}");
            makefile.push_str(&format!("{target}:\n\t$(ROBOT) {line}\n"));
        }
        std::fs::write(made.join("Makefile"), makefile).unwrap();
        let out = std::process::Command::new(BIN).args(["make", "-k"]).current_dir(&made).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        // `Error: 2 target(s) failed: t3.ofn, t4.ofn`.
        let failed: Vec<&str> =
            said.lines().find_map(|l| l.split_once(" target(s) failed: ")).map_or(Vec::new(), |(_, all)| all.split(", ").collect());
        for (target, line, how) in &lines {
            let does = robot.contains_key(*target) && how.is_empty();
            assert_eq!(!failed.contains(target), does, "{line} (in a recipe)\n{said}");
        }
        for (dir, in_recipe) in [(&typed, false), (&made, true)] {
            let wrote = files(dir);
            for (target, line, how) in &lines {
                // `t9.ofn` and what else that line writes: `t9.x.ofn`.
                let stem = format!("{}.", target.split('.').next().unwrap());
                let of_line = |files: &std::collections::BTreeMap<String, String>| -> Vec<(String, String)> {
                    files
                        .iter()
                        .filter(|(name, _)| name.starts_with(&stem) && !inputs.contains_key(*name))
                        .map(|(name, text)| (name.clone(), text.clone()))
                        .collect()
                };
                if *how == "refused" && in_recipe {
                    assert!(said.contains(&format!("cannot run target `{target}`")), "{line}: {said}");
                    assert!(of_line(&wrote).is_empty(), "{line}");
                } else {
                    assert_eq!(of_line(&wrote), of_line(&robot), "{line} (in a recipe: {in_recipe})\n{said}");
                }
            }
        }
    }
}

/// A command that names no catalog finds the imports of each file it opens by the
/// `catalog-v001.xml` in the folder of that file, and by none where that folder has none,
/// though the repository's other lines name the one of its own folder. The files are what
/// GNU Make and ROBOT 1.9.8 write (`scripts/gen_catalog_beside_fixture.sh`): owlmake writes
/// the same by hand, in a build with the Makefile, and in one from the plan alone.
#[test]
fn a_command_that_names_no_catalog_reads_the_one_beside_each_file() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/catalog-beside");
    let read = |file: std::path::PathBuf| std::fs::read_to_string(file).ok();
    let makefile = read(fixture.join("Makefile")).unwrap();
    let goals = makefile.lines().find_map(|l| l.strip_prefix("all: ")).unwrap().split(' ');
    let goals: Vec<&str> = goals.collect();
    let laid_out = |name: &str| {
        let dir = workdir(name);
        for folder in ["", "there", "none"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            for file in std::fs::read_dir(fixture.join(folder)).unwrap().map(|f| f.unwrap().path()) {
                if file.is_file() {
                    std::fs::copy(&file, dir.join(folder).join(file.file_name().unwrap())).unwrap();
                }
            }
        }
        dir
    };
    let om = |dir: &std::path::Path, args: &[&str]| {
        std::process::Command::new(BIN).args(args).current_dir(dir).output().unwrap()
    };
    let held = |dir: &std::path::Path, how: &str, said: &str| {
        for goal in &goals {
            assert_eq!(read(dir.join(goal)), read(fixture.join("robot").join(goal)), "{goal} {how}:\n{said}");
        }
    };
    let dir = laid_out("catalog_beside");
    let out = om(&dir, &["make", "-k", "all"]);
    assert!(!out.status.success(), "`none.ofn` has no catalog to find its import by");
    held(&dir, "with the Makefile", &String::from_utf8_lossy(&out.stderr));

    let dir = laid_out("catalog_beside_plan");
    let out = om(&dir, &["make", "--plan-only", "--regenerate"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    let out = om(&dir, &["make", "-k", "all"]);
    held(&dir, "from the plan alone", &String::from_utf8_lossy(&out.stderr));
}

/// A `query --update` that works over a dataset on disk (`--temporary-file true`) is of the
/// ontology the command before it left, as one in memory is, and so is the command after
/// it. The files are what ROBOT 1.9.8 writes (`scripts/gen_update_on_disk_fixture.sh`):
/// owlmake writes the same by hand and as the steps of a build from the plan alone.
#[test]
fn an_update_on_disk_is_of_the_ontology_in_hand() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/update-on-disk");
    let lines = std::fs::read_to_string(fixture.join("lines.txt")).unwrap();
    let lines: Vec<(&str, &str)> = lines.lines().map(|l| l.split_once(' ').unwrap()).collect();
    let laid_out = |name: &str| {
        let dir = workdir(name);
        for file in ["a.ofn", "b.ofn", "seen.ru", "up.ru"] {
            std::fs::copy(fixture.join(file), dir.join(file)).unwrap();
        }
        dir
    };
    let held = |dir: &std::path::Path, how: &str, said: &str| {
        for (made, line) in &lines {
            let read = |file: std::path::PathBuf| std::fs::read_to_string(file).ok();
            assert_eq!(read(dir.join(made)), read(fixture.join("robot").join(made)), "robot {line} ({how})\n{said}");
        }
    };
    let dir = laid_out("update_on_disk_by_hand");
    for (_, line) in &lines {
        run(&format!("robot {line}"), &dir);
    }
    held(&dir, "by hand", "");

    let dir = laid_out("update_on_disk_in_a_build");
    let names: Vec<&str> = lines.iter().map(|(made, _)| *made).collect();
    let mut makefile = format!("all: {}\n", names.join(" "));
    for (made, line) in &lines {
        makefile += &format!("{made}:\n\trobot {line}\n");
    }
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    let om = |args: &[&str]| std::process::Command::new(BIN).args(args).current_dir(&dir).output().unwrap();
    let out = om(&["make", "--plan-only", "--regenerate"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    let out = om(&["make", "-k", "all"]);
    held(&dir, "in a build", &String::from_utf8_lossy(&out.stderr));
}

/// `java`, `perl` and `amm` are the machine's but for the programs owlmake serves through
/// them, in the recipe of a make that a recipe starts as well, however deep.
#[test]
fn a_make_that_a_recipe_starts_runs_the_programs_of_the_machine() {
    let dir = workdir("programs_of_the_machine");
    for name in ["java", "perl", "amm"] {
        let program = dir.join("bin").join(name);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(&program, format!("#!/bin/sh\necho the {name} of the machine: \"$@\"\n")).unwrap();
        assert!(std::process::Command::new("chmod").arg("+x").arg(&program).status().unwrap().success());
    }
    let runs = "out.txt:\n\tfor p in java perl amm; do $$p -a 'b c'; done > $@\n";
    std::fs::create_dir_all(dir.join("sub/sub")).unwrap();
    std::fs::write(dir.join("sub/sub/Makefile"), runs).unwrap();
    std::fs::write(dir.join("sub/Makefile"), format!("{runs}one:\n\tcd sub && $(MAKE) out.txt && cp out.txt ..\n")).unwrap();
    let makefile = format!(
        "{runs}one:\n\tcd sub && $(MAKE) out.txt && cp out.txt ..\n\
         two:\n\tcd sub && $(MAKE) one && cp out.txt ..\n"
    );
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap());
    let expected = "the java of the machine: -a b c\nthe perl of the machine: -a b c\nthe amm of the machine: -a b c\n";
    for goal in ["out.txt", "one", "two"] {
        let _ = std::fs::remove_file(dir.join("out.txt"));
        // A program that is looked for in a circle is looked for without end.
        let mut om = std::process::Command::new("timeout");
        let out = om.args(["60", BIN, "make", goal]).current_dir(&dir).env("PATH", &path).output().unwrap();
        assert!(out.status.success(), "{goal}: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap(), expected, "{goal}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lines that name a program by what only the shell knows as it runs them, or that hand a
/// path to a script, each with others like it that name something else.
const NAMED_AS_IT_RUNS: &[&str] = &[
    r"B=../../bin; for t in robot; do $$B/$$t --version; done > $@",
    r"sh -c '$$1 --version' x ../../bin/robot > $@",
    r"for r in ../../bin/robot; do $$r --version; done > $@",
    r#"for r in ../../bin/robot; do "$$r" --version; sh -c "$$r --version"; sh -c "\$$1 --version" x $$r; sh -c '"$$@"' x $$r --version; done > $@"#,
    r#"B=../../bin; t=robot; eval "$$B/$$t --version" > $@; eval '$$B/$$t --version' >> $@; eval "\$$B/\$$t --version" >> $@"#,
    r"find ../../bin -name robot -exec {} --version \; > $@; find ../../bin -name robot -exec sh -c '$$1 --version' x {} \; >> $@",
    r#"r=robot; "$$(dirname ../../bin/x)/$$r" --version > $@; $$(echo ../../bin/robot) --version >> $@"#,
    r"./run.sh ../../bin/robot --version > $@; bash run.sh ../../bin/robot --version >> $@; cd ../../bin && ../src/ontology/run.sh ./robot --version >> ../src/ontology/$@",
    r"sh ../../bin/robot --version > $@",
    r#"python3 x.py --robot=../../bin/robot > $@; python3 x.py --robot "../../bin/robot" >> $@; python3 x.py '--robot=../../bin/robot' >> $@"#,
    r#"r="../../bin/robot --version"; $$r > $@"#,
    r"r=../../bin/robot; X=1 env $$r --version > $@; env X=1 $$r --version >> $@; exec $$r --version >> $@",
    r#"f() { echo "f $$# $$1"; }; c=f; $$c "a  b" c > $@; c="echo a"; $$c "b  c" >> $@"#,
    r#"c=cd; $$c "my dir"; pwd | sed 's|.*/||' > ../$@"#,
    r#"e=; $$e echo "x $$?" > $@; $$e; echo "s $$?" >> $@; false; $$e; echo "s $$?" >> $@"#,
    r#"c=echo; false; $$c "st $$?" > $@; "$$c" "a  b" >> $@"#,
    r"x=echo; IFS=,; y=echo,a,b; $$y > $@; $$x a,b >> $@",
    r#"c="./my prog"; "$$c" a > $@ || echo "none $$?" >> $@"#,
    r#"set -- echo a "b  c"; "$$@" > $@; $$1 $$3 >> $@"#,
    r"set -e; c=true; $$c; e=; $$e; echo ok > $@; c=false; $$c || echo no >> $@",
    r"i=0; c=echo; $$c$$((i=i+1)) 2>/dev/null; echo $$i > $@",
    r"$$(echo x >> n22; echo echo) hi > $@; cat n22 >> $@",
    r#"c=echo; { $$c a; ( $$c b ); } | while read x; do $$c "r $$x"; done > $@"#,
    r"c=nosuchprogram; $$c 2>/dev/null; echo $$? > $@",
    r"case x in x) c=echo; $$c in;; esac > $@; if c=true; $$c; then echo t >> $@; fi",
    r"cp ../../bin/robot c26; cmp c26 ../../bin/robot && echo same > $@; md5sum ../../bin/robot c26 | cut -c1-32 | uniq | wc -l >> $@",
    r"d=../../bin/robot; $${d} --version > $@; $${n:-../../bin/robot} --version >> $@; $${d%/*}/robot --version >> $@",
    r#"c=echo; $$c 'a $$b' "$$(pwd | sed 's|.*/||')" `echo z` > $@"#,
    r#"c="echo *"; cd "my dir"; $$c > ../$@"#,
    r"echo ../../bin/robot | while read r; do $$r --version; done > $@",
    r#"C=echo sh -c 'eval "$$C hi"' > $@; C='$$D a' D=echo sh -c 'eval "$$C"' >> $@"#,
    r#"sh -c "sh -c \"\\\$$1 --version\" x ../../bin/robot" > $@"#,
    r#"n=r; r=../../bin/robot; eval "\$$$$n --version" > $@"#,
    r"c=../../bin; $$c 2>/dev/null; echo $$? > $@; mkdir -p d34/robot; r=robot; r=d34/$$r; $$r 2>/dev/null; echo $$? >> $@",
    r"c=export; $$c V=7; echo $$V > $@; r=../../bin/robot; timeout 50 $$r --version >> $@",
    r"r=../../bin/robot; if $$r --version > $@; then echo ok >> $@; fi; ! $$r nosuchcommand 2>/dev/null; echo $$? >> $@",
    r"r=../../bin/robot; $$r --version | $$(echo cat) > $@ && $$r --version >> $@",
];

/// A program called `robot` that a line comes to name by a path only once the shell has put
/// its variables in, or whose path a script is given, is owlmake's, whichever file is at
/// that path. Everything else of such a line is what the shell makes of it: a function, a
/// command of its own, the words of a value, the status of the command before.
///
/// GNU Make builds the lines with a `bin/robot` that is owlmake's, and owlmake builds them
/// from the plan alone with one that is not.
#[test]
fn a_program_a_line_names_only_as_it_runs_is_owlmakes() {
    use std::os::unix::fs::PermissionsExt;
    let top = workdir("named_as_it_runs");
    let targets: Vec<String> = (0..NAMED_AS_IT_RUNS.len()).map(|n| format!("o{n}.txt")).collect();
    for shell in ["/bin/sh", "/bin/bash"] {
        let tree = |name: &str, robot: &str| {
            let root = top.join(format!("{name}{}", shell.replace('/', "-")));
            let dir = root.join("src/ontology");
            std::fs::create_dir_all(dir.join("my dir")).unwrap();
            std::fs::create_dir_all(root.join("bin")).unwrap();
            std::fs::write(dir.join("my dir/one"), "").unwrap();
            let run_it = "import subprocess, sys\n\
                          subprocess.run([sys.argv[-1].split('=')[-1], '--version'])\n";
            std::fs::write(dir.join("x.py"), run_it).unwrap();
            for (file, text) in [(root.join("bin/robot"), robot), (dir.join("run.sh"), "#!/bin/sh\n\"$@\"\n")] {
                std::fs::write(&file, text).unwrap();
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            let rules = targets.iter().zip(NAMED_AS_IT_RUNS).map(|(target, line)| format!("{target}:\n\t{line}\n"));
            let makefile = format!("SHELL = {shell}\nall: {}\n{}", targets.join(" "), rules.collect::<String>());
            std::fs::write(dir.join("Makefile"), makefile).unwrap();
            dir
        };
        let by_make = tree("make", &format!("#!/bin/sh\nexec {BIN} robot \"$@\"\n"));
        let made = std::process::Command::new("make").current_dir(&by_make).env_remove("MAKEFLAGS").output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        let by_om = tree("om", "#!/bin/sh\necho MACHINE\n");
        let om = |args: &[&str]| {
            let out = std::process::Command::new(BIN).arg("make").args(args).current_dir(&by_om).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        };
        om(&["--regenerate", "--plan-only"]);
        std::fs::remove_file(by_om.join("Makefile")).unwrap();
        om(&["all"]);
        for (target, line) in targets.iter().zip(NAMED_AS_IT_RUNS) {
            let read = |dir: &Path| std::fs::read_to_string(dir.join(target)).unwrap();
            assert_eq!(read(&by_om), read(&by_make), "{shell}: {line}");
        }
    }
}
