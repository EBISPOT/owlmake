//! `merge-equivalent-sets` — collapse cliques of equivalent named classes into a
//! single representative, so an ontology that asserts equivalences across sources
//! releases one class per concept instead of a mutually-equivalent set.
//!
//! Cliques are *inferred*: the ontology is classified, with what it imports, and
//! two classes belong to one clique when each is entailed to subsume the other.
//! This is broader than the asserted `EquivalentClasses` links (mutual
//! subsumption can arise through complex axioms) and narrower where an asserted
//! equivalence has an anonymous side that entails only one direction. For each
//! clique with a class the ontology itself names, a *leader* is chosen by
//! IRI-prefix priority (`-s PREFIX=SCORE`); all other members are rewritten to the
//! leader, and the leader gains an `oboInOwl:hasDbXref` naming each merged
//! member's OBO id. With `-l` the leader has the labels of one member alone, all
//! of them: the member with a label whose prefix has the highest priority. `-d`
//! does the same for definitions and `-c` for comments; without the option every
//! member's are kept. Nothing here is ontology-specific — the priorities are
//! supplied as arguments.
//!
//! The ontology's own axioms are what the merge rewrites and what is written; it
//! goes on importing what it imported. The next command of a chain finds the
//! merged classes renamed in the imports too.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{anyhow, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotationSubject, AnnotationValue, ClassExpression as CE, Component, Literal, MutableOntology,
};
use horned_owl::ontology::set::SetOntology;

use crate::cmd::reason::ReasonerKind;
use crate::model::Model;

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const RDFS_COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";
const IAO_DEF: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(short, long)]
    pub format: Option<String>,
    /// Priority of the classes whose IRI has a prefix to be the one a set is
    /// merged into: `PREFIX=SCORE`, the highest first, or `PREFIX` alone, each
    /// before the next. Repeatable.
    #[arg(short = 's', long)]
    pub iri_priority: Vec<String>,
    /// Priority of the classes the labels are taken from, as `--iri-priority`.
    #[arg(short = 'l', long)]
    pub label_priority: Vec<String>,
    /// Priority of the classes the comments are taken from, as `--iri-priority`.
    #[arg(short = 'c', long)]
    pub comment_priority: Vec<String>,
    /// Priority of the classes the definitions are taken from, as
    /// `--iri-priority`.
    #[arg(short = 'd', long)]
    pub definition_priority: Vec<String>,
    /// Refuse to merge two classes whose IRIs both have this prefix. Repeatable.
    #[arg(short = 'p', long)]
    pub preserve: Vec<String>,
    /// Reasoner that finds the equivalent classes, as in `reason`.
    #[arg(short = 'r', long, default_value = "elk")]
    pub reasoner: String,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> anyhow::Result<Option<crate::model::Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let options = Options {
        iri: Scores::read(&args.iri_priority)?,
        label: Scores::read(&args.label_priority)?,
        comment: Scores::read(&args.comment_priority)?,
        definition: Scores::read(&args.definition_priority)?,
        preserve: args.preserve.clone(),
        reasoner: ReasonerKind::parse_without_emr(&args.reasoner)?,
    };
    let mut merged = merge_equivalent_sets(model, &options)?;
    crate::cmd::maybe_save(&mut merged, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(merged))
}

/// How equivalent classes are merged.
pub struct Options {
    /// Which member a clique is merged into.
    pub iri: Scores,
    /// Which member the labels, the comments and the definitions are taken from.
    pub label: Scores,
    pub comment: Scores,
    pub definition: Scores,
    /// Prefixes no two classes of which are merged.
    pub preserve: Vec<String>,
    pub reasoner: ReasonerKind,
}

/// The scores of IRI prefixes. An IRI that has several of the prefixes has the
/// score of the first, in the order of a hash table of them.
#[derive(Default)]
pub struct Scores(Vec<(String, f64)>);

impl Scores {
    /// Read the values of a priority option, each a prefix with a score,
    /// `PREFIX=SCORE`, or without one: the last of them then scores 1, and each
    /// one more than the next.
    pub fn read(given: &[String]) -> Result<Scores> {
        let mut scores: Vec<(String, f64)> = Vec::new();
        for (i, one) in given.iter().enumerate() {
            let (prefix, score) = match one.split_once('=') {
                Some((prefix, score)) => {
                    let read = crate::java_number::parse_double(score);
                    (prefix, read.ok_or_else(|| anyhow!("Invalid score value for prefix {prefix}: {score}"))?)
                }
                None => (one.as_str(), (given.len() - i) as f64),
            };
            match scores.iter_mut().find(|(p, _)| p == prefix) {
                Some(stated) => stated.1 = score,
                None => scores.push((prefix.to_string(), score)),
            }
        }
        let hashes: Vec<i32> = scores.iter().map(|(p, _)| crate::owlapi_hash::java_string_hash(p)).collect();
        Ok(Scores(crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|i| scores[i].clone()).collect()))
    }

    fn of(&self, iri: &str) -> Option<f64> {
        self.0.iter().find(|(prefix, _)| has_prefix(iri, prefix)).map(|(_, score)| *score)
    }
}

/// Whether an IRI has a prefix: `http…` at its start, any other after a `/` or a
/// `#`, so `CL` covers `…/CL_0000814` wherever the class lives.
fn has_prefix(iri: &str, prefix: &str) -> bool {
    if prefix.starts_with("http") {
        return iri.starts_with(prefix);
    }
    iri.contains(&format!("/{prefix}")) || iri.contains(&format!("#{prefix}"))
}

/// Merge cliques of equivalent named classes.
pub fn merge_equivalent_sets(mut model: Model, options: &Options) -> Result<Model> {
    // 1. Classify and take the inferred equivalence cliques. An unsatisfiable
    //    class means the merge would conflate everything below it — refuse.
    let (equiv_pairs, unsat) = crate::cmd::reason::equivalences(&model, options.reasoner)?;
    if !unsat.is_empty() {
        anyhow::bail!(
            "merge-equivalent-sets: ontology contains {} unsatisfiable class(es), e.g. {}",
            unsat.len(),
            unsat.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        );
    }
    let mut uf = UnionFind::default();
    for (a, b) in &equiv_pairs {
        uf.union(a, b);
    }
    // What follows is about the ontology's own axioms.
    crate::cmd::set_imports_apart(&mut model);
    let named: HashSet<String> = crate::cmd::select::signature_entities(&model).classes;
    // 2. Group members by component, each clique in NODE order — the member
    //    iteration order of the reasoner node the election walks (see
    //    `owlapi_hash::class_node_order`). The leader election is
    //    order-sensitive on ties, so this order is part of the contract.
    let mut cliques: HashMap<String, Vec<String>> = HashMap::new();
    for m in uf.members() {
        cliques.entry(uf.find(&m)).or_default().push(m);
    }
    cliques.retain(|_, members| members.iter().any(|m| named.contains(m)));
    if options.reasoner == ReasonerKind::Whelk {
        leave_one_out(&mut cliques, &named);
    }
    for members in cliques.values_mut() {
        members.sort();
        let order = crate::owlapi_hash::class_node_order(members);
        let reordered: Vec<String> = order.into_iter().map(|i| members[i].clone()).collect();
        *members = reordered;
    }

    // 3. For each non-trivial clique, choose a leader, and the member each
    //    property with priorities is taken from.
    let sourced: Vec<(&str, &Scores, HashSet<String>)> =
        [(RDFS_LABEL, &options.label), (RDFS_COMMENT, &options.comment), (IAO_DEF, &options.definition)]
            .into_iter()
            .filter(|(_, scores)| !scores.0.is_empty())
            .map(|(property, scores)| (property, scores, annotated_with(&model, property)))
            .collect();
    let mut rename: HashMap<String, String> = HashMap::new();
    // The members that lose their annotations with a property, by property.
    let mut stripped: HashMap<&str, HashSet<String>> = HashMap::new();
    let mut leaders: Vec<String> = Vec::new();
    let mut preserved: Vec<String> = Vec::new();
    for members in cliques.values() {
        if members.len() < 2 {
            continue;
        }
        let leader = pick(members, &options.iri);
        leaders.push(leader.clone());
        for m in members {
            if *m != leader {
                rename.insert(m.clone(), leader.clone());
                if options.preserve.iter().any(|p| has_prefix(m, p) && has_prefix(&leader, p)) {
                    preserved.push(m.clone());
                }
            }
        }
        for (property, scores, annotated) in &sourced {
            let having: Vec<String> = members.iter().filter(|m| annotated.contains(*m)).cloned().collect();
            if having.is_empty() {
                continue;
            }
            let source = pick(&having, scores);
            stripped.entry(property).or_default().extend(having.into_iter().filter(|m| *m != source));
        }
    }

    if !preserved.is_empty() {
        preserved.sort();
        let hashes: Vec<i32> = preserved.iter().map(|c| crate::owlapi_hash::class_hash(c)).collect();
        let listed: Vec<&str> =
            crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|i| preserved[i].as_str()).collect();
        anyhow::bail!("Some preserved classes would be merged: {}", listed.join(" "));
    }

    status!(
        "merge-equivalent-sets: merged {} class(es) into {} leader(s)",
        rename.len(),
        leaders.len()
    );

    // 4. Rewrite all members → their leader.
    let gone: Vec<_> = model
        .ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) => match &aa.subject {
                AnnotationSubject::IRI(s) => {
                    stripped.get(aa.ann.ap.0.as_ref()).is_some_and(|members| members.contains(s.as_ref()))
                }
                _ => false,
            },
            _ => false,
        })
        .cloned()
        .collect();
    for ac in &gone {
        model.ont.remove(ac);
    }

    // A document-shared node dies where the merge folds a PARALLEL edge onto
    // it: when a merged member of the node's owner asserts `member ⊑ ∃p.F'`
    // and F' merges into the node's filler, the fold rebuilds that owner's
    // edge and the node stops being one object across its owners — each keeps
    // a per-owner copy. Drop the share evidence for exactly those (owner, key)
    // pairs, so the writer renders them per owner.
    {
        let mut partners: HashMap<&str, Vec<&str>> = HashMap::new();
        for (member, leader) in &rename {
            partners.entry(leader.as_str()).or_default().push(member.as_str());
        }
        let mut edges: HashSet<(String, String, String)> =
            HashSet::new();
        for ac in model.ont.iter() {
            if let Component::SubClassOf(sc) = &ac.component {
                if let (CE::Class(sub), CE::ObjectSomeValuesFrom { ope, bce }) =
                    (&sc.sub, &sc.sup)
                {
                    if let (
                        horned_owl::model::ObjectPropertyExpression::ObjectProperty(p),
                        CE::Class(f),
                    ) = (ope, &**bce)
                    {
                        edges.insert((
                            sub.0.as_ref().to_string(),
                            p.0.as_ref().to_string(),
                            f.0.as_ref().to_string(),
                        ));
                    }
                }
            }
        }
        let mut drop: Vec<(String, String)> = Vec::new();
        for (owner, keys) in &model.owl_shared_owners {
            let Some(ops) = partners.get(owner.as_str()) else { continue };
            for k in keys {
                let Some((prop, filler)) = k.split_once('\u{1}') else { continue };
                let Some(fps) = partners.get(filler) else { continue };
                let collides = ops.iter().any(|op| {
                    fps.iter().any(|fp| {
                        edges.contains(&(op.to_string(), prop.to_string(), fp.to_string()))
                    })
                });
                if collides {
                    drop.push((owner.clone(), k.clone()));
                }
            }
        }
        if !drop.is_empty() {
            status!("merge-equivalent-sets: {} shared node(s) fold per-owner", drop.len());
        }
        for (owner, k) in drop {
            if let Some(keys) = model.owl_shared_owners.get_mut(&owner) {
                keys.remove(&k);
            }
            model.cross_shared.remove(&format!("{owner}\u{1}{k}"));
        }
    }
    let mut renamed = rename_merged(model, &rename)?;
    rename_in_imports(&mut renamed, &rename)?;

    // 5. Drop reflexive axioms produced by the merge.
    let mut ont = SetOntology::new();
    for ac in renamed.ont.iter() {
        match &ac.component {
            // An equivalence whose members collapsed to a single distinct
            // expression (named or anonymous) says nothing — drop it.
            Component::EquivalentClasses(eq) if distinct_count(&eq.0) < 2 => continue,
            // Reflexive subsumptions, over any expression shape.
            Component::SubClassOf(sc) if sc.sub == sc.sup => continue,
            Component::AnnotationAssertion(aa) => {
                // Every `oboInOwl:id` assertion goes — the merge invalidates the
                // OBO ids of collapsed cliques, and the cleanup removes the lot
                // rather than tracking which survived (69,039 axioms of the
                // composite chain's diff were exactly these).
                if aa.ann.ap.0.as_ref() == "http://www.geneontology.org/formats/oboInOwl#id" {
                    continue;
                }
            }
            _ => {}
        }
        ont.insert(ac.clone());
    }
    // Each leader carries a cross-reference naming every class merged into it.
    let b = &renamed.build;
    const XREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";
    // A cross-reference the leader ALREADY carries is not added again: the
    // existing assertion — parsed, so a plain literal — stands, and only a
    // genuinely new id enters as a constructed `xsd:string` one (which is why
    // the two sort into different places in a frame).
    let mut existing_xrefs: HashSet<(String, String)> =
        HashSet::new();
    for ac in renamed.ont.iter() {
        if let Component::AnnotationAssertion(aa) = &ac.component {
            if aa.ann.ap.0.as_ref() == XREF {
                if let (AnnotationSubject::IRI(s), AnnotationValue::Literal(l)) =
                    (&aa.subject, &aa.ann.av)
                {
                    let text = match l {
                        Literal::Simple { literal }
                        | Literal::Language { literal, .. }
                        | Literal::Datatype { literal, .. } => literal.clone(),
                    };
                    existing_xrefs.insert((s.to_string(), text));
                }
            }
        }
    }
    for (member, leader) in &rename {
        if existing_xrefs.contains(&(leader.clone(), obo_id(member))) {
            continue;
        }
        ont.insert(horned_owl::model::AnnotatedComponent {
            component: Component::AnnotationAssertion(ann_assert(
                b,
                leader,
                XREF,
                // A CONSTRUCTED literal is `xsd:string`-typed. It renders
                // identically to a plain one, but sorts after every plain
                // literal of the same property — which is where the merge
                // cross-references land in a frame.
                &Literal::Datatype {
                    literal: obo_id(member),
                    datatype_iri: b.iri(XSD_STRING),
                },
            )),
            ann: Default::default(),
        });
    }
    renamed.ont = ont;
    Ok(renamed)
}

/// Take out of each clique the member it is reached by. Under `whelk` a class's
/// node is the other classes equivalent to it, so a clique is merged but for that
/// one, and a pair is not merged at all. The nodes of `named`, the classes the
/// ontology names, are taken in the order of a hash set of them; one that shares a
/// member with a node before it is passed over.
fn leave_one_out(cliques: &mut HashMap<String, Vec<String>>, named: &HashSet<String>) {
    use crate::owlapi_hash::{class_hash, hashset_order};
    let mut classes: Vec<&String> = named.iter().collect();
    classes.sort();
    let hashes: Vec<i32> = classes.iter().map(|c| class_hash(c)).collect();
    let clique_of: HashMap<&String, &String> =
        cliques.iter().flat_map(|(root, members)| members.iter().map(move |m| (m, root))).collect();
    let mut nodes: Vec<(i32, String, String)> = Vec::new();
    for i in hashset_order(&hashes) {
        let Some(root) = clique_of.get(classes[i]) else { continue };
        let others = cliques[*root].iter().filter(|m| *m != classes[i]);
        if cliques[*root].len() > 2 {
            let hash = others.fold(0i32, |sum, m| sum.wrapping_add(class_hash(m)));
            nodes.push((hash, (*root).clone(), classes[i].clone()));
        }
    }
    let hashes: Vec<i32> = nodes.iter().map(|(hash, ..)| *hash).collect();
    let mut reached: HashMap<&String, &String> = HashMap::new();
    for i in hashset_order(&hashes) {
        reached.entry(&nodes[i].1).or_insert(&nodes[i].2);
    }
    cliques.retain(|root, members| {
        let Some(by) = reached.get(root) else { return false };
        members.retain(|m| m != *by);
        true
    });
}

/// Rewrite the classes `rename` maps in every axiom that names one as an entity or
/// is an assertion about one. An assertion about anything else whose VALUE is a
/// merged class is neither, and keeps pointing at the old IRI.
fn rename_merged(mut model: Model, rename: &HashMap<String, String>) -> Result<Model> {
    let merged = |iri: &str| rename.contains_key(iri);
    let value_holders: Vec<_> = model
        .ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) => {
                matches!(&aa.ann.av, AnnotationValue::IRI(v) if merged(v.as_ref()))
                    && !matches!(&aa.subject, AnnotationSubject::IRI(s) if merged(s.as_ref()))
            }
            _ => false,
        })
        .cloned()
        .collect();
    for ac in &value_holders {
        model.ont.remove(ac);
    }
    let mut renamed = crate::cmd::rename::rename_model(model, rename)?;
    for ac in value_holders {
        renamed.ont.insert(ac);
    }
    Ok(renamed)
}

/// Rename the merged classes in what `model` holds of its imports: their content,
/// for the next command that works on it, and what they say of an entity, which
/// decides how the ontology is written.
fn rename_in_imports(model: &mut Model, rename: &HashMap<String, String>) -> Result<()> {
    if let Some(apart) = &mut model.imports_apart {
        let mut content = SetOntology::new();
        for ac in std::mem::take(&mut apart.components) {
            content.insert(ac);
        }
        let content = rename_merged(Model::from_parts(content, Default::default()), rename)?;
        apart.components = content.ont.iter().cloned().collect();
    }
    let labels_renamed = |doc: &mut crate::model::BannerDoc| {
        if doc.root || !doc.labels.keys().any(|iri| rename.contains_key(iri)) {
            return;
        }
        let mut labels = (*doc.labels).clone();
        let mut members: Vec<&String> = doc.labels.keys().filter(|iri| rename.contains_key(*iri)).collect();
        members.sort();
        for member in members {
            if let Some(label) = labels.remove(member) {
                labels.entry(rename[member].clone()).or_insert(label);
            }
        }
        doc.labels = std::sync::Arc::new(labels);
    };
    model.banner_docs.iter_mut().for_each(labels_renamed);
    if let Some(closure) = &mut model.imports_closure {
        // Each entity stands under its kind and its IRI.
        for entities in [&mut closure.signature, &mut closure.declared] {
            *entities = std::mem::take(entities)
                .into_iter()
                .map(|entity| match entity.split_once('\u{0}') {
                    Some((kind, iri)) if rename.contains_key(iri) => format!("{kind}\u{0}{}", rename[iri]),
                    _ => entity,
                })
                .collect();
        }
        closure.labels.iter_mut().for_each(labels_renamed);
    }
    Ok(())
}

fn ann_assert(
    b: &horned_owl::model::Build<horned_owl::model::RcStr>,
    subj: &str,
    prop: &str,
    value: &Literal<horned_owl::model::RcStr>,
) -> horned_owl::model::AnnotationAssertion<horned_owl::model::RcStr> {
    horned_owl::model::AnnotationAssertion {
        subject: AnnotationSubject::IRI(b.iri(subj)),
        ann: horned_owl::model::Annotation { ann: Default::default(),
            ap: b.annotation_property(prop),
            av: AnnotationValue::Literal(value.clone()),
        },
    }
}

/// Choose the clique leader. Walking members in the order given: while no member
/// has scored yet, each member in turn takes the lead (so an all-unscored clique
/// ends with its last member); once a member scores, only a strictly higher
/// score displaces it. Net effect for a scored clique: the first member, in that
/// order, holding the maximal score.
fn pick(members: &[String], scores: &Scores) -> String {
    let mut leader = &members[0];
    let mut best: Option<f64> = None;
    for m in members {
        let score = scores.of(m);
        let wins = match (score, best) {
            (_, None) => true,
            (Some(score), Some(best)) => score > best,
            (None, Some(_)) => false,
        };
        if wins {
            leader = m;
            best = score;
        }
    }
    leader.clone()
}

/// `http://…/CL_0002438` → `CL:0002438`, the OBO id recorded as the merge xref.
fn obo_id(iri: &str) -> String {
    let frag = iri.rsplit(['/', '#']).next().unwrap_or(iri);
    match frag.split_once('_') {
        Some((p, n)) => format!("{p}:{n}"),
        None => iri.to_string(),
    }
}

/// How many distinct expressions an axiom's member list holds.
fn distinct_count(v: &[CE<horned_owl::model::RcStr>]) -> usize {
    let mut seen: Vec<&CE<horned_owl::model::RcStr>> = Vec::new();
    for c in v {
        if !seen.contains(&c) {
            seen.push(c);
        }
    }
    seen.len()
}

/// The entities `model` annotates with `property`, whatever with.
fn annotated_with(model: &Model, property: &str) -> HashSet<String> {
    model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) if aa.ann.ap.0.as_ref() == property => match &aa.subject {
                AnnotationSubject::IRI(s) => Some(s.to_string()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Minimal union-find over string keys.
#[derive(Default)]
struct UnionFind {
    parent: HashMap<String, String>,
}

impl UnionFind {
    fn find(&mut self, x: &str) -> String {
        let p = self.parent.get(x).cloned().unwrap_or_else(|| x.to_string());
        if p == x {
            return p;
        }
        let root = self.find(&p);
        self.parent.insert(x.to_string(), root.clone());
        root
    }
    fn union(&mut self, a: &str, b: &str) {
        self.parent.entry(a.to_string()).or_insert_with(|| a.to_string());
        self.parent.entry(b.to_string()).or_insert_with(|| b.to_string());
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent.insert(ra, rb);
        }
    }
    fn members(&self) -> Vec<String> {
        self.parent.keys().cloned().collect()
    }
}
