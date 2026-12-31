//! `om odk-mapping`, held to the ODK's image and to `om` itself: each command line of
//! `tests/fixtures/odk-mapping/lines.txt` is put through the mapping as it is printed, and
//! what comes of it is what the image made of the line
//! (`scripts/gen_odk_mapping_fixture.sh`).

mod scratch;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_om");

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/odk-mapping")
}

fn read(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn om(args: &[&str], dir: &Path) -> Output {
    Command::new(BIN).args(args).current_dir(dir).stdin(Stdio::null()).output().unwrap()
}

/// What a command printed, on both of its streams.
fn said(output: &Output) -> String {
    [&output.stdout, &output.stderr].map(|bytes| String::from_utf8_lossy(bytes).into_owned()).concat()
}

/// A line of the mapping, by its columns.
#[derive(Debug, Clone)]
struct Row {
    odk: String,
    om: String,
    note: String,
}

/// What `om odk-mapping` prints: its lines, and the lists under them.
struct Mapping {
    rows: Vec<Row>,
    /// What `COMMAND`, `NAME` and `Not in om` list, the last of each table that has one.
    lists: BTreeMap<&'static str, Vec<String>>,
}

fn mapping() -> Mapping {
    let printed = om(&["odk-mapping"], Path::new("."));
    assert!(printed.status.success(), "{}", said(&printed));
    let text = String::from_utf8(printed.stdout).unwrap();
    let mut rows = Vec::new();
    let mut paragraphs: Vec<String> = Vec::new();
    for line in text.lines().filter(|line| line.starts_with("  ")) {
        let columns: Vec<&str> = line.trim().split("   ").map(str::trim).filter(|column| !column.is_empty()).collect();
        if let [odk, om, note @ ..] = &columns[..] {
            rows.push(Row { odk: odk.to_string(), om: om.to_string(), note: note.join(" ") });
        } else if ["COMMAND: ", "NAME: ", "Not in om"].iter().any(|opens| line.trim().starts_with(opens)) {
            paragraphs.push(line.trim().to_string());
        } else {
            let held = paragraphs.last_mut().unwrap_or_else(|| panic!("no list for {line:?}"));
            held.push(' ');
            held.push_str(line.trim());
        }
    }
    let mut lists: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    for paragraph in paragraphs {
        let kind = ["COMMAND", "NAME", "Not in om"].into_iter().find(|kind| paragraph.starts_with(kind)).unwrap();
        let (_, listed) = paragraph.split_once(": ").unwrap();
        lists.entry(kind).or_default().extend(listed.trim_end_matches('.').split(", ").map(str::to_string));
    }
    Mapping { rows, lists }
}

impl Mapping {
    /// The row that `line` is read by, with the words its names stand for there. A row that is
    /// the line itself comes before one that is of any such line.
    fn row_of<'a>(&'a self, line: &str) -> Option<(&'a Row, BTreeMap<&'a str, String>)> {
        let itself = self.rows.iter().find(|row| row.odk == line).map(|row| (row, BTreeMap::new()));
        itself.or_else(|| self.rows.iter().find_map(|row| self.read_by(row, line).map(|given| (row, given))))
    }

    fn read_by<'a>(&self, row: &'a Row, line: &str) -> Option<BTreeMap<&'a str, String>> {
        let mut given = BTreeMap::new();
        let mut words = line.split(' ').peekable();
        let mut names = row.odk.split(' ').peekable();
        while let Some(name) = names.next() {
            match name {
                // Whatever stands before the image's name.
                "..." => {
                    let until = *names.peek()?;
                    while words.next_if(|word| *word != until).is_some() {}
                }
                "ARGS" => {
                    given.insert(name, words.by_ref().collect::<Vec<_>>().join(" "));
                }
                "TARGET" => {
                    let options = words.by_ref().take_while(|word| !word.contains('=')).collect::<Vec<_>>();
                    let values = line.split(' ').filter(|word| word.contains('=')).collect::<Vec<_>>().join(" ");
                    given.insert(name, options.join(" "));
                    given.insert("NAME=VALUE", values);
                    return Some(given);
                }
                "FILE" => {
                    given.insert(name, words.next()?.to_string());
                }
                "COMMAND" | "NAME" => {
                    let word = words.next()?;
                    // The options of the ontology command stand ahead of its first command.
                    let listed = self.lists.get(name).is_some_and(|names| names.iter().any(|n| n == word));
                    if !row.om.starts_with("COMMAND") && !listed && !word.starts_with("--") {
                        return None;
                    }
                    given.insert(name, word.to_string());
                }
                _ => {
                    words.next_if(|word| *word == name)?;
                }
            }
        }
        words.next().is_none().then_some(given)
    }

    /// `line`, written for the ODK, as the mapping has it run, and what of the mapping it goes
    /// through: the lines, and the names of the lists.
    fn translated(&self, line: &str) -> (String, Vec<String>) {
        let mut line = line.to_string();
        let mut through = Vec::new();
        while !line.starts_with("om ") {
            let (row, given) = self.row_of(&line).unwrap_or_else(|| panic!("no line of the mapping reads `{line}`"));
            through.push(row.odk.clone());
            through.extend(["COMMAND", "NAME"].iter().filter_map(|name| given.get(name).cloned()));
            // The later commands of a chain.
            if let Some(chain) = line.strip_prefix("robot ") {
                let words = || chain.split(' ');
                through.extend(words().filter(|word| self.lists["COMMAND"].iter().any(|of| of == word)).map(str::to_string));
                let rows = words().map(|word| format!("robot {word} ARGS"));
                through.extend(rows.filter(|odk| self.rows.iter().any(|row| row.odk == *odk)));
            }
            let words = row.om.split(' ').map(|word| given.get(word).cloned().unwrap_or_else(|| word.to_string()));
            line = words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
        }
        (line, through)
    }
}

fn lines() -> Vec<(String, String)> {
    let split = |line: &str| line.split_once('\t').map(|(name, line)| (name.to_string(), line.to_string())).unwrap();
    read(fixtures().join("lines.txt")).lines().map(split).collect()
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        match entry.path().is_dir() {
            true => copy(&entry.path(), &to.join(entry.file_name())),
            false => drop(std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap()),
        }
    }
}

/// The files under `dir`, by their paths from it.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
            match path.is_dir() {
                true => folders.push(path),
                false => {
                    let name = path.strip_prefix(dir).unwrap().to_str().unwrap().to_string();
                    found.insert(name, std::fs::read(&path).unwrap());
                }
            }
        }
    }
    found
}

/// A copy of the fixture's `src/ontology`, in a repository of its own.
fn repository(name: &str) -> PathBuf {
    let root = scratch::dir().join(name);
    copy(&fixtures().join("src"), &root.join("src"));
    root.join("src/ontology")
}

/// The command line `line` run by a shell that has `om` for this binary.
fn run(line: &str, dir: &Path) -> Output {
    let words = format!("om() {{ '{BIN}' \"$@\"; }}\n{line}");
    Command::new("sh").arg("-c").arg(words).current_dir(dir).stdin(Stdio::null()).output().unwrap()
}

/// What is alike of a file whenever it is made: not a database, how a file is packed, the
/// order of the statements of a graph, the ids `kgx` draws for its edges, or the time.
fn alike(name: &str, bytes: &[u8]) -> String {
    let mut text = String::new();
    match name.rsplit('.').next() {
        Some("db") => return text,
        Some("gz") => drop(flate2::read::GzDecoder::new(bytes).read_to_string(&mut text).unwrap()),
        _ => text = String::from_utf8(bytes.to_vec()).unwrap(),
    }
    let sorted = |mut lines: Vec<&str>| {
        lines.sort_unstable();
        lines.join("\n")
    };
    let of_a_date = |line: &str| line.starts_with("AnnotationAssertion(Annotation(<http://purl.org/dc/terms/date> ");
    match name {
        "x-relation-graph.tsv.gz" | "out.nt" => sorted(text.lines().collect()),
        "out.ttl" => sorted(text.split("\n\n").collect()),
        "out.ofn" => text.lines().map(|line| if of_a_date(line) { &line[line.find("^^").unwrap()..] } else { line }).collect::<Vec<_>>().join("\n"),
        "out_edges.tsv" => sorted(text.lines().map(|line| line.split_once('\t').unwrap().1).collect()),
        _ => text,
    }
}

/// The day it is, as the version of a release made without one states it.
fn day() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d").to_string()
}

/// `files` as a release made on `day` has them: in the recorded ones its version is the day
/// they were recorded.
fn released_on(day: &str, files: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let version = regex::Regex::new(r"\breleases/\d{4}-\d{2}-\d{2}\b").unwrap();
    let on_the_day = |text: &String| version.replace_all(text, format!("releases/{day}")).into_owned();
    files.iter().map(|(file, text)| (file.clone(), on_the_day(text))).collect()
}

/// The lines whose answer the tool of ODK 1.7 spoils, which a run that emulates it gives.
const SPOILED: &[&str] = &["odk_obsolete-replace", "owltools", "ontology-release-runner"];

#[test]
fn what_a_line_of_the_mapping_runs_does_what_the_odk_does() {
    let mapping = mapping();
    let mut wrong = String::new();
    for (name, line) in lines() {
        let (own, through) = mapping.translated(&line);
        let dir = repository(&format!("mapped_{name}"));
        let before = files(&dir);
        let started = day();
        let ran = match SPOILED.contains(&&*name) {
            true => run(&own.replacen("om ", "om __emulate-robot-version=1.9.11 __emulate-odk-version=1.7.0 ", 1), &dir),
            false => run(&own, &dir),
        };
        let answer = fixtures().join("odk-1.7/answers").join(&name);
        let mut expected = if answer.is_dir() { files(&answer) } else { BTreeMap::new() };
        let failed = expected.remove("failed").is_some();
        let printed = expected.remove("stdout").unwrap_or_default();
        let mut differs = |what: &str| wrong.push_str(&format!("{name}: `{line}` as `{own}`: {what}\n{}", said(&ran)));
        if ran.status.success() == failed {
            differs(&format!("{}", ran.status));
        }
        // What make and ROBOT print, and these, is what they do or are.
        const LOGS: &[&str] = &["make", "robot", "check-rdfxml", "odk-info", "ontology-release-runner", "relation-graph", "semsql"];
        let logs = through.iter().map(String::as_str).chain([&*line]).any(|row| LOGS.contains(&row.split(' ').next().unwrap()));
        if !logs && ran.stdout != printed {
            differs("prints otherwise");
        }
        let made: BTreeMap<String, String> = files(&dir)
            .iter()
            .filter(|(file, bytes)| before.get(*file) != Some(bytes))
            .map(|(file, bytes)| (file.clone(), alike(file, bytes)))
            .collect();
        let expected: BTreeMap<String, String> =
            expected.iter().map(|(file, bytes)| (file.clone(), alike(file, bytes))).collect();
        // A run that midnight falls in is of either day.
        let on_its_day = released_on(&started, &expected);
        let expected = if made == on_its_day { on_its_day } else { released_on(&day(), &expected) };
        if made != expected {
            let names: Vec<_> = made.keys().chain(expected.keys()).filter(|file| made.get(*file) != expected.get(*file)).collect();
            differs(&format!("makes other files: {names:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// What no command line of `lines.txt` goes through, since the image has it not or it needs
/// the web: the tests below hold these.
const OF_ITS_OWN: &[&str] = &[
    "amm validate_id_ranges.sc FILE",
    "curl",
    "make update_repo",
    "make-release-assets.py",
    "odk.py seed ARGS",
    "robot flybase:rewrite-def ARGS",
    "robot uberon:create-species-subset ARGS",
    "robot uberon:inference-diff ARGS",
    "robot uberon:merge-equivalent-sets ARGS",
    "robot uberon:merge-species ARGS",
    "robot upheno:extract-upheno-relations ARGS",
    "simple_pattern_tester.py",
    "wget",
];

fn recorded(name: &str) -> BTreeSet<String> {
    read(fixtures().join("odk-1.7").join(name)).lines().map(str::to_string).collect()
}

#[test]
fn every_name_of_the_mapping_is_one_a_command_line_uses() {
    let mapping = mapping();
    let used: BTreeSet<String> = lines().iter().flat_map(|(_, line)| mapping.translated(line).1).collect();
    let printed = mapping.rows.iter().map(|row| &row.odk).chain(&mapping.lists["COMMAND"]).chain(&mapping.lists["NAME"]);
    let unused: BTreeSet<&str> = printed.map(String::as_str).filter(|name| !used.contains(*name)).collect();
    assert_eq!(unused, OF_ITS_OWN.iter().copied().collect::<BTreeSet<_>>());
}

/// Each command of ROBOT and of the image's plugins is one the mapping names, and each
/// program it names is one of the image's.
#[test]
fn the_mapping_names_what_the_image_has() {
    let mapping = mapping();
    let absent = &mapping.lists["Not in om"];
    let words = mapping.rows.iter().filter_map(|row| row.odk.strip_prefix("robot ")?.strip_suffix(" ARGS"));
    let named: BTreeSet<String> =
        words.map(str::to_string).chain(mapping.lists["COMMAND"].clone()).chain(absent.clone()).collect();
    let robot = recorded("robot.txt");
    let unnamed: Vec<_> = robot.difference(&named).collect();
    assert!(unnamed.is_empty(), "ROBOT has {unnamed:?}");
    let foreign: Vec<_> = mapping.lists["COMMAND"].iter().filter(|command| !robot.contains(*command)).collect();
    assert!(foreign.is_empty(), "ROBOT has no {foreign:?}");

    // The image of ODK 1.6 has the script that uploads a release, and 1.7 has it not.
    let programs = recorded("programs.txt");
    let others = absent.iter().filter(|name| !robot.contains(*name) && *name != "and any other");
    for name in mapping.lists["NAME"].iter().filter(|name| *name != "make-release-assets.py").chain(others) {
        assert!(programs.contains(name), "the image has no {name}");
    }
}

/// What the mapping says `om` has not is refused as no command of `om`, and what it says of a
/// program's commands is so of each the image's has.
#[test]
fn what_the_mapping_says_is_not_in_om_is_refused() {
    let mapping = mapping();
    let dir = scratch::dir().join("refused");
    std::fs::create_dir_all(&dir).unwrap();
    for name in mapping.lists["Not in om"].iter().filter(|name| *name != "and any other") {
        let ran = om(&[name], &dir);
        assert!(!ran.status.success(), "{name}: {}", said(&ran));
    }
    for (program, all) in std::fs::read_dir(fixtures().join("odk-1.7/commands"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .map(|program| (program.clone(), recorded(&format!("commands/{program}"))))
    {
        let row = mapping.rows.iter().find(|row| row.odk == format!("{program} ARGS"));
        let note = row.map_or("", |row| &row.note);
        let listed = |of: &str| of.split(", ").map(str::to_string).collect::<BTreeSet<_>>();
        let refused: BTreeSet<String> = match (note.strip_prefix("only its "), note.strip_prefix("all but its ")) {
            (Some(only), _) => {
                let only = listed(only);
                assert!(only.is_subset(&all), "{program} has {all:?}, and the mapping says {note}");
                all.difference(&only).cloned().collect()
            }
            (_, Some(but)) => listed(but),
            _ => BTreeSet::new(),
        };
        assert!(refused.is_subset(&all), "{program} has {all:?}, and the mapping says {note}");
        let own = row.map_or(program.as_str(), |row| row.om.split(' ').nth(1).unwrap());
        for command in &all {
            // An input that is not there, where a program wants one ahead of its command.
            let options: &[&str] = if program == "runoak" { &["-i", "pronto:none.obo"] } else { &[] };
            let ran = om(&[&[own], options, &[command]].concat(), &dir);
            let says = said(&ran);
            let is_refused = !ran.status.success()
                && says.contains(command.as_str())
                && ["unknown command", "unsupported", "not one of its commands", "not yet implemented"]
                    .iter()
                    .any(|why| says.contains(why));
            assert_eq!(is_refused, refused.contains(command), "{program} {command}: {says}");
        }
    }
    let of_options: Vec<&Row> = mapping.rows.iter().filter(|row| row.note.contains("refused by name")).collect();
    assert_eq!(of_options.len(), 5, "{of_options:?}");
    std::fs::write(dir.join("a.ofn"), read(fixtures().join("src/ontology/a.ofn"))).unwrap();
    for row in of_options {
        let command = row.om.strip_prefix("om ").unwrap().strip_suffix(" ARGS").unwrap();
        let ran = om(&command.split(' ').chain(["a.ofn", "--no-such-option"]).collect::<Vec<_>>(), &dir);
        assert!(!ran.status.success() && said(&ran).contains("--no-such-option"), "{command}: {}", said(&ran));
    }
}

/// The commands of plugins that have a name of their own, those of the plugins the image has
/// not among them: the two names are one command.
#[test]
fn a_command_of_a_plugin_is_the_same_by_its_own_name() {
    let here = Path::new(".");
    let mut of_their_own = 0;
    for row in mapping().rows {
        let Some(own) = row.note.strip_prefix("or om ") else { continue };
        let [word, own] = [&row.om["om ".len()..], own].map(|line| line.strip_suffix(" ARGS").unwrap());
        assert_eq!(row.odk, format!("robot {word} ARGS"));
        let help = om(&[word, "--help"], here);
        assert!(help.status.success() && said(&help).contains("Usage"), "{word}: {}", said(&help));
        assert_eq!(said(&om(&[own, "--help"], here)), said(&help), "{word}");
        of_their_own += 1;
    }
    assert!(of_their_own >= 6, "{of_their_own}");
}

/// `curl` and `wget` read the web, so each reads a server that is here.
#[test]
fn a_download_the_mapping_names_is_made() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a.txt", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let mut stream = stream.unwrap();
            let mut asked = Vec::new();
            while !asked.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                asked.push(byte[0]);
            }
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nthere").unwrap();
        }
    });
    let mapping = mapping();
    let dir = scratch::dir().join("downloads");
    std::fs::create_dir_all(&dir).unwrap();
    for (line, made) in [(format!("curl -L -o curl.txt {url}"), "curl.txt"), (format!("wget -O wget.txt {url}"), "wget.txt")] {
        let ran = run(&mapping.translated(&line).0, &dir);
        assert!(ran.status.success(), "{line}: {}", said(&ran));
        assert_eq!(read(dir.join(made)), "there");
    }
    server.join().unwrap();
}

/// The lines of the mapping whose other side is no program of the image of ODK 1.7: a script
/// that repositories have, two of ODK 1.6, and what makes and updates a repository.
#[test]
fn what_stands_for_a_script_does_what_the_mapping_says() {
    let mapping = mapping();
    let ran = |line: &str, dir: &Path| {
        let (own, _) = mapping.translated(line);
        (run(&own, dir), own)
    };
    let dir = repository("scripts");
    let ranges = read(dir.join("x-idranges.owl"));
    let (checked, own) = ran("amm validate_id_ranges.sc x-idranges.owl", &dir);
    assert!(checked.status.success(), "{own}: {}", said(&checked));
    std::fs::write(dir.join("x-idranges.owl"), ranges.replace(">= 1000", ">= 900")).unwrap();
    let (checked, own) = ran("amm validate_id_ranges.sc x-idranges.owl", &dir);
    assert!(!checked.status.success(), "{own}: {}", said(&checked));

    // Each of these asks the web about what it is given, and is given nothing.
    for (line, says) in [
        ("make-release-assets.py x.owl", "no --token given"),
        ("simple_pattern_tester.py", "simple_pattern_tester.py: no pattern directory given"),
    ] {
        let (refused, own) = ran(line, &dir);
        assert!(!refused.status.success() && said(&refused).contains(says), "{own}: {}", said(&refused));
    }

    let empty = scratch::dir().join("seeded");
    std::fs::create_dir_all(&empty).unwrap();
    let (seeded, own) = ran("odk.py seed -c", &empty);
    assert_eq!(own, "om seed --id ID");
    assert!(seeded.status.success(), "{own}: {}", said(&seeded));
    assert_eq!(files(&empty).keys().collect::<Vec<_>>(), ["owlmake.yaml"]);
}

/// `om update-repo` is held to the ODK by `tests/update_repo.rs`.
#[test]
fn a_repository_is_updated_as_the_mapping_says() {
    let (own, _) = mapping().translated("make update_repo");
    let of = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/odk-1.7-update");
    let before = std::fs::read_dir(of).unwrap().map(|entry| entry.unwrap().path().join("before")).find(|dir| dir.is_dir());
    let updated = [("update-own", own.as_str()), ("update-make", "om make update_repo")].map(|(name, line)| {
        let root = scratch::dir().join(name);
        copy(before.as_ref().unwrap(), &root);
        let ran = run(line, &root);
        assert!(ran.status.success(), "{line}: {}", said(&ran));
        files(&root)
    });
    assert_eq!(own, "om update-repo");
    assert_ne!(updated[0], files(before.as_ref().unwrap()));
    assert!(updated[0] == updated[1], "`{own}` and `om make update_repo` leave two trees");
}
