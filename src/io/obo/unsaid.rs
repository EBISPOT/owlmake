//! What the clauses of an OBO document cannot say and its `owl-axioms:` line says.
//!
//! A statement of an ontology is in a clause that reads back as it, or in `owl-axioms:`,
//! where no clause does.

use horned_owl::model::AnnotatedComponent;

use super::*;

type Axiom = AnnotatedComponent<RcStr>;
/// What of an ontology its document's clauses do not say.
#[derive(Default)]
pub(super) struct Unsaid<'a> {
    /// The axioms no clause is written of.
    no_clause: HashSet<*const Axiom>,
    /// The axioms `owl-axioms:` states, besides those [`collect_untranslatable`] finds.
    stated: Vec<&'a Axiom>,
}

impl<'a> Unsaid<'a> {
    pub(super) fn of(ctx: &Ctx, model: &'a Model) -> Unsaid<'a> {
        let mut unsaid = Unsaid::default();
        unsaid.unnamed(ctx, model);
        unsaid
    }

    /// Whether a clause is written of `axiom`.
    pub(super) fn has_clause(&self, axiom: &Axiom) -> bool {
        !self.no_clause.contains(&std::ptr::from_ref(axiom))
    }

    /// The axioms of `owl-axioms:`, with those of `untranslatable`.
    pub(super) fn with(&'a self, mut untranslatable: Vec<&'a Axiom>) -> Vec<&'a Axiom> {
        untranslatable.extend(&self.stated);
        untranslatable
    }

    fn only_in_axioms(&mut self, axiom: &'a Axiom) {
        self.no_clause.insert(axiom);
        self.stated.push(axiom);
    }

    /// The statements about an address that no id is read as, such as `mailto:a@b.org`, which
    /// is read as an id with the prefix `mailto`.
    fn unnamed(&mut self, ctx: &Ctx, model: &'a Model) {
        if !ctx.reads_back {
            return;
        }
        let mut named: HashMap<String, bool> = HashMap::new();
        for axiom in model.ont.iter() {
            if matches!(axiom.component, Component::OntologyID(_) | Component::Import(_)) || !self.has_clause(axiom) {
                continue;
            }
            let mut iris = crate::sig::all_iris(&axiom.component);
            iris.extend(axiom.ann.iter().map(|a| a.ap.0.to_string()));
            let mut is_named = |iri: String| match iri.split_once("://") {
                // The common ones are read as they stand.
                Some(("http" | "https", _)) => true,
                _ => *named.entry(iri).or_insert_with_key(|iri| reads_as(&ctx.id(iri), iri)),
            };
            if !iris.into_iter().all(&mut is_named) {
                self.only_in_axioms(axiom);
            }
        }
    }
}
