//! The YAML an ODK configuration is written in.
//!
//! An unquoted value is what YAML 1.1 has it be: `yes` and `on` are true, `no`
//! and `off` false, `010` is eight and `1_000` a thousand. A quoted one is text
//! whatever it holds, so `languages: ["no"]` names Norwegian. Which of the two a
//! value is decides what an option of either kind is given, and a reader that
//! keeps only the text of a value cannot tell them apart: the document is read
//! from the parser's events, which say how each value is written.

use std::collections::HashMap;
use std::sync::LazyLock;

use anyhow::{anyhow, bail, Context, Result};
use regex::Regex;
use saphyr_parser::{Event, Parser, ScalarStyle, Tag};
use serde_yaml::Value;

/// The one document of `text`.
pub(super) fn document(text: &str) -> Result<Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = Reader { events: Parser::new_from_str(text), anchors: HashMap::new() };
    let mut read = None;
    loop {
        match reader.next()? {
            Event::StreamEnd => return Ok(read.unwrap_or(Value::Null)),
            Event::DocumentStart(_) if read.is_some() => {
                bail!("a configuration is one YAML document, and this holds more than one")
            }
            Event::DocumentStart(_) => {
                let first = reader.next()?;
                read = Some(reader.value(first)?);
            }
            _ => {}
        }
    }
}

struct Reader<'a> {
    events: Parser<'a, saphyr_parser::StrInput<'a>>,
    /// What each anchor names, by the number the parser gives it.
    anchors: HashMap<usize, Value>,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Result<Event<'a>> {
        let next = self.events.next().ok_or_else(|| anyhow!("the YAML ends in the middle of a document"))?;
        next.map(|(event, _)| event).map_err(|e| anyhow!("{e}"))
    }

    /// The value `event` opens.
    fn value(&mut self, event: Event<'a>) -> Result<Value> {
        let (anchor, value) = match event {
            Event::Alias(anchor) => {
                let named = self.anchors.get(&anchor).cloned();
                return named.context("an alias (`*name`) stands inside what it names");
            }
            Event::Scalar(text, style, anchor, tag) => (anchor, scalar(&text, style, tag.as_deref())?),
            Event::SequenceStart(anchor, _) => {
                let mut items = Vec::new();
                loop {
                    match self.next()? {
                        Event::SequenceEnd => break,
                        item => items.push(self.value(item)?),
                    }
                }
                (anchor, Value::Sequence(items))
            }
            Event::MappingStart(anchor, _) => {
                let mut entries = Vec::new();
                loop {
                    let key = match self.next()? {
                        Event::MappingEnd => break,
                        // The name of an option is text, however it is written.
                        Event::Scalar(text, ..) => Value::String(text.into_owned()),
                        other => self.value(other)?,
                    };
                    let value = self.next()?;
                    entries.push((key, self.value(value)?));
                }
                (anchor, Value::Mapping(crate::dosdp::yaml_mapping(entries).map_err(|e| anyhow!(e))?))
            }
            other => bail!("a YAML document holds {other:?} where a value stands"),
        };
        if anchor != 0 {
            self.anchors.insert(anchor, value.clone());
        }
        Ok(value)
    }
}

/// The value a scalar is: what its tag says, and without one the text it holds
/// where it is quoted and what [`plain`] makes of it where it is not.
fn scalar(text: &str, style: ScalarStyle, tag: Option<&Tag>) -> Result<Value> {
    let tagged = |suffix: &str, value: Value| -> Result<Value> {
        let fits = match suffix {
            "bool" => value.is_bool(),
            "int" => value.is_i64() || value.is_u64(),
            "float" => value.is_number(),
            _ => value.is_null(),
        };
        if !fits {
            bail!("`{text}` is tagged `!!{suffix}`, and is none");
        }
        Ok(value)
    };
    match tag {
        None if style == ScalarStyle::Plain => plain(text),
        None => Ok(Value::String(text.to_string())),
        Some(tag) if tag.is_yaml_core_schema() => match tag.suffix.as_str() {
            "str" => Ok(Value::String(text.to_string())),
            suffix @ ("bool" | "int" | "float" | "null") => tagged(suffix, plain(text)?),
            other => bail!("`{text}` is tagged `!!{other}`, which no option of a configuration is"),
        },
        Some(tag) if tag.suffix.is_empty() => Ok(Value::String(text.to_string())),
        Some(tag) => bail!("`{text}` is tagged `{}{}`, which no option of a configuration is", tag.handle, tag.suffix),
    }
}

/// What an unquoted value is in YAML 1.1. A date is its text: no option is one.
fn plain(text: &str) -> Result<Value> {
    static INTEGER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^[-+]?(?:0b[0-1_]+|0[0-7_]+|0|[1-9][0-9_]*|0x[0-9a-fA-F_]+|[1-9][0-9_]*(?::[0-5]?[0-9])+)$",
        )
        .unwrap()
    });
    static FLOAT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:[-+]?[0-9][0-9_]*\.[0-9_]*(?:[eE][-+][0-9]+)?|\.[0-9][0-9_]*(?:[eE][-+][0-9]+)?|[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*)$",
        )
        .unwrap()
    });
    Ok(match text {
        "yes" | "Yes" | "YES" | "on" | "On" | "ON" | "true" | "True" | "TRUE" => Value::Bool(true),
        "no" | "No" | "NO" | "off" | "Off" | "OFF" | "false" | "False" | "FALSE" => Value::Bool(false),
        "" | "~" | "null" | "Null" | "NULL" => Value::Null,
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => Value::Number(f64::INFINITY.into()),
        "-.inf" | "-.Inf" | "-.INF" => Value::Number(f64::NEG_INFINITY.into()),
        ".nan" | ".NaN" | ".NAN" => Value::Number(f64::NAN.into()),
        _ if INTEGER.is_match(text) => {
            Value::Number(integer(text).with_context(|| format!("`{text}` is too large a number"))?.into())
        }
        _ if FLOAT.is_match(text) => Value::Number(float(text).with_context(|| format!("`{text}`"))?.into()),
        _ => Value::String(text.to_string()),
    })
}

/// A number of parts to the base 60 (`1:30`) as one, each part read by `read`.
fn in_sixties<N>(digits: &str, sixty: N, zero: N, read: impl Fn(&str) -> Option<N>) -> Option<N>
where
    N: Copy + std::ops::Mul<Output = N> + std::ops::Add<Output = N>,
{
    digits.split(':').try_fold(zero, |sum, part| Some(sum * sixty + read(part)?))
}

fn unsigned(text: &str) -> (bool, String) {
    let digits = text.replace('_', "");
    match digits.strip_prefix('-') {
        Some(rest) => (true, rest.to_string()),
        None => (false, digits.strip_prefix('+').unwrap_or(&digits).to_string()),
    }
}

fn integer(text: &str) -> Option<i64> {
    let (negative, digits) = unsigned(text);
    let read = |digits: &str, base| i64::from_str_radix(digits, base).ok();
    let number = if let Some(bits) = digits.strip_prefix("0b") {
        read(bits, 2)?
    } else if let Some(hex) = digits.strip_prefix("0x") {
        read(hex, 16)?
    } else if digits.len() > 1 && digits.starts_with('0') {
        read(&digits, 8)?
    } else if digits.contains(':') {
        in_sixties(&digits, 60, 0, |part| read(part, 10))?
    } else {
        read(&digits, 10)?
    };
    Some(if negative { -number } else { number })
}

fn float(text: &str) -> Option<f64> {
    let (negative, digits) = unsigned(text);
    let number = in_sixties(&digits, 60.0, 0.0, |part| part.parse::<f64>().ok())?;
    Some(if negative { -number } else { number })
}

#[cfg(test)]
mod tests {
    use super::document;

    fn read(value: &str) -> serde_json::Value {
        let document = document(&format!("option: {value}\n")).unwrap_or_else(|e| panic!("{value}: {e:#}"));
        serde_json::to_value(&document["option"]).unwrap()
    }

    /// What PyYAML 6.0's `FullLoader`, which reads a configuration for ODK, makes
    /// of each spelling.
    #[test]
    fn a_value_is_what_yaml_1_1_has_it_be() {
        use serde_json::json;
        for word in ["yes", "Yes", "YES", "on", "On", "ON", "true", "True", "TRUE", "!!bool yes"] {
            assert_eq!(read(word), json!(true), "{word}");
        }
        for word in ["no", "No", "NO", "off", "Off", "OFF", "false", "False", "FALSE"] {
            assert_eq!(read(word), json!(false), "{word}");
        }
        for text in ["y", "n", "yES", "oN", "1e3", "0o17", "08", "1:75", "a: b", "2020-01-01"] {
            // `a: b` is written in quotes below, where a value that maps is none.
            let written = if text.contains(": ") { format!("'{text}'") } else { text.to_string() };
            assert_eq!(read(&written), json!(text), "{text}");
        }
        for quoted in ["\"yes\"", "'yes'", "!!str yes", "|-\n  yes"] {
            assert_eq!(read(quoted), json!("yes"), "{quoted}");
        }
        for nothing in ["", "~", "null", "NULL"] {
            assert_eq!(read(nothing), json!(null), "{nothing}");
        }
        for (written, number) in
            [("1_000", 1000), ("010", 8), ("0x1F", 31), ("0b101", 5), ("1:30", 90), ("-12", -12), ("+7", 7), ("0", 0)]
        {
            assert_eq!(read(written), json!(number), "{written}");
        }
        for (written, number) in [("1.5", 1.5), ("1.", 1.0), (".5", 0.5), ("1.0e+3", 1000.0), ("-1_0.5", -10.5)] {
            assert_eq!(read(written), json!(number), "{written}");
        }
        for refused in ["!!bool maybe", "!!int yes", "!other yes", "!!set yes", "99999999999999999999"] {
            assert!(document(&format!("option: {refused}\n")).is_err(), "{refused} was read");
        }
    }

    /// Lists, options under options, names, anchors and merges.
    #[test]
    fn a_document_is_read_whole() {
        let text = "\u{feff}# a comment\nshared: &shared {is_large: on, make_base: 'off'}\n\
                    on: 1\nproducts:\n- <<: *shared\n  id: ro\n- {id: go, <<: *shared, is_large: no}\n\
                    ids: [yes, 'no', \"on\"]\nagain: *shared\n";
        let value = serde_json::to_value(document(text).unwrap()).unwrap();
        assert_eq!(value["products"][0], serde_json::json!({"is_large": true, "make_base": "off", "id": "ro"}));
        assert_eq!(value["products"][1], serde_json::json!({"id": "go", "is_large": false, "make_base": "off"}));
        assert_eq!(value["ids"], serde_json::json!([true, "no", "on"]));
        assert_eq!(value["again"], value["shared"]);
        assert_eq!(value["on"], 1);
        assert!(document("a: 1\n---\nb: 2\n").unwrap_err().to_string().contains("more than one"));
        assert!(document("a: [1\n").is_err());
        assert!(document("a: *none\n").is_err());
        assert_eq!(document("").unwrap(), serde_yaml::Value::Null);
    }
}
