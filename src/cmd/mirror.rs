//! `mirror` — write an ontology and everything it imports, directly or not, into
//! a directory, with an XML catalog that names each copy, so a later run reads
//! them from there.
//!
//! Each import is read where the command's catalog finds it. A copy is in the
//! syntax its document was read in, at the path its ontology IRI gives:
//! `http://purl.obolibrary.org/obo/ro.owl` is `purl.obolibrary.org/obo/ro.owl`
//! under the directory.

use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;

use crate::cmd::merge::Input;
use crate::io::catalog::Catalog;
use crate::io::imports::Origin;
use crate::model::{ImportsClosure, Model};

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// Directory to write the ontology and its imports into.
    #[arg(short, long, default_value = ".")]
    pub directory: PathBuf,
    /// Catalog to write (`catalog-v001.xml` in the directory if it is not given).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let given_iri = if piped.is_none() { args.common.input_iri.first().cloned() } else { None };
    let mut read = crate::cmd::take_or_load_documents(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut read.doc)?;
    stand_among_their_imports(&mut read);

    // Where the command read the ontology an IRI names, which it asked its catalog.
    let found = match (&given_iri, &args.common.catalog) {
        (Some(iri), Some(catalog)) => Some(crate::cmd::command_import_rule(&Catalog::read(catalog)?)(iri)?),
        (iri, _) => iri.as_deref().map(Origin::of_iri),
    };
    // The IRIs a copy is found by, each once, with its path under the directory: the one
    // it was asked for by, the ontology's own, and the address it was fetched from.
    let mut catalog: Vec<(String, String)> = Vec::new();
    let mut documents = vec![(given_iri, found.as_ref(), &read.doc)];
    documents.extend(read.imports.iter().map(|import| (Some(import.source.iri.clone()), Some(&import.source.origin), &import.doc)));
    documents.sort_by_cached_key(|(_, _, doc)| crate::cmd::annotate::ontology_iris(doc));
    for (asked_for, origin, doc) in documents {
        let named = crate::cmd::annotate::ontology_iris(doc).0;
        // An ontology without an IRI is named by the one it was read by, and one
        // read by none is a copy no catalog can name.
        let path = match named.as_deref().or(asked_for.as_deref()) {
            Some(iri) => mirror_path(iri)?,
            None => args
                .input
                .as_deref()
                .and_then(Path::file_name)
                .map_or_else(|| "ontology.owl".to_string(), |name| name.to_string_lossy().into_owned()),
        };
        let file = args.directory.join(path.trim_end_matches('/'));
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let mut copy = doc.clone();
        copy.default_namespace = own_default_namespace(doc);
        crate::io::save_as(&mut copy, &file, doc.syntax.unwrap_or(crate::io::Format::RdfXml))?;
        let address = match origin {
            Some(Origin::Web(address)) => Some(address.clone()),
            _ => None,
        };
        for iri in named.into_iter().chain(asked_for).chain(address) {
            if !catalog.iter().any(|(known, _)| *known == iri) {
                catalog.push((iri, path.clone()));
            }
        }
    }

    let output = args.output.clone().unwrap_or_else(|| args.directory.join("catalog-v001.xml"));
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(&output, catalog_text(&catalog)).with_context(|| format!("writing {}", output.display()))?;
    status!("mirror: {} ontologies mirrored, catalog at {}", 1 + read.imports.len(), output.display());
    Ok(Some(read.doc))
}

/// Give each document what its writer needs of the others: the entities of the
/// ontologies it imports, and every document opened with it for the labels.
fn stand_among_their_imports(read: &mut Input) {
    let mut opened = vec![crate::cmd::banner_doc_of(&read.doc, false)];
    opened.extend(read.imports.iter().map(|import| crate::cmd::banner_doc_of_import(&import.doc, &import.source.iri)));
    let closure_of = |members: &mut dyn Iterator<Item = usize>| {
        let mut members = members.peekable();
        members.peek()?;
        let mut closure = ImportsClosure::default();
        for i in members {
            closure.add(read.imports[i].source.clone(), &read.imports[i].doc);
        }
        Some(closure)
    };
    let mut closures = vec![closure_of(&mut (0..read.imports.len()))];
    closures.extend(read.imports.iter().map(|import| closure_of(&mut import.nested.iter().copied())));
    let docs = std::iter::once(&mut read.doc).chain(read.imports.iter_mut().map(|import| &mut import.doc));
    for (i, (doc, closure)) in docs.zip(closures).enumerate() {
        doc.imports_closure = closure;
        doc.banner_docs = opened.clone();
        doc.banner_docs[i].root = true;
    }
}

/// The default namespace a document declares, which its copy keeps.
fn own_default_namespace(doc: &Model) -> Option<String> {
    let bound = || doc.prefixes.mappings().find(|(name, _)| name.is_empty()).map(|(_, ns)| ns.clone());
    doc.declared_default.clone().or_else(bound)
}

/// The path under the directory of the ontology `iri` names: the IRI without its
/// `http://` or `https://`, `:` and `\` as `_`.
fn mirror_path(iri: &str) -> Result<String> {
    let path = iri.replacen("http://", "", 1).replacen("https://", "", 1).replace([':', '\\'], "_");
    if Path::new(&path).components().any(|part| !matches!(part, Component::Normal(_) | Component::CurDir)) {
        bail!("mirror: the ontology <{iri}> has no place under the directory: its IRI gives the path {path}");
    }
    Ok(path)
}

/// The catalog naming each IRI's copy. The entries are in the order of a
/// `java.util.HashMap` keyed on the IRIs.
fn catalog_text(entries: &[(String, String)]) -> String {
    let mut text = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n",
    );
    let hashes: Vec<i32> = entries.iter().map(|(iri, _)| crate::owlapi_hash::iri_hash(iri)).collect();
    for i in crate::owlapi_hash::hashset_order(&hashes) {
        let (iri, path) = &entries[i];
        text.push_str(&format!(
            "\n  <!-- generated mapping -->\n  <uri name=\"{}\" uri=\"{}\"/>\n",
            xml_escape(iri),
            xml_escape(path)
        ));
    }
    text.push_str("</catalog>\n\n");
    text
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}
