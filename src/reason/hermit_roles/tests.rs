//! The automata, held to those HermiT builds, and what is made of them.
//! `tests/fixtures/hermit-roles/boxes.txt` holds role boxes, each a title line
//! and its axioms, and `automata.txt` beside it what
//! `scripts/gen_hermit_role_automata.sh` had HermiT make of each.

use super::*;

const PREFIXES: [(&str, &str); 3] =
    [("obo:", "http://purl.obolibrary.org/obo/"), ("efo:", "http://www.ebi.ac.uk/efo/"), (":", "http://x/")];

fn fixture(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hermit-roles").join(name);
    std::fs::read_to_string(path).unwrap()
}

fn ontology(axioms: &str) -> Model {
    let prefixes: String = PREFIXES.iter().map(|(name, iri)| format!("Prefix({name}=<{iri}>)\n")).collect();
    crate::api::parse(format!("{prefixes}Ontology(\n{axioms}\n)\n").as_bytes(), crate::io::Format::Functional).unwrap()
}

/// A role as `automata.txt` names it: `-` before an inverse, its IRI shortened.
fn name(names: &RoleNames, role: Role) -> String {
    let iri = &names.iris[role.property()];
    let short = PREFIXES.iter().find_map(|(name, start)| Some(format!("{name}{}", iri.strip_prefix(start)?)));
    format!("{}{}", if role.is_inverse() { "-" } else { "" }, short.unwrap_or_else(|| iri.clone()))
}

/// The minimal deterministic automaton of `automaton`'s words, on one line:
/// `state[*]: label>state …;`, states numbered as they are met from the initial
/// one, the labels of each in order, `*` marking a state a word may end at.
fn on_one_line(automaton: &Automaton, names: &RoleNames) -> String {
    let minimal = automaton.minimal(MOST_STATES).expect("within the limit");
    let mut met = vec![0];
    let mut out = String::new();
    let mut at = 0;
    while at < met.len() {
        let state = met[at];
        out += &format!("{at}{}:", if minimal.terminal[state] { "*" } else { "" });
        let row: BTreeMap<String, usize> =
            minimal.transitions[state].iter().map(|(role, to)| (name(names, *role), *to)).collect();
        for (label, to) in row {
            let number = met.iter().position(|s| *s == to).unwrap_or_else(|| {
                met.push(to);
                met.len() - 1
            });
            out += &format!(" {label}>{number}");
        }
        out += ";";
        at += 1;
    }
    out
}

/// What `automata.txt` says of a role box: a line per role with an automaton,
/// or that the box is not regular.
fn automata_of(axioms: &str) -> Vec<String> {
    let mut names = RoleNames::default();
    let inclusions = role_axioms(&ontology(axioms), &mut names).expect("no empty chain");
    let top = names.role(TOP_PROPERTY);
    let Ok(automata) = role_automata(&inclusions, top) else {
        return vec!["The given property hierarchy is not regular.".to_string()];
    };
    let mut lines: Vec<String> = (0..names.iris.len())
        .flat_map(|n| {
            let role = Role::named(n, &names.iris[n]);
            [role, role.inverse()]
        })
        .filter_map(|role| Some(format!("{}\t{}", name(&names, role), on_one_line(automata.of(role)?, &names))))
        .collect();
    lines.sort();
    lines
}

/// Each role box gets HermiT's automata: the reduced example, EFO's own role
/// box, 36 where HermiT loses a consequence, and 24 with symmetric and
/// equivalent properties and inverses in chains.
#[test]
fn every_role_box_gets_the_automata_hermit_builds() {
    let (boxes, expected) = (fixture("boxes.txt"), fixture("automata.txt"));
    let expected: Vec<&str> = expected.trim_end().split("\n\n").collect();
    let boxes: Vec<&str> = boxes.trim_end().split("\n\n").collect();
    assert_eq!(boxes.len(), expected.len());
    for (role_box, expected) in boxes.into_iter().zip(expected) {
        let (title, axioms) = role_box.split_once('\n').unwrap();
        let mut got = vec![title.to_string()];
        got.extend(automata_of(axioms));
        assert_eq!(got.join("\n"), expected);
    }
}

/// An automaton stated as HermiT assembled it, because making it deterministic
/// would take too many states, entails what the deterministic one does.
#[test]
fn an_automaton_past_the_limit_entails_the_same() {
    let model = ontology(
        "SubObjectPropertyOf(:a :u)
         SubObjectPropertyOf(ObjectPropertyChain(:a :b) :a)
         TransitiveObjectProperty(:b)
         EquivalentClasses(:C ObjectSomeValuesFrom(:u :Z))
         SubClassOf(:M ObjectSomeValuesFrom(:a :Y))
         SubClassOf(:Y ObjectSomeValuesFrom(:b :Z))
         ObjectPropertyDomain(:b :D)
         ObjectPropertyRange(:a :R)
         SubClassOf(:N ObjectAllValuesFrom(:a :Y))
         SubClassOf(:N ObjectSomeValuesFrom(:a :Z))
         EquivalentClasses(:E ObjectSomeValuesFrom(:a ObjectIntersectionOf(:Y :Z)))",
    );
    let ont: SetOntology<ArcStr> = crate::reason::dl::to_arc(&model, crate::reason::Rules::DlSafe);
    let hierarchy = |limit: usize| {
        let compiled = compile_within(&model, &ont, limit).expect("it has complex roles");
        let build = Build::new_arc();
        let class = |name: &str| Ce::Class(build.class(format!("http://x/{name}")));
        let mut pairs = Vec::new();
        for sub in ["C", "M", "Y", "Z", "D", "R", "N", "E"] {
            for sup in ["C", "M", "Y", "Z", "D", "R", "N", "E"] {
                if hermit_rs::reasoner::is_subsumed_by(&compiled, class(sub), class(sup)).unwrap() && sub != sup {
                    pairs.push(format!("{sub} {sup}"));
                }
            }
        }
        pairs
    };
    assert_eq!(hierarchy(MOST_STATES), ["M C", "Y D", "N C", "N E", "E C"]);
    assert_eq!(hierarchy(1), hierarchy(MOST_STATES));
}
