//! The vocabulary a plan is written in: the operations a build step can be, and
//! the steps themselves.
//!
//! This is contract, not ingest. A plan names these whether it was written by
//! ingest ([`crate::odk`]) or by hand in `owlmake.yaml`, and the executor
//! ([`crate::build`]) knows only these — never where they came from.

use crate::build::recipe::FileOp;
use crate::cmd::Switch;

/// A mapped, executable operation: one stage of a pipeline, threading the
/// in-flight ontology model.
#[derive(Debug, Clone)]
pub enum Op {
    /// `merge` — merge the explicit `--input` files (and their import closures,
    /// resolved via the catalog) into the current ontology.
    Merge {
        inputs: Vec<String>,
        /// `--inputs`: patterns of file names. The files there are of each when
        /// the step runs, those an earlier step made among them, are read after
        /// `inputs`, in name order.
        inputs_matching: Vec<String>,
        /// `--collapse-import-closure` (default true): merge the import
        /// closure in and drop the `owl:imports` declarations. When set to false
        /// the current ontology keeps its imports as declarations and their
        /// axioms are NOT merged — they remain a read-only reasoning closure
        /// until a later collapsing merge — and each input gives its own axioms.
        collapse_import_closure: Option<bool>,
        /// `--include-annotations`: the inputs' ontology annotations join the
        /// current ontology's.
        include_annotations: bool,
        /// `--annotate-defined-by`: each entity with no `rdfs:isDefinedBy` is
        /// defined by the ontology that names it.
        annotate_defined_by: bool,
        /// `--annotate-derived-from`: each axiom says with `prov:wasDerivedFrom`
        /// which ontology it came from.
        annotate_derived_from: bool,
        /// `--catalog`: what the inputs find their imports by, and an IRI among
        /// them its file, where that is not the catalog the chain opened by.
        catalog: Option<String>,
    },
    /// `unmerge` — remove a second ontology's axioms from the current one.
    Unmerge {
        second_input: Option<String>,
        /// `--inputs PATTERN`: every file the pattern names when the step runs, each
        /// removed in turn. Where there is no ontology to remove from, the first of
        /// them is the one the others are removed from.
        matching: Option<String>,
        /// As for a merge.
        catalog: Option<String>,
    },
    Reason {
        reasoner: Option<String>,
        equivalent_classes_allowed: Option<String>,
        exclude_tautologies: Option<String>,
        annotate_inferred_axioms: Option<bool>,
        /// owlmake's own flag (default false): continue past unsatisfiable classes
        /// instead of failing. A release built over an incoherent ontology is
        /// silently wrong rather than obviously wrong — every subclass axiom of an
        /// unsatisfiable class is redundant, so a later `reduce` strips the
        /// hierarchy — so this must be opted into per recipe, never assumed.
        allow_incoherent: Option<bool>,
        /// `-X`/`--exclude-external-entities`: do not assert inferred axioms
        /// whose subject is an external (imported) entity. MONDO's `reasoned.owl`
        /// sets this so only MONDO classifications are added.
        exclude_external_entities: Option<bool>,
        /// `-T`/`--exclude-owl-thing`: do not assert `X ⊑ owl:Thing`
        /// subsumptions. MONDO's `reasoned.owl` sets `-T true`, so its reasoned
        /// hierarchy carries no trivial owl:Thing parents (~4.8k for MONDO).
        exclude_owl_thing: Option<bool>,
        /// `-s`/`--remove-redundant-subclass-axioms` (default true): run a
        /// `reduce` after asserting. EFO sets `-s true` explicitly.
        remove_redundant_subclass_axioms: Option<bool>,
        /// `-n`/`--create-new-ontology` (default false): output ONLY the
        /// inferred axioms in a fresh ontology.
        create_new_ontology: Option<bool>,
        /// `-m`/`--create-new-ontology-with-annotations` (default false):
        /// like `-n`, also copying entity annotations. EFO sets `-m false`.
        create_new_ontology_with_annotations: Option<bool>,
        /// `-x`/`--exclude-duplicate-axioms` (default false): do not assert
        /// an inferred axiom that is already present.
        exclude_duplicate_axioms: Option<bool>,
        /// `-d`/`--include-indirect` (default false): assert every superclass
        /// and type, not the direct ones alone.
        include_indirect: Option<bool>,
        /// `-D`/`--dump-unsatisfiable`: the file a module of the unsatisfiable
        /// classes is written to where there are any.
        dump_unsatisfiable: Option<String>,
        /// `-A`/`--axiom-generators`: the inference types to assert, as the
        /// recipe spells them; empty is the command's default, `SubClass`.
        axiom_generators: Vec<String>,
        /// `--properties`: the object properties the `PropertyAssertion`
        /// generator is restricted to; empty is every named object property.
        properties: Vec<String>,
    },
    Relax {
        /// `relax --include-subclass-of` (default false): also weaken
        /// standalone `SubClassOf(C, R exactly|min n F)` axioms to existentials.
        /// The default relaxes ONLY EquivalentClasses, so this is off unless
        /// the recipe sets it (e.g. UBERON's `relax --include-subclass-of true`).
        include_subclass_of: bool,
    },
    Reduce {
        reasoner: Option<String>,
        /// `reduce --include-subproperties` (default false): also let a
        /// sub-property existential dominate (`R' ⊑ R` so `∃R'.F ⊑ ∃R.F`). Off
        /// unless the recipe sets it (e.g. UBERON's
        /// `REDUCE_OPTIONS = --include-subproperties true`).
        include_subproperties: Option<bool>,
        /// `--preserve-annotated-axioms`: keep a redundant axiom that carries
        /// annotations.
        preserve_annotated_axioms: bool,
        /// `--named-classes-only`: reduce only axioms between named classes.
        named_classes_only: bool,
    },
    Materialize {
        /// `-r/--reasoner`: the reasoner the ontology is checked with.
        reasoner: Option<String>,
        /// `-n/--create-new-ontology`: check only, and keep the input as it was.
        create_new_ontology: Option<bool>,
        properties: Vec<String>,
        term_files: Vec<String>,
    },
    Remove(SelectionSpec),
    Filter(SelectionSpec),
    Annotate(AnnotateSpec),
    Convert {
        format: Option<String>,
        clean_obo: Option<String>,
        /// The step's OWN `-o/--output`, when it names one. A single rule can build
        /// two files at once — MONDO's `mondo.owl` rule writes the artefact with
        /// `annotate … -o` and then a SECOND file with `convert -f ofn -o
        /// tmp/mondo.owl.ofn` — so an explicit `--format` may belong to a
        /// different output than the one being built.
        output: Option<String>,
        /// `--check false`: write an OBO document whose frames repeat a
        /// single-valued tag, instead of refusing it.
        check: Option<bool>,
    },
    /// `query` — SPARQL `--update` (transforms the model) and/or `--query`/
    /// `--select`/`--construct FILE OUTPUT` (writes a result file). owlmake runs
    /// these through its in-memory SPARQL engine.
    Query {
        updates: Vec<String>,
        /// `(query_file, output_file)` for SELECT (`--query`/`--select`).
        selects: Vec<(String, String)>,
        /// `(query_file, output_file)` for `--construct`.
        constructs: Vec<(String, String)>,
        /// `--queries` where the plan names no file for their results: the query
        /// files whose results go to `output_dir`, each named after its query.
        /// With no `format` a query's form gives the name its extension
        /// ([`Op::side_outputs`]), so which file one writes is known when the
        /// query is read, as the step runs.
        queries: Vec<String>,
        /// The folder the results of `queries` go to; without one it is the
        /// directory the build runs in.
        output_dir: Option<String>,
        format: Option<String>,
        /// `-g,--use-graphs`: query the root ontology UNIONED with its
        /// import closure rather than the root's own axioms. It decides which
        /// triples the query sees, so it is part of what the recipe produces —
        /// without it ECTO's `custom_reports` yields 24 rows where the closure
        /// yields 19,677.
        use_graphs: bool,
        /// `-t,--tdb`: the queries are asked of the input document as a dataset on disk
        /// holds it (`crate::sparql`'s `dataset`), and not of the ontology in it. The rows
        /// of a `SELECT` with no `ORDER BY` are in the order of that dataset's indexes, as
        /// the 36,080 of MONDO's `reports/mondo_base_current_release-report.tsv` are,
        /// which `reports/mondo_release_diff_changed_terms.tsv` is made of.
        tdb: bool,
    },
    /// `repair`: merge the annotations of axioms that are otherwise the same,
    /// and migrate every reference to a deprecated entity to its replacement.
    Repair {
        invalid_references: bool,
        merge_axiom_annotations: bool,
        /// The annotation properties, as written, whose assertions on a
        /// deprecated entity move to its replacement.
        annotation_properties: Vec<String>,
        /// A file listing more of them, one per line.
        annotation_properties_file: Option<String>,
        /// `--output-iri`: the IRI the ontology is said to be loaded from after this.
        /// It keeps its own.
        output_iri: Option<String>,
    },
    /// `upheno:extract-upheno-relations` — materialise uPheno's phenotype
    /// shortcut relations (`UPHENO:0000001`/`0000003`/`0000002`) from the EQ
    /// definitions of the classes the roots reach. An op rather than a CLI
    /// command because uPheno chains it between `merge` and `remove`, so it has
    /// to thread the model.
    ExtractUphenoRelations {
        relations: Vec<String>,
        terms: Vec<String>,
        term_files: Vec<String>,
        roots: Vec<String>,
        root_files: Vec<String>,
    },
    /// `mint` (KGCL `kgcl:mint`) — replace temporary IDs with definitive ones
    /// drawn from a range, as an `allocate-definitive-ids` target does.
    Mint {
        temp_id_prefix: String,
        /// The range, where the command states it: what its IRIs begin with, its
        /// first number, the one above its last, and how many digits an ID has.
        minted_id_prefix: Option<String>,
        min_id: Option<String>,
        max_id: Option<String>,
        pad_width: Option<String>,
        /// Whose range of an ID policy it is otherwise.
        id_range_name: Option<String>,
        /// The ID-range files there are to draw from. The command draws from
        /// one: none, or more than one, fails it.
        id_ranges: Vec<String>,
        minted_from_property: Option<String>,
        keep_deprecated: bool,
    },
    /// `collapse` — remove intermediate classes with fewer than `threshold`
    /// named subclasses, bridging the hierarchy across them. `threshold` is the
    /// recipe's text, read as an integer when the step runs.
    Collapse {
        precious: Vec<String>,
        precious_files: Vec<String>,
        threshold: Option<String>,
    },
    /// `normalize` (recipes spell it `odk:normalize`) — inject subset /
    /// synonym-type subproperty declarations.
    Normalize {
        base_iris: Vec<String>,
        /// `--merge-axioms`: first merge the axioms that are the same but for their
        /// annotations.
        merge_axioms: bool,
        subset_decls: bool,
        synonym_decls: bool,
        /// `--add-source`: annotate the ontology with `dc:source <version IRI>`.
        /// Every import module carries one, so without the flag a module loses its
        /// provenance annotation.
        add_source: bool,
    },
    /// The prefix options in force from here. The commands that follow read their
    /// CURIEs with a context made afresh from them ([`crate::context`]): the
    /// built-in map, or the `--prefixes FILE` in its place, or none with
    /// `--noprefixes`, then each `--add-prefixes FILE`, `--prefix` and
    /// `--add-prefix "foo: http://bar"`. What they ADD is declared by the document
    /// written next, whether or not any axiom uses it, and nothing else they bind
    /// is.
    ///
    /// A chain gives each of its commands the options its command line states
    /// before the first command, and the command's own, so a step stands wherever
    /// that set changes: at the head of a chain that states any, before a command
    /// with options of its own, and before the command after it. CL's
    /// `components/hra_subset.owl` is `robot --add-prefix "obo: …" annotate …`; a
    /// repository that uses its context runs every command as
    /// `robot --add-prefixes config/context.json …`, and ODK's component rule
    /// runs `template --add-prefixes config/context.json …`, whose bindings the
    /// `annotate` and `convert` after it do not have. A file is read when the
    /// step runs, from the repository's directory.
    Prefixes {
        prefixes: Option<String>,
        noprefixes: bool,
        add_prefixes: Vec<String>,
        prefix: Vec<String>,
        add_prefix: Vec<String>,
    },
    /// `template` — generate axioms from template tables (a row of template
    /// strings over a table of terms). The step yields the generated axioms'
    /// own ontology, or under `merge` its input with the axioms added.
    Template {
        templates: Vec<String>,
        /// `--external-template`: the table whose second row holds the template
        /// strings of every table of `templates`, which have none themselves.
        external_template: Option<String>,
        /// The input, keeping its IRIs, annotations and prefixes, with the
        /// generated axioms added, counts as changed whatever they add.
        merge: bool,
        /// Under `merge`, the input's imports are taken out of it: the merged
        /// ontology imports nothing, and the imports' axioms stay out.
        collapse_import_closure: bool,
        /// `--ancestors`: the generated axioms' terms the input names come
        /// with the ancestors the input gives them, and their labels.
        ancestors: bool,
        /// `--force true`: a row the tables cannot be read into is reported and
        /// skipped. Without it such a row fails the step.
        force: bool,
        /// `--errors FILE`: the table each such row is written to, where there is one.
        errors: Option<String>,
    },
    /// `rename` — give entities new IRIs, from a mappings table, `--mapping`
    /// pairs and a prefix-mappings table.
    Rename {
        mappings: Option<String>,
        /// The `--mapping OLD NEW` pairs, in recipe order.
        mapping: Vec<(String, String)>,
        prefix_mappings: Option<String>,
        allow_missing: bool,
        /// `--allow-duplicates true`: two rows of the mappings table may give
        /// the same new IRI.
        allow_duplicates: bool,
    },
    /// `extract` — extract a module for a seed term set.
    Extract {
        method: String,
        terms: Vec<String>,
        term_files: Vec<String>,
        copy_ontology_annotations: bool,
        individuals: Option<String>,
        /// ROBOT MIREOT `--branch-from-term`/`--branch-from-terms`: each root
        /// pulls in its whole descendant subtree. UBERON's `tmp/xao-ls-bridged.owl`
        /// is `extract --method MIREOT --branch-from-term XAO:1000000`, and
        /// dropping the root left the extract with no seed at all.
        branch_from_terms: Vec<String>,
        branch_from_term_files: Vec<String>,
        /// MIREOT `--lower-term`/`--lower-terms`: the terms whose ancestors
        /// are extracted.
        lower_terms: Vec<String>,
        lower_term_files: Vec<String>,
        /// MIREOT `--upper-term`/`--upper-terms`: the terms a climb stops at.
        upper_terms: Vec<String>,
        upper_term_files: Vec<String>,
        /// `--intermediates`: `all`, `minimal` or `none`; `all` when unset.
        intermediates: Option<String>,
        /// `--force true`: extract even when the ontology names none of the
        /// terms, which otherwise fails the step.
        force: bool,
        /// `--imports exclude`: the module is of the ontology's own axioms.
        exclude_imports: bool,
        /// `--annotate-with-source true`: the module says which ontology defines
        /// each entity.
        annotate_with_source: bool,
        /// `--sources`: the table that gives an entity the ontology that defines it.
        sources: Option<String>,
        /// `--output-iri`: the module's IRI. A MIREOT module keeps the ontology's, and
        /// is said to be loaded from this one.
        output_iri: Option<String>,
    },
    /// Write the in-flight model to `path`, in the format the path's extension
    /// names, and go on with it: a command's `-o` part way through a chain. What
    /// the next command sees is the model, not the file.
    ///
    /// It is not bookkeeping: the file is the recipe's, and a later invocation
    /// may read it. EFO's mondo import writes `mondo_import.owl.tmp.owl` with its
    /// `extract`, and the invocations after it open that file.
    Write {
        path: String,
    },
    /// `merge-equivalent-sets` — collapse equivalent-class cliques by IRI-prefix
    /// priority. The priorities as given, `PREFIX=SCORE` or `PREFIX`.
    MergeEquivalentSets {
        iri_priority: Vec<String>,
        label_priority: Vec<String>,
        comment_priority: Vec<String>,
        definition_priority: Vec<String>,
        preserve: Vec<String>,
        reasoner: Option<String>,
    },
    /// `babelon convert` — read a Babelon translation TSV (relative to the
    /// ontology dir) and emit OWL annotation axioms. A *source* op: it ignores
    /// any piped model and produces a fresh one.
    Babelon {
        input: String,
        /// The recipe's own `-o`. A babelon conversion is a step of its own, so a
        /// later step that names this path reads it back off disk — HPO's
        /// `hp-<lang>.babelon.owl` rule does exactly that, writing `<target>.tmp`
        /// and then merging that file in. The file is therefore written as well as
        /// the model threaded; without it that merge has nothing to read.
        output: Option<String>,
        /// The recipe's `--output-format`. `owl` (the default) converts the table
        /// into annotation axioms; `json` writes the babelon JSON profile, which
        /// is not an ontology at all. Without it, `<ont>-all.babelon.json` receives
        /// OBO Graphs JSON instead of the table.
        format: Option<String>,
    },
    /// `expand` — expand `OMO:0002000` (defined by construct) macros.
    ///
    /// `expand_terms` is the ALLOW-list: with one, only those terms' macros run.
    /// CL builds its taxon views with `expand --expand-term RO:0002161`, which
    /// leaves `RO:0002175`'s macro, minting a named witness class per taxon
    /// assertion, unexpanded.
    Expand {
        expand_terms: Vec<String>,
        expand_term_files: Vec<String>,
        no_expand_terms: Vec<String>,
        no_expand_term_files: Vec<String>,
        /// `-c`/`--create-new-ontology` (default false): keep of the ontology
        /// the expansions alone.
        create_new_ontology: Option<bool>,
        /// `-a`/`--annotate-expansion-axioms` (default false): annotate each
        /// expansion with the property whose macro made it.
        annotate_expansion_axioms: Option<bool>,
    },
    /// `subset` (recipes spell it `odk:subset`) — extract an `oboInOwl:inSubset`
    /// slice (optionally with the classes it refers to), in either of its two
    /// modes. `subset` alone is inSubset mode; `queries`/`terms`/
    /// `term_files` select QUERY mode, which UBERON uses for all fourteen of its
    /// `*-minimal` subsets (`--query "BFO:0000050 some UBERON:…"`). Recording only
    /// `subset` left those with an empty selector — a step that ran and produced
    /// the wrong ontology instead of failing.
    Subset {
        subset: String,
        #[allow(clippy::struct_field_names)]
        queries: Vec<String>,
        terms: Vec<String>,
        term_files: Vec<String>,
        reasoner: Option<String>,
        ancestors: Option<bool>,
        /// `None` where the command does not say, which is `false`.
        fill_gaps: Option<bool>,
    },
    /// `uberon:merge-species` — fold species-specific classes into taxon-neutral
    /// ones to build a composite cross-species ontology.
    MergeSpecies {
        batch_file: Option<String>,
        extended: bool,
        gca_translate: bool,
        gca_delete: bool,
        remove_declarations: bool,
        taxon: Option<String>,
        suffix: Option<String>,
        properties: Vec<String>,
        included: Vec<String>,
    },
    /// `flybase:rewrite-def` — regenerate textual definitions (DOT genus–differentia
    /// prose and/or `$sub_PFX:1234` substitution). Used by the FlyBase-family
    /// preprocess step (dpo/fbbt/fbcv/cl).
    RewriteDef(RewriteDefSpec),
    /// The simple/"basic" release variant's core-class subset: keep only classes
    /// in the ontology's own OBO ID-space, dropping axioms that reference external
    /// classes.
    SimpleSubset {
        /// The ontology's OBO ID-space (e.g. `wbbt`). `None` keeps the ID space
        /// the ontology's own IRI names (`…/obo/<idspace>.owl`), for a build
        /// that has no ontology id.
        ont_id: Option<String>,
    },
    /// `--extract-ontology-subset [--fill-gaps] --subset NAME`: the named
    /// `oboInOwl:inSubset` slice, extended to its full graph-ancestor closure when
    /// `fill_gaps` is set, with whatever the slice leaves dangling pruned (UBERON's
    /// `common-anatomy.owl`).
    ExtractOntologySubset {
        subset: String,
        fill_gaps: bool,
    },
    /// `--extract-mingraph`: reduce the ontology to a minimal graph — class
    /// hierarchy, class labels and the property ontology — dropping every axiom
    /// that references an obsolete class (UBERON's composite `-basic`).
    ExtractMingraph,
    /// `--remove-axiom-annotations`: strip the annotations carried on each axiom,
    /// keeping the axiom itself.
    RemoveAxiomAnnotations,
    /// `--make-subset-by-properties [-f] PROPS…`: drop every axiom using an object
    /// property outside `properties`, first weakening a named-subject existential
    /// `SubClassOf` onto each super-property inside the set (UBERON's composite
    /// `-basic`).
    MakeSubsetByProperties {
        properties: Vec<String>,
    },
}

impl Op {
    /// A `merge` of `inputs` with every option at its default.
    pub fn plain_merge(inputs: Vec<String>) -> Op {
        Op::Merge {
            inputs,
            inputs_matching: Vec::new(),
            collapse_import_closure: None,
            include_annotations: false,
            annotate_defined_by: false,
            annotate_derived_from: false,
            catalog: None,
        }
    }

    /// The files an op may write that are not the ontology it hands on. A `query`
    /// writes its results: to the files the plan names, and for each of its
    /// `queries` to the file its `format` or each form of query makes. A `reason` writes the module
    /// of the unsatisfiable classes, and a `template` the table of the rows it cannot read. What
    /// asks this asks whether the step may be what makes a file.
    pub fn side_outputs(&self) -> Vec<String> {
        let Op::Query { selects, constructs, queries, output_dir, format, .. } = self else {
            return match self {
                Op::Reason { dump_unsatisfiable: file, .. } | Op::Template { errors: file, .. } => file.iter().cloned().collect(),
                _ => Vec::new(),
            };
        };
        let named = selects.iter().chain(constructs).map(|(_, out)| out.clone());
        let formats = format.as_deref().map_or(vec!["csv", "txt", "ttl"], |format| vec![format]);
        let listed = queries
            .iter()
            .flat_map(|query| formats.iter().map(|format| query_result(query, output_dir.as_deref(), format)));
        named.chain(listed).collect()
    }
}

/// The file a query that names no output has its result written to: in
/// `output_dir`, the query file's name with `format` in place of its extension.
pub fn query_result(query: &str, output_dir: Option<&str>, format: &str) -> String {
    let stem = std::path::Path::new(query).file_stem().map(|s| s.to_string_lossy()).unwrap_or_default();
    match output_dir.map(|dir| dir.trim_end_matches('/')) {
        None | Some("") => format!("{stem}.{format}"),
        Some(dir) => format!("{dir}/{stem}.{format}"),
    }
}

/// What `remove` and `filter` select, and how each judges an axiom against
/// the selection: every option the two commands share, as the recipe gives it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SelectionSpec {
    /// `--term`, `--term-file`: the terms the object set starts from.
    pub terms: Vec<String>,
    pub term_files: Vec<String>,
    /// `--include-term`, `--include-terms`: terms added to the selection.
    pub include_terms: Vec<String>,
    pub include_term_files: Vec<String>,
    /// `--exclude-term`, `--exclude-terms`: terms taken out of the selection.
    /// UBERON's `merged-partonomy.owl` is `remove --exclude-term BFO:0000050
    /// --select object-properties`: every object property but part_of goes.
    pub exclude_terms: Vec<String>,
    pub exclude_term_files: Vec<String>,
    /// `--select`: the selector groups, each mapping the set it is given.
    pub selects: Vec<String>,
    /// `--axioms`: the axiom types acted on. UBERON's `composite-*-basic.owl`
    /// is `filter --axioms "subclass equivalent annotation"`.
    pub axioms: Vec<String>,
    /// `--base-iri`: the namespaces `--axioms internal|external` judge an
    /// axiom's subjects by.
    pub base_iri: Vec<String>,
    /// `--trim`: whether any selected object takes an axiom (`remove`'s
    /// default) or every one must be selected (`filter`'s).
    pub trim: Option<Switch>,
    /// `--signature`: judge an axiom by the IRIs it names alone.
    pub signature: Option<Switch>,
    /// `--preserve-structure`: re-assert the hierarchy across what goes.
    pub preserve_structure: Option<Switch>,
    /// `--allow-punning`: a term naming entities of several kinds selects them
    /// all.
    pub allow_punning: Option<Switch>,
    /// `--drop-axiom-annotations`, every value in recipe order.
    pub drop_axiom_annotations: Vec<String>,
    /// `--ontology-iri`: the IRI of the ontology a `filter` makes, in place of the
    /// one it was made from. A `remove` makes none, and has no such option.
    pub ontology_iri: Option<String>,
}

impl SelectionSpec {
    /// Every term file the step reads.
    pub fn files(&self) -> impl Iterator<Item = &String> {
        self.term_files.iter().chain(&self.include_term_files).chain(&self.exclude_term_files)
    }
}

#[derive(Debug, Clone, Default)]
pub struct AnnotateSpec {
    pub ontology_iri: Option<String>,
    pub version_iri: Option<String>,
    /// `--annotation PROP VALUE`.
    pub annotations: Vec<(String, String)>,
    /// `--link-annotation PROP IRI`.
    pub link_annotations: Vec<(String, String)>,
    /// `--language-annotation PROP VALUE LANG`.
    pub language_annotations: Vec<(String, String, String)>,
    /// `--typed-annotation PROP VALUE TYPE`.
    pub typed_annotations: Vec<(String, String, String)>,
    /// `--axiom-annotation`: its values as the recipe gives them, read in
    /// `PROP VALUE` pairs.
    pub axiom_annotations: Vec<String>,
    /// `--annotation-file`: ontologies whose axioms and ontology annotations are
    /// merged in.
    pub annotation_files: Vec<String>,
    pub remove_annotations: bool,
    /// `--interpolate true`.
    pub interpolate: bool,
    /// `--annotate-defined-by true`.
    pub annotate_defined_by: bool,
    /// `--annotate-derived-from true`.
    pub annotate_derived_from: bool,
}

/// A parsed `flybase:rewrite-def` invocation.
#[derive(Debug, Clone, Default)]
pub struct RewriteDefSpec {
    pub sub: bool,
    pub dot: bool,
    pub null_definitions: bool,
    pub no_ids: bool,
    pub include_obsolete: bool,
    pub filter_prefix: Option<String>,
    /// Raw `"PROP VALUE"` strings for `--add-annotation` (literal value).
    pub add_annotation: Vec<String>,
    /// Raw `"PROP IRI"` strings for `--add-annotation-iri`.
    pub add_annotation_iri: Vec<String>,
}

/// Options of `remove` owlmake cannot execute (empty = fully covered). Factored
/// out so the same coverage rule applies whether a step came from ingest or was
/// hand-written in `owlmake.json`.
pub fn remove_gaps(spec: &SelectionSpec) -> Vec<String> {
    axiom_gaps("remove", &spec.axioms)
}

/// The `--axioms` values the classifier does not know
/// ([`crate::cmd::select::is_axiom_category`]): `tautologies`, which asks a
/// reasoner whether each axiom holds of every ontology, and any value that is
/// no axiom type. Every `--select` value runs — one that is no selector selects
/// nothing ([`crate::cmd::objects`]) — so none is a gap.
fn axiom_gaps(command: &str, axioms: &[String]) -> Vec<String> {
    axioms
        .iter()
        .flat_map(|a| a.split_whitespace())
        .filter(|a| !crate::cmd::select::is_axiom_category(a))
        .map(|a| format!("{command} --axioms {a}"))
        .collect()
}

/// Wrap a `remove` into a [`Step`], downgrading to [`Step::Partial`] when it
/// uses uncovered options.
pub fn remove_step(spec: SelectionSpec) -> Step {
    let gaps = remove_gaps(&spec);
    if gaps.is_empty() { Step::Op(Op::Remove(spec)) } else { Step::Partial { op: Op::Remove(spec), gaps } }
}

/// Options of `filter` owlmake cannot execute (empty = fully covered).
pub fn filter_gaps(spec: &SelectionSpec) -> Vec<String> {
    axiom_gaps("filter", &spec.axioms)
}

/// Wrap a `filter` into a [`Step`], downgrading to [`Step::Partial`] when it
/// uses uncovered options.
pub fn filter_step(spec: SelectionSpec) -> Step {
    let gaps = filter_gaps(&spec);
    if gaps.is_empty() { Step::Op(Op::Filter(spec)) } else { Step::Partial { op: Op::Filter(spec), gaps } }
}

/// One command of a [`Step::Capture`], or of a plan's own captures
/// ([`crate::plan::Plan::captures`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    /// The command line, run by `sh` from the build directory. Empty where
    /// the capture states `words`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    /// What the capture gives in place of a command's output: these words,
    /// one blank between them, each file a pattern names read off the build
    /// directory when the recipe is about to run. Or, alone, one of two texts
    /// ([`Choice`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<CaptureWord>,
    /// The command runs where a [`Choice`] takes a text that refers to it, and
    /// not at all where none does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_demand: bool,
    /// The command words owlmake cannot vouch for, as a shell step names its
    /// own ([`Step::Shell`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// What the command prints is read as the text of a variable assignment before it is
    /// used ([`Assigned`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_assignment: Option<Assigned>,
    /// What the command prints is the value of a variable (`NAME != COMMAND`): of the
    /// newlines it ends with only the last is dropped, and it is expanded where the
    /// variable is read. A `$$` in it is a `$`, and output with a `$` that refers to a
    /// variable fails the build.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub expanded: bool,
    /// What the command prints is used with one blank between its words and
    /// none before the first or after the last.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strip: bool,
    /// A step takes what the command prints where a shell would read one
    /// unquoted word: output that is not exactly one fails the step.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub word: bool,
    /// Each step that takes what the command prints takes it where it stands in single
    /// quotes: every character is text there but the `'` that would close them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single_quoted: bool,
    /// The command runs for what it does (`mkdir -p tmp`) and nothing is given what it
    /// prints: output that is more than blanks fails the build.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prints_nothing: bool,
    /// A line the build prints as it starts, in place of a command it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
    /// Values of rebuild switches, by the name of each (`MIR: 'false'`): the command runs
    /// in a run under every one of them, and in no other. Of a plan's own captures alone.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub under: std::collections::BTreeMap<String, String>,
    /// The capture is what a variable is, of its name: every step that reads the variable
    /// refers to this, and a run whose command line gives the variable a value gives them
    /// that. The command runs in such a run as well. Of a plan's own captures alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub given_by_command_line: bool,
    /// The cases of the parameters it runs under, each a choice of cases a run has all of
    /// (`[[{parameter: VERBOSE, value: '1'}]]`): it runs where one of them is the run's, and
    /// in every run where there is none here. Of a plan's own captures alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<Vec<crate::plan::Given>>,
    /// The variables that are otherwise in the environment of the command than in that of a
    /// recipe ([`crate::plan::Plan::exported`]), each with its value there, `null` where only
    /// the run gives it one. A command that a line of the configuration has run as the build
    /// starts has nothing of what the lines below it export, and one that makes the value of
    /// an exported variable has the run's value of that one.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub environment: std::collections::BTreeMap<String, Option<crate::plan::Exported>>,
}

/// What a build says as it starts (`$(info …)`). The text may refer to what the captures
/// before it gave.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Message {
    /// On standard output.
    Info(String),
    /// On standard error, as a warning.
    Warning(String),
}

impl Message {
    pub fn text(&self) -> &String {
        match self {
            Message::Info(text) | Message::Warning(text) => text,
        }
    }

    /// The message with this text.
    pub fn saying(&self, text: String) -> Message {
        match self {
            Message::Info(_) => Message::Info(text),
            Message::Warning(_) => Message::Warning(text),
        }
    }
}

/// What a command prints, read as the text of a variable assignment: a `\#` is a `#`, a
/// `#` by itself opens a comment, a `$$` is a `$`, and a `$` before anything else refers to
/// a variable, which fails the step.
///
/// The value may hold other text besides, and what stands on either side of the command
/// says what becomes of the blanks its output opens with and of a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Assigned {
    /// What stands before it in the value. A value opens with no blank, so those of the
    /// output go where there is nothing and stay behind text. Where that is not known, output
    /// that opens with one, or with a `#`, fails the step.
    pub before: Beside,
    /// What stands after it. A comment takes all that follows with it, so output that holds
    /// one fails the step unless there is nothing.
    pub after: Beside,
}

/// What stands beside a command in the value of an assignment ([`Assigned`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Beside {
    Nothing,
    /// Text that is not blank.
    Text,
    /// What only the build knows, such as what another command prints, or a backslash, which
    /// is read with what follows it.
    Unknown,
}

impl Beside {
    /// What is true of both.
    pub fn or(self, other: Beside) -> Beside {
        if self == other { self } else { Beside::Unknown }
    }
}

impl Assigned {
    /// `printed` as it is read, or what in it no step can be given.
    pub fn read(self, printed: &str) -> Result<String, &'static str> {
        let blank = |c: char| matches!(c, ' ' | '\t');
        let text = match self.before {
            Beside::Nothing => printed.trim_start_matches(blank),
            Beside::Unknown if printed.starts_with([' ', '\t', '#']) => return Err("a blank or a `#` it opens with"),
            _ => printed,
        };
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '#' => {
                    let backslashes = out.len() - out.trim_end_matches('\\').len();
                    out.truncate(out.len() - backslashes.div_ceil(2));
                    match (backslashes % 2, self.after) {
                        (0, Beside::Nothing) => return Ok(out),
                        (0, _) => return Err("a `#` that opens a comment"),
                        _ => out.push('#'),
                    }
                }
                '$' if chars.next_if_eq(&'$').is_some() => out.push('$'),
                '$' => return Err("a `$` that refers to a variable"),
                _ => out.push(c),
            }
        }
        Ok(out)
    }
}

/// A word of a [`Capture`] that states its words.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum CaptureWord {
    /// The word as it is written.
    Plain(String),
    /// The words made for each file a pattern names, in byte order of the
    /// names.
    Each {
        /// A path from the build directory whose last part may hold `*`, `?`
        /// and `[…]`, a parameter (`{param:TSV}`) whose value is the names, or a file
        /// (`{words:names.txt}`) whose words are.
        each: String,
        /// Texts a name must not hold; a `.` stands for any one character.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        excluding: Vec<String>,
        /// Names left out as they are written.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        except: Vec<String>,
        /// Where there are any, the names that are one of these as they are written, and no
        /// others. One that holds a `*` takes each name that has any text there.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        matching: Vec<String>,
        /// A name that a run gives a parameter twice is there twice.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        repeated: bool,
        /// The pattern is a prerequisite as a rule writes it: it names folders
        /// as well as files, and itself where it names nothing.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        required: bool,
        /// Its first name alone, or its last.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        only: Option<super::listing::Only>,
        /// The words made for one name: `{each:path}` is the name,
        /// `{each:file}` its last part, `{each:stem}` its last part without
        /// the extension the pattern ends in, and `{each:match}` what the
        /// pattern's `*` stands for in it.
        r#as: Vec<String>,
    },
    /// Those of the files these words name that are newer than the target as its recipe
    /// is about to run: every one where the target is not there or is made whatever its
    /// age, and one that is phony or is not there either.
    Newer { newer: Vec<CaptureWord> },
    /// How many words these are as the recipe of the target is about to run.
    Count { count: Vec<CaptureWord> },
    /// The text of a file, which is all the capture gives: as it is, but for the newline it
    /// ends with, and nothing where the file is not there. Text of several lines is no part
    /// of one line of a recipe, and fails its target there.
    Text { text_of: String },
    /// One of two texts, which is all the capture gives.
    Choice(Choice),
}

/// Two texts of which a [`Capture`] gives one, by whether a third is empty. Each may
/// refer to what the captures before it gave.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// The text that decides: `then` is given where it holds anything, a blank
    /// included, and `else` where it is empty.
    pub r#if: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub then: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub r#else: String,
}

impl CaptureWord {
    /// The words `words` gives, read off `dir`, where `newer` says which files are newer
    /// than the target.
    fn listed(
        words: &[CaptureWord],
        dir: &std::path::Path,
        newer: &dyn Fn(&str) -> bool,
    ) -> anyhow::Result<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        for word in words {
            match word {
                CaptureWord::Newer { newer: among } => {
                    out.extend(CaptureWord::listed(among, dir, newer)?.into_iter().filter(|name| newer(name)));
                }
                CaptureWord::Count { count } => {
                    let words = CaptureWord::listed(count, dir, newer)?;
                    out.push(words.iter().map(|word| word.split_whitespace().count()).sum::<usize>().to_string());
                }
                CaptureWord::Plain(text) => out.push(text.clone()),
                CaptureWord::Text { text_of } => match std::fs::read(dir.join(text_of)) {
                    Ok(bytes) => {
                        let text = String::from_utf8_lossy(&bytes);
                        out.push(text.strip_suffix('\n').unwrap_or(&text).to_string());
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(anyhow::Error::new(e).context(format!("reading `{text_of}`"))),
                },
                CaptureWord::Choice(_) => anyhow::bail!("`{}` is one word among several: it is all a capture gives", word.shown()),
                CaptureWord::Each { each, excluding, except, matching, repeated, required, only, r#as } => {
                    let each = super::listing::Each {
                        pattern: each.clone(),
                        excluding: excluding.clone(),
                        except: except.clone(),
                        matching: matching.clone(),
                        repeated: *repeated,
                        required: *required,
                        only: *only,
                    };
                    for name in each.names_under(Some(dir))? {
                        out.extend(r#as.iter().map(|text| super::listing::written_for(text, &each, &name)));
                    }
                }
            }
        }
        Ok(out)
    }

    /// The word with what `write` makes of each text of it that is a word as it is written.
    fn rewritten(&self, write: &dyn Fn(&str) -> anyhow::Result<String>) -> anyhow::Result<CaptureWord> {
        let all = |words: &[CaptureWord]| words.iter().map(|word| word.rewritten(write)).collect::<anyhow::Result<Vec<_>>>();
        Ok(match self {
            CaptureWord::Plain(text) => CaptureWord::Plain(write(text)?),
            CaptureWord::Newer { newer } => CaptureWord::Newer { newer: all(newer)? },
            CaptureWord::Count { count } => CaptureWord::Count { count: all(count)? },
            CaptureWord::Each { .. } | CaptureWord::Text { .. } | CaptureWord::Choice(_) => self.clone(),
        })
    }

    /// The word as a message names it.
    fn shown(&self) -> String {
        match self {
            CaptureWord::Plain(text) => text.clone(),
            CaptureWord::Text { text_of } => format!("<the text of {text_of}>"),
            CaptureWord::Each { each, r#as, only: None, .. } => format!("<{} for each of {each}>", r#as.join(" ")),
            CaptureWord::Each { each, r#as, only: Some(_), .. } => format!("<{} for one of {each}>", r#as.join(" ")),
            CaptureWord::Newer { newer } => {
                let among: Vec<String> = newer.iter().map(CaptureWord::shown).collect();
                format!("<the newer of {}>", among.join(" "))
            }
            CaptureWord::Count { count } => {
                let of: Vec<String> = count.iter().map(CaptureWord::shown).collect();
                format!("<how many there are of {}>", of.join(" "))
            }
            CaptureWord::Choice(Choice { r#if, then, r#else }) => {
                format!("<`{then}` where `{if}` holds a text, and `{else}` where it is empty>")
            }
        }
    }
}

impl Capture {
    /// The capture that gives `words`.
    pub fn of_words(words: Vec<CaptureWord>) -> Capture {
        Capture {
            command: String::new(),
            words,
            on_demand: false,
            requires: Vec::new(),
            as_assignment: None,
            expanded: false,
            strip: false,
            word: false,
            single_quoted: false,
            prints_nothing: false,
            given_by_command_line: false,
            message: None,
            under: Default::default(),
            given: Vec::new(),
            environment: Default::default(),
        }
    }

    /// What the capture gives where it states its words, read off `dir`: `newer` says of
    /// a file whether it is newer than the target whose recipe is about to run.
    pub fn listed(&self, dir: &std::path::Path, newer: &dyn Fn(&str) -> bool) -> anyhow::Result<String> {
        Ok(CaptureWord::listed(&self.words, dir, newer)?.join(" "))
    }

    /// What a step is given of `printed`, the output of the command as the one
    /// line a command substitution makes of it.
    pub fn given(&self, printed: String) -> anyhow::Result<String> {
        anyhow::ensure!(
            !self.prints_nothing || printed.trim().is_empty(),
            "`{}` printed `{}`: a build runs this command as it starts for what it does, and has no use for what it \
             prints, which would be a line of the build configuration",
            self.shown(),
            printed.trim()
        );
        if self.expanded {
            let parts: Vec<&str> = printed.split("$$").collect();
            anyhow::ensure!(
                !parts.iter().any(|part| part.contains('$')),
                "`{}` printed `{printed}`, the value of a variable that is expanded where it is read, and holds a `$` \
                 that refers to a variable",
                self.shown()
            );
            return Ok(parts.join("$"));
        }
        if !self.strip {
            return Ok(printed);
        }
        let blank = |c: char| matches!(c, ' ' | '\t'..='\r');
        Ok(printed.split(blank).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" "))
    }

    /// One that prints `message` and runs nothing.
    pub fn printing(message: Message) -> Capture {
        Capture {
            command: String::new(),
            words: Vec::new(),
            on_demand: false,
            requires: Vec::new(),
            as_assignment: None,
            expanded: false,
            strip: false,
            word: false,
            single_quoted: false,
            prints_nothing: false,
            given_by_command_line: false,
            message: Some(message),
            under: Default::default(),
            given: Vec::new(),
            environment: Default::default(),
        }
    }

    /// The choice the capture is, where it is one.
    pub fn choice(&self) -> Option<&Choice> {
        match &self.words[..] {
            [CaptureWord::Choice(choice)] => Some(choice),
            _ => None,
        }
    }

    /// The texts of the capture that may refer to what a run gives and to the captures
    /// before it: its command, those of its choice, and the values in its environment.
    pub fn texts(&self) -> Box<dyn Iterator<Item = &String> + '_> {
        let chosen = self.choice().into_iter().flat_map(|choice| [&choice.r#if, &choice.then, &choice.r#else]);
        let environment = self.environment.values().flatten().flat_map(crate::plan::Exported::texts);
        Box::new(std::iter::once(&self.command).chain(chosen).chain(self.message.iter().map(Message::text)).chain(environment))
    }

    /// The capture with each of its [`Capture::texts`] as `write` gives it.
    pub fn rewritten(&self, write: &dyn Fn(&str) -> anyhow::Result<String>) -> anyhow::Result<Capture> {
        let words = match self.choice() {
            Some(Choice { r#if, then, r#else }) => {
                vec![CaptureWord::Choice(Choice { r#if: write(r#if)?, then: write(then)?, r#else: write(r#else)? })]
            }
            None => self.words.iter().map(|word| word.rewritten(write)).collect::<anyhow::Result<_>>()?,
        };
        let message = self.message.as_ref().map(|message| Ok::<_, anyhow::Error>(message.saying(write(message.text())?)));
        let value = |value: &Option<crate::plan::Exported>| value.as_ref().map(|value| value.rewritten(write)).transpose();
        let environment = self.environment.iter().map(|(name, there)| Ok((name.clone(), value(there)?)));
        let environment = environment.collect::<anyhow::Result<_>>()?;
        Ok(Capture { command: write(&self.command)?, words, message: message.transpose()?, environment, ..self.clone() })
    }

    /// The capture as a message names it.
    pub fn shown(&self) -> String {
        if let Some(message) = &self.message {
            return message.text().clone();
        }
        if self.words.is_empty() {
            return self.command.clone();
        }
        self.words.iter().map(CaptureWord::shown).collect::<Vec<_>>().join(" ")
    }
}

/// The recipes that make a mirror, of its `steps`: those of the name that fetches it and
/// those of the mirror's own rule, where the steps are of both. The commands whose output the
/// steps of a recipe take run as it is about to, after the recipe before it, so a
/// [`Step::Capture`] opens each that has any, and the steps ahead of one are of the recipe
/// before.
pub fn recipes_of_a_mirror(steps: &[Step]) -> Vec<&[Step]> {
    let mut recipes = Vec::new();
    let mut rest = steps;
    while !rest.is_empty() {
        let next = rest[1..].iter().position(|step| matches!(step, Step::Capture { .. }));
        let (recipe, others) = rest.split_at(next.map_or(rest.len(), |at| at + 1));
        recipes.push(recipe);
        rest = others;
    }
    recipes
}

/// How a step refers to what the N-th command of the [`Step::Capture`] before
/// it printed (N from 1), or to a capture of the plan by its name.
pub fn capture_ref(name: &str) -> String {
    format!("{CAPTURE_REF_OPEN}{name}}}")
}

/// The marks around what stands in a recipe line's words, while a plan is
/// written from it, for a value only a run knows: a parameter's, or what a
/// command prints. A reader of the line that asks what a word is finds the
/// mark and leaves the answer to the run; no plan holds one.
pub(crate) const HELD_OPEN: char = '\u{2}';

/// What stands around the name of a variable the configuration assigns, in a line that is
/// read to see whether a run's value can be handed to its steps. No recipe writes it.
pub(crate) const MARKED: char = '\u{f8fe}';
pub(crate) const HELD_CLOSE: char = '\u{3}';

/// How a `{capture:NAME}` reference opens.
pub const CAPTURE_REF_OPEN: &str = "{capture:";

/// The names of the captures `text` refers to, in the order it names them.
pub fn capture_refs(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find(CAPTURE_REF_OPEN) {
        let after = &rest[open + CAPTURE_REF_OPEN.len()..];
        let Some((name, tail)) = after.split_once('}') else { break };
        out.push(name);
        rest = tail;
    }
    out
}

/// `text` with every reference to a capture `value` knows replaced by what it
/// gives for the name. A reference to a name it does not know stays as it is.
pub fn bind_captures(text: &str, value: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find(CAPTURE_REF_OPEN) {
        let after = &rest[open + CAPTURE_REF_OPEN.len()..];
        let Some((name, tail)) = after.split_once('}') else { break };
        out.push_str(&rest[..open]);
        match value(name) {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[open..rest.len() - tail.len()]),
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// One element of a parsed recipe.
#[derive(Debug, Clone)]
pub enum Step {
    /// The start of a new tool invocation.
    ///
    /// A recipe's every command line is its own process, and processes share
    /// nothing but files. So a line does NOT continue the previous line's
    /// in-memory ontology: it opens a new pipeline over whatever its own
    /// `--input` names, and if it names none it starts from nothing.
    ///
    /// Losing that boundary is losing the shell that stood between the two
    /// invocations, and it has written a wrong artefact three times over.
    /// uPheno's `components/upheno-bridge.owl` carried the edit file and its
    /// whole import closure into a component built from `tmp/bridge.ttl` alone,
    /// 158 MB against 8. OBA's `construct_pato_attribute` serialised the whole of
    /// PATO instead of the CONSTRUCT its second invocation reads back from disk,
    /// 8,981 nodes against 488. EFO's `components/legal_diseases.txt` ran its
    /// second invocation's query against the merged edit ontology rather than the
    /// `disease_to_phenotype_merged.owl` that invocation names — which also hid
    /// that the file was missing, because nothing ever opened it.
    ///
    /// `input` is the invocation's own `--input`, and the model is re-established
    /// from it. `None` means the invocation names no input of its own and starts
    /// empty; the steps that follow build the model themselves.
    ///
    /// `catalog` is the file the invocation finds its documents' imports by, where
    /// it names one that is not the plan's.
    Boundary { input: Option<String>, catalog: Option<String> },
    /// The line of the recipe that the steps before are of ends here, and the steps
    /// after are of the next.
    ///
    /// A run stops at the first step that fails, whichever line it is of. One given
    /// `-i` leaves the rest of that line undone and goes on with the next: the second
    /// copy of `cp a b && cp c d` is not made where the first fails, and as a line of
    /// its own it is. So the plan says where a line ends, wherever another follows one
    /// that can fail. Resolving the plan for a run makes of it what the run does with
    /// one ([`crate::plan::lines`]).
    NextLine,
    /// A fully-mapped, executable operation.
    Op(Op),
    /// A mapped operation that uses options owlmake can't execute yet.
    Partial { op: Op, gaps: Vec<String> },
    /// A subcommand named by a recipe that owlmake does not implement.
    UnsupportedSubcommand(String),
    /// Options a recipe gives a command that owlmake does not read, each with
    /// its values: the plan refuses the command rather than run it without
    /// them.
    UnsupportedOptions { command: String, options: Vec<String> },
    /// A command line its commands cannot read, with the message that says
    /// why: the step fails as running the line fails.
    Refused { message: String },
    /// Commands whose output the steps after it take as text.
    ///
    /// It leads a target's steps and runs when the target is about to be built,
    /// its prerequisites made: each command in order, from the build directory,
    /// before any other step of the target. What the N-th prints, as one line,
    /// then stands wherever a later step writes `{capture:N}` ([`capture_ref`]).
    /// A command may itself hold a reference to one before it.
    ///
    /// So a value a build computes — a list pasted out of a file an earlier
    /// target wrote, the name of the newest tag — is computed by the build that
    /// uses it, each time, and the plan holds the command and never what it
    /// printed on some earlier day.
    Capture { commands: Vec<Capture> },
    /// What the environment of this target's recipe holds that another's does not:
    /// a variable the build exports with a value made of the target, or one the
    /// target has a value of its own for. Each stands in the place of the plan's
    /// ([`crate::plan::Plan::exported`]) for every process the target's steps start.
    ///
    /// It leads a target's steps, after what they capture.
    Export { exported: std::collections::BTreeMap<String, crate::plan::Exported> },
    /// The start of one of the several rules that make the target, each run for
    /// reasons of its own (`x:: a` and `x:: b`): the steps after it, up to the next of
    /// these, are that rule's, with what they capture and export.
    ///
    /// Every step of such a target stands under one ([`crate::plan::ArtefactPlan::rules`]).
    /// The rules are taken in order: what one needs is made once the one before it has
    /// run, and its steps run where one of its `needs` is newer than the target's file
    /// was before any of them ran, or where there was no such file. One that needs
    /// nothing runs each time the target is reached. The target's own `needs` are those
    /// of all of them.
    ///
    /// `input`, `side_effect_only` and `stdout_file` say of this rule what the fields of
    /// those names say of a target one rule makes, and `gives` and `overrides` what
    /// [`crate::plan::RecipeVariables`] says of its recipe: the rules after it take what it
    /// gives, as other recipes do, in a run that runs it.
    ///
    /// `by_pattern` is set of a rule that has no recipe, where a pattern target may give it one:
    /// a run gives it that of the pattern target its name is made by for the files there are,
    /// and what that needs before the rule's own `needs`
    /// ([`crate::plan::stems::choose_for_the_files`]). Where there is none the rule makes what
    /// it needs and does nothing more.
    ///
    /// `if_one_file` says of this rule what [`crate::plan::ArtefactPlan::if_one_file`] says of a
    /// target.
    Rule {
        needs: Vec<String>,
        order_only: Vec<String>,
        input: Option<String>,
        side_effect_only: bool,
        stdout_file: Option<String>,
        gives: std::collections::BTreeMap<String, Option<String>>,
        overrides: std::collections::BTreeSet<String>,
        by_pattern: bool,
        if_one_file: Vec<super::one_file::OneFile>,
    },
    /// A subcommand owlmake implements as a CLI command but does not model
    /// as a pipeline [`Op`] — `uberon:create-species-subset`, which writes two
    /// products (the tag set and the pruned view) rather than threading one model
    /// through. Executed by invoking the owlmake binary's matching subcommand, so
    /// it is covered, not a gap.
    ///
    /// `args` carries the invocation's own option tokens (flags and their values,
    /// flattened), so the step says both which subcommand to run and what to run
    /// it on. Without them it could only be executed by replaying the recipe line,
    /// and the plan would not be self-sufficient.
    ///
    /// `environment` is what the command is given in its environment beside what every
    /// step's is (`WHO=me $(MAKE) notes`), each a `NAME=value`.
    ///
    /// `not_started_in_dry_run` is said of a make: a run that only says what it would do
    /// (`om make -n`) prints its line and does not start it. A make is started there, to say
    /// what it would do in its turn, where its line names it as `$(MAKE)` or opens with a
    /// `+`, and not where it is plain `make` or stands in the value of another variable.
    OwlmakeCli { name: String, args: Vec<String>, environment: Vec<String>, not_started_in_dry_run: bool },
    /// A native file-system operation (cp/mv/rm/mkdir/touch), decomposed out of
    /// the recipe so it runs declaratively without a shell.
    File(FileOp),
    /// The bundled jq engine (`owlmake jq`), with its argument tokens (after the
    /// `jq` launcher).
    Jq(Vec<String>),
    /// The bundled SSSOM CLI (`owlmake sssom`), with its argument tokens
    /// (including the `sssom`/`sssom:<cmd>` launcher).
    Sssom(Vec<String>),
    /// A recipe line run as a command line: text processors, control flow, and
    /// anything else with an effect owlmake does not model as an op.
    ///
    /// `requires` names the command words owlmake cannot vouch for. Every command
    /// word owlmake implements itself is served from a PATH shim that re-execs the
    /// matching owlmake subcommand, and the POSIX text tools are expected to be
    /// present; anything else — `git`, `wget`, a project script — has to be in the
    /// environment, and saying so in the plan is the difference between a build
    /// that fails with "command not found" and one you can preflight.
    ///
    /// `not_started_in_dry_run` is said of a line that starts a make, as
    /// [`Step::OwlmakeCli`] says it: `cd sub && make all`, and not `cd sub && $(MAKE) all`.
    Shell { command: String, requires: Vec<String>, not_started_in_dry_run: bool },
    /// A list of commands, and the command that runs ONLY IF one of them fails:
    /// the shell's `LIST || command`.
    ///
    /// `steps` is what stands before the `||`, in order, and the first of them
    /// that fails ends the list. `command` then runs in the list's place, and
    /// its own exit status is the outcome: `|| { cat $@ && exit 1; }` still
    /// fails, and `|| touch $@` does not. The recipes' error paths are written
    /// so — a profile check is `validate-profile … || { cat <report> && exit 1; }`.
    ///
    /// `&&` and `||` bind alike and group from the left, so in `a && b || c` a
    /// failing `a` runs `c`, and in `a || b || c` the list before the second `||`
    /// is a step of this kind itself. What stands before the list — an earlier
    /// line of the recipe, a command a `;` ends — is no part of it, and a
    /// failure there ends the recipe.
    ///
    /// The list is held as [`Step::MayFail`] holds one: each ontology command in
    /// it opens its own input and writes the files it names, the target among
    /// them, and a list that fails leaves the pipeline's model as it was.
    ///
    /// `requires` names what `command` needs, as [`Step::Shell`]'s does.
    OrElse { steps: Vec<Step>, command: String, requires: Vec<String> },
    /// One command whose FAILURE is not an error — the shell's `cmd || true`, or
    /// `cmd ; …`, which goes on to what follows the `;` either way — as the steps
    /// it is made of, in order. The commands of `a && b || true` are one here:
    /// `|| true` follows the whole list `a && b`.
    ///
    /// The tolerance belongs to the ONE command, not to what precedes it. A
    /// recipe's steps are the concatenation of all its lines, so which of them
    /// are the command is stated: EFO's mondo import extracts, writes a temp
    /// copy, and only then runs a tolerated query, and a failed extract has to
    /// stop the build rather than yield an empty import.
    ///
    /// And it belongs to the command WHOLE. `merge -i a.owl -i b.owl -o $@` is a
    /// merge and a write of the target: when the merge fails, the command stops
    /// there and the write is not made. So the steps are held together, opening
    /// with the [`Step::Boundary`] that reads the command's own input where it
    /// has one, and the first of them that fails ends the command.
    ///
    /// A failed command leaves the pipeline's model as it was before it — which
    /// is what makes the tolerance safe to express here at all: the command's
    /// effects are exactly what the recipe is prepared to do without. It writes
    /// what it names itself, its target included, so a file it did not reach is
    /// not written.
    MayFail(Tolerated),
    /// A shell `if … then … [else …] fi` construct decomposed into structured
    /// form: a `condition` (the shell test, e.g. `[ -s foo.tsv ]`) and the nested
    /// step lists run when it succeeds / fails. Sub-steps may themselves be
    /// branches (nested `if`s). Recipes containing a branch are executed by
    /// replaying the original recipe line through the shell, so the condition keeps
    /// exact shell semantics; the structured form is what the plan records, so
    /// `owlmake.json` shows the conditional logic rather than an opaque blob.
    Branch {
        condition: Condition,
        then_steps: Vec<Step>,
        else_steps: Vec<Step>,
    },
}

/// The steps of a command that may fail ([`Step::MayFail`]).
#[derive(Debug, Clone, Default)]
pub struct Tolerated {
    pub steps: Vec<Step>,
    /// The recipe marks the whole line so (`-cmd`), and writes nothing after the command that
    /// lets it fail: a run that says what it would do says the command alone.
    pub marked: bool,
}

impl Tolerated {
    /// `steps` in place of its own, marked as it is.
    pub fn with(&self, steps: Vec<Step>) -> Tolerated {
        Tolerated { steps, marked: self.marked }
    }
}

impl From<Vec<Step>> for Tolerated {
    fn from(steps: Vec<Step>) -> Tolerated {
        Tolerated { steps, marked: false }
    }
}

impl std::ops::Deref for Tolerated {
    type Target = Vec<Step>;

    fn deref(&self) -> &Vec<Step> {
        &self.steps
    }
}

impl std::ops::DerefMut for Tolerated {
    fn deref_mut(&mut self) -> &mut Vec<Step> {
        &mut self.steps
    }
}

impl Step {
    /// The steps `steps` are made of, with each command the recipe lets fail
    /// ([`Step::MayFail`]) standing as the steps it holds, and each list with an
    /// `||` ([`Step::OrElse`]) as the steps it holds and then itself, for the
    /// command after the `||`.
    ///
    /// Tolerating failure says nothing about WHAT a command does, so everything
    /// that asks what the steps are — which files they write, which term files
    /// they read, whether they are covered — asks the steps inside.
    pub fn flattened(steps: &[Step]) -> impl Iterator<Item = &Step> + '_ {
        steps.iter().flat_map(|s| -> Box<dyn Iterator<Item = &Step> + '_> {
            match s {
                Step::MayFail(cmd) => Box::new(Step::flattened(cmd)),
                Step::OrElse { steps, .. } => Box::new(Step::flattened(steps).chain(std::iter::once(s))),
                other => Box::new(std::iter::once(other)),
            }
        })
    }

    /// Say of each make the step starts that a run which only says what it would do does not
    /// start it.
    pub(crate) fn not_started_in_a_dry_run(&mut self) {
        match self {
            Step::OwlmakeCli { name, not_started_in_dry_run, .. } => *not_started_in_dry_run = name == "make",
            Step::Shell { command, not_started_in_dry_run, .. } => {
                *not_started_in_dry_run = !crate::odk::robot::makes_in(command).is_empty();
            }
            Step::MayFail(Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter_mut().for_each(Step::not_started_in_a_dry_run),
            Step::Branch { then_steps, else_steps, .. } => {
                then_steps.iter_mut().chain(else_steps).for_each(Step::not_started_in_a_dry_run);
            }
            _ => {}
        }
    }

    /// Whether the step opens the file `is_file` names as an ontology command's
    /// input, or may: a new invocation over it, on its own, in a command the
    /// recipe lets fail or in either body of a branch.
    pub fn opens(&self, is_file: &dyn Fn(&str) -> bool) -> bool {
        match self {
            Step::Boundary { input: Some(input), .. } => is_file(input),
            Step::MayFail(Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter().any(|s| s.opens(is_file)),
            Step::Branch { then_steps, else_steps, .. } => {
                then_steps.iter().chain(else_steps).any(|s| s.opens(is_file))
            }
            _ => false,
        }
    }

    /// Whether `steps` say something and do nothing (`echo "Not refreshing $@"`).
    pub(crate) fn say_alone(steps: &[Step]) -> bool {
        use crate::build::recipe::FileOp;
        !steps.is_empty() && steps.iter().all(|step| matches!(step, Step::File(FileOp::Print { dst: None, .. }) | Step::NextLine))
    }

    /// Whether the step runs an ontology command, by itself or in a line a shell runs, or
    /// holds one that does. A line may run one where it names a command only as it runs
    /// (`$R merge -i a.owl`).
    pub(crate) fn runs_an_ontology_command(&self) -> bool {
        let any = |steps: &[Step]| steps.iter().any(Step::runs_an_ontology_command);
        let in_line = |line: &str| {
            let words = line.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')));
            words.into_iter().any(|word| matches!(word, "robot" | "robot.jar" | "owltools"))
                || crate::build::recipe::names_a_command_as_it_runs(line)
        };
        match self {
            Step::Op(_) | Step::Partial { .. } | Step::Boundary { .. } => true,
            Step::OwlmakeCli { name, .. } => name != "make",
            Step::MayFail(steps) => any(steps),
            Step::OrElse { steps, command, .. } => any(steps) || in_line(command),
            Step::Branch { then_steps, else_steps, .. } => any(then_steps) || any(else_steps),
            Step::Shell { command, .. } => in_line(command),
            _ => false,
        }
    }

    /// Human-readable gaps contributed by this step (empty when fully covered).
    pub fn gaps(&self) -> Vec<String> {
        match self {
            Step::Op(_) | Step::Shell { .. } => vec![],
            // A boundary is bookkeeping about where one invocation ends, not work.
            Step::Boundary { .. } | Step::NextLine => vec![],
            Step::File(_) | Step::Jq(_) | Step::Sssom(_) | Step::OwlmakeCli { .. } => vec![],
            Step::Partial { gaps, .. } => gaps.clone(),
            Step::UnsupportedSubcommand(name) => vec![format!("unsupported ontology subcommand `{name}`")],
            Step::UnsupportedOptions { command, options } => unsupported_options(command, options),
            // A refusal is the command's own failure, run when the step is.
            Step::Refused { .. } => vec![],
            Step::Capture { .. } | Step::Export { .. } | Step::Rule { .. } => vec![],
            Step::MayFail(Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter().flat_map(|s| s.gaps()).collect(),

            // A branch is covered exactly when both of its bodies are.
            Step::Branch { then_steps, else_steps, .. } => then_steps
                .iter()
                .chain(else_steps)
                .flat_map(|s| s.gaps())
                .collect(),
        }
    }
    /// The subset of [`Step::gaps`] that owlmake genuinely cannot perform: an
    /// unimplemented command, or a mapped op with options it can't honour.
    /// A shell command is deliberately excluded — those are executed, and fail
    /// loudly at run time if the tool they need is absent, rather than being a
    /// coverage gap.
    pub fn unrunnable_gaps(&self) -> Vec<String> {
        match self {
            Step::Partial { gaps, .. } => gaps.clone(),
            Step::UnsupportedSubcommand(name) => vec![format!("unsupported ontology subcommand `{name}`")],
            Step::UnsupportedOptions { command, options } => unsupported_options(command, options),
            Step::MayFail(Tolerated { steps, .. }) | Step::OrElse { steps, .. } => {
                steps.iter().flat_map(|s| s.unrunnable_gaps()).collect()
            }
            Step::Branch { then_steps, else_steps, .. } => then_steps
                .iter()
                .chain(else_steps)
                .flat_map(|s| s.unrunnable_gaps())
                .collect(),
            _ => vec![],
        }
    }

    pub fn label(&self) -> String {
        match self {
            Step::Op(op) | Step::Partial { op, .. } => op_label(op),
            Step::Boundary { input, catalog } => {
                let from = input.as_ref().map(|i| format!(", from {i}")).unwrap_or_default();
                let by = catalog.as_ref().map(|c| format!(", imports by {c}")).unwrap_or_default();
                format!("── new invocation{from}{by}")
            }
            Step::NextLine => "── next line".to_string(),
            Step::UnsupportedSubcommand(n) => format!("{n} (UNSUPPORTED)"),
            Step::UnsupportedOptions { command, options } => format!("{command} {} (UNSUPPORTED)", options.join(" ")),
            Step::Refused { message } => format!("refused: {message}"),
            Step::Capture { commands } => format!(
                "capture: {}",
                commands.iter().map(crate::plan::step::Capture::shown).collect::<Vec<_>>().join(" ; ")
            ),
            Step::Export { exported } => {
                format!("export {}", exported.keys().map(String::as_str).collect::<Vec<_>>().join(" "))
            }
            Step::Rule { needs, by_pattern, .. } => {
                let from = match needs.is_empty() {
                    true => "which needs nothing".to_string(),
                    false => format!("from {}", needs.join(" ")),
                };
                let recipe = if *by_pattern { ", with the recipe of a pattern target that fits" } else { "" };
                format!("── next rule, {from}{recipe}")
            }
            Step::OwlmakeCli { name, .. } => format!("om {name}"),
            Step::File(f) => f.label(),
            Step::Jq(args) => format!("jq {}", args.join(" ")),
            Step::Sssom(args) => format!("sssom {}", args.iter().skip(1).cloned().collect::<Vec<_>>().join(" ")),
            Step::OrElse { steps, command, requires } => {
                let list: Vec<String> = steps.iter().map(|s| s.label()).collect();
                let mut d = format!("{} || {command}", list.join(", "));
                if !requires.is_empty() {
                    d.push_str(&format!(" (requires {})", requires.join(", ")));
                }
                d
            }
            Step::Shell { command, requires, .. } if requires.is_empty() => {
                format!("sh: {}", first_word(command))
            }
            Step::Shell { command, requires, .. } => {
                format!("sh: {} (needs {})", first_word(command), requires.join(", "))
            }
            Step::MayFail(cmd) => format!(
                "{} (may fail)",
                cmd.iter().map(|s| s.label()).collect::<Vec<_>>().join(", ")
            ),
            Step::Branch { condition, .. } => format!("if {}", condition.describe()),
        }
    }
}

fn first_word(s: &str) -> &str {
    s.split_whitespace().next().unwrap_or(s)
}

/// The command line `line` as a plan spells it: one blank wherever the shell
/// reads blanks that part two words, and none at either end.
///
/// A blank the shell reads as text stays: one inside quotes, or after a
/// backslash. So does the whole line where this cannot tell which blanks are
/// text: a line that holds a newline, which a here-document reads on from; a
/// line that ends inside quotes; and one with a command inside double quotes
/// (`` `…` `` or `$(…)`), which opens quotes of its own.
pub fn with_one_blank_between_words(line: &str) -> String {
    if line.contains('\n') {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let (mut single, mut double, mut blank) = (false, false, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if single {
            out.push(c);
            single = c != '\'';
            continue;
        }
        if double {
            out.push(c);
            match c {
                '"' => double = false,
                '\\' => out.extend(chars.next()),
                '`' => return line.to_string(),
                '$' if chars.peek() == Some(&'(') => return line.to_string(),
                _ => {}
            }
            continue;
        }
        if matches!(c, ' ' | '\t') {
            blank = true;
            continue;
        }
        if blank && !out.is_empty() {
            out.push(' ');
        }
        blank = false;
        out.push(c);
        match c {
            '\'' => single = true,
            '"' => double = true,
            '\\' => out.extend(chars.next()),
            _ => {}
        }
    }
    if single || double {
        return line.to_string();
    }
    out
}

/// One gap per option of `command` owlmake does not read.
fn unsupported_options(command: &str, options: &[String]) -> Vec<String> {
    options.iter().map(|o| format!("unsupported option `{command} {o}`")).collect()
}

/// What a `remove` or `filter` asks for, option by option, for its label.
fn selection_label(s: &SelectionSpec) -> Vec<String> {
    let mut bits = vec![];
    for (name, values) in [
        ("term", &s.terms),
        ("term-file", &s.term_files),
        ("include-term", &s.include_terms),
        ("include-terms", &s.include_term_files),
        ("exclude-term", &s.exclude_terms),
        ("exclude-terms", &s.exclude_term_files),
    ] {
        if !values.is_empty() { bits.push(format!("{name}×{}", values.len())); }
    }
    if !s.selects.is_empty() { bits.push(format!("select={}", s.selects.join("+"))); }
    if !s.axioms.is_empty() { bits.push(format!("axioms={}", s.axioms.join("+"))); }
    if !s.base_iri.is_empty() { bits.push(format!("base-iri={}", s.base_iri.join("|"))); }
    for (name, value) in [
        ("trim", &s.trim),
        ("signature", &s.signature),
        ("preserve-structure", &s.preserve_structure),
        ("allow-punning", &s.allow_punning),
    ] {
        if let Some(v) = value { bits.push(format!("{name}={v}")); }
    }
    if !s.drop_axiom_annotations.is_empty() {
        bits.push(format!("drop-axiom-annotations={}", s.drop_axiom_annotations.join("+")));
    }
    bits
}

fn op_label(op: &Op) -> String {
    match op {
        Op::Merge { collapse_import_closure, include_annotations, annotate_defined_by, annotate_derived_from, .. } => {
            let mut label = if *collapse_import_closure == Some(false) {
                "merge (keep imports".to_string()
            } else {
                "merge (+resolve imports".to_string()
            };
            for (on, what) in [
                (*include_annotations, "+annotations"),
                (*annotate_defined_by, "defined-by"),
                (*annotate_derived_from, "derived-from"),
            ] {
                if on {
                    label.push_str(", ");
                    label.push_str(what);
                }
            }
            label.push(')');
            label
        }
        Op::Unmerge { .. } => "unmerge".into(),
        Op::Reason {
            reasoner, equivalent_classes_allowed, exclude_tautologies, axiom_generators, ..
        } => format!(
            "reason[{}{}{}{}]",
            reasoner.clone().unwrap_or_else(|| "ELK".into()),
            equivalent_classes_allowed.as_ref().map(|e| format!(", eq={e}")).unwrap_or_default(),
            exclude_tautologies.as_ref().map(|e| format!(", tauto={e}")).unwrap_or_default(),
            if axiom_generators.is_empty() {
                String::new()
            } else {
                format!(", generators={}", axiom_generators.join(" "))
            },
        ),
        Op::Relax { include_subclass_of } => {
            if *include_subclass_of {
                "relax[+subclass-of]".into()
            } else {
                "relax".into()
            }
        }
        Op::Reduce { reasoner, include_subproperties, preserve_annotated_axioms, named_classes_only } => format!(
            "reduce[{}{}{}{}]",
            reasoner.clone().unwrap_or_else(|| "ELK".into()),
            if include_subproperties.unwrap_or(false) { ", +subproperties" } else { "" },
            if *preserve_annotated_axioms { ", preserve-annotated" } else { "" },
            if *named_classes_only { ", named-classes-only" } else { "" },
        ),
        Op::Materialize { reasoner, create_new_ontology, properties, term_files } => {
            let mut p = properties.clone();
            for f in term_files { p.push(format!("@{f}")); }
            if let Some(r) = reasoner { p.push(format!("reasoner={r}")); }
            if create_new_ontology == &Some(true) { p.push("new-ontology".into()); }
            format!("materialize[{}]", p.join(" "))
        }
        Op::Remove(s) => format!("remove[{}]", selection_label(s).join(", ")),
        Op::Filter(s) => format!("filter[{}]", selection_label(s).join(", ")),
        Op::Annotate(s) => {
            let mut bits = vec![];
            if s.remove_annotations { bits.push("remove".to_string()); }
            if s.ontology_iri.is_some() { bits.push("ont-iri".to_string()); }
            if s.version_iri.is_some() { bits.push("ver-iri".to_string()); }
            let header = s.annotations.len()
                + s.link_annotations.len()
                + s.language_annotations.len()
                + s.typed_annotations.len();
            if header > 0 { bits.push(format!("+{header}ann")); }
            if !s.axiom_annotations.is_empty() { bits.push(format!("axiom-ann×{}", s.axiom_annotations.len() / 2)); }
            if !s.annotation_files.is_empty() { bits.push(format!("file×{}", s.annotation_files.len())); }
            if s.interpolate { bits.push("interpolate".to_string()); }
            if s.annotate_derived_from { bits.push("derived-from".to_string()); }
            if s.annotate_defined_by { bits.push("defined-by".to_string()); }
            format!("annotate[{}]", bits.join(", "))
        }
        Op::Convert { format, .. } => format!("convert[{}]", format.clone().unwrap_or_else(|| "owl".into())),
        Op::Collapse { threshold, precious, .. } => {
            format!("collapse[t={}, {} precious]", threshold.as_deref().unwrap_or("2"), precious.len())
        }
        Op::Mint { minted_id_prefix, id_range_name, .. } => {
            format!("mint[{}]", minted_id_prefix.as_ref().or(id_range_name.as_ref()).map_or("", String::as_str))
        }
        Op::ExtractUphenoRelations { relations, roots, .. } => {
            format!("extract-upheno-relations[{} rel, {} roots]", relations.len(), roots.len())
        }
        Op::Normalize { merge_axioms, subset_decls, synonym_decls, add_source, .. } => {
            let mut bits = vec![];
            if *merge_axioms { bits.push("merge-axioms"); }
            if *subset_decls { bits.push("subset-decls"); }
            if *synonym_decls { bits.push("synonym-decls"); }
            if *add_source { bits.push("add-source"); }
            format!("normalize[{}]", bits.join(", "))
        }
        Op::Prefixes { prefixes, noprefixes, add_prefixes, prefix, add_prefix } => {
            let mut bits = vec![];
            if let Some(file) = prefixes {
                bits.push(format!("prefixes={file}"));
            }
            if *noprefixes {
                bits.push("noprefixes".to_string());
            }
            bits.extend(add_prefixes.iter().map(|f| format!("add-prefixes={f}")));
            if !prefix.is_empty() {
                bits.push(format!("{} bound", prefix.len()));
            }
            if !add_prefix.is_empty() {
                bits.push(format!("{} added", add_prefix.len()));
            }
            format!("prefixes[{}]", bits.join(", "))
        }
        Op::Template { templates, external_template, merge, collapse_import_closure, ancestors, force, errors } => format!(
            "template[×{}{}{}{}{}{}{}]",
            templates.len(),
            if external_template.is_some() { ", external strings" } else { "" },
            if *merge { ", merge" } else { "" },
            if *collapse_import_closure { ", collapse imports" } else { "" },
            if *ancestors { ", ancestors" } else { "" },
            if *force { ", force" } else { "" },
            if errors.is_some() { ", errors" } else { "" }
        ),
        Op::Rename { mappings, prefix_mappings, .. } => {
            let m = if mappings.is_some() { "mappings" } else if prefix_mappings.is_some() { "prefix-mappings" } else { "" };
            format!("rename[{m}]")
        }
        Op::Extract { method, terms, term_files, force, output_iri, .. } => format!(
            "extract[{}, term×{}, term-file×{}{}{}]",
            method,
            terms.len(),
            term_files.len(),
            if *force { ", forced" } else { "" },
            if output_iri.is_some() { ", ont-iri" } else { "" }
        ),
        Op::Write { path } => format!("write[{path}]"),
        Op::Query { updates, selects, constructs, queries, .. } => {
            let mut bits = vec![];
            if !updates.is_empty() { bits.push(format!("update×{}", updates.len())); }
            if !selects.is_empty() { bits.push(format!("select×{}", selects.len())); }
            if !constructs.is_empty() { bits.push(format!("construct×{}", constructs.len())); }
            if !queries.is_empty() { bits.push(format!("queries×{}", queries.len())); }
            format!("query[{}]", bits.join(", "))
        }
        Op::Repair {
            invalid_references,
            merge_axiom_annotations,
            annotation_properties,
            annotation_properties_file,
            output_iri,
        } => {
            let mut bits: Vec<String> = vec![];
            if *merge_axiom_annotations { bits.push("merge-axiom-annotations".into()); }
            if *invalid_references { bits.push("invalid-references".into()); }
            if !annotation_properties.is_empty() { bits.push(format!("annotation-property×{}", annotation_properties.len())); }
            if let Some(f) = annotation_properties_file { bits.push(format!("annotation-properties-file {f}")); }
            if output_iri.is_some() { bits.push("ont-iri".into()); }
            if bits.is_empty() { bits.push("nothing".into()); }
            format!("repair[{}]", bits.join(", "))
        }
        Op::MergeEquivalentSets { iri_priority, .. } => {
            format!("merge-equivalent-sets[{}]", iri_priority.join(","))
        }
        Op::Babelon { input, .. } => format!("babelon[{input}]"),
        Op::Expand { .. } => "expand[macros]".into(),
        Op::Subset { subset, queries, fill_gaps, .. } => {
            let mut bits: Vec<String> = Vec::new();
            if !subset.is_empty() {
                bits.push(subset.clone());
            }
            if !queries.is_empty() {
                bits.push(format!("query×{}", queries.len()));
            }
            if fill_gaps.unwrap_or(false) {
                bits.push("fill-gaps".into());
            }
            format!("subset[{}]", bits.join(", "))
        }
        Op::MergeSpecies { batch_file, .. } => {
            format!("merge-species[{}]", batch_file.as_deref().unwrap_or("single"))
        }
        Op::RewriteDef(s) => {
            let mut bits = vec![];
            if s.dot { bits.push("dot"); }
            if s.sub { bits.push("sub"); }
            format!("rewrite-def[{}]", bits.join("+"))
        }
        Op::SimpleSubset { .. } => "simple-subset[native classes]".into(),
        Op::ExtractOntologySubset { subset, fill_gaps } => {
            format!("extract-ontology-subset[{subset}{}]", if *fill_gaps { ",fill-gaps" } else { "" })
        }
        Op::ExtractMingraph => "extract-mingraph".into(),
        Op::RemoveAxiomAnnotations => "remove-axiom-annotations".into(),
        Op::MakeSubsetByProperties { properties } => {
            format!("make-subset-by-properties[{}]", properties.join(" "))
        }
    }
}

/// A structured shell test used as a [`Step::Branch`] condition. The common
/// file-state tests are recognised and can be evaluated natively (no subshell);
/// anything else is kept verbatim as [`Condition::Shell`] and evaluated by `sh`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    /// `[ -e f ]` / `[ -f f ]` — the path exists.
    FileExists(String),
    /// `[ -s f ]` — the path exists and is non-empty.
    FileNonEmpty(String),
    /// `[ ! -e f ]` / `[ ! -f f ]` / `[ ! -s f ]` — the path does not exist.
    FileMissing(String),
    /// `[ -d f ]` — the path exists and is a directory.
    DirExists(String),
    /// Any other test, evaluated verbatim by the shell.
    Shell(String),
}

/// Split on whitespace, keeping a quoted run together and dropping the
/// quotes. `None` if a quote is left open.
fn shell_words(s: &str) -> Option<Vec<String>> {
    let (mut out, mut cur, mut quote, mut started) = (Vec::new(), String::new(), None, false);
    for c in s.chars() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => cur.push(c),
            (None, '"') | (None, '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, _) if c.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            (None, _) => {
                cur.push(c);
                started = true;
            }
        }
    }
    quote.is_none().then(|| {
        if started {
            out.push(cur);
        }
        out
    })
}

/// Whether a shell makes something else of a word of `s` than its text as it runs: the
/// names of the files a pattern outside quotes fits, or a home directory (`~`).
fn read_by_the_shell(s: &str) -> bool {
    let (mut quote, mut starts) = (None, true);
    s.chars().any(|c| {
        let read = quote.is_none() && (matches!(c, '*' | '?' | '[') || (c == '~' && starts));
        starts = quote.is_none() && c.is_whitespace();
        match quote {
            Some(q) if c == q => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            _ => {}
        }
        read
    })
}

impl Condition {
    /// Parse a shell test (`[ -s foo.tsv ]`, `test -f foo`, …) into a typed
    /// condition, falling back to [`Condition::Shell`] for anything unrecognised.
    pub fn parse(raw: &str) -> Condition {
        let t = raw.trim();
        let inner = t
            .strip_prefix("[[")
            .and_then(|s| s.strip_suffix("]]"))
            .or_else(|| t.strip_prefix('[').and_then(|s| s.strip_suffix(']')))
            .map(str::trim)
            .or_else(|| t.strip_prefix("test ").map(str::trim))
            .unwrap_or(t);
        // A path in quotes is what stands between them. One the shell still works
        // something out in, or that a backslash quotes a character of, is the shell's
        // to read.
        let quoted = inner.contains(['"', '\'']);
        let worked_out = quoted && inner.contains(['$', '`', '*', '?', '[']);
        if worked_out || inner.contains('\\') || read_by_the_shell(inner) {
            return Condition::Shell(raw.to_string());
        }
        let unquoted = if quoted { shell_words(inner) } else { None };
        let toks: Vec<&str> = match &unquoted {
            Some(words) => words.iter().map(String::as_str).collect(),
            None => inner.split_whitespace().collect(),
        };
        match toks.as_slice() {
            ["-e", f] | ["-f", f] => Condition::FileExists(f.to_string()),
            ["-s", f] => Condition::FileNonEmpty(f.to_string()),
            ["-d", f] => Condition::DirExists(f.to_string()),
            ["!", "-e", f] | ["!", "-f", f] | ["!", "-s", f] => Condition::FileMissing(f.to_string()),
            _ => Condition::Shell(raw.to_string()),
        }
    }

    /// The value of a condition that is decidable without touching the system:
    /// a comparison of two literals (`[ true = true ]`), and `&&`/`||` over such.
    ///
    /// A recipe guard on a build-mode variable expands to exactly this once the
    /// variable's value is known, and a guard whose answer is already fixed does
    /// not belong in a plan: recorded as-is with the variable false it becomes
    /// `[ false = true ]`, permanently dead, and the steps beneath it can never run
    /// however the plan is later invoked. Callers fold such branches away.
    pub fn static_value(&self) -> Option<bool> {
        let Condition::Shell(raw) = self else { return None };
        fn atom(t: &str) -> Option<bool> {
            let t = t.trim();
            // What is read when the recipe runs is not decided before it: the
            // names of a listing, and whatever a reference stands for — a
            // file's contents, what a command prints, a value the run gives,
            // a variable of the shell, the text of a pattern target's name and
            // what the target computes from it.
            let of_a_name = crate::plan::stem_values::holds_mark(t);
            if of_a_name || t.contains(['$', '`', '{']) || crate::plan::listing::holds_stand_in(t) {
                return None;
            }
            let inner = t
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .map(str::trim)
                .or_else(|| t.strip_prefix("test ").map(str::trim))?;
            // A backslash quotes too, which `shell_words` does not follow, and which
            // files a pattern names is known when the recipe runs.
            if inner.contains('\\') || read_by_the_shell(inner) {
                return None;
            }
            // What is compared is what the shell makes of the words, `yes` of `"yes"`.
            let words = shell_words(inner)?;
            match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
                [a, "=", b] => Some(a == b),
                // Equality to some shells and an error to others.
                [_, "==", _] => None,
                [a, "!=", b] => Some(a != b),
                // `[ "TEXT" ]`, `[ -n "…" ]`, `[ -z "…" ]`: a one-argument test,
                // true exactly when the argument is not empty.
                [] => Some(false),                   // `[ ]`
                [a] => Some(!a.is_empty()),          // one argument: non-empty?
                ["-n", a] => Some(!a.is_empty()),
                ["-z", a] => Some(a.is_empty()),
                _ => None, // `-f`, `-d`, `-s`, … are about the filesystem, not the plan
            }
        }
        // `&&` and `||` bind alike and from the left: `a || b && c` is
        // `(a || b) && c`.
        let (mut value, mut joined, mut rest) = (None, "", raw.as_str());
        loop {
            let next = [rest.find("&&"), rest.find("||")].into_iter().flatten().min();
            let test = atom(&rest[..next.unwrap_or(rest.len())])?;
            value = Some(match (value, joined) {
                (None, _) => test,
                (Some(so_far), "&&") => so_far && test,
                (Some(so_far), _) => so_far || test,
            });
            match next {
                Some(at) => (joined, rest) = (&rest[at..at + 2], &rest[at + 2..]),
                None => return value,
            }
        }
    }

    /// Whether this condition can be evaluated natively (no shell subprocess).
    pub fn is_native(&self) -> bool {
        !matches!(self, Condition::Shell(_))
    }

    /// A human description for the plan/stage display.
    pub fn describe(&self) -> String {
        match self {
            Condition::FileExists(f) => format!("{f} exists"),
            Condition::FileNonEmpty(f) => format!("{f} exists and is non-empty"),
            Condition::FileMissing(f) => format!("{f} is missing"),
            Condition::DirExists(f) => format!("{f}/ exists"),
            Condition::Shell(c) => c.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{with_one_blank_between_words, Assigned, Beside, Condition};

    /// What a command prints, read as the text of an assignment: by itself, behind text and
    /// before it. What no step can be given is refused by what it is.
    /// `command-output-read-as-an-assignment` holds the values to what GNU Make builds.
    #[test]
    fn what_a_command_prints_is_read_as_an_assignment_is() {
        const BLANK: Result<&str, &str> = Err("a blank or a `#` it opens with");
        const COMMENT: Result<&str, &str> = Err("a `#` that opens a comment");
        const REFERENCE: Result<&str, &str> = Err("a `$` that refers to a variable");
        for (printed, alone, behind, before) in [
            ("a b ", Ok("a b "), Ok("a b "), Ok("a b ")),
            (" \t a b", Ok("a b"), Ok(" \t a b"), Ok("a b")),
            (r"a \#b \#c", Ok("a #b #c"), Ok("a #b #c"), Ok("a #b #c")),
            (r"a\nb \\ c\", Ok(r"a\nb \\ c\"), Ok(r"a\nb \\ c\"), Ok(r"a\nb \\ c\")),
            (r"a \\\#b", Ok(r"a \#b"), Ok(r"a \#b"), Ok(r"a \#b")),
            (r"a \\#b", Ok(r"a \"), Ok(r"a \"), COMMENT),
            ("a#b", Ok("a"), Ok("a"), COMMENT),
            ("a $$ $$b", Ok("a $ $b"), Ok("a $ $b"), Ok("a $ $b")),
            ("a # $b", Ok("a "), Ok("a "), COMMENT),
            ("a $b", REFERENCE, REFERENCE, REFERENCE),
            ("a$", REFERENCE, REFERENCE, REFERENCE),
        ] {
            for (before, after, read) in [
                (Beside::Nothing, Beside::Nothing, alone),
                (Beside::Text, Beside::Nothing, behind),
                (Beside::Nothing, Beside::Text, before),
                (Beside::Unknown, Beside::Nothing, if printed.starts_with(' ') { BLANK } else { alone }),
                (Beside::Nothing, Beside::Unknown, before),
            ] {
                let assigned = Assigned { before, after };
                assert_eq!(assigned.read(printed).as_deref(), read.as_ref().map(|text| *text), "{printed}: {assigned:?}");
            }
        }
    }

    fn decided(test: &str) -> Option<bool> {
        Condition::Shell(test.to_string()).static_value()
    }

    /// A command line has one blank between two words and none at either end;
    /// a blank inside quotes or after a backslash is text and stays, and a
    /// line whose quoting this cannot follow stays as it is.
    #[test]
    fn a_command_line_has_one_blank_between_two_words() {
        for (line, spelled) in [
            ("check-rdfxml  tiny.owl", "check-rdfxml tiny.owl"),
            ("  for f in  ; do \ttsvalid $f;  done ", "for f in ; do tsvalid $f; done"),
            ("case $d in .*|\"\") ;; *) rm -rf $d/* ;; esac  done", "case $d in .*|\"\") ;; *) rm -rf $d/* ;; esac done"),
            ("echo 'a  b'  \"c  d\"", "echo 'a  b' \"c  d\""),
            ("echo \"it's  so\"  'say \"x  y\"'", "echo \"it's  so\" 'say \"x  y\"'"),
            ("echo a\\  b", "echo a\\  b"),
            ("echo \"a\\\"  b\"  c", "echo \"a\\\"  b\" c"),
            ("x=$(cmd  -a)   y", "x=$(cmd -a) y"),
        ] {
            assert_eq!(with_one_blank_between_words(line), spelled, "{line}");
        }
        for line in ["echo \"$(cmd  'a  b')\"  x", "echo \"`cmd  x`\"  y", "echo 'open  x", "cat <<E\na  b\nE"] {
            assert_eq!(with_one_blank_between_words(line), line, "{line}");
        }
    }

    /// A test of literals is decided, `&&` and `||` binding alike and from
    /// the left.
    #[test]
    fn a_test_of_literals_is_decided() {
        assert_eq!(decided("[ true = true ]"), Some(true));
        assert_eq!(decided("[ false = true ]"), Some(false));
        assert_eq!(decided("[ a != b ]"), Some(true));
        assert_eq!(decided("[ \"yes\" = yes ]"), Some(true));
        assert_eq!(decided("[ 'a  b' = \"a  b\" ]"), Some(true));
        assert_eq!(decided("[ \"a\" != 'a' ]"), Some(false));
        assert_eq!(decided("[ \"\" = yes ]"), Some(false));
        assert_eq!(decided("[ a\\ b = ab ]"), None);
        assert_eq!(decided("[ a == a ]"), None);
        // What a shell makes of a pattern, or of `~`, it makes as the recipe runs.
        for test in ["[ *.txt = a.txt ]", "[ a.txt != ?.txt ]", "[ -n [ab].txt ]", "[ ~ = /root ]", "test *.txt = a.txt"] {
            assert_eq!(decided(test), None, "{test}");
        }
        assert_eq!(decided("[ \"*.txt\" = a.txt ]"), Some(false));
        assert_eq!(decided("[ a~ = 'a~' ]"), Some(true));
        assert_eq!(decided("[ \"some names\" ]"), Some(true));
        assert_eq!(decided("[ \"\" ]"), Some(false));
        assert_eq!(decided("[ -z \"\" ]"), Some(true));
        assert_eq!(decided("[ \"\" ] || [ \"x\" ] && [ true = true ]"), Some(true));
        assert_eq!(decided("[ \"x\" ] || [ \"\" ] && [ false = true ]"), Some(false));
        assert_eq!(decided("[ false = true ] && [ \"x\" ] || [ \"y\" ]"), Some(true));
        assert_eq!(decided("[ -f made.txt ]"), None);
    }

    /// A test of a path names the path its quotes hold, and is the shell's where
    /// the shell works the path out.
    #[test]
    fn a_test_of_a_quoted_path_names_the_path() {
        for (test, read) in [
            ("[ -f \"a.txt\" ]", Condition::FileExists("a.txt".into())),
            ("[ ! -e 'a b.txt' ]", Condition::FileMissing("a b.txt".into())),
            ("test -s \"a\".txt", Condition::FileNonEmpty("a.txt".into())),
            ("[ -d \"$D\" ]", Condition::Shell("[ -d \"$D\" ]".into())),
            ("[ -f \"*.txt\" ]", Condition::Shell("[ -f \"*.txt\" ]".into())),
            ("[ -f *.txt ]", Condition::Shell("[ -f *.txt ]".into())),
            ("test -d ~/data", Condition::Shell("test -d ~/data".into())),
            ("[ -f a~ ]", Condition::FileExists("a~".into())),
        ] {
            assert_eq!(Condition::parse(test), read, "{test}");
        }
    }

    /// What is read when the recipe runs is decided then: a file's contents,
    /// what a command prints, a value of the run, a variable of the shell,
    /// the names of a listing.
    #[test]
    fn a_test_of_what_the_run_reads_is_not_decided() {
        for test in [
            "[ \"{file:flag.txt}\" = yes ]",
            "[ \"{capture:1}\" ]",
            "[ {param:WHO} = bob ]",
            "[ \"{today}\" != 2020-01-01 ]",
            "[ $X = true ]",
            "[ \"`cat flag.txt`\" ]",
            "[ true = true ] && [ \"{capture:1}\" ]",
        ] {
            assert_eq!(decided(test), None, "{test}");
        }
        let names = crate::plan::Each::of("parts/*.txt", &[]).stand_in(1);
        assert_eq!(decided(&format!("[ \"{names}\" ]")), None);
        assert_eq!(decided(&format!("[ \"{}\" ]", crate::plan::listing::where_named(&names))), Some(true));
    }
}
