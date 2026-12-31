//! XML catalogs: where the document an IRI names is read.
//!
//! A [`Catalog`] is read as the OASIS standard for XML catalogs has it. Its `<uri>` entries
//! name one IRI each. `<rewriteURI>` and `<uriSuffix>` name many by how they begin or end,
//! and `<delegateURI>` and `<nextCatalog>` hand on to another catalog. What an entry gives
//! is a reference, which `xml:base` and the place of the catalog make whole: a file of the
//! repository, another by its full path or a `file:` IRI, or an address of the web
//! ([`Origin`]).
//!
//! Catalogs are kept by hand, and by editors that add to what is there. Of several `<uri>`
//! entries for one IRI the last counts, or the last whose file is there. A path that is
//! there as it is written, `%20` and all, or beside the catalog and not under its
//! `xml:base`, is found there.
//!
//! A run may write the catalog it reads by, so the file is read when an IRI is first looked
//! up, and again once it has changed.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};

use super::imports::{Origin, Stamp};
use crate::emulation::Behaviour;

/// The namespace of an XML catalog's elements.
const NAMESPACE: &[u8] = b"urn:oasis:names:tc:entity:xmlns:xml:catalog";

/// Where the documents a run asks for by an IRI are read, as one or more catalogs say.
#[derive(Clone, Default)]
pub(crate) struct Catalog {
    /// The first that says where an IRI's document is counts.
    parts: Vec<Part>,
}

#[derive(Clone)]
enum Part {
    /// What the file at this path says.
    File(PathBuf, Arc<Mutex<Option<Arc<Entries>>>>),
    Stated(BTreeMap<String, Origin>),
}

impl Catalog {
    /// The catalog in the file `path`, which is read once it is asked. One that is not there
    /// names nothing.
    pub(crate) fn at(path: &Path) -> Catalog {
        Catalog { parts: vec![Part::File(path.to_path_buf(), Default::default())] }
    }

    /// The catalog in the file `path`, read here: one that is not there is reported, and one
    /// that is no catalog fails.
    pub(crate) fn read(path: &Path) -> Result<Catalog> {
        let catalog = Catalog::at(path);
        if !path.is_file() {
            status!("catalog {} is not a file: imports are read without a catalog", path.display());
        }
        for part in &catalog.parts {
            part.entries()?;
        }
        Ok(catalog)
    }

    /// Read `iri` from `origin`, whatever the catalogs so far say of it.
    pub(crate) fn state(&mut self, iri: &str, origin: Origin) {
        if !matches!(self.parts.first(), Some(Part::Stated(_))) {
            self.parts.insert(0, Part::Stated(BTreeMap::new()));
        }
        if let Some(Part::Stated(stated)) = self.parts.first_mut() {
            stated.insert(iri.to_string(), origin);
        }
    }

    /// Ask `other` for what the catalogs so far say nothing of.
    pub(crate) fn then(&mut self, other: Catalog) {
        self.parts.extend(other.parts);
    }

    /// Where the document `iri` names is, where a catalog says. A catalog that cannot be
    /// read fails whatever is asked of it.
    pub(crate) fn find(&self, iri: &str) -> Result<Option<Origin>> {
        for part in &self.parts {
            let found = match part {
                Part::File(..) => part.entries()?.find(iri),
                Part::Stated(stated) => stated.get(iri).cloned(),
            };
            if found.is_some() {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// The IRIs the catalogs name one by one, each with where its document is.
    pub(crate) fn named(&self) -> Result<BTreeMap<String, Origin>> {
        let mut named = BTreeMap::new();
        for part in &self.parts {
            match part {
                Part::File(..) => part.entries()?.names(&mut named),
                Part::Stated(stated) => {
                    for (iri, origin) in stated {
                        named.entry(iri.clone()).or_insert_with(|| origin.clone());
                    }
                }
            }
        }
        Ok(named)
    }

    /// The text of a catalog that says what these do, wherever it stands.
    pub(crate) fn text(&self) -> Result<String> {
        let mut text = String::from("<catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n");
        for (iri, origin) in self.named()? {
            text.push_str(&format!("  <uri name=\"{}\" uri=\"{}\"/>\n", escaped(&iri), escaped(&reference(&origin)?)));
        }
        for part in &self.parts {
            if let Part::File(path, _) = part {
                if path.is_file() {
                    let catalog = reference(&Origin::File(path.clone()))?;
                    text.push_str(&format!("  <nextCatalog catalog=\"{}\"/>\n", escaped(&catalog)));
                }
            }
        }
        text.push_str("</catalog>\n");
        Ok(text)
    }
}

impl Part {
    /// What the file says, read again where one it was read from has changed.
    fn entries(&self) -> Result<Arc<Entries>> {
        let Part::File(path, read) = self else { return Ok(Default::default()) };
        let mut read = read.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entries) = read.as_ref().filter(|entries| entries.is_current()) {
            return Ok(entries.clone());
        }
        let entries = Entries::of_file(path, &mut Origin::File(path.clone()).settled().into_iter().collect()).with_context(|| format!("reading catalog {}", path.display()))?;
        Ok(read.insert(Arc::new(entries)).clone())
    }
}

/// `origin` as a reference of a catalog that holds wherever the catalog stands.
fn reference(origin: &Origin) -> Result<String> {
    Ok(match origin {
        Origin::Web(address) => address.clone(),
        Origin::File(path) => std::path::absolute(path)?.display().to_string().replace('%', "%25"),
    })
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// What one catalog says.
#[derive(Default)]
struct Entries {
    /// `<uri>`: the places its document may be, the one to take first ahead of the others.
    uris: HashMap<String, Vec<Origin>>,
    /// `<rewriteURI>`: what an IRI begins with, and what stands in place of that.
    rewrites: Vec<(String, String, Vec<Base>)>,
    /// `<uriSuffix>`: what an IRI ends in.
    suffixes: Vec<(String, Vec<Origin>)>,
    /// `<delegateURI>`: what an IRI begins with, and the catalog to ask of it.
    delegates: Vec<(String, Entries)>,
    /// `<nextCatalog>`.
    next: Vec<Entries>,
    /// The files all this was read from, as they were.
    files: Vec<(PathBuf, Option<Stamp>)>,
}

/// What a reference is relative to.
#[derive(Clone, PartialEq, Eq)]
enum Base {
    Folder(PathBuf),
    Web(String),
}

impl Entries {
    fn of_file(path: &Path, within: &mut Vec<Origin>) -> Result<Entries> {
        let origin = Origin::File(path.to_path_buf());
        let stamp = origin.stamp();
        let mut entries = match path.is_file() {
            true => Entries::of_text(&std::fs::read_to_string(path)?, Base::Folder(folder_of(path)), within)?,
            false => Entries::default(),
        };
        entries.files.push((path.to_path_buf(), stamp));
        Ok(entries)
    }

    /// Those of a catalog another one hands on to. `within` is the catalogs being read, and
    /// one of them says nothing here that it does not say there.
    fn of_another(places: &[Origin], within: &mut Vec<Origin>) -> Result<Entries> {
        let Some(origin) = first_there(places) else { return Ok(Entries::default()) };
        let key = origin.settled().unwrap_or_else(|| origin.clone());
        if within.contains(&key) {
            return Ok(Entries::default());
        }
        within.push(key);
        let entries = match &origin {
            Origin::File(path) => {
                if !path.is_file() {
                    status!("catalog {}, which another names, is not a file: imports are read without it", path.display());
                }
                Entries::of_file(path, within)
            }
            Origin::Web(address) => super::http_get(address, super::Coding::Decoded)
                .and_then(|text| Ok(String::from_utf8(text)?))
                .and_then(|text| Entries::of_text(&text, Base::Web(address.clone()), within)),
        };
        within.pop();
        entries.with_context(|| format!("reading catalog {origin}"))
    }

    fn of_text(text: &str, base: Base, within: &mut Vec<Origin>) -> Result<Entries> {
        use quick_xml::events::{BytesStart, Event};
        use quick_xml::name::ResolveResult;
        let uris_alone = Behaviour::CatalogOfUriEntriesAlone.is_reproduced();
        let mut entries = Entries::default();
        let mut reader = quick_xml::NsReader::from_str(text);
        // What the references of each open element are relative to.
        let mut open: Vec<Base> = Vec::new();
        let mut rooted = false;
        loop {
            let (of, event) = reader.read_resolved_event()?;
            let of_a_catalog = matches!(of, ResolveResult::Bound(namespace) if namespace.0 == NAMESPACE);
            let (element, is_empty): (BytesStart, bool) = match event {
                Event::Start(element) => (element, false),
                Event::Empty(element) => (element, true),
                Event::End(_) => {
                    open.pop();
                    continue;
                }
                Event::Text(t) if open.is_empty() && !t.iter().all(u8::is_ascii_whitespace) => {
                    bail!("it has text outside its root element")
                }
                Event::Eof if !open.is_empty() => bail!("it ends within an element"),
                Event::Eof if !rooted => bail!("it has no root element"),
                Event::Eof => break,
                _ => continue,
            };
            rooted = true;
            let mut given: HashMap<String, String> = HashMap::new();
            for attribute in element.attributes() {
                let attribute = attribute?;
                let name = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
                given.insert(name, attribute.unescape_value()?.into_owned());
            }
            let around = open.last().unwrap_or(&base);
            let here = match given.get("xml:base").filter(|_| !uris_alone) {
                Some(stated) => around.under(stated),
                None => around.clone(),
            };
            // An element whose name has no prefix is the catalog's in whatever namespace the
            // document puts it, which may be of an edition of the format that there is not
            // (`urn:oasis:names:tc:entity:xmlns:1.0:catalog`).
            if element.name().prefix().is_none() || (of_a_catalog && !uris_alone) {
                let bases = if here == base { vec![here.clone()] } else { vec![here.clone(), base.clone()] };
                let of = |iri: &str, reference: &str| Some((given.get(iri)?.clone(), given.get(reference)?.clone()));
                match element.local_name().as_ref() {
                    b"uri" => {
                        if let Some((iri, reference)) = of("name", "uri") {
                            entries.uris.entry(iri).or_default().splice(0..0, places(&bases, &reference));
                        }
                    }
                    _ if uris_alone => {}
                    b"rewriteURI" => {
                        if let Some((start, prefix)) = of("uriStartString", "rewritePrefix") {
                            entries.rewrites.push((start, prefix, bases));
                        }
                    }
                    b"uriSuffix" => {
                        if let Some((end, reference)) = of("uriSuffix", "uri") {
                            entries.suffixes.push((end, places(&bases, &reference)));
                        }
                    }
                    b"delegateURI" => {
                        if let Some((start, catalog)) = of("uriStartString", "catalog") {
                            let to = Entries::of_another(&places(&bases, &catalog), within)?;
                            entries.files.extend(to.files.iter().cloned());
                            entries.delegates.push((start, to));
                        }
                    }
                    b"nextCatalog" => {
                        if let Some(catalog) = given.get("catalog") {
                            let to = Entries::of_another(&places(&bases, catalog), within)?;
                            entries.files.extend(to.files.iter().cloned());
                            entries.next.push(to);
                        }
                    }
                    _ => {}
                }
            }
            if !is_empty {
                open.push(here);
            }
        }
        Ok(entries)
    }

    fn is_current(&self) -> bool {
        self.files.iter().all(|(path, stamp)| Origin::File(path.clone()).stamp() == *stamp)
    }

    fn find(&self, iri: &str) -> Option<Origin> {
        if let Some(places) = self.uris.get(iri) {
            return first_there(places);
        }
        let rewrites = self.rewrites.iter().filter_map(|(start, prefix, bases)| Some((start.len(), iri.strip_prefix(start.as_str())?, prefix, bases)));
        if let Some((_, rest, prefix, bases)) = rewrites.max_by_key(|(length, ..)| *length) {
            return first_there(&places(bases, &format!("{prefix}{rest}")));
        }
        if let Some((_, places)) = self.suffixes.iter().filter(|(end, _)| iri.ends_with(end.as_str())).max_by_key(|(end, _)| end.len()) {
            return first_there(places);
        }
        let mut delegates: Vec<&(String, Entries)> = self.delegates.iter().filter(|(start, _)| iri.starts_with(start.as_str())).collect();
        if !delegates.is_empty() {
            delegates.sort_by_key(|(start, _)| std::cmp::Reverse(start.len()));
            return delegates.iter().find_map(|(_, to)| to.find(iri));
        }
        self.next.iter().find_map(|next| next.find(iri))
    }

    /// Add the IRIs this names one by one to `named`, but for those that are there.
    fn names(&self, named: &mut BTreeMap<String, Origin>) {
        for (iri, places) in &self.uris {
            if let Some(origin) = first_there(places).filter(|_| !named.contains_key(iri)) {
                named.insert(iri.clone(), origin);
            }
        }
        for (start, to) in &self.delegates {
            let mut theirs = BTreeMap::new();
            to.names(&mut theirs);
            theirs.into_iter().filter(|(iri, _)| iri.starts_with(start.as_str())).for_each(|(iri, origin)| {
                named.entry(iri).or_insert(origin);
            });
        }
        self.next.iter().for_each(|next| next.names(named));
    }
}

/// The first of `places` whose document may be there, else the first.
fn first_there(places: &[Origin]) -> Option<Origin> {
    let may_be_there = |origin: &&Origin| match origin {
        Origin::File(path) => path.is_file(),
        Origin::Web(_) => true,
    };
    places.iter().find(may_be_there).or(places.first()).cloned()
}

/// Where the document that `reference` names may be, by each of `bases` in turn.
fn places(bases: &[Base], reference: &str) -> Vec<Origin> {
    let mut places: Vec<Origin> = Vec::new();
    for place in bases.iter().flat_map(|base| base.places(reference)) {
        if !places.contains(&place) {
            places.push(place);
        }
    }
    places
}

impl Base {
    /// Where the document that `reference` names may be: a path as it reads without its
    /// percent-escapes, and as it is written.
    fn places(&self, reference: &str) -> Vec<Origin> {
        if names_a_scheme(reference) {
            return vec![match (super::file_iri_path(reference), self) {
                (Some(path), Base::Folder(folder)) => Origin::File(folder.join(path)),
                (Some(path), Base::Web(_)) => Origin::File(path),
                (None, _) => Origin::Web(reference.to_string()),
            }];
        }
        match self {
            Base::Folder(folder) => {
                let decoded = crate::build::percent_decode(reference);
                let mut ways = vec![decoded.as_str(), reference];
                ways.dedup();
                if Behaviour::CatalogOfUriEntriesAlone.is_reproduced() {
                    ways.reverse();
                }
                ways.into_iter().map(|way| Origin::File(folder.join(way))).collect()
            }
            Base::Web(address) => vec![Origin::Web(joined(address, reference).into_owned())],
        }
    }

    /// The base an `xml:base` states within this one: the folder it names, or the one of
    /// the file it names.
    fn under(&self, stated: &str) -> Base {
        if stated.is_empty() {
            return self.clone();
        }
        if names_a_scheme(stated) && super::file_iri_path(stated).is_none() {
            return Base::Web(stated.to_string());
        }
        match (super::file_iri_path(stated), self) {
            (None, Base::Web(address)) => Base::Web(joined(address, stated).into_owned()),
            (path, _) => {
                let path = path.unwrap_or_else(|| PathBuf::from(crate::build::percent_decode(stated)));
                let folder = if stated.ends_with('/') { path } else { folder_of(&path) };
                Base::Folder(match self {
                    Base::Folder(around) => around.join(folder),
                    Base::Web(_) => folder,
                })
            }
        }
    }
}

/// Whether `reference` names its scheme. A drive's letter is none.
fn names_a_scheme(reference: &str) -> bool {
    super::owx::has_scheme(reference) && !(cfg!(windows) && reference.find(':') == Some(1))
}

/// `reference` by the address `base`.
fn joined<'a>(base: &str, reference: &'a str) -> Cow<'a, str> {
    use super::turtle::iri::Iri;
    match Iri::lenient(base).and_then(|base| base.resolve_text(reference)) {
        Ok(address) => Cow::Owned(address),
        Err(_) => Cow::Borrowed(reference),
    }
}

fn folder_of(path: &Path) -> PathBuf {
    path.parent().unwrap_or(Path::new("")).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">";

    /// A folder with a catalog of `entries` and the files `files` in it.
    fn folder(tag: &str, entries: &str, files: &[&str]) -> PathBuf {
        let dir = crate::scratch::dir().join(format!("catalog-{tag}"));
        std::fs::remove_dir_all(&dir).ok();
        for file in files {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("catalog-v001.xml"), format!("{HEAD}{entries}</catalog>\n")).unwrap();
        dir
    }

    fn find(dir: &Path, iri: &str) -> Option<Origin> {
        Catalog::read(&dir.join("catalog-v001.xml")).unwrap().find(iri).unwrap()
    }

    fn file(dir: &Path, path: &str) -> Option<Origin> {
        Some(Origin::File(dir.join(path)))
    }

    /// What an entry gives is a path beside the catalog, a path in full, a `file:` IRI or
    /// an address of the web, which is no path.
    #[test]
    fn an_entry_names_a_file_or_an_address() {
        let dir = folder(
            "kinds",
            "<uri name=\"http://x/a\" uri=\"imports/a.owl\"/>\
             <uri name=\"http://x/b\" uri=\"/full/b.owl\"/>\
             <uri name=\"http://x/c\" uri=\"file:/full/c.owl\"/>\
             <uri name=\"http://x/d\" uri=\"file:///full/a%20folder/d.owl\"/>\
             <uri name=\"http://x/e\" uri=\"http://y.org/with%20escapes/e.owl\"/>\
             <uri name=\"http://x/f\" uri=\"imports/a:b.owl\"/>\
             <uri name='http://x/g?h=1&amp;i=2'\n uri = 'imports/g&amp;h.owl'></uri>",
            &[],
        );
        assert_eq!(find(&dir, "http://x/a"), file(&dir, "imports/a.owl"));
        assert_eq!(find(&dir, "http://x/b"), file(&dir, "/full/b.owl"));
        assert_eq!(find(&dir, "http://x/c"), file(&dir, "/full/c.owl"));
        assert_eq!(find(&dir, "http://x/d"), file(&dir, "/full/a folder/d.owl"));
        assert_eq!(find(&dir, "http://x/e"), Some(Origin::Web("http://y.org/with%20escapes/e.owl".into())));
        assert_eq!(find(&dir, "http://x/f"), file(&dir, "imports/a:b.owl"));
        assert_eq!(find(&dir, "http://x/g?h=1&i=2"), file(&dir, "imports/g&h.owl"));
        assert_eq!(find(&dir, "http://x/none"), None);
    }

    /// An entry inside a comment is none, and the text of a catalog that breaks off is not
    /// taken for one that ends there.
    #[test]
    fn a_comment_says_nothing_and_a_broken_catalog_fails() {
        let dir = folder("comments", "<uri name=\"http://x/a\" uri=\"a.owl\"/><!-- <uri name=\"http://x/a\" uri=\"b.owl\"/> <uri name=\"http://x/b\" uri=\"b.owl\"/> -->", &["a.owl", "b.owl"]);
        assert_eq!(find(&dir, "http://x/a"), file(&dir, "a.owl"));
        assert_eq!(find(&dir, "http://x/b"), None);
        let catalog = dir.join("catalog-v001.xml");
        for broken in ["", "words", "<catalog><uri name=", "<catalog>", "<catalog><group></catalog>", "<catalog><uri name=a uri=b/></catalog>"] {
            std::fs::write(&catalog, broken).unwrap();
            assert!(Catalog::read(&catalog).is_err(), "{broken:?}");
            assert!(Catalog::at(&catalog).find("http://x/a").is_err(), "{broken:?}");
        }
    }

    /// Escapes are bytes of UTF-8, and a path that is there as it is written is found too.
    #[test]
    fn a_path_is_read_without_its_escapes_or_as_it_is_written() {
        let entries = "<uri name=\"http://x/a\" uri=\"caf%C3%A9.owl\"/><uri name=\"http://x/b\" uri=\"b%20c.owl\"/>";
        let dir = folder("escapes", entries, &["b%20c.owl"]);
        assert_eq!(find(&dir, "http://x/a"), file(&dir, "café.owl"));
        assert_eq!(find(&dir, "http://x/b"), file(&dir, "b%20c.owl"));
        std::fs::write(dir.join("b c.owl"), "").unwrap();
        assert_eq!(find(&dir, "http://x/b"), file(&dir, "b c.owl"));
    }

    /// Of several entries for one IRI the last counts whose file is there, and an address
    /// counts as one.
    #[test]
    fn the_last_entry_whose_file_is_there_counts() {
        let entry = |uri: &str| format!("<uri name=\"http://x/a\" uri=\"{uri}\"/>");
        let of = |uris: &[&str]| {
            let dir = folder("several", &uris.iter().map(|uri| entry(uri)).collect::<String>(), &["a.owl", "b.owl"]);
            find(&dir, "http://x/a").map(|origin| origin.to_string().replace(&format!("{}/", dir.display()), ""))
        };
        assert_eq!(of(&["a.owl", "b.owl"]).as_deref(), Some("b.owl"));
        assert_eq!(of(&["a.owl", "none.owl"]).as_deref(), Some("a.owl"));
        assert_eq!(of(&["none.owl", "nothing.owl"]).as_deref(), Some("nothing.owl"));
        assert_eq!(of(&["a.owl", "http://y/b.owl"]).as_deref(), Some("<http://y/b.owl>"));
        assert_eq!(of(&["http://y/b.owl", "none.owl"]).as_deref(), Some("<http://y/b.owl>"));
    }

    /// The rest of what a catalog may say: other catalogs, rules for many IRIs, and what
    /// its paths are relative to.
    #[test]
    fn a_catalog_hands_on_and_rewrites() {
        let files = ["sub/a.owl", "sub/b.owl", "top.owl"];
        let dir = folder(
            "rules",
            "<group xml:base=\"sub/\"><uri name=\"http://x/a\" uri=\"a.owl\"/><uri name=\"http://x/top\" uri=\"top.owl\"/></group>\
             <group xml:base=\"http://y.org/z/\"><uri name=\"http://x/web\" uri=\"w.owl\"/></group>\
             <group xml:base=\"\"><rewriteURI uriStartString=\"http://r/\" rewritePrefix=\"other/\"/></group>\
             <rewriteURI uriStartString=\"http://r/s/\" rewritePrefix=\"sub/\"/>\
             <rewriteURI uriStartString=\"http://w/\" rewritePrefix=\"http://y.org/\"/>\
             <uriSuffix uriSuffix=\"/b.owl\" uri=\"sub/b.owl\"/>\
             <delegateURI uriStartString=\"http://d/\" catalog=\"sub/more.xml\"/>\
             <nextCatalog catalog=\"sub/more.xml\"/><nextCatalog catalog=\"catalog-v001.xml\"/><nextCatalog catalog=\"none.xml\"/>",
            &files,
        );
        let more = "<uri name=\"http://x/a\" uri=\"never.owl\"/><uri name=\"http://d/a\" uri=\"a.owl\"/><uri name=\"http://n/a\" uri=\"a.owl\"/>";
        std::fs::write(dir.join("sub/more.xml"), format!("{HEAD}{more}<nextCatalog catalog=\"../catalog-v001.xml\"/></catalog>")).unwrap();
        for (iri, path) in [
            ("http://x/a", "sub/a.owl"),
            ("http://x/top", "top.owl"),
            ("http://r/s/a.owl", "sub/a.owl"),
            ("http://r/t.owl", "other/t.owl"),
            ("http://q/b.owl", "sub/b.owl"),
            ("http://d/a", "sub/a.owl"),
            ("http://n/a", "sub/a.owl"),
        ] {
            assert_eq!(find(&dir, iri), file(&dir, path), "{iri}");
        }
        assert_eq!(find(&dir, "http://x/web"), Some(Origin::Web("http://y.org/z/w.owl".into())));
        assert_eq!(find(&dir, "http://w/v.owl"), Some(Origin::Web("http://y.org/v.owl".into())));
        // One that a prefix hands on is asked of that catalog alone.
        assert_eq!(find(&dir, "http://d/none"), None);
        let named: Vec<String> = Catalog::at(&dir.join("catalog-v001.xml")).named().unwrap().into_keys().collect();
        assert_eq!(named, ["http://d/a", "http://n/a", "http://x/a", "http://x/top", "http://x/web"]);
    }

    /// The elements of a catalog are told by their namespace, and by their names alone where
    /// those have no prefix.
    #[test]
    fn a_catalog_is_read_in_any_namespace_its_names_have_no_prefix_for() {
        let dir = folder("namespaces", "", &["b.owl"]);
        let entry = |prefix: &str| format!("<{prefix}uri name=\"http://x/b\" uri=\"b.owl\"/>");
        let found = |text: String| {
            let path = dir.join("catalog.xml");
            std::fs::write(&path, text).unwrap();
            Catalog::read(&path).unwrap().find("http://x/b").unwrap()
        };
        const EDITIONS: &str = "urn:oasis:names:tc:entity:xmlns";
        let there = file(&dir, "b.owl");
        assert_eq!(found(format!("<catalog xmlns=\"{EDITIONS}:1.0:catalog\">{}</catalog>", entry(""))), there);
        assert_eq!(found(format!("<catalog>{}</catalog>", entry(""))), there);
        assert_eq!(found(format!("<c:catalog xmlns:c=\"{EDITIONS}:xml:catalog\">{}</c:catalog>", entry("c:"))), there);
        let another = format!("<catalog xmlns=\"{EDITIONS}:xml:catalog\" xmlns:o=\"http://o/\">{}</catalog>", entry("o:"));
        assert_eq!(found(another), None);
    }

    /// A catalog is read when it is asked, and again when it has changed.
    #[test]
    fn a_catalog_written_later_is_read() {
        let dir = folder("later", "", &["a.owl", "b.owl"]);
        let path = dir.join("catalog-v001.xml");
        std::fs::remove_file(&path).unwrap();
        let mut catalog = Catalog::at(&path);
        assert_eq!(catalog.find("http://x/a").unwrap(), None);
        for to in ["a.owl", "b.owl", "elsewhere.owl"] {
            std::fs::write(&path, format!("{HEAD}<uri name=\"http://x/a\" uri=\"{to}\"/></catalog>{}", " ".repeat(to.len()))).unwrap();
            assert_eq!(catalog.find("http://x/a").unwrap(), file(&dir, to));
        }
        catalog.state("http://x/a", Origin::Web("http://y/a".into()));
        assert_eq!(catalog.find("http://x/a").unwrap(), Some(Origin::Web("http://y/a".into())));
    }

    /// The text of a catalog says the same in another folder.
    #[test]
    fn a_catalog_written_elsewhere_says_the_same() {
        let dir = folder(
            "text",
            "<uri name=\"http://x/a?b=1&amp;c=2\" uri=\"a%25b.owl\"/><uri name=\"http://x/w\" uri=\"http://y/w%20x.owl\"/>\
             <rewriteURI uriStartString=\"http://r/\" rewritePrefix=\"sub/\"/>",
            &["a%b.owl", "sub/s.owl"],
        );
        let mut catalog = Catalog::at(&dir.join("catalog-v001.xml"));
        catalog.state("http://x/new", Origin::File(dir.join("new.owl")));
        let there = folder("text-elsewhere", "", &[]).join("catalog.xml");
        std::fs::write(&there, catalog.text().unwrap()).unwrap();
        let written = Catalog::read(&there).unwrap();
        for iri in ["http://x/a?b=1&c=2", "http://x/w", "http://r/s.owl", "http://x/new"] {
            let origin = catalog.find(iri).unwrap();
            assert!(origin.is_some(), "{iri}");
            assert_eq!(written.find(iri).unwrap(), origin, "{iri}");
        }
    }
}
