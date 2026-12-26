//! `merge-equivalent-sets` — collapse cliques of equivalent named classes into a
//! single representative, so an ontology that asserts equivalences across sources
//! releases one class per concept instead of a mutually-equivalent set.
//!
//! Cliques are *inferred*: the ontology is classified with the EL reasoner and
//! two classes belong to one clique when each is entailed to subsume the other.
//! This is broader than the asserted `EquivalentClasses` links (mutual
//! subsumption can arise through complex axioms) and narrower where an asserted
//! equivalence has an anonymous side that entails only one direction. For each
//! clique a *leader* is chosen by IRI-prefix priority (`-s PREFIX=SCORE`); all
//! other members are rewritten to the leader, and the leader gains an
//! `oboInOwl:hasDbXref` naming each merged member's OBO id. With `-l` the leader
//! has the labels of one member alone, all of them: the member with a label whose
//! prefix has the highest priority. `-d` does the same for definitions; without
//! the option every member's are kept. Nothing here is ontology-specific — the
//! priorities are supplied as arguments.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use anyhow::Result;
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotationSubject, AnnotationValue, ClassExpression as CE, Component, Literal, MutableOntology,
};
use horned_owl::ontology::set::SetOntology;

use crate::model::Model;

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const IAO_DEF: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const XREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(short, long)]
    pub format: Option<String>,
    /// Leader-selection priority `PREFIX=SCORE` (repeatable). Highest wins.
    #[arg(short = 's', long = "set-prefix")]
    pub set_prefix: Vec<String>,
    /// Label-source priority `PREFIX=SCORE` (repeatable).
    #[arg(short = 'l', long = "label-prefix")]
    pub label_prefix: Vec<String>,
    /// Definition-source priority `PREFIX=SCORE` (repeatable).
    #[arg(short = 'd', long = "definition-prefix")]
    pub definition_prefix: Vec<String>,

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
    let mut merged =
        merge_equivalent_sets(model, &Merge::of(&args.set_prefix, &args.label_prefix, &args.definition_prefix))?;
    crate::cmd::maybe_save(&mut merged, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(merged))
}

/// The score of each IRI prefix that has one.
pub type Priorities = HashMap<String, f64>;

/// How equivalent classes are merged.
#[derive(Default)]
pub struct Merge {
    /// The priorities a set's leader is chosen by.
    pub leaders: Priorities,
    /// The properties one member's annotations with are kept, and the priorities
    /// that member is chosen by.
    pub sources: Vec<(&'static str, Priorities)>,
    /// The prefixes a merge of two classes that both have one is refused for.
    pub apart: Vec<String>,
    /// Whether a member loses its cross-references to an annotated class.
    pub drop_xrefs: bool,
}

impl Merge {
    /// The merge `PREFIX=SCORE` arguments ask for: the priorities of the leader,
    /// of the labels and of the definitions.
    pub fn of(set: &[String], label: &[String], definition: &[String]) -> Merge {
        Merge {
            leaders: parse_prio(set),
            sources: vec![(RDFS_LABEL, parse_prio(label)), (IAO_DEF, parse_prio(definition))],
            ..Merge::default()
        }
    }
}

/// Parse `PREFIX=SCORE` priority arguments into a map.
fn parse_prio(args: &[String]) -> Priorities {
    args.iter()
        .filter_map(|s| s.split_once('='))
        .filter_map(|(p, v)| v.trim().parse::<i64>().ok().map(|n| (p.trim().to_string(), n as f64)))
        .collect()
}

/// Merge the sets of equivalent named classes. Pure core.
pub fn merge_equivalent_sets(model: Model, merge: &Merge) -> Result<Model> {
    // 1. Classify and take the inferred equivalence cliques. An unsatisfiable
    //    class means the merge would conflate everything below it — refuse.
    let _unions = crate::reason::el::eliminate_unions(false);
    let (equiv_pairs, unsat) = {
        let r = crate::reason::el::Reasoner::classify(&model);
        (r.equivalent_class_pairs(), r.unsatisfiable())
    };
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
    // 2. Group members by component, each clique in NODE order — the member
    //    iteration order of the reasoner node the election walks (see
    //    `owlapi_hash::class_node_order`). The leader election is
    //    order-sensitive on ties, so this order is part of the contract.
    let mut cliques: HashMap<String, Vec<String>> = HashMap::new();
    for m in uf.members() {
        cliques.entry(uf.find(&m)).or_default().push(m);
    }
    for members in cliques.values_mut() {
        members.sort();
        let order = crate::owlapi_hash::class_node_order(members);
        let reordered: Vec<String> = order.into_iter().map(|i| members[i].clone()).collect();
        *members = reordered;
    }

    // 3. For each non-trivial clique, choose a leader, and the member each
    //    property with priorities is taken from.
    let sourced: Vec<(&str, &Priorities, HashSet<String>)> = merge
        .sources
        .iter()
        .filter(|(_, prio)| !prio.is_empty())
        .map(|(property, prio)| (*property, prio, annotated_with(&model, property)))
        .collect();
    let mut rename: HashMap<String, String> = HashMap::new();
    // The members that lose their annotations with a property, by property.
    let mut stripped: HashMap<&str, HashSet<String>> = HashMap::new();
    let mut leaders: Vec<String> = Vec::new();
    // The merges of two classes with a prefix that keeps them apart.
    let mut refused: std::collections::BTreeSet<String> = Default::default();
    for members in cliques.values() {
        if members.len() < 2 {
            continue;
        }
        let leader = pick(members, &merge.leaders);
        leaders.push(leader.clone());
        for m in members {
            if *m != leader {
                rename.insert(m.clone(), leader.clone());
                if merge.apart.iter().any(|p| has_prefix(m, p) && has_prefix(&leader, p)) {
                    refused.insert(format!("{m} into {leader}"));
                }
            }
        }
        for (property, prio, annotated) in &sourced {
            let having: Vec<String> = members.iter().filter(|m| annotated.contains(*m)).cloned().collect();
            if having.is_empty() {
                continue;
            }
            let source = pick(&having, prio);
            stripped.entry(property).or_default().extend(having.into_iter().filter(|m| *m != source));
        }
    }

    if !refused.is_empty() {
        anyhow::bail!(
            "merge-equivalent-sets: classes that must stay apart would be merged: {}",
            refused.into_iter().collect::<Vec<_>>().join(", ")
        );
    }

    status!(
        "merge-equivalent-sets: merged {} class(es) into {} leader(s)",
        rename.len(),
        leaders.len()
    );

    // 4. Rewrite all members → their leader, in every axiom that names one as an
    //    entity or is an assertion about one. An assertion about anything else
    //    whose VALUE is a merged class is neither, and keeps pointing at the old
    //    IRI.
    let mut model = model;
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
    if merge.drop_xrefs {
        drop_axiomatized_xrefs(&mut model, &rename);
    }

    let mut value_holders: Vec<horned_owl::model::AnnotatedComponent<horned_owl::model::RcStr>> =
        Vec::new();
    for ac in model.ont.iter() {
        if let Component::AnnotationAssertion(aa) = &ac.component {
            let merged = |iri: &str| rename.contains_key(iri);
            let about_one = matches!(&aa.subject, AnnotationSubject::IRI(s) if merged(s.as_ref()));
            if matches!(&aa.ann.av, AnnotationValue::IRI(v) if merged(v.as_ref())) && !about_one {
                value_holders.push(ac.clone());
            }
        }
    }
    for ac in &value_holders {
        model.ont.remove(ac);
    }
    let mut renamed = crate::cmd::rename::rename_model(model, &rename)?;
    for ac in value_holders {
        renamed.ont.insert(ac);
    }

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
    // The merge rewrites axioms, but the document keeps its prefixes, and the
    // untouched majority its blank-node identity: what a source records of either
    // travels with the model.
    let mut out = Model::from_parts(ont, crate::model::clone_prefixes(&renamed.prefixes));
    out.carry_meta_from(&renamed);
    // The sets are merged over the ontology and what its imports lent it, and
    // the result holds both.
    if out.closure_lent {
        out.detach_import_closure();
    }
    Ok(out)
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
fn pick(members: &[String], prio: &Priorities) -> String {
    let mut leader = &members[0];
    let mut best: Option<f64> = None;
    for m in members {
        let s = score(m, prio);
        let wins = match (s, best) {
            (_, None) => true,
            (Some(s), Some(b)) => s > b,
            (None, Some(_)) => false,
        };
        if wins {
            leader = m;
            best = s;
        }
    }
    leader.clone()
}

/// The priority score of the first configured prefix (in sorted order — at most
/// one can match an OBO IRI) the IRI has.
fn score(iri: &str, prio: &Priorities) -> Option<f64> {
    let mut keys: Vec<&String> = prio.keys().collect();
    keys.sort();
    keys.into_iter().find(|p| has_prefix(iri, p)).map(|p| prio[p])
}

/// Whether `iri` has the prefix `prefix`. A `http…` prefix matches from the
/// start; a bare prefix matches after a `/` or `#`, so `CL` covers
/// `…/CL_0000814` wherever the class lives.
fn has_prefix(iri: &str, prefix: &str) -> bool {
    if prefix.starts_with("http") {
        iri.starts_with(prefix)
    } else {
        iri.contains(&format!("/{prefix}")) || iri.contains(&format!("#{prefix}"))
    }
}

/// Take from every class `rename` merges, and from every leader, the
/// cross-references that name a class `model` annotates.
fn drop_axiomatized_xrefs(model: &mut Model, rename: &HashMap<String, String>) {
    let merged: HashSet<&String> = rename.iter().flat_map(|(member, leader)| [member, leader]).collect();
    let classes: HashSet<String> = model
        .ont
        .iter()
        .flat_map(|ac| crate::sig::typed_signature(&ac.component))
        .filter(|(kind, _)| *kind == crate::sig::kind::CLASS)
        .map(|(_, iri)| iri)
        .collect();
    let annotated: HashSet<String> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) => match &aa.subject {
                AnnotationSubject::IRI(s) if classes.contains(s.as_ref()) => Some(s.to_string()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let ids: HashSet<String> = annotated.iter().map(|iri| obo_id(iri)).collect();
    let gone: Vec<_> = model
        .ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) if aa.ann.ap.0.as_ref() == XREF => {
                let of_merged = matches!(&aa.subject, AnnotationSubject::IRI(s) if merged.contains(&s.to_string()));
                let names_one = match &aa.ann.av {
                    AnnotationValue::IRI(v) => annotated.contains(v.as_ref()),
                    AnnotationValue::Literal(l) => ids.contains(l.literal().as_str()),
                    AnnotationValue::AnonymousIndividual(_) => false,
                };
                of_merged && names_one
            }
            _ => false,
        })
        .cloned()
        .collect();
    for ac in &gone {
        model.ont.remove(ac);
    }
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
