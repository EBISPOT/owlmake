//! The order a hash table gives its keys back in.
//!
//! The table has sixteen slots and doubles when it is more than three quarters full. A
//! key goes to the slot its hash selects, behind the keys that are there, and the table
//! is read slot by slot. A slot that a ninth key comes to is kept as a red-black tree
//! over the hashes, and in a table of fewer than 64 slots the table doubles instead. A
//! tree is read by the links between its keys: a key put into it is linked behind the
//! key it hangs from, and the root is moved to the front.

/// More keys than this in one slot make it a tree.
const LISTED: usize = 8;
/// A tree that a division of its slot leaves with no more than this is a list again.
const LISTED_AGAIN: usize = 6;
/// A table of fewer slots doubles where a slot would become a tree.
const SLOTS_FOR_TREES: usize = 64;

/// What a table gives back.
pub struct ReadBack {
    /// The order of the keys: their places among those put in.
    pub order: Vec<usize>,
    /// The slots the table has then.
    pub slots: usize,
}

/// The order the keys with these hashes are given back in, which are put into the table
/// one after another: their places in `hashes`. Keys of one tree whose hashes are equal
/// have no order of their own, and here the later is before the earlier.
pub fn read_back(hashes: &[i32]) -> Vec<usize> {
    read_back_from(16, hashes).order
}

/// [`read_back`] for a table that begins with `slots`, a power of two. One that is emptied
/// keeps the slots it had.
pub fn read_back_from(slots: usize, hashes: &[i32]) -> ReadBack {
    let mut table = Table {
        slots: vec![None; slots],
        keys: hashes.iter().map(|&h| Key { hash: h ^ ((h as u32) >> 16) as i32, ..Key::default() }).collect(),
    };
    for key in 0..hashes.len() {
        table.put(key);
        if key + 1 > table.slots.len() / 4 * 3 {
            table.double();
        }
    }
    let mut order = Vec::with_capacity(hashes.len());
    for slot in &table.slots {
        order.extend(table.linked(*slot));
    }
    ReadBack { order, slots: table.slots.len() }
}

#[derive(Clone, Default)]
struct Key {
    hash: i32,
    next: Option<usize>,
    /// Of a key in a tree.
    tree: Option<Node>,
}

#[derive(Clone, Default)]
struct Node {
    previous: Option<usize>,
    parent: Option<usize>,
    /// The keys of smaller hashes, and those of greater ones.
    children: [Option<usize>; 2],
    red: bool,
}

struct Table {
    slots: Vec<Option<usize>>,
    keys: Vec<Key>,
}

impl Table {
    fn slot(&self, key: usize) -> usize {
        self.keys[key].hash as usize & (self.slots.len() - 1)
    }

    /// The keys linked from `first` on.
    fn linked(&self, first: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(first, |&key| self.keys[key].next)
    }

    fn node(&mut self, key: usize) -> &mut Node {
        self.keys[key].tree.get_or_insert_default()
    }

    fn at(&self, key: usize) -> &Node {
        self.keys[key].tree.as_ref().expect("a key of a tree")
    }

    fn put(&mut self, key: usize) {
        let slot = self.slot(key);
        let Some(first) = self.slots[slot] else {
            self.slots[slot] = Some(key);
            return;
        };
        if self.keys[first].tree.is_some() {
            let (root, above) = self.hang(first, key);
            let after = self.keys[above].next.replace(key);
            self.keys[key].next = after;
            self.node(key).previous = Some(above);
            if let Some(after) = after {
                self.node(after).previous = Some(key);
            }
            self.move_to_front(root);
            return;
        }
        let (count, last) = self.linked(Some(first)).fold((0, first), |(count, _), key| (count + 1, key));
        self.keys[last].next = Some(key);
        if count >= LISTED {
            if self.slots.len() < SLOTS_FOR_TREES {
                self.double();
            } else {
                self.make_tree(first);
            }
        }
    }

    /// Divide each slot in two, by the bit of the hash the table then reads as well.
    fn double(&mut self) {
        let bit = self.slots.len();
        let old = std::mem::take(&mut self.slots);
        self.slots = vec![None; bit * 2];
        for (slot, first) in old.into_iter().enumerate() {
            let Some(first) = first else { continue };
            let is_tree = self.keys[first].tree.is_some();
            let keys: Vec<usize> = self.linked(Some(first)).collect();
            let halves: (Vec<usize>, Vec<usize>) = keys.iter().partition(|&&key| self.keys[key].hash as usize & bit == 0);
            let divided = !halves.0.is_empty() && !halves.1.is_empty();
            for (half, slot) in [(halves.0, slot), (halves.1, slot + bit)] {
                let Some(&first) = half.first() else { continue };
                self.slots[slot] = Some(first);
                for (at, &key) in half.iter().enumerate() {
                    self.keys[key].next = half.get(at + 1).copied();
                }
                if !is_tree {
                    continue;
                }
                if half.len() <= LISTED_AGAIN {
                    half.iter().for_each(|&key| self.keys[key].tree = None);
                } else if divided {
                    self.make_tree(first);
                }
            }
        }
    }

    /// Make the keys linked from `first` on a tree.
    fn make_tree(&mut self, first: usize) {
        let keys: Vec<usize> = self.linked(Some(first)).collect();
        let mut root = first;
        let mut previous = None;
        for key in keys {
            self.keys[key].tree = Some(Node { previous, ..Node::default() });
            if previous.is_some() {
                (root, _) = self.hang(root, key);
            }
            previous = Some(key);
        }
        self.move_to_front(root);
    }

    /// Put `key` into the tree `within` is in, and give the tree's root then and the key
    /// it was hung from.
    fn hang(&mut self, within: usize, key: usize) -> (usize, usize) {
        let mut above = within;
        while let Some(parent) = self.at(above).parent {
            above = parent;
        }
        let root = above;
        let hash = self.keys[key].hash;
        let side = loop {
            let side = usize::from(self.keys[above].hash < hash);
            match self.at(above).children[side] {
                Some(below) => above = below,
                None => break side,
            }
        };
        self.node(above).children[side] = Some(key);
        self.node(key).parent = Some(above);
        (self.balance(root, key), above)
    }

    /// Colour and turn the tree so that no two red keys follow each other and every way
    /// down has as many black ones, now that `key` is in it.
    fn balance(&mut self, mut root: usize, mut key: usize) -> usize {
        self.node(key).red = true;
        loop {
            let Some(mut parent) = self.at(key).parent else {
                self.node(key).red = false;
                return key;
            };
            if !self.at(parent).red {
                return root;
            }
            let Some(above) = self.at(parent).parent else { return root };
            let side = usize::from(self.at(above).children[0] != Some(parent));
            match self.at(above).children[1 - side] {
                Some(other) if self.at(other).red => {
                    self.node(other).red = false;
                    self.node(parent).red = false;
                    self.node(above).red = true;
                    key = above;
                }
                _ => {
                    if self.at(parent).children[1 - side] == Some(key) {
                        key = parent;
                        root = self.turn(root, key, side);
                        parent = self.at(key).parent.expect("the key that was turned up");
                    }
                    self.node(parent).red = false;
                    self.node(above).red = true;
                    root = self.turn(root, above, 1 - side);
                }
            }
        }
    }

    /// Move `key` down to `side`, and the key below it on the other side into its place.
    fn turn(&mut self, root: usize, key: usize, side: usize) -> usize {
        let Some(up) = self.at(key).children[1 - side] else { return root };
        let between = self.at(up).children[side];
        self.node(key).children[1 - side] = between;
        if let Some(between) = between {
            self.node(between).parent = Some(key);
        }
        let above = self.at(key).parent;
        self.node(up).parent = above;
        self.node(up).children[side] = Some(key);
        self.node(key).parent = Some(up);
        let Some(above) = above else {
            self.node(up).red = false;
            return up;
        };
        let place = usize::from(self.at(above).children[0] != Some(key));
        self.node(above).children[place] = Some(up);
        root
    }

    /// Link the root of a tree ahead of the other keys of its slot.
    fn move_to_front(&mut self, root: usize) {
        let slot = self.slot(root);
        let first = self.slots[slot].replace(root);
        if first == Some(root) {
            return;
        }
        let (before, after) = (self.at(root).previous, self.keys[root].next);
        if let Some(after) = after {
            self.node(after).previous = before;
        }
        if let Some(before) = before {
            self.keys[before].next = after;
        }
        if let Some(first) = first {
            self.node(first).previous = Some(root);
        }
        self.keys[root].next = first;
        self.node(root).previous = None;
    }
}

#[cfg(test)]
mod tests {
    use super::read_back;

    /// Keys that crowd into few slots come back in the order `java.util.HashMap` gives
    /// them (`scripts/gen_hash_table.sh`).
    #[test]
    fn crowded_keys_come_back_in_the_order_of_their_trees() {
        let recorded = include_str!("../tests/fixtures/hash-table/orders.tsv");
        let mut tables = 0;
        for line in recorded.lines() {
            let mut fields = line.split('\t');
            let name = fields.next().unwrap();
            let mut numbers = || fields.next().unwrap().split(' ').map(|n| n.parse::<i64>().unwrap()).collect::<Vec<_>>();
            let hashes: Vec<i32> = numbers().into_iter().map(|h| h as i32).collect();
            let order: Vec<usize> = numbers().into_iter().map(|place| place as usize).collect();
            assert_eq!(read_back(&hashes), order, "{name}");
            tables += 1;
        }
        assert_eq!(tables, 21);
    }
}
