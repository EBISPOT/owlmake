//! `--xml-entities`: an XML document that names its namespaces as entities.
//!
//! The document declares an entity for each namespace its root element binds a
//! prefix to, `<!ENTITY owl "http://www.w3.org/2002/07/owl#" >`, and an attribute
//! that holds one of them holds the entity in its place: `rdf:about="&owl;Thing"`.
//! Text between tags is written as it stands.

use std::io::Write;

/// Write `document`, an RDF/XML or OWL/XML document as its writer lays it out,
/// with its namespaces as entities.
pub(super) fn write(document: &str, writer: &mut impl Write) -> std::io::Result<()> {
    let body = document.find("?>").map_or(0, |end| end + "?>".len());
    let (declaration, rest) = document.split_at(body);
    let rest = rest.trim_start();
    let root = rest.trim_start_matches('<').split([' ', '>', '\n']).next().unwrap_or_default();
    let entities = declared(rest);
    write!(writer, "{declaration}\n\n\n<!DOCTYPE {root} [\n")?;
    for (name, namespace) in &entities {
        let value = crate::io::owlrdf::esc_attr(namespace).replace('%', "&#37;");
        writeln!(writer, "    <!ENTITY {name} \"{value}\" >")?;
    }
    write!(writer, "]>\n\n\n")?;
    let mut rest = rest;
    while let Some(open) = rest.find('<') {
        let (text, tag) = rest.split_at(open);
        writer.write_all(text.as_bytes())?;
        let end = tag_end(tag);
        let (tag, after) = tag.split_at(end);
        match tag.starts_with("<!--") {
            true => writer.write_all(tag.as_bytes())?,
            false => {
                // Every second piece stands between two quotes: a value.
                for (i, piece) in tag.split('"').enumerate() {
                    if i > 0 {
                        writer.write_all(b"\"")?;
                    }
                    writer.write_all(if i % 2 == 1 { in_entities(piece, &entities) } else { piece.into() }.as_bytes())?;
                }
            }
        }
        rest = after;
    }
    writer.write_all(rest.as_bytes())
}

/// Where the tag or the comment `text` opens with ends.
fn tag_end(text: &str) -> usize {
    if text.starts_with("<!--") {
        return text.find("-->").map_or(text.len(), |at| at + "-->".len());
    }
    let mut quoted = false;
    let end = text.bytes().position(|b| {
        quoted ^= b == b'"';
        b == b'>' && !quoted
    });
    end.map_or(text.len(), |at| at + 1)
}

/// The prefixes the root element `rest` opens with binds, each with its
/// namespace: the shortest namespace first, and those of one length in order.
fn declared(rest: &str) -> Vec<(String, String)> {
    let tag = &rest[..tag_end(rest)];
    let mut found: Vec<(String, String)> = Vec::new();
    for attribute in tag.split("xmlns:").skip(1) {
        let mut parts = attribute.splitn(3, '"');
        let (Some(name), Some(value)) = (parts.next(), parts.next()) else { continue };
        found.push((name.trim_end_matches('=').to_string(), super::unescape_attr(value)));
    }
    found.sort_by(|a, b| (utf16_len(&a.1), &a.1).cmp(&(utf16_len(&b.1), &b.1)));
    found
}

/// The attribute value `value` with the first of `entities` whose namespace it
/// holds, and is longer than, in that namespace's place wherever it stands. An
/// entity no shorter than its namespace saves nothing and stands for none.
fn in_entities<'a>(value: &'a str, entities: &[(String, String)]) -> std::borrow::Cow<'a, str> {
    for (name, namespace) in entities {
        let shorter = utf16_len(name) + "&;".len() < utf16_len(namespace);
        if shorter && value != namespace && value.contains(namespace.as_str()) {
            return value.replace(namespace.as_str(), &format!("&{name};")).into();
        }
    }
    value.into()
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}
