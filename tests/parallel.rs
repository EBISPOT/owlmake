//! Builds of several targets at once (`-j`): the files are the ones the same
//! build makes one target at a time, whichever targets run together.

mod scratch;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

/// How many targets of each kind there are.
const EACH: usize = 6;

/// A build whose targets, [`EACH`] of each kind, hand an ontology of their own
/// to a command that runs in a process of its own, take one back from it, or
/// copy a file owlmake serves.
fn makefile() -> String {
    let kinds = [
        ("report{i}.tsv", "robot merge -i $< report --fail-on none -o $@"),
        ("export{i}.tsv", "robot merge -i $< export --header 'ID|LABEL|SubClass Of' --export $@"),
        ("profile{i}.txt", "robot merge -i $< validate-profile --profile DL -o $@ || true"),
        ("verify{i}/all.csv", "robot merge -i $< verify --queries all.rq --fail-on-violation false -O verify{i}"),
        (
            "explained{i}.owl",
            "robot merge -i $< explain --reasoner ELK --axiom \"'c{i} 0' SubClassOf 'c{i} 2'\" \
             --explanation explained{i}.md annotate --ontology-iri http://example.org/explained{i}.owl -o $@",
        ),
        ("prefixes{i}.json", "cp /tools/obo.epm.json $@"),
    ];
    let mut targets = String::new();
    let mut rules = String::new();
    for i in 0..EACH {
        for (target, recipe) in kinds {
            let numbered = |text: &str| text.replace("{i}", &i.to_string());
            targets.push_str(&format!(" {}", numbered(target)));
            rules.push_str(&format!("{}: in{i}.ofn\n\t{}\n\n", numbered(target), numbered(recipe)));
        }
    }
    format!("all: every.txt\n\nevery.txt:{targets}\n\tls $^ > $@\n\n{rules}")
}

/// The ontology of the targets numbered `i`: no two share a class.
fn ontology(i: usize) -> String {
    let mut out = format!(
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nPrefix(:=<http://example.org/{i}/>)\n\
         Ontology(<http://example.org/in{i}.owl>\n"
    );
    for c in 0..200 {
        out.push_str(&format!("Declaration(Class(:C{c}))\nAnnotationAssertion(rdfs:label :C{c} \"c{i} {c}\")\n"));
    }
    out.push_str("SubClassOf(:C0 :C1)\nSubClassOf(:C1 :C2)\n)\n");
    out
}

/// Every file under `dir`, by its path from there.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(top: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(top, &path, out);
            } else {
                out.insert(path.strip_prefix(top).unwrap().display().to_string(), std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// A directory of a test's own.
fn scratch(test: &str) -> PathBuf {
    let dir = scratch::dir().join(test);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn make(dir: &Path, args: &[&str]) {
    let mut om = Command::new(env!("CARGO_BIN_EXE_om"));
    om.arg("make").args(args).current_dir(dir).env("no_proxy", "127.0.0.1").env("NO_PROXY", "127.0.0.1");
    let out = om.output().unwrap();
    assert!(out.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
}

/// The repository `given`, planned from its Makefile, as its files without it.
fn planned(dir: &Path, given: &[(&str, String)]) -> BTreeMap<String, Vec<u8>> {
    std::fs::create_dir_all(dir).unwrap();
    for (file, text) in given {
        std::fs::write(dir.join(file), text).unwrap();
    }
    make(dir, &["--plan-only", "--regenerate"]);
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    files(dir)
}

/// What `make <args>` leaves of a repository that holds `given`.
fn built(dir: &Path, given: &BTreeMap<String, Vec<u8>>, args: &[&str]) -> BTreeMap<String, Vec<u8>> {
    std::fs::create_dir_all(dir).unwrap();
    for (file, bytes) in given {
        std::fs::write(dir.join(file), bytes).unwrap();
    }
    make(dir, args);
    let made = files(dir);
    std::fs::remove_dir_all(dir).unwrap();
    made
}

/// Fail where `parallel` is not `serial`, naming the files.
fn assert_same(serial: &BTreeMap<String, Vec<u8>>, parallel: &BTreeMap<String, Vec<u8>>, how: &str) {
    let every: std::collections::BTreeSet<&String> = serial.keys().chain(parallel.keys()).collect();
    let differ: Vec<&String> = every.into_iter().filter(|f| serial.get(*f) != parallel.get(*f)).collect();
    assert!(differ.is_empty(), "{how}: not what -j1 makes: {differ:?}");
}

/// Built again and again on eight threads, every file is the one a build on one
/// thread makes.
#[test]
fn a_parallel_build_writes_what_a_serial_one_writes() {
    let base = scratch("steps");
    let query = "SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> } ORDER BY ?s\n";
    let names: Vec<String> = (0..EACH).map(|i| format!("in{i}.ofn")).collect();
    let mut given = vec![("Makefile", makefile()), ("all.rq", query.to_string())];
    given.extend(names.iter().enumerate().map(|(i, name)| (name.as_str(), ontology(i))));
    let given = planned(&base.join("source"), &given);

    let serial = built(&base.join("serial"), &given, &["-j1", "every.txt"]);
    assert_eq!(serial.len(), given.len() + 1 + EACH * 7, "{:?}", serial.keys());
    for i in 0..EACH {
        let report = String::from_utf8_lossy(&serial[&format!("report{i}.tsv")]).into_owned();
        assert!(report.contains(&format!("http://example.org/in{i}.owl")), "report{i}.tsv:\n{report}");
    }
    for round in 0..10 {
        let parallel = built(&base.join(format!("round{round}")), &given, &["-j8", "every.txt"]);
        assert_same(&serial, &parallel, &format!("round {round} with -j8"));
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// A server on a local port that answers for `/a/b.ofn` and `/a_b.ofn`, each
/// with an ontology that says which it is, and the paths it was asked for.
fn serve() -> (u16, Arc<Mutex<Vec<String>>>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let record = asked.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let path = request.next().unwrap_or_default().split_whitespace().nth(1).unwrap_or("/").to_string();
            request.take_while(|header| !header.is_empty()).for_each(drop);
            let name = path.trim_start_matches('/').replace('/', "-slash-");
            let body = format!("Ontology(<http://example.org/{name}>\nDeclaration(Class(<http://example.org/{name}#C>))\n)\n");
            record.lock().unwrap().push(path);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (port, asked)
}

/// A document an `owl:imports` names that no catalog covers is fetched once in a
/// build, however many targets read it at once and on however many threads, and
/// each import is the document its own IRI names.
#[test]
fn an_import_is_fetched_once_in_a_build() {
    let base = scratch("imports");
    let (port, asked) = serve();
    let targets: Vec<String> = (0..EACH * 2).map(|i| format!("merged{i}.owl")).collect();
    let rules: String =
        (0..EACH * 2).map(|i| format!("merged{i}.owl: in{i}.ofn\n\trobot merge -i $< -o $@\n\n")).collect();
    let names: Vec<String> = (0..EACH * 2).map(|i| format!("in{i}.ofn")).collect();
    let mut given =
        vec![("Makefile", format!("all: every.txt\n\nevery.txt: {}\n\tls $^ > $@\n\n{rules}", targets.join(" ")))];
    given.extend(names.iter().enumerate().map(|(i, name)| {
        let import = if i % 2 == 0 { "a/b.ofn" } else { "a_b.ofn" };
        (name.as_str(), format!("Ontology(<http://example.org/in{i}.owl>\nImport(<http://127.0.0.1:{port}/{import}>)\n)\n"))
    }));
    let given = planned(&base.join("source"), &given);
    asked.lock().unwrap().clear();

    let fetched = |how: &str| {
        let mut paths = std::mem::take(&mut *asked.lock().unwrap());
        paths.sort();
        assert_eq!(paths, ["/a/b.ofn", "/a_b.ofn"], "{how}: what the build fetched");
    };
    let serial = built(&base.join("serial"), &given, &["-j1", "every.txt"]);
    fetched("-j1");
    for (i, target) in targets.iter().enumerate() {
        let text = String::from_utf8_lossy(&serial[target]).into_owned();
        let (own, other) = if i % 2 == 0 { ("a-slash-b.ofn#C", "a_b.ofn#C") } else { ("a_b.ofn#C", "a-slash-b.ofn#C") };
        assert!(text.contains(own) && !text.contains(other), "{target} holds another import:\n{text}");
    }
    for round in 0..5 {
        let parallel = built(&base.join(format!("round{round}")), &given, &["-j8", "every.txt"]);
        fetched(&format!("round {round} with -j8"));
        assert_same(&serial, &parallel, &format!("round {round} with -j8"));
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Every command of a build on eight threads starts, whatever its threads have
/// reserved for their stacks: here a third of the machine's memory each, of which
/// next to none is used. Where a C library puts no guard mapping between two stacks,
/// as glibc 2.42 and later do not, stacks beside each other are one mapping larger
/// than the memory there is, and a system refuses to copy the process. Elsewhere
/// this holds however a command is started.
#[test]
fn every_command_of_a_parallel_build_starts() {
    const TARGETS: usize = 8;
    let base = scratch("commands");
    let targets: Vec<String> = (0..TARGETS).map(|i| format!("m{i}.txt")).collect();
    let rules: String = (0..TARGETS).map(|i| format!("m{i}.txt:\n\tsleep 0.2\n\techo {i} > $@\n\n")).collect();
    let given = [("Makefile", format!("all: every.txt\n\nevery.txt: {}\n\tcat $^ > $@\n\n{rules}", targets.join(" ")))];
    let given = planned(&base.join("source"), &given);

    let memory = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kib = |line: &str| line.split_whitespace().nth(1).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
    let total: u64 = memory.lines().filter(|l| l.starts_with("MemTotal") || l.starts_with("SwapTotal")).map(kib).sum();
    let stack = (total / 1024 / 1024 / 3).max(4).to_string();
    for round in 0..5 {
        let dir = base.join(format!("round{round}"));
        std::fs::create_dir_all(&dir).unwrap();
        for (file, bytes) in &given {
            std::fs::write(dir.join(file), bytes).unwrap();
        }
        let out = Command::new(env!("CARGO_BIN_EXE_om"))
            .args(["make", "-j8", "every.txt"])
            .current_dir(&dir)
            .env("OWLMAKE_STACK_GIB", &stack)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "round {round}, with stacks of {stack} GiB:\n{said}");
        assert_eq!(std::fs::read_to_string(dir.join("every.txt")).unwrap().lines().count(), TARGETS);
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// A build reads an import from the address of the web the catalog maps it to, once however
/// many targets need it, and hands what it holds on from one step to the next.
#[test]
fn an_import_is_fetched_from_the_address_the_catalog_gives() {
    let base = scratch("mapped");
    let (port, asked) = serve();
    let rules: String = (0..EACH)
        .map(|i| format!("merged{i}.ofn: in{i}.ofn catalog-v001.xml\n\trobot merge --catalog catalog-v001.xml -i $< annotate --annotation rdfs:comment c{i} -o $@\n\n"))
        .collect();
    let targets: Vec<String> = (0..EACH).map(|i| format!("merged{i}.ofn")).collect();
    let names: Vec<String> = (0..EACH).map(|i| format!("in{i}.ofn")).collect();
    let mut given = vec![
        ("Makefile", format!("all: every.txt\n\nevery.txt: {}\n\tls $^ > $@\n\n{rules}", targets.join(" "))),
        (
            "catalog-v001.xml",
            format!(
                "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
                 <uri name=\"http://purl.example.org/terms/\" uri=\"http://127.0.0.1:{port}/a/b.ofn\"/>\n</catalog>\n"
            ),
        ),
    ];
    given.extend(names.iter().enumerate().map(|(i, name)| {
        (name.as_str(), format!("Ontology(<http://example.org/in{i}.owl>\nImport(<http://purl.example.org/terms/>)\n)\n"))
    }));
    let given = planned(&base.join("source"), &given);
    assert_eq!(*asked.lock().unwrap(), Vec::<String>::new(), "writing a plan fetches nothing");
    for jobs in ["-j1", "-j8"] {
        let written = built(&base.join(jobs), &given, &[jobs, "every.txt"]);
        assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), ["/a/b.ofn"], "{jobs}: what the build fetched");
        for target in &targets {
            let text = String::from_utf8_lossy(&written[target]).into_owned();
            assert!(text.contains("a-slash-b.ofn#C") && !text.contains("Import("), "{jobs}: {target}:\n{text}");
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}
