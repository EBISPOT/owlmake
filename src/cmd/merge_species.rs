//! `merge-species` — fold species-specific classes into taxon-neutral ones to
//! build UBERON-style "composite" cross-species ontologies. The fold is
//! reasoner-driven: which classes are specific to a taxon is an inference, not
//! something the edit file states.
//!
//! For each `(taxon, linking-property, suffix)` operation:
//!
//! 1. Assert `taxon-part ≡ <link> some <taxon>`, classify, and collect every
//!    inferred subclass — the taxon-specific classes.
//! 2. From `C ≡ N ⊓ (P some T)` equivalence definitions, map each species class
//!    `C` to its taxon-neutral counterpart `N` (and the full defining expression).
//! 3. For each `C`: take its axioms plus inferred direct superclasses, *translate*
//!    them by substituting `C→N` recursively through class expressions, suffix its
//!    label, drop axioms the neutral class already entails, and delete `C`.
//!
//! Operations are read from a batch TSV (`taxon ⟨tab⟩ label ⟨tab⟩ link-props
//! ⟨tab⟩ included-props`) or generated from UBERON's `config/taxa.yaml`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationSubject, AnnotationValue, Build,
    Class, ClassExpression as CE, Component, DeclareClass, EquivalentClasses, Literal,
    ObjectPropertyExpression as OPE, SubClassOf,
};
use horned_owl::model::MutableOntology;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::cmd::babelon::expand_curie;
use crate::model::{Model, Str};
use crate::reason::el;

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const IN_SUBSET: &str = "http://www.geneontology.org/formats/oboInOwl#inSubset";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcaMode {
    /// Keep general class axioms referencing merged classes unchanged.
    Original,
    /// Translate them.
    Translate,
    /// Remove them.
    Delete,
}

pub struct Options {
    pub extended_translation: bool,
    pub gca_mode: GcaMode,
    pub remove_declarations: bool,
}

#[derive(Debug, Clone)]
pub struct MergeOp {
    pub taxon: String,
    pub label: String,
    pub link_properties: Vec<String>,
    pub included_properties: Vec<String>,
}

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// Batch file describing the merges (`taxon\tlabel\tlink-props\tincluded-props`).
    #[arg(short = 'b', long = "batch-file")]
    pub batch_file: Option<PathBuf>,
    /// Single-merge taxon (CURIE or IRI), if no batch file.
    #[arg(short = 't', long)]
    pub taxon: Option<String>,
    #[arg(short = 'p', long)]
    pub property: Vec<String>,
    #[arg(short = 's', long)]
    pub suffix: Option<String>,
    #[arg(short = 'q', long = "include-property")]
    pub include_property: Vec<String>,
    #[arg(short = 'x', long = "extended-translation")]
    pub extended_translation: bool,
    #[arg(short = 'g', long = "translate-gcas")]
    pub translate_gcas: bool,
    #[arg(short = 'G', long = "remove-gcas")]
    pub remove_gcas: bool,
    #[arg(short = 'd', long = "remove-declarations")]
    pub remove_declarations: bool,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;

    let ops = if let Some(bf) = &args.batch_file {
        parse_batch(&std::fs::read_to_string(bf).with_context(|| format!("reading {}", bf.display()))?)
    } else if let Some(t) = &args.taxon {
        let props = if args.property.is_empty() {
            vec![expand_curie("BFO:0000050")]
        } else {
            args.property.iter().map(|p| expand_curie(p)).collect()
        };
        vec![MergeOp {
            taxon: expand_curie(t),
            label: args.suffix.clone().unwrap_or_else(|| "species specific".into()),
            link_properties: props,
            included_properties: args.include_property.iter().map(|p| expand_curie(p)).collect(),
        }]
    } else {
        vec![]
    };
    let gca_mode = if args.translate_gcas {
        GcaMode::Translate
    } else if args.remove_gcas {
        GcaMode::Delete
    } else {
        GcaMode::Original
    };
    let mut model = merge_species(
        model,
        &ops,
        &Options {
            extended_translation: args.extended_translation,
            gca_mode,
            remove_declarations: args.remove_declarations,
        },
    )?;
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// Parse a `merge-species` batch TSV (CURIEs expanded to full IRIs).
pub fn parse_batch(text: &str) -> Vec<MergeOp> {
    let mut ops = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let split = |s: &str| s.split(',').filter(|x| !x.is_empty()).map(|x| expand_curie(x.trim())).collect();
        ops.push(MergeOp {
            taxon: expand_curie(f[0].trim()),
            label: f.get(1).map(|s| s.trim().to_string()).unwrap_or_else(|| "species specific".into()),
            link_properties: if f.len() > 2 && !f[2].trim().is_empty() {
                split(f[2])
            } else {
                vec![expand_curie("BFO:0000050")]
            },
            included_properties: if f.len() > 3 { split(f[3]) } else { vec![] },
        });
    }
    ops
}

/// Build the merge table UBERON's `config/taxa.yaml` describes: one [`MergeOp`]
/// per species listed there, with link/included properties defaulting to the
/// file's `defaults.compositing.unfold_over` / `preserve`.
pub fn ops_from_taxa_yaml(text: &str) -> Result<Vec<MergeOp>> {
    let y: serde_yaml::Value = serde_yaml::from_str(text).context("parsing taxa.yaml")?;
    let comp = |v: &serde_yaml::Value, k: &str| -> Vec<String> {
        v.get("compositing")
            .and_then(|c| c.get(k))
            .and_then(|s| s.as_sequence())
            .map(|seq| seq.iter().filter_map(|x| x.as_str()).map(expand_curie).collect())
            .unwrap_or_default()
    };
    let defaults = y.get("defaults").cloned().unwrap_or(serde_yaml::Value::Null);
    let mut def_links = comp(&defaults, "unfold_over");
    if def_links.is_empty() {
        def_links = vec![expand_curie("BFO:0000050"), expand_curie("BFO:0000066")];
    }
    let def_preserve = comp(&defaults, "preserve");

    let mut ops = Vec::new();
    if let Some(species) = y.get("species").and_then(|s| s.as_sequence()) {
        for sp in species {
            let Some(taxon) = sp.get("taxon_id").and_then(|t| t.as_str()) else { continue };
            let links = {
                let l = comp(sp, "unfold_over");
                if l.is_empty() { def_links.clone() } else { l }
            };
            let preserve = {
                let p = comp(sp, "preserve");
                if p.is_empty() { def_preserve.clone() } else { p }
            };
            ops.push(MergeOp {
                taxon: expand_curie(taxon),
                label: sp.get("label").and_then(|l| l.as_str()).unwrap_or("species specific").to_string(),
                link_properties: links,
                included_properties: preserve,
            });
        }
    }
    Ok(ops)
}

/// Run every merge operation in sequence, each over each of its link properties;
/// every unfold sees the model the previous one produced.
///
/// The model is classified once for as long as no unfold changes it: each unfold
/// defines its own class of taxon parts on top of that classification.
pub fn merge_species(mut model: Model, ops: &[MergeOp], opts: &Options) -> Result<Model> {
    let total = ops.len();
    let links: Vec<&str> = ops.iter().flat_map(|op| op.link_properties.iter().map(String::as_str)).collect();
    let mut classified: Option<el::Definable> = None;
    for (i, op) in ops.iter().enumerate() {
        for link in &op.link_properties {
            if classified.is_none() {
                classified = el::Definable::of(&model, links.iter().copied());
            }
            let of = format!("merge-species: {} ({} of {total})", op.label, i + 1);
            if merge_one(&mut model, classified.as_mut(), op, link, opts, &of)? {
                classified = None;
            }
        }
    }
    Ok(model)
}

/// An ontology classified with the definition of a taxon's parts in it.
enum Classified<'a> {
    Defined(el::Defined<'a>),
    Whole(el::Reasoner),
}

impl std::ops::Deref for Classified<'_> {
    type Target = el::Reasoner;

    fn deref(&self) -> &el::Reasoner {
        match self {
            Classified::Defined(d) => d,
            Classified::Whole(r) => r,
        }
    }
}

/// One unfold: fold the classes specific to `op`'s taxon (via `link`) into their
/// taxon-neutral counterparts. `classified` is the classification of `model`,
/// where it takes definitions. Says whether the model changed in a way a
/// classification of it could show.
fn merge_one(
    model: &mut Model,
    classified: Option<&mut el::Definable>,
    op: &MergeOp,
    link: &str,
    opts: &Options,
    of: &str,
) -> Result<bool> {
    let b = Build::new();
    let (taxon, suffix, included) = (op.taxon.as_str(), op.label.as_str(), op.included_properties.as_slice());
    let tx_root = format!("{taxon}-part");

    // 1. Classify with a temporary `tx_root ≡ link some taxon` to enumerate the
    //    taxon-specific classes (all inferred subclasses of tx_root).
    let reasoner = match classified {
        Some(ontology) => Classified::Defined(ontology.define(&tx_root, link, taxon)),
        None => {
            let temp: AnnotatedComponent<Str> = Component::EquivalentClasses(EquivalentClasses(vec![
                CE::Class(b.class(tx_root.as_str())),
                CE::ObjectSomeValuesFrom {
                    ope: OPE::ObjectProperty(b.object_property(link)),
                    bce: Box::new(CE::Class(b.class(taxon))),
                },
            ]))
            .into();
            model.ont.insert(temp.clone());
            let reasoner = el::Reasoner::classify(model);
            model.ont.remove(&temp);
            Classified::Whole(reasoner)
        }
    };
    let unsat = reasoner.unsatisfiable();
    if !unsat.is_empty() {
        anyhow::bail!("merge-species: ontology has {} unsatisfiable class(es)", unsat.len());
    }

    // The classes are taken in the order a set of them is iterated in — bucket
    // order over the class hashes — because an axiom two classes translate
    // alike is kept as the FIRST class's object, with what that object shares.
    let tx_classes = reasoner.subclasses(&tx_root);
    if tx_classes.is_empty() {
        // Nothing to fold, and no general class axiom names a folded class.
        status!("{of}: no class is specific to it");
        return Ok(false);
    }
    let mut sup_dir: HashMap<String, Vec<String>> = HashMap::new();
    for (sub, sup) in reasoner.direct_subsumptions_of(&tx_classes) {
        sup_dir.entry(sub).or_default().push(sup);
    }
    let hashes: Vec<i32> = tx_classes.iter().map(|c| crate::owlapi_hash::class_hash(c)).collect();
    let tx_classes: Vec<String> = crate::owlapi_hash::hashset_order_of(&hashes, tx_classes.len())
        .into_iter()
        .map(|i| tx_classes[i].clone())
        .collect();

    // 2. ecMap (C → N) and exMap (C → "N ⊓ (P some T)") from equivalence axioms
    //    mentioning both the taxon and the link property.
    //
    //    A class can appear in several qualifying equivalences — its own
    //    definition and as a conjunct in other classes' definitions — and the
    //    LAST write wins, per axiom. The iteration order that decides the
    //    winner is the hash-set order the axioms are read in: OWLAPI content
    //    hash buckets (see `owlapi_hash`), document order within a
    //    bucket. Within one axiom, members and operands iterate in OWLAPI
    //    sorted order, so the last class operand of the last intersection
    //    wins. Nothing here prefers an own definition; a foreign context CAN
    //    map a class to a self-referencing expression, and the translation
    //    then carries the class name through — the leftover mentions are what
    //    keep such a class in the signature.
    let tx_set: HashSet<&String> = tx_classes.iter().collect();
    let mut ec_map: HashMap<String, String> = HashMap::new();
    let mut ex_map: HashMap<String, CE<Str>> = HashMap::new();
    let qualifying: Vec<&AnnotatedComponent<Str>> = model
        .ont
        .iter()
        .filter(|ac| {
            let Component::EquivalentClasses(eqc) = &ac.component else { return false };
            let sig = class_iris_ce_list(&eqc.0);
            sig.contains(taxon) && mentions_property(&eqc.0, link)
        })
        .collect();
    let hashes: Vec<i32> = qualifying
        .iter()
        .map(|ac| {
            let Component::EquivalentClasses(eqc) = &ac.component else { unreachable!() };
            crate::owlapi_hash::equivalent_classes_hash(&eqc.0, &ac.ann, model.natural_order())
        })
        .collect();
    // The set the axioms are read from holds EVERY EquivalentClasses axiom;
    // qualification filters during iteration, so the bucket mask comes from
    // the full count.
    let total_eq = model
        .ont
        .iter()
        .filter(|ac| matches!(&ac.component, Component::EquivalentClasses(_)))
        .count();
    for i in crate::owlapi_hash::hashset_order_of(&hashes, total_eq) {
        let Component::EquivalentClasses(eqc) = &qualifying[i].component else { unreachable!() };
        let mut members: Vec<&CE<Str>> = eqc.0.iter().collect();
        members.sort_by(|a, b| model.natural_order().ce(a, b));
        let sig = class_iris_ce_list(&eqc.0);
        for c in &sig {
            if !tx_set.contains(c) {
                continue;
            }
            for x in &members {
                if matches!(x, CE::Class(xc) if xc.0.as_ref() == c.as_str()) {
                    continue;
                }
                if let CE::ObjectIntersectionOf(operands) = x {
                    let mut ops: Vec<&CE<Str>> = operands.iter().collect();
                    ops.sort_by(|a, b| model.natural_order().ce(a, b));
                    for n in ops {
                        if let CE::Class(nc) = n {
                            ec_map.insert(c.clone(), nc.0.as_ref().to_string());
                            ex_map.insert(c.clone(), (*x).clone());
                        }
                    }
                }
            }
        }
    }

    // In one pass over the axioms: what each superclass expression is asserted
    // above (for the redundancy check), the "skippable" upper-level and
    // non-informative classes, and the axioms about each taxon-specific class,
    // in the order the model iterates in.
    let mut asserted: FxHashMap<&CE<Str>, FxHashSet<&str>> = FxHashMap::default();
    let mut skippable: HashSet<String> = HashSet::new();
    let mut about: FxHashMap<&str, Vec<&AnnotatedComponent<Str>>> =
        tx_classes.iter().map(|c| (c.as_str(), Vec::new())).collect();
    for ac in model.ont.iter() {
        match &ac.component {
            Component::SubClassOf(sc) => {
                if let CE::Class(c) = &sc.sub {
                    asserted.entry(&sc.sup).or_default().insert(c.0.as_ref());
                    if let Some(axioms) = about.get_mut(c.0.as_ref()) {
                        axioms.push(ac);
                    }
                }
            }
            Component::EquivalentClasses(eqc) => {
                for (i, member) in eqc.0.iter().enumerate() {
                    let CE::Class(c) = member else { continue };
                    // An axiom is about a class once, however often it names it.
                    if eqc.0[..i].contains(member) {
                        continue;
                    }
                    if let Some(axioms) = about.get_mut(c.0.as_ref()) {
                        axioms.push(ac);
                    }
                }
            }
            Component::AnnotationAssertion(aa) => {
                let AnnotationSubject::IRI(subject) = &aa.subject else { continue };
                if aa.ann.ap.0.as_ref() == IN_SUBSET {
                    if let AnnotationValue::IRI(v) = &aa.ann.av {
                        let v = v.as_ref();
                        if v.contains("upper_level") || v.contains("non_informative") || v.contains("early_development") {
                            skippable.insert(subject.as_ref().to_string());
                        }
                    }
                }
                if let Some(axioms) = about.get_mut(subject.as_ref()) {
                    axioms.push(ac);
                }
            }
            _ => {}
        }
    }
    let hierarchy = Hierarchy { classified: &reasoner, asserted: &asserted };

    // Keyed by the axiom's identity; the first record is the one that counts,
    // because the first insertion of an axiom is the object the ontology keeps.
    let mut shared_recs: HashMap<u64, Vec<crate::model::SharedNode>> = HashMap::new();
    let tr = Translator {
        used: Default::default(),
        b: &b,
        ec_map: &ec_map,
        ex_map: &ex_map,
        extended: opts.extended_translation,
    };

    // 3. Process each taxon-specific class.
    let mut to_remove: Vec<AnnotatedComponent<Str>> = Vec::new();
    let mut to_add: Vec<AnnotatedComponent<Str>> = Vec::new();
    let mut bar = crate::progress::Progress::new("merge-species", 0);

    for (n, c) in tx_classes.iter().enumerate() {
        bar.line(&format!("{of}: {n} of {} classes", tx_classes.len()));
        // Gather the axioms "about" C: its asserted SubClassOf/EquivalentClasses/
        // annotations, plus its inferred direct named superclasses.
        // Each axiom about C travels WITH its own annotations: a synonym's
        // `oboInOwl:hasDbXref`, a definition's provenance. Translating the bare
        // component instead silently unreified every assertion the species merge
        // rewrote — 29,004 annotated `hasExactSynonym` in `composite-metazoan.owl`
        // kept their text and lost their source.
        let mut axioms: Vec<(Component<Str>, std::collections::BTreeSet<Annotation<Str>>)> =
            Vec::new();
        for ac in &about[c.as_str()] {
            axioms.push((ac.component.clone(), ac.ann.clone()));
            to_remove.push((*ac).clone());
        }
        for p in sup_dir.get(c).into_iter().flatten() {
            if p != &tx_root {
                // Synthesised from the inferred hierarchy, so it carries no
                // annotations of its own.
                axioms.push((
                    Component::SubClassOf(SubClassOf {
                        sub: CE::Class(b.class(c.as_str())),
                        sup: CE::Class(b.class(p.as_str())),
                    }),
                    Default::default(),
                ));
            }
        }
        if opts.remove_declarations && ec_map.contains_key(c) {
            to_remove.push(Component::DeclareClass(DeclareClass(b.class(c.as_str()))).into());
        }

        let merged = ec_map.contains_key(c);
        for (axiom, anns) in axioms {
            let Some(t) = tr.translate_axiom(&axiom, c, suffix, Some(&hierarchy), included) else {
                continue;
            };
            let named = class_iris(&t);
            // Drop translations that pull in an upper-level/non-informative class.
            if merged && named.iter().any(|s| skippable.contains(s)) {
                continue;
            }
            // Never re-introduce the temporary tx_root.
            if named.contains(&tx_root) {
                continue;
            }
            // A translated LOGICAL axiom is re-asserted BARE: the translation
            // builds a new axiom and its reification does not follow it. An
            // annotation assertion keeps its axiom annotations only when it
            // passes through UNCHANGED — a relabelled one (the `(suffix)` form)
            // is a new assertion with none. This is what keeps a synonym's
            // `hasDbXref` reification on an untouched assertion while the
            // brain-atlas equivalences come back without their `rdfs:label`
            // reification blocks.
            let keep_anns = t == axiom && matches!(t, Component::AnnotationAssertion(_));
            let ac = AnnotatedComponent {
                component: t,
                ann: if keep_anns { anns } else { Default::default() },
            };
            tr.record_shared(&ac, &mut shared_recs);
            to_add.push(ac);
        }
    }

    drop(reasoner);
    status!("{of}: {} class(es) specific to it, {} of them merged", tx_classes.len(), {
        tx_classes.iter().filter(|c| ec_map.contains_key(*c)).count()
    });

    // Apply the per-class removals and translated re-adds BEFORE the general-
    // class-axiom phase: the phase runs over the live ontology, so a translated
    // equivalence the merge just added is itself re-examined — and one whose
    // sides now translate to the SAME expression collapses to unary and is
    // dropped, which is how the anonymous taxon-bridge equivalences disappear.
    let mut change = Change::default();
    for r in to_remove.drain(..) {
        remove_translated(model, r, &mut change);
    }
    for a in to_add.drain(..) {
        insert_translated(model, a, &mut shared_recs, &mut change);
    }

    // 4. General class axioms referencing a merged class: a SubClassOf with an
    //    anonymous subclass, and an EquivalentClasses or DisjointClasses whose
    //    members are ALL anonymous. The anonymous equivalences are how the
    //    taxon-bridge files relate species expressions, and left untouched they
    //    keep every merged class alive through their nested references.
    if opts.gca_mode != GcaMode::Original {
        for ac in model.ont.iter() {
            let is_gca = match &ac.component {
                Component::SubClassOf(sc) => !matches!(&sc.sub, CE::Class(_)),
                Component::EquivalentClasses(eq) => {
                    !eq.0.iter().any(|e| matches!(e, CE::Class(_)))
                }
                Component::DisjointClasses(dj) => {
                    !dj.0.iter().any(|e| matches!(e, CE::Class(_)))
                }
                _ => false,
            };
            if !is_gca {
                continue;
            }
            if !class_iris(&ac.component).iter().any(|s| ec_map.contains_key(s)) {
                continue; // unaffected
            }
            to_remove.push(ac.clone());
            if opts.gca_mode == GcaMode::Translate {
                if let Some(t) = tr.translate_axiom(&ac.component, "", suffix, None, included) {
                    let ac = AnnotatedComponent { component: t, ann: ac.ann.clone() };
                    tr.record_shared(&ac, &mut shared_recs);
                    to_add.push(ac);
                }
            }
        }
    }

    for r in to_remove {
        remove_translated(model, r, &mut change);
    }
    for a in to_add {
        insert_translated(model, a, &mut shared_recs, &mut change);
    }
    Ok(change.shows())
}

/// How many times over a merge put each axiom in the ontology, less how many
/// times it took it out, as far as a classification reads axioms: annotations
/// say nothing to it, whether they are assertions or an axiom's own.
#[derive(Default)]
struct Change(HashMap<Component<Str>, isize>);

impl Change {
    fn count(&mut self, axiom: Component<Str>, times: isize) {
        if !matches!(axiom, Component::AnnotationAssertion(_)) {
            *self.0.entry(axiom).or_default() += times;
        }
    }

    /// Whether an axiom may have gone that did not come back, or come that was
    /// not there.
    fn shows(&self) -> bool {
        self.0.values().any(|&times| times != 0)
    }
}

/// Remove an axiom the translation replaces, and with it the record of what it
/// shared: whatever comes back for it is built afresh.
fn remove_translated(model: &mut Model, a: AnnotatedComponent<Str>, change: &mut Change) {
    let removed = model.ont.remove(&a);
    model.shared_occurrences.remove(&crate::io::genid::axiom_identity(&a));
    if removed {
        change.count(a.component, -1);
    }
}

/// Insert a translated axiom, recording its substituted occurrences only when
/// the axiom is new: an axiom the ontology already holds keeps the object it
/// had, with whatever that object shared, and the translation's copy is
/// discarded. A new axiom's record is the translation's own, however an
/// earlier pass's axiom of the same structure was recorded: that one was
/// removed, and this one is built afresh.
fn insert_translated(
    model: &mut Model,
    a: AnnotatedComponent<Str>,
    recs: &mut HashMap<u64, Vec<crate::model::SharedNode>>,
    change: &mut Change,
) {
    let id = crate::io::genid::axiom_identity(&a);
    if model.ont.insert(a.clone()) {
        change.count(a.component, 1);
        model.shared_occurrences.remove(&id);
        if let Some(used) = recs.remove(&id) {
            model.shared_occurrences.insert(id, used);
        }
    }
}

/// The class hierarchy a merge starts from, as its redundancy check reads it.
struct Hierarchy<'a> {
    classified: &'a el::Reasoner,
    /// The named classes the ontology asserts each expression a superclass of.
    asserted: &'a FxHashMap<&'a CE<Str>, FxHashSet<&'a str>>,
}

impl Hierarchy<'_> {
    /// Whether `sup` is above `class` and not equivalent to it.
    fn strictly_above(&self, sup: &str, class: &str) -> bool {
        self.classified.superclasses(class).any(|s| s == sup)
            && !self.classified.superclasses(sup).any(|s| s == class)
    }

    /// Whether `class`, or a class above it, is asserted to be a subclass of
    /// `sup`.
    fn asserts(&self, class: &str, sup: &CE<Str>) -> bool {
        let Some(subs) = self.asserted.get(sup) else { return false };
        subs.contains(class) || self.classified.superclasses(class).any(|c| subs.contains(c))
    }
}

struct Translator<'a> {
    b: &'a Build<Str>,
    ec_map: &'a HashMap<String, String>,
    ex_map: &'a HashMap<String, CE<Str>>,
    extended: bool,
    /// The defining expressions substituted into the axiom being translated
    /// (`Model::shared_occurrences` values, with the merged class as the
    /// group): each is the one object its class's equivalence held, carried
    /// into every axiom the translation puts it in.
    used: std::cell::RefCell<Vec<crate::model::SharedNode>>,
}

impl Translator<'_> {
    /// Record which substituted defining expressions `ac` holds, and start the
    /// count afresh for the next axiom.
    fn record_shared(&self, ac: &AnnotatedComponent<Str>, recs: &mut HashMap<u64, Vec<crate::model::SharedNode>>) {
        let used: Vec<crate::model::SharedNode> = self.used.borrow_mut().drain(..).collect();
        if !used.is_empty() {
            recs.entry(crate::io::genid::axiom_identity(ac)).or_insert(used);
        }
    }

    /// Translate one axiom about class `subject`. Returns `None` if it can't be
    /// fully translated (then it is simply dropped). `hierarchy` is what the
    /// translation of a named class's superclass is checked against; a general
    /// class axiom needs none.
    fn translate_axiom(
        &self,
        comp: &Component<Str>,
        subject: &str,
        suffix: &str,
        hierarchy: Option<&Hierarchy>,
        included: &[String],
    ) -> Option<Component<Str>> {
        // The substitutions of a translation that is then dropped belong to no
        // axiom.
        self.used.borrow_mut().clear();
        match comp {
            Component::EquivalentClasses(eqc) => {
                // The translated expressions form a SET. When translating C to
                // its defining expression makes both sides equal, the axiom
                // collapses to a single expression — equivalent to nothing —
                // and nothing is re-asserted.
                let mut xs: Vec<CE<Str>> = Vec::with_capacity(eqc.0.len());
                for x in &eqc.0 {
                    let t = self.translate(x, true)?;
                    if !xs.contains(&t) {
                        xs.push(t);
                    }
                }
                if xs.len() < 2 {
                    return None;
                }
                Some(Component::EquivalentClasses(EquivalentClasses(xs)))
            }
            Component::AnnotationAssertion(aa) => {
                // Annotations on a merged class are dropped (the neutral class
                // keeps its own); for a non-merged tx class, suffix its label.
                if self.ec_map.contains_key(subject) {
                    return None;
                }
                if aa.ann.ap.0.as_ref() == RDFS_LABEL {
                    if let AnnotationValue::Literal(lit) = &aa.ann.av {
                        let new = format!("{} ({suffix})", lit.literal());
                        return Some(Component::AnnotationAssertion(AnnotationAssertion {
                            subject: aa.subject.clone(),
                            ann: Annotation { ann: Default::default(),
                                ap: aa.ann.ap.clone(),
                                av: AnnotationValue::Literal(Literal::Simple { literal: new }),
                            },
                        }));
                    }
                }
                Some(comp.clone())
            }
            Component::SubClassOf(sc) => {
                let tr_sub = self.translate(&sc.sub, true)?;
                let tr_sup = self.translate(&sc.sup, false)?;
                // Avoid circular references.
                if let CE::Class(s) = &tr_sup {
                    if class_iris_ce(&tr_sub).contains(s.0.as_ref()) {
                        return None;
                    }
                }
                let sub_anon = !matches!(&sc.sub, CE::Class(_));
                if sub_anon {
                    return Some(Component::SubClassOf(SubClassOf { sub: tr_sub, sup: tr_sup }));
                }
                // Named subclass that was folded (C → N): elide redundancy.
                let was_translated = !ce_eq(&tr_sub, &sc.sub);
                if was_translated {
                    if let CE::Class(orig) = &sc.sub {
                        if let (Some(n), Some(hierarchy)) = (self.ec_map.get(orig.0.as_ref()), hierarchy) {
                            // N already has a NAMED tr_sup as an inferred STRICT
                            // superclass. An equivalent is not a superclass here:
                            // `S ≡ N` still gets its translated `(N ⊓ tax) ⊑ S`.
                            if let CE::Class(trs) = &tr_sup {
                                let trs = trs.0.as_ref();
                                // owl:Thing is a strict superclass of every
                                // satisfiable class.
                                if trs == "http://www.w3.org/2002/07/owl#Thing"
                                    || hierarchy.strictly_above(trs, n)
                                {
                                    return None;
                                }
                            }
                            // An ancestor or equivalent of N — N ITSELF included —
                            // already asserts ⊑ tr_sup, whatever tr_sup's shape.
                            // Including N is what drops a self-mapped class's own
                            // translations: its original axioms are still asserted
                            // while it is being processed, and `(N ⊓ tax) ⊑ S`
                            // says nothing `N ⊑ S` doesn't.
                            if hierarchy.asserts(n, &tr_sup) {
                                return None;
                            }
                        }
                    }
                    // --include-property filter: keep only axioms over a preserved
                    // property (or with no object property at all).
                    if !included.is_empty() {
                        let props = object_properties_ce(&sc.sup);
                        let ok = props.is_empty() || props.iter().any(|p| included.contains(p));
                        if !ok {
                            return None;
                        }
                    }
                }
                Some(Component::SubClassOf(SubClassOf { sub: tr_sub, sup: tr_sup }))
            }
            // Other axiom types about C (e.g. DisjointClasses) have no translation
            // rule, so they are dropped along with C.
            _ => None,
        }
    }

    /// Translate a class expression. With `must_be_equiv`, a merged named class
    /// maps to its full defining expression `N ⊓ (P some T)`; otherwise to the
    /// neutral class `N`. Non-merged classes map to themselves.
    fn translate(&self, x: &CE<Str>, must_be_equiv: bool) -> Option<CE<Str>> {
        match x {
            CE::Class(c) => {
                let iri = c.0.as_ref();
                if must_be_equiv {
                    Some(match self.ex_map.get(iri) {
                        Some(ex) => {
                            // The expression is one object across every axiom it
                            // reaches, grouped under its class; every anonymous
                            // node inside it is one object too, numbered under
                            // the same group and its own structure.
                            let node = crate::model::SharedNode {
                                sig: crate::io::anon_sig_hash(&crate::io::genid::ce_sig(ex)),
                                group: crate::io::anon_sig_hash(iri),
                                inside: false,
                            };
                            let mut used = self.used.borrow_mut();
                            if !used.contains(&node) {
                                used.push(node);
                            }
                            ex.clone()
                        }
                        None => x.clone(),
                    })
                } else {
                    Some(
                        self.ec_map
                            .get(iri)
                            .map(|n| CE::Class(self.b.class(n.as_str())))
                            .unwrap_or_else(|| x.clone()),
                    )
                }
            }
            CE::ObjectSomeValuesFrom { ope, bce } => {
                let f = self.translate(bce, must_be_equiv)?;
                Some(CE::ObjectSomeValuesFrom { ope: ope.clone(), bce: Box::new(f) })
            }
            CE::ObjectIntersectionOf(v) if self.extended => self.translate_nary(v, must_be_equiv).map(CE::ObjectIntersectionOf),
            CE::ObjectUnionOf(v) if self.extended => self.translate_nary(v, must_be_equiv).map(CE::ObjectUnionOf),
            CE::ObjectComplementOf(b) if self.extended => {
                self.translate(b, must_be_equiv).map(|t| CE::ObjectComplementOf(Box::new(t)))
            }
            CE::ObjectExactCardinality { n, ope, bce } if self.extended => {
                let f = self.translate(bce, must_be_equiv)?;
                Some(CE::ObjectExactCardinality { n: *n, ope: ope.clone(), bce: Box::new(f) })
            }
            CE::ObjectMinCardinality { n, ope, bce } if self.extended => {
                let f = self.translate(bce, must_be_equiv)?;
                Some(CE::ObjectMinCardinality { n: *n, ope: ope.clone(), bce: Box::new(f) })
            }
            CE::ObjectMaxCardinality { n, ope, bce } if self.extended => {
                let f = self.translate(bce, must_be_equiv)?;
                Some(CE::ObjectMaxCardinality { n: *n, ope: ope.clone(), bce: Box::new(f) })
            }
            _ => None,
        }
    }

    fn translate_nary(&self, v: &[CE<Str>], must_be_equiv: bool) -> Option<Vec<CE<Str>>> {
        // Operands live in a SET: a translation that makes two operands equal
        // COLLAPSES the expression, and a collapsed expression is no longer the
        // one asserted — so the translation fails and the whole axiom is
        // dropped, exactly as when an operand cannot be translated at all.
        let mut out: Vec<CE<Str>> = Vec::with_capacity(v.len());
        for o in v {
            let t = self.translate(o, must_be_equiv)?;
            if !out.contains(&t) {
                out.push(t);
            }
        }
        let mut distinct_in = 0usize;
        for (i, o) in v.iter().enumerate() {
            if !v[..i].contains(o) {
                distinct_in += 1;
            }
        }
        (out.len() == distinct_in).then_some(out)
    }
}

// --- small helpers ------------------------------------------------------------

fn ce_eq(a: &CE<Str>, b: &CE<Str>) -> bool {
    a == b
}

fn class_iris(comp: &Component<Str>) -> HashSet<String> {
    use horned_owl::visitor::immutable::{Visit, Walk};
    #[derive(Default)]
    struct E(HashSet<String>);
    impl Visit<Str> for E {
        fn visit_class(&mut self, c: &Class<Str>) {
            self.0.insert(c.0.as_ref().to_string());
        }
    }
    let mut w = Walk::new(E::default());
    w.component(comp);
    w.into_visit().0
}

fn class_iris_ce(ce: &CE<Str>) -> HashSet<String> {
    class_iris(&Component::SubClassOf(SubClassOf { sub: ce.clone(), sup: ce.clone() }))
}

fn class_iris_ce_list(list: &[CE<Str>]) -> HashSet<String> {
    let mut out = HashSet::new();
    for ce in list {
        out.extend(class_iris_ce(ce));
    }
    out
}

fn object_properties_ce(ce: &CE<Str>) -> HashSet<String> {
    use horned_owl::visitor::immutable::{Visit, Walk};
    #[derive(Default)]
    struct E(HashSet<String>);
    impl Visit<Str> for E {
        fn visit_object_property(&mut self, p: &horned_owl::model::ObjectProperty<Str>) {
            self.0.insert(p.0.as_ref().to_string());
        }
    }
    let mut w = Walk::new(E::default());
    w.class_expression(ce);
    w.into_visit().0
}

fn mentions_property(list: &[CE<Str>], prop: &str) -> bool {
    list.iter().any(|ce| object_properties_ce(ce).contains(prop))
}
