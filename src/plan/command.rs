//! A recipe as the command lines it is made of: what a run that builds nothing
//! says it would do (`om make -n`).
//!
//! A plan states a recipe as steps, and a step says what is done: which
//! ontology is opened, what is done to it, where it is written. The lines here
//! say the same in the words a recipe is written in, one line for each program
//! the recipe starts, so that reading them back as a recipe gives the steps
//! they were written from.

use super::made::closing_write_follows;
use super::step::{AnnotateSpec, Condition, Op, RewriteDefSpec, SelectionSpec, Step, HELD_CLOSE, HELD_OPEN};
use super::{ArtefactPlan, CATALOG_BESIDE_EACH};
use crate::build::recipe::{FileOp, FormField};
use crate::cmd::Switch;
use crate::io::{Coding, Limits, Netrc};

/// One command line of a recipe.
pub(crate) struct CommandLine<'a> {
    pub text: String,
    /// The step the line is, where it is one step by itself. A line of ontology
    /// commands is several.
    pub step: Option<&'a Step>,
}

/// What stands in a step's text for what a command prints that nothing has run.
pub(crate) fn printed_by(command: &str) -> String {
    format!("{HELD_OPEN}{command}{HELD_CLOSE}")
}

/// A recipe to be said.
pub(crate) struct Recipe<'a, 'b> {
    pub target: &'a str,
    /// The ontology the recipe's first ontology command opens, where no step says
    /// which it opens.
    pub input: Option<&'a str>,
    pub steps: &'a [Step],
    /// The last ontology command writes the target, though no step says so
    /// ([`writes_at_the_end`]).
    pub writes_at_the_end: bool,
    /// The file what the last ontology command prints goes to.
    pub printed_to: Option<&'a str>,
    /// The ontology command as the build names it.
    pub launcher: &'b str,
}

/// Whether the steps of `a` leave the write of its target, which `names_target`
/// says of a path, to the end of the recipe.
pub(crate) fn writes_at_the_end(a: &ArtefactPlan, steps: &[Step], names_target: &dyn Fn(&str) -> bool) -> bool {
    let hands_on = |s: &Step| match s {
        Step::Op(op) => !matches!(op, Op::Prefixes { .. } | Op::Write { .. }),
        Step::OwlmakeCli { name, .. } => crate::odk::robot_cli::is_of_a_plugin(name),
        _ => false,
    };
    !a.side_effect_only
        && steps.iter().any(hands_on)
        && closing_write_follows(steps, names_target)
}

/// The command lines of `recipe`, in order.
pub(crate) fn lines<'a>(recipe: &Recipe<'a, '_>) -> Vec<CommandLine<'a>> {
    let Recipe { target, input, steps, launcher, .. } = *recipe;
    let mut out = Lines { target, launcher, input, written: None, done: Vec::new(), chain: None };
    out.write(steps);
    out.end_chain();
    let mut lines = out.done;
    if let Some(Line::Chain { commands, printed_to, .. }) = lines.iter_mut().rev().find(|l| matches!(l, Line::Chain { .. })) {
        if recipe.writes_at_the_end {
            write_at_the_end(commands, target);
        }
        *printed_to = recipe.printed_to;
    }
    lines.into_iter().map(|line| line.said(launcher)).collect()
}

/// Have the chain `commands` write what it ends with to `target`: the last of its
/// commands that writes nowhere yet, where the commands after that one leave the
/// ontology as it is. Where one of those writes the target, that is the write.
fn write_at_the_end(commands: &mut Vec<Command>, target: &str) {
    let (mut at, mut same) = (None, true);
    for (i, command) in commands.iter().enumerate().rev() {
        if command.output.as_deref() == Some(target) {
            return;
        }
        if command.output.is_none() {
            at = Some(i);
            break;
        }
        same &= command.keeps;
        if !same {
            break;
        }
    }
    let at = at.unwrap_or_else(|| {
        commands.push(Command { words: vec!["convert".to_string()], output: None, keeps: true });
        commands.len() - 1
    });
    commands[at].write_to(target);
}

/// `text` with each command that stands for what it prints written as the shell
/// writes one.
fn shown(text: &str) -> String {
    text.replace(HELD_OPEN, "$(").replace(HELD_CLOSE, ")")
}

enum Line<'a> {
    /// The line of one step.
    Of { text: String, step: &'a Step },
    /// The ontology commands one program is given, the catalog it opens its
    /// documents by where that is not the plan's, and the file what it prints goes
    /// to.
    Chain { commands: Vec<Command>, catalog: Option<String>, printed_to: Option<&'a str> },
}

impl<'a> Line<'a> {
    fn said(self, launcher: &str) -> CommandLine<'a> {
        match self {
            Line::Of { text, step } => CommandLine { text: shown(&text), step: Some(step) },
            Line::Chain { mut commands, catalog, printed_to } => {
                // A catalog ahead of the commands holds for each of them, so where one
                // names its own each says which it opens its documents by.
                let names_one = |c: &Command| c.words.iter().any(|w| w == "--catalog");
                let mut launcher = launcher.to_string();
                let mut catalog = catalog;
                if commands.iter().any(names_one) {
                    let (bare, given) = without_catalog(&launcher);
                    if let Some(file) = catalog.take().or(given) {
                        for c in commands.iter_mut().filter(|c| !names_one(c)) {
                            c.words.splice(1..1, ["--catalog".to_string(), file.clone()]);
                        }
                    }
                    launcher = bare;
                }
                // A command that opens each file by the catalog beside it is told of none.
                for c in &mut commands {
                    while let Some(at) = c.words.windows(2).position(|w| w[0] == "--catalog" && w[1] == CATALOG_BESIDE_EACH) {
                        c.words.drain(at..at + 2);
                    }
                }
                let launcher = launcher.as_str();
                let program = match catalog.as_deref() {
                    Some(CATALOG_BESIDE_EACH) => without_catalog(launcher).0,
                    Some(file) => opening_by(launcher, file),
                    None => launcher.to_string(),
                };
                let words = commands.iter().flat_map(|c| c.words.iter()).map(|w| word(w));
                let mut text = std::iter::once(program).chain(words).collect::<Vec<_>>().join(" ");
                if let Some(file) = printed_to {
                    text = into_file(text, file, false);
                }
                CommandLine { text: shown(&text), step: None }
            }
        }
    }
}

/// The ontology command `launcher` with `catalog` in place of the one it names: what
/// it is given ahead of its commands holds for each of them.
fn opening_by(launcher: &str, catalog: &str) -> String {
    format!("{} --catalog {}", without_catalog(launcher).0, word(catalog))
}

/// The ontology command `launcher` without the catalog it names, and that.
fn without_catalog(launcher: &str) -> (String, Option<String>) {
    let mut words = crate::odk::robot::tokenize(launcher);
    let named = crate::odk::robot::launcher_catalog(&words);
    while let Some(at) = words.iter().position(|w| w == "--catalog" || w.starts_with("--catalog=")) {
        let given = if words[at] == "--catalog" { 2 } else { 1 };
        words.drain(at..(at + given).min(words.len()));
    }
    (words.iter().map(|w| word(w)).collect::<Vec<_>>().join(" "), named)
}

/// One command of a chain.
struct Command {
    /// Its name and its options.
    words: Vec<String>,
    /// The file it writes, its ontology or something else.
    output: Option<String>,
    /// The ontology it hands on is the one it was given.
    keeps: bool,
}

impl Command {
    fn write_to(&mut self, path: &str) {
        self.words.extend(["--output".to_string(), path.to_string()]);
        self.output = Some(path.to_string());
    }
}

/// The chain being written.
#[derive(Default)]
struct Chain {
    /// The file the chain opens, until its first command names it.
    opens: Option<String>,
    /// The file the chain opens.
    opened: Option<String>,
    commands: Vec<Command>,
    /// The prefix options in force.
    prefixes: Vec<String>,
    /// The catalog the chain opens its documents by, where that is not the plan's.
    catalog: Option<String>,
}

struct Lines<'a, 'b> {
    target: &'a str,
    launcher: &'b str,
    /// The recipe's input, until the first ontology command opens it.
    input: Option<&'a str>,
    /// The file an ontology was last written to. The steps hand an ontology on past a
    /// command that works on none, and the program that takes it up opens that file.
    written: Option<String>,
    done: Vec<Line<'a>>,
    chain: Option<Chain>,
}

impl<'a> Lines<'a, '_> {
    fn line(&mut self, text: String, step: &'a Step) {
        self.end_chain();
        self.done.push(Line::Of { text, step });
    }

    fn end_chain(&mut self) {
        if let Some(chain) = self.chain.take().filter(|chain| !chain.commands.is_empty()) {
            self.done.push(Line::Chain { commands: chain.commands, catalog: chain.catalog, printed_to: None });
        }
    }

    /// The chain the next ontology command is part of.
    fn chain(&mut self) -> &mut Chain {
        let (input, written) = (&mut self.input, &self.written);
        self.chain.get_or_insert_with(|| {
            let opens = input.take().map(str::to_string).or_else(|| written.clone());
            Chain { opens, ..Chain::default() }
        })
    }

    /// One command of a chain: its name, the files it names as its inputs, and
    /// its options. A chain's first command opens the chain's ontology, which it
    /// names ahead of its own inputs.
    fn command(&mut self, name: &str, inputs: &[String], options: Vec<String>) -> &mut Command {
        let chain = self.chain();
        let mut words = vec![name.to_string()];
        // A command run from its own words has its prefix options among them.
        let prefixes = chain.prefixes.chunk_by(|_, next| !next.starts_with("--"));
        words.extend(prefixes.filter(|given| !options.windows(given.len()).any(|w| w == *given)).flatten().cloned());
        let mut inputs = inputs.to_vec();
        if let Some(opens) = chain.opens.take() {
            if inputs.first() != Some(&opens) {
                inputs.insert(0, opens);
            }
        }
        for input in inputs {
            words.push(if is_address(&input) { "--input-iri" } else { "--input" }.to_string());
            words.push(input);
        }
        words.extend(options);
        chain.commands.push(Command { words, output: None, keeps: false });
        chain.commands.last_mut().expect("the command just added")
    }

    /// `path` as where the chain's last command writes its ontology.
    fn output(&mut self, path: &str) {
        let none = self.chain.as_ref().is_none_or(|chain| chain.commands.is_empty());
        let last = match none {
            // An ontology that is opened and written.
            true => self.command("convert", &[], Vec::new()),
            false => self.chain().commands.last_mut().expect("a command"),
        };
        last.write_to(path);
        self.written = Some(path.to_string());
    }

    fn write(&mut self, steps: &'a [Step]) {
        for step in steps {
            self.step(step);
        }
    }

    fn step(&mut self, step: &'a Step) {
        match step {
            Step::Boundary { input, catalog } => {
                self.end_chain();
                self.input = None;
                self.chain = Some(Chain { opens: input.clone(), opened: input.clone(), catalog: catalog.clone(), ..Chain::default() });
            }
            Step::Op(op) | Step::Partial { op, .. } => self.op(op, step),
            Step::OwlmakeCli { name, args, environment, .. } if name == "make" => {
                let given = environment.iter().filter_map(|given| given.split_once('='));
                let given: String = given.map(|(name, value)| format!("{name}={} ", word(value))).collect();
                self.line(given + &joined("make", args), step);
            }
            Step::OwlmakeCli { name, args, .. } => {
                // One that names what it opens is a program of its own.
                let opens = |a: &String| {
                    matches!(a.as_str(), "--input" | "-i" | "--input-iri" | "-I" | "--left" | "-l" | "--left-iri" | "-L")
                };
                let begun = self.chain.as_ref().is_some_and(|chain| !chain.commands.is_empty());
                let own = args.iter().any(opens);
                if own && begun {
                    self.end_chain();
                }
                let works_on_one = crate::odk::robot_cli::command(name)
                    .is_none_or(|options| crate::odk::robot_cli::needs_an_ontology(name, &options));
                if own || !works_on_one {
                    self.chain().opens = None;
                }
                let name = match name.as_str() {
                    "create-species-subset" => "uberon:create-species-subset",
                    "extract-orcids" => "odk:extract-orcids",
                    name => name,
                };
                // The chain says by which catalog it opens its documents.
                let mut args = args.clone();
                let chain = self.chain();
                let beside = chain.catalog.as_deref() == Some(CATALOG_BESIDE_EACH);
                let chains = match beside {
                    true => chain.opened.as_deref().and_then(super::catalog_beside),
                    false => chain.catalog.clone(),
                };
                if let Some(at) = args.windows(2).position(|w| w[0] == "--catalog" && chains.as_ref() == Some(&w[1])) {
                    args.drain(at..at + 2);
                }
                let command = self.command(name, &[], args);
                // A report, or a table: its options say where it goes.
                if !crate::odk::robot_cli::is_of_a_plugin(name) {
                    (command.output, command.keeps) = (Some(String::new()), true);
                }
            }
            Step::File(op) => self.line(file_operation(op), step),
            Step::Jq(args) => self.line(joined("jq", args), step),
            Step::Sssom(args) => {
                let (name, args) = args.split_first().map_or(("sssom", &args[..]), |(name, args)| (name.as_str(), args));
                self.line(joined(name, args), step);
            }
            Step::Shell { command, .. } => self.line(command.clone(), step),
            Step::MayFail(steps) => {
                let list = self.list(steps, " && ");
                self.line(if steps.marked { list } else { format!("{list} || true") }, step);
            }
            Step::OrElse { steps, command, .. } => {
                let list = self.list(steps, " && ");
                self.line(format!("{list} || {command}"), step);
            }
            Step::Branch { condition, then_steps, else_steps } => {
                let mut text = format!("if {}; then {}", test(condition), self.list(then_steps, "; "));
                if !else_steps.is_empty() {
                    text.push_str(&format!("; else {}", self.list(else_steps, "; ")));
                }
                self.line(format!("{text}; fi"), step);
            }
            Step::Refused { message } => self.line(format!("# fails: {message}"), step),
            Step::UnsupportedSubcommand(_) | Step::UnsupportedOptions { .. } => {
                self.line(format!("# {}", step.label()), step);
            }
            // What a capture prints stands where the steps take it, and what a recipe
            // exports, or which of several rules it is, is in no line of it.
            Step::Capture { .. } | Step::Export { .. } | Step::Rule { .. } | Step::NextLine => {}
        }
    }

    /// `steps`, which one line holds, as the commands of a list joined by `by`.
    /// The first ontology command among them opens the recipe's input where none
    /// did before.
    fn list(&mut self, steps: &'a [Step], by: &str) -> String {
        self.end_chain();
        let mut inner = Lines {
            target: self.target,
            launcher: self.launcher,
            input: self.input.take(),
            written: self.written.clone(),
            done: Vec::new(),
            chain: None,
        };
        inner.write(steps);
        inner.end_chain();
        self.input = inner.input;
        if inner.done.is_empty() {
            return "true".to_string();
        }
        inner.done.into_iter().map(|line| line.said(self.launcher).text).collect::<Vec<_>>().join(by)
    }

    fn op(&mut self, op: &'a Op, step: &'a Step) {
        let mut o = Options::default();
        let (name, inputs): (&str, &[String]) = match op {
            Op::Write { path } => return self.output(path),
            Op::Prefixes { prefixes, noprefixes, add_prefixes, prefix, add_prefix } => {
                o.one("--prefixes", prefixes);
                o.flag("--noprefixes", *noprefixes);
                o.all("--add-prefixes", add_prefixes);
                o.all("--prefix", prefix);
                o.all("--add-prefix", add_prefix);
                // The ones the ontology command is named with are given already.
                let launcher = crate::odk::robot::tokenize(self.launcher);
                let given = |option: &[String]| launcher.windows(option.len()).any(|words| words == option);
                self.chain().prefixes = o.groups().filter(|group| !given(group)).flatten().cloned().collect();
                return;
            }
            Op::Babelon { input, output, format } => {
                self.end_chain();
                self.input = None;
                o.one("--output-format", format);
                o.option("--output", output.as_deref().unwrap_or(self.target));
                let mut args = vec!["convert".to_string(), input.clone()];
                args.extend(o.words);
                self.line(joined("babelon", &args), step);
                return;
            }
            Op::Merge {
                inputs,
                inputs_matching,
                collapse_import_closure,
                include_annotations,
                annotate_defined_by,
                annotate_derived_from,
                catalog,
            } => {
                o.one("--catalog", catalog);
                o.all("--inputs", inputs_matching);
                o.switch("--collapse-import-closure", *collapse_import_closure);
                o.on("--include-annotations", *include_annotations);
                o.on("--annotate-defined-by", *annotate_defined_by);
                o.on("--annotate-derived-from", *annotate_derived_from);
                ("merge", inputs)
            }
            Op::Unmerge { second_input, matching, catalog } => {
                o.one("--catalog", catalog);
                o.all("--inputs", matching.as_slice());
                ("unmerge", second_input.as_slice())
            }
            Op::Reason {
                reasoner,
                equivalent_classes_allowed,
                exclude_tautologies,
                annotate_inferred_axioms,
                allow_incoherent,
                exclude_external_entities,
                exclude_owl_thing,
                remove_redundant_subclass_axioms,
                create_new_ontology,
                create_new_ontology_with_annotations,
                exclude_duplicate_axioms,
                include_indirect,
                dump_unsatisfiable,
                axiom_generators,
                properties,
            } => {
                o.one("--reasoner", reasoner);
                o.one("--equivalent-classes-allowed", equivalent_classes_allowed);
                o.one("--exclude-tautologies", exclude_tautologies);
                o.switch("--annotate-inferred-axioms", *annotate_inferred_axioms);
                o.switch("--allow-incoherent", *allow_incoherent);
                o.switch("--exclude-external-entities", *exclude_external_entities);
                o.switch("--exclude-owl-thing", *exclude_owl_thing);
                o.switch("--remove-redundant-subclass-axioms", *remove_redundant_subclass_axioms);
                o.switch("--create-new-ontology", *create_new_ontology);
                o.switch("--create-new-ontology-with-annotations", *create_new_ontology_with_annotations);
                o.switch("--exclude-duplicate-axioms", *exclude_duplicate_axioms);
                o.switch("--include-indirect", *include_indirect);
                o.one("--dump-unsatisfiable", dump_unsatisfiable);
                o.all("--axiom-generators", axiom_generators);
                o.all("--properties", properties);
                ("reason", &[])
            }
            Op::Relax { include_subclass_of } => {
                o.on("--include-subclass-of", *include_subclass_of);
                ("relax", &[])
            }
            Op::Reduce { reasoner, include_subproperties, preserve_annotated_axioms, named_classes_only } => {
                o.one("--reasoner", reasoner);
                o.switch("--include-subproperties", *include_subproperties);
                o.on("--preserve-annotated-axioms", *preserve_annotated_axioms);
                o.on("--named-classes-only", *named_classes_only);
                ("reduce", &[])
            }
            Op::Materialize { reasoner, create_new_ontology, properties, term_files } => {
                o.one("--reasoner", reasoner);
                o.switch("--create-new-ontology", *create_new_ontology);
                o.all("--term", properties);
                o.all("--term-file", term_files);
                ("materialize", &[])
            }
            Op::Remove(selection) => {
                o.selection(selection);
                ("remove", &[])
            }
            Op::Filter(selection) => {
                o.selection(selection);
                o.one("--ontology-iri", &selection.ontology_iri);
                ("filter", &[])
            }
            Op::Annotate(annotate) => {
                o.annotate(annotate);
                ("annotate", &[])
            }
            Op::Convert { format, clean_obo, output, check } => {
                o.one("--format", format);
                o.one("--clean-obo", clean_obo);
                o.switch("--check", *check);
                let command = self.command("convert", &[], o.words);
                command.keeps = clean_obo.is_none() && check.is_none();
                return self.output(output.as_deref().unwrap_or(self.target));
            }
            Op::Query { updates, selects, constructs, queries, output_dir, format, use_graphs, tdb } => {
                o.one("--format", format);
                o.on("--use-graphs", *use_graphs);
                o.on(if updates.is_empty() { "--tdb" } else { "--temporary-file" }, *tdb);
                o.all("--update", updates);
                o.pairs("--query", selects);
                o.pairs("--construct", constructs);
                o.one("--output-dir", output_dir);
                if !queries.is_empty() {
                    o.words.push("--queries".to_string());
                    o.words.extend(queries.iter().cloned());
                }
                ("query", &[])
            }
            Op::Repair {
                invalid_references,
                merge_axiom_annotations,
                annotation_properties,
                annotation_properties_file,
                output_iri,
            } => {
                o.switch("--invalid-references", Some(*invalid_references));
                o.switch("--merge-axiom-annotations", Some(*merge_axiom_annotations));
                o.all("--annotation-property", annotation_properties);
                o.one("--annotation-properties-file", annotation_properties_file);
                o.one("--output-iri", output_iri);
                ("repair", &[])
            }
            Op::ExtractUphenoRelations { relations, terms, term_files, roots, root_files } => {
                o.all("--relation", relations);
                o.all("--term", terms);
                o.all("--term-file", term_files);
                o.all("--root-phenotype", roots);
                o.all("--root-phenotype-file", root_files);
                ("upheno:extract-upheno-relations", &[])
            }
            Op::Mint {
                temp_id_prefix,
                minted_id_prefix,
                min_id,
                max_id,
                pad_width,
                id_range_name,
                id_ranges,
                minted_from_property,
                keep_deprecated,
            } => {
                o.option("--temp-id-prefix", temp_id_prefix);
                o.one("--minted-id-prefix", minted_id_prefix);
                o.one("--min-id", min_id);
                o.one("--max-id", max_id);
                o.one("--pad-width", pad_width);
                o.one("--id-range-name", id_range_name);
                o.all("--id-range-file", id_ranges);
                o.one("--minted-from-property", minted_from_property);
                o.flag("--keep-deprecated", *keep_deprecated);
                ("kgcl:mint", &[])
            }
            Op::Collapse { precious, precious_files, threshold } => {
                o.all("--precious", precious);
                o.all("--precious-terms", precious_files);
                o.one("--threshold", threshold);
                ("collapse", &[])
            }
            Op::Normalize { base_iris, merge_axioms, subset_decls, synonym_decls, add_source } => {
                o.all("--base-iri", base_iris);
                o.on("--merge-axioms", *merge_axioms);
                o.on("--subset-decls", *subset_decls);
                o.on("--synonym-decls", *synonym_decls);
                o.on("--add-source", *add_source);
                ("odk:normalize", &[])
            }
            Op::Template { templates, external_template, merge, collapse_import_closure, ancestors, force, errors } => {
                o.flag("--merge-before", *merge);
                o.on("--collapse-import-closure", *collapse_import_closure);
                o.flag("--ancestors", *ancestors);
                o.on("--force", *force);
                o.all("--template", templates);
                o.one("--external-template", external_template);
                o.one("--errors", errors);
                // A template that merges into nothing makes its ontology of its
                // tables, and what the recipe is given may be one of those.
                let chain = self.chain();
                let ontology = |file: &String| crate::io::Format::from_path(std::path::Path::new(file)).is_ok();
                chain.opens = chain.opens.take().filter(|file| *merge || ontology(file));
                ("template", &[])
            }
            Op::Rename { mappings, mapping, prefix_mappings, allow_missing, allow_duplicates } => {
                o.one("--mappings", mappings);
                o.pairs("--mapping", mapping);
                o.one("--prefix-mappings", prefix_mappings);
                o.on("--allow-missing-entities", *allow_missing);
                o.on("--allow-duplicates", *allow_duplicates);
                ("rename", &[])
            }
            Op::Extract {
                method,
                terms,
                term_files,
                copy_ontology_annotations,
                individuals,
                branch_from_terms,
                branch_from_term_files,
                lower_terms,
                lower_term_files,
                upper_terms,
                upper_term_files,
                intermediates,
                force,
                exclude_imports,
                annotate_with_source,
                sources,
                output_iri,
            } => {
                o.option("--method", method);
                o.all("--term", terms);
                o.all("--term-file", term_files);
                o.all("--branch-from-term", branch_from_terms);
                o.all("--branch-from-terms", branch_from_term_files);
                o.all("--lower-term", lower_terms);
                o.all("--lower-terms", lower_term_files);
                o.all("--upper-term", upper_terms);
                o.all("--upper-terms", upper_term_files);
                o.one("--intermediates", intermediates);
                o.one("--individuals", individuals);
                o.on("--copy-ontology-annotations", *copy_ontology_annotations);
                o.on("--force", *force);
                if *exclude_imports {
                    o.option("--imports", "exclude");
                }
                o.on("--annotate-with-source", *annotate_with_source);
                o.one("--sources", sources);
                o.one("--output-iri", output_iri);
                ("extract", &[])
            }
            Op::MergeEquivalentSets { iri_priority, label_priority, comment_priority, definition_priority, preserve, reasoner } => {
                o.all("--iri-priority", iri_priority);
                o.all("--label-priority", label_priority);
                o.all("--comment-priority", comment_priority);
                o.all("--definition-priority", definition_priority);
                o.all("--preserve", preserve);
                o.one("--reasoner", reasoner);
                ("uberon:merge-equivalent-sets", &[])
            }
            Op::Expand {
                expand_terms,
                expand_term_files,
                no_expand_terms,
                no_expand_term_files,
                create_new_ontology,
                annotate_expansion_axioms,
            } => {
                o.all("--expand-term", expand_terms);
                o.all("--expand-term-file", expand_term_files);
                o.all("--no-expand-term", no_expand_terms);
                o.all("--no-expand-term-file", no_expand_term_files);
                o.switch("--create-new-ontology", *create_new_ontology);
                o.switch("--annotate-expansion-axioms", *annotate_expansion_axioms);
                ("expand", &[])
            }
            Op::Subset { subset, queries, terms, term_files, reasoner, ancestors, fill_gaps } => {
                if !subset.is_empty() {
                    o.option("--subset", subset);
                }
                o.one("--reasoner", reasoner);
                o.switch("--ancestors", *ancestors);
                o.switch("--fill-gaps", *fill_gaps);
                o.all("--query", queries);
                o.all("--term", terms);
                o.all("--term-file", term_files);
                ("odk:subset", &[])
            }
            Op::MergeSpecies {
                batch_file,
                extended,
                gca_translate,
                gca_delete,
                remove_declarations,
                taxon,
                suffix,
                properties,
                included,
            } => {
                o.one("--batch-file", batch_file);
                o.one("--taxon", taxon);
                o.one("--suffix", suffix);
                o.all("--property", properties);
                o.all("--include-property", included);
                o.flag("--extended-translation", *extended);
                o.flag("--translate-gcas", *gca_translate);
                o.flag("--remove-gcas", *gca_delete);
                o.flag("--remove-declarations", *remove_declarations);
                ("uberon:merge-species", &[])
            }
            Op::RewriteDef(RewriteDefSpec {
                sub,
                dot,
                null_definitions,
                no_ids,
                include_obsolete,
                filter_prefix,
                add_annotation,
                add_annotation_iri,
            }) => {
                o.one("--filter-prefix", filter_prefix);
                o.all("--add-annotation", add_annotation);
                o.all("--add-annotation-iri", add_annotation_iri);
                o.flag("--sub-definitions", *sub);
                o.flag("--dot-definitions", *dot);
                o.flag("--null-definitions", *null_definitions);
                o.flag("--no-ids", *no_ids);
                o.flag("--include-obsolete", *include_obsolete);
                ("flybase:rewrite-def", &[])
            }
            Op::SimpleSubset { ont_id } => {
                o.one("--ont-id", ont_id);
                ("simple-subset", &[])
            }
            Op::ExtractOntologySubset { subset, fill_gaps } => {
                o.option("--subset", subset);
                o.flag("--fill-gaps", *fill_gaps);
                ("extract-ontology-subset", &[])
            }
            Op::ExtractMingraph => ("extract-mingraph", &[]),
            Op::RemoveAxiomAnnotations => ("remove-axiom-annotations", &[]),
            Op::MakeSubsetByProperties { properties } => {
                o.words.extend(properties.iter().cloned());
                ("make-subset-by-properties", &[])
            }
        };
        self.command(name, inputs, o.words);
    }
}

/// The options of one command, as words.
#[derive(Default)]
struct Options {
    words: Vec<String>,
}

impl Options {
    fn option(&mut self, name: &str, value: &str) {
        self.words.extend([name.to_string(), value.to_string()]);
    }

    fn one(&mut self, name: &str, value: &Option<String>) {
        if let Some(value) = value {
            self.option(name, value);
        }
    }

    fn all(&mut self, name: &str, values: &[String]) {
        values.iter().for_each(|value| self.option(name, value));
    }

    fn pairs(&mut self, name: &str, pairs: &[(String, String)]) {
        for (a, b) in pairs {
            self.words.extend([name.to_string(), a.clone(), b.clone()]);
        }
    }

    fn triples(&mut self, name: &str, triples: &[(String, String, String)]) {
        for (a, b, c) in triples {
            self.words.extend([name.to_string(), a.clone(), b.clone(), c.clone()]);
        }
    }

    /// An option that takes no value.
    fn flag(&mut self, name: &str, on: bool) {
        if on {
            self.words.push(name.to_string());
        }
    }

    fn switch(&mut self, name: &str, value: Option<bool>) {
        if let Some(on) = value {
            self.option(name, if on { "true" } else { "false" });
        }
    }

    /// A switch that is off where it is not given.
    fn on(&mut self, name: &str, on: bool) {
        self.switch(name, on.then_some(true));
    }

    fn judged(&mut self, name: &str, value: &Option<Switch>) {
        match value {
            Some(Switch::Bool(on)) => self.switch(name, Some(*on)),
            Some(Switch::Text(text)) => self.option(name, text),
            None => {}
        }
    }

    fn selection(&mut self, s: &SelectionSpec) {
        self.all("--base-iri", &s.base_iri);
        self.all("--term", &s.terms);
        self.all("--term-file", &s.term_files);
        self.all("--include-term", &s.include_terms);
        self.all("--include-terms", &s.include_term_files);
        self.all("--exclude-term", &s.exclude_terms);
        self.all("--exclude-terms", &s.exclude_term_files);
        self.all("--select", &s.selects);
        self.all("--axioms", &s.axioms);
        self.judged("--trim", &s.trim);
        self.judged("--signature", &s.signature);
        self.judged("--preserve-structure", &s.preserve_structure);
        self.judged("--allow-punning", &s.allow_punning);
        self.all("--drop-axiom-annotations", &s.drop_axiom_annotations);
    }

    fn annotate(&mut self, a: &AnnotateSpec) {
        self.flag("--remove-annotations", a.remove_annotations);
        self.one("--ontology-iri", &a.ontology_iri);
        self.one("--version-iri", &a.version_iri);
        self.pairs("--annotation", &a.annotations);
        self.pairs("--link-annotation", &a.link_annotations);
        self.triples("--language-annotation", &a.language_annotations);
        self.triples("--typed-annotation", &a.typed_annotations);
        // A pair for each option, and with the last a word that makes none.
        let mut left = &a.axiom_annotations[..];
        while !left.is_empty() {
            let (given, rest) = left.split_at(if left.len() == 3 { 3 } else { left.len().min(2) });
            self.words.push("--axiom-annotation".to_string());
            self.words.extend(given.iter().cloned());
            left = rest;
        }
        self.all("--annotation-file", &a.annotation_files);
        self.on("--interpolate", a.interpolate);
        self.on("--annotate-defined-by", a.annotate_defined_by);
        self.on("--annotate-derived-from", a.annotate_derived_from);
    }

    /// Each option with its values.
    fn groups(&self) -> impl Iterator<Item = &[String]> {
        let starts: Vec<usize> = (0..self.words.len()).filter(|&i| self.words[i].starts_with("--")).collect();
        let ends: Vec<usize> = starts.iter().skip(1).copied().chain([self.words.len()]).collect();
        starts.into_iter().zip(ends).map(|(from, to)| &self.words[from..to])
    }
}

/// Whether `input` is the address of an ontology, as against a file.
fn is_address(input: &str) -> bool {
    input.starts_with("http://") || input.starts_with("https://")
}

fn joined(name: &str, args: &[String]) -> String {
    std::iter::once(name.to_string()).chain(args.iter().map(|arg| word(arg))).collect::<Vec<_>>().join(" ")
}

/// `text` as one word of a command line: as it is where a shell reads it as
/// itself, and in quotes where it would not.
pub(crate) fn word(text: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "_-./:=@%+,^".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        return text.to_string();
    }
    if text.contains(HELD_OPEN) {
        // A command stands in the word, which a shell runs in double quotes and
        // not in single ones. What it is made of is its own.
        let mut out = String::from("\"");
        let mut command = false;
        for c in text.chars() {
            command = match c {
                HELD_OPEN => true,
                HELD_CLOSE => false,
                _ => command,
            };
            if !command && matches!(c, '"' | '\\' | '$' | '`') {
                out.push('\\');
            }
            out.push(c);
        }
        out.push('"');
        return out;
    }
    if !text.contains(['"', '\\', '$', '`']) {
        return format!("\"{text}\"");
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The test of a branch, as a shell writes it.
fn test(condition: &Condition) -> String {
    match condition {
        Condition::FileExists(f) => format!("[ -f {} ]", word(f)),
        Condition::FileNonEmpty(f) => format!("[ -s {} ]", word(f)),
        Condition::FileMissing(f) => format!("[ ! -f {} ]", word(f)),
        Condition::DirExists(f) => format!("[ -d {} ]", word(f)),
        Condition::Shell(text) => text.clone(),
    }
}

/// `words` with `file` after them, as where what they print goes.
fn into_file(words: String, file: &str, append: bool) -> String {
    format!("{words} {} {}", if append { ">>" } else { ">" }, word(file))
}

fn file_operation(op: &FileOp) -> String {
    let with = |name: &str, flags: &[(&str, bool)], words: &[&[String]]| -> String {
        let flags = flags.iter().filter(|(_, on)| *on).map(|(flag, _)| flag.to_string());
        let words = words.iter().flat_map(|words| words.iter().map(|w| word(w)));
        std::iter::once(name.to_string()).chain(flags).chain(words).collect::<Vec<_>>().join(" ")
    };
    match op {
        FileOp::Copy { src, dst, recursive, relative, rsync } => with(
            if *rsync { "rsync" } else { "cp" },
            &[("-r", *recursive), ("-R", *relative)],
            &[src, std::slice::from_ref(dst)],
        ),
        FileOp::Move { src, dst } => with("mv", &[], &[src, std::slice::from_ref(dst)]),
        FileOp::Remove { paths, recursive, force } => {
            let flag = match (recursive, force) {
                (true, true) => "-rf",
                (true, false) => "-r",
                _ => "-f",
            };
            with("rm", &[(flag, *recursive || *force)], &[paths])
        }
        FileOp::Mkdir { paths, parents } => with("mkdir", &[("-p", *parents)], &[paths]),
        FileOp::Touch { paths } => with("touch", &[], &[paths]),
        FileOp::Concat { src, dst, append } => into_file(with("cat", &[], &[src]), dst, *append),
        FileOp::Sort { input, output, unique, reads_first } => {
            let sort = |more: &[String]| with("sort", &[("-u", *unique)], &[input.as_slice(), more]);
            match reads_first {
                true => sort(&["-o".to_string(), output.clone()]),
                false => into_file(sort(&[]), output, false),
            }
        }
        FileOp::Print { message, dst, append, newline } => {
            let words = if message.is_empty() { Vec::new() } else { vec![message.clone()] };
            let line = with("echo", &[("-n", !*newline)], &[&words]);
            match dst {
                Some(dst) => into_file(line, dst, *append),
                None => line,
            }
        }
        FileOp::Fetch { url, dst, coding, headers, form, server_time, create_dirs, netrc, limits } => {
            fetch(url, dst, *coding, headers, form, *server_time, *create_dirs, *netrc, limits)
        }
        FileOp::BabelonMerge { inputs, output, sort_tables, drop_unknown_columns, update_translations } => {
            let mut o = Options { words: vec!["merge".to_string()] };
            o.words.extend(inputs.iter().cloned());
            o.switch("--sort-tables", Some(*sort_tables));
            o.switch("--drop-unknown-columns", Some(*drop_unknown_columns));
            o.switch("--update-translations", Some(*update_translations));
            o.option("--output", output);
            joined("babelon", &o.words)
        }
        FileOp::BabelonPrepare {
            input,
            oak_adapter,
            language_code,
            fields,
            term_list,
            output,
            output_source_changed,
            output_not_translated,
            include_not_translated,
            update_translation_status,
            sort_tables,
            drop_unknown_columns,
        } => {
            let mut o = Options { words: vec!["prepare-translation".to_string()] };
            o.words.extend(input.clone());
            o.option("--oak-adapter", oak_adapter);
            o.option("--language-code", language_code);
            o.all("--field", fields);
            o.one("--term-list", term_list);
            o.switch("--include-not-translated", Some(*include_not_translated));
            o.switch("--update-translation-status", Some(*update_translation_status));
            o.switch("--sort-tables", Some(*sort_tables));
            o.switch("--drop-unknown-columns", Some(*drop_unknown_columns));
            o.one("--output", output);
            o.one("--output-source-changed", output_source_changed);
            o.one("--output-not-translated", output_not_translated);
            joined("babelon", &o.words)
        }
    }
}

/// A fetch, in the words of the program that asks for a coding, dates its file and
/// logs in as it does.
#[allow(clippy::too_many_arguments)]
fn fetch(
    url: &str,
    dst: &str,
    coding: Coding,
    headers: &[String],
    form: &[FormField],
    server_time: bool,
    create_dirs: bool,
    netrc: Netrc,
    limits: &Limits,
) -> String {
    let mut o = Options::default();
    let time = |time: Option<std::time::Duration>| time.map(|time| time.as_secs_f64().to_string());
    let (connect, silence) = (time(limits.connect), time(limits.silence));
    let rate = limits.rate.map(|rate| rate.to_string());
    if matches!(coding, Coding::Identity | Coding::DecodedUnlessGzipFile) {
        if matches!(coding, Coding::DecodedUnlessGzipFile) {
            o.words.push("--compression=auto".to_string());
        }
        o.flag("--no-use-server-timestamps", !server_time);
        o.flag("--retry-connrefused", limits.refused);
        o.one("--tries", &limits.tries.map(|tries| tries.to_string()));
        o.one("--waitretry", &time(limits.longest_delay));
        o.one("--timeout", &connect);
        o.one("--read-timeout", &silence.filter(|_| limits.silence != limits.connect));
        o.one("--limit-rate", &rate);
        o.all("--header", headers);
        o.words.push(url.to_string());
        o.option("-O", dst);
        return joined("wget", &o.words);
    }
    o.flag("-L", true);
    o.flag("--compressed", matches!(coding, Coding::Decoded));
    o.flag("-R", server_time);
    o.flag("--create-dirs", create_dirs);
    o.flag("--netrc", netrc == Netrc::Sent);
    o.all("-H", headers);
    for field in form {
        let value = match (&field.value, &field.file) {
            (Some(value), _) if field.name.is_empty() => format!("={value}"),
            (Some(value), _) => format!("{}={value}", field.name),
            (None, file) => format!("{}@{}", field.name, file.as_deref().unwrap_or_default()),
        };
        o.option("--data-urlencode", &value);
    }
    o.one("--retry", &limits.tries.map(|tries| tries.saturating_sub(1).to_string()));
    o.one("--retry-delay", &time(limits.delay));
    o.one("--retry-max-time", &time(limits.retry_time));
    o.one("--max-time", &time(limits.time));
    o.one("--connect-timeout", &connect);
    o.one("--limit-rate", &rate);
    o.words.push(url.to_string());
    o.option("-o", dst);
    joined("curl", &o.words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::odk::planner::opening_robot_input;
    use crate::odk::robot::parse_recipe_line;

    fn said(line: &str) -> Vec<String> {
        let (steps, input) = (parse_recipe_line(line, "robot"), opening_robot_input(line, "robot"));
        let recipe = Recipe {
            target: "t.owl",
            input: input.as_deref(),
            steps: &steps,
            writes_at_the_end: false,
            printed_to: None,
            launcher: "robot",
        };
        lines(&recipe).into_iter().map(|line| line.text).collect()
    }

    /// What `lines` do: the ontology the first of them that opens one opens, and the
    /// steps they are read as.
    fn read(lines: &[String]) -> Vec<String> {
        let opens = lines.iter().find_map(|line| opening_robot_input(line, "robot"));
        let steps = lines.iter().flat_map(|line| parse_recipe_line(line, "robot"));
        std::iter::once(format!("{opens:?}")).chain(steps.map(|step| format!("{step:?}"))).collect()
    }

    /// Every command a recipe is written with, with every option a step holds: what is
    /// said of a line does what the line does.
    #[test]
    fn a_line_said_of_steps_reads_back_as_them() {
        for line in [
            "robot merge -i a.owl -i b.owl --input-iri http://example.org/c.owl --collapse-import-closure false \
             --include-annotations true --annotate-defined-by true --annotate-derived-from true -o c.owl",
            "robot merge --inputs 'parts/*.owl' -o c.owl",
            "robot unmerge -i a.owl -i b.owl -i c.owl -o d.owl",
            "robot merge -i a.owl merge --catalog c.xml -i b.owl unmerge -i d.owl -o e.owl",
            "robot merge --catalog c.xml -i a.owl unmerge -i b.owl unmerge --catalog c.xml -i d.owl -o e.owl",
            "robot reason -i a.owl -r ELK -e asserted-only -t structural --annotate-inferred-axioms true \
             --exclude-external-entities true -T true -s true -n true -m false -x true -A 'SubClass' -A ClassAssertion \
             --properties RO:1 -o c.owl",
            "robot relax -i a.owl --include-subclass-of true reduce -r ELK -s true -p true -c true -o c.owl",
            "robot materialize -i a.owl -r ELK -n true -t RO:1 -T terms.txt -o c.owl",
            "robot remove -i a.owl --base-iri http://example.org/A_ -t A:1 -T t.txt -n A:2 -N n.txt -e A:3 -E e.txt \
             -s 'self descendants' -a 'subclass equivalent' -r false -S true -p maybe --allow-punning true \
             -d rdfs:label -o c.owl",
            "robot filter -i a.owl --select \"<http://example.org/A_*>\" --trim true -o c.owl",
            "robot annotate -i a.owl -R -O http://example.org/o -V http://example.org/v -a rdfs:comment 'it'\"'\"'s $5' \
             -k dc:source http://example.org/s -l rdfs:label 'a b' en -t dc:date 2020 xsd:date -x rdfs:label x dc:source -x s rdfs:label y \
             -A more.owl --interpolate true --annotate-defined-by true --annotate-derived-from true -o c.owl",
            "robot annotate -i a.owl -x rdfs:label x reduce annotate -x rdfs:label y rdfs:label -o c.owl",
            "robot convert -i a.owl -f obo --clean-obo 'simple merge-comments' --check false -o c.obo",
            "robot query -i a.owl -f tsv --use-graphs true --query q.rq q.tsv --query r.rq r.tsv --construct c.rq c.ttl",
            "robot query -i a.owl --tdb true --queries q.rq r.rq --output-dir reports",
            "robot query -i a.owl --update u.ru --update v.ru --temporary-file true -o c.owl",
            "robot repair -i a.owl --invalid-references true -a rdfs:seeAlso -A props.txt -o c.owl",
            "robot collapse -i a.owl -r A:1 -R p.txt -t 3 -o c.owl",
            "robot template --template a.tsv --template b.tsv --force true -o c.owl",
            "robot template --template a.tsv -E e.tsv -E unread.tsv -o c.owl",
            "robot template -i a.owl --merge-before --collapse-import-closure true --ancestors --template a.tsv -o c.owl",
            "robot rename -i a.owl -m m.tsv --mapping A:1 A:2 -r p.tsv --allow-missing-entities true \
             --allow-duplicates true -o c.owl",
            "robot extract -i a.owl -m BOT -t A:1 -T t.txt --copy-ontology-annotations true --individuals exclude \
             --force true -o c.owl",
            "robot extract -i a.owl -m MIREOT --branch-from-term A:1 --branch-from-terms b.txt --lower-term A:2 \
             --lower-terms l.txt --upper-term A:3 --upper-terms u.txt --intermediates none -o c.owl",
            "robot expand -i a.owl -t RO:1 -T e.txt -n RO:2 -N n.txt -o c.owl",
            "robot odk:normalize -i a.owl --base-iri http://example.org/ --subset-decls true --merge-axioms true \
             --add-source true -o c.owl",
            "robot odk:normalize -i a.owl --synonym-decls true -o c.owl",
            "robot odk:subset -i a.owl --subset mini -r WHELK -a true --fill-gaps false -q 'A:1 some A:2' -t A:3 \
             -T t.txt -o c.owl",
            "robot uberon:merge-equivalent-sets -i a.owl -s A=1 -l B=2 -c D -d C=3 -p E -r whelk -o c.owl",
            "robot uberon:merge-species -i a.owl -b b.tsv -t NCBITaxon:1 -s '(x)' -p RO:1 -q RO:2 -x -g -G -d -o c.owl",
            "robot flybase:rewrite-def -i a.owl -s -d -D --no-ids --include-obsolete -f FB --add-annotation 'a b' \
             --add-annotation-iri 'c d' -o c.owl",
            "robot kgcl:mint -i a.owl --temp-id-prefix http://example.org/T_ --id-range-name bot --id-range-file i.owl -o c.owl",
            "robot kgcl:mint -i a.owl --temp-id-prefix http://example.org/T_ --minted-id-prefix http://example.org/X_ --min-id 1 --max-id 9 --pad-width 4 --minted-from-property http://example.org/from --keep-deprecated -o c.owl",
            "robot upheno:extract-upheno-relations -i a.owl -r U:1 -t U:2 -T t.txt -p U:3 -P p.txt -o c.owl",
            "robot merge -i a.owl uberon:create-species-subset --taxon NCBITaxon:9606 --write-tags-to t.ofn -o c.owl",
            "robot odk:extract-orcids -i a.owl --orcid-file o.owl --property dc:creator annotate -O http://example.org/o -o c.owl",
            "robot report -i a.owl --fail-on none -o r.tsv",
            "robot diff --left a.owl --right b.owl -o d.txt",
            "robot --add-prefix 'a: http://example.org/a' --prefixes p.json merge -i a.owl annotate -O http://example.org/o",
            "robot merge -i a.owl template --merge-after --add-prefixes p.json --prefix 'b: http://example.org/b' \
             --template a.tsv convert --noprefixes -o c.owl",
            "robot merge -i a.owl -o b.owl reason reduce -o c.owl",
            "robot convert -I https://example.org/a.owl -o c.owl",
            "babelon convert a.tsv --output-format json -o a.json",
            "babelon merge a.tsv b.tsv --sort-tables false --drop-unknown-columns true --update-translations true -o c.tsv",
            "babelon prepare-translation a.tsv --oak-adapter pronto:a.obo --language-code fr --field rdfs:label \
             --term-list t.txt --include-not-translated true --update-translation-status false --sort-tables false \
             --drop-unknown-columns true -o b.tsv --output-source-changed c.tsv --output-not-translated d.tsv",
            "cp -r a b c && rsync -rR a/b.owl d && mv a b && rm -rf a && rm b && mkdir -p a/b && touch 'a b'",
            "cat a b > c && cat c >> d && sort -u a -o b && sort < a > b",
            "echo -n 'it costs $5' > a && echo >> a && echo done",
            "wget http://example.org/a.gz -O a.gz && wget --compression=auto http://example.org/a -O a",
            "wget --header 'accept: text/turtle' --header=X-One: http://example.org/a -O a",
            "wget --tries 20 --waitretry 5 --timeout 9 --read-timeout 1.5 http://example.org/a -O a",
            "curl --retry 4 --max-time 200 http://example.org/a -o a",
            "curl -L --compressed -R --create-dirs --netrc -H 'accept: text/turtle' http://example.org/a -o a",
            "curl --data-urlencode 'query=a b' --data-urlencode query@q.rq http://example.org/a > a",
            "jq '.a | keys' a.json && sssom convert -i a.tsv -o b.owl && make a.txt IMP=false",
            "robot verify -i a.owl --queries q.rq || true",
            "robot convert -i a.owl -o b.owl || { cat b.owl && exit 1; }",
            "if [ -f a ]; then cp a b; if [ -s b ]; then echo some; else echo none; fi; else robot merge -i b.owl -o c.owl; fi",
            "if [ \"$X\" = y ]; then sed -i s/a/b/ c; fi",
            "if [ ! -f 'late one.in' ]; then cp a b; fi",
            "for i in a b; do echo $i; done",
            "ontology-release-runner a.owl --outdir oort --simple --reasoner elk",
        ] {
            let said = said(line);
            assert_eq!(read(&said), read(&[line.to_string()]), "{line}\n{}", said.join("\n"));
        }
    }
}
