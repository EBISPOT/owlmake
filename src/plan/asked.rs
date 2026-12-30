//! What a build asks of the run itself: where a variable has its value from, and which targets
//! the run is asked for.
//!
//! `$(origin NAME)` is `command line` in a run that gives `NAME` a value there, `environment` in
//! one whose environment does, and in any other what the configuration makes it: `file` for a
//! variable it gives a value, `undefined` for one nothing does. `$(MAKECMDGOALS)` is the targets a
//! run names. No plan holds either. Each is a parameter of the plan that a run gives its value by
//! what it is, and that no line of a run names: `origin NAME`, whose default is what it is in a run
//! that gives `NAME` no value. A conditional on it is one on any parameter.
//!
//! Where a variable is assigned (`NAME = VALUE`), what the environment of a run holds for it is
//! not read, and its origin says so: `origin NAME =`.
//!
//! What a build does with the targets of a run is, as a rule, to look for one among them:
//! `$(filter clean,$(MAKECMDGOALS))`. That is a parameter too, `goals clean`, so that a run is told
//! by whether it names that one and not by all it names.

use super::Named;

/// The variable that holds the targets a run is asked for.
pub const GOALS: &str = "MAKECMDGOALS";

/// The variable that holds the shell a recipe runs in.
const SHELL: &str = "SHELL";

/// What a parameter that is asked of the run opens with: where a variable has its value from.
const ORIGIN: &str = "origin ";

/// What closes the name of one, where the configuration assigns the variable.
const ASSIGNED: &str = " =";

/// What the names of those open with that are asked of the targets of a run, each with the
/// function of the configuration it is.
const OF_THE_GOALS: [(&str, &str); 3] = [("goals ", "filter"), ("goals but ", "filter-out"), ("goals with ", "findstring")];

/// The parameter that `$(origin name)` is, of a variable that the configuration assigns there or,
/// with not `assigned`, leaves to a run or gives a default.
pub fn origin(name: &str, assigned: bool) -> String {
    format!("{ORIGIN}{name}{}", if assigned { ASSIGNED } else { "" })
}

/// The parameter that the function `function` of the targets of a run is, given `argument`, words
/// in plain text (`filter`, `clean%`). `None` for a function that is none.
pub fn of_the_goals(function: &str, argument: &str) -> Option<String> {
    let (opens, _) = OF_THE_GOALS.into_iter().find(|(_, of)| *of == function)?;
    let words = super::words_of(argument);
    (!words.is_empty()).then(|| format!("{opens}{words}"))
}

/// Whether the parameter `name` is asked of the run, and has no value a run could name.
pub fn is_asked(name: &str) -> bool {
    is_of_the_goals(name) || name.starts_with(ORIGIN)
}

/// Whether the parameter `name` is the targets of a run, or what a function makes of them.
pub fn is_of_the_goals(name: &str) -> bool {
    name == GOALS || function_of(name).is_some()
}

/// Every text that the parameter `name` may be, whose default is `default`, where a build can be
/// told for each: where a variable has its value from, and one target looked for by its name.
pub fn texts(name: &str, default: &str) -> Option<Vec<String>> {
    if let Some(variable) = name.strip_prefix(ORIGIN) {
        let of_the_run: &[&str] = match variable {
            GOALS => &["default", "command line", "environment"],
            SHELL => &["command line", "file"],
            _ if variable.ends_with(ASSIGNED) => &["command line"],
            _ => &["command line", "environment"],
        };
        return Some(std::iter::once(&default).chain(of_the_run).map(|text| text.to_string()).collect());
    }
    let (function, argument) = function_of(name)?;
    let is_one = !argument.contains(['%', ' ']) && function != "filter-out";
    is_one.then(|| vec![String::new(), argument.to_string()])
}

/// The function that the parameter `name` is of the targets of a run, and what it is given.
fn function_of(name: &str) -> Option<(&'static str, &str)> {
    // The longest of the openings, since one is the start of the others.
    let of = OF_THE_GOALS.into_iter().filter_map(|(opens, function)| Some((opens.len(), function, name.strip_prefix(opens)?)));
    of.max_by_key(|(long, ..)| *long).map(|(_, function, argument)| (function, argument))
}

/// What the parameter `name` is in a run that is asked for `goals`, where that is asked of the run
/// and is not its default. `given` is where the run gives the variable of a name its value: on its
/// command line, or in its environment.
pub fn value(name: &str, goals: &[String], given: &dyn Fn(&str) -> Option<Named>) -> Option<String> {
    let found = match (name == GOALS, function_of(name)) {
        (true, _) => goals.join(" "),
        (_, Some((function, argument))) => of_these(function, argument, goals),
        _ => {
            let variable = name.strip_prefix(ORIGIN)?;
            let assigned = variable.strip_suffix(ASSIGNED);
            let from = match given(assigned.unwrap_or(variable)) {
                Some(Named::OnTheCommandLine) => "command line",
                // Make takes the shell from no environment, and calls it its own where there is one.
                Some(Named::InTheEnvironment) if variable == SHELL => "file",
                Some(Named::InTheEnvironment) if assigned.is_none() => "environment",
                // A make has the targets it is asked for as a variable of its own.
                None if variable == GOALS && !goals.is_empty() => "default",
                _ => return None,
            };
            from.to_string()
        }
    };
    (!found.is_empty()).then_some(found)
}

/// What the function `function` makes of `goals`, given `argument`.
fn of_these(function: &str, argument: &str, goals: &[String]) -> String {
    let fits = |goal: &&String| argument.split_whitespace().any(|pattern| super::stem_values::fits(pattern, goal).is_some());
    let among = |are: bool| goals.iter().filter(|goal| fits(goal) == are).map(String::as_str).collect::<Vec<_>>().join(" ");
    match function {
        // One target is there or not, however often a run names it.
        "filter" if !argument.contains(['%', ' ']) && among(true).contains(' ') => argument.to_string(),
        "filter" => among(true),
        "filter-out" => among(false),
        _ if goals.join(" ").contains(argument) => argument.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goals(names: &str) -> Vec<String> {
        names.split_whitespace().map(str::to_string).collect()
    }

    /// As `$(origin NAME)` of GNU Make 4.3 is, for a variable of each kind and each run.
    #[test]
    fn where_a_value_comes_from_is_asked_of_the_run() {
        let runs = [None, Some(Named::OnTheCommandLine), Some(Named::InTheEnvironment)];
        let found = |name: &str, goals: &[String]| runs.map(|by| value(name, goals, &|of| by.filter(|_| of == "V")).unwrap_or_default());
        assert_eq!(found(&origin("V", false), &[]), ["", "command line", "environment"]);
        assert_eq!(found(&origin("V", true), &[]), ["", "command line", ""]);
        assert_eq!(found(&origin("W", false), &[]), ["", "", ""]);
        assert_eq!(found(&origin(GOALS, false), &goals("a")), ["default", "default", "default"]);
        assert!(is_asked("origin V") && is_asked(GOALS) && is_asked("goals but a") && !is_asked("V"));
        assert!(!is_of_the_goals("origin V") && is_of_the_goals("goals a") && is_of_the_goals(GOALS));
    }

    /// Each text a run may give one is among those a build is told for.
    #[test]
    fn every_text_of_a_run_is_known() {
        let texts = |name: &str, default: &str| texts(name, default).map(|texts| texts.join(", ")).unwrap_or_default();
        assert_eq!(texts(&origin("V", false), "file"), "file, command line, environment");
        assert_eq!(texts(&origin("V", true), "file"), "file, command line");
        assert_eq!(texts("goals clean", ""), ", clean");
        assert_eq!((texts("goals but clean", ""), texts("goals a%", ""), texts(GOALS, "")), Default::default());
    }

    #[test]
    fn a_target_is_looked_for_among_those_of_the_run() {
        let given = |function: &str, argument: &str, names: &str| {
            value(&of_the_goals(function, argument).unwrap(), &goals(names), &|_| None).unwrap_or_default()
        };
        assert_eq!(value(GOALS, &goals("a b"), &|_| None).as_deref(), Some("a b"));
        assert_eq!(value(GOALS, &[], &|_| None), None);
        assert_eq!(given("filter", "clean  dist%", "all clean distclean"), "clean distclean");
        assert_eq!(given("filter-out", "clean", "all clean"), "all");
        assert_eq!(given("filter-out", "clean", "clean"), "");
        assert_eq!(given("filter", "clean", "clean clean"), "clean");
        assert_eq!((given("findstring", "clean", "distclean"), given("findstring", "clean", "all")), ("clean".into(), String::new()));
        assert_eq!((of_the_goals("sort", "a"), of_the_goals("filter", " ")), (None, None));
    }
}
