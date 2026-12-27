//! The document type declaration at the head of an XML document, and the entities its
//! internal subset declares.

use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;

/// A document type declaration.
#[derive(Default)]
pub(crate) struct DocType {
    /// The entities declared with their text, in order, each by its first declaration:
    /// the name, a parameter entity's after a `%`, and the text with its character
    /// references replaced.
    pub declared: Vec<(String, String)>,
    /// Where the document goes on after the declaration.
    pub end: usize,
}

/// The document type declaration of `document`, if it has one: it stands ahead of the
/// root element, with only comments and processing instructions before it.
pub(crate) fn doctype(document: &[u8]) -> Result<Option<DocType>> {
    let mut at = Cursor { text: document, at: 0 };
    at.eat(b"\xEF\xBB\xBF");
    loop {
        at.space();
        if !at.aside()? {
            break;
        }
    }
    if !at.eat(b"<!DOCTYPE") {
        return Ok(None);
    }
    let mut found = DocType::default();
    at.until(b"[>")?;
    if at.eat(b"[") {
        found.subset(&mut at, 0)?;
        if !at.eat(b"]") {
            bail!("the DOCTYPE's internal subset is not closed");
        }
        at.space();
    }
    if !at.eat(b">") {
        bail!("the DOCTYPE is not closed");
    }
    found.end = at.at;
    Ok(Some(found))
}

impl DocType {
    /// The declarations at `at`, up to the end of the subset or of the text of a
    /// parameter entity that `depth` others are around.
    fn subset(&mut self, at: &mut Cursor, depth: usize) -> Result<()> {
        loop {
            at.space();
            if at.aside()? {
                continue;
            }
            if at.eat(b"%") {
                // What a parameter entity stands for is read in its place.
                let name = format!("%{}", at.name()?);
                if !at.eat(b";") {
                    bail!("the reference to {name} in the DOCTYPE is not closed");
                }
                let text = self.declared.iter().find(|(n, _)| *n == name).map(|(_, text)| text.clone());
                if depth == 16 {
                    bail!("the DOCTYPE's entity {name} is nested too deep");
                }
                if let Some(text) = text {
                    let mut inner = Cursor { text: text.as_bytes(), at: 0 };
                    self.subset(&mut inner, depth + 1)?;
                    if !inner.rest().is_empty() {
                        bail!("the DOCTYPE's entity {name} holds no declaration");
                    }
                }
            } else if at.eat(b"<!ENTITY") {
                self.entity(at)?;
            } else if at.eat(b"<!") {
                // What an element or an attribute may be, or a notation is.
                at.until(b">")?;
                at.eat(b">");
            } else {
                return Ok(());
            }
        }
    }

    /// The rest of an entity's declaration. One whose text is in another document has
    /// none here.
    fn entity(&mut self, at: &mut Cursor) -> Result<()> {
        at.space();
        let parameter = at.eat(b"%");
        at.space();
        let name = format!("{}{}", if parameter { "%" } else { "" }, at.name()?);
        at.space();
        if let Some(text) = at.quoted()? {
            if self.declared.iter().all(|(n, _)| *n != name) {
                self.declared.push((name.clone(), characters(text)?));
            }
        } else {
            at.until(b">")?;
        }
        at.space();
        if !at.eat(b">") {
            bail!("the declaration of the entity {name} is not closed");
        }
        Ok(())
    }

    /// What a reference to each entity stands for in the document, by the entity's
    /// name: its text with the references in it replaced in turn. One that refers to
    /// itself, or to what is not declared, stands for nothing and is left out, and so is
    /// a parameter entity, which serves the declaration alone.
    pub(crate) fn entities(&self) -> HashMap<String, Text> {
        let texts: HashMap<&str, &str> = self.declared.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        let names = texts.keys().filter(|name| !name.starts_with('%'));
        names.filter_map(|name| Some((name.to_string(), replaced(name, &texts, &mut Vec::new())?))).collect()
    }
}

/// What an entity stands for in a document.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Text {
    Characters(String),
    /// Text with an element, a comment or the like in it.
    Markup,
}

/// The text of the entity `name` with the references in it replaced; `within` are the
/// entities whose text this one is replaced in.
fn replaced<'a>(name: &'a str, texts: &HashMap<&'a str, &'a str>, within: &mut Vec<&'a str>) -> Option<Text> {
    if let Some(predefined) = quick_xml::escape::resolve_xml_entity(name) {
        return Some(Text::Characters(predefined.to_string()));
    }
    if within.contains(&name) {
        return None;
    }
    let mut rest = *texts.get(name)?;
    let mut markup = rest.contains('<');
    let mut text = String::new();
    within.push(name);
    while let Some((before, after)) = rest.split_once('&') {
        let (reference, after) = after.split_once(';')?;
        text.push_str(before);
        match reference.strip_prefix('#') {
            Some(number) => text.push(character(number)?),
            None => match replaced(reference, texts, within)? {
                Text::Characters(more) => text.push_str(&more),
                Text::Markup => markup = true,
            },
        }
        rest = after;
    }
    within.pop();
    text.push_str(rest);
    Some(if markup { Text::Markup } else { Text::Characters(text) })
}

/// The character a reference names by its number: `233`, or `xE9`.
fn character(number: &str) -> Option<char> {
    let code = match number.strip_prefix('x') {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => number.parse(),
    };
    char::from_u32(code.ok()?)
}

/// `text` with its character references replaced, and every other as it is.
fn characters(text: &str) -> Result<String> {
    let mut replaced = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("&#") {
        replaced.push_str(before);
        let named = after.split_once(';').and_then(|(number, after)| Some((character(number)?, after)));
        let Some((c, after)) = named else { bail!("an entity's text has a reference to no character") };
        replaced.push(c);
        rest = after;
    }
    replaced.push_str(rest);
    Ok(replaced)
}

/// A place in a text.
struct Cursor<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a [u8] {
        &self.text[self.at..]
    }

    fn space(&mut self) {
        self.at += self.rest().iter().take_while(|b| b.is_ascii_whitespace()).count();
    }

    /// Go past `token`, if it stands here. Whether it does.
    fn eat(&mut self, token: &[u8]) -> bool {
        let here = self.rest().starts_with(token);
        if here {
            self.at += token.len();
        }
        here
    }

    /// Go past a comment or a processing instruction, whatever it holds, if one stands
    /// here. Whether one does.
    fn aside(&mut self) -> Result<bool> {
        for (open, close) in [("<!--", "-->"), ("<?", "?>")] {
            if self.eat(open.as_bytes()) {
                let end = self.rest().windows(close.len()).position(|w| w == close.as_bytes());
                self.at += end.ok_or_else(|| anyhow!("a `{open}` is not closed"))? + close.len();
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Go to the first of `ends` that stands in no quotes.
    fn until(&mut self, ends: &[u8]) -> Result<()> {
        while let Some(&b) = self.rest().first() {
            if ends.contains(&b) {
                return Ok(());
            }
            if self.quoted()?.is_none() {
                self.at += 1;
            }
        }
        bail!("a declaration of the DOCTYPE is not closed")
    }

    /// The text in quotes that stands here, if any does, and go past it.
    fn quoted(&mut self) -> Result<Option<&'a str>> {
        let Some(&quote) = self.rest().first().filter(|b| [b'"', b'\''].contains(b)) else { return Ok(None) };
        let text = &self.rest()[1..];
        let end = text.iter().position(|b| *b == quote).ok_or_else(|| anyhow!("a text in the DOCTYPE is not closed"))?;
        self.at += end + 2;
        Ok(Some(std::str::from_utf8(&text[..end])?))
    }

    /// The name that stands here, and go past it.
    fn name(&mut self) -> Result<&'a str> {
        let ends = |b: &u8| b.is_ascii_whitespace() || b"%&;<>\"'[]".contains(b);
        let length = self.rest().iter().position(ends).unwrap_or(self.rest().len());
        if length == 0 {
            bail!("a declaration of the DOCTYPE has no name");
        }
        let name = std::str::from_utf8(&self.rest()[..length])?;
        self.at += length;
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::{doctype, Text};

    /// What `name` stands for in a document whose DOCTYPE has `subset`.
    fn entity(subset: &str, name: &str) -> Option<Text> {
        let document = format!("<?xml version=\"1.0\"?>\n<!DOCTYPE r [{subset}]>\n<r/>");
        let doctype = doctype(document.as_bytes()).unwrap().unwrap();
        assert_eq!(&document[doctype.end..], "\n<r/>", "{subset}");
        doctype.entities().remove(name)
    }

    fn characters(text: &str) -> Option<Text> {
        Some(Text::Characters(text.to_string()))
    }

    #[test]
    fn a_reference_in_an_entity_is_read_where_the_entity_stands() {
        assert_eq!(entity(r#"<!ENTITY a "&b;c"><!ENTITY b 'd">'>"#, "a"), characters("d\">c"));
        assert_eq!(entity(r#"<!ENTITY a "&#x26;amp;&lt;&#233;">"#, "a"), characters("&<\u{e9}"));
        assert_eq!(entity(r#"<!ENTITY a "&b;"><!ENTITY b "&a;">"#, "a"), None);
        assert_eq!(entity(r#"<!ENTITY a "&none;">"#, "a"), None);
        assert_eq!(entity(r#"<!ENTITY a "&b;"><!ENTITY b "&#60;c/>">"#, "a"), Some(Text::Markup));
    }

    #[test]
    fn a_parameter_entity_declares_what_its_text_does_where_it_is_named() {
        let subset = r#"<!ENTITY % p '<!-- <!ENTITY a "1"> --><!ENTITY a "2">'> %p; <!ENTITY a "3">"#;
        assert_eq!(entity(subset, "a"), characters("2"));
        assert_eq!(entity(subset, "%p"), None);
        assert_eq!(entity(r#"<!ENTITY % a "1"><!ENTITY a "2">"#, "a"), characters("2"));
    }

    #[test]
    fn other_declarations_declare_no_entity() {
        let subset = r#"<!ELEMENT r (#PCDATA)><!ATTLIST r a CDATA "]><!ENTITY b '1'>">
            <!NOTATION n SYSTEM "]>"><!ENTITY b SYSTEM "none.txt"><!ENTITY c PUBLIC "-//b" 'none.txt' NDATA n>"#;
        assert_eq!(entity(subset, "b"), None);
        assert_eq!(entity(&format!("{subset}<!ENTITY b '2'>"), "b"), characters("2"));
    }

    #[test]
    fn a_doctype_stands_ahead_of_the_root_element() {
        let end = |document: &str| doctype(document.as_bytes()).unwrap().map(|d| document[d.end..].to_string());
        assert_eq!(end("\u{feff}<!-- <!DOCTYPE a> --><?b >?> <!DOCTYPE r PUBLIC \"[>\" '>'>.").as_deref(), Some("."));
        assert_eq!(end("<r/><!DOCTYPE r>"), None);
        assert_eq!(end("Ontology(<http://example.org/o>)"), None);
        assert!(doctype(b"<!DOCTYPE r [ <!-- ]>").is_err());
        assert!(doctype(b"<!DOCTYPE r [ <!ENTITY a \"b> ]>").is_err());
        assert!(doctype(b"<!DOCTYPE r [ stray ]>").is_err());
    }
}
