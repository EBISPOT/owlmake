//! Which of the files a target needs may be one file, and how the target is built then.
//!
//! A rule may name a file twice without saying so. `out.txt: $(X).txt b.txt` needs two files
//! under `X=a` and one under `X=b`, and `%.out: %.txt b.txt` needs one file to make `b.out`.
//! A recipe reads the files a target needs each once (`$^`, `$?`, `$|`), so what it does
//! differs where two of them are one. The steps of a target are those for files that are all
//! told apart, and beside them stands, for each way some of its `needs` may come to name one
//! file, what is done then ([`OneFile`]). Which of them holds is known once a run has given
//! its values and the target has its name ([`settle`]).
//!
//! A target whose steps are the same either way says nothing: a recipe that writes the names
//! itself (`cat $(X).txt b.txt`) has a file as often as it writes it.

use std::collections::BTreeMap;

use super::stem_values::is_mark;
use super::step::Step;
use super::{listing, plain_name, ArtefactPlan};

/// How a target is built where some of the names it needs are one file.
#[derive(Clone, Debug, Default)]
pub struct OneFile {
    /// Each file that several of the target's `needs` name, by those names, in their order.
    pub names: Vec<Vec<String>>,
    /// The file the pipeline opens with there, where it is not the target's own `input`.
    pub input: Option<String>,
    /// What is done in place of the target's own steps.
    pub steps: Vec<Step>,
}

/// How many ways one target states.
pub const MOST: usize = 16;

/// A name a target needs, in the parts a run or the target's name gives and those that stand
/// as they are.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Text(String),
    /// What is given, by what gives it.
    Given(String),
}

/// The parts of `name`. What stands for the one name a run gives a parameter
/// ([`listing::Each::parameter`]) is given by that.
fn parts(name: &str) -> Vec<Part> {
    if let [mark] = &listing::marks(name)[..] {
        let (opens, closes) = listing::literal_ends(name);
        let text = |text: &str| (!text.is_empty()).then(|| Part::Text(text.to_string()));
        let given = mark.each.parameter().map(|name| Part::Given(super::param_ref(name)));
        return text(opens).into_iter().chain(given).chain(text(closes)).collect();
    }
    const OPENS: [&str; 6] = [super::PARAM_REF_OPEN, "{version}", "{today}", "{clock", "{file:", "{stem"];
    let (mut parts, mut text, mut rest) = (Vec::new(), String::new(), name);
    while let Some(c) = rest.chars().next() {
        let reference = OPENS.iter().any(|opens| rest.starts_with(opens)).then(|| rest.find('}')).flatten();
        let given = match reference {
            Some(end) => Some(&rest[..=end]),
            None => is_mark(c).then(|| &rest[..c.len_utf8()]),
        };
        let Some(given) = given else {
            text.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        if !text.is_empty() {
            parts.push(Part::Text(std::mem::take(&mut text)));
        }
        let by = super::param_refs(given).first().map_or_else(|| given.to_string(), |name| super::param_ref(name));
        parts.push(Part::Given(by));
        rest = &rest[given.len()..];
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    parts
}

/// The shapes `parts` may have as the name of a file: as they are, and without the folder they
/// open with, which a run may name as the one it builds in (`DIR=.`).
fn shapes(parts: &[Part]) -> Vec<Vec<Part>> {
    let mut shapes = vec![parts.to_vec()];
    if let [Part::Given(by), Part::Text(text), rest @ ..] = parts {
        if let Some(within) = text.strip_prefix('/').filter(|_| by.starts_with(super::PARAM_REF_OPEN)) {
            let within = (!within.is_empty()).then(|| Part::Text(within.to_string()));
            shapes.push(within.into_iter().chain(rest.iter().cloned()).collect());
        }
    }
    shapes
}

/// Whether two names of the parts `a` and `b` may be one for some values.
fn may_be_one(a: &[Part], b: &[Part]) -> bool {
    let alike = |a: &[Part], b: &[Part]| {
        let is_given = |part: &Part| matches!(part, Part::Given(_));
        let text = |part: Option<&Part>| match part {
            Some(Part::Text(text)) => text.clone(),
            _ => String::new(),
        };
        let long = |parts: &[Part]| -> usize { parts.iter().map(|part| text(Some(part)).len()).sum() };
        let given = |parts: &[Part]| -> Vec<Part> { parts.iter().filter(|part| is_given(part)).cloned().collect() };
        let (opens, closes) = ((text(a.first()), text(b.first())), (text(a.last()), text(b.last())));
        let fit = match (a.iter().any(is_given), b.iter().any(is_given)) {
            (false, false) => return a == b,
            // What is given alike in both leaves the rest to be as long in one as in the other.
            (true, true) => given(a) != given(b) || long(a) == long(b),
            (true, false) => long(a) <= long(b),
            (false, true) => long(b) <= long(a),
        };
        fit && (opens.0.starts_with(&opens.1) || opens.1.starts_with(&opens.0))
            && (closes.0.ends_with(&closes.1) || closes.1.ends_with(&closes.0))
    };
    shapes(a).iter().any(|a| shapes(b).iter().any(|b| alike(a, b)))
}

/// What the one thing given in `parts` is where they come to `name`, text that a run gives no
/// part of. `None` where several things are given in them, or none.
fn given_there(parts: &[Part], name: &str) -> Option<(String, Vec<String>)> {
    let (by, before, after) = match parts {
        [Part::Given(by)] => (by, "", ""),
        [Part::Text(before), Part::Given(by)] => (by, before.as_str(), ""),
        [Part::Given(by), Part::Text(after)] => (by, "", after.as_str()),
        [Part::Text(before), Part::Given(by), Part::Text(after)] => (by, before.as_str(), after.as_str()),
        _ => return None,
    };
    let within = name.strip_prefix(before).and_then(|rest| rest.strip_suffix(after)).map(str::to_string);
    let here = shapes(parts).get(1).is_some_and(|shape| *shape == [Part::Text(name.to_string())]).then(|| ".".to_string());
    Some((by.clone(), within.into_iter().chain(here).collect()))
}

/// Whether some values make each of `files` one file, and no two of them the same one, as far
/// as the names that hold one thing given say.
fn may_all_hold(files: &[Vec<&Vec<Part>>]) -> bool {
    let whole = |parts: &[Part]| match parts {
        [Part::Text(text)] => Some(text.clone()),
        _ => None,
    };
    let mut given: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in files {
        let Some(name) = file.iter().find_map(|parts| whole(parts)) else { continue };
        for (by, values) in file.iter().filter(|parts| whole(parts).is_none()).filter_map(|parts| given_there(parts, &name)) {
            match given.get_mut(&by) {
                Some(said) => said.retain(|value| values.contains(value)),
                None => drop(given.insert(by, values)),
            }
        }
    }
    if given.values().any(Vec::is_empty) {
        return false;
    }
    // The name each comes to under the values that are known to be the only ones.
    let name_of = |parts: &Vec<Part>| -> Option<String> {
        let texts = parts.iter().map(|part| match part {
            Part::Text(text) => Some(text.as_str()),
            Part::Given(by) => given.get(by).filter(|values| values.len() == 1).map(|values| values[0].as_str()),
        });
        texts.collect::<Option<String>>().map(|name| plain_name(&name).to_string())
    };
    let mut named: BTreeMap<String, usize> = BTreeMap::new();
    files.iter().enumerate().all(|(n, file)| {
        let mut names = file.iter().filter_map(|parts| name_of(parts));
        names.all(|name| *named.entry(name).or_insert(n) == n)
    })
}

/// Whether `name` stands for the names a pattern, a file or a run gives, and not for the one
/// name a run gives a parameter.
fn stands_for_many(name: &str) -> bool {
    let marks = listing::marks(name);
    marks.len() > 1 || marks.iter().any(|mark| mark.each.parameter().is_none())
}

/// The ways some of `names`, all a target needs, may be one file: of each, the names of every
/// file that has several. The ways that make the fewest names one stand first, and there are
/// no more than [`MOST`]. One that holds the names of a listing is told from the others where
/// the listing is.
pub fn ways(names: &[String]) -> Vec<Vec<Vec<String>>> {
    let names: Vec<(&String, Vec<Part>)> =
        names.iter().filter(|name| !stands_for_many(name)).map(|name| (name, parts(name))).collect();
    let is_given = |name: usize| names[name].1.iter().any(|part| matches!(part, Part::Given(_)));
    let one = |a: usize, b: usize| (is_given(a) || is_given(b)) && may_be_one(&names[a].1, &names[b].1);
    let given: Vec<usize> = (0..names.len()).filter(|&name| is_given(name)).collect();
    // The names that may be one with another; the rest are files of their own in every way.
    let mut among: Vec<usize> = Vec::new();
    for &a in &given {
        let others: Vec<usize> = (0..names.len()).filter(|&b| a != b && one(a, b)).collect();
        if !others.is_empty() {
            among.extend(others.into_iter().chain([a]));
        }
    }
    among.sort();
    among.dedup();
    // Every way to part them, up to as many as are worth looking at.
    const LOOKED_AT: usize = 4096;
    let mut parted: Vec<Vec<Vec<usize>>> = vec![Vec::new()];
    for &name in &among {
        let mut next = Vec::new();
        for files in parted {
            for at in 0..files.len() {
                if files[at].iter().all(|&other| one(other, name)) {
                    let mut files = files.clone();
                    files[at].push(name);
                    next.push(files);
                }
            }
            next.push(files.into_iter().chain([vec![name]]).collect());
        }
        next.sort_by_key(|files: &Vec<Vec<usize>>| std::cmp::Reverse(files.len()));
        next.truncate(LOOKED_AT);
        parted = next;
    }
    let holds = |files: &Vec<Vec<usize>>| {
        let own = (0..names.len()).filter(|name| !among.contains(name)).map(|name| vec![name]);
        let files: Vec<Vec<&Vec<Part>>> =
            files.iter().cloned().chain(own).map(|file| file.iter().map(|&name| &names[name].1).collect()).collect();
        may_all_hold(&files)
    };
    let several = |files: Vec<Vec<usize>>| files.into_iter().filter(|file| file.len() > 1).collect::<Vec<_>>();
    let mut ways: Vec<Vec<Vec<usize>>> = parted.into_iter().filter(holds).map(several).filter(|way| !way.is_empty()).collect();
    ways.sort_by_cached_key(|way| (way.iter().map(|names| names.len() - 1).sum::<usize>(), way.clone()));
    ways.truncate(MOST);
    let named = |file: Vec<usize>| file.into_iter().map(|name| names[name].0.clone()).collect();
    ways.into_iter().map(|way| way.into_iter().map(named).collect()).collect()
}

/// Whether `name`, one a target needs, is one file in `way` with one of `others`.
pub fn are_one(others: &[String], name: &str, way: &[Vec<String>]) -> bool {
    let of_the_name = |file: &&Vec<String>| file.iter().any(|one| one == name);
    way.iter().filter(of_the_name).any(|file| others.iter().any(|other| file.contains(other)))
}

/// `names`, some of those a target needs, without each that is one file in `way` with one
/// before it, or with one of `others`.
pub fn told_apart(names: &[String], others: &[String], way: &[Vec<String>]) -> Vec<String> {
    let mut apart: Vec<String> = Vec::new();
    for name in names {
        if !are_one(&apart, name, way) && !are_one(others, name, way) {
            apart.push(name.clone());
        }
    }
    apart
}

/// What a target is built from and by, whose names a run has given: what [`settle`] settles.
pub struct Settled<'a> {
    pub target: &'a str,
    pub needs: &'a mut Vec<String>,
    pub order_only: &'a mut Vec<String>,
    pub input: &'a mut Option<String>,
    pub steps: &'a mut Vec<Step>,
    pub if_one_file: &'a mut Vec<OneFile>,
}

/// Have a target need each file once, and build it as it says of the names that are one file.
/// Where it states how it is built for names that are one, and not for those that are, it
/// refuses to be. A target that needs a file by a name that something is still to be given in
/// stays as it is.
pub fn settle(of: Settled) {
    let is_given = |name: &String| parts(name).iter().any(|part| matches!(part, Part::Given(_)));
    if of.needs.iter().any(is_given) {
        return;
    }
    let stated = std::mem::take(of.if_one_file);
    let count = |names: &[String]| {
        let mut count: BTreeMap<String, usize> = BTreeMap::new();
        names.iter().for_each(|name| *count.entry(plain_name(name).to_string()).or_default() += 1);
        count
    };
    let named = count(of.needs);
    let several: BTreeMap<String, usize> = named.iter().filter(|(_, n)| **n > 1).map(|(name, n)| (name.clone(), *n)).collect();
    if several.is_empty() {
        return;
    }
    // Each name that is order-only stands in both lists, so one of the file's names is none
    // where the first holds it more often.
    let last = count(of.order_only);
    let is_order_only = |name: &str| last.get(name).is_some_and(|n| *n == named[name]);
    let mut seen = std::collections::BTreeSet::new();
    of.order_only.retain(|name| is_order_only(plain_name(name)) && seen.insert(plain_name(name).to_string()));
    seen.clear();
    of.needs.retain(|name| seen.insert(plain_name(name).to_string()));
    if stated.is_empty() {
        return;
    }
    let holds = |way: &OneFile| {
        let mut files: BTreeMap<String, usize> = BTreeMap::new();
        way.names.iter().all(|names| {
            let file = plain_name(&names[0]);
            names.iter().all(|name| plain_name(name) == file) && files.insert(file.to_string(), names.len()).is_none()
        }) && files == several
    };
    match stated.into_iter().find(holds) {
        Some(way) => {
            *of.steps = way.steps;
            if way.input.is_some() {
                *of.input = way.input;
            }
        }
        None => {
            let files: Vec<String> = several.into_keys().map(|name| format!("`{name}`")).collect();
            *of.steps = vec![Step::Refused {
                message: format!(
                    "`{}` needs {} by more than one name in this run, and its recipe reads each file it needs once: the \
                     plan does not state what it does then. Give a value that names a file of its own",
                    of.target,
                    files.join(" and ")
                ),
            }];
        }
    }
}

/// The steps `steps` for `what`, a mirror of an import, which an engine makes and which says
/// nothing of names that are one file: refused where some that `names` gives as the plan has
/// them are one as this run does (`bound`) and the steps name one of those.
pub fn told_apart_in(what: &str, steps: Vec<Step>, stated: &[Step], names: &[String], bound: &[String]) -> Vec<Step> {
    let is_named = |name: &String| {
        let as_a_path = super::bind_params(name, &|of| Ok(super::param_path_ref(of))).unwrap_or_else(|_| name.clone());
        super::stems::names_in_steps(stated, name) || super::stems::names_in_steps(stated, &as_a_path)
    };
    let all: Vec<(&String, &String)> = names.iter().zip(bound).collect();
    let before = |n: usize, file: &String| all[..n].iter().find(|(_, other)| *other == file).map(|(name, _)| *name);
    let mut twice = all.iter().enumerate().filter_map(|(n, (name, file))| Some((*name, before(n, file)?, *file)));
    match twice.find(|(name, other, _)| is_named(name) || is_named(other)) {
        Some((name, other, file)) => vec![Step::Refused {
            message: format!(
                "{what} is made from `{other}` and `{name}`, and in this run both are `{file}`, which it needs once: \
                 the plan states its steps for runs where they are two files"
            ),
        }],
        None => steps,
    }
}

/// [`settle`] for `a`, a target of a run or of a name, whichever of the ways it states the run
/// builds it in, and for each of its several rules.
pub fn settle_target(a: &mut ArtefactPlan) {
    let (target, needed) = (a.target.clone(), a.needs.len());
    let of_branches =
        a.branches.iter_mut().map(|b| (&mut b.needs, &mut b.order_only, &mut b.input, &mut b.steps, &mut b.if_one_file));
    let own = (&mut a.needs, &mut a.order_only, &mut a.input, &mut a.steps, &mut a.if_one_file);
    for (needs, order_only, input, steps, if_one_file) in std::iter::once(own).chain(of_branches) {
        settle_rules(&target, steps);
        settle(Settled { target: &target, needs, order_only, input, steps, if_one_file });
    }
    if a.needs.len() != needed {
        a.gaps = a.steps.iter().flat_map(|step| step.gaps()).collect();
    }
}

/// [`settle`] for each of the several rules `steps` holds ([`Step::Rule`]), if any.
fn settle_rules(target: &str, steps: &mut Vec<Step>) {
    if !steps.iter().any(|step| matches!(step, Step::Rule { .. })) {
        return;
    }
    let mut rest = std::mem::take(steps).into_iter().peekable();
    while let Some(mut rule) = rest.next() {
        let mut recipe = Vec::new();
        while let Some(step) = rest.next_if(|step| !matches!(step, Step::Rule { .. })) {
            recipe.push(step);
        }
        if let Step::Rule { needs, order_only, input, if_one_file, .. } = &mut rule {
            settle(Settled { target, needs, order_only, input, steps: &mut recipe, if_one_file });
        }
        steps.push(rule);
        steps.extend(recipe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ways_of(names: &[&str]) -> Vec<Vec<Vec<String>>> {
        ways(&names.iter().map(|name| name.to_string()).collect::<Vec<_>>())
    }

    /// The ways as text: the names of one file with `=` between them.
    fn shown(names: &[&str]) -> Vec<String> {
        let way = |way: Vec<Vec<String>>| way.iter().map(|names| names.join("=")).collect::<Vec<_>>().join(" ");
        ways_of(names).into_iter().map(way).collect()
    }

    #[test]
    fn names_are_one_file_where_some_value_makes_them_one() {
        assert_eq!(shown(&["{param:X}.txt", "b.txt"]), ["{param:X}.txt=b.txt"]);
        assert_eq!(shown(&["{param:X}.txt", "b.tsv", "c/b.owl"]), [""; 0]);
        assert_eq!(shown(&["a.txt", "b.txt"]), [""; 0]);
        assert_eq!(shown(&["{param:X}", "a.txt", "b.owl"]), ["{param:X}=a.txt", "{param:X}=b.owl"]);
        assert_eq!(shown(&["{stem}.txt", "b.txt"]), ["{stem}.txt=b.txt"]);
        // One value makes every name that holds it another, and no value two texts.
        assert_eq!(shown(&["{param:X}.txt", "data/{param:X}.txt"]), [""; 0]);
        assert_eq!(shown(&["{param:X}.a", "b.a", "{param:X}.c", "b.c"]), ["{param:X}.a=b.a {param:X}.c=b.c"]);
        // The folder the build runs in is part of no name.
        assert_eq!(shown(&["{param:D}/a.txt", "a.txt"]), ["{param:D}/a.txt=a.txt"]);
        assert_eq!(shown(&["{param:D}/{stem}.txt", "{stem}.txt"]), ["{param:D}/{stem}.txt={stem}.txt"]);
        let two = shown(&["{param:X}.txt", "{param:Y}.txt", "b.txt"]);
        assert_eq!(two.len(), 4, "{two:?}");
    }

    #[test]
    fn no_more_ways_are_stated_than_are_read() {
        let names: Vec<String> = (0..40).map(|n| format!("{n}.txt")).collect();
        let names: Vec<&str> = ["{param:X}", "{param:Y}"].into_iter().chain(names.iter().map(String::as_str)).collect();
        assert_eq!(ways_of(&names).len(), MOST);
    }

    /// What `target` needs and does once settled.
    fn settled(needs: &[&str], order_only: &[&str], if_one_file: Vec<OneFile>) -> (Vec<String>, Vec<String>, String) {
        let list = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let (mut needs, mut order_only, mut input) = (list(needs), list(order_only), None);
        let mut steps = vec![Step::Refused { message: "its own".into() }];
        let mut if_one_file = if_one_file;
        settle(Settled {
            target: "t",
            needs: &mut needs,
            order_only: &mut order_only,
            input: &mut input,
            steps: &mut steps,
            if_one_file: &mut if_one_file,
        });
        assert!(if_one_file.is_empty());
        let [Step::Refused { message }] = &steps[..] else { panic!("{steps:?}") };
        (needs, order_only, message.clone())
    }

    #[test]
    fn a_target_is_built_by_what_it_says_of_the_names_that_are_one() {
        let way = |names: &[&[&str]], message: &str| OneFile {
            names: names.iter().map(|file| file.iter().map(|name| name.to_string()).collect()).collect(),
            input: None,
            steps: vec![Step::Refused { message: message.into() }],
        };
        let own = |list: &[&str]| list.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let stated = || vec![way(&[&["b", "b"]], "two"), way(&[&["b", "b", "b"]], "three"), way(&[&["b", "c"]], "others")];
        assert_eq!(settled(&["a", "b"], &["b"], stated()), (own(&["a", "b"]), own(&["b"]), "its own".into()));
        assert_eq!(settled(&["b", "a", "b"], &[], stated()), (own(&["b", "a"]), own(&[]), "two".into()));
        assert_eq!(settled(&["b", "b", "b"], &["b"], stated()), (own(&["b"]), own(&[]), "three".into()));
        assert_eq!(settled(&["b", "b"], &["b", "b"], stated()), (own(&["b"]), own(&["b"]), "two".into()));
        assert_eq!(settled(&["c", "c"], &[], Vec::new()), (own(&["c"]), own(&[]), "its own".into()));
        let (_, _, refused) = settled(&["c", "c"], &[], stated());
        assert!(refused.contains("needs `c` by more than one name"), "{refused}");
    }
}
