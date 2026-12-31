//! The iteration order of a persistent hash-trie set.
//!
//! A set built as a hash trie has no insertion order to remember: what it yields
//! is decided by its elements' hashes alone. At each level the entries stored
//! inline come first, in ascending slot order, then the sub-nodes in ascending
//! slot order, recursively; a slot is five bits of an element's scrambled hash,
//! taken from the least significant end.
//!
//! Two things are ordered this way and must reproduce it exactly: the subsumer
//! set the EL reasoner folds over, which decides which member of an equivalence
//! clique becomes a class's direct superclass, and the term list a DOSDP pattern
//! writes, which is a set of IRI strings.

/// The trie's scrambling of a hash: only the low bits pick a slot, so the high
/// ones are folded down into them.
pub fn improve(hcode: i32) -> u32 {
    let mut h = hcode;
    h = h.wrapping_add(!(h << 9));
    h ^= ((h as u32) >> 14) as i32;
    h = h.wrapping_add(h << 4);
    h ^= ((h as u32) >> 10) as i32;
    h as u32
}

/// The most members a persistent set has while it keeps them in the order they were
/// added; one with more is a hash trie.
pub const SMALL_SET: usize = 4;

/// A persistent set, in the order it is iterated in: that its members were added in up
/// to [`SMALL_SET`] of them, and a trie's ([`order`]) beyond. One made of the members of
/// a trie is a trie, however few they are.
pub struct PersistentSet<T> {
    members: Vec<T>,
    trie: bool,
}

impl<T: Copy + Ord + std::hash::Hash> PersistentSet<T> {
    /// The set the elements of `items`, `(element, hash)` pairs, are added to in turn;
    /// `of_a_trie` where they are taken out of one.
    pub fn of(of_a_trie: bool, items: impl IntoIterator<Item = (T, i32)>) -> Self {
        let mut seen = std::collections::HashSet::new();
        let distinct: Vec<(T, i32)> = items.into_iter().filter(|(item, _)| seen.insert(*item)).collect();
        let trie = of_a_trie || distinct.len() > SMALL_SET;
        let members = if trie { order(&distinct) } else { distinct.into_iter().map(|(item, _)| item).collect() };
        PersistentSet { members, trie }
    }

    pub fn members(&self) -> &[T] {
        &self.members
    }

    pub fn into_members(self) -> Vec<T> {
        self.members
    }

    pub fn is_trie(&self) -> bool {
        self.trie
    }
}

/// The order the distinct elements of `items`, `(element, hash)` pairs, have in a hash
/// table they are added to in turn: by bucket, which is the low bits of the element's
/// spread hash (`h ^ h >>> 16`), and within a bucket by that spread hash, elements with
/// equal hashes in the order added. The table has 16 buckets and doubles whenever an
/// addition would fill three quarters of it.
pub fn table_order<T>(items: Vec<(T, i32)>) -> Vec<T> {
    let mut buckets = 16usize;
    while items.len() >= buckets * 3 / 4 {
        buckets *= 2;
    }
    let mut keyed: Vec<(usize, i32, T)> = items
        .into_iter()
        .map(|(item, h)| {
            let spread = h ^ ((h as u32) >> 16) as i32;
            ((spread as u32 as usize) & (buckets - 1), spread, item)
        })
        .collect();
    keyed.sort_by_key(|(bucket, spread, _)| (*bucket, *spread));
    keyed.into_iter().map(|(_, _, item)| item).collect()
}

/// The order a set of `(element, hash)` pairs is iterated in. The hashes are the
/// elements' own — this scrambles them.
pub fn order<T: Clone + Ord>(items: &[(T, i32)]) -> Vec<T> {
    let scrambled: Vec<(T, u32)> =
        items.iter().map(|(v, h)| (v.clone(), improve(*h))).collect();
    let mut out = Vec::with_capacity(items.len());
    walk(&scrambled, 0, &mut out);
    out
}

fn walk<T: Clone + Ord>(group: &[(T, u32)], shift: u32, out: &mut Vec<T>) {
    if group.len() == 1 {
        out.push(group[0].0.clone());
        return;
    }
    // Past the 32 bits a hash has, equal-hash elements share a collision node,
    // which keeps them in the order they were added. A caller that keys each
    // element by the position it was added at gets that order; any other gets
    // the elements' own order.
    if shift >= 32 {
        let mut rest: Vec<T> = group.iter().map(|(v, _)| v.clone()).collect();
        rest.sort();
        out.extend(rest);
        return;
    }
    let mut slots: Vec<Vec<(T, u32)>> = vec![Vec::new(); 32];
    for it in group {
        slots[((it.1 >> shift) & 31) as usize].push(it.clone());
    }
    for slot in slots.iter() {
        if slot.len() == 1 {
            out.push(slot[0].0.clone());
        }
    }
    for slot in slots.iter() {
        if slot.len() > 1 {
            walk(slot, shift + 5, out);
        }
    }
}
