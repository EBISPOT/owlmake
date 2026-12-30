//! The targets being built at this moment, and the builders building them.
//!
//! A target is built at most once per run, and `Repo::built` records the ones
//! that are done. With more than one builder that record is not enough: a
//! target reached from two directions while its recipe is still running would
//! be taken as done by the second, which then reads a file half written. A
//! builder therefore CLAIMS a target first, and a second claimant waits until
//! the first has finished and then finds it built.
//!
//! A claimant never waits for a builder that waits for it, directly or through
//! others, since neither would ever finish. A builder waits for the target it
//! asks for and for every builder it started ([`Builder::start`]), so a wait
//! that would never end is known before it begins. The target is then
//! [`Circular`]: the claimant goes on without it and says so, and a step that
//! reads the file reads it as it stands.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

use anyhow::Result;

use super::{failed_has, memo_has, noting_a_failure, same_path, same_target, Repo};
use crate::plan::step::Step;

/// A thread that builds targets.
#[derive(Clone)]
pub(crate) struct Builder {
    id: u64,
    /// The builders that started this one, the nearest last. Each waits for
    /// every builder it started to finish.
    started_by: Arc<[u64]>,
}

thread_local! {
    static BUILDER: std::cell::RefCell<Option<Builder>> = const { std::cell::RefCell::new(None) };
}

static NEXT_BUILDER: AtomicU64 = AtomicU64::new(0);

impl Builder {
    /// The builder this thread is.
    pub(crate) fn current() -> Builder {
        BUILDER.with(|b| b.borrow_mut().get_or_insert_with(|| Builder::new(Arc::from(Vec::new()))).clone())
    }

    /// Make this thread a builder that `parent` started and waits for.
    pub(crate) fn start(parent: &Builder) {
        let started_by = parent.started_by.iter().copied().chain([parent.id]).collect();
        BUILDER.with(|b| *b.borrow_mut() = Some(Builder::new(started_by)));
    }

    fn new(started_by: Arc<[u64]>) -> Builder {
        Builder { id: NEXT_BUILDER.fetch_add(1, Ordering::Relaxed), started_by }
    }

    /// Whether this builder waits for `other` to finish: it is `other`, or it
    /// started it.
    fn outlasts(&self, other: &Builder) -> bool {
        self.id == other.id || other.started_by.contains(&self.id)
    }
}

/// The targets being built at this moment, each with its builder, and the
/// builders waiting for one of them.
#[derive(Default)]
pub struct Claims {
    state: Mutex<State>,
    settled: Condvar,
    /// The variables the recipes of this run have given a value, each with what the
    /// last of them gave it.
    given: Mutex<std::collections::BTreeMap<String, Given>>,
    /// Each target whose several rules are being run, with when it was made before any
    /// of them was, or `None` where it was not there.
    before_its_rules: Mutex<std::collections::HashMap<String, Option<SystemTime>>>,
    /// Each file on the way to another that was not there when the run looked at it, and that
    /// it has not come to yet ([`OnTheWay`]).
    not_there: Mutex<HashSet<String>>,
    /// What became of each target that one run of a recipe makes with others, once that is
    /// run for one of them.
    at_once: Mutex<HashMap<String, AtOnce>>,
    ran: Condvar,
    /// Each target left half made, with the one target that fails with it
    /// ([`leave_half_made`]), or `None` where that is the goal itself.
    half_made: Mutex<HashMap<String, Option<String>>>,
}

/// What became of a target that one run of a recipe makes with others.
#[derive(Clone, PartialEq)]
enum AtOnce {
    /// The recipe runs for one of them.
    Running,
    /// It has run, and gone to its end or not.
    Ran(ForAnother),
}

/// What came of the one run of a recipe that makes several targets: an error names the
/// target it ran for, where it did not go to its end.
pub(crate) type ForAnother = Result<(), String>;

/// A run of a recipe that makes several targets, which settles them all once it is dropped.
pub(crate) struct RunForAll<'c> {
    claims: &'c Claims,
    /// The one it runs for first.
    targets: Vec<String>,
    succeeded: bool,
}

impl RunForAll<'_> {
    /// Record that the recipe went to its end.
    pub(crate) fn succeed(&mut self) {
        self.succeeded = true;
    }
}

impl Drop for RunForAll<'_> {
    fn drop(&mut self) {
        let mut at_once = self.claims.at_once.lock().unwrap();
        let ran = if self.succeeded { Ok(()) } else { Err(self.targets[0].clone()) };
        at_once.extend(self.targets.iter().map(|target| (target.clone(), AtOnce::Ran(ran.clone()))));
        drop(at_once);
        self.claims.ran.notify_all();
    }
}

/// What a recipe of the run gave a variable
/// ([`crate::plan::RecipeVariables::gives`]).
#[derive(Clone)]
pub(crate) struct Given {
    /// The target whose recipe it was.
    pub by: String,
    /// The value, or `None` for one no plan can state.
    pub value: Option<String>,
    /// Whether only another that overrides replaces it
    /// ([`crate::plan::RecipeVariables::overrides`]).
    pub overrides: bool,
}

impl Claims {
    /// What came of the recipe that makes `target` with others, where it has run for one of
    /// them; `None` where it has not. One that is running is waited for.
    pub(crate) fn ran_for_another(&self, target: &str) -> Option<ForAnother> {
        let running = |at_once: &mut HashMap<String, AtOnce>| at_once.get(target) == Some(&AtOnce::Running);
        let at_once = self.ran.wait_while(self.at_once.lock().unwrap(), running).unwrap();
        match at_once.get(target) {
            Some(AtOnce::Ran(ran)) => Some(ran.clone()),
            _ => None,
        }
    }

    /// Begin the one run of a recipe that makes all of `targets`, for the first of them.
    /// Where it has run already, what came of it; one that is running is waited for.
    pub(crate) fn run_for_all(&self, targets: Vec<String>) -> Result<RunForAll<'_>, ForAnother> {
        let running = |at_once: &mut HashMap<String, AtOnce>| targets.iter().any(|t| at_once.get(t) == Some(&AtOnce::Running));
        let mut at_once = self.ran.wait_while(self.at_once.lock().unwrap(), running).unwrap();
        for target in &targets {
            if let Some(AtOnce::Ran(ran)) = at_once.get(target) {
                return Err(ran.clone());
            }
        }
        at_once.extend(targets.iter().map(|target| (target.clone(), AtOnce::Running)));
        drop(at_once);
        Ok(RunForAll { claims: self, targets, succeeded: false })
    }

    /// Record that `target` was made at `made`, before any of its several rules is run.
    pub(crate) fn begin_its_rules(&self, target: &str, made: Option<SystemTime>) {
        self.before_its_rules.lock().unwrap().insert(target.to_string(), made);
    }

    /// Record that the rules of `target` have been run.
    pub(crate) fn end_its_rules(&self, target: &str) {
        self.before_its_rules.lock().unwrap().remove(target);
    }

    /// When `target` was made before its rules, where they are being run. One that was not
    /// there when the run looked at it on the way to another was not made.
    pub(crate) fn before_its_rules(&self, target: &str) -> Option<Option<SystemTime>> {
        let made = self.before_its_rules.lock().unwrap().get(target).copied();
        made.or_else(|| self.not_there.lock().unwrap().contains(target).then_some(None))
    }

    /// The one target that fails with `target`, which is left half made
    /// ([`leave_half_made`]); `Some(None)` where `target` fails as a goal of the run and
    /// nothing with it. `None` for a target that is not left so.
    pub(crate) fn fails_with(&self, target: &str) -> Option<Option<String>> {
        self.half_made.lock().unwrap().get(target).cloned()
    }

    /// The targets left half made ([`leave_half_made`]), by name.
    pub(crate) fn half_made(&self) -> Vec<String> {
        let mut names: Vec<String> = self.half_made.lock().unwrap().keys().cloned().collect();
        names.sort();
        names
    }

    /// Record that the run looked at `target` and left it as it was.
    pub(crate) fn leave(&self, target: &str) {
        self.state.lock().unwrap().left.insert(target.to_string());
    }

    /// Whether the run looked at `target` and left it as it was.
    pub(crate) fn has_left(&self, target: &str) -> bool {
        self.state.lock().unwrap().left.contains(target)
    }

    /// Whether the file of `target`, one the build does not keep, was there when the turn
    /// of the target came, or of another that one run of a recipe makes with it.
    pub(crate) fn found(&self, target: &str) -> bool {
        self.state.lock().unwrap().found.iter().any(|(name, there)| *there && same_path(name, target))
    }

    /// Record what the recipe of `target`, which starts, gives, those of `overrides` in
    /// place of any value.
    pub(crate) fn give(
        &self,
        target: &str,
        gives: std::collections::BTreeMap<String, Option<String>>,
        overrides: &std::collections::BTreeSet<String>,
    ) {
        let mut given = self.given.lock().unwrap();
        for (name, value) in gives {
            let overrides = overrides.contains(&name);
            if overrides || !given.get(&name).is_some_and(|given| given.overrides) {
                given.insert(name, Given { by: target.to_string(), value, overrides });
            }
        }
    }

    /// The variables the recipes run so far have given a value.
    pub(crate) fn given(&self) -> std::collections::BTreeMap<String, Given> {
        self.given.lock().unwrap().clone()
    }
}

#[derive(Default)]
struct State {
    /// Each target being built, with its builder, in the order claimed.
    held: Vec<(String, Builder)>,
    /// Each builder waiting for a target another builder holds, with that target.
    waiting: Vec<(Builder, String)>,
    /// Each target claimed that the build does not keep, and each its steps write beside
    /// it, with whether its file was there before they ran.
    found: HashMap<String, bool>,
    /// The targets the run looked at and left as they were.
    left: HashSet<String>,
}

impl State {
    fn holder(&self, key: &str, dir_rel: &str) -> Option<&Builder> {
        self.held.iter().find(|(k, _)| same_target(k, key, dir_rel)).map(|(_, b)| b)
    }

    /// Whether `from` waits, directly or through other builders, for `to`.
    fn waits_for(&self, from: &Builder, to: &Builder, dir_rel: &str) -> bool {
        let mut todo = vec![from];
        let mut seen = HashSet::new();
        while let Some(b) = todo.pop() {
            if b.outlasts(to) {
                return true;
            }
            if !seen.insert(b.id) {
                continue;
            }
            // `b` waits for each waiting builder it is or started, and so for
            // the builder of the target that one waits for.
            for (w, key) in &self.waiting {
                if b.outlasts(w) {
                    todo.extend(self.holder(key, dir_rel));
                }
            }
        }
        false
    }

    /// The target `me` builds, or the nearest builder that started it builds: the
    /// innermost of those `counts` is true of.
    fn building(&self, me: &Builder, counts: impl Fn(&str) -> bool) -> Option<String> {
        std::iter::once(me.id)
            .chain(me.started_by.iter().rev().copied())
            .find_map(|id| self.held.iter().rev().find(|(k, b)| b.id == id && counts(k)).map(|(k, _)| k.clone()))
    }

    /// `key` as it is circular for `me`: asked for on behalf of the target
    /// `me` builds, or the nearest builder that started it builds.
    fn circular(&self, me: &Builder, key: &str, dir_rel: &str) -> Circular {
        let dependent = self.building(me, |_| true);
        let own = dependent.as_deref().is_some_and(|d| same_target(d, key, dir_rel));
        Circular { dependent, target: key.to_string(), own }
    }
}

/// A target being built by a builder that waits, directly or through others,
/// for the builder asking for it. Nothing makes it before the asker goes on.
pub(crate) struct Circular {
    /// The target the asker builds, which asked for this one.
    dependent: Option<String>,
    target: String,
    /// Whether it is the very target the asker builds.
    own: bool,
}

impl Circular {
    /// What the build says of a circular prerequisite: the dependency is
    /// dropped, and the build goes on without it.
    pub(crate) fn dropped(&self) -> String {
        match &self.dependent {
            Some(d) => format!("Circular {} <- {} dependency dropped.", shown(d), shown(&self.target)),
            None => format!("Circular {} dependency dropped.", shown(&self.target)),
        }
    }

    /// Why a step that reads the target finds nothing there.
    pub(crate) fn unmade(&self) -> String {
        if self.own {
            "it is the target this step builds, so nothing makes it before the step reads it".to_string()
        } else {
            "it is being built, and its build waits for this step, so nothing makes it before the step reads it"
                .to_string()
        }
    }
}

/// A claim's key as a message names it. A stage of the build's own is
/// claimed under a name no file has (`\u{1}patterns`, `\u{1}mirror:<id>`).
fn shown(key: &str) -> &str {
    key.trim_start_matches('\u{1}')
}

/// A claimed target: the holder is the one building it. Dropping the claim
/// releases it; [`Claim::succeed`] records the target as built as well.
pub(crate) struct Claim<'a> {
    repo: &'a Repo<'a>,
    key: String,
    succeeded: bool,
}

impl Claim<'_> {
    /// Record the target as built, so no later visit builds it again.
    pub(crate) fn succeed(&mut self) {
        self.succeeded = true;
    }

    /// Give the claim up with `made`, what came of making the target. A failure is recorded
    /// first, so that a builder which waits for the target is told of it, and neither takes the
    /// file there is for a built one nor makes it again.
    pub(crate) fn settle<T>(self, made: Result<T>) -> Result<T> {
        noting_a_failure(self.repo, &self.key, made)
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut state = self.repo.claims.state.lock().unwrap();
        if let Some(at) = state.held.iter().rposition(|(k, _)| *k == self.key) {
            state.held.remove(at);
        }
        // One recipe makes the files of a pattern rule of several, so with one of them made
        // none of them has its recipe to wait for.
        let mut not_there = self.repo.claims.not_there.lock().unwrap();
        not_there.remove(&self.key);
        if self.succeeded && !not_there.is_empty() {
            for name in self.repo.made_at_once_with(&self.key).unwrap_or_default() {
                not_there.remove(&name);
            }
        }
        drop(not_there);
        if self.succeeded {
            self.repo.built.lock().unwrap().insert(std::mem::take(&mut self.key));
        }
        self.repo.claims.settled.notify_all();
    }
}

/// The files that are only on the way to a target, as the run looks at them before it makes
/// any. One that is not there then is made by its own recipe when its turn comes, whatever
/// the recipe of another writes under its name: `f.r` needs `f.p` and `f.q`, which pattern
/// rules make, and the recipe for `f.p` writes an `f.q` too. The recipe of a pattern rule of
/// several files (`%.p %.q: %.a`) is the own recipe of each.
pub(crate) struct OnTheWay<'r> {
    /// What the target needs, but for what has been looked at.
    needs: &'r [String],
}

impl<'r> OnTheWay<'r> {
    /// Those on the way to a target that needs `needs`.
    pub(crate) fn to(needs: &'r [String]) -> OnTheWay<'r> {
        OnTheWay { needs }
    }

    /// Look at each in the order the target lists them, up to a need that is there, or is more
    /// than a file on the way, and is yet to be brought up to date: what its recipe writes is
    /// there when the run looks at the rest. So this is asked before each need is made.
    pub(crate) fn look(&mut self, repo: &Repo<'r>) {
        while let Some((need, others)) = self.needs.split_first() {
            if !is_looked_at(repo, need, &mut HashSet::new()) {
                break;
            }
            self.needs = others;
        }
    }
}

/// Look at `need`, and at what it is made from in turn, each `once`. Whether nothing stood in
/// the way ([`OnTheWay::look`]).
fn is_looked_at<'r>(repo: &Repo<'r>, need: &'r str, once: &mut HashSet<&'r str>) -> bool {
    let Some(rule) = repo.target(need).filter(|_| once.insert(need) && !memo_has(repo, need)) else { return true };
    let is_missing = repo.is_intermediate(rule) && !repo.is_always_made(need) && repo.made_at(need).is_none();
    if is_missing {
        repo.claims.not_there.lock().unwrap().insert(need.to_string());
    }
    is_missing && rule.needs.iter().all(|need| is_looked_at(repo, need, once))
}

/// What came of claiming a target.
pub(crate) enum Claimed<'a> {
    /// This builder builds it, and holds it until the claim is dropped.
    Held(Claim<'a>),
    /// It is built: by this run earlier, or by the builder this one waited for.
    Built,
    /// Its build failed earlier in this run. It is not tried again, and what
    /// needs it fails with it ([`Claimed::failed`]).
    Failed,
    /// It is being built by a builder that waits for this one.
    Circular(Circular),
}

/// What a builder is told of a target that another builder of the run did not make.
#[derive(Debug)]
pub(crate) struct FailedEarlier(String);

impl std::fmt::Display for FailedEarlier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "`{}` failed earlier in this run", self.0)
    }
}

impl std::error::Error for FailedEarlier {}

impl Claimed<'_> {
    /// The error a path that reaches a target whose build failed answers with.
    pub(crate) fn failed(key: &str) -> anyhow::Error {
        FailedEarlier(shown(key).to_string()).into()
    }
}

/// The ontology directory as a path from the repository root, which is how a
/// target named from the root differs from one named from the directory.
fn dir_rel(repo: &Repo) -> String {
    repo.dir.strip_prefix(&repo.root).ok().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Claim `key` for building: wait while another builder builds it, unless that
/// builder waits for this one.
pub(crate) fn claim<'a>(repo: &'a Repo<'a>, key: &str) -> Claimed<'a> {
    let dir_rel = dir_rel(repo);
    let me = Builder::current();
    let mut state = repo.claims.state.lock().unwrap();
    loop {
        // A target whose build failed is recorded as visited too, so that no
        // later path builds it again: that path is told it failed.
        if failed_has(repo, key) {
            return Claimed::Failed;
        }
        if memo_has(repo, key) {
            return Claimed::Built;
        }
        let Some(holder) = state.holder(key, &dir_rel) else {
            state.held.push((key.to_string(), me));
            for name in not_kept(repo, key) {
                let there = || match repo.claims.before_its_rules(&name) {
                    Some(made) => made.is_some(),
                    None => repo.is_a_file_of_its_own(&name),
                };
                let there = there();
                state.found.entry(name).or_insert(there);
            }
            return Claimed::Held(Claim { repo, key: key.to_string(), succeeded: false });
        };
        if state.waits_for(holder, &me, &dir_rel) {
            return Claimed::Circular(state.circular(&me, key, &dir_rel));
        }
        state.waiting.push((me.clone(), key.to_string()));
        state = repo.claims.settled.wait(state).unwrap();
        state.waiting.retain(|(w, _)| w.id != me.id);
    }
}

/// The target this builder is making, or the nearest that started it, besides `target`:
/// the one that asked for `target`. `None` where the run itself did.
pub(crate) fn asking_for(repo: &Repo, target: &str) -> Option<String> {
    let dir_rel = dir_rel(repo);
    let state = repo.claims.state.lock().unwrap();
    state.building(&Builder::current(), |k| !same_target(k, target, &dir_rel))
}

/// Record that `target` is left half made: it has several rules, a run that goes on past
/// what fails (`-k`) ran them all, and the first went well where a later one failed.
///
/// One target fails with it, the first that comes to it, or the goal it is itself. Any
/// that comes to it later finds it as its rules left it, and is made. With one job the
/// first is the one asking. Several jobs come to it in any order, so there it is the
/// first in the order one job goes through the goals and what each needs, and what is
/// built is the same however many there are.
pub(crate) fn leave_half_made(repo: &Repo, target: &str) {
    let asking = asking_for(repo, target);
    let first = match repo.jobs {
        1 if asking.is_some() => asking,
        _ => first_to_need(repo, target).unwrap_or(asking),
    };
    repo.claims.half_made.lock().unwrap().insert(target.to_string(), first);
}

/// The first target that needs `target` on the way through the goals of the run, each with
/// what it needs in the order it lists it: `Some(None)` where `target` is a goal that comes
/// before any that needs it, and `None` where no goal leads to it.
fn first_to_need(repo: &Repo, target: &str) -> Option<Option<String>> {
    fn walk<'r>(repo: &Repo<'r>, by: &'r str, target: &str, seen: &mut HashSet<&'r str>) -> Option<String> {
        let rule = repo.target(by).filter(|_| seen.insert(by))?;
        let of_its_rules = rule.steps.iter().filter_map(|step| match step {
            Step::Rule { needs, .. } => Some(needs),
            _ => None,
        });
        std::iter::once(&rule.needs).chain(of_its_rules).flatten().find_map(|need| match need == target {
            true => Some(by.to_string()),
            false => walk(repo, need, target, seen),
        })
    }
    let goals = if repo.asked_for.is_empty() { &repo.plan.default_targets } else { &repo.asked_for };
    let mut seen = HashSet::new();
    goals.iter().find_map(|goal| match repo.target(goal) {
        _ if goal == target => Some(None),
        Some(goal) => walk(repo, &goal.target, target, &mut seen).map(Some),
        None => None,
    })
}

/// Those the build does not keep of `target` and the targets one run of its recipe makes
/// with it.
fn not_kept(repo: &Repo, target: &str) -> Vec<String> {
    let transient = &repo.plan.transient_targets;
    if transient.is_empty() {
        return Vec::new();
    }
    let with_it = repo.made_at_once_with(target).unwrap_or_default();
    std::iter::once(target.to_string()).chain(with_it).filter(|name| transient.iter().any(|t| same_path(t, name))).collect()
}

/// `key`, where it is being built by a builder that waits for this one.
pub(crate) fn circular(repo: &Repo, key: &str) -> Option<Circular> {
    let dir_rel = dir_rel(repo);
    let me = Builder::current();
    let state = repo.claims.state.lock().unwrap();
    let holder = state.holder(key, &dir_rel)?;
    state.waits_for(holder, &me, &dir_rel).then(|| state.circular(&me, key, &dir_rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builder(started_by: &[&Builder]) -> Builder {
        Builder::new(started_by.iter().map(|b| b.id).collect())
    }

    /// The holder of a target waits for the builder asking for it where it is
    /// that builder, started it, or waits for a target whose holder waits so.
    #[test]
    fn a_holder_waits_for_a_builder_it_is_started_or_waits_on() {
        let (a, b, c) = (builder(&[]), builder(&[]), builder(&[]));
        let child = builder(&[&a]);
        let grandchild = builder(&[&a, &child]);
        let mut state = State::default();
        state.held.push(("x".into(), a.clone()));
        state.held.push(("y".into(), b.clone()));
        // A builder waits for itself, and for every builder it started.
        assert!(state.waits_for(&a, &a, ""));
        assert!(state.waits_for(&a, &child, "") && state.waits_for(&a, &grandchild, ""));
        assert!(!state.waits_for(&child, &a, ""));
        // Builders that wait for nothing wait for no one else.
        assert!(!state.waits_for(&a, &b, "") && !state.waits_for(&b, &a, ""));
        // `b` waits for `x`, which `a` holds: `b` waits for `a`, and so does
        // anything waiting for `y`, which `b` holds.
        state.waiting.push((b.clone(), "x".into()));
        assert!(state.waits_for(&b, &a, ""));
        assert!(!state.waits_for(&a, &b, ""));
        state.held.push(("z".into(), c.clone()));
        state.waiting.push((c.clone(), "y".into()));
        assert!(state.waits_for(&c, &a, ""));
        // A builder `a` started waits for `z`: `a` waits for `c`, and through
        // it for `b`, whose wait for `a` would then never end.
        state.waiting.push((grandchild.clone(), "z".into()));
        assert!(state.waits_for(&a, &c, "") && state.waits_for(&a, &b, ""));
    }

    /// A circular target is asked for on behalf of the innermost target the
    /// asker holds, or the nearest builder that started it holds; it is the
    /// asker's own where it is that target, however the name is spelled.
    #[test]
    fn a_circular_target_names_what_it_was_asked_for_by() {
        let a = builder(&[]);
        let child = builder(&[&a]);
        let mut state = State::default();
        state.held.push(("src/ontology/x.ofn".into(), a.clone()));
        state.held.push(("p.ofn".into(), a.clone()));
        let c = state.circular(&a, "x.ofn", "src/ontology");
        assert_eq!(c.dropped(), "Circular p.ofn <- x.ofn dependency dropped.");
        assert!(!c.own);
        let c = state.circular(&child, "p.ofn", "src/ontology");
        assert_eq!(c.dropped(), "Circular p.ofn <- p.ofn dependency dropped.");
        assert!(c.own);
        assert!(state.circular(&a, "src/ontology/p.ofn", "src/ontology").own);
        state.held.push(("q.ofn".into(), child.clone()));
        assert!(state.circular(&child, "x.ofn", "src/ontology").dropped().starts_with("Circular q.ofn <- "));
    }
}
