//! The prefixes a command reads the CURIEs it is given with.
//!
//! A CURIE on a command line — an option's value, a line of a term file, a
//! template cell, a row of a rename table — is read with this context and
//! nothing else: the built-in map of OBO prefixes (`obo_context.jsonld`), or the
//! `--prefixes` file in its place, or none under `--noprefixes`, and then what
//! the command line binds with `--add-prefixes`, `--prefix` and `--add-prefix`.
//! The prefixes a document declares say how that document writes its IRIs; they
//! never decide what a command line names.
//!
//! What a name is bound to is an address, a keyword of a JSON-LD context, or a
//! name or a CURIE the same context reads: `ex: obo:EX_` binds `ex` to
//! `http://purl.obolibrary.org/obo/EX_`. Anything else is an error
//! ([`Context::bind`]).

use std::borrow::Cow;

use anyhow::{bail, Result};

/// The keywords a JSON-LD context has.
const KEYWORDS: &[&str] = &[
    "@base", "@context", "@container", "@default", "@embed", "@explicit", "@graph", "@id", "@index", "@language",
    "@list", "@omitDefault", "@reverse", "@preserve", "@set", "@type", "@value", "@vocab", "@requireAll",
];

/// What `value` stands for among the definitions `defined` gives, which are those
/// of a context: a defined name is what that name is bound to, a CURIE with a
/// defined prefix is what the prefix is bound to and the rest, and a bare word is
/// under the context's `@vocab`. `open` holds the names being defined, none of
/// which may be made of itself.
fn expand<'a>(
    value: &'a str,
    defined: &impl Fn(&str) -> Option<&'a str>,
    open: &mut Vec<String>,
) -> Result<Cow<'a, str>> {
    if KEYWORDS.contains(&value) {
        return Ok(value.into());
    }
    if let Some(ns) = definition(value, defined, open)? {
        return Ok(ns);
    }
    if let Some((prefix, rest)) = value.split_once(':') {
        if prefix == "_" || rest.starts_with("//") {
            return Ok(value.into());
        }
        return Ok(match definition(prefix, defined, open)? {
            Some(ns) => format!("{ns}{rest}").into(),
            None => value.into(),
        });
    }
    match defined("@vocab") {
        Some(vocab) => Ok(format!("{vocab}{value}").into()),
        None => bail!("`{value}` is no address"),
    }
}

/// What `name` is bound to among the definitions `defined` gives ([`expand`]), or
/// `None` where they do not define it. A definition that comes to no address and
/// no keyword is an error.
fn definition<'a>(
    name: &str,
    defined: &impl Fn(&str) -> Option<&'a str>,
    open: &mut Vec<String>,
) -> Result<Option<Cow<'a, str>>> {
    let Some(value) = defined(name) else { return Ok(None) };
    if matches!(name, "@base" | "@language") {
        return Ok(Some(value.into()));
    }
    if name.is_empty() {
        bail!("a prefix needs a name");
    }
    if KEYWORDS.contains(&name) && name != "@vocab" {
        bail!("`{name}` is a keyword");
    }
    if open.iter().any(|o| o == name) {
        bail!("`{name}` is made of itself");
    }
    if name == value && name.contains(':') {
        return Ok(Some(value.into()));
    }
    let ns = if name == "@vocab" {
        Cow::Borrowed(value)
    } else if name == value {
        match defined("@vocab") {
            Some(vocab) => format!("{vocab}{value}").into(),
            None => bail!("`{value}` is no address"),
        }
    } else {
        open.push(name.to_string());
        let ns = expand(value, defined, open)?;
        open.pop();
        ns
    };
    if ns == "@context" || !(ns.contains(':') || KEYWORDS.contains(&&*ns)) {
        bail!("`{value}` is no address");
    }
    Ok(Some(ns))
}

/// The prefixes a JSON-LD context defines, each with what it is bound to
/// ([`expand`]). A keyword, a keyword's other name and a definition of a whole
/// CURIE are no prefixes. A definition that comes to no address is an error.
pub fn prefixes_defined(definitions: &[(String, String)]) -> Result<Vec<(String, String)>> {
    let map: std::collections::HashMap<&str, &str> =
        definitions.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    let mut out = Vec::new();
    for (name, value) in definitions {
        let Some(ns) = definition(name, &|n| map.get(n).copied(), &mut Vec::new())
            .map_err(|e| e.context(format!("cannot bind the prefix `{name}` to `{value}`")))?
        else {
            continue;
        };
        if !(name.contains(':') || name.starts_with('@') || ns.starts_with('@')) {
            out.push((name.clone(), ns.into_owned()));
        }
    }
    Ok(out)
}

/// What a command line reads CURIEs with. See the module documentation.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// What stands in place of the built-in map: the bindings of a `--prefixes`
    /// file, or none under `--noprefixes`.
    in_place: Option<Vec<(String, String)>>,
    /// The bindings the command line adds, in the order it makes them and as it
    /// spells them; a name bound again keeps its place and takes the later one.
    bound: Vec<(String, String)>,
}

impl Context {
    /// A context with `bindings` in place of the built-in map: those of a
    /// `--prefixes` file, or none for `--noprefixes`.
    pub fn in_place_of_builtin(bindings: Vec<(String, String)>) -> Self {
        Context { in_place: Some(bindings), bound: Vec::new() }
    }

    /// The bindings the command line adds to: the built-in map's, or those in its
    /// place.
    fn base(&self) -> &[(String, String)] {
        self.in_place.as_deref().unwrap_or_else(|| crate::report::obo_context_prefixes())
    }

    /// Bind `name` to `value`: an address, or a name or a CURIE this context reads.
    /// An error where it comes to no address, or where another binding then would
    /// not.
    pub fn bind(&mut self, name: &str, value: &str) -> Result<()> {
        match self.bound.iter_mut().find(|(p, _)| p == name) {
            Some(slot) => slot.1 = value.to_string(),
            None => self.bound.push((name.to_string(), value.to_string())),
        }
        for (bound, _) in &self.bound {
            definition(bound, &|n| self.stated(n), &mut Vec::new())
                .map_err(|e| e.context(format!("cannot bind the prefix `{name}` to `{value}`")))?;
        }
        Ok(())
    }

    /// What the context states `name` is bound to, as it spells it.
    fn stated(&self, name: &str) -> Option<&str> {
        if let Some((_, value)) = self.bound.iter().find(|(p, _)| p == name) {
            return Some(value);
        }
        match &self.in_place {
            Some(bindings) => bindings.iter().find(|(p, _)| p == name).map(|(_, ns)| ns.as_str()),
            None => crate::report::obo_context_map().get(name).map(String::as_str),
        }
    }

    /// The namespace `prefix` names.
    pub fn namespace(&self, prefix: &str) -> Option<Cow<'_, str>> {
        let ns = definition(prefix, &|n| self.stated(n), &mut Vec::new()).ok().flatten()?;
        (!prefix.starts_with('@') && !ns.starts_with('@')).then_some(ns)
    }

    /// Every binding, in order: the built-in map's, or those in its place, then
    /// the ones the command line adds. A name it binds stands with those it adds.
    pub fn entries(&self) -> Vec<(String, String)> {
        let added = |name: &String| self.bound.iter().any(|(p, _)| p == name);
        let base = self.base().iter().filter(|(name, _)| !added(name)).cloned();
        let bound = self.bound.iter().filter_map(|(name, _)| Some((name.clone(), self.namespace(name)?.into_owned())));
        base.chain(bound).collect()
    }

    /// The bindings as a prefix map, for a reader that takes one.
    pub fn prefix_mapping(&self) -> horned_owl::curie::PrefixMapping {
        let mut map = horned_owl::curie::PrefixMapping::default();
        for (name, ns) in self.entries() {
            let _ = map.add_prefix(&name, &ns);
        }
        map
    }

    /// The IRI `term` names, or `None` when it names none.
    ///
    /// An IRI is itself (a `scheme:` whose rest begins `//`, or a blank node
    /// label `_:x`); `prefix:local` with a bound prefix is the prefix's
    /// namespace and the local part, and with an unbound one is taken as an IRI
    /// whose scheme is the prefix; a bare name is the namespace it is bound to.
    /// What comes out names an IRI only when a URL can be made of it — a scheme
    /// the platform reads (`http`, `https`, `ftp`, `file`, `mailto`, `jrt`, and
    /// `jar` with its `!/`), or a well-formed `urn:` — so an unbound `ex:A`
    /// names nothing. The space around a URL is no part of it, and the IRI is
    /// without what stands before it.
    pub fn iri(&self, term: &str) -> Option<String> {
        let iri = match term.split_once(':') {
            Some((prefix, rest)) if prefix == "_" || rest.starts_with("//") => term.to_string(),
            Some((prefix, rest)) => match self.namespace(prefix) {
                Some(ns) => format!("{ns}{rest}"),
                None => term.to_string(),
            },
            None => self.namespace(term)?.to_string(),
        };
        is_url(&iri).then(|| iri.trim_start_matches(|c| c <= ' ').to_string())
    }
}

/// Whether a URL can be made of `iri`. One may be written `url:`, before its
/// scheme.
fn is_url(iri: &str) -> bool {
    let iri = iri.trim_matches(|c| c <= ' ');
    let iri = match iri.get(..4) {
        Some(prefix) if prefix.eq_ignore_ascii_case("url:") => &iri[4..],
        _ => iri,
    };
    let Some((scheme, rest)) = iri.split_once(':') else { return false };
    let scheme = scheme.to_ascii_lowercase();
    if scheme == "urn" {
        return is_urn(rest);
    }
    match scheme.as_str() {
        "http" | "https" | "ftp" | "file" | "mailto" | "jrt" => true,
        "jar" => rest.contains("!/"),
        _ => false,
    }
}

/// Whether `rest`, the text after `urn:`, is a URN's: a namespace of a letter or
/// digit and up to 31 more letters, digits and hyphens, a colon, and one or more
/// characters a URN allows or `%`-escapes.
fn is_urn(rest: &str) -> bool {
    let Some((nid, nss)) = rest.split_once(':') else { return false };
    let mut nid_chars = nid.chars();
    let nid_ok = nid_chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && nid.len() <= 32
        && nid_chars.all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !nid_ok || nss.is_empty() {
        return false;
    }
    let bytes = nss.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            let hex = |j: usize| bytes.get(j).is_some_and(|c| c.is_ascii_hexdigit());
            if !(hex(i + 1) && hex(i + 2)) {
                return false;
            }
            i += 3;
            continue;
        }
        if !(b.is_ascii_alphanumeric() || b"()+,-.:=@;$_!*'".contains(&b)) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A CURIE is read with the built-in map and what the command line binds,
    /// and an IRI as itself; a prefix bound nowhere, a bare word and a
    /// malformed URN name nothing.
    #[test]
    fn a_term_names_the_iri_the_context_makes_of_it() {
        let mut c = Context::default();
        assert_eq!(c.iri("oboInOwl:date").as_deref(), Some("http://www.geneontology.org/formats/oboInOwl#date"));
        assert_eq!(c.iri("GO:0000001").as_deref(), Some("http://purl.obolibrary.org/obo/GO_0000001"));
        assert_eq!(c.iri("dc:title").as_deref(), Some("http://purl.org/dc/terms/title"));
        assert_eq!(c.iri("http://example.org/x").as_deref(), Some("http://example.org/x"));
        assert_eq!(c.iri("urn:isbn:0451450523").as_deref(), Some("urn:isbn:0451450523"));
        assert_eq!(c.iri("GO").as_deref(), Some("http://purl.obolibrary.org/obo/GO_"));
        assert_eq!(c.iri("ex:A"), None);
        assert_eq!(c.iri("A"), None);
        assert_eq!(c.iri("urn:x"), None);
        assert_eq!(c.iri(" https://example.org/x ").as_deref(), Some("https://example.org/x "));
        assert_eq!(c.iri(" GO:0000001"), None);
        assert_eq!(c.iri("url:http://example.org/x").as_deref(), Some("url:http://example.org/x"));
        c.bind("ex", "http://example.org/ex#").unwrap();
        assert_eq!(c.iri("ex:A").as_deref(), Some("http://example.org/ex#A"));
        c.bind("GO", "http://example.org/go/").unwrap();
        assert_eq!(c.iri("GO:1").as_deref(), Some("http://example.org/go/1"));
        let none = Context::in_place_of_builtin(Vec::new());
        assert_eq!(none.iri("GO:1"), None);
        assert_eq!(none.iri("http://example.org/x").as_deref(), Some("http://example.org/x"));
    }

    /// The bindings come out in order, the built-in map's first or those in its
    /// place, and a name the command line binds stands with the ones it adds, at
    /// the place of its first binding there.
    #[test]
    fn a_name_the_command_line_binds_stands_with_those_it_adds() {
        let named = |c: &Context| c.entries().into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        let mut c = Context::default();
        assert_eq!(named(&c)[0], "obo");
        for (name, ns) in [("ex", "http://example.org/ex#"), ("obo", "http://example.org/obo/"), ("ex", "http://a.org/")] {
            c.bind(name, ns).unwrap();
        }
        assert_eq!(named(&c).iter().filter(|name| *name == "obo").count(), 1);
        assert_eq!(
            c.entries()[named(&c).len() - 2..],
            [("ex".into(), "http://a.org/".into()), ("obo".into(), "http://example.org/obo/".into())]
        );
        let file = ["a", "b", "c"].map(|name| (name.to_string(), format!("http://{name}.org/")));
        let mut c = Context::in_place_of_builtin(file.to_vec());
        c.bind("a", "http://example.org/").unwrap();
        assert_eq!(named(&c), ["b", "c", "a"]);
        assert_eq!(c.namespace("a").as_deref(), Some("http://example.org/"));
        assert_eq!(c.namespace("c").as_deref(), Some("http://c.org/"));
    }

    /// A name is bound to an address or to what the context makes of a name or a
    /// CURIE, whichever is bound later among them. What comes to neither binds
    /// nothing, and the message says which binding it is.
    #[test]
    fn a_name_is_bound_to_an_address_or_to_what_the_context_reads() {
        for (name, value, ns) in [
            ("ex", "http://x.org/", Some("http://x.org/")),
            ("ex", "foo:bar", Some("foo:bar")),
            ("ex", "urn:x:", Some("urn:x:")),
            ("ex", "obo:BAR_", Some("http://purl.obolibrary.org/obo/BAR_")),
            ("ex", "obo", Some("http://purl.obolibrary.org/obo/")),
            ("ex", "@id", None),
            ("@base", "http://x.org/", None),
            ("@vocab", "http://x.org/", None),
        ] {
            let mut c = Context::default();
            c.bind(name, value).unwrap_or_else(|e| panic!("{name}: {value}: {e:#}"));
            assert_eq!(c.namespace(name).as_deref(), ns, "{name}: {value}");
        }
        for (name, value) in [
            ("ex", "p"),
            ("ex", ""),
            ("ex", "ex"),
            ("ex", "/p"),
            ("ex", "//p"),
            ("ex", "x y"),
            ("ex", "@context"),
            ("ex", "@foo"),
            ("ex", "ex:p"),
            ("obo", "p"),
            ("", "http://x.org/"),
            ("@id", "http://x.org/"),
            ("@vocab", "p"),
            ("@foo", "p"),
        ] {
            let e = Context::default().bind(name, value).expect_err(value);
            assert!(e.to_string().contains(&format!("the prefix `{name}` to `{value}`")), "{e:#}");
        }
        let mut c = Context::default();
        c.bind("ex", "obo:EX_").unwrap();
        c.bind("obo", "http://o.org/").unwrap();
        assert_eq!(c.namespace("ex").as_deref(), Some("http://o.org/EX_"));
        assert!(c.bind("obo", "ex:o").is_err());
    }

    /// The prefixes of a context file are what its definitions come to among
    /// themselves; a keyword's other name and the definition of a CURIE are none.
    #[test]
    fn the_prefixes_of_a_context_are_what_its_definitions_come_to() {
        let defined = |d: &[(&str, &str)]| {
            let d: Vec<_> = d.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
            prefixes_defined(&d)
        };
        let some = defined(&[
            ("id", "@id"),
            ("name", "ex:name"),
            ("ex", "http://x.org/"),
            ("word", "word"),
            ("ex:q", "ex:q"),
            ("@vocab", "http://v.org/"),
        ]);
        let expected = [("name", "http://x.org/name"), ("ex", "http://x.org/"), ("word", "http://v.org/word")];
        assert_eq!(some.unwrap(), expected.map(|(n, v)| (n.to_string(), v.to_string())));
        assert!(defined(&[("ex", "p")]).is_err());
        assert!(defined(&[("a", "b:x"), ("b", "a:y")]).is_err());
    }
}
