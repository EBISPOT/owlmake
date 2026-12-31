//! The solutions of a query, each term of them held once.
//!
//! A query has as many solutions as the parts of its pattern multiply to, and few terms
//! among them: MONDO's classes and what is above them are 1.5 million pairs of 27,000
//! nodes. So a solution is a row of numbers, and a number is a term. Two solutions are the
//! same where their numbers are.

use std::rc::Rc;

use oxigraph::model::Term;
use rustc_hash::FxHashMap;

use super::{term_to_string, term_to_tsv, QueryTable};

/// The number of a cell with no term, for a variable that a solution leaves unbound.
pub(crate) const UNBOUND: u32 = u32::MAX;

/// Terms by number, each of them once, numbered from 0 as they come.
#[derive(Default)]
pub(crate) struct Terms {
    held: Vec<Rc<Term>>,
    numbers: FxHashMap<Rc<Term>, u32>,
}

impl Terms {
    pub fn number(&mut self, term: &Term) -> u32 {
        if let Some(number) = self.numbers.get(term) {
            return *number;
        }
        let (held, number) = (Rc::new(term.clone()), self.held.len() as u32);
        self.held.push(held.clone());
        self.numbers.insert(held, number);
        number
    }

    /// The term of a number; `None` for [`UNBOUND`].
    pub fn get(&self, number: u32) -> Option<&Term> {
        self.held.get(number as usize).map(|term| &**term)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Term> {
        self.since(0)
    }

    /// The terms from a number on.
    pub fn since(&self, number: usize) -> impl Iterator<Item = &Term> {
        self.held[number..].iter().map(|term| &**term)
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }
}

/// The solutions of a query, in order: its columns, and for each solution the number of the
/// term it has for each of them.
pub(crate) struct Solutions {
    pub columns: Vec<String>,
    pub terms: Terms,
    cells: Vec<u32>,
    len: usize,
}

impl Solutions {
    pub fn of(columns: Vec<String>) -> Solutions {
        Solutions { columns, terms: Terms::default(), cells: Vec::new(), len: 0 }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn row(&self, at: usize) -> &[u32] {
        let width = self.columns.len();
        &self.cells[at * width..(at + 1) * width]
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[u32]> + Clone {
        (0..self.len).map(|at| self.row(at))
    }

    /// The term a solution has for a column.
    pub fn term(&self, at: usize, column: usize) -> Option<&Term> {
        self.terms.get(self.row(at)[column])
    }

    pub fn push(&mut self, row: &[u32]) {
        debug_assert_eq!(row.len(), self.columns.len());
        self.cells.extend_from_slice(row);
        self.len += 1;
    }

    /// Add a solution of these terms, one for each column.
    pub fn push_terms<'t>(&mut self, row: impl IntoIterator<Item = Option<&'t Term>>) {
        self.cells.extend(row.into_iter().map(|term| term.map_or(UNBOUND, |term| self.terms.number(term))));
        self.len += 1;
        debug_assert_eq!(self.cells.len(), self.len * self.columns.len());
    }

    /// The numbers that the terms of `others` have among these terms, by those they have there.
    pub fn numbers_of(&mut self, others: &Terms) -> Vec<u32> {
        others.iter().map(|term| self.terms.number(term)).collect()
    }

    /// Add the solutions of `more`, which has the same columns, after these.
    pub fn append(&mut self, more: &Solutions) {
        let numbers = self.numbers_of(&more.terms);
        self.cells.extend(more.cells.iter().map(|&cell| numbers.get(cell as usize).copied().unwrap_or(UNBOUND)));
        self.len += more.len;
    }

    /// The solutions at `places`, in that order, with the first of the columns alone: as many
    /// as `columns` has, which names them.
    pub fn picked(self, columns: Vec<String>, places: impl IntoIterator<Item = usize>) -> Solutions {
        let width = columns.len();
        let (mut cells, mut len) = (Vec::new(), 0);
        for at in places {
            cells.extend_from_slice(&self.row(at)[..width]);
            len += 1;
        }
        Solutions { columns, terms: self.terms, cells, len }
    }

    /// The solutions with each term written as a table writes it.
    pub fn table(&self) -> QueryTable {
        // A term that no solution shows is left out.
        let mut texts: Vec<(String, String)> = Vec::new();
        let mut written = vec![UNBOUND; self.terms.len()];
        let cells = self.cells.iter().map(|&cell| {
            let (Some(term), Some(written)) = (self.terms.get(cell), written.get_mut(cell as usize)) else {
                return UNBOUND;
            };
            if *written == UNBOUND {
                *written = texts.len() as u32;
                texts.push((term_to_string(term), term_to_tsv(term)));
            }
            *written
        });
        let cells = cells.collect();
        QueryTable::of(self.columns.clone(), texts, cells, self.len)
    }
}

/// Which rows are met for the first time.
#[derive(Default)]
pub(super) struct Seen(rustc_hash::FxHashSet<Box<[u32]>>);

impl Seen {
    pub fn is_new(&mut self, row: &[u32]) -> bool {
        !self.0.contains(row) && self.0.insert(row.into())
    }
}
