//! `kgx transform` — the OBO Graph JSON → KGX TSV export that gives a release its
//! `<ont>_nodes.tsv` / `<ont>_edges.tsv` pair (and the same pair per subset).
//!
//! What it writes depends on the ODK release it writes as ([`crate::emulation`]), and is
//! data-driven once these facts are pinned down:
//!
//! * **The prefix map in force during a transform is the release's**
//!   ([`Prefixes`]), with the `monarch_context` and `obo_context` JSON-LD contexts
//!   beside it. Before ODK 1.7 it has FIVE entries — biolink, owlstar, MONARCH,
//!   MONARCH_NODE and the empty prefix. Contraction is a namespace-prefix match, so
//!   `http://identifiers.org/hgnc/10001` is a full IRI in the output there: no map in
//!   play binds a prefix to that namespace. From ODK 1.7 the map is the context of
//!   the Biolink model, which binds `HGNC` to it.
//! * **A relation is given the predicate the Biolink model maps it to from ODK 1.7**
//!   ([`Predicates`]), so BFO:0000050 is `biolink:part_of`. Before, one that is an
//!   IRI is `biolink:related_to`, whichever it is.
//! * **The category of a term is the element of the Biolink model its OBO namespace
//!   names** ([`Categories`]), so one of `molecular_function` is a
//!   `biolink:MolecularActivity`. Where it names none, eight prefixes have a category of
//!   their own, and every other term is a `biolink:OntologyClass`.
//! * **The annotations of an edge's axiom are columns of their own from ODK 1.7**
//!   ([`edge_annotations`]): its publications, its evidence, who asserted it. Before,
//!   they are one column, `meta`.
//! * **A list is written sorted, each value once, but where it is the first of its
//!   column** ([`Lists`]).
//! * **The node columns are every key the records DECLARE; the edge columns only
//!   the keys that actually occur.** Both are ordered by `order_columns`: a fixed
//!   core order, then the rest sorted. A declared node column survives even when
//!   every value in it is empty.
//! * **An edge's `id` is a fresh `urn:uuid:<uuid4>` per run**, so `_edges.tsv` is
//!   not reproducible: two consecutive runs over the same input differ in that
//!   column and in nothing else. `_nodes.tsv` IS reproducible.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;

use crate::emulation::Behaviour;

/// The prefix map in force during a transform before ODK 1.7 (biolink, owlstar,
/// MONARCH, MONARCH_NODE and the empty prefix).
const RUNTIME_PREFIX_MAP: &str = include_str!("../kgx_data/runtime_prefix_map.json");
/// The prefix map from ODK 1.7: the context of the Biolink model 2.2.5 with those five.
const RUNTIME_PREFIX_MAP_1_7: &str = include_str!("../kgx_data/runtime_prefix_map-1.7.json");
/// The `monarch_context` JSON-LD context, the first fallback map.
const MONARCH_CONTEXT: &str = include_str!("../kgx_data/monarch_context.json");
/// The `obo_context` JSON-LD context, the second fallback map.
const OBO_CONTEXT: &str = include_str!("../kgx_data/obo_context.json");
/// The predicate of each relation that is an IRI, by its CURIE, a line each
/// (`scripts/gen_kgx_fixture.sh`). One the CURIE alone is on is the predicate itself.
/// Before ODK 1.7 those are the elements of the Biolink model, 4.2.2, by their names.
const PREDICATES: &str = include_str!("../kgx_data/predicates-1.6.1.tsv");
/// From ODK 1.7 they are those of 4.4.4, and every identifier the model maps to one.
const PREDICATES_1_7: &str = include_str!("../kgx_data/predicates-1.7.tsv");
/// The category of each element of the Biolink model, a line each: `name`, `alias` or `id`,
/// what names the element, and its category (`scripts/gen_kgx_fixture.sh`). Before ODK 1.7
/// the model is 4.2.2, and from there 4.4.4.
const CATEGORIES: &str = include_str!("../kgx_data/categories-1.6.1.tsv");
const CATEGORIES_1_7: &str = include_str!("../kgx_data/categories-1.7.tsv");

#[derive(ClapArgs)]
pub struct Args {
    /// kgx sub-command. Only `transform` is implemented — it is the only one the
    /// release path runs.
    pub action: String,
    /// Input serialization (`obojson`).
    #[arg(short = 'i', long = "input-format")]
    pub input_format: Option<String>,
    /// Output serialization (`tsv`).
    #[arg(short = 'f', long = "output-format")]
    pub output_format: Option<String>,
    /// Output BASE name: kgx writes `<base>_nodes.tsv` and `<base>_edges.tsv`.
    #[arg(short = 'o', long = "output")]
    pub output: Option<PathBuf>,
    /// Accepted for CLI compatibility; kgx defaults it to `|`.
    #[arg(long = "list-delimiter", default_value = "|")]
    pub list_delimiter: String,
    /// The OBO graphs to transform.
    #[arg(value_name = "INPUTS")]
    pub inputs: Vec<PathBuf>,
}

/// Pipeline entry point. `kgx` reads and writes files itself, so any piped model
/// passes straight through.
pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> Result<Option<crate::model::Model>> {
    run_args(args)?;
    Ok(piped)
}

pub fn run(args: Args) -> Result<()> {
    run_args(&args)
}

/// The command that is run.
pub(crate) const COMMAND: &str = "transform";

fn run_args(args: &Args) -> Result<()> {
    if args.action != COMMAND {
        bail!("kgx: only `{COMMAND}` is implemented (got `{}`)", args.action);
    }
    let fmt = args.input_format.as_deref().unwrap_or("obojson");
    if fmt != "obojson" {
        bail!("kgx transform: only --input-format obojson is implemented (got `{fmt}`)");
    }
    let out_fmt = args.output_format.as_deref().unwrap_or("tsv");
    if out_fmt != "tsv" {
        bail!("kgx transform: only --output-format tsv is implemented (got `{out_fmt}`)");
    }
    let base = args
        .output
        .clone()
        .ok_or_else(|| anyhow::anyhow!("kgx transform: --output <BASE> is required"))?;
    if args.inputs.is_empty() {
        bail!("kgx transform: no input file given");
    }
    transform(&args.inputs, &base, &args.list_delimiter)
}

/// A prefix map, kept as (prefix, namespace) pairs so `contract_uri` can break
/// ties over the whole set.
type Cmap = Vec<(String, String)>;

fn load_map(src: &str) -> Cmap {
    let v: BTreeMap<String, serde_json::Value> = serde_json::from_str(src).unwrap_or_default();
    v.into_iter()
        .filter_map(|(k, val)| val.as_str().map(|s| (k, s.to_string())))
        .collect()
}

/// Contract a URI against the given prefix maps: every prefix whose namespace the
/// URI starts with yields a candidate, and only the SHORTEST candidates survive.
/// Where several tie on length the lexicographically first wins, so the CURIE a
/// URI contracts to is the same on every run.
fn contract_uri(uri: &str, cmaps: &[&Cmap]) -> Option<String> {
    let mut curies: BTreeSet<String> = BTreeSet::new();
    for cmap in cmaps {
        for (k, v) in cmap.iter() {
            if !v.is_empty() && uri.starts_with(v.as_str()) {
                curies.insert(format!("{k}:{}", &uri[v.len()..]));
            }
        }
    }
    let min = curies.iter().map(|c| c.len()).min()?;
    curies.into_iter().find(|c| c.len() == min)
}

/// The part of a CURIE after its prefix, by its length: the shorter, the longer the
/// namespace the prefix stands for.
fn local_len(curie: &str) -> usize {
    curie.split_once(':').map_or(curie, |(_, local)| local).len()
}

struct Prefixes {
    runtime: Cmap,
    fallback: Vec<Cmap>,
    /// Whether a fallback context is asked where the runtime map has an answer, and its
    /// own taken where it is of a longer namespace.
    most_specific: bool,
}

impl Prefixes {
    fn new() -> Self {
        let of_1_7 = !Behaviour::KgxMapsOf1_6_1.is_reproduced();
        Prefixes {
            runtime: load_map(if of_1_7 { RUNTIME_PREFIX_MAP_1_7 } else { RUNTIME_PREFIX_MAP }),
            fallback: vec![load_map(MONARCH_CONTEXT), load_map(OBO_CONTEXT)],
            most_specific: of_1_7,
        }
    }
    /// Contract a URI by the runtime map and the two fallback contexts, or return it
    /// unchanged.
    fn contract(&self, uri: &str) -> String {
        let fallback = || contract_uri(uri, &self.fallback.iter().collect::<Vec<_>>());
        let curie = match contract_uri(uri, &[&self.runtime]) {
            Some(own) if self.most_specific => match fallback() {
                Some(other) if local_len(&other) < local_len(&own) => Some(other),
                _ => Some(own),
            },
            Some(own) => Some(own),
            None => fallback(),
        };
        curie.unwrap_or_else(|| uri.to_string())
    }
}

/// The Biolink predicate of each relation that is an IRI, by its CURIE.
struct Predicates(HashMap<&'static str, &'static str>);

impl Predicates {
    fn new() -> Self {
        let table = if Behaviour::KgxMapsOf1_6_1.is_reproduced() { PREDICATES } else { PREDICATES_1_7 };
        Predicates(table.lines().map(|line| line.split_once('\t').unwrap_or((line, line))).collect())
    }

    fn of(&self, relation: &str) -> &'static str {
        self.0.get(relation).copied().unwrap_or("biolink:related_to")
    }
}

/// A property of a node or an edge.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Property {
    Text(String),
    List(Vec<String>),
    Flag(bool),
}

/// A node or an edge: its properties by their names.
type Record = BTreeMap<String, Property>;

/// See [`EdgeGraph::key`].
type EdgeKey = Vec<(String, Property)>;

fn text(value: impl Into<String>) -> Property {
    Property::Text(value.into())
}

/// Text as a cell holds it: a newline and a tab are spaces.
fn on_one_line(text: &str) -> String {
    text.replace(['\n', '\t'], " ")
}

/// Whether text stands for no value.
fn is_null(text: &str) -> bool {
    matches!(text, "" | " ")
}

/// The properties that hold a list. Some do from the start. Any other is one from the
/// first record that is written with a list there: that list is written as it is, and
/// those of later records sorted, each value once.
struct Lists(BTreeSet<String>);

impl Lists {
    fn new() -> Self {
        let from_the_start = [
            "publications", "qualifiers", "category", "synonym", "same_as", "xrefs", "aggregator_knowledge_source",
            "supporting_data_source", "provided_by",
        ];
        Lists(from_the_start.map(str::to_string).into())
    }

    /// `record` without the properties that have no value. A list with none is there, since
    /// it has a column.
    fn read(&self, record: Record) -> Record {
        let read = |(key, value): (String, Property)| {
            let value = match value {
                Property::Text(text) if is_null(&text) => return None,
                Property::Text(text) => match self.0.contains(&key) {
                    true => Property::List(vec![on_one_line(&text)]),
                    false => Property::Text(on_one_line(&text)),
                },
                Property::List(values) => {
                    let mut values: Vec<_> = values.iter().filter(|v| !is_null(v)).map(|v| on_one_line(v)).collect();
                    if self.0.contains(&key) {
                        values.sort();
                        values.dedup();
                    }
                    Property::List(values)
                }
                flag => flag,
            };
            Some((key, value))
        };
        record.into_iter().filter_map(read).collect()
    }

    /// The cells of `record`, a list joined on `delimiter`. A property with no value has
    /// none, and a flag that is not set.
    fn written(&mut self, record: Record, delimiter: &str) -> Row {
        let cell = |text: &str| match Behaviour::TextsLoseQuotes.is_reproduced() {
            true => text.replace("\\\"", ""),
            false => text.to_string(),
        };
        let mut row = Row::new();
        for (key, value) in self.read(record) {
            let written = match value {
                Property::Text(text) => cell(&text),
                Property::List(values) if values.is_empty() => continue,
                Property::List(values) => {
                    self.0.insert(key.clone());
                    values.iter().map(|v| cell(v)).collect::<Vec<_>>().join(delimiter)
                }
                Property::Flag(true) => "True".to_string(),
                Property::Flag(false) => continue,
            };
            row.insert(key, written);
        }
        row
    }
}

/// The graph built up before exporting, in which two edges between two terms are one where
/// they say the same ([`EdgeGraph::key`]).
///
/// The export order is the graph's: by SUBJECT in node-insertion order, then by object in
/// the order that subject first reached it, then by the edge — not the order the OBO Graph
/// JSON lists the edges in.
#[derive(Default)]
struct EdgeGraph {
    /// EVERY node in insertion order — the JSON nodes first, then each edge's
    /// subject and object as they are first mentioned. Edge export walks this list,
    /// so an edge is emitted at its subject's slot in THIS order, which is not the
    /// same as the order the subjects first appear as subjects: `IAO:0000002` is
    /// only ever a subject, while `BFO:0000054` was already added as some earlier
    /// edge's object.
    node_order: Vec<String>,
    /// Each node's record. One that is there twice has the properties of both, the later
    /// where both have one, and a node only an edge mentions has none.
    nodes: BTreeMap<String, Record>,
    /// Per subject, its objects in insertion order.
    succ: BTreeMap<String, Vec<String>>,
    /// Per (subject, object), the edge keys in insertion order.
    keys: BTreeMap<(String, String), Vec<EdgeKey>>,
    /// Per (subject, object, key), the surviving record.
    edges: BTreeMap<(String, String, EdgeKey), Record>,
}

impl EdgeGraph {
    /// What makes an edge that one and no other: all it says but its `id`, which is a new
    /// one each time, and the file it is from. Where [`Behaviour::RelationsShareAnEdge`],
    /// it is the two terms and the predicate, which is `biolink:related_to` for every
    /// relation the Biolink model does not have.
    fn key(r: &Record) -> EdgeKey {
        let is_part = |name: &str| match Behaviour::RelationsShareAnEdge.is_reproduced() {
            true => name == "predicate",
            false => !matches!(name, "id" | "knowledge_source"),
        };
        r.iter().filter(|(name, _)| is_part(name)).map(|(name, value)| (name.clone(), value.clone())).collect()
    }

    fn add_edge(&mut self, r: Record) {
        let end = |name: &str| match r.get(name) {
            Some(Property::Text(id)) => Some(id.clone()),
            _ => None,
        };
        let (Some(s), Some(_), Some(o)) = (end("subject"), end("predicate"), end("object")) else { return };
        let key = Self::key(&r);
        self.add_node(&s, Record::new());
        self.add_node(&o, Record::new());
        let objs = self.succ.entry(s.clone()).or_default();
        if !objs.contains(&o) {
            objs.push(o.clone());
        }
        let ks = self.keys.entry((s.clone(), o.clone())).or_default();
        if !ks.contains(&key) {
            ks.push(key.clone());
        }
        // Re-adding an edge UPDATES the existing record rather than replacing it, so
        // the survivor keeps any key the newcomer does not set.
        self.edges.entry((s, o, key)).or_default().extend(r);
    }
    /// Add a node, or what `record` says of one that is there.
    fn add_node(&mut self, id: &str, record: Record) {
        if !self.nodes.contains_key(id) {
            self.node_order.push(id.to_string());
        }
        self.nodes.entry(id.to_string()).or_default().extend(record);
    }
    fn edges_in_order(&mut self) -> Vec<Record> {
        let mut out = Vec::new();
        for s in &self.node_order {
            for o in self.succ.get(s).into_iter().flatten() {
                for k in self.keys.get(&(s.clone(), o.clone())).into_iter().flatten() {
                    out.extend(self.edges.remove(&(s.clone(), o.clone(), k.clone())));
                }
            }
        }
        out
    }
}

/// One output record: the cell of each column that has one.
type Row = BTreeMap<String, String>;

/// The TSV column order: the core columns in a fixed order (those that occur),
/// then everything else sorted, then the underscore-prefixed "internal" ones
/// sorted.
fn order_columns(core: &[&str], present: &BTreeSet<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in core {
        if present.contains(*c) {
            out.push((*c).to_string());
        }
    }
    let mut rest: Vec<&String> =
        present.iter().filter(|c| !core.contains(&c.as_str()) && !c.starts_with('_')).collect();
    rest.sort();
    out.extend(rest.into_iter().cloned());
    let mut internal: Vec<&String> =
        present.iter().filter(|c| !core.contains(&c.as_str()) && c.starts_with('_')).collect();
    internal.sort();
    out.extend(internal.into_iter().cloned());
    out
}

/// The Biolink category of each class, slot and type of the model, and of each identifier
/// the model maps to one, which a namespace may name (`scripts/gen_kgx_fixture.sh`).
struct Categories {
    /// Whether the model is the one of ODK 1.7.
    splits_at_every_sign: bool,
    /// By the name of the element.
    names: HashMap<&'static str, &'static str>,
    /// By another name of it.
    aliases: HashMap<&'static str, &'static str>,
    /// By an identifier.
    identifiers: HashMap<&'static str, &'static str>,
    /// By the name of the element, in lower case and with no space or `_`.
    letters: HashMap<String, &'static str>,
}

impl Categories {
    fn new() -> Self {
        let splits_at_every_sign = !Behaviour::KgxMapsOf1_6_1.is_reproduced();
        let table = if splits_at_every_sign { CATEGORIES_1_7 } else { CATEGORIES };
        let mut categories = Categories {
            splits_at_every_sign,
            names: HashMap::new(),
            aliases: HashMap::new(),
            identifiers: HashMap::new(),
            letters: HashMap::new(),
        };
        for line in table.lines() {
            let mut cells = line.split('\t');
            let (Some(kind), Some(key), Some(category)) = (cells.next(), cells.next(), cells.next()) else { continue };
            let by = match kind {
                "name" => {
                    categories.letters.insert(letters(key), category);
                    &mut categories.names
                }
                "alias" => &mut categories.aliases,
                _ => &mut categories.identifiers,
            };
            by.insert(key, category);
        }
        categories
    }

    /// The category of a node: the one its namespace names (`namespace:` of an OBO file,
    /// the last where it has several), and where that names none, the one of the prefix of
    /// its CURIE. A node only an edge mentions is a `biolink:NamedThing`, which `transform`
    /// gives it.
    fn of(&self, curie: &str, namespace: Option<&str>) -> &'static str {
        const NONE: &str = "biolink:OntologyClass";
        let named = namespace.and_then(|name| self.element(name).or_else(|| self.identifiers.get(name).copied()));
        if let Some(category) = named.filter(|category| *category != NONE) {
            return category;
        }
        match curie.split(':').next().unwrap_or("") {
            "HP" => "biolink:PhenotypicFeature",
            "CHEBI" => "biolink:ChemicalSubstance",
            "MONDO" => "biolink:Disease",
            "UBERON" => "biolink:AnatomicalEntity",
            "SO" => "biolink:SequenceFeature",
            "CL" => "biolink:Cell",
            "PR" => "biolink:Protein",
            "NCBITaxon" => "biolink:OrganismTaxon",
            _ => NONE,
        }
    }

    /// The category of the element `name` names: by its name (`biological_process`,
    /// `BiologicalProcess`), by another one (`molecular_function` is a molecular activity),
    /// or by the letters of its name.
    fn element(&self, name: &str) -> Option<&'static str> {
        let words = self.words(name);
        let by_name = self.names.get(words.as_str()).copied();
        by_name
            .or_else(|| self.aliases.get(name).or_else(|| self.aliases.get(words.as_str())).copied())
            .or_else(|| name.contains('_').then(|| self.element(&name.replace('_', " "))).flatten())
            .or_else(|| self.letters.get(&letters(name)).or_else(|| self.letters.get(&letters(&words))).copied())
    }

    /// `name` as the model spells one: words in lower case with a space between them. A
    /// capital that follows a `_` has a second space ahead of it, and so names no element
    /// but by its letters.
    fn words(&self, name: &str) -> String {
        let of_the_model = name.strip_prefix("biolink:").filter(|rest| !rest.is_empty());
        let name = of_the_model.unwrap_or(name);
        if name.contains('_') {
            let at_a_sign = |c: char| match self.splits_at_every_sign {
                true => !c.is_alphanumeric(),
                false => matches!(c, '-' | '_' | '.') || c.is_whitespace(),
            };
            let spaced = name.replace(at_a_sign, " ");
            let spaced = match self.splits_at_every_sign {
                true => {
                    let digits_apart: String = spaced.chars().map(|c| if c.is_ascii_digit() { format!(" {c} ") } else { c.into() }).collect();
                    digits_apart.split_whitespace().collect::<Vec<_>>().join(" ")
                }
                false => spaced,
            };
            let capitals_apart: String = spaced.chars().map(|c| if c.is_ascii_uppercase() { format!(" {c}") } else { c.into() }).collect();
            match self.splits_at_every_sign {
                true => capitals_apart.to_lowercase(),
                false => capitals_apart.trim().to_lowercase(),
            }
        } else if name.contains(' ') && of_the_model.is_none() {
            name.to_string()
        } else {
            from_camel(name)
        }
    }
}

/// `name` in lower case, with no space or `_`.
fn letters(name: &str) -> String {
    name.to_lowercase().replace([' ', '_'], "")
}

/// `BiologicalProcess` as `biological process`: a space ahead of each capital that a small
/// letter follows, and each run of letters that has a small one in lower case.
fn from_camel(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut spaced = String::new();
    for (at, c) in chars.iter().enumerate() {
        if at > 0 && c.is_ascii_uppercase() && chars.get(at + 1).is_some_and(char::is_ascii_lowercase) {
            spaced.push(' ');
        }
        spaced.push(*c);
    }
    let mut out = String::new();
    for word in spaced.split_inclusive(|c: char| !c.is_ascii_alphabetic()) {
        match word.contains(|c: char| c.is_ascii_lowercase()) {
            true => out.push_str(&word.to_ascii_lowercase()),
            false => out.push_str(word),
        }
    }
    out
}

const HAS_OBO_NAMESPACE: &str = "http://www.geneontology.org/formats/oboInOwl#hasOBONamespace";
const SKOS_EXACT_MATCH: &str = "http://www.w3.org/2004/02/skos/core#exactMatch";

/// The columns that lead a node file, in their order.
fn leading_node_columns() -> Vec<&'static str> {
    let mut leading = vec!["id", "category", "name", "description", "xref", "provided_by", "synonym"];
    if !Behaviour::SynonymColumnsInThePlural.is_reproduced() {
        leading.extend(["exact_synonym", "broad_synonym", "narrow_synonym", "related_synonym"]);
    }
    leading
}

fn transform(inputs: &[PathBuf], base: &Path, delim: &str) -> Result<()> {
    let pm = Prefixes::new();
    let predicates = Predicates::new();
    let categories = Categories::new();
    let mut lists = Lists::new();
    let mut graph = EdgeGraph::default();
    let mut node_cols: BTreeSet<String> = BTreeSet::new();
    let mut edge_cols: BTreeSet<String> = BTreeSet::new();

    for input in inputs {
        // The provenance default is the input file's BASENAME.
        let provided_by = input
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| input.display().to_string());
        let text = std::fs::read_to_string(input)
            .with_context(|| format!("reading {}", input.display()))?;
        let doc: serde_json::Value = serde_json::from_str(&text)
            .with_context(|| format!("parsing {} as OBO Graph JSON", input.display()))?;
        let graphs = doc
            .get("graphs")
            .and_then(|g| g.as_array())
            .cloned()
            .unwrap_or_default();
        for g in &graphs {
            for n in g.get("nodes").and_then(|x| x.as_array()).into_iter().flatten() {
                if let Some((id, r)) = read_node(n, &pm, &categories, &provided_by) {
                    // A column stays even when every value in it is empty: a node with any
                    // `synonyms` at all contributes all five synonym properties, so a graph
                    // with only exact synonyms has the other columns too, all blank.
                    let r = lists.read(r);
                    node_cols.extend(r.keys().cloned());
                    graph.add_node(&id, r);
                }
            }
        }
        for g in &graphs {
            for e in g.get("edges").and_then(|x| x.as_array()).into_iter().flatten() {
                if let Some(r) = read_edge(e, &pm, &predicates, &provided_by) {
                    let r = lists.read(r);
                    edge_cols.extend(r.keys().cloned());
                    graph.add_edge(r);
                }
            }
        }
    }

    // The transform is NOT streaming: everything is loaded into an in-memory graph
    // and that graph is exported. Adding an edge whose endpoint is not a node
    // creates the node, and such a node carries only the two defaults —
    // `biolink:NamedThing` as its category and `Graph` as its provenance. They land
    // after every real node, in the order the edges first mention them. MONDO leans
    // on this: `mondo.json` describes far fewer nodes than `mondo_nodes.tsv` has
    // rows.
    let edges = graph.edges_in_order();
    let mut node_rows: Vec<Row> = Vec::new();
    for id in &graph.node_order {
        let mut r = graph.nodes.remove(id).unwrap_or_default();
        for (key, default) in [("category", "biolink:NamedThing"), ("provided_by", "Graph")] {
            r.entry(key.to_string()).or_insert_with(|| text(default));
        }
        r.insert("id".to_string(), text(id));
        node_rows.push(lists.written(r, delim));
    }
    let edge_rows: Vec<Row> = edges.into_iter().map(|r| lists.written(r, delim)).collect();

    let ncols = order_columns(&leading_node_columns(), &node_cols);
    let ecols = order_columns(
        &["id", "subject", "predicate", "object", "category", "relation", "provided_by"],
        &edge_cols,
    );

    write_tsv(&with_suffix(base, "_nodes.tsv"), &ncols, &node_rows)?;
    write_tsv(&with_suffix(base, "_edges.tsv"), &ecols, &edge_rows)?;
    status!(
        "kgx: wrote {} ({} nodes), {} ({} edges)",
        with_suffix(base, "_nodes.tsv").display(),
        node_rows.len(),
        with_suffix(base, "_edges.tsv").display(),
        edge_rows.len()
    );
    Ok(())
}

fn with_suffix(base: &Path, suffix: &str) -> PathBuf {
    let mut s = base.as_os_str().to_string_lossy().to_string();
    s.push_str(suffix);
    PathBuf::from(s)
}

fn write_tsv(path: &Path, cols: &[String], rows: &[Row]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let f = std::fs::File::create(path)
        .with_context(|| format!("creating {}", path.display()))?;
    let mut w = std::io::BufWriter::new(f);
    writeln!(w, "{}", cols.join("\t"))?;
    for r in rows {
        let line: Vec<&str> =
            cols.iter().map(|c| r.get(c).map(String::as_str).unwrap_or("")).collect();
        writeln!(w, "{}", line.join("\t"))?;
    }
    w.flush()?;
    Ok(())
}

/// Python's `repr` of a JSON value. An edge's `meta` is a mapping before ODK 1.7, so the
/// cell holds this rather than JSON.
fn py_repr(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "None".to_string(),
        serde_json::Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        serde_json::Value::Number(n) if n.is_f64() => format!("Decimal('{n}')"),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => py_str(s),
        serde_json::Value::Array(a) => {
            format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", "))
        }
        serde_json::Value::Object(o) => format!(
            "{{{}}}",
            o.iter().map(|(k, v)| format!("{}: {}", py_str(k), py_repr(v))).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// Python's `repr` of a string: single quotes, switching to double quotes when the
/// text contains a `'` but no `"`, and a character that is not printed by its number.
pub(super) fn py_str(s: &str) -> String {
    use std::sync::OnceLock;
    static UNPRINTED: OnceLock<regex::Regex> = OnceLock::new();
    let unprinted = UNPRINTED.get_or_init(|| regex::Regex::new(r"[\p{C}\p{Z}--\x20]").unwrap());
    let esc = |q: char, s: &str| -> String {
        let mut out = String::new();
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                c if c == q => {
                    out.push('\\');
                    out.push(c);
                }
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if unprinted.is_match(c.encode_utf8(&mut [0; 4])) => out.push_str(&match c as u32 {
                    n @ 0..=0xff => format!("\\x{n:02x}"),
                    n @ 0x100..=0xffff => format!("\\u{n:04x}"),
                    n => format!("\\U{n:08x}"),
                }),
                c => out.push(c),
            }
        }
        out
    };
    if s.contains('\'') && !s.contains('"') {
        format!("\"{}\"", esc('"', s))
    } else {
        format!("'{}'", esc('\'', s))
    }
}

/// The members of a list of `meta`'s.
fn members<'a>(meta: &'a serde_json::Value, name: &str) -> impl Iterator<Item = &'a serde_json::Value> {
    meta.get(name).and_then(|list| list.as_array()).into_iter().flatten()
}

/// The text of `value`'s `name`.
fn text_of<'a>(value: &'a serde_json::Value, name: &str) -> Option<&'a str> {
    value.get(name)?.as_str()
}

/// The `val` of each of `these` that has one.
fn vals<'a>(these: impl Iterator<Item = &'a serde_json::Value>) -> Vec<String> {
    these.filter_map(|this| text_of(this, "val")).map(str::to_string).collect()
}

/// Synonym `val`s of a given `pred` (all of them when `pred` is None).
fn syns(meta: &serde_json::Value, pred: Option<&str>) -> Property {
    let asked = |s: &&serde_json::Value| pred.is_none_or(|pred| text_of(s, "pred") == Some(pred));
    Property::List(vals(members(meta, "synonyms").filter(asked)))
}

/// A node of an OBO graph, by its CURIE.
fn read_node(
    n: &serde_json::Value,
    pm: &Prefixes,
    categories: &Categories,
    provided_by: &str,
) -> Option<(String, Record)> {
    let id = text_of(n, "id")?;
    let curie = pm.contract(id);
    let mut row = Record::new();
    let mut put = |key: &str, value: Property| {
        row.insert(key.to_string(), value);
    };
    if let Some(lbl) = text_of(n, "lbl") {
        put("name", text(lbl));
    }
    put("iri", text(id));
    if let Some(meta) = n.get("meta") {
        if let Some(d) = meta.pointer("/definition/val").and_then(|v| v.as_str()) {
            put("description", text(d));
        }
        // `subsets` keeps only the fragment after `#`.
        if meta.get("subsets").is_some() {
            let fragment = |iri: &str| iri.split('#').nth(1).unwrap_or(iri).to_string();
            put("subsets", Property::List(members(meta, "subsets").filter_map(|x| x.as_str()).map(fragment).collect()));
        }
        if meta.get("synonyms").is_some() {
            put("synonym", syns(meta, None));
            let plural = if Behaviour::SynonymColumnsInThePlural.is_reproduced() { "s" } else { "" };
            for (scope, pred) in [
                ("exact", "hasExactSynonym"),
                ("related", "hasRelatedSynonym"),
                ("broad", "hasBroadSynonym"),
                ("narrow", "hasNarrowSynonym"),
            ] {
                put(&format!("{scope}_synonym{plural}"), syns(meta, Some(pred)));
            }
        }
        if meta.get("xrefs").is_some() {
            put("xref", Property::List(vals(members(meta, "xrefs"))));
        }
        if let Some(deprecated) = meta.get("deprecated").and_then(|v| v.as_bool()) {
            put("deprecated", Property::Flag(deprecated));
        }
        // Declared unconditionally: the `same_as` column exists as soon as any node
        // has a `meta` block at all, whether or not it holds an exact match.
        let same_as = members(meta, "basicPropertyValues")
            .filter(|p| text_of(p, "pred") == Some(SKOS_EXACT_MATCH))
            .filter_map(|p| text_of(p, "val"))
            .map(|v| pm.contract(v));
        put("same_as", Property::List(same_as.collect()));
    }
    let namespace = n.get("meta").and_then(|meta| {
        let of_a_namespace = |p: &&serde_json::Value| text_of(p, "pred") == Some(HAS_OBO_NAMESPACE);
        members(meta, "basicPropertyValues").filter(of_a_namespace).filter_map(|p| text_of(p, "val")).last()
    });
    put("category", text(categories.of(&curie, namespace)));
    put("provided_by", text(provided_by));
    put("id", text(curie.as_str()));
    Some((curie, row))
}

fn read_edge(
    e: &serde_json::Value,
    pm: &Prefixes,
    predicates: &Predicates,
    provided_by: &str,
) -> Option<Record> {
    let (sub, pred, obj) = (text_of(e, "sub")?, text_of(e, "pred")?, text_of(e, "obj")?);
    let mut row = Record::new();
    // A fresh uuid4 per edge. This is the one column the export cannot make
    // reproducible: two runs over the same input differ here and nowhere else.
    row.insert("id".to_string(), text(format!("urn:uuid:{}", uuid4())));
    row.insert("subject".to_string(), text(pm.contract(sub)));
    // The spelling decides the mapping: a relation written as an IRI is looked up, and one
    // written by its name has the predicate of that name.
    let (predicate, relation) = if is_iri(pred) {
        let relation = pm.contract(pred);
        (predicates.of(&relation).to_string(), relation)
    } else {
        match pred {
            "is_a" => ("biolink:subclass_of".to_string(), "rdfs:subClassOf".to_string()),
            "has_part" => ("biolink:has_part".to_string(), "BFO:0000051".to_string()),
            "part_of" => ("biolink:part_of".to_string(), "BFO:0000050".to_string()),
            other => (format!("biolink:{}", other.replace(' ', "_")), other.to_string()),
        }
    };
    row.insert("predicate".to_string(), text(predicate));
    row.insert("relation".to_string(), text(relation));
    row.insert("object".to_string(), text(pm.contract(obj)));
    let raw = Behaviour::EdgeAnnotationsAreRaw.is_reproduced();
    if let Some(meta) = e.get("meta").filter(|_| !raw) {
        row.extend(edge_annotations(meta, pm));
    }
    // Any other key on the edge record is carried through.
    for (k, v) in e.as_object().into_iter().flatten() {
        if matches!(k.as_str(), "sub" | "pred" | "obj") || k == "meta" && !raw {
            continue;
        }
        row.extend(property(v).map(|value| (k.clone(), value)));
    }
    row.insert("knowledge_source".to_string(), text(provided_by));
    Some(row)
}

/// A value of an edge as a property of it.
fn property(value: &serde_json::Value) -> Option<Property> {
    let written = |value: &serde_json::Value| match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => number.to_string(),
        other => py_repr(other),
    };
    Some(match without_nulls(value)? {
        serde_json::Value::Bool(flag) => Property::Flag(flag),
        serde_json::Value::Array(members) => Property::List(members.iter().map(written).collect()),
        other => text(written(&other)),
    })
}

/// `value` without the members that have no value: a null, an empty or a blank text, a zero,
/// a `false`, and a list or a map with no members left.
fn without_nulls(value: &serde_json::Value) -> Option<serde_json::Value> {
    use serde_json::Value;
    let member = |value: &Value| {
        without_nulls(value).filter(|value| match value {
            Value::Bool(flag) => *flag,
            Value::Number(number) => number.as_f64() != Some(0.0),
            Value::Array(members) => !members.is_empty(),
            Value::Object(members) => !members.is_empty(),
            _ => true,
        })
    };
    Some(match value {
        Value::Null => return None,
        Value::String(text) if is_null(text) => return None,
        Value::Array(members) => Value::Array(members.iter().filter_map(member).collect()),
        Value::Object(members) => {
            Value::Object(members.iter().filter_map(|(name, value)| Some((name.clone(), member(value)?))).collect())
        }
        other => other.clone(),
    })
}

const PROV_WAS_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const OIO_EVIDENCE: &str = "http://www.geneontology.org/formats/oboInOwl#evidence";
const OIO_IS_INFERRED: &str = "http://www.geneontology.org/formats/oboInOwl#is_inferred";
const SSSOM: &str = "https://w3id.org/sssom/";
/// The annotation properties that name the source of an axiom.
const SOURCES: [&str; 3] = [
    "http://purl.org/dc/elements/1.1/source",
    "http://purl.org/dc/terms/source",
    "http://www.geneontology.org/formats/oboInOwl#source",
];
/// The annotation properties with a column of their own, beside those of SSSOM.
const COLUMNS: [(&str, &str); 7] = [
    ("http://purl.obolibrary.org/obo/IAO_0000233", "term_tracker_item"),
    ("http://purl.obolibrary.org/obo/IAO_0000116", "editor_note"),
    ("http://www.w3.org/2000/01/rdf-schema#comment", "comment"),
    ("http://www.w3.org/2000/01/rdf-schema#seeAlso", "see_also"),
    ("http://www.geneontology.org/formats/oboInOwl#notes", "notes"),
    ("http://purl.org/dc/terms/creator", "creator"),
    ("http://purl.org/dc/elements/1.1/date", "date"),
];
/// The columns every edge has, which no annotation is written in.
const OF_THE_EDGE: [&str; 8] =
    ["id", "subject", "predicate", "object", "relation", "category", "knowledge_source", "provided_by"];

/// What the source of an axiom is, by the look of its name.
#[derive(PartialEq)]
enum Source {
    Publication,
    /// A person, who asserted the axiom.
    Curator,
    /// A reasoner, which inferred it.
    Entailment,
    /// A note of the curators', as `MONDO:Redundant`.
    Marker,
    /// An entry of a database.
    Entry,
}

impl Source {
    fn of(value: &str) -> Source {
        if ["https://orcid.org/", "http://orcid.org/", "ORCID:"].iter().any(|start| value.starts_with(start)) {
            return Source::Curator;
        }
        if matches!(value, "MONDO:Inferred" | "MONDO:Entailed") || value.ends_with("/inferred") {
            return Source::Entailment;
        }
        let (prefix, local) = value.split_once(':').unwrap_or((value, ""));
        match prefix.to_uppercase().as_str() {
            "PMID" | "PMCID" | "PMC" | "DOI" | "ISBN" | "ISSN" | "MEDLINE" => Source::Publication,
            _ if prefix == "MONDO" && !local.starts_with(|c: char| c.is_numeric()) => Source::Marker,
            _ => Source::Entry,
        }
    }
}

/// What the annotations of an edge's axiom, its `meta`, say of it.
///
/// Those the Biolink model has a slot for are in it: the source of the axiom among the
/// publications or the cross-references, its evidence, and whether a person asserted it or
/// a reasoner inferred it. `_source` has every source as it is written. An annotation there
/// is no column for is in `_annotations`, as `property=value`.
fn edge_annotations(meta: &serde_json::Value, pm: &Prefixes) -> Record {
    let mut found = Record::new();
    let mut xrefs = vals(members(meta, "xrefs"));
    let (mut publications, mut evidence, mut sources, mut others) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut by_a_curator, mut entailed) = (false, false);
    let mut columns: Vec<(String, Vec<String>)> = Vec::new();
    for annotation in members(meta, "basicPropertyValues") {
        let (Some(property), Some(value)) = (text_of(annotation, "pred"), text_of(annotation, "val")) else { continue };
        if property.is_empty() {
            continue;
        }
        if property == PROV_WAS_DERIVED_FROM {
            if let Some(source) = information_resource(value) {
                found.insert("primary_knowledge_source".to_string(), text(source));
            }
        } else if SOURCES.contains(&property) {
            sources.push(value.to_string());
            match Source::of(value) {
                Source::Publication => publications.extend(references(value, pm)),
                Source::Curator => by_a_curator = true,
                Source::Entailment => entailed = true,
                Source::Entry => xrefs.extend(references(value, pm)),
                Source::Marker => {}
            }
        } else if property == OIO_EVIDENCE {
            evidence.push(reference(value, pm));
        } else if property == OIO_IS_INFERRED {
            entailed |= value.to_lowercase() == "true";
        } else if let Some(column) = column_of(property) {
            match columns.iter_mut().find(|(name, _)| *name == column) {
                Some((_, values)) => values.push(value.to_string()),
                None => columns.push((column, vec![value.to_string()])),
            }
        } else {
            others.push(format!("{}={value}", pm.contract(property)));
        }
    }
    // A person's word goes before a reasoner's.
    let known = match (by_a_curator, entailed) {
        (true, _) => Some(("knowledge_assertion", Some("manual_agent"))),
        (_, true) => Some(("logical_entailment", Some("automated_agent"))),
        _ if !sources.is_empty() => Some(("knowledge_assertion", None)),
        _ => None,
    };
    if let Some((level, agent)) = known {
        found.insert("knowledge_level".to_string(), text(level));
        found.extend(agent.map(|agent| ("agent_type".to_string(), text(agent))));
    }
    let lists = [("publications", publications), ("has_evidence", evidence), ("xref", xrefs), ("_source", sources)];
    for (name, values) in lists.into_iter().filter(|(_, values)| !values.is_empty()) {
        found.insert(name.to_string(), Property::List(values));
    }
    for (mut name, mut values) in columns {
        if OF_THE_EDGE.contains(&name.as_str()) || found.contains_key(&name) {
            name = format!("annotation_{name}");
        }
        let value = if values.len() == 1 { Property::Text(values.remove(0)) } else { Property::List(values) };
        found.insert(name, value);
    }
    if !others.is_empty() {
        found.insert("_annotations".to_string(), Property::List(others));
    }
    found
}

/// The column of an annotation property, where it has one of its own.
fn column_of(property: &str) -> Option<String> {
    let named = COLUMNS.iter().find(|(iri, _)| *iri == property).map(|(_, column)| column.to_string());
    named.or_else(|| property.strip_prefix(SSSOM).map(snake_case))
}

/// `MappingSet` as `mapping_set`.
fn snake_case(name: &str) -> String {
    static ENDS: std::sync::OnceLock<[regex::Regex; 2]> = std::sync::OnceLock::new();
    let ends = [r"([A-Z]+)([A-Z][a-z])", r"([a-z\d])([A-Z])"];
    let ends = ENDS.get_or_init(|| ends.map(|re| regex::Regex::new(re).unwrap()));
    let parted = ends.iter().fold(name.to_string(), |name, end| end.replace_all(&name, "${1}_${2}").into_owned());
    parted.replace('-', "_").to_lowercase()
}

/// The information resource a release IRI of an ontology names, `infores:mondo` for
/// `…/releases/2026-07-07/components/mondo.owl`.
fn information_resource(iri: &str) -> Option<String> {
    let file = iri.rsplit('/').next().unwrap_or(iri);
    let stem = [".owl", ".obo", ".json", ".ttl"].iter().find_map(|end| file.strip_suffix(end)).unwrap_or(file);
    match stem.to_lowercase().as_str() {
        "" => None,
        "merged_import" => Some("infores:phenio".to_string()),
        stem => Some(format!("infores:{}", stem.replace('_', "-"))),
    }
}

/// The references of a value, which may have several: `PMID:32181500, PMID:32905580`.
fn references(value: &str, pm: &Prefixes) -> Vec<String> {
    if !is_iri(value) {
        let apart = |c: char| matches!(c, ',' | ';') || c.is_whitespace();
        let several: Vec<&str> = value.split(apart).filter(|part| !part.is_empty()).collect();
        if several.len() > 1 && several.iter().all(|part| part.contains(':')) {
            return several.iter().map(|part| reference(part, pm)).collect();
        }
    }
    vec![reference(value, pm)]
}

/// A reference as a CURIE where it is one or can be made one, with no blanks around its
/// parts.
fn reference(value: &str, pm: &Prefixes) -> String {
    let value = value.trim();
    match value.split_once(':').filter(|_| !is_iri(value)) {
        Some((prefix, local)) => pm.contract(&format!("{}:{}", prefix.trim(), local.trim())),
        None => pm.contract(value),
    }
}

fn is_iri(s: &str) -> bool {
    s.starts_with("http")
}

/// A random version-4 UUID in the usual 8-4-4-4-12 hex rendering. Not seeded or
/// reproducible — see the module docs.
fn uuid4() -> String {
    let mut b = [0u8; 16];
    getrandom(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = |r: &[u8]| r.iter().map(|x| format!("{x:02x}")).collect::<String>();
    format!("{}-{}-{}-{}-{}", h(&b[0..4]), h(&b[4..6]), h(&b[6..8]), h(&b[8..10]), h(&b[10..16]))
}

fn getrandom(buf: &mut [u8]) {
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(buf).is_ok() {
            return;
        }
    }
    // Fallback: a process-local counter mixed with the address of a stack slot.
    let seed = (&buf as *const _ as usize) as u64;
    let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
    for b in buf.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xff) as u8;
    }
}
