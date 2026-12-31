//! The `om` subcommands and the input/output plumbing they share.

use std::path::Path;

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;
use horned_owl::curie::PrefixMapping;

use crate::io::imports::Origin;
use crate::io::{self, Format};
use crate::model::Model;

/// The global options, which may precede the first command. Each maps to a
/// field of the per-command [`CommonArgs`], and one that does is given to every
/// command of the chain ([`crate::cli`]). One given by its short name is given
/// to each command as it is written: `-p` is `--prefix`, `-P` is `--prefixes`
/// and `-x` is `--xml-entities` on a command that has no option of its own under
/// that name ([`COMMON_SHORT_NAMES`]).
const GLOBAL_OPTIONS: &[(&str, bool)] = &[
    ("--catalog", true),
    ("--input-format", true),
    ("--prefix", true),
    ("--prefixes", true),
    ("--add-prefix", true),
    ("--add-prefixes", true),
    ("--noprefixes", false),
    ("--strict", false),
    ("--xml-entities", false),
    ("--verbose", false),
    ("-v", false),
    ("-vv", false),
    ("-vvv", false),
    ("-p", true),
    ("-P", true),
    ("-x", false),
];

/// The short name of each option every command takes, where a command may have
/// another option of its own under it.
pub(crate) const COMMON_SHORT_NAMES: &[(&str, &str)] =
    &[("-p", "--prefix"), ("-P", "--prefixes"), ("-x", "--xml-entities")];

/// The global option `tokens` open with: its name, its value and how many tokens
/// the two take. A value stands in the next token, behind a `=`, or right behind
/// a short name (`-pex: http://example.org/`).
pub(crate) fn global_option(tokens: &[String]) -> Option<(&'static str, Option<&str>, usize)> {
    let token = tokens.first()?.as_str();
    let (name, inline) = token.split_once('=').map_or((token, None), |(name, value)| (name, Some(value)));
    if let Some((name, takes_value)) = GLOBAL_OPTIONS.iter().find(|(option, _)| *option == name) {
        return Some(match (takes_value, inline) {
            (true, None) => (*name, tokens.get(1).map(String::as_str), 2),
            _ => (*name, inline, 1),
        });
    }
    let (name, _) = GLOBAL_OPTIONS.iter().find(|(option, takes_value)| {
        *takes_value && option.len() == 2 && token.starts_with(option)
    })?;
    Some((*name, Some(&token[name.len()..]), 1))
}

/// Global options accepted on (nearly) every command. Flattened into each
/// command's `Args` with `#[command(flatten)]` so every subcommand takes the same
/// input, prefix and catalog switches, and applied uniformly via
/// [`CommonArgs::apply`].
#[derive(ClapArgs, Clone, Default)]
pub struct CommonArgs {
    /// Load the input ontology from an IRI instead of a file. Repeatable: a
    /// command that reads one input reads the first, and `merge` reads every
    /// one, after its `--input` files.
    #[arg(short = 'I', long = "input-iri", value_name = "IRI", action = clap::ArgAction::Append)]
    pub input_iri: Vec<String>,

    /// Override the input parser format.
    #[arg(long = "input-format", value_name = "FORMAT")]
    pub input_format: Option<String>,

    /// Bind the prefixes of a JSON-LD context file for reading CURIEs.
    #[arg(short = 'P', long = "prefixes", value_name = "FILE")]
    pub prefixes: Option<std::path::PathBuf>,

    /// Bind a prefix `"foo: http://bar"` for reading CURIEs (repeatable). The `-p`
    /// short is bound per-command, where it is free.
    #[arg(long = "prefix", value_name = "PREFIX")]
    pub prefix: Vec<String>,

    /// Bind a prefix as `--prefix` does, and declare it in the output as well
    /// (repeatable).
    #[arg(long = "add-prefix", value_name = "PREFIX")]
    pub add_prefix: Vec<String>,

    /// Add prefixes from a JSON-LD context file (repeatable).
    #[arg(long = "add-prefixes", value_name = "FILE")]
    pub add_prefixes: Vec<std::path::PathBuf>,

    /// Drop the standard built-in prefixes, keeping only those given explicitly.
    #[arg(long = "noprefixes")]
    pub noprefixes: bool,

    /// Emit `&prefix;` XML entities in RDF/XML output.
    #[arg(long = "xml-entities")]
    pub xml_entities: bool,

    /// XML catalog used to resolve imports.
    #[arg(long = "catalog", value_name = "FILE")]
    pub catalog: Option<std::path::PathBuf>,

    /// Use strict parsing when loading.
    #[arg(long = "strict")]
    pub strict: bool,

    /// Increase logging verbosity (`-v`/`-vv`/`-vvv`); repeatable.
    #[arg(short = 'v', long = "verbose", visible_aliases = ["very-verbose", "very-very-verbose"], action = clap::ArgAction::Count)]
    pub verbose: u8,
}

impl CommonArgs {
    /// Push the process-global options (`--strict`, `--xml-entities`,
    /// `-v/--verbose`) into the I/O and progress layers so they take effect for
    /// loads and saves. Called at the start of [`take_or_load`] (and by the
    /// multi-input commands that load directly) so it runs *before* parsing.
    pub fn activate(&self) {
        // LATCHING, not assignment: a build runs commands given neither flag, and
        // those its plan states hold for them. A chain starts each command from the
        // defaults, so a flag holds for the command it is given to.
        crate::io::latch_run_options(crate::io::RunOptions {
            strict: self.strict,
            xml_entities: self.xml_entities,
        });
        crate::progress::set_verbosity(self.verbose);
    }

    /// Resolve `owl:imports` and merge the whole import closure into `model`, then
    /// drop the (now-inlined) import declarations — so a single self-contained
    /// ontology is handed to the command, which therefore works over the whole
    /// loaded closure. This is the *default* behaviour, not opt-in: a command run
    /// on an import-bearing file (e.g. `reason -i x.owl`) must see the axioms its
    /// imports contribute, or it silently reasons/serialises over an incomplete set.
    ///
    /// Resolution order: an explicit `--catalog`, else an auto-detected sibling
    /// `catalog-v001.xml` (the layout curators and Protégé maintain), else fetching
    /// the import IRI over the network. An import none of these resolves fails the
    /// command (see [`for_each_import`]). `input` is the main document's path, which
    /// the catalog is looked for beside.
    pub fn apply_catalog(&self, model: &mut Model, input: Option<&Path>) -> Result<()> {
        if let Some(catalog) = self.catalog.as_deref() {
            return merge_import_closure(model, catalog);
        }
        // No explicit `--catalog`: still follow `owl:imports`. Skip the work
        // entirely when the document declares none.
        if imports_of(model).is_empty() {
            return Ok(());
        }
        resolve_imports_auto(model, None, input)
    }

    /// Where a command given these options finds the imports of the document at
    /// `input`, as [`CommonArgs::apply_catalog`] resolves them.
    fn imports_from(&self, input: Option<&Path>) -> crate::model::ImportsFrom {
        crate::model::ImportsFrom { catalog: self.catalog.clone(), input: input.map(Path::to_path_buf) }
    }

    /// The prefixes this command line supplies, in the order given: those of each
    /// `--prefixes`/`--add-prefixes` context file (both JSON-LD forms, a bare
    /// namespace string and `{"@id": …, "@prefix": true}`), then each
    /// `--prefix`/`--add-prefix "name: iri"`.
    pub fn given_prefixes(&self) -> Result<Vec<(String, String)>> {
        let mut out = Vec::new();
        for file in self.prefixes.iter().chain(self.add_prefixes.iter()) {
            let text = std::fs::read_to_string(file)
                .with_context(|| format!("reading prefixes file {}", file.display()))?;
            let json: serde_json::Value = serde_json::from_str(&text)
                .with_context(|| format!("parsing prefixes JSON {}", file.display()))?;
            let ctx = json.get("@context").unwrap_or(&json);
            let mut definitions = Vec::new();
            for (k, v) in ctx.as_object().into_iter().flatten() {
                let ns = v.as_str().or_else(|| v.get("@id").and_then(|x| x.as_str()));
                if let Some(ns) = ns {
                    definitions.push((k.clone(), ns.to_string()));
                }
            }
            out.extend(
                crate::context::prefixes_defined(&definitions)
                    .with_context(|| format!("reading prefixes file {}", file.display()))?,
            );
        }
        for spec in self.prefix.iter().chain(&self.add_prefix) {
            out.push(Self::binding(spec)?);
        }
        Ok(out)
    }

    /// Bind this command line's prefixes into `context`, the one a CURIE it is
    /// given is read with: a `--prefixes` file in place of the built-in map, or
    /// none under `--noprefixes`, then the first `--add-prefixes` file, and each
    /// `--prefix` and `--add-prefix`, in that order. A CURIE is read with one
    /// `--add-prefixes` file; what a command writes declares the prefixes of all.
    pub fn bind(&self, context: &mut crate::context::Context) -> Result<()> {
        if let Some(file) = &self.prefixes {
            let only = CommonArgs { prefixes: Some(file.clone()), ..Default::default() };
            *context = crate::context::Context::in_place_of_builtin(only.given_prefixes()?);
        } else if self.noprefixes {
            *context = crate::context::Context::in_place_of_builtin(Vec::new());
        }
        if let Some(file) = self.add_prefixes.first() {
            let only = CommonArgs { add_prefixes: vec![file.clone()], ..Default::default() };
            for (name, ns) in only.given_prefixes()? {
                context.bind(&name, &ns)?;
            }
        }
        for spec in self.prefix.iter().chain(&self.add_prefix) {
            let (name, ns) = Self::binding(spec)?;
            context.bind(&name, &ns)?;
        }
        Ok(())
    }

    /// The name and the value `spec` gives, `name: iri`.
    fn binding(spec: &str) -> Result<(String, String)> {
        let (name, ns) = spec
            .split_once(':')
            .with_context(|| format!("bad --prefix (want \"name: iri\"): {spec}"))?;
        Ok((name.trim().to_string(), ns.trim().to_string()))
    }

    /// Apply prefix-affecting options to a freshly loaded model: they land after
    /// loading, on top of the document's own prefixes (`--noprefixes` clears the
    /// built-in defaults first).
    ///
    /// Every prefix given binds a name for reading the CURIEs this command is
    /// given ([`CommonArgs::bind`]). `--prefix` and `--prefixes` do nothing more:
    /// nothing written declares them. An ADDED prefix (`--add-prefix`,
    /// `--add-prefixes`) also joins the document's own prefix map, and is declared
    /// by what this command writes, used or not, even by an ontology built from
    /// nothing, which declares no other. An OBO document takes added prefixes as
    /// idspaces only when it is cleaned (see `convert::apply_clean_obo`).
    pub fn apply(&self, model: &mut Model) -> Result<()> {
        self.bind(&mut model.context)?;
        if self.noprefixes {
            model.prefixes = PrefixMapping::default();
        }
        let mut added = Vec::new();
        for file in &self.add_prefixes {
            let only = CommonArgs { add_prefixes: vec![file.clone()], ..Default::default() };
            added.extend(only.given_prefixes()?);
        }
        for spec in &self.add_prefix {
            // What an output declares has a blank between the name and the address.
            let [name, ns] = spec.split(": ").collect::<Vec<_>>()[..] else {
                anyhow::bail!("bad --add-prefix (want \"name: iri\"): {spec}");
            };
            added.push((name.trim().to_string(), ns.trim().to_string()));
        }
        for (name, ns) in added {
            let _ = model.prefixes.add_prefix(&name, &ns);
            match model.added_prefixes.iter_mut().find(|(p, _)| *p == name) {
                Some(slot) => slot.1 = ns,
                None => model.added_prefixes.push((name, ns)),
            }
        }
        Ok(())
    }
}

/// Load an `-I/--input-iri` ontology. A catalog decides where an IRI is read
/// from, for an input exactly as for an import: an IRI the catalog maps is the
/// file or the address of the web it maps it to, and a mapped file that is missing is
/// an error, never a fetch. An IRI the catalog does not map is fetched.
pub(crate) fn load_iri_via_catalog(
    iri: &str,
    format: Option<&str>,
    catalog: &std::collections::BTreeMap<String, std::path::PathBuf>,
) -> Result<Model> {
    match catalog_resolve(catalog, iri) {
        Some(Origin::File(path)) => io::load_with(&path, format)
            .with_context(|| format!("loading {iri} from {}, where the catalog maps it", path.display())),
        Some(Origin::Web(address)) => io::load_iri(&address, format)
            .with_context(|| format!("loading {iri} from {address}, where the catalog maps it")),
        None => io::load_iri(iri, format),
    }
}

/// The one ontology a single-input command reads: its `--input` file or its
/// `-I/--input-iri`, the IRI read through `--catalog` when one is given. Naming
/// more than one is an error.
fn single_input(input: Option<&Path>, common: &CommonArgs) -> Result<(Model, String)> {
    let fmt = common.input_format.as_deref();
    let given = usize::from(input.is_some()) + common.input_iri.len();
    if given > 1 {
        bail!("only one --input or --input-iri may be given; `merge` combines several");
    }
    if let Some(iri) = common.input_iri.first() {
        let catalog = match common.catalog.as_deref() {
            Some(c) => parse_catalog(c).with_context(|| format!("reading catalog {}", c.display()))?,
            None => Default::default(),
        };
        let mut model =
            load_before_imports(common.catalog.as_deref(), None, || load_iri_via_catalog(iri, fmt, &catalog))?;
        model.opened_from(crate::model::ReadFrom::Iri(iri.clone()));
        return Ok((model, iri.clone()));
    }
    let path = input
        .context("missing input: provide --input/--input-iri or pipe from a previous command")?;
    let mut model = load_before_imports(common.catalog.as_deref(), Some(path), || io::load_with(path, fmt))?;
    model.opened_from(crate::model::ReadFrom::File(path.to_path_buf()));
    read_outliving_closure(&mut model)?;
    Ok((model, path.display().to_string()))
}

/// Lend `model`, which a step of a build handed on in a file, the closure that outlives
/// its imports ([`crate::model::ImportsClosure::outlives_imports`]), where it has one:
/// the file says which documents that is of.
pub(crate) fn read_outliving_closure(model: &mut Model) -> Result<()> {
    if model.closure_lent || !model.outlives_imports() {
        return Ok(());
    }
    let sources = model.imports_closure.take().map(|closure| closure.documents).unwrap_or_default();
    if model.banner_docs.is_empty() {
        model.banner_docs.push(banner_doc_of(model, true));
    }
    let mut held = crate::identity::Held::of(model.ont.iter());
    for source in sources {
        let imported = io::numbered_aside(|| source.read())?;
        lend_import(model, &mut held, source, &imported);
    }
    finish_lending(model);
    if let Some(closure) = model.imports_closure.as_mut() {
        closure.outlives_imports = true;
    }
    Ok(())
}

/// What is said of an `--input` given to a command that has the ontology of the
/// command before it in the chain.
pub(crate) const CHAINED_INPUT: &str = "CHAINED INPUT ERROR do not use an --input option for chained commands";

/// Refuse an `--input` given to a command that has the ontology of the command
/// before it in the chain.
fn no_chained_input(input: Option<&Path>) -> Result<()> {
    if input.is_some() {
        bail!(CHAINED_INPUT);
    }
    Ok(())
}

/// Resolve the working model for a command: use the model piped from the previous
/// chain step if present, with its imports closure ([`hold_imports`]), otherwise
/// load `--input` (or `--input-iri`). Honors the global `--input-format` override.
/// Errors when no source exists.
pub fn take_or_load(piped: Option<Model>, input: Option<&Path>, common: &CommonArgs) -> Result<Model> {
    common.activate();
    if let Some(mut model) = piped {
        no_chained_input(input)?;
        hold_imports(&mut model)?;
        return Ok(model);
    }
    let (mut model, src) = single_input(input, common)?;
    model.imports_from = Some(common.imports_from(input));
    common.apply_catalog(&mut model, input)?;
    if crate::progress::verbosity() >= 1 {
        status!("loaded {}: {} axioms", src, model.ont.iter().count());
    }
    Ok(model)
}

/// The root ontology a command works on and each ontology of its imports closure,
/// read on its own, in the order they are followed.
pub(crate) fn take_or_load_documents(
    piped: Option<Model>,
    input: Option<&Path>,
    common: &CommonArgs,
) -> Result<merge::Input> {
    common.activate();
    let root = match piped {
        Some(mut model) => {
            no_chained_input(input)?;
            set_imports_apart(&mut model);
            model
        }
        None => {
            let (mut model, _) = single_input(input, common)?;
            set_imports_apart(&mut model);
            model.imports_from = Some(common.imports_from(input));
            model
        }
    };
    let from = root.imports_from.clone().unwrap_or_default();
    let map = import_catalog(from.catalog.as_deref(), from.input.as_deref())?;
    let mut read = Vec::new();
    for_each_import(imports_of(&root), &command_import_rule(&map), |source, mut doc, _| {
        root.imports_changed.give(&source, &mut doc);
        read.push((source, doc));
        Ok(())
    })?;
    Ok(merge::Input::new(root, read, true))
}

/// Read the entities of the imports closure of `model`, a document loaded
/// without its imports, unless they are known already: a document that
/// imports is written among the ontologies it imports (see
/// [`crate::model::ImportsClosure`]). The closure is resolved from a scratch
/// document carrying only the root's `Import(...)`s, so the root's own
/// signature never counts as the closure's. An import that resolves nowhere
/// fails, as it fails every load of the document. The documents the closure
/// reads are ones a functional write's banners draw their labels from, as
/// they are for a document read with its imports merged.
pub(crate) fn read_imports_closure(
    model: &mut Model,
    input: Option<&Path>,
    common: &CommonArgs,
) -> Result<()> {
    model.imports_from = Some(common.imports_from(input));
    if model.imports_closure.is_some() {
        return Ok(());
    }
    if let Some(imports) = read_imports(model, input, None, common)? {
        if model.banner_docs.is_empty() {
            model.banner_docs.push(banner_doc_of(model, true));
            model.banner_docs.extend(imports.banner_docs.into_iter().filter(|d| !d.root));
        }
    }
    Ok(())
}

/// Read the imports closure of `model`, a document loaded without its imports,
/// where `catalog` resolves each import, else the command's own catalog, else
/// the catalog beside `input`, and record its entities on `model` (see
/// [`read_imports_closure`]). Returns the closure's ontologies merged, with a
/// banner document for each, or `None` when `model` imports nothing. An import
/// that resolves nowhere fails.
pub(crate) fn read_imports(
    model: &mut Model,
    input: Option<&Path>,
    catalog: Option<&Path>,
    common: &CommonArgs,
) -> Result<Option<Model>> {
    use horned_owl::model::MutableOntology;

    if imports_of(model).is_empty() {
        return Ok(None);
    }
    let mut imports = Model::new();
    for ac in model.ont.iter() {
        if matches!(ac.component, horned_owl::model::Component::Import(_)) {
            imports.ont.insert(ac.clone());
        }
    }
    match catalog {
        Some(catalog) => merge_import_closure(&mut imports, catalog)?,
        None => common.apply_catalog(&mut imports, input)?,
    }
    model.imports_closure = imports.imports_closure.clone();
    model.imports_are_read();
    // What is handed back is the closure's own content, and `model` says what
    // it imports.
    imports.drop_imports();
    Ok(Some(imports))
}

/// Like [`take_or_load`] but WITHOUT merging the `owl:imports` closure.
///
/// For commands that operate only on a document's own axioms and must keep its
/// `Import(...)` declarations rather than inline the imported ontologies — e.g.
/// `kgcl:mint … convert`, where only the root is serialised, so the edit file
/// keeps its import declarations instead of being flattened into its whole
/// closure. The document is still read with its imports closure
/// ([`read_imports_closure`]): an import that resolves nowhere fails the load,
/// and the closure decides what the root writes of an entity it only names. A
/// piped model is the root the command before left, its closure held apart
/// ([`set_imports_apart`]).
pub fn take_or_load_no_imports(
    piped: Option<Model>,
    input: Option<&Path>,
    common: &CommonArgs,
) -> Result<Model> {
    common.activate();
    if let Some(mut model) = piped {
        no_chained_input(input)?;
        set_imports_apart(&mut model);
        return Ok(model);
    }
    let (mut model, _) = single_input(input, common)?;
    set_imports_apart(&mut model);
    read_imports_closure(&mut model, input, common)?;
    Ok(model)
}

/// Return every process-wide option to its default, so one invocation cannot
/// inherit another's.
///
/// These options are process-wide because they are read deep inside the loaders
/// and writers, where threading them through every call would reach into
/// horned-owl's serializers. That is workable only because each of them is
/// established at the START of a run — latched from the command line by
/// [`CommonArgs::activate`], or set from the plan by
/// `build::set_robot_behaviours` (in a process a build starts, from the
/// arguments it is started with) — and this is the point at which "the start of
/// a run" is defined.
pub fn reset_invocation_options() {
    crate::io::set_run_options(crate::io::RunOptions::default());
    crate::io::net::set_run_assignments(&[]);
    crate::emulation::set(None);
    crate::io::obo::leave_individuals_to_axioms(false);
}

/// A failure a command has already reported on the console in its own words.
/// The run fails and prints nothing more for it; anything that reports errors
/// itself, such as a build step, still reads the message.
#[derive(Debug)]
pub struct Reported(pub String);

impl std::fmt::Display for Reported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Reported {}

/// Whether an option's value switches it on: `true` or `yes`, in any case and
/// with white space around it. Any other value switches it off.
pub fn option_is_true(value: &str) -> bool {
    matches!(value.trim().to_lowercase().as_str(), "true" | "yes")
}

/// [`option_is_true`] as an argument parser: such an option takes any value.
pub fn parse_option_true(value: &str) -> Result<bool, std::convert::Infallible> {
    Ok(option_is_true(value))
}

/// The message refusing a value of switch `name` that is neither `true` nor
/// `false`.
pub fn boolean_value_error(name: &str) -> String {
    format!("BOOLEAN VALUE ERROR arg for {name} must be true or false")
}

/// `value` read as switch `name` (named without hyphens): `true` or `false`,
/// exactly.
pub fn read_bool(name: &str, value: &str) -> std::result::Result<bool, String> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(boolean_value_error(name)),
    }
}

/// A switch as a command line gives it. Text that is neither `true` nor
/// `false` is kept as written, and fails the command where the command reads
/// the switch.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Switch {
    Bool(bool),
    Text(String),
}

impl Switch {
    pub fn parse(text: &str) -> Switch {
        match read_bool("", text) {
            Ok(on) => Switch::Bool(on),
            Err(_) => Switch::Text(text.to_string()),
        }
    }

    /// The value of switch `name` (named without hyphens) given as `switch`,
    /// or `default` when it is not given.
    pub fn read(switch: Option<&Switch>, name: &str, default: bool) -> Result<bool> {
        match switch {
            None => Ok(default),
            Some(Switch::Bool(on)) => Ok(*on),
            Some(Switch::Text(_)) => bail!(boolean_value_error(name)),
        }
    }
}

impl From<bool> for Switch {
    fn from(on: bool) -> Switch {
        Switch::Bool(on)
    }
}

impl std::fmt::Display for Switch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Switch::Bool(on) => write!(f, "{on}"),
            Switch::Text(text) => write!(f, "{text:?}"),
        }
    }
}

/// The argument parser for a switch the command reads later: it takes any
/// text ([`Switch::parse`]).
#[derive(Clone, Copy, Debug)]
pub struct SwitchParser;

impl clap::builder::TypedValueParser for SwitchParser {
    type Value = Switch;

    fn parse_ref(
        &self,
        _cmd: &clap::Command,
        _arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> std::result::Result<Switch, clap::Error> {
        Ok(Switch::parse(&value.to_string_lossy()))
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = clap::builder::PossibleValue> + '_>> {
        Some(Box::new(["true", "false"].into_iter().map(clap::builder::PossibleValue::new)))
    }
}

/// The argument parser for a switch: `true` or `false`, exactly, and any other
/// value refused with the message naming the option ([`read_bool`]).
#[derive(Clone, Copy, Debug)]
pub struct BoolParser;

impl clap::builder::TypedValueParser for BoolParser {
    type Value = bool;

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> std::result::Result<bool, clap::Error> {
        let name = arg.and_then(|a| a.get_long()).unwrap_or_default();
        read_bool(name, &value.to_string_lossy())
            .map_err(|message| clap::Error::raw(clap::error::ErrorKind::InvalidValue, format!("{message}\n")).with_cmd(cmd))
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = clap::builder::PossibleValue> + '_>> {
        Some(Box::new(["true", "false"].into_iter().map(clap::builder::PossibleValue::new)))
    }
}

/// Resolve an output format from an explicit `--format` name, else the output
/// path's extension.
pub fn resolve_format(format: Option<&str>, output: &Path) -> Result<Format> {
    match format {
        Some(name) => Format::from_option(name),
        None => Format::of_output(output),
    }
}

/// Save the model when `--output` is given (no-op otherwise, so non-terminal
/// chain steps simply pass the model along).
pub fn maybe_save(model: &mut Model, output: Option<&Path>, format: Option<&str>) -> Result<()> {
    if let Some(out) = output {
        // A discard path writes nothing: the caller ran the command for its
        // verdict, not its document. The `--format` name is still validated —
        // throwing the output away is not a reason to accept a format that does
        // not exist.
        if io::is_discard_path(out) {
            if let Some(name) = format {
                Format::from_option(name)?;
            }
            if crate::progress::verbosity() >= 1 {
                status!("discarding output ({}): {} axioms", out.display(), model.ont.iter().count());
            }
            return Ok(());
        }
        // Write the ROOT ontology. A command works over the whole closure, so
        // the axioms the imports contributed come back out here, and the
        // `owl:imports` declarations stand for them. `om reason
        // -i x.owl -o y.owl` therefore yields a y.owl that still imports, with
        // its own axioms plus whatever the reasoner added — not one that both
        // carries a frozen copy of an import and instructs its consumer to load
        // that import again.
        //
        // A command whose product IS the closure collapsed into one document
        // (`merge`, `extract`, `subset`) has called
        // `Model::detach_import_closure`: it has no closure and imports nothing.
        set_imports_apart(model);
        let fmt = resolve_format(format, out)?;
        if crate::progress::verbosity() >= 1 {
            status!("saving {}: {} axioms", out.display(), model.ont.iter().count());
        }
        io::save_as(model, out, fmt)?;
    }
    Ok(())
}

/// Leave `model` the root ontology alone, its imports closure held apart from it
/// ([`Model::imports_apart`]): the axioms the imports contributed come out of the
/// component set, and what the ontology says it imports stands for them again.
/// Every save of a model whose closure is lent and that is NOT itself a collapse
/// (`merge`, `extract`, `subset` call [`Model::detach_import_closure`] instead)
/// goes through this — [`maybe_save`], and the owltools emulation's own `-o`
/// save — and so does a command that works on the root alone. A model with no
/// closure lent to it is left as it is.
pub(crate) fn set_imports_apart(model: &mut Model) {
    use horned_owl::model::MutableOntology;
    if !std::mem::take(&mut model.closure_lent) {
        return;
    }
    let mut components: std::collections::HashSet<_> = std::mem::take(&mut model.imported_components)
        .into_iter()
        .filter(|ac| model.ont.remove(ac))
        .collect();
    components.extend(std::mem::take(&mut model.also_imported));
    let sources = std::mem::take(&mut model.import_sources);
    model.imports_apart = Some(crate::model::ImportsApart { sources, components });
}

/// End the closure of `model` where it outlives the ontology's imports
/// ([`crate::model::ImportsClosure::outlives_imports`]): the ontology is left its
/// own axioms, and has no imports closure from here on. A command that reasons and
/// asserts, one that repairs, an update, and one that gives the ontology an IRI do.
pub(crate) fn end_outliving_closure(model: &mut Model) {
    if model.outlives_imports() {
        set_imports_apart(model);
        model.detach_import_closure();
    }
}

/// Give `model`, which a command before in the chain left, its imports closure:
/// the content [`set_imports_apart`] holds, or, for a document read without it or
/// one that has come to import something else, the closure read from where the
/// document's imports are found.
pub(crate) fn hold_imports(model: &mut Model) -> Result<()> {
    if take_imports_back(model) || imports_of(model).is_empty() {
        return Ok(());
    }
    let Some(from) = model.imports_from.clone() else { return Ok(()) };
    model.imports_closure = None;
    model.banner_docs.retain(|doc| doc.root);
    let common = CommonArgs { catalog: from.catalog, ..Default::default() };
    common.apply_catalog(model, from.input.as_deref())
}

/// Give `model` the content of its imports closure that is held apart from it, or,
/// where the closure is lent to it still, the axioms of the closure that the
/// ontology stated as well and has dropped ([`Model::also_imported`]). False when it
/// holds none, or no longer imports what the content stands for and has no closure
/// that outlives its imports.
pub(crate) fn take_imports_back(model: &mut Model) -> bool {
    if model.closure_lent {
        let ont = &model.ont;
        let dropped: Vec<_> = model.also_imported.extract_if(|ac| !ont.i().contains(ac)).collect();
        if !dropped.is_empty() {
            let mut held = crate::identity::Held::of(model.ont.iter());
            for ac in dropped {
                if held.insert(&mut model.ont, ac.clone()) {
                    model.imported_components.insert(ac);
                } else {
                    model.also_imported.insert(ac);
                }
            }
        }
        return true;
    }
    let Some(apart) = model.imports_apart.take() else { return false };
    let declared: std::collections::BTreeSet<String> = imports_of(model).into_iter().collect();
    let direct = apart.sources.iter().filter(|s| s.direct).map(|s| s.iri.clone()).collect();
    if !model.outlives_imports() && declared != direct {
        return false;
    }
    let mut held = crate::identity::Held::of(model.ont.iter());
    for ac in apart.components {
        if held.insert(&mut model.ont, ac.clone()) {
            model.imported_components.insert(ac);
        } else {
            model.also_imported.insert(ac);
        }
    }
    model.import_sources = apart.sources;
    model.closure_lent = true;
    true
}

/// Resolve `model`'s `owl:imports` through the XML `catalog` and lend `model` the
/// whole closure ([`Model::closure_lent`]). `input` is
/// the document's own path (for default-local resolution). Shared by the global
/// `--catalog` ([`CommonArgs::apply_catalog`]) and `diff --left/right-catalog`.
pub(crate) fn merge_import_closure(model: &mut Model, catalog: &Path) -> Result<()> {
    let map =
        parse_catalog(catalog).with_context(|| format!("reading catalog {}", catalog.display()))?;
    let rule = command_import_rule(&map);
    resolve_import_closure(model, &rule)
}

/// Resolve the `owl:imports` transitive closure, each import where `resolve`
/// finds it (see [`for_each_import`]), and lend it to `model`. Used by both the
/// `--catalog` path and `merge`'s implicit closure following. A closure that is
/// lent already is not read again.
pub(crate) fn resolve_import_closure(model: &mut Model, resolve: &ImportRule) -> Result<()> {
    if model.closure_lent {
        return Ok(());
    }
    let queue: Vec<String> = imports_of(model);
    // Every document opened with this one is one more a functional write's
    // banners draw their labels from; the document itself gives the labels it
    // has when it is written.
    if !queue.is_empty() && model.banner_docs.is_empty() {
        model.banner_docs.push(crate::cmd::banner_doc_of(model, true));
    }
    let mut merged_any = false;
    let mut held = crate::identity::Held::of(model.ont.iter());
    for_each_import(queue, resolve, |source, mut imported, from| {
        let iri = source.iri.clone();
        model.imports_changed.give(&source, &mut imported);
        lend_import(model, &mut held, source, &imported);
        merged_any = true;
        if crate::progress::verbosity() >= 1 {
            status!("imports: merged import <{iri}> from {from}");
        }
        Ok(())
    })?;
    if merged_any {
        finish_lending(model);
    }
    Ok(())
}

/// Where an import IRI is read from: a file, or an address of the web.
pub(crate) type ImportRule<'a> = dyn Fn(&str) -> Result<Origin> + 'a;

/// A command's rule for an import ([`import_origin`]).
pub(crate) fn command_import_rule(
    map: &std::collections::BTreeMap<String, std::path::PathBuf>,
) -> impl Fn(&str) -> Result<Origin> + '_ {
    move |iri| Ok(import_origin(map, iri))
}

/// Where the import `iri` is read from: what the catalog `map` gives for it, else the
/// file a `file:` IRI names, else the IRI over the network. A document of its name beside
/// the importer is not asked: the import is what its IRI gives, and that may be another
/// version.
pub(crate) fn import_origin(map: &std::collections::BTreeMap<String, std::path::PathBuf>, iri: &str) -> Origin {
    catalog_resolve(map, iri)
        .or_else(|| io::file_iri_path(iri).map(Origin::File))
        .unwrap_or_else(|| Origin::Web(iri.to_string()))
}

/// Read each ontology of an imports closure, starting from the imports `iris`
/// names, each followed by those it names itself, and hand each to `each` with where
/// it was read from (a path, or the address fetched). Each import is read where
/// `resolve` finds it.
pub(crate) fn for_each_import(
    iris: Vec<String>,
    resolve: &ImportRule,
    mut each: impl FnMut(crate::model::ImportSource, Model, String) -> Result<()>,
) -> Result<()> {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let direct: std::collections::HashSet<String> = iris.iter().cloned().collect();
    // Say that this ran, and with how many imports, BEFORE resolving any. The
    // per-import lines below are printed only when there is something to print,
    // so their absence would otherwise be ambiguous between "this path resolves
    // no closure" and "this path was never asked to" — and a reader cannot tell
    // which. Silence must not be the answer to a question the flag was asked.
    if std::env::var("OM_IMPORT_DEBUG").is_ok() {
        eprintln!("[import] resolving closure: {} direct import(s)", iris.len());
    }
    let mut queue: Vec<String> = iris.into_iter().rev().collect();
    while let Some(iri) = queue.pop() {
        if !seen.insert(iri.clone()) {
            continue;
        }
        let from = resolve(&iri)?;
        // …and dedupe on the DOCUMENT too, not only on the name that reached it.
        // Two import IRIs a catalog maps to one file must be parsed once and
        // advance the blank-node counter once. Keyed on the IRI alone, the same
        // document would be merged twice and charge its allocation total to the
        // base twice, numbering every anonymous individual downstream from too far
        // along.
        let key = match &from {
            Origin::File(p) => {
                Some(format!("path\u{1}{}", p.canonicalize().unwrap_or_else(|_| p.to_path_buf()).display()))
            }
            Origin::Web(address) if *address != iri => Some(format!("address\u{1}{address}")),
            Origin::Web(_) => None,
        };
        if key.is_some_and(|key| !seen.insert(format!("\u{1}{key}"))) {
            continue;
        }
        let source = crate::model::ImportSource { iri: iri.clone(), from, direct: direct.contains(&iri) };
        let (imported, from) = match &source.from {
            Origin::File(path) => {
                let m = crate::io::load_import(path)
                    .with_context(|| format!("loading import <{iri}> from {}", path.display()))?;
                (m, path.display().to_string())
            }
            Origin::Web(address) => {
                // No file holds the import, so it is fetched over the network.
                //
                // A failure here is FATAL. A command is handed the whole closure
                // precisely so that it reasons, filters and serialises over the
                // complete axiom set; carrying on without an import means doing
                // all of that over part of it, and the answer that comes back —
                // an unsatisfiability that was never checked, a report with no
                // violations, a module missing half its terms — is
                // indistinguishable from the right one. A declared import that
                // cannot be resolved is a broken input, and it is named as such.
                crate::io::load_import_iri(address)
                    .map(|m| (m, format!("<{address}> (network)")))
                    .with_context(|| match *address == iri {
                        true => format!(
                            "unresolved import <{iri}>: no catalog entry, and it could not \
                             be fetched — map it in a catalog (--catalog)"
                        ),
                        false => format!(
                            "unresolved import <{iri}>: the catalog maps it to {address}, which \
                             could not be fetched"
                        ),
                    })?
            }
        };
        // Follow nested imports too.
        for nested in imports_of(&imported).into_iter().rev() {
            if !seen.contains(&nested) {
                queue.push(nested);
            }
        }
        if std::env::var("OM_IMPORT_DEBUG").is_ok() {
            eprintln!(
                "[import] <{iri}> -> {from} ({} components)",
                imported.ont.iter().count()
            );
        }
        each(source, imported, from)?;
    }
    Ok(())
}

/// The ontology `model` holds without what its imports lent it, and each ontology
/// of its imports closure, read again from where the closure was read from.
pub(crate) fn closure_documents(model: &Model) -> Result<(Model, Vec<(crate::model::ImportSource, Model)>)> {
    let mut root = model.clone();
    if root.import_sources.is_empty() {
        return Ok((root, Vec::new()));
    }
    set_imports_apart(&mut root);
    Ok((root, imported_documents(model)?))
}

/// Each ontology of the imports closure lent to `model`, read again from where the
/// closure was read from, with what the commands before have done to it.
pub(crate) fn imported_documents(model: &Model) -> Result<Vec<(crate::model::ImportSource, Model)>> {
    let read = |source: &crate::model::ImportSource| -> Result<_> {
        let mut imported = match &source.from {
            Origin::File(path) => crate::io::load_import(path)?,
            Origin::Web(address) => crate::io::load_iri(address, None)?,
        };
        model.imports_changed.give(source, &mut imported);
        Ok((source.clone(), imported))
    };
    model.import_sources.iter().map(read).collect()
}

/// Lend `model` the content of an ontology it imports, read from `source`,
/// recording what was lent so that a save of the root can take it back out. `held` is
/// of the axioms of `model`.
pub(crate) fn lend_import(
    model: &mut Model,
    held: &mut crate::identity::Held,
    source: crate::model::ImportSource,
    imported: &Model,
) {
    // What this import LENDS the root: the components the merge is about to
    // add and the root does not already assert. Taken as the difference the
    // merge actually makes — candidates checked for membership before and
    // after — so which components a merge carries stays `merge::add_axioms`'s
    // business alone (it leaves the import's identity, annotations and
    // imports behind), and this cannot fall out of step with it. An axiom the
    // root asserts itself is not borrowed and stays.
    use horned_owl::model::HigherKinded;
    let state = crate::cmd::merge::agree(model, held, imported);
    let labels = banner_doc_of_import(imported, &source.iri);
    let identity = crate::model::identity_key(labels.iri.as_deref(), labels.version.as_deref());
    let ontology = model.imported_components.ontology(identity);
    let (mut stated, mut borrowed, mut replaced) = (Vec::new(), Vec::new(), Vec::new());
    for c in imported.ont.iter().map(state) {
        let found = held.find(&c, |c| model.ont.i().contains(c)).map(std::borrow::Cow::into_owned);
        match found {
            Some(lent) if model.imported_components.is_of_one_after(&lent, ontology) => {
                replaced.push((lent, c.into_owned()));
            }
            Some(there) => stated.push(there),
            None => borrowed.push(c.into_owned()),
        }
    }
    model.also_imported.extend(stated.into_iter().filter(|c| !c.is_meta() && !model.imported_components.contains(c)));
    // The closure's entities decide what the root, written among its
    // imports, states of an entity it only names. The save drops the
    // borrowed axioms again, which is exactly when this record is the only
    // thing left that knows.
    model.import_sources.push(source.clone());
    let closure = model.imports_closure.get_or_insert_with(Default::default);
    closure.add(source, imported);
    closure.labels.push(labels.clone());
    model.banner_docs.push(labels);
    crate::cmd::merge::insert_axioms(model, held, imported);
    crate::cmd::merge::carry_shared_anon(model, imported);
    for c in borrowed {
        if model.ont.i().contains(&c) {
            model.imported_components.lend(c, ontology);
        }
    }
    for (lent, copy) in replaced {
        if lent != copy {
            held.remove(&mut model.ont, &lent);
            model.imported_components.remove(&lent);
            held.insert(&mut model.ont, copy.clone());
        }
        model.imported_components.lend(copy, ontology);
    }
}

/// The [`closure_documents`] of `model`, the ontology first, each knowing the
/// closure of its own imports.
pub(crate) fn documents_among_imports(model: &Model) -> Result<Vec<Model>> {
    let (root, read) = closure_documents(model)?;
    let mut documents = vec![root];
    for (_, document) in &read {
        let mut closure = crate::model::ImportsClosure::default();
        let mut reached = std::collections::HashSet::new();
        let mut next = imports_of(document);
        while let Some(iri) = next.pop() {
            if let Some((source, imported)) = read.iter().find(|(source, _)| source.iri == iri) {
                if reached.insert(iri) {
                    closure.add(source.clone(), imported);
                    next.extend(imports_of(imported));
                }
            }
        }
        documents.push(Model { imports_closure: Some(closure), ..document.clone() });
    }
    Ok(documents)
}

/// Close the lending of a model's imports: its import declarations stand for
/// content it now holds ([`Model::closure_lent`]), and the labels its imports
/// give are gathered.
pub(crate) fn finish_lending(model: &mut Model) {
    model.closure_lent = true;
    model.imports_are_read();
    fold_import_labels(model);
}

/// Gather the labels a model's imports give, for a writer naming an entity the
/// document does not label itself: an edit file that only DECLARES a class is
/// still commented with the label its imported pattern module asserts.
pub(crate) fn fold_import_labels(model: &mut Model) {
    if model.banner_labels.is_empty() {
        let (iri, version) = crate::build::model_ontology_id(model);
        let root = crate::model::BannerDoc {
            iri,
            version,
            labels: Default::default(),
            imported_as: None,
            imports: imports_of(model),
            syntax: model.syntax,
            root: true,
        };
        model.banner_labels = fold_banner_docs(&model.banner_docs, &root);
    }
}

/// Every `entity IRI → label` the model asserts, as a functional write's banner
/// and a report name the entity by: the label
/// [`held_labels`](crate::io::entities::held_labels) picks, a literal's text or
/// an IRI value's short form.
///
/// Where two labels land in the same slot of the entity's set, no order can
/// settle which one names it, because the reference has no stable answer to
/// match. Two runs of the reference over one unchanged tree, minutes apart,
/// write `imports/merged_import.owl` with `database_cross_reference` and then
/// with `has cross-reference`, the two 41 MB documents otherwise
/// byte-identical, and both values have been seen twice: a Java bucket holds
/// its members in insertion order, and the pipeline does not add its axioms in
/// a fixed one. owlmake always writes the same value.
pub(crate) fn rdfs_labels(model: &Model) -> std::collections::HashMap<String, String> {
    crate::io::entities::held_labels(model).into_iter().map(|(s, l)| (s.to_string(), l.short_form())).collect()
}

/// Every `entity IRI → label` the model asserts, with the label's kind, as a
/// document among several gives it (see [`fold_labels`]).
pub(crate) fn doc_labels(model: &Model) -> std::collections::HashMap<String, crate::model::DocLabel> {
    use crate::io::entities::HeldLabel;
    use crate::model::DocLabel;
    crate::io::entities::held_labels(model)
        .into_iter()
        .map(|(s, l)| {
            let label = match l {
                HeldLabel::Literal(text) => DocLabel::Literal(text.to_string()),
                HeldLabel::Iri(iri) => DocLabel::Iri(iri.to_string()),
            };
            (s.to_string(), label)
        })
        .collect()
}

/// The labels several documents give, in the order they are consulted: an
/// entity takes the first literal label any of them gives it, and failing one,
/// the last IRI.
pub(crate) fn fold_labels<'d>(
    docs: impl IntoIterator<Item = &'d std::collections::HashMap<String, crate::model::DocLabel>>,
) -> std::collections::HashMap<String, crate::model::DocLabel> {
    use crate::model::DocLabel;
    let mut out: std::collections::HashMap<String, DocLabel> = std::collections::HashMap::new();
    for labels in docs {
        for (subj, label) in labels {
            let taken = matches!(out.get(subj), Some(DocLabel::Literal(_)));
            if !taken {
                out.insert(subj.clone(), label.clone());
            }
        }
    }
    out
}

/// The banner-label document for `model` as it stands.
pub(crate) fn banner_doc_of(model: &Model, root: bool) -> crate::model::BannerDoc {
    let (iri, version) = crate::build::model_ontology_id(model);
    crate::model::BannerDoc {
        iri,
        version,
        labels: doc_labels(model).into(),
        imported_as: None,
        imports: imports_of(model),
        syntax: model.syntax,
        root,
    }
}

/// The banner-label document for `import`, read as the import `iri`.
pub(crate) fn banner_doc_of_import(import: &Model, iri: &str) -> crate::model::BannerDoc {
    crate::model::BannerDoc { imported_as: Some(iri.to_string()), ..banner_doc_of(import, false) }
}

/// Make `model`, which a command has built afresh, a document on its own: whatever
/// names its entities calls each by a label of the document's own, and by none that
/// what it was built from or its imports give.
pub(crate) fn stand_alone(model: &mut Model) {
    model.banner_docs = vec![banner_doc_of(model, true)];
    model.banner_labels.clear();
    model.made_anew();
}

/// Have `model`, a document made beside `opened`, name the entities it gives no label by
/// those that `opened` and what was opened with it give them.
pub(crate) fn stand_beside(model: &mut Model, opened: &Model) {
    let mut docs = match opened.banner_docs.is_empty() {
        true => vec![banner_doc_of(opened, true)],
        false => opened.banner_docs.clone(),
    };
    docs.iter_mut().for_each(|doc| doc.root = false);
    model.banner_docs = docs;
}

/// The label a functional write banners each entity with, over every loaded
/// document. The documents stand in the order [`crate::opened::order`] goes through
/// them in, and each gives the labels of all it reaches by its imports, itself among
/// them, in the order of their identities: what an ontology imports may name an entity
/// before the ontology does. [`fold_labels`] settles each entity's label over them. The
/// document being written is `root`, under the identity it is written with, with the
/// imports it has then, and its labels are the ones it carries as written: an entity's
/// set of annotation assertions is sized by what the entity holds when the write asks
/// for it, whatever it held when the document was loaded. Every other document keeps
/// the labels it was loaded with.
pub(crate) fn fold_banner_docs(
    docs: &[crate::model::BannerDoc],
    root: &crate::model::BannerDoc,
) -> std::collections::HashMap<String, crate::model::DocLabel> {
    use crate::model::{BannerDoc, DocLabel};
    let mut seen: std::collections::HashSet<(Option<&str>, Option<&str>)> = Default::default();
    seen.insert((root.iri.as_deref(), root.version.as_deref()));
    let as_read = docs.iter().find(|d| d.root).unwrap_or(root);
    let others = docs
        .iter()
        .filter(|d| !d.root)
        .filter(|d| d.iri.is_none() || seen.insert((d.iri.as_deref(), d.version.as_deref())));
    let mut opened: Vec<&BannerDoc> = std::iter::once(as_read).chain(others).collect();
    let mut by_iri: std::collections::HashMap<&str, usize> = Default::default();
    for (i, doc) in opened.iter().enumerate() {
        for iri in [&doc.imported_as, &doc.iri, &doc.version].into_iter().flatten() {
            by_iri.entry(iri).or_insert(i);
        }
    }
    let order = crate::opened::order(&opened, &by_iri, root);
    opened[0] = root;
    let imports_closure = |from: usize| -> Vec<usize> {
        let mut reached = vec![from];
        let mut at = 0;
        while let Some(&i) = reached.get(at) {
            for import in opened[i].imports.iter().filter_map(|iri| by_iri.get(iri.as_str())) {
                if !reached.contains(import) {
                    reached.push(*import);
                }
            }
            at += 1;
        }
        reached.sort_by_key(|&i| crate::model::identity_key(opened[i].iri.as_deref(), opened[i].version.as_deref()));
        reached
    };
    // A document met again gives no literal label it has not given, and may give
    // an IRI one again.
    let mut given = vec![false; opened.len()];
    let ordered = order.into_iter().flat_map(imports_closure).filter(|&i| {
        !std::mem::replace(&mut given[i], true) || opened[i].labels.values().any(|l| matches!(l, DocLabel::Iri(_)))
    });
    let labels: Vec<_> = ordered.map(|i| &*opened[i].labels).collect();
    fold_labels(labels)
}

/// The label each entity has among `model` and the documents opened with it, as
/// they stand when `model` is written: folded over those documents, or over the
/// ontologies of its imports closure for a model that holds none of them and still
/// imports them.
pub(crate) fn closure_labels(model: &Model) -> std::collections::HashMap<String, String> {
    closure_doc_labels(model).into_iter().map(|(subj, label)| (subj, label.short_form())).collect()
}

/// [`closure_labels`], each label as its document gives it.
pub(crate) fn closure_doc_labels(model: &Model) -> std::collections::HashMap<String, crate::model::DocLabel> {
    if model.banner_docs.is_empty() && !model.banner_labels.is_empty() {
        return model.banner_labels.clone();
    }
    let docs = match &model.imports_closure {
        Some(closure) if model.banner_docs.is_empty() && !imports_of(model).is_empty() => &closure.labels,
        _ => &model.banner_docs,
    };
    fold_banner_docs(docs, &banner_doc_of(model, true))
}

/// Resolve the `owl:imports` closure with no catalog named on the command line.
///
/// Resolution order is the same wherever imports are followed: an explicit
/// `--catalog` (handled by the caller), else the sibling `catalog-v001.xml` that
/// curators and Protégé maintain, else the import IRI over the network. The auto-detected catalog lives HERE rather than in one
/// caller, because a repo's catalog is how its imports resolve at all — a command
/// that skipped it would report every import in a normally-laid-out repo as
/// unresolvable.
pub(crate) fn resolve_imports_auto(
    model: &mut Model,
    catalog: Option<&Path>,
    input: Option<&Path>,
) -> Result<()> {
    let map = import_catalog(catalog, input)?;
    let rule = command_import_rule(&map);
    resolve_import_closure(model, &rule)
}

/// What a document's imports are found through: the `catalog` named, else the
/// `catalog-v001.xml` beside the document at `input`, else none.
pub(crate) fn import_catalog(
    catalog: Option<&Path>,
    input: Option<&Path>,
) -> Result<std::collections::BTreeMap<String, std::path::PathBuf>> {
    let auto = input
        .and_then(Path::parent)
        .map(|dir| dir.join("catalog-v001.xml"))
        .filter(|c| c.exists());
    let catalog = catalog.or(auto.as_deref());
    match catalog {
        Some(c) => parse_catalog(c).with_context(|| format!("reading catalog {}", c.display())),
        None => Ok(std::collections::BTreeMap::new()),
    }
}

/// Read a document with `load`, its imports to be read after it through
/// `catalog`, else the catalog beside the document at `input`: they are found as
/// it names them where they will be read. A catalog that cannot be read is
/// reported where an import is read through it, and a document that imports
/// nothing never asks.
pub(crate) fn load_before_imports(
    catalog: Option<&Path>,
    input: Option<&Path>,
    load: impl FnOnce() -> Result<Model>,
) -> Result<Model> {
    match import_catalog(catalog, input) {
        Ok(catalog) => io::imports::through(io::imports::Places { catalog, web: io::imports::Web::Fetched }, load),
        Err(_) => load(),
    }
}

/// Read `turtle`, a graph a command made of `model`, as the document that takes
/// its place: what it imports is found where the imports of `model` are, and is
/// numbered anew where the graph names it.
pub(crate) fn read_graph_of(model: &Model, turtle: Vec<u8>) -> Result<Model> {
    let from = model.imports_from.clone();
    let input = from.as_ref().and_then(|from| from.input.clone());
    let read = || {
        io::imports::forget();
        let open = io::imports::alone(input.as_deref().unwrap_or(Path::new("")));
        let mut read = io::load_graph(turtle)?;
        open.settle(&mut read);
        Ok(read)
    };
    match &from {
        Some(from) => load_before_imports(from.catalog.as_deref(), input.as_deref(), read),
        None => read(),
    }
}

/// The folder of an on-disk dataset where none is named.
pub(crate) const TDB_DIRECTORY: &str = ".tdb";

/// The names of the one file a dataset consists of: the document it was made from, in
/// RDF/XML or in Turtle. No other program writes a file of these names, so one that is
/// there is owlmake's to read and to delete.
const TDB_DATASETS: [(&str, Format); 2] =
    [("owlmake-dataset.owl", Format::RdfXml), ("owlmake-dataset.ttl", Format::Turtle)];

/// The dataset in the folder `dir`, a document to be read as an ontology is.
pub(crate) fn open_tdb(dir: &Path) -> Option<std::path::PathBuf> {
    TDB_DATASETS.iter().map(|(name, _)| dir.join(name)).find(|dataset| dataset.is_file())
}

/// What a dataset is made of: a document, whose statements it holds in their order.
pub(crate) struct Dataset {
    pub bytes: Vec<u8>,
    pub format: Format,
}

impl Dataset {
    /// The document at `path` as it stands, where that is RDF.
    pub(crate) fn of_rdf(path: &Path) -> Result<Option<Dataset>> {
        let bytes = crate::io::read_ontology_bytes(path)?;
        let format = crate::io::document_format(path, &bytes)?;
        Ok(TDB_DATASETS.iter().any(|(_, kind)| *kind == format).then_some(Dataset { bytes, format }))
    }

    /// An ontology in RDF/XML.
    pub(crate) fn of_model(model: &Model) -> Result<Dataset> {
        let mut bytes = Vec::new();
        crate::io::write_to_ref(model, &mut bytes, Format::RdfXml)?;
        Ok(Dataset { bytes, format: Format::RdfXml })
    }

    /// The document at `path`, or the ontology it holds where it is not RDF.
    pub(crate) fn of(path: &Path, common: &CommonArgs) -> Result<Dataset> {
        match Dataset::of_rdf(path)? {
            Some(dataset) => Ok(dataset),
            None => Dataset::of_model(&take_or_load_no_imports(None, Some(path), common)?),
        }
    }

    /// Leave the dataset in the folder `dir`, for [`open_tdb`] to find.
    pub(crate) fn leave_in(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating TDB directory {}", dir.display()))?;
        // The folder holds one dataset.
        for (name, kind) in TDB_DATASETS {
            if kind == self.format {
                std::fs::write(dir.join(name), &self.bytes)
                    .with_context(|| format!("writing TDB dataset in {}", dir.display()))?;
            } else {
                let _ = std::fs::remove_file(dir.join(name));
            }
        }
        if crate::progress::verbosity() >= 1 {
            status!("made an on-disk dataset in {}", dir.display());
        }
        Ok(())
    }
}

/// Remove the dataset in the folder `dir`, and the folder where it then holds nothing.
pub(crate) fn remove_tdb(dir: &Path) {
    if let Some(dataset) = open_tdb(dir) {
        let _ = std::fs::remove_file(dataset);
        let _ = std::fs::remove_dir(dir);
    }
}

/// The IRIs `model` imports ontologies by, whose content is read with it: none where it
/// only says what it imports ([`Model::imports_unread`]).
pub(crate) fn imports_of(model: &Model) -> Vec<String> {
    match model.imports_unread {
        true => Vec::new(),
        false => model.imports(),
    }
}

/// Parse an XML catalog file into a map of each import IRI to where it is read from.
/// Recognizes the `<uri name="IRI" uri="PATH"/>` entries curators and Protégé write;
/// relative `uri` paths resolve against the catalog file's directory, and an address of
/// the web stands as it is ([`catalog_place`]).
pub(crate) fn parse_catalog(path: &Path) -> Result<std::collections::BTreeMap<String, std::path::PathBuf>> {
    if !path.is_file() {
        status!("catalog {} is not a file: imports are read without a catalog", path.display());
        return Ok(Default::default());
    }
    let text = std::fs::read_to_string(path)?;
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    Ok(catalog_entries(&text).into_iter().map(|(iri, place)| (iri, catalog_place(dir, &place))).collect())
}

/// Where a catalog in the folder `dir` says an IRI is read from, `place` being what its
/// entry gives: an address of the web as it is, and a path from that folder.
/// [`Origin::of`] tells the two apart.
pub(crate) fn catalog_place(dir: &Path, place: &str) -> std::path::PathBuf {
    match Origin::is_address(place) {
        true => std::path::PathBuf::from(place),
        false => dir.join(place),
    }
}

/// The entries of an XML catalog's text, each the IRI it is for and the path or the
/// address of the web it gives, however the text breaks its lines. A prefix rule,
/// `<rewriteURI uriStartString="IRI-PREFIX" rewritePrefix="PATH-PREFIX"/>`, maps
/// every IRI under the one prefix to the path under the other, which is how one
/// entry covers a directory of import shards; it is keyed behind
/// [`CATALOG_REWRITE_KEY`].
pub(crate) fn catalog_entries(text: &str) -> Vec<(String, String)> {
    // A path is URL-encoded: Protégé writes `Ontorat%20input/x.owl`. An address stays so.
    let entries = |tag: &str, from: &str, to: &str, key: &str| -> Vec<(String, String)> {
        text.split(tag)
            .skip(1)
            .filter_map(|rest| {
                let entry = rest.split('>').next().unwrap_or(rest);
                let (iri, path) = (attr(entry, from)?, attr(entry, to)?);
                let place = match Origin::is_address(&path) {
                    true => path,
                    false => crate::build::percent_decode(&path),
                };
                Some((format!("{key}{iri}"), place))
            })
            .collect()
    };
    let mut all = entries("<rewriteURI", "uriStartString", "rewritePrefix", CATALOG_REWRITE_KEY);
    all.extend(entries("<uri", "name", "uri", ""));
    all
}

/// The text of an XML catalog of the entries of `map`, as [`catalog_entries`] reads one.
/// Each path is given in full, and an address of the web as it is.
pub(crate) fn catalog_text(map: &std::collections::BTreeMap<String, std::path::PathBuf>) -> Result<String> {
    let mut text = String::from("<catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n");
    for (iri, path) in map {
        // `absolute` leaves a prefix that ends with `/` ending with it.
        let path = match Origin::of(path.clone()) {
            Origin::Web(address) => address,
            Origin::File(path) => {
                let path = std::path::absolute(path)?.display().to_string();
                path.replace('%', "%25").replace('"', "%22").replace('<', "%3C").replace('>', "%3E")
            }
        };
        text.push_str(&match iri.strip_prefix(CATALOG_REWRITE_KEY) {
            Some(start) => format!("  <rewriteURI uriStartString=\"{start}\" rewritePrefix=\"{path}\"/>\n"),
            None => format!("  <uri name=\"{iri}\" uri=\"{path}\"/>\n"),
        });
    }
    text.push_str("</catalog>\n");
    Ok(text)
}

/// Marker prefix under which a catalog map carries its `rewriteURI` rules: the
/// key is the marker plus the IRI prefix, the value the path prefix. Exact
/// `<uri>` entries are plain keys, and [`catalog_resolve`] consults both.
pub(crate) const CATALOG_REWRITE_KEY: &str = "\u{2}rewriteURI\u{2}";

/// Resolve an import IRI against a catalog map: an exact `<uri>` entry first,
/// else the longest `rewriteURI` prefix that matches, with the rest of the IRI
/// appended to its path prefix. An entry gives a file or an address of the web.
pub(crate) fn catalog_resolve(
    map: &std::collections::BTreeMap<String, std::path::PathBuf>,
    iri: &str,
) -> Option<Origin> {
    if let Some(p) = map.get(iri) {
        return Some(Origin::of(p.clone()));
    }
    map.iter()
        .filter_map(|(k, v)| {
            let start = k.strip_prefix(CATALOG_REWRITE_KEY)?;
            let rest = iri.strip_prefix(start)?;
            Some((start.len(), format!("{}{}", v.display(), rest)))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| Origin::of(p.into()))
}

/// Read the value of an XML attribute `key="..."` from a tag fragment.
fn attr(frag: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=\"");
    let start = frag.find(&pat)? + pat.len();
    let rest = &frag[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

pub mod annotate;
pub mod explain_axiom;
pub mod explain_blackbox;
pub mod explain_markdown;
pub(crate) mod manchester_markdown;
pub mod explain_unsat;
pub mod babelon;
pub mod babelon_tsv;
pub mod babelon_xliff;
pub mod collapse;
// The repo-hygiene commands — not ontology transformations, but gates a release
// has to pass, and native because the `om` binary is all a repo has: ID-policy
// (`<ont>-idranges.owl`) and DOSDP-pattern validation, RDF/XML parseability of
// each product, the build's tool inventory, and checksums. See each module's
// header for what it checks.
pub mod check_align;
pub mod check_rdfxml;
pub mod context2csv;
pub mod odk_check;
// `odk-helper download` fetches files, and there is no HTTP client on wasm.
#[cfg(not(target_arch = "wasm32"))]
pub mod odk_helper;
// `odk-mapping` prints how lines typed at a shell are typed for `om`, and is made of the
// command line, which the wasm build does not have.
#[cfg(not(target_arch = "wasm32"))]
pub mod odk_mapping;
pub mod odk_import;
pub mod odk_obsolete_replace;
pub mod pattern_tester;
pub mod plugins;
pub mod config_check;
pub mod convert;
pub mod diff;
pub mod dosdp;
pub mod expand;
pub mod explain;
pub(crate) mod entity_facts;
pub mod export;
pub mod export_prefixes;
pub mod extract;
// `embeddings` (arrow/parquet/zstd C + rayon threads + network) and `map` (which
// uses it) are the only genuinely native pieces of the OLS-compatible text and
// embedding commands — excluded from the wasm core. `extract_strings`, `text_tagger`
// and `lexmatch` are pure Rust and build for wasm (tiktoken-rs/sha1/flate2 are
// wasm-safe general deps; see also `tag`).
#[cfg(not(target_arch = "wasm32"))]
pub mod embeddings;
#[cfg(not(target_arch = "wasm32"))]
pub mod map;
pub mod fastobo_validator;
// The commands of `runoak` that read an ontology's SQL database, native-only as `semsql` is.
#[cfg(not(target_arch = "wasm32"))]
pub mod oak;
pub mod runoak;
pub mod runoak_diff;
pub mod extract_strings;
pub mod extract_upheno_relations;
pub mod text_tagger;
pub mod kgcl_apply;
pub mod kgcl_extract;
pub mod kgcl_store;
pub mod kgx;
pub mod lexmatch;
pub mod filter;
pub mod import_module;
pub mod inference_diff;
pub mod information_content;
pub mod materialize;
pub mod measure;
pub mod normalize;
pub mod ogrep;
pub mod obo_grep;
pub mod merge;
pub mod merge_equivalent_sets;
pub mod merge_species;
pub mod create_species_subset;
pub mod extract_orcids;
pub mod mint;
pub mod objects;
pub mod mirror;
pub mod make;
pub mod make_options;
pub mod oort;
mod owltools_entailed;
mod owltools_entities;
mod owltools_files;
pub(crate) mod owltools_graph;
mod owltools_markdown;
pub mod owltools_ops;
mod owltools_reasoned;
pub(crate) mod owltools_subset;
mod owltools_view;
pub mod query;
pub mod reason;
pub mod reduce;
pub mod relax;
pub mod j2;
pub mod relation_graph;
pub mod release;
pub mod release_runner;
pub mod rename;
pub mod repair;
pub mod report;
pub mod remove;
pub mod rewrite_def;
pub mod schema;
pub mod seed;
pub mod select;
// `semsql make` builds the ontology SQL database, so it is native-only for the
// same reason `crate::semsql` is: SQLite's C has no wasm target.
#[cfg(not(target_arch = "wasm32"))]
pub mod semsql;
// `make-release-assets.py` talks to GitHub, and there is no HTTP client on wasm.
#[cfg(not(target_arch = "wasm32"))]
pub mod release_assets;
pub mod subset;
pub mod template;
pub mod tsvalid;
pub mod ubergraph;
pub mod unmerge;
pub mod validate_id_ranges;
pub mod validate_patterns;
pub mod validate_profile;
pub mod verify;

#[cfg(test)]
mod catalog_tests {
    /// A catalog's escapes are bytes of UTF-8: `caf%C3%A9_import.owl` names
    /// `café_import.owl`.
    #[test]
    fn a_catalog_uri_decodes_to_the_file_it_names() {
        let dir = crate::scratch::dir().join("catalog-uri");
        std::fs::create_dir_all(&dir).unwrap();
        let catalog = dir.join("catalog-v001.xml");
        std::fs::write(
            &catalog,
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
             <uri name=\"http://example.org/cafe.owl\" uri=\"imports/caf%C3%A9_import.owl\"/>\n\
             </catalog>\n",
        )
        .unwrap();
        let map = super::parse_catalog(&catalog).unwrap();
        assert_eq!(map["http://example.org/cafe.owl"], dir.join("imports/café_import.owl"));
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod switch_tests {
    use super::*;

    /// A switch read leniently is on for `true` or `yes`, in any case and with
    /// white space around it, and off for anything else.
    #[test]
    fn a_lenient_switch_is_on_for_true_or_yes() {
        for value in ["true", "TRUE", " True ", "yes", "Yes"] {
            assert!(option_is_true(value), "{value:?}");
        }
        for value in ["false", "False", "no", "1", "on", "", "nope"] {
            assert!(!option_is_true(value), "{value:?}");
        }
    }

    /// A switch read strictly is `true` or `false` exactly; anything else is
    /// refused with the message naming the switch.
    #[test]
    fn a_strict_switch_is_true_or_false_exactly() {
        assert_eq!(read_bool("trim", "true"), Ok(true));
        assert_eq!(read_bool("trim", "false"), Ok(false));
        for value in ["TRUE", "False", " true", "yes", ""] {
            assert_eq!(
                read_bool("trim", value),
                Err("BOOLEAN VALUE ERROR arg for trim must be true or false".to_string()),
                "{value:?}"
            );
        }
        assert_eq!(Switch::parse("true"), Switch::Bool(true));
        assert_eq!(Switch::parse("TRUE"), Switch::Text("TRUE".into()));
        assert!(!Switch::read(None, "trim", false).unwrap());
        assert!(Switch::read(None, "trim", true).unwrap());
        assert!(!Switch::read(Some(&Switch::Bool(false)), "trim", true).unwrap());
        assert_eq!(
            Switch::read(Some(&Switch::parse("TRUE")), "preserve-structure", true).unwrap_err().to_string(),
            "BOOLEAN VALUE ERROR arg for preserve-structure must be true or false"
        );
    }
}
