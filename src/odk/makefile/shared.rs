//! What the resolutions of one configuration note in common.
//!
//! A configuration is resolved more than once for one plan: under each value of a switch,
//! under each case of a parameter. What one resolution finds out, the others have to know: a
//! parameter that only a branch of another value reads is a parameter of the build.

use std::cell::RefCell;
use std::ops::Deref;
use std::rc::Rc;

/// A cell that each resolution of one configuration reads and adds to. A resolution made as
/// another one of the same configuration is given the cell itself ([`Shared::share`]). A copy
/// ([`Clone`]) is a cell of its own that holds what this one does as the copy is made, so a
/// copy of a whole resolution notes nothing where the first would read it.
#[derive(Debug, Default)]
pub(in crate::odk) struct Shared<T>(Rc<RefCell<T>>);

impl<T> Shared<T> {
    pub(in crate::odk) fn share(&self) -> Shared<T> {
        Shared(Rc::clone(&self.0))
    }
}

impl<T: Clone> Clone for Shared<T> {
    fn clone(&self) -> Shared<T> {
        Shared(Rc::new(RefCell::new(self.0.borrow().clone())))
    }
}

impl<T> Deref for Shared<T> {
    type Target = RefCell<T>;

    fn deref(&self) -> &RefCell<T> {
        &self.0
    }
}
