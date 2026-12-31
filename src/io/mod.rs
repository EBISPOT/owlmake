//! Multi-format ontology serialization: load and save across every syntax an
//! ontology build exchanges.
//!
//! Reading: horned-owl parses RDF/XML, OWL/XML and OWL Functional Syntax;
//! oxigraph parses Turtle and N-Triples; OBO format, OBO Graphs JSON and
//! Manchester are owlmake's own parsers.
//!
//! Writing: horned-owl emits OWL/XML and Functional Syntax, oxigraph the RDF
//! syntaxes, and owlmake's own writers cover OBO format, OBO Graphs JSON,
//! Manchester and RDF/XML. RDF/XML has two writers — every file goes through
//! `owlrdf.rs`, and horned-owl's serves only the internal buffers owlmake parses
//! straight back itself (see [`RdfXmlWriter`]).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{bail, Context, Result};
use horned_owl::curie::PrefixMapping;

use horned_owl::io::ParserConfiguration;

use crate::emulation::Behaviour;
use crate::identity::Stated;
use crate::model::{CmOnto, Model, Onto};
pub use limits::Limits;
#[cfg(not(target_arch = "wasm32"))]
use limits::Failed;
use spool::Store;

/// The two global switches that change what a run PRODUCES, held for the run
/// rather than passed to every one of the ~40 `load`/`save_as` call sites.
///
/// There are exactly two writers, both of which say where the value came from,
/// and no reader outside this module:
///
///   * [`set_run_options`] from `crate::build::set_robot_behaviours`, out of the PLAN
///     (`Plan::strict` / `Plan::xml_entities`) — the build path;
///   * [`latch_run_options`] from `crate::cmd::CommonArgs::activate`, out of the
///     flag a command is given. A chain of commands starts each from the
///     defaults, so a flag holds for the command it is given to.
///
/// `om make` refuses both flags outright, so the two writers can never contend.
///
/// A per-call parameter would be the obvious alternative and is deliberately not
/// used: one plan carries one value, and one command carries one value, so
/// threading it through every loader would add a parameter that is never allowed
/// to differ between two calls of one command, while `io::load(path)` keeping its
/// signature would silently DROP `Plan::strict` at any site that had not been
/// converted.
#[derive(Clone, Copy, Debug, Default)]
pub struct RunOptions {
    /// `--strict`: reject structurally-broken RDF instead of repairing it. Off by
    /// default — owlmake parses laxly so import-sourced, locally-undeclared object
    /// properties survive a round-trip (see `load_from_raw`).
    pub strict: bool,
    /// `-x`/`--xml-entities`: emit `&prefix;` entity references for namespaces in
    /// RDF/XML output.
    pub xml_entities: bool,
}

static STRICT: AtomicBool = AtomicBool::new(false);
static XML_ENTITIES: AtomicBool = AtomicBool::new(false);

/// Set this run's options from the plan. The build path's single writer.
pub fn set_run_options(o: RunOptions) {
    STRICT.store(o.strict, Ordering::Relaxed);
    XML_ENTITIES.store(o.xml_entities, Ordering::Relaxed);
}

/// Latch a flag a command is given. LATCH, not assign: a build runs commands of
/// its own that are given none, and what its plan says holds for them.
pub fn latch_run_options(o: RunOptions) {
    if o.strict {
        STRICT.store(true, Ordering::Relaxed);
    }
    if o.xml_entities {
        XML_ENTITIES.store(true, Ordering::Relaxed);
    }
}

/// This run's options, as the loaders and writers read them.
pub fn run_options() -> RunOptions {
    RunOptions {
        strict: STRICT.load(Ordering::Relaxed),
        xml_entities: XML_ENTITIES.load(Ordering::Relaxed),
    }
}

pub mod entities;
pub(crate) mod lexical_literals;
pub mod manchester;
pub mod manchester_parse;
pub mod manchester_write;
pub mod genid;
pub(crate) mod ftp;
pub(crate) mod net;
pub(crate) mod catalog;
pub mod imports;
pub(crate) mod limits;
pub(crate) mod spool;
pub(crate) mod property_kinds;
pub mod natural_order;
pub(crate) mod text;
pub mod obo;
pub mod obograph;
pub mod ofncache;
pub mod frame_twins;
pub mod frame_literals;
pub(crate) mod lone_members;
pub mod owlfunc;
pub mod owlapi_ttl;
pub mod owlrdf;
pub mod owx;
mod prefix_names;
mod rdf_frames;
pub mod rdf_graph;
pub(crate) mod graph_ttl;
pub(crate) mod rdfxml;
mod ofn_read;
mod xml_characters;
mod xml_entities;
pub(crate) mod shared_key;
pub mod turtle;
pub(crate) mod graph_jsonld;
pub(crate) mod graph_rdfxml;
mod headings;
mod addresses;
pub mod stated_order;
mod stated_twice;
pub mod jena_ttl;

/// A serialization format for OWL ontologies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// RDF/XML — the OBO default exchange syntax (`.owl`, `.rdf`).
    RdfXml,
    /// OWL/XML (`.owx`).
    OwlXml,
    /// OWL 2 Functional Syntax (`.ofn`, `.ofn`).
    Functional,
    /// OBO 1.4 flat-file format (`.obo`).
    Obo,
    /// OBO Graphs JSON (`.json`).
    OboGraph,
    /// OWL 2 Manchester Syntax (`.omn`).
    Manchester,
    /// Turtle (`.ttl`).
    Turtle,
    /// N-Triples (`.nt`) — MONDO mirrors `hgnc_gene.nt` / `ncbi_gene.nt` and feeds
    /// them straight into a merge.
    NTriples,
}

impl std::str::FromStr for Format {
    type Err = anyhow::Error;
    /// Parse a format name (`"ofn"`, `"owl"`, `"obo"`, `"ttl"`, …); see
    /// [`Format::from_name`].
    fn from_str(s: &str) -> Result<Format> {
        Format::from_name(s)
    }
}

impl std::fmt::Display for Format {
    /// The canonical format name (round-trips through [`Format::from_name`]).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Format::RdfXml => "owl",
            Format::OwlXml => "owx",
            Format::Functional => "ofn",
            Format::Obo => "obo",
            Format::OboGraph => "json",
            Format::Manchester => "omn",
            Format::Turtle => "ttl",
            Format::NTriples => "nt",
        })
    }
}

impl Format {
    /// The format a command's `--format` names, in any case.
    pub fn from_option(name: &str) -> Result<Format> {
        const NAMES: [&str; 8] = ["obo", "owl", "ttl", "owx", "omn", "ofn", "json", "nt"];
        let name = name.trim().to_ascii_lowercase();
        if !NAMES.contains(&name.as_str()) {
            bail!("INVALID FORMAT ERROR unknown format: {name}: a format is one of {}", NAMES.join(", "));
        }
        Format::from_name(&name)
    }

    /// The format a command writes the file `path` in, by its extension (after
    /// stripping any `.gz`), which is one `--format` could name.
    pub fn of_output(path: &Path) -> Result<Format> {
        Format::from_option(&extension_inside_gz(path))
            .with_context(|| format!("cannot infer ontology format from path: {}", path.display()))
    }

    /// The format of this name or file extension, by any of the names it goes by.
    pub fn from_name(name: &str) -> Result<Format> {
        Ok(match name.to_ascii_lowercase().as_str() {
            "owl" | "rdf" | "rdfxml" | "rdf/xml" => Format::RdfXml,
            "owx" | "owlxml" | "owl/xml" => Format::OwlXml,
            "ofn" | "fss" | "functional" => Format::Functional,
            "obo" => Format::Obo,
            "json" | "obograph" | "obojson" => Format::OboGraph,
            "omn" | "manchester" => Format::Manchester,
            "nt" | "ntriples" | "n-triples" => Format::NTriples,
            "ttl" | "turtle" => Format::Turtle,
            other => bail!("unknown format: {other}"),
        })
    }

    /// Infer the format from a file extension (after stripping any `.gz`).
    pub fn from_path(path: &Path) -> Result<Format> {
        Format::from_name(&extension_inside_gz(path))
            .with_context(|| format!("cannot infer ontology format from path: {}", path.display()))
    }
}

/// The extension of `path`, after stripping any `.gz`.
fn extension_inside_gz(path: &Path) -> String {
    let s = path.to_string_lossy();
    let s = s.strip_suffix(".gz").unwrap_or(&s);
    Path::new(s).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()
}

/// Whether `path` names the null sink — a caller asking for the output to be
/// thrown away. `om reason -i x.owl -r elk -o /dev/null` is a *check*: the run is
/// wanted for its verdict, the document is not. There is nothing to infer a
/// format from and nothing to serialize, so a discard path skips the write
/// entirely rather than failing on the extension it does not have.
pub fn is_discard_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    // Only the platform's own null device counts: `nul` is a device name on
    // Windows and an ordinary file name everywhere else, and a repo that names a
    // target `nul` must still get its bytes.
    #[cfg(windows)]
    {
        s.eq_ignore_ascii_case("nul") || s.eq_ignore_ascii_case(r"\\.\nul")
    }
    #[cfg(not(windows))]
    {
        s == "/dev/null"
    }
}

/// Load an ontology from `path`. The format is inferred from the extension, but
/// the `.owl`/`.rdf` extensions are ambiguous — such a file may hold RDF/XML *or*
/// Functional Syntax — so the file's leading bytes are sniffed to pick the right
/// parser.
/// Whether `path` names a gzipped file (`x.owl.gz`, `x.ofn.gz`, …). The format
/// is taken from the extension inside the `.gz`, as [`Format::from_path`] does.
pub fn is_gzipped_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("gz"))
}

/// Read an ontology file, transparently gunzipping a `.gz` one (or any file that
/// starts with the gzip magic, whatever it is called). GitHub refuses files over
/// 100 MB, so a large import module is committed gzipped: EFO's untrimmed OBA
/// module is 106 MB as RDF/XML and 2 MB gzipped, and the OWL API (Protégé,
/// ROBOT) resolves a catalog entry to a `.gz` module transparently.
pub(crate) fn read_ontology_bytes(path: &Path) -> Result<Vec<u8>> {
    let raw = std::fs::read(path).with_context(|| format!("opening {}", path.display()))?;
    if !(is_gzipped_path(path) || raw.starts_with(&[0x1f, 0x8b])) {
        return Ok(raw);
    }
    use std::io::Read;
    let mut out = Vec::with_capacity(raw.len() * 8);
    flate2::read::GzDecoder::new(&raw[..])
        .read_to_end(&mut out)
        .with_context(|| format!("gunzipping {}", path.display()))?;
    Ok(out)
}

pub fn load(path: &Path) -> Result<Model> {
    let open = imports::alone(path);
    let mut model = report_unread(read_document(path, None)?)?;
    open.settle(&mut model);
    Ok(model)
}

thread_local! {
    /// The statements the document just read left unread.
    static UNREAD: std::cell::RefCell<Vec<rdfxml::Unread>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Say which statements of the RDF document `model` was read from state nothing
/// an ontology holds — an `owl:Annotation` block about nothing, a restriction
/// nothing uses — with a hint where they are a mistake with a known remedy. They
/// are an error under `--strict`. An import's are not reported: the document that
/// imports it is the one that was asked for.
fn report_unread(model: Model) -> Result<Model> {
    let unread = UNREAD.with(|u| std::mem::take(&mut *u.borrow_mut()));
    if unread.is_empty() {
        return Ok(model);
    }
    let named = |node: &str| if node.starts_with("_:") { node.to_string() } else { format!("<{node}>") };
    let mut lines = String::new();
    for u in &unread {
        let object = if u.literal { u.object.clone() } else { named(&u.object) };
        lines += &format!("\n - {} {} {object}.", named(&u.subject), named(&u.predicate));
    }
    if unread.iter().any(|u| !u.literal && u.object == "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement") {
        lines += "\n\nHint: you may be using RDF reification - try replacing 'rdf:Statement' with 'owl:Axiom'";
    }
    let vocabulary = [
        "http://www.w3.org/2002/07/owl#",
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "http://www.w3.org/2000/01/rdf-schema#",
    ];
    let mut undeclared: Vec<&str> = Vec::new();
    for u in unread.iter().filter(|u| !vocabulary.iter().any(|ns| u.predicate.starts_with(ns))) {
        if !undeclared.contains(&u.predicate.as_str()) {
            undeclared.push(&u.predicate);
        }
    }
    if !undeclared.is_empty() {
        let declared: std::collections::HashSet<&str> = model
            .ont
            .iter()
            .filter_map(|ac| entities::declaration(&ac.component).map(|(_, iri)| iri))
            .collect();
        undeclared.retain(|p| !declared.contains(p));
    }
    if !undeclared.is_empty() {
        let hashes: Vec<i32> = undeclared.iter().map(|p| crate::owlapi_hash::iri_hash(p)).collect();
        lines += "\n\nHint: you have undeclared predicates - try adding 'rdf:type' declarations to the following:";
        for at in crate::owlapi_hash::hashset_order(&hashes) {
            lines += &format!("\n - {}", undeclared[at]);
        }
    }
    let count = unread.len();
    if run_options().strict {
        bail!("UNPARSED TRIPLES ERROR input ontology contains {count} triple(s) that could not be parsed:{lines}\n");
    }
    crate::cmd::reason::log_error(
        "org.obolibrary.robot.IOHelper",
        &format!("Input ontology contains {count} triple(s) that could not be parsed:{lines}\n"),
    );
    Ok(model)
}

/// Read the document at `path` in `format`, or in the format its name and
/// bytes settle, as the document being read ([`in_path`]).
fn read_document(path: &Path, format: Option<Format>) -> Result<Model> {
    let bytes = read_ontology_bytes(path)?;
    let fmt = match format {
        Some(fmt) => fmt,
        None => document_format(path, &bytes)?,
    };
    read_bytes(path, bytes, fmt)
}

/// Parse `bytes`, the document at `path`, as the document being read.
fn read_bytes(path: &Path, bytes: Vec<u8>, fmt: Format) -> Result<Model> {
    as_document(Some(path.to_path_buf()), None, || {
        parse_bytes(bytes, fmt, &display_name(path)).with_context(|| format!("parsing {}", path.display()))
    })
}

/// Read the document at `path` as an import of a document read before it:
/// under the numbers set aside for it where its importer named it
/// ([`imports`]), with the run's count left where it stands. An import nothing
/// was set aside for is numbered from the count, as any document is.
pub(crate) fn load_import(path: &Path) -> Result<Model> {
    read_import(&imports::Origin::File(path.to_path_buf()))
}

/// Read the import of `origin`, as [`load_import`] does one in a file.
fn read_import(origin: &imports::Origin) -> Result<Model> {
    let resume = anon_counter();
    if let Some(mut block) = imports::set_aside_for(origin) {
        if let Some(mut held) = block.read.take() {
            set_anon_counter(resume.max(block.first + block.count));
            property_kinds::correct(&mut held.document, &block.declared);
            return Ok(held.document);
        }
        set_anon_counter(block.first);
        let read = {
            let open = imports::under(origin, &block);
            read_origin(origin).map(|mut model| {
                open.settle(&mut model);
                property_kinds::correct(&mut model, &block.declared);
                model
            })
        };
        let taken = anon_counter().saturating_sub(block.first);
        set_anon_counter(resume.max(block.first + block.count));
        // A file that changed since its numbers were set aside may not fit
        // them, and is read again with numbers of its own.
        if read.is_err() || taken == block.count {
            return read;
        }
        set_anon_counter(resume.max(block.first + block.count.max(taken)));
    }
    let open = imports::following(origin);
    let mut model = read_origin(origin)?;
    open.settle(&mut model);
    Ok(model)
}

/// The document of `origin`, as the one being read.
fn read_origin(origin: &imports::Origin) -> Result<Model> {
    // What an import leaves unread is not said of the document that names it.
    let unread = UNREAD.take();
    let read = match origin {
        imports::Origin::File(path) => read_document(path, None),
        imports::Origin::Web(iri) => fetch_document(iri, None),
    };
    UNREAD.set(unread);
    read
}

/// An imported document as [`number_import`] reads it.
pub(crate) struct Numbered {
    /// How many numbers it takes, those of what it imports with its own.
    count: u64,
    /// What each import it names did.
    imports: Vec<imports::Named>,
    /// What the ontology itself takes each IRI for.
    own: std::sync::Arc<imports::Kinds>,
    /// The document, as [`load_import`] would read it from the same number;
    /// none where nothing had to be read.
    read: Option<imports::Held>,
}

/// Read the document of `origin`, which another imports, numbering its nodes from
/// `first`. The run's own count stays where it is. None for a document that
/// cannot be read.
///
/// What a file that names no import takes, and what it takes an IRI for, are the
/// same wherever it is read from, so the file is read for them once for as long
/// as it is as it was.
fn number_import(origin: &imports::Origin, first: u64) -> Option<Numbered> {
    use std::sync::{Arc, LazyLock, Mutex};
    type Seen = std::collections::HashMap<(imports::Origin, imports::Stamp), (u64, Arc<imports::Kinds>)>;
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Default::default);
    let stamp = origin.stamp();
    let file = stamp.and_then(|stamp| Some((origin.settled()?, stamp)));
    if let Some((count, own)) = file.as_ref().and_then(|file| SEEN.lock().unwrap().get(file).cloned()) {
        return Some(Numbered { count, imports: Vec::new(), own, read: None });
    }
    let open = imports::numbering(origin);
    let (resume, unlabelled, made) = (anon_counter(), unlabelled_nodes(), made_entities());
    set_anon_counter(first);
    let read = read_origin(origin);
    let next = anon_counter();
    set_anon_counter(resume);
    set_unlabelled_nodes(unlabelled);
    let mut read = read.ok()?;
    open.settle(&mut read);
    let imports = open.imports();
    let count = next.checked_sub(first)?;
    let own = Arc::new(imports::Kinds::of(&read));
    // A document the reader made an entity for is not the same each time: the
    // entity has the run's next number.
    if let Some(file) = file.filter(|_| imports.is_empty() && made_entities() == made) {
        SEEN.lock().unwrap().insert(file, (count, own.clone()));
    }
    Some(Numbered { count, imports, own, read: Some(imports::Held { document: read, stamp }) })
}

/// The format [`load`] reads the document at `path` in.
pub(crate) fn format_of(path: &Path) -> Result<Format> {
    document_format(path, &read_ontology_bytes(path)?)
}

/// The format of a document read from `path` as `bytes`: its extension's,
/// unless its leading bytes settle another, or theirs when the extension names
/// none.
///
/// A file with nothing in it is a Turtle document whatever its name, and holds an
/// ontology with no IRI and no axiom: a CONSTRUCT that found nothing (MONDO's
/// `tmp/excluded-subsumption-is-inferred-tags.ttl`), or a stamp among the files a
/// `merge` takes (UBERON's `tmp/bridges`). Only a JSON document has to hold
/// something.
pub(crate) fn document_format(path: &Path, bytes: &[u8]) -> Result<Format> {
    let named = Format::from_path(path);
    if bytes.iter().all(u8::is_ascii_whitespace) && !matches!(named, Ok(Format::OboGraph)) {
        return Ok(Format::Turtle);
    }
    match named {
        Ok(f) => Ok(disambiguate(f, bytes)),
        Err(_) => sniff(bytes).with_context(|| format!("cannot determine ontology format of {}", path.display())),
    }
}

/// The IRIs the import statements of the document at `path` name, in document order,
/// as its reader takes them: what a comment or a quoted text holds names none. The
/// document is read for these alone, so no node of it takes a number.
pub(crate) fn imports_named_in(path: &Path) -> Result<Vec<String>> {
    let bytes = read_ontology_bytes(path)?;
    let format = document_format(path, &bytes)?;
    let text = || String::from_utf8_lossy(&bytes);
    let named = as_document(Some(path.to_path_buf()), None, || match format {
        Format::RdfXml => rdfxml::imports(&bytes, document_iri()),
        Format::Turtle | Format::NTriples => turtle::imports(&text(), document_iri().as_deref()),
        Format::OwlXml => owx::imports(&text()),
        Format::Functional => Ok(functional_imports(&text())),
        Format::Manchester => Ok(manchester::imports_named_in(&text())),
        Format::Obo => Ok(obo::imports(&text())),
        Format::OboGraph => Ok(Vec::new()),
    });
    named.with_context(|| format!("reading {} for its imports", path.display()))
}

/// A short label for a path used in progress lines — the file name alone (the
/// directory is usually noise on a one-line bar), falling back to the full path.
fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Parse already-read bytes. For large inputs, runs a background heartbeat that
/// reports progress through BOTH the byte-read and the subsequent (byte-silent)
/// triple→axiom mapping phase of RDF parsing — the mapping is where a big file
/// spends most of its time, and a plain byte bar would sit at 100% during it.
fn parse_bytes(bytes: Vec<u8>, fmt: Format, name: &str) -> Result<Model> {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Arc;
    let total = bytes.len() as u64;
    if total <= 20_000_000 || !crate::progress::enabled() {
        return load_bytes(bytes, fmt);
    }
    let name = name.to_string();
    let count = Arc::new(AtomicU64::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let hb = {
        let (count, done) = (count.clone(), done.clone());
        std::thread::spawn(move || {
            let mut bar = crate::progress::Progress::new(format!("parse {name}"), total);
            let start = crate::time::Instant::now();
            while !done.load(Ordering::Relaxed) {
                let c = count.load(Ordering::Relaxed);
                if c < total {
                    bar.set(c); // byte-read bar
                } else {
                    // Bytes consumed; horned-owl is now mapping triples → axioms.
                    bar.line(&format!(
                        "parse {name}: {:.0} MB read, mapping triples → axioms…  {:.0}s",
                        total as f64 / 1.0e6,
                        start.elapsed().as_secs_f64(),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            bar.finish_line(&format!(
                "parse {name}: {:.0} MB, done in {:.0}s",
                total as f64 / 1.0e6,
                start.elapsed().as_secs_f64()
            ));
        })
    };
    let result = if matches!(fmt, Format::RdfXml | Format::Functional) {
        // Taken whole, not read through.
        count.store(total, Ordering::Relaxed);
        load_bytes(bytes, fmt)
    } else {
        let reader = crate::progress::CountReader::new(std::io::Cursor::new(bytes), count);
        load_from(std::io::BufReader::new(reader), fmt)
    };
    done.store(true, Ordering::Relaxed);
    let _ = hb.join();
    result
}

/// The format a file's bytes are read as: what the content says where that is
/// unambiguous, and what the extension says where it is not.
///
/// A build writes files whose name and content disagree, because a recipe names
/// its output for the target it is on the way to rather than for the syntax it
/// holds. ECTO's `tmp/ecto-main.obo` is `git show <the edit file> > $@` — an
/// `.obo` name over functional syntax — and reading it with the OBO parser lost
/// the whole root ontology, leaving the artefact with its import closure and none
/// of its own terms. The same rule covers `-o $@.owl && mv $@.owl $@`, where a
/// `.obo` target holds RDF/XML.
///
/// `sniff` answers only when the leading bytes settle it, so an extension is
/// overridden by evidence and never by a guess.
fn disambiguate(ext_fmt: Format, bytes: &[u8]) -> Format {
    sniff(bytes).unwrap_or(ext_fmt)
}

/// Load an ontology from `path`, optionally forcing the parser format
/// (`--input-format`) instead of inferring it from the extension/content.
pub fn load_with(path: &Path, format: Option<&str>) -> Result<Model> {
    match format {
        Some(name) => {
            let fmt = Format::from_name(name)?;
            let open = imports::alone(path);
            let mut model = report_unread(read_document(path, Some(fmt))?)?;
            open.settle(&mut model);
            Ok(model)
        }
        None => load(path),
    }
}

/// The path a `file:` IRI names — `file:///abs/path`, `file:/abs/path`,
/// `file://localhost/abs/path` or `file:rel/path`, percent-escapes decoded —
/// whether or not it exists. None for an IRI of any other scheme, or of
/// another host.
pub(crate) fn file_iri_path(iri: &str) -> Option<std::path::PathBuf> {
    let rest = iri.strip_prefix("file:")?;
    let path = match rest.strip_prefix("//") {
        Some(authority) => {
            let slash = authority.find('/')?;
            let host = &authority[..slash];
            if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
                return None;
            }
            &authority[slash..]
        }
        None => rest,
    };
    Some(std::path::PathBuf::from(crate::build::percent_decode(path)))
}

/// Whether `name` — a path or an IRI — ends in `.gz`, in any case.
fn ends_in_gz(name: &str) -> bool {
    name.len() >= 3 && name.as_bytes()[name.len() - 3..].eq_ignore_ascii_case(b".gz")
}

/// Load an ontology directly from an IRI (`--input-iri`), optionally forcing the
/// parser format. A `file:` IRI is read from the file it names; any other
/// document is fetched over HTTP(S).
///
/// An IRI ending `.gz` names a gzip file. It is fetched as sent — a
/// `Content-Encoding` on the answer is not undone, since a server that sends
/// the gzip file with `Content-Encoding: gzip` and one that sends it with none
/// send the same bytes — and gunzipped. Any other IRI is fetched as a document,
/// its content coding undone; when the address that answered, after redirects,
/// ends `.gz` (in any case), what the coding wrapped is a gzip file and is
/// gunzipped too. Only the name decides: an answer that is not gzip under a
/// `.gz` name is an error, and gzip bytes under any other name are not
/// gunzipped.
pub fn load_iri(iri: &str, format: Option<&str>) -> Result<Model> {
    if let Some(path) = file_iri_path(iri) {
        return load_with(&path, format).with_context(|| format!("loading {iri}"));
    }
    let open = imports::alone(Path::new(iri));
    let mut model = report_unread(fetch_document(iri, format)?)?;
    open.settle(&mut model);
    Ok(model)
}

/// Fetch and parse the ontology `iri` as an import of a document read before
/// it ([`load_import`]).
pub(crate) fn load_import_iri(iri: &str) -> Result<Model> {
    if let Some(path) = file_iri_path(iri) {
        return load_import(&path).with_context(|| format!("loading {iri}"));
    }
    read_import(&imports::Origin::Web(iri.to_string()))
}

/// What a request for an ontology document asks for: RDF/XML before anything else. A server
/// that has a vocabulary in several syntaxes chooses by it, and they need not say the same:
/// of <http://www.w3.org/2006/vcard/ns> the Turtle has statements that the RDF/XML has not.
const ONTOLOGY_TYPES: (&str, &str) =
    ("Accept", "application/rdf+xml, application/xml; q=0.7, text/xml; q=0.6, text/plain; q=0.1, */*; q=0.09");

/// The ontology document at `iri`, as the server sends it, with its content coding undone.
pub(crate) fn http_get_ontology(iri: &str) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    let transfer = Transfer::default();
    http_transfer("GET", iri, Coding::Decoded, &[ONTOLOGY_TYPES], None, Netrc::Never, transfer, &mut body).map(|_| body)
}

/// Fetch the document at `iri` and parse it.
fn fetch_document(iri: &str, format: Option<&str>) -> Result<Model> {
    let asks_for_gzip_file = iri.ends_with(".gz");
    let coding = if asks_for_gzip_file { Coding::AsSent } else { Coding::Decoded };
    let mut body = Vec::new();
    let answer = http_transfer("GET", iri, coding, &[ONTOLOGY_TYPES], None, Netrc::Never, Transfer::default(), &mut body)
        .with_context(|| format!("fetching {iri}"))?;
    let gzip_file = asks_for_gzip_file || ends_in_gz(&answer.url);
    let bytes = if gzip_file {
        use std::io::Read as _;
        let mut out = Vec::with_capacity(body.len() * 8);
        flate2::read::MultiGzDecoder::new(&body[..])
            .read_to_end(&mut out)
            .with_context(|| format!("gunzipping {iri}"))?;
        out
    } else {
        body
    };
    // The format is named by the extension inside a `.gz`, as a file's is.
    let named = if ends_in_gz(iri) { &iri[..iri.len() - 3] } else { iri };
    let fmt = match format {
        Some(name) => Format::from_name(name)?,
        None => Format::from_name(
            Path::new(named)
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .as_deref()
                .unwrap_or(""),
        )
        .ok()
        .map(|f| disambiguate(f, &bytes))
        .or_else(|| sniff(&bytes))
        .with_context(|| format!("cannot determine ontology format of {iri}"))?,
    };
    as_document(None, Some(iri.to_string()), || {
        load_bytes(bytes, fmt).with_context(|| format!("parsing {iri}"))
    })
}

/// What a fetch does with the content coding a server applies to its answer
/// (`Content-Encoding`).
///
/// A server may code an answer it was not asked to code: proconsortium.org
/// answers every request for `pro_reasoned.owl.gz` with the gzip file and
/// `Content-Encoding: x-gzip`, so the bytes on the wire are the gzip file while
/// the header calls them a coding of the RDF/XML inside it.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Coding {
    /// Ask for no coding, and keep the body as it arrives whatever its
    /// `Content-Encoding` says. A `curl` fetch to a file is this unless it asks
    /// for a compressed transfer: the file holds the server's bytes, so a `.gz`
    /// the server sends is a gzip file on disk.
    #[default]
    AsSent,
    /// Ask for the identity coding (`Accept-Encoding: identity`), and keep the
    /// body as it arrives, as [`Coding::AsSent`] does. A `wget` fetch is this
    /// unless it asks for compression.
    Identity,
    /// Ask for gzip, and undo a `gzip` (or `x-gzip`) coding of the body, giving
    /// the document the coding wraps. A document read as it is fetched is
    /// this, and so is `curl --compressed`.
    Decoded,
    /// Ask for gzip, and undo a `gzip` (or `x-gzip`) coding unless the answer is
    /// a gzip file in its own right: its media type is `gzip` or `x-gzip`, or
    /// the URL it came from, after redirects, names a `.gz` or `.tgz` file.
    /// `wget --compression=auto` and `--compression=gzip` are this.
    DecodedUnlessGzipFile,
}

/// When a fetch gives a server the login that the `~/.netrc` of whoever runs it has
/// for that server. A login the fetch's URL or its headers give comes before it.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Netrc {
    /// Never: an FTP server is given `anonymous`, and an HTTP server nothing.
    #[default]
    Never,
    /// With the request (`curl --netrc`).
    Sent,
    /// Once the server asks who it is, which an HTTP server does by the answer 401
    /// and an FTP server always (`wget`). An HTTP server is given the login of an
    /// entry of its own with a password in it, and a URL that names a user and no
    /// password the password of that user.
    WhenAsked,
}

impl Netrc {
    pub(crate) fn is_never(&self) -> bool {
        *self == Netrc::Never
    }
}

/// Whether an answer is a gzip file in its own right rather than a document in
/// a gzip coding: its media type is `gzip` or `x-gzip`, or the URL it came
/// from, after redirects, names a `.gz` or `.tgz` file. A
/// [`Coding::DecodedUnlessGzipFile`] fetch keeps such an answer as sent.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn is_gzip_file(content_type: Option<&str>, final_url: &str) -> bool {
    let gzip_media_type = content_type.is_some_and(|t| {
        let media = t.split(';').next().unwrap_or("").trim();
        media.split_once('/').is_some_and(|(_, sub)| {
            let sub = match sub.get(..2) {
                Some(p) if p.eq_ignore_ascii_case("x-") => &sub[2..],
                _ => sub,
            };
            sub.eq_ignore_ascii_case("gzip")
        })
    });
    let path = final_url.split(['?', '#']).next().unwrap_or(final_url);
    let file = path.rsplit('/').next().unwrap_or(path);
    let gzip_name = file.rfind('.').is_some_and(|i| {
        let ext = &file[i..];
        ext.eq_ignore_ascii_case(".gz") || ext.eq_ignore_ascii_case(".tgz")
    });
    gzip_media_type || gzip_name
}

/// Fetch a URL's bytes over HTTP(S), following redirects.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn http_get(url: &str, coding: Coding) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    http_get_into(url, coding, &mut body).map(|()| body)
}

/// [`http_get`], whose answer goes into `into`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn http_get_into(url: &str, coding: Coding, into: &mut dyn Store) -> Result<()> {
    http_transfer("GET", url, coding, &[], None, Netrc::Never, Transfer::default(), into).map(drop)
}

/// The `Accept-Encoding` header that `coding` sends.
#[cfg(not(target_arch = "wasm32"))]
fn accepted(coding: Coding) -> Option<(&'static str, &'static str)> {
    match coding {
        Coding::AsSent => None,
        Coding::Identity => Some(("Accept-Encoding", "identity")),
        Coding::Decoded | Coding::DecodedUnlessGzipFile => Some(("Accept-Encoding", "gzip")),
    }
}

/// The body of the answer to a `method` request of `url`, with its gzip coding
/// undone where `coding` says so.
#[cfg(not(target_arch = "wasm32"))]
fn read_body(resp: ureq::Response, coding: Coding, method: &str, url: &str) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    read_body_into(resp, coding, method, url, None, 0, &mut body).map(|()| body)
}

/// [`read_body`], read at `rate` bytes a second at the most and added to `into`, but for
/// its first `but` bytes. An answer that breaks off has what came of it there.
#[cfg(not(target_arch = "wasm32"))]
fn read_body_into(
    resp: ureq::Response,
    coding: Coding,
    method: &str,
    url: &str,
    rate: Option<u64>,
    but: u64,
    into: &mut dyn Store,
) -> Result<()> {
    let gzip_coded = resp.header("Content-Encoding").is_some_and(|c| {
        let c = c.trim();
        c.eq_ignore_ascii_case("gzip") || c.eq_ignore_ascii_case("x-gzip")
    });
    let gzipped = gzip_coded
        && match coding {
            Coding::AsSent | Coding::Identity => false,
            Coding::Decoded => true,
            Coding::DecodedUnlessGzipFile => !is_gzip_file(resp.header("Content-Type"), resp.get_url()),
        };
    let sent = limits::Paced::new(resp.into_reader(), rate);
    let (poured, doing) = match gzipped {
        true => (spool::pour(flate2::read::MultiGzDecoder::new(sent), but, into), "undoing the answer's gzip coding"),
        false => (spool::pour(sent, but, into), "reading the answer"),
    };
    match poured {
        Ok(_) => Ok(()),
        Err(spool::Stopped::Reading(e)) => Err(e).with_context(|| format!("HTTP {method} {url}: {doing}")),
        Err(spool::Stopped::Writing(e)) => Err(anyhow::anyhow!("HTTP {method} {url}: holding the answer: {e}")),
    }
}

/// What the answer to a fetch says of its body.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) struct Answer {
    /// The `Last-Modified` header, verbatim.
    pub(crate) last_modified: Option<String>,
    /// The address that answered: the one asked for, or the one its redirects
    /// led to.
    pub(crate) url: String,
}

/// How the server's answer is waited for, and what of it is asked for.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) struct Transfer {
    pub(crate) limits: Limits,
    /// The first bytes of the document, this many, are in hand: only what
    /// follows them is asked for and given, which may be nothing. An attempt
    /// that breaks off is gone on with by the next in the same way. `None` is
    /// the whole document, and each attempt starts over.
    pub(crate) held: Option<u64>,
}

/// Why the request that `e` ended came to nothing, where another may not.
#[cfg(not(target_arch = "wasm32"))]
fn why_failed(e: &ureq::Error) -> Failed {
    use std::error::Error as _;
    match e {
        ureq::Error::Status(..) => Failed::Busy,
        ureq::Error::Transport(t) if t.kind() == ureq::ErrorKind::Dns => Failed::Unreached,
        ureq::Error::Transport(t) => match t.source().and_then(|e| e.downcast_ref::<std::io::Error>()) {
            Some(e) => Failed::connecting(e.kind()),
            None => Failed::Lost,
        },
    }
}

/// Where in the answer `resp` to a request for what follows the first `from`
/// bytes of a document that starts; `None` where nothing follows them. A server
/// that sends parts of a document sends that one, and any other the whole.
#[cfg(not(target_arch = "wasm32"))]
fn start_of_rest(resp: &ureq::Response, from: u64) -> Result<Option<u64>> {
    if resp.status() == 206 {
        let range = resp.header("Content-Range").unwrap_or_default();
        let start = range.trim_start_matches("bytes").trim_start().split('-').next();
        if start.and_then(|start| start.parse().ok()) != Some(from) {
            anyhow::bail!("the server was asked for the bytes from {from} on and sent others (`{range}`)");
        }
        return Ok(Some(0));
    }
    let length: Option<u64> = resp.header("Content-Length").and_then(|length| length.trim().parse().ok());
    Ok(Some(from).filter(|_| length.is_none_or(|length| length > from)))
}

/// Send a `method` request of `url` with `headers` and a `form` body, which goes as
/// `application/x-www-form-urlencoded` unless they give its type, and put the answer's
/// body into `into`, its gzip coding undone where `coding` says so. `netrc` says when a
/// server is given the login `~/.netrc` has for it, and `transfer` how the answer is
/// waited for and what of it is wanted.
///
/// A downloaded file's MTIME is load-bearing in a timestamp-driven build: the
/// server's `Last-Modified` is stamped onto the file, so MONDO's
/// `tmp/mondo-lastbase.owl` lands with a date months in the past and
/// `reports/mondo_base_last_release-report.tsv` — committed, and newer — is left
/// alone. Stamping "now" instead would make every downstream report look stale and
/// rebuild it.
///
/// Retried, because every mirror fetch depends on it and the PURLs really do
/// flake: a bare `503` for `envo.owl` on one request is served fine by the next.
/// Only a transport error, an answer that breaks off, a 5xx, a 408 or a 429 is retried; a 404 is an
/// answer, and so is a URL no request can be made for, or a proxy that refuses the login it is given.
/// A POST is retried as a GET is.
///
/// A POST is answered with a 2xx or it fails: one redirected with its body
/// (307, 308) is not followed, and the redirect is not what was asked for.
/// Redirected by a 301, 302 or 303, it is followed with a GET of the new
/// address.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn http_transfer(
    method: &str,
    url: &str,
    coding: Coding,
    headers: &[(&str, &str)],
    form: Option<&[u8]>,
    netrc: Netrc,
    transfer: Transfer,
    into: &mut dyn Store,
) -> Result<Answer> {
    let form_type = form.map(|_| ("Content-Type", "application/x-www-form-urlencoded"));
    let sent: Vec<(&str, &str)> = accepted(coding).into_iter().chain(form_type).chain(headers.iter().copied()).collect();
    let before = into.held();
    let (began, mut tried) = (std::time::Instant::now(), 0);
    loop {
        tried += 1;
        let waits = transfer.limits.waits(began);
        let from = transfer.held.map_or(0, |held| held + into.held() - before);
        let range = format!("bytes={from}-");
        let rest = (from > 0).then_some(("Range", range.as_str()));
        let sent: Vec<(&str, &str)> = sent.iter().copied().chain(rest).collect();
        let answer = net::send(method, url, &sent, form, waits, netrc).with_context(|| format!("HTTP {method} {url}"))?;
        let (why, failed) = match answer {
            Ok(resp) if method != "GET" && !(200..300).contains(&resp.status()) => {
                return Err(anyhow::anyhow!("HTTP {method} {url}: status code {}", resp.status()));
            }
            Ok(resp) => {
                let last_modified = resp.header("Last-Modified").map(str::to_string);
                let answered = resp.get_url().to_string();
                let start = match rest {
                    Some(_) => start_of_rest(&resp, from).with_context(|| format!("HTTP {method} {url}"))?,
                    None => Some(0),
                };
                let mut outcome = Ok(());
                if let Some(start) = start {
                    outcome = read_body_into(resp, coding, method, url, transfer.limits.rate, start, into);
                    if transfer.held.is_none() && outcome.is_err() {
                        into.cut(before).with_context(|| format!("HTTP {method} {url}"))?;
                    }
                }
                let Err(e) = outcome else {
                    return Ok(Answer { last_modified, url: answered });
                };
                let broke_off = e.downcast_ref::<std::io::Error>().is_some_and(|e| {
                    !matches!(e.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::InvalidInput)
                });
                if !broke_off {
                    return Err(e);
                }
                (e, Failed::Lost)
            }
            // The document ends where the bytes in hand do, or before.
            Err(ureq::Error::Status(416, resp)) if rest.is_some() => {
                return Ok(Answer { last_modified: None, url: resp.get_url().to_string() });
            }
            Err(ureq::Error::Status(code, _)) if !matches!(code, 408 | 429 | 500..=599) => {
                return Err(anyhow::anyhow!("HTTP {method} {url}: status code {code}"));
            }
            Err(ureq::Error::Transport(t))
                if matches!(
                    t.kind(),
                    ureq::ErrorKind::InvalidUrl | ureq::ErrorKind::UnknownScheme | ureq::ErrorKind::ProxyUnauthorized
                ) =>
            {
                return Err(anyhow::Error::new(ureq::Error::Transport(t)).context(format!("HTTP {method} {url}")));
            }
            Err(e) => {
                let failed = why_failed(&e);
                (anyhow::Error::new(e).context(format!("HTTP {method} {url}")), failed)
            }
        };
        if !transfer.limits.again(tried, began, failed) {
            return Err(why);
        }
    }
}

/// What the answer to a [`http_get_unless_current`] says of the document in it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Current {
    /// The `ETag` header, verbatim.
    pub(crate) etag: Option<String>,
}

/// Put the document at `url` into `into`, with a coding the server gave it undone;
/// `None` where the server says it is the one the caller has, by the `ETag` and the
/// date the caller got it with.
///
/// Redirects are followed to 30 further addresses. An answer that says the
/// server is busy or failing (408, 429, 500, 502, 503, 504), and one that stops
/// coming, is asked for again up to `retries` times; nothing else is. Any
/// answer but the document (200) or its being unchanged (304) is a failure.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn http_get_unless_current(
    url: &str,
    etag: Option<&str>,
    since: Option<&str>,
    retries: u32,
    into: &mut dyn Store,
) -> Result<Option<Current>> {
    const BUSY: [u16; 6] = [408, 429, 500, 502, 503, 504];
    let sent: Vec<(&str, &str)> = accepted(Coding::Decoded)
        .into_iter()
        .chain(since.map(|date| ("If-Modified-Since", date)))
        .chain(etag.map(|tag| ("If-None-Match", tag)))
        .collect();
    let mut tried = 0;
    loop {
        let (why, again) = match net::send_through(31, "GET", url, &sent, None, Limits::default().waits(std::time::Instant::now()), Netrc::Never)? {
            Ok(resp) if resp.status() == 304 => return Ok(None),
            Ok(resp) if resp.status() == 200 => {
                let etag = resp.header("ETag").map(str::to_string);
                read_body_into(resp, Coding::Decoded, "GET", url, None, 0, into)?;
                return Ok(Some(Current { etag }));
            }
            Ok(resp) => (anyhow::anyhow!("HTTP status {}", resp.status()), false),
            Err(ureq::Error::Status(code, _)) => (anyhow::anyhow!("HTTP status {code}"), BUSY.contains(&code)),
            Err(ureq::Error::Transport(t)) => {
                let stalled = t.kind() == ureq::ErrorKind::Io;
                (anyhow::Error::new(ureq::Error::Transport(t)), stalled)
            }
        };
        if !again || tried >= retries {
            return Err(why);
        }
        tried += 1;
        status!("{url}: {why:#}, asking again ({tried}/{retries})");
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// [`http_get`], but a non-2xx RESPONSE BODY is returned instead of raised.
///
/// `requests.get(url).text` is the body whatever the status, and ODK's
/// `simple_pattern_tester.py` hands exactly that to its YAML parser without
/// looking at `status_code` — which is why its schema fetch, now a 404, yields
/// the mapping `{404: 'Not Found'}` rather than an error. A 5xx or a transport
/// failure is still retried, because those are the flakes the retry exists for.
/// The body is the text read, so a coded answer is decoded.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn http_get_body_any_status(url: &str) -> Result<Vec<u8>> {
    let sent: Vec<(&str, &str)> = accepted(Coding::Decoded).into_iter().collect();
    let mut last: Option<anyhow::Error> = None;
    for attempt in 0..5u32 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(1u64 << (attempt - 1)));
        }
        let waits = Limits::default().waits(std::time::Instant::now());
        let resp = match net::send("GET", url, &sent, None, waits, Netrc::Never).with_context(|| format!("HTTP GET {url}"))? {
            Ok(resp) => Some(resp),
            Err(ureq::Error::Status(code, resp)) if !(500..600).contains(&code) => Some(resp),
            Err(e) => {
                last = Some(anyhow::Error::new(e).context(format!("HTTP GET {url}")));
                None
            }
        };
        if let Some(resp) = resp {
            return read_body(resp, Coding::Decoded, "GET", url);
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("HTTP GET {url}: no attempt made")))
}

/// wasm has no network — see [`http_get`].
#[cfg(target_arch = "wasm32")]
pub(crate) fn http_get_body_any_status(url: &str) -> Result<Vec<u8>> {
    anyhow::bail!("fetching <{url}> over the network is not supported in the wasm build")
}

/// wasm has no network — see [`http_get`].
#[cfg(target_arch = "wasm32")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn http_transfer(
    _method: &str,
    url: &str,
    _coding: Coding,
    _headers: &[(&str, &str)],
    _form: Option<&[u8]>,
    _netrc: Netrc,
    _transfer: Transfer,
    _into: &mut dyn Store,
) -> Result<Answer> {
    anyhow::bail!("fetching <{url}> over the network is not supported in the wasm build")
}

/// wasm has no network — see [`http_get`].
#[cfg(target_arch = "wasm32")]
pub(crate) fn http_get_into(url: &str, _coding: Coding, _into: &mut dyn Store) -> Result<()> {
    anyhow::bail!("fetching <{url}> over the network is not supported in the wasm build")
}

/// wasm has no `std::net` / `ureq`; network loads (`--input-iri`, remote
/// `owl:imports`) are unavailable. Callers get a clear error rather than the
/// build failing to link a networking stack that can't exist on wasm.
#[cfg(target_arch = "wasm32")]
pub(crate) fn http_get(url: &str, _coding: Coding) -> Result<Vec<u8>> {
    anyhow::bail!("fetching <{url}> over the network is not supported in the wasm build")
}

/// POST a JSON body and return `(status_code, body_bytes)`. Unlike ureq's default,
/// a 4xx/5xx is returned (not raised) so callers can implement their own retry /
/// batch-splitting (used by `embeddings` for the OpenAI embeddings API). `bearer`,
/// when set, is sent as `Authorization: Bearer <token>`. Only transport failures
/// are `Err`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn http_post_json(url: &str, bearer: Option<&str>, body: &[u8]) -> Result<(u16, Vec<u8>)> {
    use std::io::Read as _;
    let bearer = bearer.map(|token| format!("Bearer {token}"));
    let headers: Vec<(&str, &str)> = std::iter::once(("Content-Type", "application/json"))
        .chain(bearer.as_deref().map(|given| ("Authorization", given)))
        .collect();
    let resp = match net::send("POST", url, &headers, Some(body), Limits::silent_for(None), Netrc::Never).with_context(|| format!("HTTP POST {url}"))? {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => {
            let mut buf = Vec::new();
            r.into_reader().read_to_end(&mut buf).ok();
            return Ok((code, buf));
        }
        Err(e) => return Err(anyhow::Error::new(e).context(format!("HTTP POST {url}"))),
    };
    let code = resp.status();
    let mut buf = Vec::new();
    resp.into_reader().read_to_end(&mut buf)?;
    Ok((code, buf))
}

/// Sniff a serialization format from the leading non-whitespace content.
fn sniff(bytes: &[u8]) -> Option<Format> {
    let head: String = bytes
        .iter()
        .take(4096)
        .map(|&b| b as char)
        .collect::<String>();
    let trimmed = skip_comment_lines(&head);
    // A leading `<` is usually XML, but Turtle/N-Triples subjects are also
    // angle-bracketed IRIs — `<http://identifiers.org/hgnc/915> <…> "B2MR" .` is
    // exactly what `query --format ttl` writes when the constructed graph declares
    // no prefixes, and MONDO's `mirror/hgnc.owl` (a `.owl` name holding Turtle) is
    // then re-read by the next step.
    if trimmed.starts_with('<') && leading_iri_term(trimmed) {
        return Some(Format::Turtle);
    }
    if trimmed.starts_with("_:") || trimmed.starts_with("[ ") {
        return Some(Format::Turtle);
    }
    if trimmed.starts_with("<?xml") || trimmed.starts_with("<rdf:") || trimmed.starts_with('<') {
        // An RDF/XML document may call `owl:Ontology` plain `Ontology` too, inside its root.
        return Some(if root_element(trimmed) == Some("Ontology") { Format::OwlXml } else { Format::RdfXml });
    }
    if trimmed.starts_with("Prefix(") || trimmed.starts_with("Ontology(") {
        return Some(Format::Functional);
    }
    // Manchester syntax opens with its prefix declarations or its ontology
    // frame, whatever the file is called.
    if trimmed.starts_with("Prefix:") || trimmed.starts_with("Ontology:") {
        return Some(Format::Manchester);
    }
    if trimmed.starts_with("format-version:")
        || trimmed.starts_with("[Term]")
        || trimmed.starts_with("[Typedef]")
        || trimmed.starts_with("ontology:")
    {
        return Some(Format::Obo);
    }
    if trimmed.starts_with('{') {
        return Some(Format::OboGraph);
    }
    if trimmed.starts_with("@prefix") || trimmed.starts_with("@base") || trimmed.starts_with("PREFIX") {
        return Some(Format::Turtle);
    }
    None
}

/// The name of the first element of the XML document `text` starts, past its declaration,
/// comments and document type.
fn root_element(text: &str) -> Option<&str> {
    let mut rest = text;
    loop {
        rest = &rest[rest.find('<')? + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = &comment[comment.find("-->")?..];
        } else if !rest.starts_with(['!', '?']) {
            return rest.split(|c: char| c.is_whitespace() || c == '>' || c == '/').next();
        }
    }
}

/// `text` from its first line that is neither blank nor a `#` comment, the
/// comment of Turtle, N-Triples, functional and Manchester syntax.
fn skip_comment_lines(text: &str) -> &str {
    let mut rest = text.trim_start();
    while rest.starts_with('#') {
        rest = rest.split_once('\n').map_or("", |(_, next)| next).trim_start();
    }
    rest
}

/// Does `trimmed` open with an RDF term (`<IRI>`) rather than an XML tag? An
/// XML start tag has a name first and any IRI only inside an attribute value,
/// so the giveaway is a scheme separator with no whitespace or `=` before the
/// closing `>`.
fn leading_iri_term(trimmed: &str) -> bool {
    match trimmed[1..].find('>') {
        Some(end) => {
            let inner = &trimmed[1..1 + end];
            inner.contains("://") && !inner.contains(char::is_whitespace) && !inner.contains('=')
        }
        None => false,
    }
}

/// Whether a namespace can stand behind an OBO `idspace:`. Those of OWL, RDF, RDFS,
/// XSD and XML cannot, though one that goes on from any of them can; nor can the OBO
/// PURL space, whose ids the OBO id rules already shorten, or any namespace in it or
/// around it.
pub(crate) fn idspace_namespace(ns: &str) -> bool {
    const OBO: &str = "http://purl.obolibrary.org/obo/";
    const VOCABULARIES: [&str; 5] = [
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "http://www.w3.org/2000/01/rdf-schema#",
        "http://www.w3.org/2001/XMLSchema#",
        "http://www.w3.org/2002/07/owl#",
        "http://www.w3.org/XML/1998/namespace",
    ];
    !(ns.starts_with(OBO) || OBO.starts_with(ns) || VOCABULARIES.contains(&ns))
}

/// The `idspace:` declarations an OBO rendering of `model` carries: the prefixes
/// the source document bound, less the namespaces no idspace may name. An
/// RDF/XML source binds them as `xmlns:` attributes, which `idspaces` holds
/// already; a functional-syntax source binds them with its `Prefix(…)` lines,
/// which reach here as `rdf_prefixes`.
pub(crate) fn declared_idspaces(model: &Model) -> Vec<(String, String)> {
    if !model.idspaces.is_empty() {
        return model.idspaces.clone();
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for (prefix, ns) in &model.rdf_prefixes {
        if prefix.is_empty() || !idspace_namespace(ns) || out.iter().any(|(p, _)| p == prefix) {
            continue;
        }
        out.push((prefix.clone(), ns.clone()));
    }
    out
}

/// The format prefixes an RDF/XML document declares: the entities of its
/// internal subset and the namespace declarations of all its elements, in
/// document order, a later binding of a name replacing an earlier one where
/// the name was first bound. The default namespace binds no prefix.
fn rdfxml_prefixes(declared: &[(String, String)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (prefix, ns) in declared {
        if prefix.is_empty() {
            continue;
        }
        match out.iter_mut().find(|(p, _)| p == prefix) {
            Some(bound) => bound.1 = ns.clone(),
            None => out.push((prefix.clone(), ns.clone())),
        }
    }
    out
}

/// The `idspace:` set an RDF/XML document declares: its format prefixes
/// ([`rdfxml_prefixes`]) whose namespace an idspace may name, one prefix per
/// namespace, the first.
///
/// A declared prefix earns an idspace even when no id is ever shortened with it —
/// UBERON writes its `foaf`/`doap` IRIs out in full yet still declares both.
fn rdfxml_idspaces(prefixes: &[(String, String)]) -> Vec<(String, String)> {
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    prefixes.iter().filter(|(_, ns)| idspace_namespace(ns) && seen.insert(ns.as_str())).cloned().collect()
}

/// Per class IRI, the `genidN` blank-node ids referenced in the class body (the
/// annotated anonymous superclasses), in document order — so the RDF/XML writer can
/// reproduce the source's parse-time blank-node numbering, which is not
/// reconstructible from horned's model.
fn scan_owl_body_genids(bytes: &[u8]) -> std::collections::HashMap<String, Vec<String>> {
    let text = String::from_utf8_lossy(bytes);
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let open = "    <owl:Class rdf:about=\"";
    let close = "\n    </owl:Class>\n";
    let mut idx = 0usize;
    while let Some(rel) = text[idx..].find(open) {
        let s = idx + rel + open.len();
        let Some(qe) = text[s..].find('"') else { break };
        let iri = text[s..s + qe].to_string();
        // A self-closing declaration (`… "/>`) has no body.
        let after_iri = &text[s + qe..];
        if after_iri.starts_with("\"/>") {
            idx = s + qe + 1;
            continue;
        }
        // Body runs to the first top-level (4-space) `</owl:Class>`. When the
        // document's last class is not closed by that exact byte pattern the
        // fallback puts `body_end` at the end of the text, so the `body_end + 1`
        // below is clamped — unclamped it indexes one past the end and panics on
        // every document ending that way.
        let body_end = text[s + qe..].find(close).map(|e| s + qe + e).unwrap_or(text.len());
        let body = &text[s + qe..body_end];
        // Distinct nodeIDs in first-appearance order — a blank node shared
        // between an intersection operand and a subClassOf appears more than once.
        let mut gs: Vec<String> = Vec::new();
        let nid = "rdf:nodeID=\"";
        let mut p = 0usize;
        while let Some(r) = body[p..].find(nid) {
            let gs0 = p + r + nid.len();
            if let Some(ge) = body[gs0..].find('"') {
                let g = body[gs0..gs0 + ge].to_string();
                if !gs.contains(&g) {
                    gs.push(g);
                }
                p = gs0 + ge;
            } else {
                break;
            }
        }
        if !gs.is_empty() {
            out.insert(iri, gs);
        }
        idx = (body_end + 1).min(text.len());
    }
    out
}

/// Per subject IRI, the `rdfs:label` values in the order the source RDF/XML
/// carries them — plain assertions inside the subject's own element first, then
/// any carried by an `<owl:Axiom>` block further down the document.
///
/// A subject with two labels names one of them in the `! …` comments that
/// reference it, and where the two land in the same slot of the assertion set the
/// choice falls to the order they were read in. horned's model is unordered, so
/// that order is scanned here.
fn scan_label_order(bytes: &[u8]) -> std::collections::HashMap<String, Vec<String>> {
    let text = String::from_utf8_lossy(bytes);
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut subject: Option<String> = None;
    // Depth matters: a node element nested inside another — the
    // `<rdf:Description rdf:about="…"/>` cells of an `owl:propertyChainAxiom` —
    // names a referent, not a new subject.
    for line in text.lines() {
        if line.starts_with("    <") && !line.starts_with("     ") {
            subject = attr_after(line, "rdf:about=\"");
        } else if line.starts_with("        <") && !line.starts_with("         ") {
            if let Some(iri) = line
                .strip_prefix("        <owl:annotatedSource ")
                .and_then(|rest| attr_after(rest, "rdf:resource=\""))
            {
                subject = Some(iri);
            }
            if let (Some(subj), Some(v)) = (subject.as_ref(), label_text(line.trim_start())) {
                out.entry(subj.clone()).or_default().push(v);
            }
        }
    }
    out
}

/// The value of the named attribute, unescaped.
fn attr_after(s: &str, attr: &str) -> Option<String> {
    let at = s.find(attr)? + attr.len();
    let end = s[at..].find('"')?;
    Some(unescape_attr(&s[at..at + end]))
}

/// The text of a one-line `<rdfs:label …>value</rdfs:label>` element.
fn label_text(t: &str) -> Option<String> {
    let body = t.strip_prefix("<rdfs:label")?;
    let open = body.find('>')?;
    let close = body.rfind("</rdfs:label>")?;
    (close >= open).then(|| unescape_attr(&body[open + 1..close]))
}

/// XML entity references, in attribute values and one-line element text.
fn unescape_attr(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

thread_local! {
    /// The blank-node counter. Anonymous individuals are numbered upwards from
    /// 2^31, so `_:genid2147483648` is the first one a parse mints. One counter
    /// per thread: a target's recipe lines run on one thread and number on from
    /// each other, and targets built beside each other on other threads do not
    /// change what this one mints.
    static ANON_COUNTER: std::cell::Cell<u64> = const { std::cell::Cell::new(2_147_483_648) };
    /// The number the next unlabelled blank node of a Turtle or N-Triples
    /// document takes: such nodes are numbered from 1 across every document
    /// the span reads.
    static UNLABELLED_NODES: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
    /// How many entities the RDF reader has made for nodes it can read none from
    /// ([`rdfxml::Read::made_entities`]): they are numbered from 1 across every
    /// document the span reads.
    static MADE_ENTITIES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The number the next blank node of a document read once more takes
    /// ([`numbered_aside`]), below every number the run gives.
    static ASIDE_COUNTER: std::cell::Cell<u64> = const { std::cell::Cell::new(1 << 30) };
    /// Whether the ontology at hand is one that a command of the run hands another, so
    /// that a file it is handed on in keeps the run's numbers ([`hand_on`]).
    static KEEPS_NUMBERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How far the counts of a run are: what the next blank node, the next unlabelled one of
/// a Turtle document and the next made entity are numbered from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub(crate) nodes: u64,
    pub(crate) unlabelled: u64,
    pub(crate) made: u64,
}

impl Counts {
    fn now() -> Counts {
        Counts { nodes: anon_counter(), unlabelled: unlabelled_nodes(), made: made_entities() }
    }

    /// Go on from these, or from where the counts are if that is further.
    fn carry_on(self) {
        set_anon_counter(self.nodes.max(anon_counter()));
        set_unlabelled_nodes(self.unlabelled.max(unlabelled_nodes()));
        set_made_entities(self.made.max(made_entities()));
    }
}

/// Write `model` to `path`, a file of the run's own, for a command that goes on with it in
/// a process of its own. It is the same ontology there: its unnamed individuals keep their
/// numbers, and what the command reads or makes is numbered on from the run's counts. The
/// file the command leaves for [`take_back`] says how far those have come.
pub(crate) fn hand_on(model: &mut Model, path: &Path) -> Result<()> {
    KEEPS_NUMBERS.set(true);
    let written = save_as(model, path, Format::Functional);
    KEEPS_NUMBERS.set(false);
    written
}

/// Read back the ontology that a command given one by [`hand_on`] has left at `path`.
pub(crate) fn take_back(path: &Path) -> Result<Model> {
    let read = load(path);
    KEEPS_NUMBERS.set(false);
    read
}

/// Do `read`, which reads documents the run has read and numbered before: the numbers
/// they take now are none of the run's.
pub(crate) fn numbered_aside<T>(read: impl FnOnce() -> T) -> T {
    let run = anon_counter();
    set_anon_counter(ASIDE_COUNTER.get());
    let out = read();
    ASIDE_COUNTER.set(anon_counter());
    set_anon_counter(run);
    out
}

/// Reserve `n` consecutive blank-node ids and return the first.
fn mint_anon_ids(n: usize) -> u64 {
    let first = ANON_COUNTER.with(|c| {
        let first = c.get();
        c.set(first + n as u64);
        first
    });
    if std::env::var_os("OM_ANON_DEBUG").is_some() {
        eprintln!("[anon] mint {n} from {first} ({})", out_name());
    }
    first
}

/// The id the next blank node takes.
pub(crate) fn anon_counter() -> u64 {
    ANON_COUNTER.with(|c| c.get())
}

/// Carry the counter forward to where a parse left it, so the next document
/// numbers on from there rather than over the top of it.
pub(crate) fn set_anon_counter(n: u64) {
    if std::env::var_os("OM_ANON_DEBUG").is_some() {
        eprintln!("[anon] carry {} -> {n}", anon_counter());
    }
    ANON_COUNTER.with(|c| c.set(n));
}

/// Start the blank-node counter over.
///
/// The counter's span is one recipe line: everything a single line does — a
/// merge, its reasoning, its writes — numbers from 2^31, and the next line starts
/// again. A build that ran the whole release off one counter would give the second
/// artefact ids the first one's parses had already used up.
pub fn reset_anon_counter() {
    if std::env::var_os("OM_ANON_DEBUG").is_some() {
        eprintln!("[anon] reset from {}", anon_counter());
    }
    ANON_COUNTER.with(|c| c.set(2_147_483_648));
    UNLABELLED_NODES.with(|c| c.set(1));
    MADE_ENTITIES.with(|c| c.set(0));
    imports::forget();
}

/// The number the next unlabelled blank node of a Turtle or N-Triples
/// document takes.
pub(crate) fn unlabelled_nodes() -> u64 {
    UNLABELLED_NODES.with(|c| c.get())
}

/// Carry the unlabelled-node count forward to where a parse left it.
pub(crate) fn set_unlabelled_nodes(n: u64) {
    UNLABELLED_NODES.with(|c| c.set(n));
}

/// How many entities the RDF reader has made for nodes it can read none from.
pub(crate) fn made_entities() -> u64 {
    MADE_ENTITIES.with(|c| c.get())
}

/// Carry the count of made entities forward to where a parse left it.
pub(crate) fn set_made_entities(n: u64) {
    MADE_ENTITIES.with(|c| c.set(n));
}

/// The byte spans of the `_:label` node ids a functional-syntax document states,
/// in document order: the words of the document that begin so, but for the name
/// of a prefix, which ends in a colon. An `<IRI>` and a string literal hold none,
/// and nor does a comment, which goes from a `#` to the end of its line. The `#`
/// of an abbreviated IRI begins none.
fn anon_label_spans(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let ends = |c: &u8| b"=\"()<>@^ \t\n\r".contains(c);
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        match b[i] {
            b'<' => {
                while i < b.len() && b[i] != b'>' {
                    i += 1;
                }
                i += 1;
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'#' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            c if ends(&c) => i += 1,
            _ => {
                let end = b[i..].iter().position(ends).map_or(b.len(), |end| i + end);
                let word = &b[i..end];
                let names_a_node = word.starts_with(b"_:") && !word[2..].ends_with(b":");
                let abbreviated = |hash: usize| !names_a_node && word[..hash].contains(&b':');
                let hash = word.iter().position(|c| *c == b'#').filter(|hash| !abbreviated(*hash));
                let end = hash.map_or(end, |hash| i + hash);
                if names_a_node && end > i + 2 {
                    out.push((i, end));
                }
                i = end;
            }
        }
    }
    out
}

/// Re-mint a functional-syntax document's anonymous individuals, in the order it
/// first mentions them. A document that names none comes back as it was.
///
/// A node id is local to the document that states it: two files both naming
/// `_:genid1` mean two different individuals, so each parse takes a fresh
/// contiguous block from [`ANON_COUNTER`] and the label a document carried is
/// never the label it is read back under. Merging an ontology with a copy of one
/// of its own imports therefore keeps BOTH sets of anonymous axioms: uPheno's
/// source merge carries 224,000 anonymous individuals over the 112,000 in the
/// document it opens from.
///
/// The order is first mention, because that is the order the ids are taken in,
/// and the Individuals section renders in id order: a document naming `_:zzz`,
/// `_:aaa`, `_:mmm` in that order comes out `zzz aaa mmm`, and reversing the three
/// assertions reverses the output — the labels themselves order nothing.
pub(crate) fn remint_anon_labels(text: &str) -> std::borrow::Cow<'_, str> {
    let spans = anon_label_spans(text);
    if spans.is_empty() {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut count = 0usize;
    for &(s, e) in &spans {
        let label = &text[s + 2..e];
        if !index.contains_key(label) {
            index.insert(label, count);
            count += 1;
        }
    }
    let base = mint_anon_ids(count);
    let labels: Vec<String> = (0..count).map(|k| format!("genid{}", base + k as u64)).collect();
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for &(s, e) in &spans {
        out.push_str(&text[last..s]);
        out.push_str("_:");
        out.push_str(&labels[index[&text[s + 2..e]]]);
        last = e;
    }
    out.push_str(&text[last..]);
    std::borrow::Cow::Owned(out)
}

/// An `owl:versionIRI` statement about the ontology is its version IRI wherever
/// the document makes it. The parse takes one stated before the ontology's
/// `rdf:type owl:Ontology` for an ontology annotation, and declares
/// `owl:versionIRI` an annotation property for it; both are put back here.
fn version_iri_statement(ont: &mut Onto) {
    use horned_owl::model::{
        AnnotatedComponent, AnnotationValue, Component, DeclareAnnotationProperty, MutableOntology,
        OntologyAnnotation, OntologyID, RcStr,
    };
    const VERSION_IRI: &str = "http://www.w3.org/2002/07/owl#versionIRI";
    let id = ont.iter().find_map(|ac| match &ac.component {
        Component::OntologyID(id) => Some(id.clone()),
        _ => None,
    });
    let Some(id) = id else { return };
    if id.iri.is_none() || id.viri.is_some() {
        return;
    }
    let stated: Vec<AnnotatedComponent<RcStr>> = ont
        .iter()
        .filter(|ac| {
            matches!(&ac.component, Component::OntologyAnnotation(OntologyAnnotation(a))
                if a.ap.0.as_ref() == VERSION_IRI && matches!(a.av, AnnotationValue::IRI(_)))
        })
        .cloned()
        .collect();
    let [statement] = stated.as_slice() else { return };
    let Component::OntologyAnnotation(OntologyAnnotation(a)) = &statement.component else { return };
    let AnnotationValue::IRI(viri) = &a.av else { return };
    let viri = viri.clone();
    ont.remove(statement);
    let declaration = ont
        .iter()
        .find(|ac| matches!(&ac.component, Component::DeclareAnnotationProperty(DeclareAnnotationProperty(p)) if p.0.as_ref() == VERSION_IRI))
        .cloned();
    if let Some(declaration) = declaration {
        ont.remove(&declaration);
    }
    ont.remove(&AnnotatedComponent { component: Component::OntologyID(id.clone()), ann: Default::default() });
    ont.insert(AnnotatedComponent {
        component: Component::OntologyID(OntologyID { iri: id.iri, viri: Some(viri) }),
        ann: Default::default(),
    });
}

/// Load an ontology of the given format from any buffered reader.
pub fn load_from<R: BufRead>(reader: R, fmt: Format) -> Result<Model> {
    loaded(fmt, move || load_from_raw(reader, fmt))
}

/// [`load_from`] of a whole document in memory, which is let go as soon as it is
/// read.
pub(crate) fn load_bytes(bytes: Vec<u8>, fmt: Format) -> Result<Model> {
    match fmt {
        Format::RdfXml => loaded(fmt, move || load_rdfxml(bytes)),
        Format::Functional => loaded(fmt, move || load_functional(document_text(bytes))),
        _ => load_from(std::io::Cursor::new(bytes), fmt),
    }
}

/// The ontology a graph written as Turtle is. A literal with no datatype is read
/// as one that states none.
pub(crate) fn load_graph(turtle: Vec<u8>) -> Result<Model> {
    let _apart = turtle::tell_strings_apart();
    load_from(std::io::Cursor::new(turtle), Format::Turtle)
}

thread_local! {
    static ATOMS_HASHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While this lives, the atoms of a rule read from functional syntax are in the order of
/// a hash set of them, as `owltools` and `ontology-release-runner` read them. The axioms
/// an OBO document holds in functional syntax are read as one; every other syntax keeps the
/// order the document has them in.
pub(crate) struct AtomsHashed(bool);

pub(crate) fn hash_rule_atoms() -> AtomsHashed {
    AtomsHashed(ATOMS_HASHED.replace(true))
}

impl Drop for AtomsHashed {
    fn drop(&mut self) {
        ATOMS_HASHED.set(self.0);
    }
}

/// Put the atoms of each rule of `model` in the order [`hash_rule_atoms`] says.
fn order_rule_atoms(model: &mut Model) {
    use horned_owl::model::{Component, MutableOntology};
    let order = model.natural_order();
    let rules: Vec<_> = model.ont.iter().filter(|ac| matches!(ac.component, Component::Rule(_))).cloned().collect();
    for mut ac in rules {
        model.ont.remove(&ac);
        if let Component::Rule(rule) = &mut ac.component {
            crate::owlapi_hash::rehash_atoms(&mut rule.body, order);
            crate::owlapi_hash::rehash_atoms(&mut rule.head, order);
        }
        model.ont.insert(ac);
    }
}

/// The ontology `parse` gives, as a document of `fmt` that was read.
fn loaded(fmt: Format, parse: impl FnOnce() -> Result<Model>) -> Result<Model> {
    UNREAD.with(|u| u.borrow_mut().clear());
    let (model, named) = imports::in_order(|| guard_parse(fmt, parse));
    let mut model = model?;
    model.imports_named = named;
    ontology_id_as_made(&mut model)?;
    literals_as_made(&mut model.ont);
    crate::identity::one_of_each(&mut model.ont);
    // A file one command of a build hands another is in functional syntax for want of
    // what the command names.
    let handed_on = || in_path().is_some_and(|path| crate::build::is_work_file(&path));
    if ATOMS_HASHED.get() && matches!(fmt, Format::Functional | Format::Obo) && !handed_on() {
        order_rule_atoms(&mut model);
    }
    as_read(&mut model);
    // A file one command of a build hands another names the syntax of the document
    // the ontology was read from.
    model.syntax.get_or_insert(fmt);
    Ok(model)
}

/// Record a document that imports as read ([`Model::root_as_read`]).
fn as_read(model: &mut Model) {
    use horned_owl::model::Component;
    if model.ont.iter().any(|ac| matches!(ac.component, Component::Import(_))) {
        model.mark_root_as_read();
    }
}

/// The ontology's ID as [`crate::model::ontology_id`] makes it from the IRIs the
/// document states.
fn ontology_id_as_made(model: &mut Model) -> Result<()> {
    use horned_owl::model::{AnnotatedComponent, Component, MutableOntology};
    let Some(stated) = model.ont.iter().find(|ac| matches!(ac.component, Component::OntologyID(_))).cloned() else {
        return Ok(());
    };
    let Component::OntologyID(id) = &stated.component else { unreachable!() };
    let made = crate::model::ontology_id(&model.build, id.iri.as_deref(), id.viri.as_deref())?;
    if made != *id {
        model.ont.remove(&stated);
        model.ont.insert(AnnotatedComponent { component: Component::OntologyID(made), ann: stated.ann });
    }
    Ok(())
}

/// Each literal a document states, as it is made
/// ([`crate::model::literal_as_made`]). An axiom that differs from another only
/// in a literal made the same becomes that axiom.
fn literals_as_made(ont: &mut Onto) {
    use crate::model::remade_literal;
    use horned_owl::model::{Literal, MutableOntology, RcStr};
    use horned_owl::visitor::immutable::{Visit, Walk};
    use horned_owl::visitor::mutable::{VisitMut, WalkMut};

    struct Unmade(bool);
    impl Visit<RcStr> for Unmade {
        fn visit_literal(&mut self, l: &Literal<RcStr>) {
            self.0 = self.0 || remade_literal(l).is_some();
        }
    }
    let unmade: Vec<_> = ont
        .iter()
        .filter(|ac| {
            let mut walk = Walk::new(Unmade(false));
            walk.annotated_component(ac);
            walk.into_visit().0
        })
        .cloned()
        .collect();
    struct Make;
    impl VisitMut<RcStr> for Make {
        fn visit_literal(&mut self, l: &mut Literal<RcStr>) {
            if let Some(made) = remade_literal(l) {
                *l = made;
            }
        }
    }
    let mut make = WalkMut::new(Make);
    for mut ac in unmade {
        ont.remove(&ac);
        make.annotated_component(&mut ac);
        ont.insert(ac);
    }
}

/// Take the `_:` a parser leaves on the labels of anonymous individuals off
/// them. A label is held without it whatever syntax it was read from, so the
/// individuals of a document and of what it imports are ordered by number.
fn bare_labels(ont: &mut Onto) {
    use horned_owl::model::{AnonymousIndividual, MutableOntology, RcStr};
    use horned_owl::visitor::immutable::{Visit, Walk};
    use horned_owl::visitor::mutable::{VisitMut, WalkMut};

    struct Marked(bool);
    impl Visit<RcStr> for Marked {
        fn visit_anonymous_individual(&mut self, a: &AnonymousIndividual<RcStr>) {
            self.0 |= a.0.starts_with("_:");
        }
    }
    let marked: Vec<_> = ont
        .iter()
        .filter(|ac| {
            let mut walk = Walk::new(Marked(false));
            walk.annotated_component(ac);
            walk.into_visit().0
        })
        .cloned()
        .collect();
    struct Bare;
    impl VisitMut<RcStr> for Bare {
        fn visit_anonymous_individual(&mut self, a: &mut AnonymousIndividual<RcStr>) {
            if let Some(bare) = a.0.strip_prefix("_:") {
                a.0 = RcStr::from(bare);
            }
        }
    }
    let mut bare = WalkMut::new(Bare);
    for mut ac in marked {
        ont.remove(&ac);
        bare.annotated_component(&mut ac);
        ont.insert(ac);
    }
}

/// Run a parser closure, turning a panic into a clean error. The vendored
/// parsers can `unwrap`/`panic!` on malformed or non-ontology input — e.g.
/// horned-owl's RDF/XML reader unwraps an `oxrdfio` error on garbage or binary
/// data — which would otherwise abort owlmake with a backtrace instead of a
/// usable message. Parsing runs single-threaded at load, so the default panic
/// hook is silenced for the guarded call and restored immediately afterwards.
fn guard_parse<F: FnOnce() -> Result<Model>>(fmt: Format, parse: F) -> Result<Model> {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = catch_unwind(AssertUnwindSafe(parse));
    std::panic::set_hook(prev);
    result.unwrap_or_else(|payload| {
        let detail = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".to_string());
        anyhow::bail!(
            "could not parse input as {fmt:?}: it does not appear to be a valid ontology in \
             that format (use --input-format to override the auto-detected format) [panic: {detail}]"
        )
    })
}

/// The model a document's statements translate to, its anonymous individuals
/// named as [`rdfxml::Statements`] named them; the run's counter goes on after
/// them. `syntax` names the document's syntax in an error.
pub(crate) fn model_from_statements(mut read: rdfxml::Read, syntax: &str) -> Result<Model> {
    let undefining = shared_key::define_once(&mut read);
    read.unread.extend(undefining.into_iter().map(|(subject, predicate, object)| rdfxml::Unread {
        subject,
        predicate,
        object,
        literal: true,
    }));
    UNREAD.with(|u| *u.borrow_mut() = std::mem::take(&mut read.unread));
    let kinds_said = read.kinds_said;
    let one_target = one_target(&read.statements);
    let b = horned_owl::model::Build::new_rc();
    let mut rdf_cfg = ParserConfiguration::new(&b);
    rdf_cfg.lax = !run_options().strict;
    let by_name = read.ontologies_apart || !read.ordinary.is_empty();
    rdf_cfg.hold_ontology_annotations = Some(if by_name { hold_by_name } else { crate::owlapi_annotations::hold });
    // The kinds the document's imports give an IRI, and what it says of a property
    // without declaring it, are stated for the translation and taken back out of
    // what it makes.
    let undeclared = read.property_kinds.iter().filter(|k| !k.declared).map(|k| (k.kind, k.property));
    let several = property_kinds::Several::of(&read);
    let lent: Vec<(entities::Kind, rdfxml::order::Term)> =
        read.lent.iter().copied().chain(undeclared).filter(|k| several.lends(*k)).collect();
    // Which expressions are one node is a property of the source that every later
    // step needs, and the expressions the statements translate to do not say it.
    let mut sharing = shared_key::sharing(&read.statements, &read.of_expressions);
    if !sharing.bare_again.is_empty() {
        let again = |(s, p, o): (_, _, rdfxml::Object)| o.node().is_some_and(|o| sharing.bare_again.contains(&(s, p, o)));
        let places: Vec<usize> =
            read.statements.stated().enumerate().filter(|(_, statement)| again(*statement)).map(|(at, _)| at).collect();
        read.leave_out(&places);
    }
    read.statements.lend(&lent);
    let mut lent: Vec<(entities::Kind, String)> =
        lent.into_iter().map(|(kind, t)| (kind, read.statements.name(t).to_string())).collect();
    let classes_apart = read.statements.declare_properties_last();
    let iris_stood_for = read.ontologies_apart || read.entities_apart || !classes_apart.is_empty();
    lent.extend(classes_apart);
    several.state(&mut read);
    let annotations = read.take_annotations(&b);
    let twins = stated_twice::Twins::mark(&mut read, sharing.twice);
    let order = read.statement_order();
    let ordinary = read.ordinary;
    let statements = read.statements.into_iter().map(|t| ordinary.named(t));
    let (rdfo, left): (horned_owl::io::rdf::reader::ConcreteRcRDFOntology, _) =
        horned_owl::io::rdf::reader::read_statements(statements, rdf_cfg, &order)
            .map_err(|e| anyhow::anyhow!("{syntax} parse error: {e}"))?;
    let mut of_no_kind = Vec::new();
    if run_options().strict && kinds_said {
        let (unread, bare_types) = untranslated(left);
        UNREAD.with(|u| u.borrow_mut().extend(unread));
        of_no_kind = bare_types;
    }
    // Move components out of the parser's Rc set rather than deep-cloning
    // every one (the naive From<ConcreteRDFOntology>).
    let mut ont: Onto = rdfo.into_set_ontology_fast();
    ont.extend(annotations);
    if !ordinary.is_empty() {
        name_iris(&mut ont, rdfxml::property_stood_for);
    }
    for (kind, iri) in &lent {
        use horned_owl::model::MutableOntology;
        ont.remove(&entities::declaration_of(&b, *kind, iri).into());
    }
    if iris_stood_for {
        name_iris(&mut ont, rdfxml::stood_for_iri);
        name_no_node(&mut ont);
    }
    several.restate(&b, &mut ont);
    twins.settle(&mut ont);
    name_atoms(&mut ont, &read.atoms, &read.one_atom, &mut sharing);
    for assertion in read.assertions {
        use horned_owl::model::MutableOntology;
        ont.insert(assertion);
    }
    set_anon_counter(read.next);
    set_made_entities(read.made);
    for (kind, entity) in &read.made_entities {
        let kind = if *kind == entities::Kind::Datatype { "Datatype" } else { "Class" };
        crate::cmd::reason::log_error(
            "org.semanticweb.owlapi.rdf.rdfxml.parser.OWLRDFConsumer",
            &format!("Entity not properly recognized, missing triples in input? {entity} for type {kind}"),
        );
    }
    version_iri_statement(&mut ont);
    if !run_options().strict {
        let states_none = states_no_axiom_of(&ont);
        UNREAD.with(|u| u.borrow_mut().retain(states_none));
    }
    if !of_no_kind.is_empty() && !Behaviour::StrictPassesOverAnRdfsClass.is_reproduced() {
        of_no_kind.retain(is_of_no_kind(&ont, &lent));
        UNREAD.with(|u| u.borrow_mut().extend(of_no_kind));
    }
    let mut model = Model::from_parts(ont, crate::model::default_prefixes());
    model.one_target = one_target;
    model.owl_shared_owners = sharing.owners;
    model.cross_shared = sharing.across;
    Ok(model)
}

/// Whether a statement states nothing that `ont` holds. That two names are equivalent, or
/// that two properties are disjoint, is read where the document does not say that both are
/// of one kind: of classes, or of properties of the kind it says one is.
fn states_no_axiom_of(ont: &Onto) -> impl FnMut(&rdfxml::Unread) -> bool {
    use horned_owl::model::{ClassExpression as CE, Component, ObjectPropertyExpression as OPE};
    type Pair = (&'static str, String, String);
    const RELATIONS: [&str; 3] = [
        "http://www.w3.org/2002/07/owl#equivalentClass",
        "http://www.w3.org/2002/07/owl#equivalentProperty",
        "http://www.w3.org/2002/07/owl#propertyDisjointWith",
    ];
    let [classes, equivalent, disjoint] = RELATIONS;
    let pair = |relation: &'static str, a: &str, b: &str| -> Pair {
        (relation, a.min(b).to_string(), a.max(b).to_string())
    };
    let asked = move |u: &rdfxml::Unread| {
        let relation = RELATIONS.into_iter().find(|relation| *relation == u.predicate && !u.literal)?;
        Some(pair(relation, &u.subject, &u.object))
    };
    let left: std::collections::HashSet<Pair> = UNREAD.with(|u| u.borrow().iter().filter_map(asked).collect());
    let mut stated: std::collections::HashSet<Pair> = Default::default();
    for ac in ont.iter().filter(|_| !left.is_empty()) {
        let object_properties = |of: &[OPE<horned_owl::model::RcStr>]| -> Vec<String> {
            let named = of.iter().filter_map(|p| match p {
                OPE::ObjectProperty(p) => Some(p.0.to_string()),
                OPE::InverseObjectProperty(_) => None,
            });
            named.collect()
        };
        let data_properties = |of: &[horned_owl::model::DataProperty<horned_owl::model::RcStr>]| -> Vec<String> {
            of.iter().map(|p| p.0.to_string()).collect()
        };
        let (relation, names) = match &ac.component {
            Component::EquivalentClasses(of) => {
                let named = of.0.iter().filter_map(|ce| match ce {
                    CE::Class(class) => Some(class.0.to_string()),
                    _ => None,
                });
                (classes, named.collect())
            }
            Component::EquivalentObjectProperties(of) => (equivalent, object_properties(&of.0)),
            Component::EquivalentDataProperties(of) => (equivalent, data_properties(&of.0)),
            Component::DisjointObjectProperties(of) => (disjoint, object_properties(&of.0)),
            Component::DisjointDataProperties(of) => (disjoint, data_properties(&of.0)),
            _ => continue,
        };
        for (at, a) in names.iter().enumerate() {
            let of_a = names[at + 1..].iter().filter(|b| *b != a).map(|b| pair(relation, a, b));
            stated.extend(of_a.filter(|pair| left.contains(pair)));
        }
        if let (true, Some(a)) = (lone_members::is_of_one(&names), names.first()) {
            stated.insert(pair(relation, a, a));
        }
    }
    move |u| !asked(u).is_some_and(|pair| stated.contains(&pair))
}

/// Whether a statement that a name is an `rdfs:Class` or an `rdf:Property` is all there is
/// to say so: `ont` declares the name to be no class or datatype, or no property, and
/// neither does what is `lent` to the document.
fn is_of_no_kind(ont: &Onto, lent: &[(entities::Kind, String)]) -> impl FnMut(&rdfxml::Unread) -> bool {
    use entities::Kind::{AnnotationProperty, Class, DataProperty, Datatype, ObjectProperty};
    let declared = ont.iter().filter_map(|ac| entities::declaration(&ac.component));
    let known: std::collections::HashSet<(entities::Kind, String)> =
        declared.map(|(kind, iri)| (kind, iri.to_string())).chain(lent.iter().cloned()).collect();
    move |u| {
        let kinds: &[entities::Kind] =
            if u.object == RDFS_CLASS { &[Class, Datatype] } else { &[ObjectProperty, DataProperty, AnnotationProperty] };
        let is_known =
            |kind: &entities::Kind| entities::is_builtin(*kind, &u.subject) || known.contains(&(*kind, u.subject.clone()));
        !kinds.iter().any(is_known)
    }
}

const RDFS_CLASS: &str = "http://www.w3.org/2000/01/rdf-schema#Class";
const RDF_PROPERTY: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property";

/// The statements a strict reading makes no axiom of: a class under a restriction
/// on a property nothing declares, a subproperty of one. They are those of the
/// named things that lose by it, and those of blank nodes where there are none.
/// Apart from these stand the ones that a name is an `rdfs:Class` or an `rdf:Property`,
/// which declare nothing to a strict reading ([`is_of_no_kind`]). A name defined by a connective is under it, and not under the equivalence
/// that states the definition to the reader.
fn untranslated<A: horned_owl::model::ForIRI>(
    left: horned_owl::io::rdf::reader::IncompleteParse<A>,
) -> (Vec<rdfxml::Unread>, Vec<rdfxml::Unread>) {
    use horned_owl::io::rdf::reader::Term;
    let name = |term: &Term<A>| match term {
        Term::OWL(v) => v.as_ref().to_string(),
        Term::RDF(v) => v.as_ref().to_string(),
        Term::RDFS(v) => v.as_ref().to_string(),
        Term::SWRL(v) => v.as_ref().to_string(),
        Term::FacetTerm(v) => v.as_ref().to_string(),
        Term::Iri(iri) => iri.as_ref().to_string(),
        Term::Literal(l) => l.literal().clone(),
        Term::BNode(node) => format!("_:{}", format!("{node:?}").split('"').nth(1).unwrap_or_default()),
    };
    let unread = |[s, p, o]: &[Term<A>; 3]| rdfxml::Unread {
        subject: name(s),
        predicate: name(p),
        object: name(o),
        literal: matches!(o, Term::Literal(_)),
    };
    let named = left.simple.iter().map(|t| unread(t.triple()));
    let (bare_types, mut named): (Vec<_>, Vec<_>) =
        named.partition(|u| [RDFS_CLASS, RDF_PROPERTY].contains(&u.object.as_str()));
    let of_nodes: Vec<_> = left.bnode.into_iter().flatten().map(|t| unread(&t)).collect();
    if named.is_empty() {
        return (of_nodes, bare_types);
    }
    for u in &mut named {
        if let Some(name) = rdfxml::stood_for_iri(&u.subject) {
            u.subject = name.to_string();
        }
        let is_the_definition = |of: &&rdfxml::Unread| {
            of.subject == u.object && !of.predicate.starts_with("http://www.w3.org/1999/02/22-rdf-syntax-ns#")
        };
        if u.object.starts_with(rdfxml::DEFINITION_STAND_IN) {
            if let Some(definition) = of_nodes.iter().find(is_the_definition) {
                (u.predicate, u.object) = (definition.predicate.clone(), definition.object.clone());
            }
        }
    }
    (named, bare_types)
}

/// The subject and the property of each edge of which two or more annotated axioms of
/// a document name one blank node as the target ([`Model::one_target`]).
fn one_target(statements: &rdfxml::Triples) -> std::collections::HashSet<(String, String)> {
    let term = |name: &str| statements.term(&format!("http://www.w3.org/2002/07/owl#{name}"));
    let (Some(source), Some(property), Some(target)) =
        (term("annotatedSource"), term("annotatedProperty"), term("annotatedTarget"))
    else {
        return Default::default();
    };
    let node = |o| match o {
        rdfxml::Object::Node(t) => Some(t),
        rdfxml::Object::Literal(..) => None,
    };
    // The axiom nodes that name each blank target, then what those of several say.
    let mut naming: std::collections::HashMap<_, Vec<_>> = Default::default();
    for (axiom, _, o) in statements.stated().filter(|(_, p, _)| *p == target) {
        if let Some(t) = node(o).filter(|t| statements.is_blank(*t)) {
            naming.entry(t).or_default().push(axiom);
        }
    }
    let axioms: std::collections::HashSet<_> = naming.into_values().filter(|a| a.len() > 1).flatten().collect();
    if axioms.is_empty() {
        return Default::default();
    }
    let mut edges: std::collections::HashMap<_, (Option<String>, Option<String>)> = Default::default();
    for (axiom, p, o) in statements.stated().filter(|(s, _, _)| axioms.contains(s)) {
        let Some(named) = node(o).filter(|t| !statements.is_blank(*t)) else { continue };
        if p == source {
            edges.entry(axiom).or_default().0 = Some(statements.name(named).to_string());
        } else if p == property {
            edges.entry(axiom).or_default().1 = Some(statements.name(named).to_string());
        }
    }
    edges.into_values().filter_map(|(source, property)| Some((source?, property?))).collect()
}

/// Have the rules of `ont` hold the atoms, of `atoms`, that theirs stand for
/// ([`rdfxml::atom_stood_for`]), and `sharing` the ones that rules have in common
/// (`one_atom`, [`rdfxml::Read::one_atom`]).
fn name_atoms(
    ont: &mut Onto,
    atoms: &[horned_owl::model::Atom<horned_owl::model::RcStr>],
    one_atom: &rustc_hash::FxHashMap<usize, u64>,
    sharing: &mut shared_key::Sharing,
) {
    use horned_owl::model::{Component, MutableOntology};
    let rules: Vec<_> = ont.iter().filter(|ac| matches!(ac.component, Component::Rule(_))).cloned().collect();
    let first = sharing.across.values().copied().max().unwrap_or(shared_key::GROUPS) + 1;
    for stand_in in rules {
        ont.remove(&stand_in);
        let mut named = stand_in;
        let mut shared = Vec::new();
        if let Component::Rule(rule) = &mut named.component {
            for side in [&mut rule.body, &mut rule.head] {
                let mut own = Vec::with_capacity(side.len());
                for stand_in in side.iter() {
                    let Some(atom) = rdfxml::atom_stood_for(stand_in, atoms) else { continue };
                    let one = rdfxml::place_stood_for(stand_in).and_then(|at| one_atom.get(&at));
                    shared.extend(one.map(|one| (shared_key::of_atom(&atom), first + one)));
                    own.push(atom);
                }
                *side = own;
            }
        }
        if let Some(rule) = shared_key::axiom(&named.component).filter(|_| !shared.is_empty()) {
            for (atom, group) in shared {
                sharing.across.insert(shared_key::held_by(&rule, &atom), group);
            }
        }
        ont.insert(named);
    }
}

/// Puts an IRI where another stands for it: the function gives the one an IRI stands
/// for, if it stands for any.
struct IrisStoodFor(horned_owl::model::Build<horned_owl::model::RcStr>, fn(&str) -> Option<&str>);

impl horned_owl::visitor::mutable::VisitMut<horned_owl::model::RcStr> for IrisStoodFor {
    fn visit_iri(&mut self, iri: &mut horned_owl::model::IRI<horned_owl::model::RcStr>) {
        if let Some(named) = self.1(iri.as_ref()) {
            *iri = self.0.iri(named);
        }
    }
}

/// [`crate::owlapi_annotations::hold`], of the annotations of a document read with
/// [`rdfxml::Read::ontologies_apart`] or [`rdfxml::Read::ordinary`] properties.
fn hold_by_name(
    mut added: Vec<horned_owl::model::Annotation<horned_owl::model::RcStr>>,
) -> Vec<horned_owl::model::Annotation<horned_owl::model::RcStr>> {
    fn stood_for(iri: &str) -> Option<&str> {
        rdfxml::stood_for_iri(iri).or_else(|| rdfxml::property_stood_for(iri))
    }
    let named = IrisStoodFor(horned_owl::model::Build::new_rc(), stood_for);
    let mut walk = horned_owl::visitor::mutable::WalkMut::new(named);
    added.iter_mut().for_each(|a| walk.annotation(a));
    crate::owlapi_annotations::hold(added)
}

/// Have what `ont` says of an IRI another stands for name that IRI, which `stood_for`
/// gives.
fn name_iris(ont: &mut Onto, stood_for: fn(&str) -> Option<&str>) {
    use horned_owl::model::MutableOntology;
    let named = IrisStoodFor(horned_owl::model::Build::new_rc(), stood_for);
    let mut walk = horned_owl::visitor::mutable::WalkMut::new(named);
    let read: Vec<_> = ont
        .iter()
        .filter_map(|ac| {
            let mut named = ac.clone();
            walk.annotated_component(&mut named);
            (named != *ac).then(|| (ac.clone(), named))
        })
        .collect();
    for (stand_in, named) in read {
        ont.remove(&stand_in);
        ont.insert(named);
    }
}

/// Take the label of a blank node, which is no IRI, off the ontology of `ont` it names.
fn name_no_node(ont: &mut Onto) {
    use horned_owl::model::{Component, MutableOntology, OntologyID};
    let named = ont.iter().find(|ac| match &ac.component {
        Component::OntologyID(OntologyID { iri: Some(iri), .. }) => iri.starts_with("_:"),
        _ => false,
    });
    if let Some(named) = named.cloned() {
        ont.remove(&named);
        ont.insert(OntologyID { iri: None, viri: None });
    }
}

/// Read a functional-syntax document.
fn load_functional(text: String) -> Result<Model> {
    // Recover the RDF/XML document prefixes carried by the `#rdfxmlns`
    // comment (see the Functional writer), then strip that line so horned's
    // parser never sees it.
    let parse_prefix_comment = |tag: &str| -> Vec<(String, String)> {
        text.lines()
            .find(|l| l.starts_with(tag))
            .map(|l| {
                l[tag.len()..]
                    .split_whitespace()
                    .filter_map(|kv| {
                        kv.split_once('=').map(|(a, b)| (a.to_string(), b.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let shared_anon: std::collections::HashMap<String, std::collections::HashSet<u64>> =
        text.lines()
            .filter_map(|l| l.strip_prefix("#anonshare "))
            .filter_map(|rest| {
                let mut it = rest.split_whitespace();
                let owner = it.next()?.to_string();
                let set: std::collections::HashSet<u64> =
                    it.filter_map(|h| u64::from_str_radix(h, 16).ok()).collect();
                Some((owner, set))
            })
            .collect();
    let owl_shared_owners: std::collections::HashMap<
        String,
        std::collections::HashSet<String>,
    > = text
        .lines()
        .filter_map(|l| l.strip_prefix("#sharedowner "))
        .filter_map(|rest| {
            let mut it = rest.split_whitespace();
            let owner = it.next()?.to_string();
            let set: std::collections::HashSet<String> =
                it.map(|k| k.replace('\u{2}', "\u{1}")).collect();
            Some((owner, set))
        })
        .collect();
    // `#prefixes-cleared`: this document's prefix map is the bare default
    // set because the ontology it stands for came out of a `query --update`
    // (see `Model::format_prefixes_cleared`). Without carrying the flag, a
    // hand-over in OFN would look like an ordinary 6-prefix
    // document and the RDF/XML writer would rebuild an xmlns block the
    // artefact must not carry.
    let mut prefixes_cleared = text.lines().any(|l| l.trim_end() == "#prefixes-cleared");
    let mut rdf_prefixes = parse_prefix_comment("#rdfxmlns ");
    let mut explicit_prefixes = parse_prefix_comment("#explicit-prefixes ");
    let mut idspaces = parse_prefix_comment("#idspaces ");
    let mut shared_anon = shared_anon;
    let mut owl_shared_owners = owl_shared_owners;
    let mut syntax = None;
    // The companion, where this document has one that describes exactly
    // these bytes. It supersedes the inline form, which is still read so
    // that a `.ofn` written by an older binary — or by a build already in
    // flight — keeps working.
    let mut banner_labels = std::collections::HashMap::new();
    let mut imports_unread = false;
    let mut strings_typed = false;
    let mut closure = Vec::new();
    let mut counts = None;
    let mut opened = Default::default();
    let mut made_of_one = Vec::new();
    if let Some(mk) = in_path().and_then(|p| ofncache::read(&p, text.as_bytes())) {
        banner_labels = mk.labels;
        imports_unread = mk.imports_unread;
        strings_typed = mk.strings_typed;
        closure = mk.closure;
        counts = mk.counts;
        opened = mk.opened;
        made_of_one = mk.made_of_one;
        syntax = mk.syntax;
        prefixes_cleared = mk.prefixes_cleared;
        rdf_prefixes = mk.rdf_prefixes;
        explicit_prefixes = mk.explicit_prefixes;
        idspaces = mk.idspaces;
        shared_anon = mk.anonshare.into_iter().collect();
        owl_shared_owners = mk.sharedowner.into_iter().collect();
    }
    let text: String =
        if rdf_prefixes.is_empty()
            && explicit_prefixes.is_empty()
            && idspaces.is_empty()
            && shared_anon.is_empty()
            && !prefixes_cleared
        {
            text
        } else {
            text.lines()
                .filter(|l| {
                    !l.starts_with("#rdfxmlns ")
                        && !l.starts_with("#explicit-prefixes ")
                        && !l.starts_with("#idspaces ")
                        && !l.starts_with("#anonshare ")
                        && !l.starts_with("#sharedowner ")
                        && l.trim_end() != "#prefixes-cleared"
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
    // The standard prefixes are predefined in functional syntax, but
    // horned-owl does not seed them, so a document that uses
    // `xsd:`/`rdf:`/`rdfs:`/`owl:` without declaring them fails to parse.
    // The ones it leaves out are declared ahead of it.
    let prelude = standard_prefix_prelude(&text);
    let declared = document_ofn_prefixes(&text);
    // Node ids are re-minted before the parse, not after: every position a
    // label can occupy — an assertion's subject, an annotation's value, a
    // `SameIndividual` operand — is rewritten at once, and the parsed model
    // needs no second walk to agree with the labels this document is read
    // back under. The imports a document names stand ahead of all of
    // them, so what those import is numbered first.
    //
    // An ontology a command of the run hands on is numbered already, and so is
    // what it imports.
    let imported = functional_imports(&text);
    let (text, names_nodes) = match counts {
        Some(counts) => {
            KEEPS_NUMBERS.set(true);
            counts.carry_on();
            imports::named_again(imported);
            let names_nodes = !anon_label_spans(&text).is_empty();
            (text, names_nodes)
        }
        None => {
            imports::named_first(imported);
            let reminted = match remint_anon_labels(&text) {
                std::borrow::Cow::Borrowed(_) => None,
                std::borrow::Cow::Owned(reminted) => Some(reminted),
            };
            let names_nodes = reminted.is_some();
            (reminted.unwrap_or(text), names_nodes)
        }
    };
    let (mut ont, stated_order, prefixes) = ofn_read::read(&prelude, &text)?;
    // Everything the text says is read.
    drop(text);
    if names_nodes {
        bare_labels(&mut ont);
    }
    if in_path().is_some_and(|p| crate::build::is_work_file(&p)) {
        crate::strings::taken_over(&mut ont);
    }
    let mut model = Model::from_parts(ont, prefixes);
    model.made_of_one = lone_members::made_among(&model.ont, &made_of_one);
    model.stated_order = stated_order;
    model.banner_labels = banner_labels;
    model.plain_literals_typed = strings_typed;
    if imports_unread {
        model.leave_imports_unread();
    }
    // Which documents these are. What opens the ontology reads them
    // (`crate::cmd::read_outliving_closure`).
    model.opened = opened;
    if !closure.is_empty() {
        model.imports_closure =
            Some(crate::model::ImportsClosure { documents: closure, outlives_imports: true, ..Default::default() });
    }
    model.idspaces = idspaces;
    // A document owlmake wrote carries its source's xmlns in `#rdfxmlns`.
    // A GENUINE Functional document (HPO edits `hp-edit.owl` in OFN) has no
    // such comment, and its own `Prefix(…)` lines ARE its format prefix map:
    // the input format's prefixes carry onto the output format and become
    // the xmlns block, with the writer generating the rest for namespaces
    // actually used. Leaving them behind falls through to the full built-in
    // CURIE map, declaring 43 prefixes where the document needs 22 —
    // including ones HPO never mentions.
    model.rdf_prefixes = if rdf_prefixes.is_empty() {
        // Each declaration binds its name to the IRI the reader bound it to.
        declared
            .into_iter()
            .map(|(name, iri)| {
                let bound = model.prefixes.mappings().find(|(n, _)| **n == name).map(|(_, i)| i.clone());
                (name, bound.unwrap_or(iri))
            })
            .collect()
    } else {
        rdf_prefixes
    };
    model.explicit_prefixes = explicit_prefixes;
    model.shared_anon = shared_anon;
    model.owl_shared_owners = owl_shared_owners;
    model.format_prefixes_cleared = prefixes_cleared;
    model.syntax = syntax;
    Ok(model)
}

/// The document being read, as text ([`text::of`]).
pub(crate) fn document_text(bytes: Vec<u8>) -> String {
    text::of(bytes, document_iri().unwrap_or_else(|| "the document".to_string()))
}

/// The document that `reader` gives, as text.
fn text_from(mut reader: impl BufRead) -> Result<String> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(document_text(bytes))
}

/// Read an RDF/XML document.
fn load_rdfxml(buf: Vec<u8>) -> Result<Model> {
    // Read unconditionally: these describe the SOURCE, and every RDF/XML file
    // owlmake writes goes
    // through the writer that consumes them. Anything that made the scans
    // conditional would leave that writer with no record of the source on an
    // ordinary build.
    let ((owl_genid_refs, owl_label_order), read) = crate::side_by_side(
        || (scan_owl_body_genids(&buf), scan_label_order(&buf)),
        || {
            // The reader numbers this document's blank nodes from the run's own
            // counter, so an anonymous individual carries the name it is
            // written with — `_:genid2147483648` onwards — and two documents
            // merged in one step keep their nodes apart. The counter comes back
            // out where the reading left it.
            let trace = std::env::var_os("OM_RDF_TRACE").is_some();
            rdfxml::read(&buf, anon_counter(), trace, document_iri())
        },
    );
    let read = read?;
    let rdf_prefixes = rdfxml_prefixes(&read.prefixes);
    let declared_default = read.prefixes.iter().rfind(|(name, _)| name.is_empty()).map(|(_, ns)| ns.clone());
    let idspaces = rdfxml_idspaces(&rdf_prefixes);
    // Everything the text says is read.
    drop(buf);
    let mut model = model_from_statements(read, "RDF/XML")?;
    model.idspaces = idspaces;
    model.rdf_prefixes = rdf_prefixes;
    model.declared_default = declared_default;
    model.owl_genid_refs = owl_genid_refs;
    model.owl_label_order = owl_label_order;
    Ok(model)
}

fn load_from_raw<R: BufRead>(mut reader: R, fmt: Format) -> Result<Model> {
    // Read RDF in lax mode: an undeclared property used in a restriction
    // (`someValuesFrom`/`allValuesFrom`/`hasValue`) is taken as an object property,
    // and leftover simple triples default to annotations. Strict mode silently drops
    // such restrictions (and the axioms that contain them), so a file with
    // import-sourced, locally-undeclared object properties (e.g. genus-differentia
    // equivalences over RO_* relations) would lose those class expressions on
    // re-read. `--strict` turns the RDF reader's lax repair off, so
    // structurally-broken triples error instead of being defaulted/dropped.
    let lax = !run_options().strict;
    let mut cfg = ParserConfiguration::default();
    cfg.lax = lax;
    cfg.hold_ontology_annotations = Some(crate::owlapi_annotations::hold);
    match fmt {
        Format::RdfXml => {
            let mut buf = Vec::new();
            reader.read_to_end(&mut buf)?;
            load_rdfxml(buf)
        }
        Format::OwlXml => {
            // Every IRI is made absolute before the document is parsed, so the
            // parser has no prefixes to expand an `IRI` value with: only an
            // `abbreviatedIRI` names its IRI by prefix.
            let text = text_from(reader)?;
            let owx::Normalised { text, prefixes: declared, base } = owx::normalise(&text)?;
            let (ont, _): (Stated, PrefixMapping) =
                horned_owl::io::owx::reader::read(&mut text.as_bytes(), cfg)
                    .map_err(|e| anyhow::anyhow!("OWL/XML parse error: {e}"))?;
            let (ont, stated_order) = ont.into_parts();
            let stated_order = stated_order.with_annotations(&ont, || owx::annotations_of(&text));
            let mut prefixes = PrefixMapping::default();
            for (name, ns) in &declared {
                let _ = prefixes.add_prefix(name, ns);
            }
            let mut model = Model::from_parts(ont, prefixes);
            model.stated_order = stated_order;
            // The document's `Prefix` elements are its format prefixes, which a
            // write in another format carries over.
            model.rdf_prefixes = declared;
            model.document_base = base.or_else(document_iri);
            Ok(model)
        }
        Format::Functional => load_functional(text_from(reader)?),
        Format::Obo => obo::load(reader),
        Format::OboGraph => obograph::load(reader),
        Format::Manchester => manchester::load(reader, cfg),
        Format::Turtle => turtle::load(reader),
        Format::NTriples => turtle::load_as(reader, oxigraph::io::RdfFormat::NTriples),
    }
}

/// Save `model` to `path`, inferring the format from its extension.
pub fn save(model: &mut Model, path: &Path) -> Result<()> {
    if is_discard_path(path) {
        return Ok(());
    }
    let fmt = Format::from_path(path)?;
    save_as(model, path, fmt)
}

/// Put every SET-valued operand list into canonical order, so two axioms that OWL
/// considers identical are identical here too.
///
/// OWL 2 makes the operands of `ObjectIntersectionOf`, `ObjectUnionOf`,
/// `EquivalentClasses`, `DisjointClasses`, … a SET, but horned-owl stores them as a
/// `Vec`. So `C ≡ (A ⊓ ∃R.X ⊓ ∃S.Y)` and `C ≡ (A ⊓ ∃S.Y ⊓ ∃R.X)` are ONE axiom in
/// OWL and TWO in the model — MONDO's `MONDO_0024642` (and three siblings) carries
/// exactly that pair, which would otherwise render the equivalence, its blank node
/// and its `owl:Axiom` reification twice each. Sorting the operands lets
/// `SetOntology`'s own deduplication collapse them.
///
/// The same holds of the members of the other set-valued axioms —
/// equivalent and disjoint object and data properties, same and different
/// individuals, the two properties an inverse-properties axiom relates — and
/// of a key's properties: an RDF document stating `p owl:equivalentProperty q`
/// and `q owl:equivalentProperty p`, or `p owl:inverseOf q` and
/// `q owl:inverseOf p`, reads as two axioms, which would otherwise be written
/// twice in every syntax.
///
/// The canonical order is the order OWL's object model keeps a set in. The
/// functional writer emits operands in it; the other writers sort operands as
/// they emit them. (`SubObjectPropertyOf`'s chain is genuinely ordered and is
/// never sorted.)
pub fn normalize_set_operands(model: &mut Model) {
    Normalized::normalize(model);
}

/// What [`normalize_set_operands`] changed: each axiom it replaced, the one it
/// put for it, and whether the ontology did not hold that one already.
struct Normalized(Vec<(NormalizedAxiom, NormalizedAxiom, bool)>);

type NormalizedAxiom = horned_owl::model::AnnotatedComponent<horned_owl::model::RcStr>;

impl Normalized {
    fn normalize(model: &mut Model) -> Normalized {
        use horned_owl::model::{AnnotatedComponent, MutableOntology};
        let _order = owlrdf::in_the_literal_order_of(model);
        let mut replaced: Vec<_> = Vec::new();
        for ac in model.ont.iter() {
            if let Some(component) = canonical_component(&ac.component).filter(|c| *c != ac.component) {
                replaced.push((ac.clone(), AnnotatedComponent { component, ann: ac.ann.clone() }, false));
            }
        }
        for (old, new, added) in &mut replaced {
            model.ont.remove(old);
            *added = model.ont.insert(new.clone());
        }
        Normalized(replaced)
    }

    /// Put back what was replaced.
    fn undo(self, model: &mut Model) {
        use horned_owl::model::MutableOntology;
        for (old, new, added) in self.0.into_iter().rev() {
            if added {
                model.ont.remove(&new);
            }
            model.ont.insert(old);
        }
    }
}

/// `c` with its set-valued operand lists in canonical order (see
/// [`normalize_set_operands`]), or `None` when it has none.
pub(crate) fn canonical_component(
    c: &horned_owl::model::Component<horned_owl::model::RcStr>,
) -> Option<horned_owl::model::Component<horned_owl::model::RcStr>> {
    use crate::io::owlfunc::{cmp_individual, cmp_ope};
    use horned_owl::model::{self as m, Component};
    Some(match c {
        Component::EquivalentClasses(ax) => Component::EquivalentClasses(m::EquivalentClasses(sorted_ces(&ax.0))),
        Component::DisjointClasses(ax) => Component::DisjointClasses(m::DisjointClasses(sorted_ces(&ax.0))),
        Component::SubClassOf(ax) => {
            Component::SubClassOf(m::SubClassOf { sub: canonical_ce(&ax.sub), sup: canonical_ce(&ax.sup) })
        }
        Component::DisjointUnion(ax) => Component::DisjointUnion(m::DisjointUnion(ax.0.clone(), sorted_ces(&ax.1))),
        Component::ClassAssertion(ax) => {
            Component::ClassAssertion(m::ClassAssertion { ce: canonical_ce(&ax.ce), i: ax.i.clone() })
        }
        Component::ObjectPropertyDomain(ax) => {
            Component::ObjectPropertyDomain(m::ObjectPropertyDomain { ope: ax.ope.clone(), ce: canonical_ce(&ax.ce) })
        }
        Component::ObjectPropertyRange(ax) => {
            Component::ObjectPropertyRange(m::ObjectPropertyRange { ope: ax.ope.clone(), ce: canonical_ce(&ax.ce) })
        }
        Component::EquivalentObjectProperties(ax) => {
            Component::EquivalentObjectProperties(m::EquivalentObjectProperties(sorted_by(&ax.0, cmp_ope)))
        }
        Component::DisjointObjectProperties(ax) => {
            Component::DisjointObjectProperties(m::DisjointObjectProperties(sorted_by(&ax.0, cmp_ope)))
        }
        Component::EquivalentDataProperties(ax) => {
            Component::EquivalentDataProperties(m::EquivalentDataProperties(sorted_by(&ax.0, cmp_dp)))
        }
        Component::DisjointDataProperties(ax) => {
            Component::DisjointDataProperties(m::DisjointDataProperties(sorted_by(&ax.0, cmp_dp)))
        }
        Component::InverseObjectProperties(ax) => {
            let (first, second) = if cmp_ope(&ax.1, &ax.0).is_lt() { (&ax.1, &ax.0) } else { (&ax.0, &ax.1) };
            Component::InverseObjectProperties(m::InverseObjectProperties(first.clone(), second.clone()))
        }
        Component::SameIndividual(ax) => Component::SameIndividual(m::SameIndividual(sorted_by(&ax.0, cmp_individual))),
        Component::DifferentIndividuals(ax) => {
            Component::DifferentIndividuals(m::DifferentIndividuals(sorted_by(&ax.0, cmp_individual)))
        }
        Component::HasKey(ax) => Component::HasKey(m::HasKey { ce: canonical_ce(&ax.ce), vpe: sorted_by(&ax.vpe, cmp_pe) }),
        Component::DataPropertyDomain(ax) => {
            Component::DataPropertyDomain(m::DataPropertyDomain { dp: ax.dp.clone(), ce: canonical_ce(&ax.ce) })
        }
        Component::DataPropertyRange(ax) => {
            Component::DataPropertyRange(m::DataPropertyRange { dp: ax.dp.clone(), dr: canonical_dr(&ax.dr) })
        }
        Component::DatatypeDefinition(ax) => Component::DatatypeDefinition(m::DatatypeDefinition {
            kind: ax.kind.clone(),
            range: canonical_dr(&ax.range),
        }),
        Component::Rule(rule) => {
            Component::Rule(m::Rule { head: canonical_atoms(&rule.head), body: canonical_atoms(&rule.body) })
        }
        _ => return None,
    })
}

/// A rule's atoms, each once, where it is first stated, and with its own
/// operands in canonical order. The atoms are a set, but the rule is written by
/// the order it states them in, which is kept.
fn canonical_atoms(
    atoms: &[horned_owl::model::Atom<horned_owl::model::RcStr>],
) -> Vec<horned_owl::model::Atom<horned_owl::model::RcStr>> {
    let mut once: Vec<_> = Vec::with_capacity(atoms.len());
    for atom in atoms.iter().map(canonical_atom) {
        if !once.contains(&atom) {
            once.push(atom);
        }
    }
    once
}

fn sorted_by<T: Clone + PartialEq>(v: &[T], cmp: impl Fn(&T, &T) -> std::cmp::Ordering) -> Vec<T> {
    let mut v = v.to_vec();
    v.sort_by(|a, b| cmp(a, b));
    v.dedup();
    v
}

fn cmp_dp(
    a: &horned_owl::model::DataProperty<horned_owl::model::RcStr>,
    b: &horned_owl::model::DataProperty<horned_owl::model::RcStr>,
) -> std::cmp::Ordering {
    crate::owlapi_hash::iri_cmp(a.0.as_ref(), b.0.as_ref())
}

/// A key's object properties before its data properties, each in their own
/// order.
fn cmp_pe(
    a: &horned_owl::model::PropertyExpression<horned_owl::model::RcStr>,
    b: &horned_owl::model::PropertyExpression<horned_owl::model::RcStr>,
) -> std::cmp::Ordering {
    use horned_owl::model::PropertyExpression as PE;
    let rank = |p: &PE<horned_owl::model::RcStr>| match p {
        PE::ObjectPropertyExpression(_) => 0,
        PE::DataProperty(_) => 1,
        PE::AnnotationProperty(_) => 2,
    };
    rank(a).cmp(&rank(b)).then_with(|| match (a, b) {
        (PE::ObjectPropertyExpression(x), PE::ObjectPropertyExpression(y)) => crate::io::owlfunc::cmp_ope(x, y),
        (PE::DataProperty(x), PE::DataProperty(y)) => cmp_dp(x, y),
        (PE::AnnotationProperty(x), PE::AnnotationProperty(y)) => {
            crate::owlapi_hash::iri_cmp(x.0.as_ref(), y.0.as_ref())
        }
        _ => std::cmp::Ordering::Equal,
    })
}

/// A class expression with its set-valued operands, at any depth, in
/// canonical order.
fn canonical_ce(
    ce: &horned_owl::model::ClassExpression<horned_owl::model::RcStr>,
) -> horned_owl::model::ClassExpression<horned_owl::model::RcStr> {
    use horned_owl::model::ClassExpression as CE;
    match ce {
        CE::ObjectIntersectionOf(ops) => CE::ObjectIntersectionOf(sorted_ces(ops)),
        CE::ObjectUnionOf(ops) => CE::ObjectUnionOf(sorted_ces(ops)),
        CE::ObjectComplementOf(b) => CE::ObjectComplementOf(Box::new(canonical_ce(b))),
        CE::ObjectSomeValuesFrom { ope, bce } => {
            CE::ObjectSomeValuesFrom { ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectAllValuesFrom { ope, bce } => {
            CE::ObjectAllValuesFrom { ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectMinCardinality { n, ope, bce } => {
            CE::ObjectMinCardinality { n: *n, ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectMaxCardinality { n, ope, bce } => {
            CE::ObjectMaxCardinality { n: *n, ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectExactCardinality { n, ope, bce } => {
            CE::ObjectExactCardinality { n: *n, ope: ope.clone(), bce: Box::new(canonical_ce(bce)) }
        }
        CE::ObjectOneOf(inds) => CE::ObjectOneOf(sorted_by(inds, crate::io::owlfunc::cmp_individual)),
        CE::DataSomeValuesFrom { dp, dr } => CE::DataSomeValuesFrom { dp: dp.clone(), dr: canonical_dr(dr) },
        CE::DataAllValuesFrom { dp, dr } => CE::DataAllValuesFrom { dp: dp.clone(), dr: canonical_dr(dr) },
        CE::DataMinCardinality { n, dp, dr } => {
            CE::DataMinCardinality { n: *n, dp: dp.clone(), dr: canonical_dr(dr) }
        }
        CE::DataMaxCardinality { n, dp, dr } => {
            CE::DataMaxCardinality { n: *n, dp: dp.clone(), dr: canonical_dr(dr) }
        }
        CE::DataExactCardinality { n, dp, dr } => {
            CE::DataExactCardinality { n: *n, dp: dp.clone(), dr: canonical_dr(dr) }
        }
        other => other.clone(),
    }
}

/// `members`, each once: two that differ only in the order of a set's members are one,
/// and the first of them stays.
fn each_once<T: PartialEq>(members: Vec<T>, canonical: impl Fn(&T) -> T) -> Vec<T> {
    let mut seen: Vec<T> = Vec::with_capacity(members.len());
    let mut once = Vec::with_capacity(members.len());
    for member in members {
        let form = canonical(&member);
        if !seen.contains(&form) {
            seen.push(form);
            once.push(member);
        }
    }
    once
}

/// What a set of classes read from Manchester syntax makes: the class itself where they
/// are all one, as in `B and B`, and `nary` of them otherwise.
pub(crate) fn of_the_set(
    classes: Vec<horned_owl::model::ClassExpression<horned_owl::model::RcStr>>,
    nary: fn(Vec<horned_owl::model::ClassExpression<horned_owl::model::RcStr>>) -> horned_owl::model::ClassExpression<horned_owl::model::RcStr>,
) -> horned_owl::model::ClassExpression<horned_owl::model::RcStr> {
    let mut once = each_once(classes, canonical_ce);
    if once.len() == 1 { once.remove(0) } else { nary(once) }
}

/// [`of_the_set`], of data ranges.
pub(crate) fn of_the_ranges(
    ranges: Vec<horned_owl::model::DataRange<horned_owl::model::RcStr>>,
    nary: fn(Vec<horned_owl::model::DataRange<horned_owl::model::RcStr>>) -> horned_owl::model::DataRange<horned_owl::model::RcStr>,
) -> horned_owl::model::DataRange<horned_owl::model::RcStr> {
    let mut once = each_once(ranges, canonical_dr);
    if once.len() == 1 { once.remove(0) } else { nary(once) }
}

/// A rule's atom with the set-valued operands of what it is about in canonical order.
fn canonical_atom(
    atom: &horned_owl::model::Atom<horned_owl::model::RcStr>,
) -> horned_owl::model::Atom<horned_owl::model::RcStr> {
    use horned_owl::model::Atom;
    match atom {
        Atom::ClassAtom { pred, arg } => Atom::ClassAtom { pred: canonical_ce(pred), arg: arg.clone() },
        Atom::DataRangeAtom { pred, arg } => Atom::DataRangeAtom { pred: canonical_dr(pred), arg: arg.clone() },
        _ => atom.clone(),
    }
}

/// A data range with its set-valued operands — a union's or intersection's
/// ranges, a one-of's literals, a restriction's facets — at any depth, in
/// canonical order.
fn canonical_dr(
    dr: &horned_owl::model::DataRange<horned_owl::model::RcStr>,
) -> horned_owl::model::DataRange<horned_owl::model::RcStr> {
    use crate::io::owlfunc::{cmp_dr, cmp_literal};
    use horned_owl::model::DataRange as DR;
    let ranges = |ops: &[DR<horned_owl::model::RcStr>]| {
        let ops: Vec<_> = ops.iter().map(canonical_dr).collect();
        sorted_by(&ops, cmp_dr)
    };
    match dr {
        DR::DataIntersectionOf(ops) => DR::DataIntersectionOf(ranges(ops)),
        DR::DataUnionOf(ops) => DR::DataUnionOf(ranges(ops)),
        DR::DataComplementOf(b) => DR::DataComplementOf(Box::new(canonical_dr(b))),
        DR::DataOneOf(lits) => DR::DataOneOf(sorted_by(lits, cmp_literal)),
        DR::DatatypeRestriction(dt, facets) => DR::DatatypeRestriction(
            dt.clone(),
            sorted_by(facets, |p, q| p.f.cmp(&q.f).then_with(|| cmp_literal(&p.l, &q.l))),
        ),
        DR::Datatype(_) => dr.clone(),
    }
}

fn sorted_ces(
    ops: &[horned_owl::model::ClassExpression<horned_owl::model::RcStr>],
) -> Vec<horned_owl::model::ClassExpression<horned_owl::model::RcStr>> {
    let mut v: Vec<_> = ops.iter().map(canonical_ce).collect();
    v.sort_by(crate::io::owlfunc::cmp_ce);
    v.dedup();
    v
}

/// The ontologies `model` imports, directly or not, read again from where its
/// closure was read, for a use that needs them whole: a writer that renders
/// each of them on its own, a walk over the closure's hierarchy. A model that
/// imports and whose closure was never read has none to give, and that is an
/// error, `consequence` saying what cannot be done without them.
pub(crate) fn closure_documents(model: &Model, consequence: &str) -> Result<Vec<Model>> {
    let imports = crate::cmd::imports_of(model);
    if imports.is_empty() {
        return Ok(Vec::new());
    }
    let documents = model.imports_closure.as_ref().map(|c| c.documents.as_slice()).unwrap_or_default();
    if documents.is_empty() {
        anyhow::bail!(
            "the ontology imports <{}>, and its imports closure was not read, so {consequence}",
            imports.join(">, <")
        );
    }
    documents
        .iter()
        .map(|source| {
            let mut imported = match &source.origin {
                imports::Origin::File(path) => load(path)
                    .with_context(|| format!("reading import <{}> from {}", source.iri, path.display()))?,
                imports::Origin::Web(address) => load_import_iri(address)?,
            };
            model.imports_changed.give(source, &mut imported);
            Ok(imported)
        })
        .collect()
}

/// Save `model` to `path` in the explicitly given format. Shows a byte heartbeat
/// for the (potentially multi-GB) serialization, which is otherwise silent.
///
/// Takes `&mut Model` so the XML writers (which require an owned
/// `ComponentMappedOntology`) can *move* the components in and back out rather
/// than deep-cloning the whole ontology — a multi-GB copy on phenio-scale
/// inputs. The model is left unchanged once the write returns.
pub fn save_as(model: &mut Model, path: &Path, fmt: Format) -> Result<()> {
    if is_discard_path(path) {
        return Ok(());
    }
    // Create the output's parent directory if needed — steps write into `subsets/`,
    // `tmp/`, `reports/` etc. which a fresh checkout may not contain and which no
    // earlier step is required to have made.
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating directory {}", parent.display()))?;
    }
    // Set-valued operand lists are canonicalised at the one boundary every
    // serialization passes through, so two spellings of one OWL axiom —
    // `DisjointClasses(A B)` in one source and `DisjointClasses(B A)` in
    // another — leave as the single axiom they are. Doing this on one build
    // route and not the others rendered UBERON's
    // `DisjointClasses(UBERON_0000001 GO_0110165)` twice, once per member's
    // frame, in every artefact of the recipe route.
    normalize_set_operands(model);
    // The source state the Functional writer can carry beside a document (xmlns
    // block, shared blank nodes, cleared prefixes) goes with a file one command
    // of a build hands another, in the run's working directory, and with no
    // other. A file a step names is the document it holds and nothing more,
    // whatever its name: MONDO's `tmp/mondo.owl.ofn` and EFO's staged
    // `efo-edit.owl.ofn` are read as what their text says.
    OFN_CACHE.with(|c| {
        c.set(path.extension().and_then(|e| e.to_str()) == Some("ofn") && crate::build::is_work_file(path))
    });
    OUT_NAME.with(|c| *c.borrow_mut() = display_name(path));
    if is_gzipped_path(path) {
        // Serialise in memory, then gzip to disk. The serialisers stream through
        // a `Write`, so the gzip could wrap the file directly — but the companion
        // below is made from the written bytes, and a gzipped output carries
        // none, so the plain bytes are kept in hand instead.
        PENDING_MARKERS.with(|c| *c.borrow_mut() = None);
        let mut buf: Vec<u8> = Vec::new();
        let mut pw = crate::progress::ProgressWriter::new(&mut buf, format!("write {}", display_name(path)));
        write_file(model, &mut pw, fmt)
            .with_context(|| format!("writing {}", path.display()))?;
        pw.finish().with_context(|| format!("writing {}", path.display()))?;
        let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
        let mut enc = flate2::write::GzEncoder::new(BufWriter::new(file), flate2::Compression::default());
        enc.write_all(&buf).with_context(|| format!("gzipping {}", path.display()))?;
        enc.finish()
            .and_then(|mut w| w.flush())
            .with_context(|| format!("gzipping {}", path.display()))?;
        PENDING_MARKERS.with(|c| c.borrow_mut().take());
        return Ok(());
    }
    let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut pw =
        crate::progress::ProgressWriter::new(BufWriter::new(file), format!("write {}", display_name(path)));
    // A file on disk is read by the next build step and shipped as a release, so
    // RDF/XML written to one always gets the full-fidelity bytes — there is no
    // build in which a file should differ from the artefact shape a release
    // carries.
    PENDING_MARKERS.with(|c| *c.borrow_mut() = None);
    if let Err(refused) = write_file(model, &mut pw, fmt) {
        // The part of a document ahead of a character it cannot hold is no document, and
        // no more is the empty file of an ontology that has no OBO document.
        let is_file = std::fs::symlink_metadata(path).is_ok_and(|found| found.is_file());
        let is_no_obo = fmt == Format::Obo && !crate::emulation::Behaviour::OboRefusedIsEmpty.is_reproduced();
        if is_file && (is_no_obo || refused.downcast_ref().is_some_and(xml_characters::is_refusal)) {
            let _ = std::fs::remove_file(path);
        }
        return Err(refused.context(format!("writing {}", path.display())));
    }
    pw.finish().with_context(|| format!("writing {}", path.display()))?;
    // The companion, once the bytes it describes are on disk. Its fingerprint is
    // over those bytes, so anything that rewrites this path afterwards — another
    // owlmake step, ROBOT, a shell redirect — withdraws it automatically.
    if let Some(mk) = PENDING_MARKERS.with(|c| c.borrow_mut().take()) {
        match std::fs::read(path) {
            Ok(bytes) => ofncache::write(path, &bytes, &mk),
            // Unreadable straight after writing it: no companion, so the next
            // read of this file misses the cache rather than trusting a guess.
            Err(_) => {}
        }
    }
    Ok(())
}

/// Hand on the model's RDF graph, which is what a query reads: the statements the
/// RDF rendering of the model makes, in order, each blank node under its number
/// ([`rdf_graph`]), some at a time.
///
/// The model is lent for it, and holds what it held once this returns: a copy
/// would be as large as the ontology, at the moment the most else is in memory.
pub fn statements(model: &mut Model, to: &mut dyn FnMut(Vec<rdf_graph::Statement>)) {
    let normalized = Normalized::normalize(model);
    let held = lone_members::of_statements(model).map(|ont| std::mem::replace(&mut model.ont, ont));
    owlrdf::key_untyped_literals_as(model);
    genid::statements(model, to);
    if let Some(ont) = held {
        model.ont = ont;
    }
    normalized.undo(model);
}

/// Build a `CmOnto` view for the XML/functional writers WITHOUT emptying the
/// model. It CLONES rather than moving: `SetOntology → ComponentMappedOntology`
/// is lossless (the writers see every axiom), but the reverse
/// `ComponentMappedOntology → SetOntology` a move-based restore needs
/// DROPS a `Declaration(NamedIndividual)` that is also named in a
/// `DifferentIndividuals` axiom — silently stripping those individuals from the
/// model (and any file written afterwards). Cloning leaves `model.ont`
/// untouched, so the model is exactly as it was; [`restore_cm`] is a no-op.
/// (Components are `Rc`-shared, so the clone is a pointer copy, not a deep copy.)
fn take_cm(model: &mut Model) -> CmOnto {
    model.ont.clone().into()
}

/// No-op: [`take_cm`] cloned, so the model was never emptied.
fn restore_cm(_model: &mut Model, _cm: CmOnto) {}

/// Serialize from a shared `&Model` by cloning into a scratch model first. Used
/// by the internal buffer-serialization paths (turtle/rename round-trips) that
/// only hold an immutable borrow. Like [`write_to`] it selects
/// [`RdfXmlWriter::Horned`], so both are for buffers owlmake parses straight back
/// itself; a file is written by [`save_as`], which selects the full-fidelity
/// RDF/XML writer instead.
pub fn write_to_ref<W: Write>(model: &Model, writer: W, fmt: Format) -> Result<()> {
    let mut tmp = Model::from_parts(model.ont.clone(), crate::model::clone_prefixes(&model.prefixes));
    tmp.obo_structure_check = model.obo_structure_check;
    tmp.obo_axioms_labelled = model.obo_axioms_labelled;
    tmp.obo_drop_untranslatable = model.obo_drop_untranslatable;
    tmp.made_of_one = model.made_of_one.clone();
    tmp.plain_literals_typed = model.plain_literals_typed;
    write_to_with(&mut tmp, writer, fmt, RdfXmlWriter::Horned)
}

/// FNV-1a over a `ce_sig` string. Stable across builds (unlike the default
/// hasher), which matters because these values are written into a companion file
/// ([`ofncache`]) and read back by another process.
pub fn anon_sig_hash(sig: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in sig.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

thread_local! {
    /// Shared-blank-node signatures from the most recent RDF/XML write, so the OFN
    /// cache written straight afterwards can carry them forward.
    static LAST_SHARED_ANON: std::cell::RefCell<
        std::collections::HashMap<String, std::collections::HashSet<u64>>,
    > = std::cell::RefCell::new(std::collections::HashMap::new());
}

#[allow(dead_code)]
fn last_shared_anon_removed(
) -> std::collections::HashMap<String, std::collections::HashSet<u64>> {
    LAST_SHARED_ANON.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Serialize `model` of the given format to any writer. The XML formats borrow
/// the model's components by moving them through a `CmOnto` and back, so this
/// needs `&mut Model`; it is value-preserving across the call.
pub fn write_to<W: Write>(model: &mut Model, writer: W, fmt: Format) -> Result<()> {
    write_to_with(model, writer, fmt, RdfXmlWriter::Horned)
}

/// Which RDF/XML serializer a write uses. This is a property of the write's
/// DESTINATION, not ambient state: a file is read by the next build step and
/// shipped as a release, so it gets the full-fidelity bytes, and so does the
/// graph a query reads ([`rendering`]), which is what a file states; a buffer
/// owlmake parses straight back for the axioms alone (a rename's round trip, in
/// `write_to_ref`) only has to be valid RDF.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RdfXmlWriter {
    /// horned-owl's `pretty_rdf` — valid RDF/XML, for internal transport.
    Horned,
    /// owlrdf.rs — the exact RDF/XML layout a released artefact carries, for files.
    Owlapi,
}

/// Write `model` as a file states it: RDF/XML in its full-fidelity layout, and a
/// document of either XML format with its namespaces as entities where the run
/// asks for them.
///
/// A document of an XML format that would hold a character XML has not is refused: there is
/// no way to write it.
fn write_file<W: Write>(model: &mut Model, writer: W, fmt: Format) -> Result<()> {
    if matches!(fmt, Format::RdfXml | Format::OwlXml) && !Behaviour::XmlHoldsAnyCharacter.is_reproduced() {
        return write_document(model, xml_characters::Checked(writer), fmt);
    }
    write_document(model, writer, fmt)
}

fn write_document<W: Write>(model: &mut Model, mut writer: W, fmt: Format) -> Result<()> {
    if !run_options().xml_entities || !matches!(fmt, Format::RdfXml | Format::OwlXml) {
        return write_to_with(model, writer, fmt, RdfXmlWriter::Owlapi);
    }
    let mut document: Vec<u8> = Vec::new();
    write_to_with(model, &mut document, fmt, RdfXmlWriter::Owlapi)?;
    xml_entities::write(&String::from_utf8(document)?, &mut writer)?;
    Ok(())
}

fn write_to_with<W: Write>(
    model: &mut Model,
    mut writer: W,
    fmt: Format,
    rdfxml: RdfXmlWriter,
) -> Result<()> {
    let _profile = owlrdf::in_the_profile_of(model);
    // An ontology that holds what its imports lent it is written with it, and
    // states none of the imports that content stands for.
    if std::mem::take(&mut model.closure_lent) {
        use horned_owl::model::MutableOntology;
        let imports = model.drop_imports();
        let written = write_to_with(model, writer, fmt, rdfxml);
        for import in imports {
            model.ont.insert(import);
        }
        model.closure_lent = true;
        return written;
    }
    // An axiom about a set of one is stated with its member twice, where the syntax has no
    // set of one.
    let stated = match fmt {
        Format::RdfXml | Format::Turtle => lone_members::of_statements(model),
        Format::Functional | Format::Manchester | Format::Obo => lone_members::of_axioms(model),
        Format::OwlXml | Format::OboGraph | Format::NTriples => None,
    };
    if let Some(ont) = stated {
        let held = std::mem::replace(&mut model.ont, ont);
        let written = write_to_with(model, writer, fmt, rdfxml);
        model.ont = held;
        return written;
    }
    if let Some((ont, message)) = addresses::in_a_document(&model.ont, fmt) {
        status!("WARN: {message}");
        let held = std::mem::replace(&mut model.ont, ont);
        let written = write_to_with(model, writer, fmt, rdfxml);
        model.ont = held;
        return written;
    }
    match fmt {
        Format::RdfXml if rdfxml == RdfXmlWriter::Owlapi => {
            // An axiom the layout cannot state sends the whole document through
            // the general writer, so it is never written without one.
            let unstated = crate::io::owlrdf::try_save(model, &mut writer)?;
            if unstated.is_empty() {
                return Ok(());
            }
            crate::io::owlrdf::warn_unstated("RDF/XML", &unstated);
            return write_to_with(model, writer, fmt, RdfXmlWriter::Horned);
        }
        Format::RdfXml => {
            // Declare every document prefix on `rdf:RDF`, so a re-reader recovers
            // the same `idspace:` set (e.g. `terms:` for dc/terms/, not the injected
            // `dcterms:`). Prefer the scanned `idspaces` (the source's own `xmlns:`
            // bindings) over `model.prefixes` (which carries owlmake's default
            // `dcterms`/`obo`/… injections).
            let doc_prefixes: PrefixMapping = if !model.idspaces.is_empty() {
                let mut pm = PrefixMapping::default();
                for (p, ns) in &model.idspaces {
                    let _ = pm.add_prefix(p, ns);
                }
                pm
            } else {
                crate::model::clone_prefixes(&model.prefixes)
            };
            let doc_prefixes = xml_legal_prefixes(&doc_prefixes);
            let cm = take_cm(model);
            let r = horned_owl::io::rdf::writer::write(&mut writer, &cm, Some(&doc_prefixes))
                .map(|_| ())
                .map_err(|e| anyhow::anyhow!("RDF/XML write error: {e}"));
            restore_cm(model, cm);
            r?;
        }
        Format::OwlXml => {
            let prefixes = addresses::of_prefixes(written_prefixes(model), fmt);
            owx::save(model, &prefixes, &mut writer)?;
        }
        Format::Functional => {
            // Hand the writer the document's OWN prefixes, in document order: a
            // functional document declares every prefix it has and abbreviates by
            // longest valid match. The writer falls back to a full <IRI> for any IRI
            // no declared prefix can validly abbreviate, so passing all prefixes
            // always round-trips.
            let document = format_prefixes(model);
            // A saved prefix format always binds the DEFAULT prefix to the ontology
            // IRI plus `#`, so every functional file opens `Prefix(:=<…#>)`.
            // owlmake's own DOSDP modules are anonymous ontologies, so they carry no
            // `:`; without this the released `patterns/definitions.owl` — merged
            // from them and then annotated with an ontology IRI — loses its first
            // line.
            let default_ns = prefixes_default_ns(model, &document);
            let prefixes = ofn_prefix_block(&document, default_ns.as_deref());
            let labels = comment_labels(model);
            if let Ok(dbg) = std::env::var("OM_BANNER_DEBUG") {
                eprintln!(
                    "[banner-write] docs={} labels={} {dbg}={:?}",
                    model.banner_docs.len(),
                    labels.len(),
                    labels.get(&dbg)
                );
            }
            let labels_opt = if labels.is_empty() { None } else { Some(&labels) };
            // Imports whose order the document is to keep come first; the others
            // follow in the order of their IRIs, namespace before local name.
            let mut order = model.imports();
            order.sort_by(|a, b| natural_order::iri_cmp(a, b));
            order.splice(..0, model.import_order.iter().cloned());
            // Carry the RDF/XML document prefixes (the verbatim input xmlns, incl.
            // unused ones like `its`/`swrl`) to the command a build hands this file
            // to. The owlrdf writer builds its xmlns block from
            // `model.rdf_prefixes`, which is only populated when reading RDF/XML
            // directly; without this, the hand-over in OFN loses them. What the
            // syntax cannot say does NOT go into the document. It is collected here
            // and put in a companion file by `save_as`, which has the path and the
            // finished bytes.
            if ofn_cache() {
                // The prefixes this write adds (`--add-prefixes`) are declared by
                // the document like its own, and whatever reads it back takes them
                // as its own: the lists the companion carries hold them too.
                let mut mk = ofncache::Markers {
                    syntax: Some(model.syntax.unwrap_or(Format::RdfXml)).filter(|syntax| *syntax != Format::Functional),
                    prefixes_cleared: model.format_prefixes_cleared,
                    imports_unread: model.imports_unread,
                    strings_typed: model.plain_literals_typed,
                    counts: KEEPS_NUMBERS.get().then(Counts::now),
                    opened: model.opened.clone(),
                    rdf_prefixes: with_added_prefixes(&model.rdf_prefixes, &model.added_prefixes, |_| true),
                    explicit_prefixes: model.explicit_prefixes.clone(),
                    idspaces: with_added_prefixes(&model.idspaces, &model.added_prefixes, idspace_namespace),
                    ..Default::default()
                };
                // Precedence: an explicit `shared_anon` wins, else whatever the
                // RDF/XML write this cache stands in for recorded on the model.
                let shared_anon = if model.shared_anon.is_empty() {
                    model.rdf_shared_anon.clone()
                } else {
                    model.shared_anon.clone()
                };
                mk.anonshare = shared_anon.into_iter().collect();
                mk.sharedowner = model.owl_shared_owners.clone().into_iter().collect();
                mk.made_of_one = lone_members::made(model);
                if let Some(closure) = model.imports_closure.as_ref().filter(|closure| closure.outlives_imports) {
                    mk.closure = closure.documents.clone();
                }
                // The labels of what the ontology imported, or was made from, are out of
                // reach of the command once it imports nothing.
                if model.banner_docs.len() > 1 && order.is_empty() || !model.banner_labels.is_empty() {
                    mk.labels = crate::cmd::closure_doc_labels(model);
                }
                PENDING_MARKERS.with(|c| *c.borrow_mut() = Some(mk));
            }
            // The entities the document declares although the ontology does
            // not, the same ones an OWL/XML document declares. A file one
            // command of a build hands another declares none of them: it stands
            // for the ontology, and a check of what the ontology leaves
            // undeclared reads it.
            let (undeclared, leading) = if ofn_cache() {
                (Vec::new(), Vec::new())
            } else {
                let signature = entities::signature(model);
                let stated = model.ont.iter().filter_map(|ac| entities::declaration(&ac.component));
                let leading = entities::leading_entities(&signature, stated);
                (entities::missing_among(model, signature), leading)
            };
            let spelled = model.owlapi_456.then(|| lexical_literals::stand_in(&model.ont, &prefixes));
            let bare = headings::bare(&model.ont, &undeclared, &prefixes);
            let handed_on = if ofn_cache() {
                let typed = crate::strings::handed_on(&model.ont);
                lone_members::handed_on(typed.as_ref().unwrap_or(&model.ont)).or(typed)
            } else {
                None
            };
            let ont = match (&spelled, handed_on) {
                (Some((ont, _)), _) => ont.clone(),
                (None, Some(ont)) => ont,
                (None, None) => model.ont.clone(),
            };
            let mut document: Vec<u8> = Vec::new();
            let respelled = spelled.is_some() || !bare.is_empty();
            let to: &mut dyn Write = if respelled { &mut document } else { &mut writer };
            // Which class this document's untyped literals take, which decides where
            // they sort against `xsd:anyURI` — see `Model::plain_literals_typed`.
            // Set per WRITE, from the model, the same way `owlrdf` does it.
            horned_owl::io::ofn::writer::set_plain_literals_typed(model.plain_literals_typed);
            owlfunc::write_document(to, ont, &model.stated_order, &prefixes, labels_opt, Some(order.as_slice()), Some(&undeclared), &leading)?;
            if respelled {
                let mut document = String::from_utf8(document)?;
                if let Some((_, spelling)) = spelled {
                    document = lexical_literals::without_header_datatypes(&model.ont, spelling.spell(&document));
                }
                if !bare.is_empty() {
                    document = headings::shorten(&document, &bare);
                }
                writer.write_all(document.as_bytes())?;
            }
        }
        Format::Obo => obo::save(model, &mut writer)?,
        Format::OboGraph => {
            let imports = closure_documents(model, "the closure's graphs cannot be written")?;
            obograph::save_closure(model, &imports, &mut writer)?
        }
        Format::Manchester => {
            let prefixes = addresses::of_prefixes(written_prefixes(model), fmt);
            manchester_write::save(model, &prefixes, &mut writer)?
        }
        Format::Turtle => {
            let prefixes = addresses::of_prefixes(written_prefixes(model), fmt);
            owlapi_ttl::save(model, &prefixes, &mut writer)?
        }
        Format::NTriples => turtle::save_ntriples(model, &mut writer)?,
    }
    Ok(())
}

/// The `Prefix(p:=<ns>)` declarations a Functional document makes for itself, in
/// declaration order, the default (`Prefix(:=<…>)`) among them: a file whose only
/// declaration is the default is still a file that declares prefixes. White space
/// may stand between the parts of a declaration, as anywhere in the syntax.
fn document_ofn_prefixes(text: &str) -> Vec<(String, String)> {
    static DECLARATION: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let declaration = DECLARATION.get_or_init(|| {
        regex::Regex::new(r#"Prefix\s*\(\s*([^\s="()<>@^]*):\s*=\s*<([^>]*)>\s*\)"#).expect("prefix declaration")
    });
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        // Prefix declarations form the document's head; the first axiom ends them.
        if line.starts_with("Ontology") {
            break;
        }
        if line.starts_with('#') {
            continue;
        }
        for decl in declaration.captures_iter(line) {
            let (name, iri) = (&decl[1], &decl[2]);
            if !iri.is_empty() {
                out.push((name.to_string(), iri.to_string()));
            }
        }
    }
    out
}

/// The IRIs a Functional document's `Import(…)` statements name, in document
/// order. They stand at the head of the ontology, after its IRI and version
/// IRI: the first thing there that is not one ends them.
fn functional_imports(text: &str) -> Vec<String> {
    /// The next token of `text` and what follows it: a parenthesis, an
    /// `<IRI>`, or a run of anything else.
    fn token(text: &str) -> Option<(&str, &str)> {
        let mut text = text.trim_start();
        while let Some(comment) = text.strip_prefix('#') {
            text = comment.split_once('\n')?.1.trim_start();
        }
        let end = match text.chars().next()? {
            '(' | ')' => 1,
            '<' => text.find('>')? + 1,
            _ => text.find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<')).unwrap_or(text.len()),
        };
        Some(text.split_at(end))
    }
    let iri = |name: &str, prefixes: &[(String, String)]| match name.strip_prefix('<') {
        Some(iri) => Some(iri.trim_end_matches('>').to_string()),
        None => {
            let (prefix, local) = name.split_once(':')?;
            let (_, ns) = prefixes.iter().rev().find(|(p, _)| p == prefix)?;
            Some(format!("{ns}{local}"))
        }
    };
    let mut imports = Vec::new();
    let mut prefixes = None;
    let mut rest = text;
    let mut in_ontology = false;
    while let Some((word, after)) = token(rest) {
        rest = after;
        if !in_ontology {
            in_ontology = word == "Ontology";
            continue;
        }
        match word {
            "Import" => {
                let Some(("(", after)) = token(rest) else { break };
                let Some((name, after)) = token(after) else { break };
                let Some((")", after)) = token(after) else { break };
                imports.extend(iri(name, prefixes.get_or_insert_with(|| document_ofn_prefixes(text))));
                rest = after;
            }
            "(" => {}
            _ if word.starts_with('<') || word.contains(':') => {}
            _ => break,
        }
    }
    imports
}

/// `Prefix(...)` declarations for the standard namespaces (`rdf`, `rdfs`, `xsd`,
/// `owl`) not already bound in `text`, so a functional-syntax document that uses
/// them without declaring them still parses. They stand on one line, ahead of the
/// document's first, so that each line has the number it has there.
fn standard_prefix_prelude(text: &str) -> String {
    const STD: [(&str, &str); 4] = [
        ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
        ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
        ("xsd", "http://www.w3.org/2001/XMLSchema#"),
        ("owl", "http://www.w3.org/2002/07/owl#"),
    ];
    let mut out = String::new();
    for (p, ns) in STD {
        // Already declared if its namespace IRI appears in any Prefix(...) line.
        if !text.contains(&format!("<{ns}>")) {
            out.push_str(&format!("Prefix({p}:=<{ns}>) "));
        }
    }
    out
}

/// Build the fixed prefix map owlmake gives a module it has just built from
/// scratch — a DOSDP pattern file, the merged `patterns/definitions.owl`, an
/// extracted import module: the default `:` prefix bound to the ontology IRI
/// ([`with_terminating_hash`]), then `owl`, `rdf`, `xml`, `xsd`, `rdfs`.
/// Nothing else — OBO CURIEs like `obo:` are deliberately absent so entity IRIs
/// render as full `<IRI>`, which is the shape released pattern and module files
/// carry. A functional document that
/// came off disk is not this case: it declares its own prefixes, which
/// `document_ofn_prefixes` reads back and the write path passes through unchanged.
/// The horned-owl writer emits these in this canonical order and uses them (only
/// them) for abbreviation, so the sole CURIEs that appear are `rdfs:label` and
/// `owl:versionInfo`.
///
/// The `:` prefix is dropped if any IRI in the ontology falls under the
/// ontology-self namespace but would abbreviate to an illegal CURIE local part
/// (e.g. one containing `/`), so output always round-trips.
pub fn robot_ofn_prefixes(model: &Model) -> PrefixMapping {
    use horned_owl::visitor::immutable::{entity::IRIExtract, Walk};

    let mut out = PrefixMapping::default();

    // Default `:`: keep the ontology's own default prefix if it declared one (a
    // load/convert round-trip preserves it); otherwise synthesize it from the
    // ontology IRI ([`with_terminating_hash`]), which is what a freshly built
    // pattern module gets.
    let mut self_ns: Option<String> = model
        .prefixes
        .mappings()
        .find(|(name, _)| name.is_empty())
        .map(|(_, ns)| ns.clone());
    if self_ns.is_none() {
        for ac in model.ont.iter() {
            if let horned_owl::model::Component::OntologyID(id) = &ac.component {
                if let Some(iri) = &id.iri {
                    self_ns = Some(with_terminating_hash(iri.as_ref()));
                }
                break;
            }
        }
    }
    if let Some(ns) = &self_ns {
        let mut walk = Walk::new(IRIExtract::default());
        walk.set_ontology(&model.ont);
        let safe = walk
            .into_visit()
            .into_set()
            .into_iter()
            .map(|i| i.as_ref().to_string())
            .filter(|iri| iri.starts_with(ns.as_str()))
            .all(|iri| is_valid_curie_local(&iri[ns.len()..]));
        if safe {
            let _ = out.add_prefix("", ns);
        }
    }

    let _ = out.add_prefix("owl", "http://www.w3.org/2002/07/owl#");
    let _ = out.add_prefix("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#");
    let _ = out.add_prefix("xml", "http://www.w3.org/XML/1998/namespace");
    let _ = out.add_prefix("xsd", "http://www.w3.org/2001/XMLSchema#");
    let _ = out.add_prefix("rdfs", "http://www.w3.org/2000/01/rdf-schema#");
    out
}

thread_local! {
    /// Whether the Functional writer is currently producing a file one command of
    /// a build hands another (rather than a document a step or a caller names),
    /// whose source state goes in a companion. Set by [`save_as`].
    static OFN_CACHE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn ofn_cache() -> bool {
    OFN_CACHE.with(|c| c.get())
}

thread_local! {
    /// The file currently being written, for `OM_MODEL_DEBUG` (see
    /// [`crate::io::owlrdf::try_save`]). Set by [`save_as`].
    static OUT_NAME: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

thread_local! {
    /// The cache state the Functional writer collected for the document it is
    /// writing, waiting for [`save_as`] to put it in the companion file. The
    /// writer streams to a generic sink and has no path; the companion needs
    /// one, and needs the finished bytes to fingerprint.
    static PENDING_MARKERS: std::cell::RefCell<Option<ofncache::Markers>> =
        const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// The file currently being READ, so the Functional reader can look for its
    /// companion. Set by [`as_document`]; empty for input that has no path of
    /// its own (an IRI, a pipe).
    static IN_PATH: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// The path of the document being read, when it has one.
fn in_path() -> Option<std::path::PathBuf> {
    IN_PATH.with(|c| c.borrow().clone())
}

thread_local! {
    /// The IRI of the document currently being read when it was fetched by IRI
    /// rather than read from a file. Set by [`as_document`].
    static IN_IRI: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Read a document as the one being read, from the file `path` or fetched by
/// `iri`. An import is read in the middle of the document that names it, which
/// is the one being read again after it.
fn as_document<T>(path: Option<std::path::PathBuf>, iri: Option<String>, read: impl FnOnce() -> T) -> T {
    let outer = (IN_PATH.replace(path), IN_IRI.replace(iri));
    let read = read();
    IN_PATH.set(outer.0);
    IN_IRI.set(outer.1);
    read
}

/// The IRI of the document being read, which its relative IRIs resolve
/// against when it states no base of its own: the IRI it was fetched by, or
/// its file's IRI.
pub(crate) fn document_iri() -> Option<String> {
    IN_IRI.with(|c| c.borrow().clone()).or_else(|| in_path().and_then(|p| file_iri(&p)))
}

/// The IRI of the file at `path`: `file:` and the path made absolute against
/// the working directory as written, `.` and `..` included, with repeated and
/// trailing separators dropped and every character a URI path cannot hold
/// percent-escaped.
pub(crate) fn file_iri(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let joined = if text.starts_with('/') {
        text.to_string()
    } else {
        format!("{}/{text}", std::env::current_dir().ok()?.to_str()?)
    };
    let mut absolute = String::with_capacity(joined.len());
    for c in joined.chars() {
        if !(c == '/' && absolute.ends_with('/')) {
            absolute.push(c);
        }
    }
    if absolute.len() > 1 && absolute.ends_with('/') {
        absolute.pop();
    }
    let mut iri = String::from("file:");
    for c in absolute.chars() {
        let legal = c.is_ascii_alphanumeric()
            || "-_.!~*'();:@&=+$,/".contains(c)
            || (!c.is_ascii() && !c.is_control() && !c.is_whitespace());
        if legal {
            iri.push(c);
        } else {
            let mut utf8 = [0u8; 4];
            for b in c.encode_utf8(&mut utf8).bytes() {
                iri.push_str(&format!("%{b:02X}"));
            }
        }
    }
    Some(iri)
}

/// The name of the file being written, for diagnostics.
pub(crate) fn out_name() -> String {
    OUT_NAME.with(|c| c.borrow().clone())
}

/// The labels the comments of a functional-syntax document name its entities by.
pub(crate) fn comment_labels(model: &Model) -> std::collections::HashMap<String, String> {
    // A document merged in after the pipeline opened is one more the banners draw
    // from, so the labels are settled now, under the identity the document is
    // written with.
    if model.banner_docs.is_empty() && model.banner_labels.is_empty() {
        crate::cmd::rdfs_labels(model)
    } else {
        crate::cmd::closure_labels(model)
    }
}

/// The default (`:`) namespace a functional-syntax write binds: the ontology IRI
/// plus `#`, unless the document already binds one or is written with another.
///
/// Under the OWL API 4.5.6 profile ([`Model::owlapi_456`]) an RDF/XML or OWL/XML
/// source binds one, and it is written as the source states it: the `xmlns` of the
/// first, the base of the second, whatever `Prefix` it has with no name.
fn prefixes_default_ns(model: &Model, document: &PrefixMapping) -> Option<String> {
    if model.default_namespace.is_some() {
        return model.default_namespace.clone();
    }
    if model.owlapi_456 && !model.format_is_new {
        if let Some(stated) = model.document_base.as_ref().or(model.declared_default.as_ref()) {
            return Some(stated.clone());
        }
    }
    if document.mappings().any(|(p, _)| p.is_empty()) {
        return None;
    }
    crate::cmd::merge::ontology_iri(model).map(|iri| default_namespace(model, &iri))
}

/// The namespace an ontology IRI gives the default prefix: the IRI itself when
/// it ends in `/` or `#` or holds a `#` anywhere, and the IRI with `#` appended
/// otherwise.
pub(crate) fn with_terminating_hash(iri: &str) -> String {
    if iri.ends_with('/') || iri.contains('#') {
        iri.to_string()
    } else {
        format!("{iri}#")
    }
}

/// The namespace a document of `model` binds the default prefix to for an ontology
/// called `iri` ([`with_terminating_hash`]). Under the OWL API 4.5.6 profile
/// ([`Model::owlapi_456`]) only an IRI that ends in `/` or `#` has none appended.
pub(crate) fn default_namespace(model: &Model, iri: &str) -> String {
    if model.owlapi_456 && !iri.ends_with(['/', '#']) {
        format!("{iri}#")
    } else {
        with_terminating_hash(iri)
    }
}

/// The `Prefix(…)` block of a functional-syntax document, in the order such a
/// document carries it.
///
/// The block is keyed on the prefix name INCLUDING its colon and ordered by length
/// first, then lexicographically, both in UTF-16 code units. owl/rdfs/rdf/xsd/xml are seeded and the
/// document's own prefixes are copied over the top, so a document that rebinds
/// `xml:` wins and one that binds none of the five still declares all five.
///
/// So `Prefix(:=…)` leads (one character), the four-character names follow in
/// alphabetical order, and a long name is last. EFO's `components/gwas_import.owl`
/// is a Turtle graph a CONSTRUCT produced, and its block ends
/// `Prefix(oboInOwl:=…)` then `Prefix(gwas_trait:=…)`.
pub(crate) fn ofn_prefix_block(document: &PrefixMapping, default_ns: Option<&str>) -> PrefixMapping {
    let mut by_name: BTreeMap<(usize, Vec<u16>), (String, String)> = BTreeMap::new();
    let mut put = |name: &str, ns: &str| {
        let key: Vec<u16> = name.encode_utf16().chain([u16::from(b':')]).collect();
        by_name.insert((key.len(), key), (name.to_string(), ns.to_string()));
    };
    for (p, ns) in [
        ("owl", "http://www.w3.org/2002/07/owl#"),
        ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
        ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
        ("xsd", "http://www.w3.org/2001/XMLSchema#"),
        ("xml", "http://www.w3.org/XML/1998/namespace"),
    ] {
        put(p, ns);
    }
    for (p, ns) in document.mappings() {
        put(p, ns);
    }
    if let Some(ns) = default_ns {
        put("", ns);
    }
    let mut out = PrefixMapping::default();
    for (name, ns) in by_name.values() {
        let _ = out.add_prefix(name, ns.as_str());
    }
    out
}

/// The prefix map a functional-syntax save of an RDF/XML-sourced ontology declares:
/// the input format's prefixes are copied onto the output format, so it is the five
/// predefined bindings plus every `xmlns:` the document declared.
///
/// That is NOT owlmake's `default_prefixes()`, which is the map the OBO and
/// RDF/XML writers need. Using it here declares `dc`/`terms` a document never
/// mentions and drops the ones it does use: `convert -i ro.owl -f ofn` has to
/// write `skos:narrowMatch`, `foaf:homepage` and `cito:citesAsAuthority` as
/// CURIEs, not in full.
fn rdfxml_format_prefixes(model: &Model) -> PrefixMapping {
    let mut out = PrefixMapping::default();
    for (p, ns) in BUILTIN_PREFIXES {
        let _ = out.add_prefix(p, ns);
    }
    for (p, ns) in &model.rdf_prefixes {
        // NOT the default: whatever `:` the input bound is overwritten — with
        // nothing at all when the ontology is anonymous. `prefixes_default_ns`
        // supplies the output's own. The document owltools writes keeps it.
        if p.is_empty() && !model.owlapi_456 {
            continue;
        }
        let _ = out.add_prefix(p, ns);
    }
    // `--add-prefixes` is applied to the output format AFTER the input's own are
    // copied across, so every prefix it names lands in the output whatever the
    // input declared. MONDO's `tmp/mondo.owl.ofn` is `convert --add-prefixes
    // config/prefixes.jsonld -f ofn` over an RDF/XML input, and opens with all
    // 27 of them.
    for (p, ns) in &model.explicit_prefixes {
        let _ = out.add_prefix(p, ns);
    }
    out
}

/// A document's own prefix bindings, `declared`, as they stand once the document
/// also declares `added`: each added name replaces the binding it had, and the
/// added prefixes whose namespace `keep` accepts follow the document's own.
///
/// An empty list stays empty: a companion that names no prefixes leaves its
/// reader to take them from the document, which declares the added ones.
fn with_added_prefixes(
    declared: &[(String, String)],
    added: &[(String, String)],
    keep: impl Fn(&str) -> bool,
) -> Vec<(String, String)> {
    if declared.is_empty() {
        return Vec::new();
    }
    declared
        .iter()
        .filter(|(p, _)| !added.iter().any(|(a, _)| a == p))
        .chain(added.iter().filter(|(_, ns)| keep(ns)))
        .cloned()
        .collect()
}

/// The bindings every document has, whether or not its source declares them.
const BUILTIN_PREFIXES: [(&str, &str); 5] = [
    ("owl", "http://www.w3.org/2002/07/owl#"),
    ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ("xml", "http://www.w3.org/XML/1998/namespace"),
    ("xsd", "http://www.w3.org/2001/XMLSchema#"),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
];

/// The prefixes a prefix-format document — functional syntax, OWL/XML,
/// Manchester — carries over from its source: the source document's own
/// bindings over the five built-in ones, then every prefix the command line
/// adds (`Model::added_prefixes`), a later binding of a name replacing an
/// earlier one.
fn format_prefixes(model: &Model) -> PrefixMapping {
    let mut pm = if model.format_prefixes_cleared {
        default_ofn_prefixes(model)
    } else if !model.rdf_prefixes.is_empty() {
        rdfxml_format_prefixes(model)
    } else {
        let mut own = PrefixMapping::default();
        for (p, ns) in BUILTIN_PREFIXES.iter().copied().chain(model.prefixes.mappings().map(|(p, ns)| (p.as_str(), ns.as_str()))) {
            let _ = own.add_prefix(p, ns);
        }
        own
    };
    for (p, ns) in &model.added_prefixes {
        let _ = pm.add_prefix(p, ns);
    }
    pm
}

/// The prefixes an OWL/XML, Manchester or Turtle document declares: the format
/// prefixes without the default (`:`) binding, shortest name first (in UTF-16
/// code units), then in UTF-16 order.
fn written_prefixes(model: &Model) -> Vec<(String, String)> {
    use crate::io::natural_order::str_cmp;
    let utf16_len = |s: &str| s.encode_utf16().count();
    let mut v: Vec<(String, String)> = format_prefixes(model)
        .mappings()
        .filter(|(p, _)| !p.is_empty())
        .map(|(p, ns)| (p.clone(), ns.clone()))
        .collect();
    v.sort_by(|a, b| utf16_len(&a.0).cmp(&utf16_len(&b.0)).then_with(|| str_cmp(&a.0, &b.0)));
    v
}

/// The prefix map for an ontology whose document format carries no prefixes — i.e.
/// one built by `query --update`, which hands the result a fresh ontology (see
/// `Model::format_prefixes_cleared`). All that survives is the default `:` bound to
/// the ontology IRI ([`with_terminating_hash`]), plus the seed set below in its
/// own insertion order.
/// MONDO's `imports/merged_import.owl` ends in three `--update`s and comes out with
/// exactly these six lines and every other IRI written in full.
fn default_ofn_prefixes(model: &Model) -> PrefixMapping {
    let mut out = PrefixMapping::default();
    if let Some(iri) = crate::cmd::merge::ontology_iri(model) {
        let _ = out.add_prefix("", &default_namespace(model, &iri));
    }
    for (p, ns) in BUILTIN_PREFIXES {
        let _ = out.add_prefix(p, ns);
    }
    // What the ontology's own construction bound is declared all the same (see
    // `Model::built_prefixes`).
    for (p, ns) in &model.built_prefixes {
        let _ = out.add_prefix(p, ns);
    }
    out
}

/// Drop prefix bindings XML forbids, so an RDF/XML write is always re-readable.
///
/// XML Names §3 reserves two prefixes: `xml` may be bound only to
/// `http://www.w3.org/XML/1998/namespace`, and `xmlns` may not be bound at all.
/// An OWL prefix map is under no such constraint, and real ontologies carry
/// illegal ones — EFO's `components/gwas_import.owl` declares
/// `Prefix(xml:=<https://www.w3.org/TR/xml#>)`. Emitting that verbatim as an
/// `xmlns:xml` produces a document no parser will take back, owlmake's own rename
/// round-trip included ("the namespace prefix 'xml' cannot be bound to …"), so
/// `mint` over EFO's import closure would fail on it. Dropping the binding costs
/// nothing: `xml:` is implicitly bound in every XML document.
fn xml_legal_prefixes(pm: &PrefixMapping) -> PrefixMapping {
    const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
    let mut out = PrefixMapping::default();
    for (prefix, ns) in pm.mappings() {
        if prefix == "xmlns" || (prefix == "xml" && ns != XML_NS) {
            continue;
        }
        let _ = out.add_prefix(prefix, ns);
    }
    out
}

/// A conservative check that `local` is a legal CURIE local part for the
/// functional-syntax writer: no characters that would break re-parsing.
fn is_valid_curie_local(local: &str) -> bool {
    !local.is_empty()
        && !local.contains('/')
        && !local.contains('#')
        && !local.contains(' ')
        && !local.contains(':')
        && !local.starts_with('-')
        && !local.starts_with('.')
}


#[cfg(test)]
mod coding_tests {
    use super::is_gzip_file;

    /// An answer is a gzip file in its own right by its media type, with or
    /// without the `x-` prefix and parameters, or by the name of the file its
    /// URL names, `.gz` or `.tgz` in any case and whatever query follows.
    #[test]
    fn a_gzip_file_is_known_by_its_media_type_or_its_name() {
        let cases = [
            (Some("application/gzip"), "http://x/a.owl", true),
            (Some("application/x-gzip"), "http://x/a.owl", true),
            (Some("Application/X-GZIP; charset=binary"), "http://x/a.owl", true),
            (Some("application/rdf+xml"), "http://x/a.owl", false),
            (Some("application/rdf+xml"), "http://x/a.owl.gz", true),
            (Some("application/rdf+xml"), "http://x/a.TGZ", true),
            (Some("application/rdf+xml"), "http://x/a.owl.gz?raw=true", true),
            (Some("application/rdf+xml"), "http://x/a.gz/b.owl", false),
            (None, "http://x/a.owl", false),
            (Some("gzip"), "http://x/a.owl", false),
        ];
        for (content_type, url, expected) in cases {
            assert_eq!(is_gzip_file(content_type, url), expected, "{content_type:?} {url}");
        }
    }
}

#[cfg(test)]
mod statements_tests {
    use super::*;

    /// The model as a file of it, or why it cannot be written.
    fn written(model: &mut Model) -> std::result::Result<String, String> {
        let mut out = Vec::new();
        write_to_with(model, &mut out, Format::RdfXml, RdfXmlWriter::Owlapi).map_err(|e| e.to_string())?;
        Ok(String::from_utf8(out).unwrap())
    }

    /// A model lent for its graph holds afterwards what it held before: written
    /// to a file, it gives the file it gives with no graph made of it.
    #[test]
    fn a_model_lent_for_its_graph_comes_back_as_it_was() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11");
        let mut compared = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            if name.contains(".robot.") || !(name.ends_with(".ofn") || name.ends_with(".owl")) {
                continue;
            }
            let read = || {
                reset_anon_counter();
                load(&path)
            };
            let Ok(mut kept) = read() else { continue };
            let kept = written(&mut kept);
            let mut lent = read().unwrap();
            statements(&mut lent, &mut |_| ());
            let lent = written(&mut lent);
            assert_eq!(kept, lent, "{name}");
            compared += 1;
        }
        assert!(compared > 100, "{compared} fixtures compared");
    }

    /// A text and an `xsd:string` that a thing has of one property are written text first,
    /// where the document has a property of two kinds as well: which of the texts states
    /// its datatype is told by the statements that are left once each kind has its own.
    #[test]
    fn a_text_comes_ahead_of_an_xsd_string_beside_a_property_of_two_kinds() {
        let doc = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:ex="http://example.org/"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
    <owl:Ontology rdf:about="http://example.org/o"/>
    <owl:AnnotationProperty rdf:about="http://example.org/note"/>
    <owl:ObjectProperty rdf:about="http://example.org/p"/>
    <owl:DatatypeProperty rdf:about="http://example.org/p"/>
    <owl:Class rdf:about="http://example.org/a">
        <ex:note rdf:datatype="http://www.w3.org/2001/XMLSchema#string">typed one</ex:note>
        <ex:note>plain</ex:note>
        <ex:note rdf:datatype="http://www.w3.org/2001/XMLSchema#string">typed two</ex:note>
        <rdfs:label>label</rdfs:label>
    </owl:Class>
</rdf:RDF>
"#;
        let one_kind = doc.replace("owl:DatatypeProperty", "owl:ObjectProperty");
        for doc in [doc, &one_kind] {
            let written = written(&mut load_bytes(doc.as_bytes().to_vec(), Format::RdfXml).unwrap()).unwrap();
            let at = |text: &str| written.find(&format!(">{text}</ex:note>")).unwrap_or_else(|| panic!("{text}:\n{written}"));
            assert!(at("plain") < at("typed one") && at("typed one") < at("typed two"), "{written}");
        }
    }
}
