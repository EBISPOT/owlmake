//! The commands of ROBOT's plugins `odk` and `kgcl`, against what the plugins of two ODK
//! releases make of the command lines under `tests/fixtures/robot-plugins`
//! (`scripts/gen_robot_plugins_fixture.sh`), and against the files a Makefile that runs them
//! makes.

mod scratch;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_om");

/// Each release recorded, with the options that have `om` write as it.
const RELEASES: [(&str, &str); 2] = [
    ("1.7", "__emulate-robot-version=1.9.11 __emulate-odk-version=1.7.0"),
    ("1.6.1", "__emulate-robot-version=1.9.10 __emulate-odk-version=1.6.1"),
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-plugins")
}

/// What came of a command line.
#[derive(Default, PartialEq)]
struct Answer {
    failed: bool,
    /// The files written, whole, by their names.
    files: BTreeMap<String, String>,
    /// What the command said of the ontology, sorted.
    log: Vec<String>,
}

impl std::fmt::Display for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.failed {
            writeln!(f, "failed")?;
        }
        self.files.iter().try_for_each(|(name, text)| write!(f, "--- {name}\n{text}"))?;
        self.log.iter().try_for_each(|line| writeln!(f, "log: {line}"))
    }
}

/// `base` as the output of `diff base other` makes it `other`.
fn patched(base: &str, diff: &str) -> String {
    let mut lines = base.split_inclusive('\n');
    let (mut out, mut at) = (String::new(), 0);
    let mut adds = false;
    for line in diff.split_inclusive('\n') {
        if let Some(added) = line.strip_prefix("> ") {
            out.push_str(added);
            adds = true;
        } else if line == "\\ No newline at end of file\n" {
            if adds {
                out.pop();
            }
        } else if line.starts_with(|c: char| c.is_ascii_digit()) {
            let (from, kind) = line.split_at(line.find(['a', 'c', 'd']).unwrap());
            let (first, last) = from.split_once(',').unwrap_or((from, from));
            let (first, last): (usize, usize) = (first.parse().unwrap(), last.parse().unwrap());
            let keep = if kind.starts_with('a') { first } else { first - 1 };
            out.extend(lines.by_ref().take(keep - at));
            at = keep;
            adds = false;
            if !kind.starts_with('a') {
                at += lines.by_ref().take(last + 1 - first).count();
            }
        } else {
            assert!(line.starts_with("< ") || line == "---\n", "{line}");
        }
    }
    out.extend(lines);
    out
}

/// What a line of the log says, but for what is in other words here or in no order: of an
/// error of syntax it is the place, and the names of entities are in the order of their
/// letters.
fn said_alike(line: &str) -> String {
    if let Some(place) = line.strip_prefix("KGCL syntax error: ") {
        let wrong = place.split_once(": ").filter(|(_, wrong)| wrong.starts_with("Unresolved label"));
        return format!("syntax error: {}", wrong.map_or(place.split(": ").next().unwrap(), |_| place));
    }
    let Some((said, names)) = line.split_once("references deprecated entities: ") else { return line.to_string() };
    let mut names: Vec<&str> = names.split(", ").collect();
    names.sort();
    format!("{said}references deprecated entities: {}", names.join(", "))
}

/// The lines of the log, sorted. A line of a patch that is none is told of once, for the first
/// thing that is wrong with it, but for the labels in it that name nothing.
fn in_order(mut log: Vec<String>) -> Vec<String> {
    log.sort();
    let mut told = std::collections::HashSet::new();
    log.retain(|line| match line.strip_prefix("syntax error: ").and_then(|place| place.split_once(", ")) {
        Some((line, place)) => place.contains("Unresolved") || told.insert(line.to_string()),
        None => true,
    });
    log
}

/// `text` with each moment that is of the clock, and no date of a change, as `now`.
fn without_the_clock(text: &str) -> String {
    let end = "\"^^xsd:dateTime";
    let mut out: Vec<String> = text.split(end).map(str::to_string).collect();
    let last = out.len() - 1;
    for part in &mut out[..last] {
        let at = part.rfind('"').unwrap() + 1;
        if !["2020-", "2021-", "2026-01-02", "2999-"].iter().any(|date| part[at..].starts_with(date)) {
            part.replace_range(at.., "now");
        }
    }
    out.join(end)
}

/// The answers the plugins of `release` gave to the lines of `NAME.txt`.
fn recorded(release: &str, name: &str) -> Vec<Answer> {
    let from = fixtures().join(format!("odk-{release}"));
    let Ok(text) = std::fs::read_to_string(from.join(format!("{name}.out"))) else { return Vec::new() };
    let answers = text.split("==> ").skip(1).map(|answer| {
        let mut read = Answer::default();
        let mut file: Option<(String, String)> = None;
        let mut end = |file: Option<(String, String)>| {
            let Some((name, text)) = file else { return };
            let (name, text) = match name.as_str() {
                "/dev/null" => ("out.ofn".to_string(), patched("", &text)),
                input if from.join(format!("base/{input}.ofn")).exists() => {
                    let base = std::fs::read_to_string(from.join(format!("base/{input}.ofn"))).unwrap();
                    ("out.ofn".to_string(), patched(&base, &text))
                }
                _ => (name, text),
            };
            read.files.insert(name, without_the_clock(&text));
        };
        let (mut failed, mut log) = (false, Vec::new());
        for line in answer.split_inclusive('\n').skip(1) {
            if let Some(name) = line.strip_prefix("--- ") {
                end(file.replace((name.trim_end().to_string(), String::new())));
            } else if let Some(said) = line.strip_prefix("log: ") {
                log.push(said_alike(said.trim_end()));
            } else if let Some((_, text)) = &mut file {
                text.push_str(line);
            } else {
                assert_eq!(line, "failed\n");
                failed = true;
            }
        }
        end(file);
        (read.failed, read.log) = (failed, in_order(log));
        read
    });
    answers.collect()
}

/// What `om` makes of a line of `COMMAND.txt`, or of a whole one where there is no command, in
/// a folder of its own.
fn given(command: &str, emulated: &str, line: &str, dir: &Path) -> Answer {
    std::fs::create_dir_all(dir).unwrap();
    for file in std::fs::read_dir(fixtures()).unwrap().map(|file| file.unwrap()) {
        if file.file_type().unwrap().is_file() {
            std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
        }
    }
    let line = if command.is_empty() { line.to_string() } else { format!("{command} {line} -o out.ofn") };
    let run = Command::new("sh")
        .args(["-c", &format!("'{BIN}' {emulated} {line}")])
        .current_dir(dir)
        .output()
        .unwrap();
    let said = [run.stdout, run.stderr].map(|said| String::from_utf8_lossy(&said).into_owned()).concat();
    assert!(run.status.success() || !said.trim().is_empty(), "{line} fails and says nothing");
    let commands = if command.is_empty() { vec!["kgcl:apply", "kgcl:extract", "kgcl:store", "odk:check"] } else { vec![command] };
    let of_a_plugin = |line: &str| {
        let (_, said) = [" ERROR ", " WARN  "].iter().find_map(|level| line.split_once(level))?;
        commands.iter().find_map(|command| said.strip_prefix(command)?.strip_prefix(" - ")).map(said_alike)
    };
    let log = said.lines().filter_map(of_a_plugin).collect();
    let written = [
        "out.ofn", "first.ofn", "out.owl", "out.obo", "out.ttl", "rejects.rej", "rejected.kgcl.rej", "changes.kgcl.rej",
        "extracted.kgcl", "extracted.yaml",
    ];
    let files = written
        .iter()
        .filter_map(|name| Some((name.to_string(), without_the_clock(&std::fs::read_to_string(dir.join(name)).ok()?))))
        .collect();
    Answer { failed: !run.status.success(), files, log: in_order(log) }
}

/// Hold `om COMMAND`, writing as each release, to the answers its plugin gave to each line of
/// `NAME.txt`, but for the lines of `apart`, which have another answer here in that release.
/// With no command the lines are the whole ones of `chain.txt`.
fn holds_to(command: &str, apart: &[(&str, &[usize])]) {
    let name = command.split_once(':').map_or("chain", |(_, name)| name);
    let asked = std::fs::read_to_string(fixtures().join(format!("{name}.txt"))).unwrap();
    let asked: Vec<&str> = asked.lines().collect();
    let root = scratch::dir();
    let mut wrong = Vec::new();
    for (release, emulated) in RELEASES {
        let answers = recorded(release, name);
        // A release may be older than the command.
        if answers.is_empty() {
            continue;
        }
        assert_eq!(asked.len(), answers.len(), "{name}: an answer to each line");
        let next = std::sync::atomic::AtomicUsize::new(0);
        let other = std::sync::Mutex::new(BTreeMap::new());
        std::thread::scope(|scope| {
            for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
                scope.spawn(|| loop {
                    let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(line) = asked.get(at) else { break };
                    let dir = root.join(format!("{release}-{name}-{at}"));
                    let mut given = given(command, emulated, line, &dir);
                    std::fs::remove_dir_all(&dir).unwrap();
                    let recorded = &answers[at];
                    // The plugins name what they warn of only where they are asked to.
                    if !line.contains("-v ") {
                        given.log.retain(|line| recorded.log.contains(line));
                    }
                    if given != *recorded {
                        other.lock().unwrap().insert(at + 1, format!("{line}\n{}", differences(recorded, &given)));
                    }
                });
            }
        });
        let other = other.into_inner().unwrap();
        let lines: Vec<usize> = other.keys().copied().collect();
        let of_the_release = apart.iter().filter(|(of, _)| *of == release);
        let apart: std::collections::BTreeSet<usize> = of_the_release.flat_map(|(_, lines)| lines.iter().copied()).collect();
        let apart: Vec<usize> = apart.into_iter().collect();
        if lines != apart {
            let told = other.iter().filter(|(line, _)| !apart.contains(line)).map(|(line, text)| format!("{line}: {text}"));
            wrong.push(format!(
                "{release} {name}: {} of {} lines as recorded; {lines:?} differ and not {apart:?}\n{}",
                asked.len() - lines.len(),
                asked.len(),
                told.collect::<Vec<_>>().join("\n")
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// The lines only one of two answers has. Of a file only one of them has, it is the name.
fn differences(recorded: &Answer, given: &Answer) -> String {
    let beside = |of: &Answer, other: &Answer| {
        let of_both = |name: &String| other.files.contains_key(name);
        let files = of.files.iter().map(|(name, text)| match of_both(name) {
            true => (name.clone(), text.clone()),
            false => (format!("{name}, which the other lacks"), String::new()),
        });
        Answer { failed: of.failed, files: files.collect(), log: of.log.clone() }.to_string()
    };
    let (recorded, given) = (beside(recorded, given), beside(given, recorded));
    let only = |of: &str, other: &str, mark: &str| -> String {
        let mut there: Vec<&str> = other.lines().collect();
        let not_there = of.lines().filter(|line| match there.iter().position(|there| there == line) {
            Some(at) => {
                there.remove(at);
                false
            }
            None => true,
        });
        not_there.map(|line| format!("  {mark} {line}\n")).collect()
    };
    only(&recorded, &given, "recorded:") + &only(&given, &recorded, "given:   ")
}

#[test]
fn imports_are_changed_as_recorded() {
    holds_to("odk:import", &[]);
}

#[test]
fn references_to_what_is_deprecated_are_found_as_recorded() {
    // 14 to 16: a check there is not is refused by name, where the plugin passes it over.
    // 23: what an import says is deprecated counts, as it does in the earlier release.
    holds_to("odk:check", &[("1.7", &[14, 15, 16, 23]), ("1.6.1", &[14, 15, 16])]);
}

#[test]
fn an_entity_is_obsoleted_and_replaced_as_recorded() {
    holds_to("odk:obsolete-replace", &[]);
}

#[test]
fn a_kgcl_patch_is_applied_as_recorded() {
    // A backslash in a text is one, and is written as two.
    const TEXTS: &[usize] = &[15, 256];
    // A definition or a synonym that is reworded keeps its cross-references.
    const REWORDED: &[usize] = &[63, 82, 83, 180, 181, 187, 194, 221, 258];
    // A new node gets the lowest free number of the range, where the plugin takes one at
    // random, of which a range of one or two has none.
    const NUMBERED: &[usize] = &[101, 102, 103, 107, 108, 111, 112];
    // `builtin:go` says what else may be meant by an obsolete term.
    const ALTERNATIVES: &[usize] = &[217];
    // A type of change that is not applied goes by its name alone.
    const NAMED: &[usize] = &[225];
    // A comment ends where its line does, and the last line need not end.
    const LINES: &[usize] = &[254, 255];
    let own = [TEXTS, REWORDED, NUMBERED, ALTERNATIVES, NAMED, LINES].concat();
    // The plugin of ODK 1.6.1 is another version, 0.5.1. It has no such change or option.
    const LATER: &[usize] = &[
        70, 71, 72, 73, 182, 183, 184, 185, 186, 201, 202, 203, 204, 205, 208, 209, 211, 212, 213, 214, 215, 216, 218, 219,
        220, 222, 257,
    ];
    // It takes `--prefix` for another option.
    const PREFIXES: &[usize] = &[34, 232, 233, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253];
    // It rewords every definition there is, goes past the end of a range, takes a class
    // nobody has declared for the parent of another, and leaves what refers to a term that is
    // obsoleted twice.
    const OTHERWISE: &[usize] = &[85, 86, 87, 105, 126, 179, 267];
    let earlier = [&own, LATER, PREFIXES, OTHERWISE].concat();
    holds_to("kgcl:apply", &[("1.7", &own), ("1.6.1", &earlier)]);
}

#[test]
fn pending_changes_are_kept_as_recorded() {
    // A change that cannot be kept fails the command, where the plugin keeps the others and
    // says nothing, or keeps one of a node that is not there.
    holds_to("kgcl:store", &[("1.7", &[4, 5, 13, 14, 15])]);
}

#[test]
fn pending_changes_are_taken_out_as_recorded() {
    // 13 and 14: a new edge is applied and written, where the plugin crashes.
    // 19 and 20: a text reads back as itself, `1.10`, `~` and `1e3` in YAML among them, and a
    // backslash in KGCL.
    holds_to("kgcl:extract", &[("1.7", &[13, 14, 19, 20])]);
}

/// Commands in a chain, over the formats an ontology is read from and written in.
#[test]
fn temporary_ids_are_replaced_as_recorded() {
    // What another term says of a temporary one is said of the definitive one, where the
    // plugin leaves the temporary ID there.
    const MENTIONED: usize = 24;
    // The temporary IDs are taken in the order of their numbers, where the plugin takes them
    // in that of a hash table.
    const SEVERAL: [usize; 2] = [28, 29];
    // The plugin of ODK 1.6.1 gives an ID with a negative number, and reads no policy that
    // does not say how many digits an ID has.
    const LATER: [usize; 2] = [10, 38];
    let own = [&[MENTIONED][..], &SEVERAL].concat();
    let mut earlier = [&own[..], &LATER].concat();
    earlier.sort();
    holds_to("kgcl:mint", &[("1.7", &own), ("1.6.1", &earlier)]);
}

#[test]
fn chains_of_plugin_commands_write_what_is_recorded() {
    // 7: an import that is added is read by a `merge` after it, which else would lose it.
    // 9: a definition that is reworded keeps its cross-references.
    // 13, 14 and 17 to 20: ODK 1.6.1 has no `kgcl:store`, and takes `--prefix` for another
    // option of `kgcl:apply`.
    holds_to("", &[("1.7", &[7, 9]), ("1.6.1", &[7, 9, 13, 14, 17, 18, 19, 20])]);
}

/// Run `om` in `dir`, and give what it says and whether it succeeds.
fn om(dir: &Path, args: &[&str]) -> (bool, String) {
    let run = Command::new(BIN).args(args).current_dir(dir).output().unwrap();
    let said = [run.stdout, run.stderr].map(|said| String::from_utf8_lossy(&said).into_owned()).concat();
    (run.status.success(), said)
}

/// A folder with the fixtures in it.
fn folder(name: &str) -> PathBuf {
    let dir = scratch::dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for file in std::fs::read_dir(fixtures()).unwrap().map(|file| file.unwrap()) {
        if file.file_type().unwrap().is_file() {
            std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
        }
    }
    dir
}

fn lines_with(dir: &Path, file: &str, what: &str) -> Vec<String> {
    let text = std::fs::read_to_string(dir.join(file)).unwrap();
    text.lines().filter(|line| line.contains(what)).map(str::to_string).collect()
}

/// Every text a pending change has comes back the same through either form of the changes: one
/// that YAML would read as a number, a word or nothing, one of several lines, a long one that
/// is folded, one with quotation marks or backslashes.
#[test]
fn a_text_reads_back_as_it_was_from_either_form() {
    let dir = folder("texts");
    let taken_out = ["kgcl:extract", "-i", "pending-texts.ofn", "-Y", "all.yaml", "-K", "all.kgcl", "-o", "bare.ofn"];
    assert!(om(&dir, &taken_out).0);
    assert!(om(&dir, &["kgcl:extract", "-i", "pending-texts.ofn", "--apply", "-o", "expected.ofn"]).0);
    let expected = std::fs::read_to_string(dir.join("expected.ofn")).unwrap();
    assert_eq!(expected.matches("AnnotationAssertion(<http://www.geneontology.org/formats/oboInOwl#hasExactSynonym>").count(), 49);
    for form in [["-Y", "all.yaml"], ["-K", "all.kgcl"]] {
        // The YAML form shortens IRIs, by the prefixes of the ontology.
        let (done, said) = om(&dir, &["kgcl:apply", "-i", "bare.ofn", form[0], form[1], "-o", "out.ofn"]);
        assert!(done && !said.contains("ERROR"), "{said}");
        assert_eq!(std::fs::read_to_string(dir.join("out.ofn")).unwrap(), expected, "{form:?}");
    }
}

/// A node that is created with a label alone gets an ID that the same command gives again:
/// the lowest number of the range that no entity has, each node another, or one made from its
/// label. Whatever names the node has the same.
#[test]
fn a_new_node_gets_the_same_id_each_time() {
    let dir = folder("ids");
    let labels = |more: &[&str]| -> Vec<String> {
        let changes = ["-k", "create class 'liver'", "-k", "create class 'spleen'", "-k", "obsolete EX:0000003 with replacement 'liver'"];
        let args: Vec<&str> = ["kgcl:apply", "-i", "terms.ofn"].iter().chain(&changes).chain(more).copied().collect();
        let (done, said) = om(&dir, &[&args[..], &["-o", "out.ofn"]].concat());
        assert!(done, "{said}");
        let mut found = lines_with(&dir, "out.ofn", "\"liver\"");
        found.extend(lines_with(&dir, "out.ofn", "\"spleen\""));
        found.extend(lines_with(&dir, "out.ofn", "IAO_0100001 obo:EX_0000003"));
        assert!(lines_with(&dir, "out.ofn", "autoid").is_empty());
        found
    };
    let numbered = ["--auto-id-prefix", "http://purl.obolibrary.org/obo/EX_", "--auto-id-min", "10"];
    let expected = [
        "AnnotationAssertion(rdfs:label obo:EX_0000012 \"liver\")",
        "AnnotationAssertion(rdfs:label obo:EX_0000013 \"spleen\")",
        "AnnotationAssertion(obo:IAO_0100001 obo:EX_0000003 obo:EX_0000012)",
    ];
    assert_eq!(labels(&numbered), expected);
    let meanwhile = labels(&["--auto-id-temp-prefix", "http://example.org/tmp_"]);
    assert_eq!(meanwhile, labels(&["--auto-id-temp-prefix", "http://example.org/tmp_"]));
    let id = meanwhile[0].split(['<', '>']).nth(1).unwrap();
    assert!(id.len() == "http://example.org/tmp_".len() + 36 && meanwhile[2].contains(id), "{meanwhile:?}");

    // One range has one number, and there are two nodes.
    let (done, said) = om(&dir, &["kgcl:apply", "-i", "terms.ofn", "-k", "create class 'a'", "-k", "create class 'b'", "-o", "none.ofn"]);
    assert!(!done && said.contains("the range has no free ID left"), "{said}");
    std::fs::remove_file(dir.join("ex-idranges.owl")).unwrap();
    let (done, said) = om(&dir, &["kgcl:apply", "-i", "terms.ofn", "-k", "create class 'a'", "-o", "none.ofn"]);
    assert!(!done && said.contains("no range of IDs is given"), "{said}");
    assert!(!dir.join("none.ofn").exists());
}

/// What the commands cannot do they say by name, and write no ontology.
#[test]
fn what_cannot_be_done_is_refused_by_name() {
    let dir = folder("refused");
    for (args, says) in [
        (&["odk:check", "-i", "terms.ofn", "--checks", "spelling"][..], "there is no check `spelling`"),
        (&["kgcl:store", "-i", "terms.ofn", "-k", "rename EX:0000003 from 'kidney' to 'ren'"], "`rename EX:0000003 from \"kidney\" to \"ren\"` cannot be stored"),
        (&["kgcl:store", "-i", "terms.ofn", "-k", "obsolete EX:0000099"], "Node <http://purl.obolibrary.org/obo/EX_0000099> not found"),
        (&["kgcl:apply", "-i", "terms.ofn", "-Y", "unknown.yaml"], "there is no type of change `NoSuchChange`"),
        (&["kgcl:apply", "-i", "terms.ofn", "-k", "obsolete EX:0000003", "--deprecation-profile", "builtin:mine"], "No builtin deprecation profile named 'mine'"),
        (&["kgcl:apply", "-i", "terms.ofn", "-k", "make it so"], "line 1, column 0: a change"),
        (&["odk:obsolete-replace", "-i", "terms.ofn", "--obsolete", "obo:EX_0000003", "--replacement", "obo:EX_specimen"], "is not an entity of its kind"),
    ] {
        let (done, said) = om(&dir, &[args, &["-o", "out.ofn"]].concat());
        assert!(!done && said.contains(says), "{args:?}: {said}");
        assert!(!dir.join("out.ofn").exists(), "{args:?} wrote an ontology");
    }
}

/// A pending change that cannot be applied stays in the ontology, and is told of.
#[test]
fn a_pending_change_that_cannot_be_applied_stays() {
    let dir = folder("stays");
    let pending = std::fs::read_to_string(dir.join("pending-edges.ofn")).unwrap();
    std::fs::write(dir.join("pending-edges.ofn"), pending.replace("kgcl:predicate BFO:0000050", "kgcl:predicate BFO:0000099")).unwrap();
    let (done, said) = om(&dir, &["kgcl:extract", "-i", "pending-edges.ofn", "--apply", "-o", "out.ofn"]);
    assert!(done && said.contains("Edge predicate <http://purl.obolibrary.org/obo/BFO_0000099> not found"), "{said}");
    let left = lines_with(&dir, "out.ofn", "PendingChange obo:");
    assert!(left.len() == 1 && left[0].contains("BFO_0000099"), "{left:?}");
    assert_eq!(lines_with(&dir, "out.ofn", "SubClassOf(obo:EX_0000006 obo:EX_0000001)").len(), 1);
}

/// A date of any month, with parts of a second or without a time, is one a change can say.
#[test]
fn a_change_may_be_of_any_date() {
    let dir = folder("dates");
    for (date, kept) in [
        ("2026-11-23T03:04:05.678+01:00", "2026-11-23T02:04:05Z"),
        ("2026-03-31", "2026-03-31T00:00:00Z"),
        ("2026-12-31T23:59Z", "2026-12-31T23:59:00Z"),
    ] {
        let change = format!("- {{id: A, type: NodeObsoletion, about_node: EX:0000003, change_date: \"{date}\"}}\n");
        std::fs::write(dir.join("one.yaml"), change).unwrap();
        let (done, said) = om(&dir, &["kgcl:store", "-i", "terms.ofn", "-Y", "one.yaml", "-o", "out.ofn"]);
        assert!(done, "{said}");
        assert!(lines_with(&dir, "out.ofn", "/PendingChange> obo:")[0].contains(kept), "{date}");
    }
}

/// A build that runs the commands under ODK 1.7 makes the files its plugins make from its
/// plan, with no Makefile there, and says what it runs with the file each writes.
#[test]
fn a_build_that_runs_the_commands_makes_what_is_recorded() {
    let dir = folder("a-build");
    for entry in std::fs::read_dir(fixtures().join("build")).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, dir.join(path.file_name().unwrap())).unwrap();
    }
    let (planned, said) = om(&dir, &["make", "--regenerate", "--plan-only"]);
    assert!(planned, "{said}");
    std::fs::remove_file(dir.join("Makefile")).unwrap();
    let plan = std::fs::read_to_string(dir.join("owlmake.yaml")).unwrap();
    std::fs::write(dir.join("owlmake.yaml"), format!("{plan}emulate_odk_version: 1.7.0\n")).unwrap();

    let (told, lines) = om(&dir, &["make", "-n"]);
    assert!(told, "{lines}");
    let recorded = fixtures().join("odk-1.7/build");
    let mut names: Vec<String> =
        std::fs::read_dir(&recorded).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert!(!names.is_empty());
    for name in &names {
        let ends = [format!("--output {name}"), format!("-file {name}")];
        assert!(ends.iter().any(|end| lines.contains(end)), "no line of the build says it writes {name}:\n{lines}");
    }

    let (built, said) = om(&dir, &["make"]);
    assert!(built, "{said}");
    let apart: Vec<&String> = names
        .iter()
        .filter(|name| std::fs::read(dir.join(name)).ok() != Some(std::fs::read(recorded.join(name)).unwrap()))
        .collect();
    assert!(apart.is_empty(), "these are not what was recorded: {apart:?}");
}
