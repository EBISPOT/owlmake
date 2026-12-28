//! A test that says the same of each of many fixtures, checked several at a time.

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// What `check` gives for each of `all`, in the order of `all`. As many are checked at
/// once as there are cores, each on a thread with the name of the test. Every one is
/// checked whichever of them fail, each failure is printed as it is found, and the
/// test then fails with that of the first in the order of `all`.
pub fn over<T: Sync, R: Send>(all: &[T], check: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let given: Vec<Mutex<Option<std::thread::Result<R>>>> = all.iter().map(|_| Mutex::new(None)).collect();
    let test = std::thread::current().name().unwrap_or_default().to_string();
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()).min(all.len()) {
            let check_the_next = || {
                while let Some((one, given)) = all.iter().zip(&given).nth(next.fetch_add(1, Ordering::Relaxed)) {
                    *given.lock().unwrap() = Some(catch_unwind(AssertUnwindSafe(|| check(one))));
                }
            };
            std::thread::Builder::new().name(test.clone()).spawn_scoped(scope, check_the_next).unwrap();
        }
    });
    given
        .into_iter()
        .map(|given| given.into_inner().unwrap().expect("each is checked").unwrap_or_else(|failure| resume_unwind(failure)))
        .collect()
}
