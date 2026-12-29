//! What a build holds while it reads an ontology, and while a command it started works: the
//! command reads an ontology into a process of its own, so the machine holds that ontology
//! twice where the build keeps one that no later step reads.
#![cfg(target_os = "linux")]

mod scratch;

use std::path::Path;
use std::process::{Command, Stdio};

/// How many classes the ontology has: enough that it is told from what a build that
/// has read none holds.
const CLASSES: usize = 20_000;

/// How many the one has that two command lines read in turn. What is told apart there
/// is the most a build ever held, which reading an ontology takes several times what
/// holding it does.
const CLASSES_READ_TWICE: usize = 3 * CLASSES;

fn ontology(classes: usize) -> String {
    let mut out = "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nPrefix(:=<http://example.org/>)\n\
         Ontology(<http://example.org/big.owl>\n"
        .to_string();
    for c in 0..classes {
        out.push_str(&format!(
            "Declaration(Class(:C{c}))\nAnnotationAssertion(rdfs:label :C{c} \"the class numbered {c}\")\n"
        ));
        if c > 0 {
            out.push_str(&format!("SubClassOf(:C{c} :C{})\n", c / 10));
        }
    }
    out.push_str(")\n");
    out
}

/// One figure of `/proc/<pid>/status` in MiB, or `None` where the process is gone.
fn mib(pid: &str, field: &str) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let kib = status.lines().find_map(|l| l.strip_prefix(field))?;
    Some(kib.split_whitespace().next()?.parse::<u64>().ok()? / 1024)
}

/// The processes `pid` has started, from any of its threads.
fn started_by(pid: u32) -> Vec<String> {
    let threads = std::fs::read_dir(format!("/proc/{pid}/task")).into_iter().flatten().flatten();
    threads
        .filter_map(|t| std::fs::read_to_string(t.path().join("children")).ok())
        .flat_map(|children| children.split_whitespace().map(String::from).collect::<Vec<_>>())
        .collect()
}

/// Build `target`, and the least the build held, in MiB, at any time when a command it
/// started held at least `large`.
fn held_beside_a_command(dir: &Path, target: &str, large: u64) -> u64 {
    let mut build = Command::new(env!("CARGO_BIN_EXE_om"))
        .args(["make", target])
        .current_dir(dir)
        .stderr(Stdio::from(std::fs::File::create(dir.join("said")).unwrap()))
        .spawn()
        .unwrap();
    let pid = build.id();
    let mut least = None;
    let status = loop {
        if let Some(status) = build.try_wait().unwrap() {
            break status;
        }
        if started_by(pid).iter().any(|p| mib(p, "VmRSS:").is_some_and(|m| m >= large)) {
            if let Some(held) = mib(&pid.to_string(), "VmRSS:") {
                least = Some(least.unwrap_or(held).min(held));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert!(status.success(), "{target}:\n{}", std::fs::read_to_string(dir.join("said")).unwrap());
    least.unwrap_or_else(|| panic!("{target}: no command held {large} MiB"))
}

/// A build holds no ontology beside the command it hands it to where no step goes on
/// from it: neither one the command reads from the file it names, nor one the steps
/// before the command made, nor one that a line of the shell's follows. Nor does it hold
/// the ontology of one command line while it reads that of the next.
#[test]
fn a_build_lets_go_of_an_ontology_before_a_command_reads_it() {
    let dir = scratch::dir().join("lets-go");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("big.ofn"), ontology(CLASSES)).unwrap();
    std::fs::write(dir.join("bigger.ofn"), ontology(CLASSES_READ_TWICE)).unwrap();
    std::fs::write(dir.join("none.rq"), "SELECT ?s WHERE { ?s a <http://example.org/none> }\n").unwrap();
    let explain = "explain --reasoner ELK --axiom \"'the class numbered 5555' SubClassOf 'the class numbered 5'\"";
    let rules = [
        ("explained.md", format!("robot {explain} -i $< --explanation $@")),
        ("verified.txt", "robot verify -i $< --queries none.rq -O out\n\ttouch $@".to_string()),
        ("merged-explained.md", format!("robot merge -i $< {explain} --explanation $@")),
        ("merged-verified.txt", "robot merge -i $< verify --queries none.rq -O out\n\ttouch $@".to_string()),
        ("tolerated.txt", "robot merge -i $< verify --queries none.rq -O out || true\n\ttouch $@".to_string()),
        ("line.txt", "robot merge -i $< -o merged.ofn\n\tgrep VmRSS /proc/$$PPID/status > $@".to_string()),
        ("once.txt", "robot merge -i bigger.ofn -o merged.ofn\n\tgrep VmHWM /proc/$$PPID/status > $@".to_string()),
        (
            "twice.txt",
            "robot merge -i bigger.ofn -o merged.ofn\n\trobot merge -i bigger.ofn -o again.ofn\n\t\
             grep VmHWM /proc/$$PPID/status > $@"
                .to_string(),
        ),
        ("idle.txt", "grep VmRSS /proc/$$PPID/status > $@".to_string()),
    ];
    let makefile: String = rules.iter().map(|(target, recipe)| format!("{target}: big.ofn bigger.ofn\n\t{recipe}\n\n")).collect();
    std::fs::write(dir.join("Makefile"), format!("all: idle.txt\n\n{makefile}")).unwrap();

    let make = |target: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_om")).args(["make", target]).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "{target}:\n{}", String::from_utf8_lossy(&out.stderr));
        let said = std::fs::read_to_string(dir.join(target)).unwrap();
        said.split_whitespace().nth(1).map_or(0, |kib| kib.parse::<u64>().unwrap() / 1024)
    };
    // What a build holds that has read no ontology.
    let idle = make("idle.txt");
    let mut too_much = Vec::new();
    let mut judge = |target: &str, held: u64| {
        if held > idle + 20 {
            too_much.push(format!("{target}: {held} MiB, where a build that read no ontology holds {idle}"));
        }
    };
    for target in ["explained.md", "verified.txt", "merged-explained.md", "merged-verified.txt", "tolerated.txt"] {
        judge(target, held_beside_a_command(&dir, target, idle + 50));
    }
    judge("line.txt", make("line.txt"));
    let (once, twice) = (make("once.txt"), make("twice.txt"));
    if twice > once + 30 {
        too_much.push(format!("twice.txt: {twice} MiB at most, where one of its two lines alone takes {once}"));
    }
    assert!(too_much.is_empty(), "{}", too_much.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Reading an ontology in functional syntax, in which a build hands one on, takes no more
/// than reading it as RDF/XML.
#[test]
fn functional_syntax_is_read_in_the_memory_rdfxml_takes() {
    let dir = scratch::dir().join("read-in");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("big.ofn"), ontology(CLASSES_READ_TWICE)).unwrap();
    let om = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_om")).args(args).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["convert", "-i", "big.ofn", "-o", "big.owl"]);
    std::fs::write(
        dir.join("Makefile"),
        "all: ofn.txt owl.txt\n\n%.txt: big.%\n\trobot merge -i $< -o $*.merged.ofn\n\t\
         grep VmHWM /proc/$$PPID/status > $@\n",
    )
    .unwrap();
    let most = |target: &str| {
        om(&["make", target]);
        let said = std::fs::read_to_string(dir.join(target)).unwrap();
        said.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() / 1024
    };
    let (functional, rdfxml) = (most("ofn.txt"), most("owl.txt"));
    assert!(functional <= rdfxml, "{functional} MiB for functional syntax and {rdfxml} for RDF/XML");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    assert_eq!(read("ofn.merged.ofn"), read("owl.merged.ofn"));
    let _ = std::fs::remove_dir_all(&dir);
}
