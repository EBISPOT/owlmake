//! What a build holds while it reads an ontology, and while a command it started works: the
//! command reads an ontology into a process of its own, so the machine holds that ontology
//! twice where the build keeps one that no later step reads. And what a download takes,
//! which may be of a document larger than the memory there is.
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
        let out = Command::new(env!("CARGO_BIN_EXE_om")).args(args).env("MIMALLOC_PURGE_DELAY", "0").current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "{args:?}:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    om(&["convert", "-i", "big.ofn", "-o", "big.owl"]);
    std::fs::write(
        dir.join("Makefile"),
        "all: ofn.txt owl.txt\n\n%.txt: big.%\n\trobot merge -i $< -o $*.merged.ofn\n\t\
         grep VmHWM /proc/$$PPID/status > $@\n",
    )
    .unwrap();
    // The lowest of three runs. A run gives back what it frees at once: when it does so
    // otherwise goes by the clock, and tells two runs that hold the same apart by more than
    // the two syntaxes.
    let most = |target: &str| {
        let run = |_| {
            let _ = std::fs::remove_file(dir.join(target));
            om(&["make", target]);
            let said = std::fs::read_to_string(dir.join(target)).unwrap();
            said.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() / 1024
        };
        (0..3).map(run).min().unwrap()
    };
    let (functional, rdfxml) = (most("ofn.txt"), most("owl.txt"));
    assert!(functional <= rdfxml, "{functional} MiB for functional syntax and {rdfxml} for RDF/XML");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    assert_eq!(read("ofn.merged.ofn"), read("owl.merged.ofn"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// How many MiB the document has that a server gives.
const DOWNLOADED: usize = 128;

/// A MiB of `x`, as bzip2 1.0.8 writes it.
const MIB_BZ2: &[u8] = &[0x42, 0x5a, 0x68, 0x39, 0x31, 0x41, 0x59, 0x26, 0x53, 0x59, 0xed, 0x2d, 0x00, 0x66, 0x00, 0x08, 0x0a, 0x40, 0x80, 0x80, 0x04, 0x00, 0x40, 0x00, 0x08, 0x20, 0x00, 0x30, 0xcc, 0x05, 0x49, 0xea, 0x71, 0x06, 0x01, 0x40, 0x60, 0x1e, 0x2e, 0xe4, 0x8a, 0x70, 0xa1, 0x21, 0xda, 0x5a, 0x00, 0xcc];

/// A server that gives the same document of [`DOWNLOADED`] MiB for every URL, or for one
/// that ends in `.gz` or `.bz2` its gzip or bzip2 file, and the port it listens on.
fn serve_a_large_document() -> u16 {
    use std::io::{BufRead as _, Write as _};
    let part = std::sync::Arc::new(vec![b'x'; 1 << 20]);
    let mut file = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    (0..DOWNLOADED).for_each(|_| file.write_all(&part).unwrap());
    let file = std::sync::Arc::new(file.finish().unwrap());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (Ok(mut stream), part, file) = (stream, part.clone(), file.clone()) else { continue };
            std::thread::spawn(move || {
                let mut lines = std::io::BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
                let request = lines.next().unwrap_or_default();
                lines.find(|line| line.is_empty());
                let url = request.split(' ').nth(1).unwrap_or_default();
                let bzip2 = MIB_BZ2.to_vec();
                let parts = match url.rsplit('.').next() {
                    Some("gz") => vec![&*file],
                    Some("bz2") => vec![&bzip2; DOWNLOADED],
                    _ => vec![&*part; DOWNLOADED],
                };
                let length: usize = parts.iter().map(|part| part.len()).sum();
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
                parts.iter().all(|part| stream.write_all(part).is_ok());
            });
        }
    });
    port
}

/// Build `target`, and the most that the build, or a command it started, held at any time,
/// in MiB.
fn most_held(dir: &Path, target: &str, port: u16) -> u64 {
    let server = [("no_proxy", "127.0.0.1".to_string()), ("ftp_proxy", format!("http://127.0.0.1:{port}"))];
    most_held_by(Command::new(env!("CARGO_BIN_EXE_om")).args(["make", target]).envs(server), dir)
}

/// The most that `command`, run in `dir`, or a command it started, held at any time, in MiB.
fn most_held_by(command: &mut Command, dir: &Path) -> u64 {
    let run = command
        .current_dir(dir)
        .stderr(Stdio::from(std::fs::File::create(dir.join("said")).unwrap()))
        .spawn()
        .unwrap();
    let (mut status, mut usage) = (0, std::mem::MaybeUninit::<libc::rusage>::zeroed());
    // SAFETY: both are written by the call, and `rusage` is a valid value when it is zero.
    let (waited, usage) = unsafe {
        let waited = libc::wait4(run.id() as libc::pid_t, &mut status, 0, usage.as_mut_ptr());
        (waited, usage.assume_init())
    };
    assert!(waited == run.id() as libc::pid_t && status == 0, "{command:?}:\n{}", std::fs::read_to_string(dir.join("said")).unwrap());
    usage.ru_maxrss as u64 / 1024
}

/// A download is held on disk until the whole of it is there, whichever way a recipe makes
/// it, so one of any size takes no more memory than a build has anyway.
#[test]
fn a_build_holds_no_download_in_memory() {
    let dir = scratch::dir().join("downloads");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = serve_a_large_document();
    let url = format!("http://127.0.0.1:{port}/x.owl");
    let rules = [
        ("curl.owl", format!("curl -L {url} -o $@")),
        ("redirected.owl", format!("curl -L {url} > $@")),
        ("wget.owl", format!("wget {url} -O $@")),
        ("two.owl", format!("wget {url} {url} -O $@")),
        ("ftp.owl", "wget ftp://example.org/x.owl -O $@".to_string()),
        ("piped.owl", format!("curl -L {url} | cat > $@")),
        ("shell.owl", format!("if true; then curl -L {url} -o $@; fi")),
        ("helper.owl", format!("odk-helper download --no-try-gzip -o $@ {url}")),
        ("helper-gz.owl", format!("odk-helper download -o $@ {url}")),
        ("helper-bz2.owl", format!("odk-helper download -o $@ {url}.bz2")),
    ];
    let makefile: String = rules.iter().map(|(target, recipe)| format!("{target}:\n\t{recipe}\n\n")).collect();
    std::fs::write(dir.join("Makefile"), format!("idle.txt:\n\techo idle > $@\n\n{makefile}")).unwrap();
    let idle = most_held(&dir, "idle.txt", port);
    let mut wrong = Vec::new();
    for (target, _) in &rules {
        let held = most_held(&dir, target, port);
        if held > idle + DOWNLOADED as u64 / 4 {
            wrong.push(format!("{target}: {held} MiB, where a build that fetches nothing takes {idle}"));
        }
        let documents = if *target == "two.owl" { 2 } else { 1 };
        let written = std::fs::metadata(dir.join(target)).unwrap().len();
        if written != (documents * DOWNLOADED as u64) << 20 {
            wrong.push(format!("{target}: {written} bytes"));
        }
        std::fs::remove_file(dir.join(target)).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert!(!left.iter().any(|name| name.to_string_lossy().starts_with(".om-fetch")), "{left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A query that joins the synonyms of a class to its references and groups them on many
/// variables has a solution for each pair. They are held in the memory their terms take, and
/// each group has the words of all of its own: MONDO's `rare_subset_analysis` groups on 36
/// variables, 30 of them bound in few classes.
#[test]
fn a_query_that_groups_many_solutions_holds_each_term_once() {
    const GROUPED: usize = 150;
    const EACH: usize = 20;
    const SETS: usize = 30;
    let dir = scratch::dir().join("grouped");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut classes = "Prefix(:=<http://example.org/>)\nOntology(<http://example.org/o>\n".to_string();
    for property in ["synonym", "reference", "set"] {
        classes.push_str(&format!("Declaration(AnnotationProperty(:{property}))\n"));
    }
    for c in 0..GROUPED {
        classes.push_str(&format!("Declaration(Class(:C{c}))\nAnnotationAssertion(:set :C{c} \"set {}\")\n", c % SETS));
        for n in 0..EACH {
            classes.push_str(&format!("AnnotationAssertion(:synonym :C{c} \"a synonym of the class {c}, its {n}\")\n"));
            classes.push_str(&format!("AnnotationAssertion(:reference :C{c} \"REFERENCE:{c}.{n}\")\n"));
        }
    }
    std::fs::write(dir.join("o.ofn"), classes + ")\n").unwrap();
    let sets: String = (0..SETS)
        .map(|set| format!("OPTIONAL {{ ?c :set ?s{set} . FILTER(?s{set} = \"set {set}\") }}\n"))
        .collect();
    let keys: String = (0..SETS).map(|set| format!(" ?s{set}")).collect();
    let query = format!(
        "PREFIX : <http://example.org/>\nPREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
         SELECT ?c (GROUP_CONCAT(DISTINCT ?synonym; separator=\"|\") AS ?synonyms)\n\
         (GROUP_CONCAT(DISTINCT ?reference; separator=\"|\") AS ?references)\n\
         WHERE {{ ?c a owl:Class . ?c :synonym ?synonym . ?c :reference ?reference .\n{sets}}} GROUP BY ?c{keys}\n"
    );
    std::fs::write(dir.join("q.rq"), query).unwrap();
    let mut om = Command::new(env!("CARGO_BIN_EXE_om"));
    let held = most_held_by(om.args(["query", "-i", "o.ofn", "--query", "q.rq", "o.tsv"]), &dir);
    let found = std::fs::read_to_string(dir.join("o.tsv")).unwrap();
    assert_eq!(found.lines().count(), 1 + GROUPED, "{found}");
    for row in found.lines().skip(1) {
        assert_eq!(row.matches("a synonym of").count(), EACH, "{row}");
        assert_eq!(row.matches("REFERENCE:").count(), EACH, "{row}");
    }
    assert!(held < 300, "a query with {} solutions held {held} MiB", GROUPED * EACH * EACH);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A CONSTRUCT has a triple for each part of its template and each solution. The solutions
/// and the graph go by the numbers of their terms, so what they take is little more than the
/// text that is written: MONDO's `construct-indirect-subclass-of` makes 7.5 million triples
/// of 1.5 million pairs of classes, and a machine that runs a workflow has 8 GB.
#[test]
fn a_query_that_makes_a_large_graph_holds_each_node_once() {
    const CLASSES: usize = 600;
    let dir = scratch::dir().join("constructed");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut classes = "Prefix(:=<http://example.org/a/namespace/of/some/length/>)\n\
                       Ontology(<http://example.org/o>\n"
        .to_string();
    for c in 0..CLASSES {
        classes.push_str(&format!("Declaration(Class(:Class_{c}))\n"));
        if c > 0 {
            classes.push_str(&format!("SubClassOf(:Class_{c} :Class_{})\n", c - 1));
        }
    }
    std::fs::write(dir.join("o.ofn"), classes + ")\n").unwrap();
    let query = "PREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
                 PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
                 PREFIX : <http://example.org/>\n\
                 CONSTRUCT { ?a rdfs:subClassOf ?b . ?a a owl:Class . ?b a owl:Class .\n\
                 [ a owl:Axiom ; owl:annotatedSource ?a ; owl:annotatedProperty rdfs:subClassOf ;\n\
                 owl:annotatedTarget ?b ; :source \"indirect\" ] }\n\
                 WHERE { ?a rdfs:subClassOf [ rdfs:subClassOf+ ?b ] }\n";
    std::fs::write(dir.join("q.rq"), query).unwrap();
    let mut om = Command::new(env!("CARGO_BIN_EXE_om"));
    let held = most_held_by(om.args(["query", "-i", "o.ofn", "--query", "q.rq", "o.ttl"]), &dir);
    let written = std::fs::read_to_string(dir.join("o.ttl")).unwrap();
    let solutions = (CLASSES - 2) * (CLASSES - 1) / 2;
    assert_eq!(written.matches("owl:Axiom ").count(), solutions);
    let text = written.len() as u64 >> 20;
    assert!(held < 100 + 4 * text, "{solutions} solutions, written in {text} MiB, held {held} MiB");
    let _ = std::fs::remove_dir_all(&dir);
}
