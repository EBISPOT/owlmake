//! Delimited tables — the parsers of the TSV/CSV a build reads, [`read`] for data and
//! [`read_instructions`] for a table that tells an ontology command what to do, and the
//! one quoting rule every TSV/CSV a command writes follows.
//!
//! The delimiter is not the whole grammar: a field may be QUOTED, and a quoted
//! field carries the delimiter, line breaks and doubled quotes as data. HPO's
//! `translations/hp-cs.synonyms.tsv` holds `"""Ghost teeth"""` — one field whose
//! value is `"Ghost teeth"` — and reading it by splitting on the tab alone puts
//! six quote characters into a released synonym.

/// Read a delimited table with CSV quoting: a field that OPENS with `"` runs to
/// the closing `"`, `""` inside it is a literal quote, and the delimiter and line
/// breaks inside it are data. A blank line yields no record.
pub fn read(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => in_quotes = true,
            _ if c == delim => record.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                record.push(std::mem::take(&mut field));
                if !(record.len() == 1 && record[0].is_empty()) {
                    records.push(std::mem::take(&mut record));
                } else {
                    record.clear();
                }
            }
            _ => field.push(c),
        }
    }
    if any && (!field.is_empty() || !record.is_empty()) {
        record.push(field);
        if !(record.len() == 1 && record[0].is_empty()) {
            records.push(record);
        }
    }
    records
}

/// Read a table that tells an ontology command what to do: a template, the mappings
/// of `rename`, the `--sources` of `extract`. A blank line is a record of one empty
/// field, and a quote that is never closed refuses the table.
///
/// A quote begins or ends a quoted run anywhere in a field, and the delimiter and
/// line breaks in the run are data. Two quotes together, in a run or after other text
/// of the field, are one quote of the text. The quotes of a run are left out of the
/// field where the run begins or ends it, and in the first three characters of a line.
/// Elsewhere they are part of the text, but one with nothing but white space before it
/// in the field is left out with that white space. So `value "x"` that ends a line is
/// `value "x`.
///
/// In a quoted run or after other text, a backslash stands for the quote, backslash or
/// delimiter after it. Any other backslash is left out.
pub fn read_instructions(text: &str, delim: char) -> Result<Vec<Vec<String>>, String> {
    let mut records = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    // Whether a quoted run is open, and whether the field has begun: a quote or a
    // delimiter turns the second as well as text does.
    let mut quoted = false;
    let mut begun = false;
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let line: Vec<char> = rest[..end].chars().collect();
        let after = &rest[end..];
        rest = after.strip_prefix("\r\n").or_else(|| after.get(1..)).unwrap_or("");
        let mut i = 0;
        while i < line.len() {
            let c = line[i];
            i += 1;
            let next = line.get(i).copied();
            if c == '\\' {
                if let Some(n) = next.filter(|&n| (quoted || begun) && (n == '"' || n == '\\' || n == delim)) {
                    field.push(n);
                    i += 1;
                }
            } else if c == '"' {
                if (quoted || begun) && next == Some('"') {
                    field.push('"');
                    i += 1;
                } else {
                    quoted = !quoted;
                    if i > 3 && line[i - 2] != delim && next.is_some_and(|n| n != delim) {
                        if !field.is_empty() && field.chars().all(crate::dosdp::java::is_whitespace) {
                            field.clear();
                        } else {
                            field.push('"');
                        }
                    }
                }
                begun = !begun;
            } else if c == delim && !quoted {
                record.push(std::mem::take(&mut field));
                begun = false;
            } else {
                field.push(c);
                begun = true;
            }
        }
        if quoted {
            field.push('\n');
        } else {
            begun = false;
            record.push(std::mem::take(&mut field));
            records.push(std::mem::take(&mut record));
        }
    }
    if quoted {
        let text: String = field.chars().take(100).collect();
        return Err(format!("a quote is not closed: {}", text.trim_end()));
    }
    Ok(records)
}

/// The text of a file a person writes for a command: a table, a list of terms or a
/// query. Bytes that are no UTF-8 are read as U+FFFD, and the run says in which line the
/// first of them stands.
pub fn text_of(path: &std::path::Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(String::from_utf8(bytes).unwrap_or_else(|e| {
        let line = 1 + e.as_bytes()[..e.utf8_error().valid_up_to()].iter().filter(|&&b| b == b'\n').count();
        status!("{}: line {line} is not UTF-8: what cannot be read is U+FFFD", path.display());
        String::from_utf8_lossy(e.as_bytes()).into_owned()
    }))
}

/// The delimiter of the table in the file `path`, by the ending of its name in any
/// case: a comma for `.csv`, a tab for `.tsv` and `.tab`. No other file is a table.
pub fn delimiter_of(path: &std::path::Path) -> Result<char, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending).trim().to_lowercase();
    match ending.as_str() {
        "csv" => Ok(','),
        "tsv" | "tab" => Ok('\t'),
        _ => Err(format!(
            "FILE TYPE ERROR unrecognized file type for: {}: a table's name ends in .csv, .tsv or .tab",
            path.display()
        )),
    }
}

/// [`read`] with a tab delimiter.
pub fn read_tsv(text: &str) -> Vec<Vec<String>> {
    read(text, '\t')
}

/// One field as a table writes it: quoted when it holds the delimiter, a quote
/// or a line break, with each quote inside doubled. Any other field is written
/// as it is, leading and trailing spaces and control characters included — so a
/// tab in a value never moves the cells after it into the wrong columns.
pub fn field(s: &str, delim: char) -> std::borrow::Cow<'_, str> {
    if s.contains(delim) || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\"")).into()
    } else {
        s.into()
    }
}

/// One record as a table writes it: its fields, each quoted by [`field`], joined
/// by the delimiter and ended by a line feed.
pub fn record<S: AsRef<str>>(fields: &[S], delim: char) -> String {
    let mut out = String::new();
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push(delim);
        }
        out.push_str(&field(f.as_ref(), delim));
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field is quoted for its delimiter, a quote or a line break, and for
    /// nothing else: a tab in a CSV field and a comma in a TSV one stand bare.
    #[test]
    fn a_field_is_quoted_for_its_delimiter_a_quote_or_a_line_break() {
        assert_eq!(field("plain", ','), "plain");
        assert_eq!(field("a,b", ','), "\"a,b\"");
        assert_eq!(field("a,b", '\t'), "a,b");
        assert_eq!(field("a\tb", '\t'), "\"a\tb\"");
        assert_eq!(field("a\tb", ','), "a\tb");
        assert_eq!(field("a\"b", '\t'), "\"a\"\"b\"");
        assert_eq!(field("a\nb", ','), "\"a\nb\"");
        assert_eq!(field("a\rb", '\t'), "\"a\rb\"");
        assert_eq!(field(" lead", '\t'), " lead");
        assert_eq!(record(&["x", "y\tz", ""], '\t'), "x\t\"y\tz\"\t\n");
    }

    /// The fields of a command's table, and the tables that are refused, are those of
    /// ROBOT 1.9.11's reader.
    #[test]
    fn a_commands_table_is_read_with_its_quotes_and_backslashes() {
        let read = |text: &str| read_instructions(text, '\t');
        for (text, fields) in [
            ("'dee' value \"x\"", &["'dee' value \"x"][..]),
            ("'dee' value \"x\"\tb", &["'dee' value \"x", "b"]),
            ("('dee' value \"x\")", &["('dee' value \"x\")"]),
            ("a\"b\"c", &["ab\"c"]),
            ("e:X\ta\"b\"c", &["e:X", "a\"b\"c"]),
            ("e:X\t  \"x\" y", &["e:X", "x\" y"]),
            ("e:X\ta \"b\tc\" d", &["e:X", "a \"b\tc\" d"]),
            ("\"\"\"x\"\"\"", &["\"x\""]),
            ("a\"\"b", &["a\"b"]),
            ("\\n\ta\\n\ta\\\\\ta\\\"", &["n", "an", "a\\", "a\""]),
            ("\"a\r\nb\"\tc", &["a\nb", "c"]),
        ] {
            let fields: Vec<String> = fields.iter().map(|f| f.to_string()).collect();
            assert_eq!(read(text), Ok(vec![fields]), "{text:?}");
        }
        let rows = |rows: &[&[&str]]| Ok(rows.iter().map(|r| r.iter().map(|f| f.to_string()).collect()).collect());
        assert_eq!(read("\na\tb\r\n\r\nc\rd\n"), rows(&[&[""], &["a", "b"], &[""], &["c"], &["d"]]));
        assert_eq!(read("a\n5\" long\nb"), Err("a quote is not closed: 5 long\nb".to_string()));
    }

    /// What the writer quotes, the reader reads back as the one field it was.
    #[test]
    fn a_written_record_reads_back() {
        let fields = ["say \"hi\"", "tab\there", "line\nbreak", "", "plain"];
        let text = record(&fields, '\t');
        assert_eq!(read_tsv(&text), vec![fields.iter().map(|f| f.to_string()).collect::<Vec<_>>()]);
    }
}
