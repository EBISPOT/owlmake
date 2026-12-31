//! The order the ontologies that were opened together are gone through in.
//!
//! An ontology and those it imports are held in a table by their identities. Opening
//! one puts it in under a name of its own (`Anonymous-N`) until its document has said
//! what it is, and a document may name its imports before it says that. Two of one
//! slot of the table stand in the order they were put there, but each time the table
//! grows it takes the slots apart and turns part of each around ([`Table::grow`]). So
//! which of two comes first goes by when each was opened, and by how many were open
//! then.

use std::collections::HashMap;

use crate::cmd::diff::ids_read;
use crate::io::Format;
use crate::model::BannerDoc;
use crate::owlapi_hash::{copy_capacity, named_ontology_hash, ontology_id_hash};

/// A table that keeps what it is given by hash code: 32 slots, and twice as many each
/// time it comes to be three quarters full.
struct Table {
    slots: Vec<Vec<(u32, usize)>>,
    held: usize,
}

impl Table {
    fn new() -> Table {
        Table { slots: vec![Vec::new(); 32], held: 0 }
    }

    fn slot(&mut self, hash: i32) -> (u32, &mut Vec<(u32, usize)>) {
        let hash = spread(hash);
        let slot = hash as usize & (self.slots.len() - 1);
        (hash, &mut self.slots[slot])
    }

    fn put(&mut self, hash: i32, what: usize) {
        let (hash, slot) = self.slot(hash);
        slot.push((hash, what));
        self.held += 1;
        while self.held >= self.slots.len() / 4 * 3 {
            self.grow();
        }
    }

    fn take(&mut self, hash: i32, what: usize) {
        let (_, slot) = self.slot(hash);
        slot.retain(|(_, there)| *there != what);
        self.held -= 1;
    }

    /// Double the slots. What a slot holds goes to one of two. The members at its end
    /// that go to one and the same keep their order there, and each of the others is
    /// put ahead of what its new slot has by then.
    fn grow(&mut self) {
        let size = self.slots.len();
        let up = |(hash, _): &(u32, usize)| *hash as usize & size != 0;
        let mut above = Vec::with_capacity(size);
        for slot in &mut self.slots {
            let last = slot.last().is_some_and(up);
            let kept = slot.iter().rposition(|there| up(there) != last).map_or(0, |at| at + 1);
            let (mut low, mut high) = (Vec::new(), Vec::new());
            for &there in slot[..kept].iter().rev() {
                if up(&there) { high.push(there) } else { low.push(there) }
            }
            if last { &mut high } else { &mut low }.extend_from_slice(&slot[kept..]);
            *slot = low;
            above.push(high);
        }
        self.slots.append(&mut above);
    }

    fn members(&self) -> impl Iterator<Item = &(u32, usize)> {
        self.slots.iter().flatten()
    }
}

fn spread(hash: i32) -> u32 {
    let hash = hash as u32;
    hash ^ (hash >> 16)
}

/// The opening of `docs`, one after another as each names the next.
struct Opening<'d> {
    docs: &'d [&'d BannerDoc],
    /// The document each import IRI names.
    named: &'d HashMap<&'d str, usize>,
    table: Table,
    /// The hash each is in the table under; none for one that is not opened yet.
    under: Vec<Option<i32>>,
    /// How many names of the form `Anonymous-N` have been given.
    unnamed: u32,
}

impl Opening<'_> {
    fn unnamed(&mut self) -> i32 {
        let name = format!("Anonymous-{}", self.unnamed);
        self.unnamed += 1;
        named_ontology_hash(&name)
    }

    fn put(&mut self, doc: usize, hash: i32) {
        if let Some(before) = self.under[doc].replace(hash) {
            self.table.take(before, doc);
        }
        self.table.put(hash, doc);
    }

    /// Open `doc`, and what it imports that is not open yet.
    fn open(&mut self, doc: usize) {
        if self.under[doc].is_some() {
            return;
        }
        let BannerDoc { iri, version, syntax, imports, .. } = self.docs[doc];
        // One name goes to the reading as such, and the next to the ontology.
        self.unnamed += 1;
        let name = self.unnamed();
        self.put(doc, name);
        self.unnamed += ids_read(*syntax, false);
        let stated = match iri {
            Some(_) => Some(ontology_id_hash(iri.as_deref(), version.as_deref())),
            None => (ids_read(*syntax, true) > ids_read(*syntax, false)).then(|| self.unnamed()),
        };
        let stated_first = matches!(syntax, Some(Format::Functional | Format::OwlXml | Format::Obo));
        if let Some(identity) = stated.filter(|_| stated_first) {
            self.put(doc, identity);
        }
        for import in imports.iter().filter_map(|iri| self.named.get(iri.as_str()).copied()) {
            self.open(import);
        }
        if let Some(identity) = stated.filter(|_| !stated_first) {
            self.put(doc, identity);
        }
    }
}

/// The order `docs` are gone through in, as indices. The first of them was opened, and
/// with it what it imports, `named` giving the document of each import IRI; it has the
/// identity of `now` since.
pub(crate) fn order(docs: &[&BannerDoc], named: &HashMap<&str, usize>, now: &BannerDoc) -> Vec<usize> {
    let mut opening = Opening { docs, named, table: Table::new(), under: vec![None; docs.len()], unnamed: 1 };
    for doc in 0..docs.len() {
        opening.open(doc);
    }
    if (&docs[0].iri, &docs[0].version) != (&now.iri, &now.version) {
        opening.put(0, ontology_id_hash(now.iri.as_deref(), now.version.as_deref()));
    }
    // They are gone through as a copy of the table holds them.
    let slots = copy_capacity(docs.len());
    let mut order: Vec<(u32, usize)> = opening.table.members().copied().collect();
    order.sort_by_key(|(hash, _)| *hash as usize & (slots - 1));
    order.into_iter().map(|(_, doc)| doc).collect()
}
