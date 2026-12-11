//! `obo-grep` — keep the stanzas of an OBO file that match a regex.
//!
//! An OBO file is a header followed by stanzas separated by blank lines, and
//! editors filter it at that grain: *the Term stanzas*, *everything that is not
//! obsolete*, *the stanzas with an id in this list*. The input is read as
//! bytes, so a file that is not yet valid OBO — a reasoner's raw output, a
//! stanza stream half-way through a pipeline, a line in another encoding —
//! filters as readily as a finished one, and what is kept is kept byte for
//! byte.
//!
//! Records are cut at `\n\n`, and each keeps its separator. The first record
//! that does not open with `[` is the header: it is written through unchanged
//! (unless `--noheader` or `--count`) and never matched. Every other record is
//! tested against the regex as a whole, so a pattern may span a stanza's lines,
//! and is written if it matches — or, under `--neg`, if it does not. `--count`
//! writes the number of records kept instead of the records.
//!
//! The regex is matched over bytes: a `.` is one byte, and `\w`, `\d`, `\s`,
//! `\b` and a case-insensitive match know the ASCII characters alone. A `$`
//! holds at the end of a record and before the newline that ends it.
//!
//! The options stand ahead of the files, and one this command has none for is
//! passed over. Every argument from the first that is no option is an input
//! file, `-` being standard input, and the files are read from the last named
//! to the first.
//!
//! `obo-grep.pl` is this command's older name, and a recipe that calls the
//! script by that name reaches this implementation: bare, by a path, or handed
//! to `perl`.

use std::io::{Read, Write};

use anyhow::{Context, Result};
use regex::bytes::{Regex, RegexBuilder};

struct Args {
    regex: String,
    negate: bool,
    count: bool,
    noheader: bool,
    files: Vec<String>,
}

fn usage() -> String {
    format!(
        "obo-grep (owlmake {}) — keep the stanzas of an OBO file that match a regex\n\n\
         Usage: obo-grep [--noheader] [--neg] [--count] [-r REGEX | --regexp-file FILE] OBO-FILE...\n\n\
         Options:\n  \
         -r, --regexp REGEX   keep the stanzas REGEX matches\n      \
         --regexp-file FILE   keep the stanzas whose id is one of FILE's lines\n  \
         -v, --neg            keep the stanzas that do NOT match\n  \
         -c, --count          print how many stanzas were kept instead of them\n      \
         --noheader           do not write the header through\n\n\
         The options stand ahead of the files. A file named `-` is standard input,\n\
         and the files are read from the last named to the first.",
        env!("CARGO_PKG_VERSION")
    )
}

fn parse(args: &[String]) -> Result<Option<Args>> {
    let mut out = Args { regex: String::new(), negate: false, count: false, noheader: false, files: Vec::new() };
    let mut at = 0;
    // An option opens with `-` and is more than that: `-` alone is a file.
    while let Some(opt) = args.get(at).filter(|a| a.len() > 1 && a.starts_with('-')) {
        at += 1;
        let mut value = |what: &str| -> Result<&String> {
            let value = args.get(at).with_context(|| format!("{opt} needs {what}"))?;
            at += 1;
            Ok(value)
        };
        match opt.as_str() {
            "-h" | "--help" => {
                println!("{}", usage());
                return Ok(None);
            }
            "-r" | "--regexp" => out.regex = value("a regex")?.clone(),
            "--regexp-file" => {
                let f = value("a file")?;
                let text = std::fs::read_to_string(f).with_context(|| format!("reading {f}"))?;
                let ids: Vec<&str> = text.lines().collect();
                out.regex = format!("id: ({})\n", ids.join("|"));
            }
            "-c" | "--count" => out.count = true,
            "--noheader" => out.noheader = true,
            "-v" | "--neg" => out.negate = true,
            // `--idfile FILE` names nothing this command reads.
            "--idfile" => {
                value("a file")?;
            }
            _ => {}
        }
    }
    out.files = args[at..].to_vec();
    Ok(Some(out))
}

/// The records of `text`: each run up to and including a `\n\n`, and whatever
/// follows the last one.
fn records(text: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i + 1 < text.len() {
        if text[i] == b'\n' && text[i + 1] == b'\n' {
            out.push(&text[start..i + 2]);
            start = i + 2;
            i = start;
        } else {
            i += 1;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

pub fn run(args: &[String], stdin: &mut dyn Read, stdout: &mut dyn Write) -> Result<()> {
    let Some(a) = parse(args)? else { return Ok(()) };
    let re: Regex =
        RegexBuilder::new(&a.regex).unicode(false).build().with_context(|| format!("regex `{}`", a.regex))?;
    // A `$` holds before the newline that ends a record too, so a record is
    // also tested without it; a `\z` holds at the record's very end alone.
    let ends_before_newline = !a.regex.contains("\\z");
    let matches = |rec: &[u8]| {
        re.is_match(rec) || (ends_before_newline && rec.last() == Some(&b'\n') && re.is_match(&rec[..rec.len() - 1]))
    };
    let mut kept = 0usize;
    for f in a.files.iter().rev() {
        let mut text = Vec::new();
        if f == "-" {
            stdin.read_to_end(&mut text).context("reading standard input")?;
        } else {
            text = std::fs::read(f).with_context(|| format!("cannot open {f}"))?;
        }
        let mut header_seen = false;
        for rec in records(&text) {
            if !header_seen && !rec.starts_with(b"[") {
                if !a.noheader && !a.count {
                    stdout.write_all(rec)?;
                }
                header_seen = true;
                continue;
            }
            if matches(rec) != a.negate {
                kept += 1;
                if !a.count {
                    stdout.write_all(rec)?;
                }
            }
        }
    }
    if a.count {
        writeln!(stdout, "{kept}")?;
    }
    Ok(())
}

pub fn main(args: &[String]) -> i32 {
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    match run(args, &mut std::io::stdin().lock(), &mut out).and_then(|()| Ok(out.flush()?)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("obo-grep: {e:#}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OBO: &str = "format-version: 1.2\nontology: x\n\n[Term]\nid: X:1\nname: one\nis_a: X:2\n\n[Term]\nid: X:2\nname: two\n\n[Typedef]\nid: part_of\n";

    fn grep(args: &[&str]) -> String {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let mut out = Vec::new();
        run(&args, &mut OBO.as_bytes(), &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn keeps_the_header_and_the_matching_stanzas() {
        assert_eq!(
            grep(&["-r", "Term", "-"]),
            "format-version: 1.2\nontology: x\n\n[Term]\nid: X:1\nname: one\nis_a: X:2\n\n[Term]\nid: X:2\nname: two\n\n"
        );
    }

    #[test]
    fn negates_counts_and_drops_the_header() {
        assert_eq!(grep(&["--neg", "-r", "is_a:", "--noheader", "-"]), "[Term]\nid: X:2\nname: two\n\n[Typedef]\nid: part_of\n");
        assert_eq!(grep(&["-c", "-r", "id: X:", "-"]), "2\n");
    }

    /// A pattern is matched against the whole stanza, so an alternation with
    /// `|` in it is one pattern and may reach across lines.
    #[test]
    fn a_pattern_spans_the_stanza() {
        assert_eq!(grep(&["--noheader", "-r", "(name: two|nothing)", "-"]), "[Term]\nid: X:2\nname: two\n\n");
        assert_eq!(grep(&["--noheader", "-r", "one\nis_a", "-"]), "[Term]\nid: X:1\nname: one\nis_a: X:2\n\n");
    }

    /// The options stand ahead of the files: one this command has none for is
    /// passed over, and whatever follows the first file is a file.
    #[test]
    fn options_stand_ahead_of_the_files() {
        assert_eq!(grep(&["--noheader", "-x", "-r", "two", "-"]), "[Term]\nid: X:2\nname: two\n\n");
        let args: Vec<String> = ["-r", "two", "-", "--neg"].iter().map(|s| s.to_string()).collect();
        let err = run(&args, &mut OBO.as_bytes(), &mut Vec::new()).unwrap_err();
        assert!(format!("{err:#}").contains("cannot open --neg"), "{err:#}");
    }

    /// The files are read from the last named to the first, each with its own
    /// header.
    #[test]
    fn files_are_read_from_the_last_named_to_the_first() {
        let dir = std::env::temp_dir().join(format!("owlmake-obo-grep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.obo"), dir.join("b.obo"));
        std::fs::write(&a, "ontology: a\n\n[Term]\nid: A:1\n").unwrap();
        std::fs::write(&b, "ontology: b\n\n[Term]\nid: B:1\n").unwrap();
        let out = grep(&["-r", "Term", a.to_str().unwrap(), b.to_str().unwrap()]);
        assert_eq!(out, "ontology: b\n\n[Term]\nid: B:1\nontology: a\n\n[Term]\nid: A:1\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The input is bytes, and so is what the regex reads: a line in another
    /// encoding goes through as it is, a `.` is one byte, and `\w` is an ASCII
    /// letter.
    #[test]
    fn the_input_and_the_regex_are_bytes() {
        let obo: &[u8] = b"h: 1\n\n[Term]\nid: X:1\nname: caf\xc3\xa9 one\n\n[Term]\nid: X:2\nname: latin \xe9 byte\n";
        let grep = |args: &[&str]| -> Vec<u8> {
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            let mut out = Vec::new();
            run(&args, &mut &obo[..], &mut out).unwrap();
            out
        };
        let (first, second): (&[u8], &[u8]) =
            (b"[Term]\nid: X:1\nname: caf\xc3\xa9 one\n\n", b"[Term]\nid: X:2\nname: latin \xe9 byte\n");
        assert_eq!(grep(&["--noheader", "-r", "latin", "-"]), second);
        assert_eq!(grep(&["--noheader", "-r", "caf.. one", "-"]), first);
        assert_eq!(grep(&["--noheader", "-r", "caf. one", "-"]), b"");
        assert_eq!(grep(&["--noheader", "-r", r"caf\w+ one", "-"]), b"");
        assert_eq!(grep(&["--noheader", "-r", "caf\u{e9}", "-"]), first);
    }

    /// A `$` holds at the end of a record and before the newline that ends it.
    /// A record that a blank line ends has two newlines there, so only the
    /// last record of a file ends where a `$` holds.
    #[test]
    fn a_dollar_holds_before_the_newline_that_ends_a_record() {
        assert_eq!(grep(&["--noheader", "-r", "id: part_of$", "-"]), "[Typedef]\nid: part_of\n");
        assert_eq!(grep(&["--noheader", "-r", "name: two$", "-"]), "");
        assert_eq!(grep(&["--noheader", "-r", r"id: part_of\z", "-"]), "");
        assert_eq!(grep(&["--noheader", "-r", r"id: part_of\n\z", "-"]), "[Typedef]\nid: part_of\n");
    }
}
