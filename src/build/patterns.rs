//! The pattern products: what is made of a repository's DOSDP templates and tables.
//!
//! * A module (`data/default/part.ofn`) stands beside each table. The tables of one
//!   folder are one batch: a run of the generator makes the modules of them all,
//!   from the templates, the tables and what else the plan says they need, in the
//!   standard build the preprocessed edit file.
//! * `definitions.owl` is the modules merged, by the steps the repository gives it.
//! * `pattern.owl` is the prototype of every template, with a table or without.
//! * The pattern half of the import seed is `all_pattern_terms.txt`, made of the
//!   term file beside each table and of `pattern_owl_seed.txt`, the terms of
//!   `pattern.owl` ([`PatternSeed`]).
//!
//! The plan states no target for these, since an engine makes them and no recipe
//! does. Each has a rule all the same, and [`make_product`] is that rule: a goal of
//! the run and a target that needs the product both come to it. The product is made
//! once in a run, with what it is made from and nothing else, where it is not there
//! or is older than one of those. One the plan does state a target for, as uPheno
//! does for `pattern.owl`, is made by that target.
//!
//! A run that builds nothing (`-n`) comes to the same rules, and where one would make
//! its product it says the command that does and takes the product for made.
//!
//! With patterns kept (`PAT=false`) none of them has a rule but
//! `all_pattern_terms.txt`, which is then the terms of the definitions as they stand.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::*;
use crate::model::Model;
use crate::spec::{DosdpPattern, DosdpSpec};

/// One of the two files of the import seed's pattern half that a target needs or a
/// run asks for by name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PatternSeed {
    /// `pattern_owl_seed.txt`, the terms of `pattern.owl`.
    OwlSeed,
    /// `all_pattern_terms.txt`, those and the terms of every table. With patterns
    /// kept, the terms of the definitions as they stand.
    AllTerms,
}

impl PatternSeed {
    const OWL_SEED: &'static str = "pattern_owl_seed.txt";
    const ALL_TERMS: &'static str = "all_pattern_terms.txt";

    /// The one `target` is the path of.
    pub fn named(target: &str) -> Option<PatternSeed> {
        match Path::new(target).file_name()?.to_str()? {
            Self::OWL_SEED => Some(PatternSeed::OwlSeed),
            Self::ALL_TERMS => Some(PatternSeed::AllTerms),
            _ => None,
        }
    }
}

/// What a path names, where it is that of a pattern product.
enum Product<'p> {
    Definitions,
    PatternOwl,
    Module(&'p DosdpPattern),
    Terms(&'p DosdpPattern),
    Seed(PatternSeed),
}

impl<'p> Product<'p> {
    /// The product `target` is the whole path of: a file of the same name in another
    /// folder is another file.
    fn named(repo: &Repo, dosdp: &'p DosdpSpec, target: &str) -> Option<Product<'p>> {
        let file_name = |path: &str| Path::new(path).file_name().map(|name| name.to_os_string());
        let is = |path: &str| file_name(path) == file_name(target) && names_one_file(repo, path, target);
        if is(&dosdp.output) {
            return Some(Product::Definitions);
        }
        if is(&pattern_owl(dosdp)) {
            return Some(Product::PatternOwl);
        }
        // The seed's files are where the plan says the build has them.
        if let Some(seed) = PatternSeed::named(target) {
            return repo.plan.native_targets.iter().any(|t| is(t)).then_some(Product::Seed(seed));
        }
        let beside = |ext: &str| dosdp.patterns.iter().find(|p| is(&beside_table(p, ext)));
        beside("ofn").map(Product::Module).or_else(|| beside("txt").map(Product::Terms))
    }
}

/// Whether a path is that of a pattern product, which has no target of the plan to
/// make it. The modules and the term files are those of the tables the plan names, in
/// whatever folders they are.
pub(super) fn is_product(repo: &Repo, target: &str) -> bool {
    repo.plan.dosdp.as_ref().is_some_and(|dosdp| Product::named(repo, dosdp, target).is_some())
}

/// The file beside the table of `pattern` with the extension `ext`: its module
/// (`ofn`) or its terms (`txt`), as a path of the plan.
pub(super) fn beside_table(pattern: &DosdpPattern, ext: &str) -> String {
    Path::new(&pattern.data).with_extension(ext).to_string_lossy().into_owned()
}

/// `pattern.owl`, which stands beside the definitions, as a path of the plan.
fn pattern_owl(dosdp: &DosdpSpec) -> String {
    Path::new(&dosdp.output).with_file_name("pattern.owl").to_string_lossy().into_owned()
}

/// Make the pattern product a run asks for by name. `Ok(false)` when the plan
/// generates no patterns.
pub fn build_pattern_product(repo: &OdkRepo, plan: &Plan, target: &str, opts: &ExecOpts) -> Result<bool> {
    let r = started(repo, plan, opts)?;
    let Some(dosdp) = plan.dosdp.as_ref() else { return Ok(false) };
    if !make_product(&r, dosdp, target)? && r.regenerate_patterns {
        match r.there(&r.dir.join(target)) {
            _ if assumed_new(&r, target) => status!("make: `{target}` is taken as new, and left as it is"),
            true => status!("make: `{target}` is up to date"),
            false => status!("make: no pattern has a table, so there is nothing to merge into `{target}`"),
        }
    }
    Ok(true)
}

/// Bring the pattern product `target`, which something needs, up to date.
pub(super) fn ensure_product(repo: &Repo, target: &str) -> Result<()> {
    let Some(dosdp) = repo.plan.dosdp.as_ref() else { return Ok(()) };
    super::passed_over(repo, target, make_product(repo, dosdp, target).map(|_| ()))
}

/// Make the pattern product `target` by its rule, and say whether it was made now.
fn make_product(repo: &Repo, dosdp: &DosdpSpec, target: &str) -> Result<bool> {
    let Some(product) = Product::named(repo, dosdp, target) else {
        bail!("no rule to make target `{target}`: no DOSDP pattern of the plan makes it");
    };
    let from_definitions =
        matches!(product, Product::Seed(PatternSeed::AllTerms)) && dosdp.cached_seed_query.is_some();
    if !repo.regenerate_patterns && !from_definitions {
        // None of the rules exists: the file there is stands, and one that is absent
        // is an error, as for any target its switch keeps.
        let pin = Pin { flag: "PAT".into(), group: "patterns".into(), explicit: true };
        if !repo.there(&repo.dir.join(target)) {
            return Err(pin.absent(target));
        }
        status!("make: `{target}` pinned ({pin})");
        return Ok(false);
    }
    match product {
        Product::Definitions => make_definitions(repo, dosdp),
        Product::PatternOwl => make_pattern_owl(repo, dosdp),
        Product::Module(pattern) => {
            let batches = batches(dosdp);
            let Some(batch) = batches.iter().find(|b| b.iter().any(|p| p.data == pattern.data)) else {
                return Ok(false);
            };
            // The run of the generator is for the module asked for: another of its
            // folder that is out of date is no reason for one.
            make_what_modules_need(repo, dosdp, batch)?;
            if !out_of_date(repo, &beside_table(pattern, "ofn"), made_from(dosdp, batch)) {
                return Ok(false);
            }
            make_modules(repo, dosdp, batch, &LabelsRead::default())
        }
        Product::Terms(pattern) => make_terms(repo, pattern),
        Product::Seed(PatternSeed::OwlSeed) => make_owl_seed(repo, dosdp, target),
        Product::Seed(PatternSeed::AllTerms) => make_all_terms(repo, dosdp, target),
    }
}

/// Bring the definitions up to date where the plan generates patterns, this run does not
/// keep them and an artefact of `plan` needs them, as a release build does before anything
/// else. The other products are made as a target needs them.
pub(super) fn ensure_definitions(repo: &Repo, plan: &Plan) -> Result<()> {
    let dosdp = repo.plan.dosdp.as_ref().filter(|_| repo.regenerate_patterns);
    let Some(dosdp) = dosdp else { return Ok(()) };
    let released: Vec<String> = plan.artefacts.iter().map(|a| a.target.clone()).collect();
    // What a step reads and no rule lists is needed as well: the merge of a release that is
    // stated by its configuration alone names the definitions, and its target needs nothing.
    let read_by = |steps: &[Step]| {
        let texts = crate::spec::step_texts(steps).into_iter().map(|(_, _, text)| text);
        texts.filter(|text| super::names_one_file(repo, text, &dosdp.output)).map(|_| dosdp.output.clone()).next()
    };
    let needs_of = |target: &str| match repo.target(target) {
        Some(a) => a.needs.iter().chain(a.inputs()).cloned().chain(read_by(&a.steps)).collect(),
        None => Vec::new(),
    };
    match crate::plan::reaches(&released, &needs_of, &|target| target == dosdp.output) {
        true => ensure_definitions_read_unnamed(repo),
        false => Ok(()),
    }
}

/// [`ensure_definitions`], for what reads them and names them nowhere.
pub(super) fn ensure_definitions_read_unnamed(repo: &Repo) -> Result<()> {
    let dosdp = repo.plan.dosdp.as_ref().filter(|_| repo.regenerate_patterns);
    let Some(dosdp) = dosdp else { return Ok(()) };
    super::passed_over(repo, "the pattern definitions", make_definitions(repo, dosdp).map(|_| ()))
}

/// Do `make` once in a run, under the name `stage`, whoever comes to it first, and
/// say whether it made anything. A build reaches a product more than once — the
/// merged edit file, the import seed, the release — and made again later in the run,
/// under `-B` or not, it could be made of labels the import closure did not hold the
/// first time, and ship beside what was made from the first. A stage that failed is
/// failed for every later target that needs it.
fn once(repo: &Repo, stage: &str, make: impl FnOnce() -> Result<bool>) -> Result<bool> {
    let stage = format!("\u{1}{stage}");
    match claim(repo, &stage) {
        Claimed::Held(mut held) => {
            held.succeed();
            held.settle(make())
        }
        Claimed::Built => Ok(false),
        Claimed::Failed => Err(Claimed::failed(&stage)),
        // Made by a build that waits for this one: the file is read as it stands.
        Claimed::Circular(c) => {
            status!("make: {}", c.dropped());
            Ok(false)
        }
    }
}

/// Whether the file at `path` is made again from `needs`, each a target or a path of the
/// plan: it is not there, one of them is newer than it or phony, or the run makes it again
/// whatever its age ([`made_again_anyway`]).
fn out_of_date<'n>(repo: &Repo, path: &str, needs: impl IntoIterator<Item = &'n str>) -> bool {
    let needs: Vec<&str> = needs.into_iter().collect();
    let files: Vec<PathBuf> =
        needs.iter().map(|n| repo.target_file(n).unwrap_or_else(|| repo.dir.join(n))).collect();
    made_again_anyway(repo, path)
        || needs.iter().any(|need| repo.plan.is_phony(need))
        || !is_newer_than_all(repo, &repo.dir.join(path), &files)
}

/// The patterns by the folder their tables are in, each folder one run of the
/// generator, in the order the plan names them. HPO has two: `data/default`, limited
/// to logical axioms, and `data/full`.
fn batches(dosdp: &DosdpSpec) -> Vec<Vec<&DosdpPattern>> {
    let mut out: Vec<Vec<&DosdpPattern>> = Vec::new();
    for pattern in &dosdp.patterns {
        let folder = |p: &DosdpPattern| Path::new(&p.data).parent().map(Path::to_path_buf);
        match out.last_mut().filter(|batch| folder(batch[0]) == folder(pattern)) {
            Some(batch) => batch.push(pattern),
            None => out.push(vec![pattern]),
        }
    }
    out
}

/// What the generator reads of the ontology: a term's label, and its values of each
/// annotation property.
type Labels = (HashMap<String, String>, HashMap<String, HashMap<String, Vec<String>>>);

/// The [`Labels`] of each ontology the modules read, by its path in the plan: one is
/// read once, at the first module that names it.
type LabelsRead = RefCell<HashMap<String, Rc<Labels>>>;

/// Every template the plan names, those with no table among them, in the order of
/// their names.
fn templates(dosdp: &DosdpSpec) -> Vec<&str> {
    let mut templates: Vec<&str> = match dosdp.templates.is_empty() {
        true => dosdp.patterns.iter().map(|p| p.template.as_str()).collect(),
        false => dosdp.templates.iter().map(String::as_str).collect(),
    };
    templates.sort();
    templates
}

/// What each module of `batch` is made from: they come of one run of the generator,
/// which reads every table of the folder and what else the plan says, and each lists
/// all the templates there are, so one with no table yet is among them.
fn made_from<'b>(dosdp: &'b DosdpSpec, batch: &'b [&DosdpPattern]) -> impl Iterator<Item = &'b str> {
    let of_the_batch = batch.iter().flat_map(|p| [&p.template, &p.data].into_iter().chain(&p.needs));
    of_the_batch.map(String::as_str).chain(templates(dosdp))
}

/// Bring what the modules of `batch` are made from up to date, each by the plan's own
/// rule for it: what the plan says they need, the tables and every template. A table or a
/// template that no rule makes and that is not there is for the generator to say. A phony
/// name no rule makes (`.PHONY: .FORCE`) is no file: it has the modules made in every run.
fn make_what_modules_need(repo: &Repo, dosdp: &DosdpSpec, batch: &[&DosdpPattern]) -> Result<()> {
    let mut looked_at: HashSet<&str> = HashSet::new();
    let needs = batch.iter().flat_map(|p| &p.needs).filter(|need| looked_at.insert(need));
    let made = each_need(repo, needs, |need| {
        let made = make_by_its_rule(repo, need, "the pattern modules")?;
        if !made && !repo.plan.is_phony(need) && !repo.there(&repo.dir.join(need)) {
            bail!("no rule to make target `{need}`, needed by the pattern modules");
        }
        Ok(())
    });
    let tables = batch.iter().map(|p| p.data.as_str());
    and_the_rest(repo, made, || make_what_is_read(repo, tables.chain(templates(dosdp)), "the pattern modules"))
}

/// Bring `file`, which `product` is made from, up to date by the plan's own rule for it, and
/// say whether it has one.
fn make_by_its_rule(repo: &Repo, file: &str, product: &str) -> Result<bool> {
    if repo.target(file).is_none() {
        return Ok(false);
    }
    run_target_recipe_inner(repo, file, &mut Default::default())
        .with_context(|| format!("building `{file}`, needed by {product}"))?;
    Ok(true)
}

/// Bring each of `files`, templates and tables that `product` is made from, up to date where
/// a rule of the plan makes it: a repository may list templates another one maintains, which
/// are downloaded and copied to their places. One that none makes is read as it stands.
fn make_what_is_read<'f>(repo: &Repo, files: impl IntoIterator<Item = &'f str>, product: &str) -> Result<()> {
    let mut looked_at: HashSet<&str> = HashSet::new();
    let files = files.into_iter().filter(|file| looked_at.insert(file));
    each_need(repo, files, |file| make_by_its_rule(repo, file, product).map(|_| ()))
}

/// Make the modules of `batch`, the patterns of one folder, where one of them is not
/// there or is older than what they are [`made_from`]. They are made together, as one
/// run of the generator makes them, with the labels of the ontology it names.
fn make_modules(repo: &Repo, dosdp: &DosdpSpec, batch: &[&DosdpPattern], read: &LabelsRead) -> Result<bool> {
    let Some(first) = batch.first() else { return Ok(false) };
    let folder = Path::new(&first.data).parent().unwrap_or(Path::new("")).display().to_string();
    once(repo, &format!("patterns:{folder}"), || {
        make_what_modules_need(repo, dosdp, batch)?;
        if !batch.iter().any(|p| out_of_date(repo, &beside_table(p, "ofn"), made_from(dosdp, batch))) {
            return Ok(false);
        }
        if !repo.builds() {
            return dry_run::say_modules(repo, batch).map(|()| true);
        }
        // The generator opens the ontology, which a run may take to be new without its
        // being there.
        let mut needs = batch.iter().flat_map(|p| &p.needs);
        if let Some(absent) = needs.find(|n| assumed_new(repo, n) && !repo.dir.join(n).exists()) {
            bail!("`{absent}`, which the pattern modules are made from, is not there");
        }
        status!("make: generating {} pattern module(s) in {folder}", batch.len());
        // Every table's template is read before any module is written: a table without
        // one stops the run of the generator with no module made, whichever it is.
        let templates: Vec<String> = batch
            .iter()
            .map(|p| {
                std::fs::read_to_string(repo.dir.join(&p.template))
                    .with_context(|| format!("reading DOSDP template {}", p.template))
            })
            .collect::<Result<_>>()?;
        for (i, (pattern, template)) in batch.iter().zip(&templates).enumerate() {
            let named = labels_for(repo, pattern, read)?;
            let (labels, index) = &*named;
            let options = generate_options(repo, pattern, index)?;
            let name = &pattern.name;
            let table = std::fs::read_to_string(repo.dir.join(&pattern.data))
                .with_context(|| format!("reading DOSDP data {}", pattern.data))?;
            let module = crate::dosdp::generate_with(template, &table, labels, &options)
                .with_context(|| format!("dosdp pattern `{name}`"))?;
            // Each run of the generator numbers its modules from
            // `urn:unnamed:ontology#ont1`.
            let mut module = crate::dosdp::numbered_ontology(module, i + 1)?;
            crate::dosdp::write_generated(&mut module, Some(&repo.dir.join(beside_table(pattern, "ofn"))))
                .with_context(|| format!("writing the `{name}` pattern module"))?;
        }
        Ok(true)
    })
}

/// The options the plan gives the run of the generator that makes the module of
/// `pattern`: `--restrict-axioms-to logical` is why MP's `definitions.owl` carries
/// 3,052 equivalences and not one annotation assertion.
fn generate_options(
    repo: &Repo,
    pattern: &DosdpPattern,
    index: &HashMap<String, HashMap<String, Vec<String>>>,
) -> Result<crate::dosdp::GenerateOptions> {
    // How it reads CURIEs: by the prefix file it names, then, with `--obo-prefixes`,
    // by the OBO ones. A named file that cannot be read is an error, not a file with
    // no prefixes.
    let named = match &pattern.prefixes {
        Some(file) => crate::dosdp::Prefixes::read_file(&repo.dir.join(file))
            .with_context(|| format!("dosdp pattern `{}`", pattern.name))?,
        None => Vec::new(),
    };
    Ok(crate::dosdp::GenerateOptions {
        annotation_index: index.clone(),
        prefixes: crate::dosdp::Prefixes::new(named, pattern.obo_prefixes),
        restrict_axioms: pattern
            .restrict_axioms
            .as_deref()
            .map(crate::dosdp::Restrict::parse)
            .transpose()
            .with_context(|| format!("dosdp pattern `{}`: restrict_axioms", pattern.name))?
            .unwrap_or_default(),
        restrict_axioms_column: pattern.restrict_axioms_column.clone(),
        add_axiom_source_annotation: pattern.add_axiom_source_annotation,
        axiom_source_annotation_property: pattern.axiom_source_annotation_property.clone(),
        generate_defined_class: pattern.generate_defined_class,
        ..Default::default()
    })
}

/// The labels and the annotations the text of `pattern` is filled with: those of the
/// ontology its plan names and of what that imports, by the catalog, since a filler's
/// label lives in the imports. OBA's edit file imports `patterns/definitions.owl`, and
/// that is how a filler whose only label a pattern gave it resolves at all:
/// `OBA:0000099` has no `name:` in the edit file, and "membrane potential trait" is its
/// own `defined_class_name` from a pattern row.
fn labels_for(repo: &Repo, pattern: &DosdpPattern, read: &LabelsRead) -> Result<Rc<Labels>> {
    let Some(named) = &pattern.ontology else { return Ok(Rc::default()) };
    if let Some(labels) = read.borrow().get(named) {
        return Ok(Rc::clone(labels));
    }
    let catalog = load_catalog_planned(repo);
    let _through = crate::io::imports::read_through(super::planned_places(repo, &catalog));
    let ontology = crate::io::load(&repo.dir.join(named))
        .with_context(|| format!("reading `{named}`, which the pattern modules take their labels from"))?;
    let closure = load_closure(repo, &ontology, &catalog)?;
    let sources: Vec<&Model> = std::iter::once(&ontology).chain(&closure).collect();
    let labels = Rc::new(crate::dosdp::ontology_context_from_models(&sources));
    read.borrow_mut().insert(named.clone(), Rc::clone(&labels));
    Ok(labels)
}

/// Bring `definitions.owl` up to date with the modules it is merged from, and them
/// with what they are made from. With no table yet there is nothing to merge, and no
/// file is written.
fn make_definitions(repo: &Repo, dosdp: &DosdpSpec) -> Result<bool> {
    once(repo, "patterns", || {
        if dosdp.patterns.is_empty() && dosdp.merged_with.is_empty() {
            return Ok(false);
        }
        let labels = LabelsRead::default();
        let made = each_need(repo, batches(dosdp), |batch| make_modules(repo, dosdp, &batch, &labels).map(|_| ()));
        let merged_with = || {
            each_need(repo, &dosdp.merged_with, |file| {
                if !make_by_its_rule(repo, file, "the pattern definitions")? && !repo.there(&repo.dir.join(file)) {
                    bail!("no rule to make target `{file}`, needed by `{}`", dosdp.output);
                }
                Ok(())
            })
        };
        and_the_rest(repo, made, merged_with)?;
        let modules: Vec<String> = dosdp.patterns.iter().map(|p| beside_table(p, "ofn")).collect();
        if !out_of_date(repo, &dosdp.output, modules.iter().chain(&dosdp.merged_with).map(String::as_str)) {
            return Ok(false);
        }
        if !repo.builds() {
            return dry_run::say_definitions(repo, dosdp, &modules).map(|()| true);
        }
        status!("make: merging {} pattern module(s) into {}", modules.len(), dosdp.output);
        let mut definitions = empty_model();
        let mut held = Held::default();
        for module in &modules {
            let read = crate::io::load(&repo.dir.join(module)).with_context(|| format!("reading {module}"))?;
            merge_model_into(&mut definitions, &mut held, &read);
        }
        // What the repository does with the merged modules (`dosdp.steps`): the two IRI
        // stamps, and any step it adds, such as OBA's `query --update`.
        let others = (!dosdp.merged_with.is_empty()).then(|| Step::Op(Op::plain_merge(dosdp.merged_with.clone())));
        let own = dosdp.steps.iter().cloned().map(crate::spec::StepSpec::into_step);
        let steps: Vec<Step> = others.into_iter().chain(own).collect();
        let steps = steps_with_files(repo, &steps)?.unwrap_or(steps);
        let catalog = load_catalog_planned(repo);
        let _through = crate::io::imports::read_through(super::planned_places(repo, &catalog));
        let work = repo.work_dir(&repo.dir)?;
        let output = Some(&dosdp.output);
        let mut definitions = as_the_recipe_of(None, || {
            run_steps(repo, &steps, definitions, &catalog, &work, output.map(|o| &**o), true, true, true, None, &mut Made::Nowhere)
        })?;
        // The definitions declare only the default prefixes (`:` bound to the ontology
        // IRI plus `owl`/`rdf`/`xml`/`xsd`/`rdfs`), so OBO IRIs stand in full. That is
        // the shape released pattern files have; another would rewrite every line of
        // every release diff.
        definitions.prefixes = crate::io::robot_ofn_prefixes(&definitions);
        // They are written in functional syntax under a `.owl` name. A pattern can give
        // a plain annotation assertion and one of the same value with annotations of its
        // own (an `exact_synonym` whose column coincides with a computed synonym that
        // has an `xref`). RDF/XML cannot hold both: the plain one is lost in the other.
        let out = repo.dir.join(&dosdp.output);
        repo.making(&dosdp.output, &out, || {
            crate::io::save_as(&mut definitions, &out, crate::io::Format::Functional)
        })?;
        // The file the steps end on (`definitions.ofn`) is this one on its way to its
        // name, which it is moved to: nothing is left where it was.
        for staged in staged_writes(&steps).iter().map(|path| repo.dir.join(path)).filter(|path| *path != out) {
            let _ = std::fs::remove_file(&staged);
        }
        Ok(true)
    })
}

/// Bring `pattern.owl` up to date with the templates, of which it is the prototype,
/// merged under `urn:unnamed:ontology#ont1`; or by the plan's own target for it,
/// where it has one.
///
/// A committed file that no template is newer than stands, as in a fresh clone.
/// Written again it would be another release artefact, and the terms of it another
/// import seed: 48 terms more, which moved every one of nine import modules.
fn make_pattern_owl(repo: &Repo, dosdp: &DosdpSpec) -> Result<bool> {
    let target = pattern_owl(dosdp);
    if repo.target(&target).is_some() {
        run_target_recipe_inner(repo, &target, &mut Default::default())?;
        return Ok(true);
    }
    once(repo, "pattern.owl", || {
        let templates = templates(dosdp);
        make_what_is_read(repo, templates.iter().copied(), &target)?;
        if !out_of_date(repo, &target, templates.iter().copied()) {
            return Ok(false);
        }
        if !repo.builds() {
            dry_run::say_prototype(repo, dosdp, &target);
            return Ok(true);
        }
        let labels = HashMap::new();
        let mut patterns = Model::default();
        let mut held = Held::default();
        for template in templates {
            let text = std::fs::read_to_string(repo.dir.join(template)).with_context(|| format!("reading {template}"))?;
            let prototype = crate::dosdp::prototype(&text, &labels)
                .with_context(|| format!("prototyping dosdp pattern {template}"))?;
            merge_model_into(&mut patterns, &mut held, &prototype);
        }
        let mut patterns = crate::dosdp::numbered_ontology(patterns, 1)?;
        crate::dosdp::write_generated(&mut patterns, Some(&repo.dir.join(&target)))?;
        Ok(true)
    })
}

/// Bring the term file of `pattern` up to date with its template and its table: the
/// terms the table gives the template, one a line.
fn make_terms(repo: &Repo, pattern: &DosdpPattern) -> Result<bool> {
    let target = beside_table(pattern, "txt");
    once(repo, &format!("terms:{target}"), || {
        make_what_is_read(repo, [pattern.data.as_str(), &pattern.template], &target)?;
        if !out_of_date(repo, &target, [pattern.template.as_str(), &pattern.data]) {
            return Ok(false);
        }
        if !repo.builds() {
            if !repo.there(&repo.dir.join(&pattern.template)) {
                bail!("DOSDP template {} is not there", pattern.template);
            }
            dry_run::say_terms(repo, pattern, &target);
            return Ok(true);
        }
        let template = std::fs::read_to_string(repo.dir.join(&pattern.template))
            .with_context(|| format!("reading DOSDP template {}", pattern.template))?;
        let table = std::fs::read(repo.dir.join(&pattern.data))
            .with_context(|| format!("reading DOSDP data {}", pattern.data))?;
        let terms = crate::dosdp::terms(&template, &String::from_utf8_lossy(&table))
            .with_context(|| format!("dosdp terms for `{}`", pattern.name))?;
        let body: String = terms.iter().map(|term| format!("{term}\n")).collect();
        write_product(repo, &target, &body)?;
        Ok(true)
    })
}

/// Bring `target`, a `pattern_owl_seed.txt`, up to date with `pattern.owl`: what
/// `terms.sparql` finds in it.
///
/// It is the file that is asked, and that is no formality. A template whose
/// `pattern_iri` is a bare file name gives that name a title, which the prototype
/// holds as a relative IRI and a reader resolves against the default prefix: the file
/// gives `urn:unnamed:ontology#ont1entity_homeostasis_trait.yaml`, and the prototype
/// in memory `entity_homeostasis_trait.yaml`.
fn make_owl_seed(repo: &Repo, dosdp: &DosdpSpec, target: &str) -> Result<bool> {
    let patterns = pattern_owl(dosdp);
    once(repo, &format!("terms:{target}"), || {
        make_pattern_owl(repo, dosdp)
            .with_context(|| format!("building prerequisite `{patterns}` of `{target}`"))?;
        if !out_of_date(repo, target, [patterns.as_str()]) {
            return Ok(false);
        }
        let sparql_dir = match repo.var("SPARQLDIR") {
            "" => "../sparql",
            dir => dir,
        };
        make_terms_found(repo, &patterns, &format!("{sparql_dir}/terms.sparql"), target)?;
        Ok(true)
    })
}

/// Bring `target`, an `all_pattern_terms.txt`, up to date with the term file beside
/// each table and the terms of `pattern.owl`, which it holds sorted, each once. With
/// patterns kept it is what the plan's query finds in the definitions, read off the
/// rule the `PAT=false` half of the configuration has for it.
fn make_all_terms(repo: &Repo, dosdp: &DosdpSpec, target: &str) -> Result<bool> {
    once(repo, &format!("terms:{target}"), || {
        if let (false, Some(query)) = (repo.regenerate_patterns, &dosdp.cached_seed_query) {
            if !repo.there(&repo.dir.join(&dosdp.output)) {
                return Err(no_rule(&dosdp.output, target));
            }
            if !out_of_date(repo, target, [dosdp.output.as_str()]) {
                return Ok(false);
            }
            make_terms_found(repo, &dosdp.output, query, target)?;
            return Ok(true);
        }
        let owl_seed = Path::new(target).with_file_name(PatternSeed::OWL_SEED).to_string_lossy().into_owned();
        let made = each_need(repo, &dosdp.patterns, |pattern| make_terms(repo, pattern).map(|_| ()));
        and_the_rest(repo, made, || make_owl_seed(repo, dosdp, &owl_seed).map(|_| ()))?;
        let terms = dosdp.patterns.iter().map(|pattern| beside_table(pattern, "txt"));
        let needs: Vec<String> = terms.chain([owl_seed]).collect();
        if !out_of_date(repo, target, needs.iter().map(String::as_str)) {
            return Ok(false);
        }
        if !repo.builds() {
            dry_run::say_all_terms(repo, &needs, target);
            return Ok(true);
        }
        let mut text = String::new();
        for need in &needs {
            // One the run takes to be new without its being there adds nothing.
            if assumed_new(repo, need) && !repo.dir.join(need).exists() {
                status!("make: `{need}` is not there, and `{target}` is made without it");
                continue;
            }
            text += &std::fs::read_to_string(repo.dir.join(need)).with_context(|| format!("reading {need}"))?;
        }
        let lines: BTreeSet<&str> = text.split_terminator('\n').collect();
        write_product(repo, target, &lines.iter().map(|line| format!("{line}\n")).collect::<String>())?;
        Ok(true)
    })
}

/// Write to `target` the rows the query in the file `query` finds in the ontology
/// `file`, as CSV with a `term` header and CRLF line endings: nothing, not a header
/// either, where it finds none. It is the query that is run, and not the signature
/// read: the rows are in the order `query` writes them in.
fn make_terms_found(repo: &Repo, file: &str, query: &str, target: &str) -> Result<()> {
    if !repo.builds() {
        dry_run::say_terms_found(repo, file, query, target);
        return Ok(());
    }
    let query = std::fs::read_to_string(repo.dir.join(query)).with_context(|| format!("reading {query}"))?;
    let model = crate::io::load(&repo.dir.join(file)).with_context(|| format!("reading {file}"))?;
    let table = crate::cmd::query::ordered_table(&crate::sparql::Queryable::from_model(&model)?, &query)?;
    let terms = table.rows.iter().filter_map(|row| row.first());
    let lines = (!table.rows.is_empty()).then_some("term").into_iter().chain(terms.map(|t| t.as_ref()));
    write_product(repo, target, &lines.map(|line| format!("{line}\r\n")).collect::<String>())
}

/// Write `text` to `target`, a path of the plan, in a folder that may not be there.
fn write_product(repo: &Repo, target: &str, text: &str) -> Result<()> {
    let path = repo.dir.join(target);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    }
    std::fs::write(&path, text).with_context(|| format!("writing {target}"))
}
