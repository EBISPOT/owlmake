//! Architectural invariants that no type can enforce.
//!
//! These are grep tests, and that is deliberate: each guards something the
//! compiler cannot see. Adding a name to one of these lists is a decision, and
//! the comment beside it must say which category it falls into.

mod scratch;

use std::path::Path;

/// Every `.rs` file under `dir`, recursively.
fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn src_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// **The plan-flow boundary.** `src/odk/` is the only code that may read a
/// `Makefile` or an `<id>-odk.yaml`; it resolves what it finds and writes the
/// consequence into the plan. Everything downstream reads the plan and nothing
/// else — because the whole purpose of owlmake is that a repo can delete both
/// files and still build.
///
/// The type system carries most of this (`crate::build::Repo` holds directories
/// and a `&Plan` and cannot reach an `OdkRepo`), but a string literal cannot be
/// typed, so a new `"Makefile"` or `"-odk.yaml"` outside ingest is caught here.
#[test]
fn only_ingest_names_the_makefile_or_the_odk_yaml() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);

    let mut offenders: Vec<String> = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        // Ingest owns these names, and this test is allowed to spell them.
        if rel.starts_with("odk/") || rel == "odk.rs" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        for (n, line) in text.lines().enumerate() {
            // Comments explain WHY a rule exists and legitimately mention both
            // filenames; only code is a violation.
            let code = line.split("//").next().unwrap_or("");
            if code.contains("\"Makefile\"") || code.contains("-odk.yaml") {
                offenders.push(format!("{rel}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "the Makefile / ODK yaml may only be named inside src/odk/ (ingest). \
         If execution needs to know something, add a plan field — do not reach for the repo.\n{}",
        offenders.join("\n")
    );
}

/// **A message is read by a repository that has only its `owlmake.yaml`.** What
/// holds the plan, executes it and drives a build reports in the plan's own
/// terms: a gap, a coverage line or an error that sends its reader to a Makefile
/// cannot be acted on where there is none. Ingest may say what it found in one;
/// nothing downstream of it may.
#[test]
fn nothing_downstream_of_ingest_sends_its_reader_to_a_makefile() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src.join("plan"), &mut files);
    rust_files(&src.join("build"), &mut files);
    files.push(src.join("cmd/make.rs"));

    let mut offenders: Vec<String> = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("reading {rel}: {e}"));
        for (n, line) in text.lines().enumerate() {
            // Comments may say where a rule came from; only code can print it.
            let code = line.split("//").next().unwrap_or("");
            if code.contains("Makefile") {
                offenders.push(format!("{rel}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a message of the plan, the executor or `om make` names a Makefile. A build that has only \
         its owlmake.yaml reads it too: say what the plan lacks and which key of the file states it.\n{}",
        offenders.join("\n")
    );
}

/// **The names of a listing reach a step only where the step is given
/// names.** A plan repeats an element of a list for each file a pattern names;
/// a text that holds several names is no value a step takes. A reader that
/// took the expanded text of a recipe line and read words out of it by itself
/// would know nothing of that, nor of the listing the words came from. So the
/// model keeps the expanded text to itself: the functions that expand and
/// park a line, and the ones that decide what a parameter in it becomes, are
/// private to `src/odk/makefile.rs`, and the steps read from a line reach a
/// plan only past `names_outside_lists`.
#[test]
fn every_reader_of_a_recipe_line_goes_through_the_one_decision() {
    let text = std::fs::read_to_string(src_root().join("odk/makefile.rs")).unwrap();
    // The model itself, without the modules of tests it is held to.
    let mut model = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("\n#[cfg(test)]\nmod ") {
        model.push_str(&rest[..=at]);
        let tests = &rest[at + 1..];
        rest = &tests[tests.find("\n}\n").map_or(tests.len(), |end| end + 3)..];
    }
    model.push_str(rest);
    let code = model.as_str();
    for private in [
        "fn expand_with(",
        "fn park(",
        "fn park_as(",
        "fn park_line(",
        "fn names_outside_lists(",
        "fn refuse_names_outside_lists(",
        "fn listed_capture(",
        "fn word_parameters_fixed(",
        "fn settle_parameters(",
        "fn at_defaults(",
    ] {
        let declared: Vec<&str> = code.lines().filter(|l| l.contains(private)).collect();
        assert_eq!(declared.len(), 1, "`{private}` is declared once in src/odk/makefile.rs: {declared:?}");
        assert!(
            !declared[0].contains("pub"),
            "`{}` is open to the rest of ingest; a recipe line is read through `recipe_line`, `line_words`, \
             `fixed_line_words`, `engine_words` or `engine_steps`, which say what becomes of a listing and of \
             a parameter in it",
            declared[0].trim()
        );
    }
    // The body of each function of the model, by its name: up to the first
    // line that closes a function or a block of one.
    let mut bodies: Vec<(&str, &str)> = Vec::new();
    let mut rest = code;
    while let Some(at) = rest.find("fn ") {
        let from = &rest[at + 3..];
        let name = from.split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("");
        let end = [from.find("\n    }\n"), from.find("\n}\n")].into_iter().flatten().min().unwrap_or(from.len());
        bodies.push((name, &from[..end]));
        rest = &from[name.len()..];
    }
    let body = |name: &str| bodies.iter().find(|(n, _)| *n == name).map(|(_, b)| *b).unwrap_or_else(|| panic!("no `{name}`"));
    let calling = |call: &str| -> Vec<&str> {
        let mut names: Vec<&str> = bodies.iter().filter(|(_, b)| b.contains(call)).map(|(n, _)| *n).collect();
        names.dedup();
        names
    };
    // A line is parked by the readers the model offers, and by the reading
    // that fixes a parameter standing as a word. One reader takes the address in
    // a line and no more of it, and one asks which parameters its tests read.
    assert_eq!(
        calling(" park("),
        ["park_as", "line_words", "fixed_line_words", "fixed_address_after", "engine_words", "read_in_tests", "engine_steps"],
        "the functions that park a recipe line"
    );
    assert_eq!(
        calling("self.park_as("),
        ["park_line", "word_parameters_fixed"],
        "the functions that park a recipe line with which of its variables the configuration assigns"
    );
    assert_eq!(calling("self.park_line("), ["recipe_line"], "the steps of a target are read by `recipe_line`");
    // What was made of a listing becomes a command the build lists files with
    // in one place, where the steps read from its words hold a name outside a list.
    assert_eq!(calling("Listed::Command)"), ["park_line"], "where a listing is read as a command");
    assert!(
        body("park_line").contains(" names_outside_lists("),
        "`park_line` reads a line again when its steps hold the names of a listing outside a list"
    );
    // The steps of `recipe_line` reach a plan through `carry` alone, and an
    // engine's through `engine_steps`; each refuses names outside a list.
    assert!(
        body("carry").contains("self.refuse_names_outside_lists("),
        "`carry` refuses the names of a listing where a step takes one value"
    );
    assert_eq!(
        calling(" names_outside_lists("),
        ["park_line", "refuse_names_outside_lists", "engine_steps"],
        "where the steps read from a line are asked for names outside a list"
    );
}

/// **The plan a build obeys names every file.** A plan file states a pattern
/// where the build is given each file there is of it; the plan the executor
/// holds has each such element repeated for the files there are, and no
/// pattern left in it. That is done in one place, `odk::resolve`, which every
/// plan handed out of ingest passes (`OdkRepo::plan`, and `OdkRepo::plan_for` and
/// `OdkRepo::plan_from` a run, whose values fill the lists left to it). Which files a pattern
/// names is read there and where a recipe that lists files runs
/// (`Capture::listed`), as the words of a file are that a step is made of
/// (`spec::step_with_words`), and nowhere else: nothing of ingest reads it, so a
/// plan is written the same whatever files there are, and nothing of the
/// executor finds a path the plan does not name.
#[test]
fn a_patterns_files_are_read_where_a_plan_is_resolved_and_where_a_recipe_lists_them() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let rel = |f: &Path| f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
    let lines_with = |needle: &str| -> Vec<String> {
        let mut out = Vec::new();
        for f in &files {
            let text = std::fs::read_to_string(f).unwrap();
            for (n, line) in text.lines().enumerate() {
                if !line.trim_start().starts_with("//") && line.contains(needle) {
                    out.push(format!("{}:{}", rel(f), n + 1));
                }
            }
        }
        out
    };
    let in_file = |sites: &[String]| -> Vec<String> {
        let mut names: Vec<String> = sites.iter().map(|s| s.rsplit_once(':').unwrap().0.to_string()).collect();
        names.sort();
        names.dedup();
        names
    };
    // The reader of a pattern's files, and who asks it.
    let readers = lines_with(".names_under(");
    assert_eq!(
        in_file(&readers),
        ["plan/listing.rs", "plan/step.rs"],
        "which files a pattern names is read where a plan is resolved (`plan::listing::expand`) and where a \
         recipe lists them (`Capture::listed`):\n{}",
        readers.join("\n")
    );
    // A plan with patterns in it stays inside ingest, which reads the makes that the recipes
    // of the repository's other builds start off theirs.
    let symbolic = lines_with("symbolic_plan(");
    assert_eq!(
        in_file(&symbolic),
        ["odk.rs", "odk/elsewhere.rs"],
        "a plan that still holds a pattern is ingest's own; the rest of owlmake asks `OdkRepo::plan`:\n{}",
        symbolic.join("\n")
    );
    let unresolved: Vec<String> =
        lines_with("planner::build(").into_iter().filter(|site| !site.starts_with("odk.rs:")).collect();
    assert!(unresolved.is_empty(), "the planner's plan is resolved by `OdkRepo::plan`:\n{}", unresolved.join("\n"));
    let odk = std::fs::read_to_string(src.join("odk.rs")).unwrap();
    let body = |opening: &str| -> &str {
        let start = odk.find(opening).unwrap_or_else(|| panic!("`{opening}` not found in src/odk.rs"));
        let rest = &odk[start..];
        &rest[..[rest.find("\n    }\n"), rest.find("\n}\n")].into_iter().flatten().min().unwrap_or(rest.len())]
    };
    assert!(
        body("    pub fn plan(&self").contains("self.plan_for(")
            && body("    pub fn plan_for(\n").contains("resolve(&self.symbolic_plan(")
            && body("    pub fn plan_from(\n").contains("resolve(&rules.plan,"),
        "`OdkRepo::plan`, `OdkRepo::plan_for` and `OdkRepo::plan_from` resolve the plan the rules give"
    );
    let resolve = body("\nfn resolve(");
    let (expands, checks) = (resolve.find("listing::expand("), resolve.find("listing::holds_none("));
    assert!(
        expands.is_some() && expands < checks,
        "`odk::resolve` repeats each element for the files its pattern names, then requires that no \
         pattern is left:\n{resolve}"
    );
    // The executor reads the plan it is handed: it states no pattern of its own.
    let mut executor = Vec::new();
    rust_files(&src.join("build"), &mut executor);
    for f in &executor {
        let text = std::fs::read_to_string(f).unwrap();
        let own: Vec<&str> = text
            .lines()
            .filter(|l| !l.trim_start().starts_with("//") && (l.contains("listing::") || l.contains("Each::")))
            .collect();
        assert!(
            own.is_empty(),
            "{} reads a pattern by itself; a build is given names by the plan, and lists files where a \
             recipe does through `Capture::listed`:\n  {}",
            rel(f),
            own.join("\n  ")
        );
    }
}

/// **Determinism.** Same plan plus same run inputs must give the same bytes.
/// An environment variable that changes what a build PRODUCES is therefore a
/// plan field, not an ambient input. Diagnostics — progress, colour, timing,
/// tracing — are fine, and are listed here. So is the one variable a run's
/// own inputs reach a recursive make in.
///
/// `std::env::var` is reachable from anywhere and always will be, which is why
/// this is a test rather than a type.
#[test]
fn no_new_environment_variables_decide_output() {
    // Diagnostic only, but for the two kinds named at the end: they change
    // what is PRINTED, never what is written.
    const ALLOWED: &[&str] = &[
        // Banner-label resolution tracing: the input document's identity at
        // write time and the consultation order of the closure's documents.
        // Diagnostic only — stderr, no output bytes depend on it.
        "OM_BANNER_DEBUG",
        // genid/reification tracing
        "OM_ANON_DEBUG",
        // Prints each statement the RDF/XML and Turtle readers make, in the order they
        // make them, to stderr; what the readers build is unchanged.
        "OM_RDF_TRACE",
        "OM_GENID_DEBUG",
        "OM_GENID_DUPLOG",
        "OM_GENID_ENTITYSTART",
        // Writes the (owner, signature) of each blank-node reuse request that
        // missed while the entity had already allocated a node for that
        // structure. It is what turns a counter drift into a named construct —
        // OBA's nested conjunctions were 5,677 of these.
        "OM_GENID_MISSLOG",
        "OM_GENID_REIF",
        "OM_GENID_REUSED",
        // Counter value at the start of each owning entity — per-entity spend,
        // which localises a drift to the entity that over- or under-allocates.
        "OM_GENID_STARTS",
        // shared_anon population after relax records derived-super sharing.
        "OM_RELAX_DEBUG",
        // shared_anon arity entering each pipeline op — names the op that drops
        // carried document state.
        "OM_PIPE_DEBUG",
        "OM_GENID_REUSELOG",
        "OM_GENID_STARTS",
        "OM_GENID_TRACE",
        "OM_IMPORT_DEBUG",
        "OM_LABEL_DEBUG",
        "OM_MODEL_DEBUG",
        // Prints the hash, bucket and table size behind each `property_value:`
        // clause's place in its frame. Two clauses that differ only in a
        // qualifier tie in the clause comparison and fall to the axiom set's own
        // order, and this is the only way to see which one the model puts first.
        "OM_PV_DEBUG",
        "OM_REIF_DUMP",
        // Traces why `apply_jena_scan_order` declined a query — no `?v a <T>` to
        // drive, an unbound column, no document order for the type. Every use is
        // an `eprintln!`; the ordering decision is the same either way.
        "OM_SCAN_DEBUG",
        "OM_PLAN_DEBUG",
        // progress / resource shaping
        "OWLMAKE_PROGRESS",
        "OWLMAKE_TIMING",
        "OWLMAKE_ANALYZE",
        "OWLMAKE_MEM_FLOOR_GIB",
        "OWLMAKE_WORKERS",
        "OWLMAKE_TIMESTAMPS",
        "OWLMAKE_STACK_GIB",
        "COLUMNS",
        // Traces which classes each subset closure round pulls in, and the
        // axiom that pulled them, to stderr. The closure itself is unchanged.
        "OM_DEBUG_SUBSET",
        // Prints each shared-occurrence node event of the blank-node numbering
        // pass (first allocation, reuse) to stderr; the numbering is unchanged.
        "OM_SUBTREE_DEBUG",
        // Prints the evaluation plan a SPARQL query compiles to, then drops the
        // solutions unread. It reports how a query WILL be run, and changes
        // neither the query nor its results.
        "OWLMAKE_EXPLAIN_SPARQL",
        // Writes the computed extraction seed to a path the caller names, for
        // inspection. It dumps the seed and returns it unchanged, so it cannot
        // alter what the build produces.
        "OM_DUMP_SEED",
        // Saves a COPY of the piped model after each step of a matching target,
        // under the directory OM_DUMP_DIR names, so a pipeline can be inspected
        // step by step. The model that continues down the pipeline is the
        // original, and the dumps land outside the build, so neither switch can
        // reach what the build produces.
        "OM_DUMP_STEPS",
        "OM_DUMP_DIR",
        "NO_COLOR",
        "OWLMAKE_COLOR",
        "TERM",
        // What the make that started this one was given, in the variable make
        // hands it down in: its assignments and its flags, which a recursive
        // make runs under as its own command line. The command line of a run
        // is its input, and this is the same input one process further on.
        "MAKEFLAGS",
        // How this machine reaches the network: the proxies a download goes
        // through. An input of the run that decides the route to a server and
        // never what is asked of it, so no plan holds one and ingest reads none
        // (`a_plan_only_repo_fetches_through_the_runs_proxies`).
        "http_proxy",
        "https_proxy",
        "HTTPS_PROXY",
        "ftp_proxy",
        "FTP_PROXY",
        "all_proxy",
        "ALL_PROXY",
        "no_proxy",
        "NO_PROXY",
        // process environment owlmake passes THROUGH rather than reads
        "PATH",
        "HOME",
        "TMPDIR",
        "ROBOT_PLUGINS_DIRECTORY",
    ];

    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);

    let mut offenders: Vec<String> = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        // `om jq` implements the jq language, which exposes `$ENV`; a user-typed
        // `om jq` sees the user's environment by design. The build path seals it
        // instead — see `crate::build::recipe`.
        if rel == "jq.rs" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for marker in ["env::var(\"", "env::var_os(\""] {
                let Some(at) = code.find(marker) else { continue };
                let rest = &code[at + marker.len()..];
                let Some(end) = rest.find('"') else { continue };
                let name = &rest[..end];
                if !ALLOWED.contains(&name) {
                    offenders.push(format!("{rel}:{}: {name}", n + 1));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "an environment variable that can change what a build produces must be a plan field. \
         If this one is purely diagnostic, add it to ALLOWED \
         with a comment saying so.\n{}",
        offenders.join("\n")
    );
}

/// **One route.** Every HTTP request is sent by `io::net::send`, which finds the
/// proxy each address is reached through. A client made anywhere else goes
/// straight to the server, on a machine that may not be able to.
#[test]
fn every_http_request_is_sent_in_one_place() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut clients = Vec::new();
    for file in &files {
        let rel = file.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let made = ["builder(", "agent(", "request(", "request_url(", "get(", "head(", "post(", "put(", "patch(", "delete("]
                .iter()
                .any(|call| code.contains(&format!("ureq::{call}")));
            if made && rel != "io/net.rs" {
                clients.push(format!("{rel}:{}: {}", n + 1, code.trim()));
            }
        }
    }
    assert!(
        clients.is_empty(),
        "an HTTP request is made outside `io::net::send`, where no proxy is looked for:\n  {}",
        clients.join("\n  ")
    );
}

/// **One reader.** `sssom transform` and the `sssom:` commands run rules of one language
/// (SSSOM/T), which `sssom::typed::rules` reads and runs: what a command adds to it is what
/// its rules make of a mapping (`Making`) and an ontology for them to ask (`Ontology`). A
/// second reader would take a rule another way, or refuse one the first takes, and what is
/// mended in one would stay broken in the other. A reader has to know the functions of the
/// language by their names, so each name of one that no other language here has is written
/// in one file.
#[test]
fn the_rules_of_mapping_sets_are_read_in_one_place() {
    const HOMES: [(&str, &[&str]); 3] = [
        ("sssom/typed/rules.rs", &["set_var", "infer_cardinality", "is_duplicate", "has_extension", "fill_justification"]),
        ("sssom/typed/format.rs", &["list_item", "flatten"]),
        ("sssom/axioms.rs", &["create_axiom", "annots", "annots_uris"]),
    ];
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut met = std::collections::BTreeSet::new();
    let mut elsewhere = Vec::new();
    for file in &files {
        let rel = file.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for (home, names) in HOMES {
                for name in names.iter().filter(|name| code.contains(&format!("\"{name}\""))) {
                    if rel == home {
                        met.insert(*name);
                    } else {
                        elsewhere.push(format!("{rel}:{}: {}", n + 1, code.trim()));
                    }
                }
            }
        }
    }
    assert!(
        elsewhere.is_empty(),
        "a function of the rules of mapping sets is known by name outside the one reader of them:\n  {}",
        elsewhere.join("\n  ")
    );
    let gone: Vec<_> = HOMES.iter().flat_map(|(_, names)| *names).filter(|name| !met.contains(*name)).collect();
    assert!(gone.is_empty(), "this test looks for functions the reader does not have: {gone:?}");
}

/// **Run inputs.** A variable of the environment read by a name that is not
/// written in the source is read by a name something handed over — and the
/// only names a build may be handed are the parameters its plan declares. So
/// there is one such read, in the function that looks a declared parameter up,
/// and anything else that reads the environment by a computed name is a way
/// for a value to reach a build, or a plan, without the plan saying so.
#[test]
fn the_environment_is_read_by_name_only_for_a_declared_parameter() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut reads: Vec<String> = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let lines: Vec<&str> = text.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for marker in ["env::var(", "env::var_os("] {
                let Some(at) = code.find(marker) else { continue };
                if code[at + marker.len()..].starts_with('"') {
                    continue;
                }
                let within = lines[..n].iter().rev().find(|l| l.contains("fn ")).copied().unwrap_or("");
                reads.push(format!("{rel}:{}: in `{}`", n + 1, within.trim()));
            }
        }
    }
    // The key of a service a command calls, under the two names it goes by:
    // a credential of whoever runs the command, which no output holds.
    reads.retain(|r| !(r.starts_with("cmd/embeddings.rs:") && r.contains("fn resolve_api_key(")));
    assert_eq!(
        reads.len(),
        1,
        "reads of the environment by a computed name:\n{}",
        reads.join("\n")
    );
    assert!(
        reads[0].starts_with("cmd/make.rs:") && reads[0].contains("fn parameter_in_environment("),
        "the one read of the environment by a computed name is not the lookup of a declared parameter: {}",
        reads[0]
    );
}

/// **Run inputs.** A plan becomes the plan a build runs in one place, which
/// gives every reference of the plan its value for the run: each parameter,
/// the release version, the clock, the files it reads. A second place that
/// binds some of them hands a build a plan with the rest still references —
/// a step that writes `{param:NAME}` where a value belongs.
#[test]
fn a_plan_is_bound_to_a_run_in_one_place() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut calls: Vec<String> = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        // Where the bindings are defined, and tested one by one.
        if rel == "spec.rs" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let lines: Vec<&str> = text.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for binding in ["bind_version(", "bind_parameters(", "bind_cases(", "bind_run_version("] {
                if code.contains(binding) && !code.contains(&format!("fn {binding}")) {
                    let within = lines[..n].iter().rev().find(|l| l.contains("fn ")).copied().unwrap_or("");
                    calls.push(format!("{rel}:{}: {binding}…) in `{}`", n + 1, within.trim()));
                }
            }
        }
    }
    let elsewhere: Vec<&String> = calls
        .iter()
        .filter(|c| {
            !(c.starts_with("cmd/make.rs:")
                && (c.contains("in `fn bind_run_inputs(") || c.contains("in `fn bind_run_version(")))
        })
        .collect();
    assert!(
        elsewhere.is_empty(),
        "a plan is bound to a run outside `bind_run_inputs`:\n{}",
        elsewhere.iter().map(|c| c.as_str()).collect::<Vec<_>>().join("\n")
    );
    assert_eq!(calls.len(), 4, "the bindings of a run, each made once:\n{}", calls.join("\n"));
}

/// **Honesty.** A QC check that cannot run must fail, never pass quietly. QC
/// targets are ordinary plan targets: their recipes are recorded like any other
/// and run through the same path, so a check that cannot run is a step that
/// fails. A private QC module understands only ODK's variable spellings, so a
/// repo that deviates falls off its edge — and an unconfigurable check there
/// becomes a skip, letting a repo print "all checks passed" having run none of
/// them. This test keeps that module out of the tree.
#[test]
fn there_is_no_second_qc_implementation() {
    let qc = src_root().join("odk/qc.rs");
    assert!(
        !qc.exists(),
        "src/odk/qc.rs is back. QC targets are plan targets: their recipes are recorded like any \
         other and run through the same path. A private reimplementation understands only ODK's \
         variable spellings, so any repo that deviates falls off its edge silently."
    );
}

/// **A plan variable is resolved in ONE place.** A variable the plan records is
/// read by execution to decide where a file goes; resolve it twice and the two
/// readings drift, so half the build writes to the plan's directory and half to
/// the default.
///
/// `TMPDIR` is the case this guards. It names the scratch directory the DOSDP
/// engine writes `all_pattern_terms.txt` and the per-pattern seed files into, and
/// the import-seed rules read them back from wherever the plan says. A second
/// reading that ignored the recorded value put the regenerated files somewhere
/// the cached path never looked, which is a stale seed rather than an error.
/// `Repo::tmp_dir` is the one reading, and this is what keeps it the one.
#[test]
fn the_scratch_directory_is_resolved_once() {
    let build = src_root().join("build/mod.rs");
    let text = std::fs::read_to_string(&build).unwrap();
    let readings: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains("var(\"TMPDIR\")"))
        .map(|(n, l)| (n + 1, l.trim()))
        .collect();
    assert_eq!(
        readings.len(),
        1,
        "`TMPDIR` must be resolved only by `Repo::tmp_dir`; every other site calls \
         that. Found {} readings in build/mod.rs: {:#?}",
        readings.len(),
        readings
    );
    assert!(
        readings[0].1.contains("match") || text.contains("fn tmp_dir"),
        "the one reading must be `Repo::tmp_dir`, not an inline expansion: {:?}",
        readings[0]
    );
}

/// **Every `Step` variant is handled by every step-dispatch loop.** The executor
/// walks a step list in two places — `run_steps`, for prerequisites, and a second
/// loop inside `run_artefact` for the artefact pipeline — and both end in a
/// catch-all that bails. So a variant handled by one and missed by the other
/// compiles cleanly and fails at run time, on whichever repo happens to have a
/// recipe of that shape.
///
/// `Step::Boundary` is the case this guards. It was added to `run_steps` and
/// missed in `run_artefact`, and the result was not a wrong artefact but a hard
/// failure forty minutes into a MONDO build:
/// `internal: uncovered step reached executor: ── new invocation`.
///
/// That is one of three instances of the same shape in a single night — the
/// boundary rule implemented on `Op::Merge` alone, the invalidation of replayed
/// source blocks implemented in `extract` and `remove` but not `filter`, and this
/// — so the guard is worth more than the one variant it names. A rule that holds
/// of a family has to be checked against the family, because the compiler cannot:
/// a catch-all arm satisfies exhaustiveness while handling nothing.
#[test]
fn every_step_variant_reaches_both_dispatch_loops() {
    let step_src = std::fs::read_to_string(src_root().join("plan/step.rs")).unwrap();
    // The `Step` enum's variants, read off its declaration.
    let enum_body = step_src
        .split_once("pub enum Step {")
        .expect("Step enum")
        .1
        .split_once("\n}")
        .expect("end of Step enum")
        .0;
    let variants: Vec<String> = enum_body
        .lines()
        .filter_map(|l| {
            let t = l.trim();
            let name = t.split(['{', '(', ',']).next()?.trim();
            (!name.is_empty()
                && name.chars().next()?.is_ascii_uppercase()
                && name.chars().all(|c| c.is_ascii_alphanumeric()))
            .then(|| name.to_string())
        })
        .collect();
    assert!(variants.len() >= 8, "expected the full Step enum, found {variants:?}");

    let build = std::fs::read_to_string(src_root().join("build/mod.rs")).unwrap();
    // The two loops, split at the second one's opening.
    let (prereq_loop, artefact_loop) = build
        .split_once("fn run_artefact")
        .expect("run_artefact exists in build/mod.rs");

    // `Inert` never reaches a plan (the planner drops it) and `Partial` is always
    // matched alongside `Op`; both are handled, just not by bare name.
    let exempt = ["Inert", "Partial"];
    let mut missing: Vec<String> = Vec::new();
    for v in &variants {
        if exempt.contains(&v.as_str()) {
            continue;
        }
        let pat = format!("Step::{v}");
        // `Op` is matched as `Step::Op(op)`; the shell-shaped variants are routed
        // through the `is_shell_step` guard rather than by name.
        let shell_routed =
            ["Shell", "Jq", "Sssom", "OwlmakeCli", "UnsupportedSubcommand"];
        let in_prereq = prereq_loop.contains(&pat)
            || (shell_routed.contains(&v.as_str()) && prereq_loop.contains("is_shell_step"));
        let in_artefact = artefact_loop.contains(&pat)
            || (shell_routed.contains(&v.as_str()) && artefact_loop.contains("is_shell_step"));
        if !in_prereq || !in_artefact {
            missing.push(format!(
                "Step::{v} (run_steps: {}, run_artefact: {})",
                if in_prereq { "handled" } else { "MISSING" },
                if in_artefact { "handled" } else { "MISSING" },
            ));
        }
    }
    assert!(
        missing.is_empty(),
        "a Step variant is handled by one dispatch loop and not the other. Both end in a \
         catch-all `bail!`, so this compiles and fails at run time on whichever repo has a \
         recipe of that shape:\n  {}",
        missing.join("\n  ")
    );
}

/// **The Python bindings are the CLI's.** `crates/owlmake-py` renders a function
/// per command from `owlmake_cli_spec.json`, which is the command tree the binary
/// parses with (`om __cli-spec`). A command or an option the CLI gains, loses or
/// redescribes without regenerating is one the bindings get wrong, so the
/// checked-in spec must be the binary's, apart from the release number and the
/// `sssom` and `jq` entries the generator writes by hand. Regenerate with
/// `python3 crates/owlmake-py/scripts/generate.py` after `cargo build`.
#[test]
fn the_python_bindings_are_generated_from_this_cli() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_om")).arg("__cli-spec").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let mut live: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/owlmake-py/owlmake_cli_spec.json");
    let text = std::fs::read_to_string(&spec).unwrap();
    let mut committed: serde_json::Value = serde_json::from_str(&text).unwrap();
    let packaged = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/owlmake-py/python/owlmake/_spec.json");
    assert_eq!(std::fs::read_to_string(&packaged).unwrap(), text, "_spec.json is not the checked-in spec");
    for key in ["version", "sssom", "jq"] {
        live.as_object_mut().unwrap().remove(key);
        committed.as_object_mut().unwrap().remove(key);
    }
    assert!(
        live == committed,
        "crates/owlmake-py is not generated from this CLI: run `python3 crates/owlmake-py/scripts/generate.py`"
    );
}

/// **SPARQL reaches the engine through one module.** owlmake does not hand a
/// query's text to oxigraph as it is: `crate::sparql` prepares the text (the
/// aggregate coercions) and evaluates `REGEX` and `REPLACE` itself
/// (`src/sparql/patterns.rs`), routing each call in the parsed query to its
/// own function before the engine sees it. Code that evaluated
/// SPARQL through oxigraph directly would read the same query differently, and
/// nothing would fail: a replacement such as `"$1level$2"` would quietly come
/// out as the engine reads it.
///
/// So outside `src/sparql.rs` and `src/sparql/`, no code names
/// `SparqlEvaluator`, and no file that uses oxigraph calls a `query` or
/// `update` method.
#[test]
fn sparql_reaches_the_engine_through_one_module() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut offenders: Vec<String> = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        if rel == "sparql.rs" || rel.starts_with("sparql/") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        // Code only, with every space taken out, so that a call split over two
        // lines (`store\n    .update(`) reads as one.
        let code: String = text
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect::<String>()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if code.contains("SparqlEvaluator") {
            offenders.push(format!("{rel}: names SparqlEvaluator"));
        }
        if code.contains("oxigraph::") {
            for call in [".query(", ".query_opt(", ".update(", ".update_opt("] {
                if code.contains(call) {
                    offenders.push(format!("{rel}: calls `{call}` and uses oxigraph"));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "SPARQL is evaluated through `crate::sparql` (`PreparedQuery::parse`, `update`, `Queryable`), \
         which prepares its text and evaluates `REGEX` and `REPLACE`:\n{}",
        offenders.join("\n")
    );
}

/// **Writing a plan starts no process.** A plan stands in for the build
/// configuration: a build from it runs each command when the build needs it,
/// so ingest runs none. Where the plan's own shape depends on an answer (a
/// target's name, a prerequisite list, a conditional, a path a step names),
/// `src/odk/gate.rs` gives the only answers there are — a listing of files
/// read as the patterns it lists, the digest of the configuration file — and
/// asking takes a `gate::Structural`, which only the gate's own constructors
/// make.
///
/// The type carries the reason. What it cannot carry is that nothing under
/// `src/odk` starts a process, by `std::process` or through the executor's
/// own runners, nor reads which files a pattern names, so that is checked
/// here.
#[test]
fn ingest_starts_no_process() {
    let src = src_root();
    let mut files = vec![src.join("odk.rs")];
    rust_files(&src.join("odk"), &mut files);
    // How a process gets started: the standard library's, and the functions
    // the executor runs a step's command line with.
    const STARTERS: [&str; 11] = [
        "process::Command",
        "Command::new",
        "capture_command(",
        "run_step_command(",
        "run_line(",
        "run_owlmake_args(",
        "run_tool(",
        "run_shell(",
        "step_shell(",
        "shell_test(",
        "libc::system",
    ];
    let mut offenders = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") {
                continue;
            }
            if STARTERS.iter().any(|s| code.contains(s)) {
                offenders.push(format!("{}:{}: {}", file.strip_prefix(&src).unwrap().display(), n + 1, code));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "ingest starts a process. A command the build configuration names is run by the build, from \
         the plan; where the plan's shape depends on an answer, `src/odk/gate.rs` reads it off the \
         repository or the plan is refused:\n  {}",
        offenders.join("\n  ")
    );

    // Every answer the gate gives asks for the reason, and only the gate makes one.
    let gate = src.join("odk/gate.rs");
    let gate_text = std::fs::read_to_string(&gate).unwrap();
    let answers: Vec<&str> =
        gate_text.lines().filter(|l| l.starts_with("pub(crate) fn ") || l.starts_with("fn ")).collect();
    assert!(answers.len() >= 2, "the gate's own functions were not found");
    for answer in answers {
        assert!(
            answer.contains("why: &Structural"),
            "a function of the gate answers without being told what the answer decides: {answer}"
        );
    }
    for file in files.iter().filter(|f| **f != gate) {
        let text = std::fs::read_to_string(file).unwrap();
        assert!(
            !text.contains("Structural {"),
            "{} makes a `gate::Structural` of its own; the gate's constructors are the reasons there are",
            file.display()
        );
        // Which files a pattern names is not read while a plan is written.
        let reads: Vec<&str> = text
            .lines()
            .filter(|l| !l.trim_start().starts_with("//") && l.contains(".names_under("))
            .collect();
        assert!(
            reads.is_empty(),
            "{} reads which files a pattern names; a plan being written holds one stand-in for them              (`plan::listing`), and the files are read when the plan is resolved:
  {}",
            file.display(),
            reads.join("
  ")
        );
    }
    // A directory read under ingest finds files by a convention of the
    // standard build — the configuration file, the edit file, the workflow
    // files and the scripts that run its make — or the directories a pattern rule
    // starts a build in, each of which has a configuration of its own to write the
    // plan of, and is none of a configuration's listings.
    // Each file has as many as it has: one more is a new way for a plan to take
    // what a directory holds, and a plan takes that by stating the pattern.
    const DIRECTORY_READS: [(&str, usize); 4] =
        [("odk.rs", 4), ("odk/elsewhere.rs", 1), ("odk/lines.rs", 1), ("odk/workflows.rs", 2)];
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let reads =
            text.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains("read_dir(")).count();
        let name = file.strip_prefix(&src).unwrap().to_string_lossy().into_owned();
        let allowed = DIRECTORY_READS.iter().find(|(f, _)| *f == name).map_or(0, |(_, n)| *n);
        assert_eq!(
            reads, allowed,
            "{name} reads {reads} director(ies) itself, and {allowed} are the standard build's conventions. A \
             plan that takes what a directory holds states the pattern (`plan::listing`), and the files \
             are read when the plan is resolved"
        );
    }
}

/// **Writing a plan reads the build configuration, and no data.** What a file
/// holds, and whether it is there, is data: the build reads it when it runs.
/// A plan that took it while it was written changes when a curator edits a
/// list or adds a file, and a build from it does what the tree held that day.
/// So ingest reads the configuration — the Makefile and what it includes, the
/// configuration file, the repository's `owlmake.yaml`, the workflows and the
/// wrapper that name the releases it is built with, the scripts and workflows
/// that run its make with values of their own, the configuration's digest
/// through the gate — and where the repository and its build files are, and a
/// path the build reads is named in the plan and read by the build.
///
/// No type tells a reading of the configuration from a reading of data, so
/// every reading of the tree under ingest is counted, outside the tests at the
/// end of each file: of what a file holds (`fs::read`, `read_to_string`,
/// `File::open`, `io::load`, `io::imports_named_in`, `load_catalog`) and of
/// whether a path is there (`exists`, `is_file`, `is_dir`, `metadata`,
/// `canonicalize`). Each file has as many as it has. One more is a reading to
/// justify, and data is a path the plan names.
#[test]
fn ingest_reads_of_the_tree_are_counted() {
    const READINGS: [&str; 12] = [
        "fs::read(",
        "read_to_string(",
        "File::open(",
        "io::load(",
        "io::imports_named_in(",
        "load_catalog(",
        ".exists()",
        ".is_file()",
        ".is_dir()",
        "metadata(",
        "canonicalize(",
        "try_exists(",
    ];
    const COUNTED: [(&str, usize); 9] = [
        // Where the repository, its configuration and its plan file are; the
        // configuration; a seeded ontology's IRI.
        ("odk.rs", 20),
        // Which directory a build runs in, and whether one a recipe starts a make in has a
        // configuration of its own; where the top of the checkout is, and which folders up to
        // it have a configuration, whose recipes may start a make for this one; and which of the
        // files a make names is not there, for a message.
        ("odk/elsewhere.rs", 6),
        // The configuration file's digest.
        ("odk/gate.rs", 1),
        // The scripts and the workflows, for the values they give a make.
        ("odk/lines.rs", 2),
        // The Makefile.
        ("odk/makefile.rs", 1),
        // The files it includes, and whether one named under `$(wildcard …)` is there. And
        // whether a file is there that a pattern rule would make one of those from: the
        // configuration is refused then, and says the same otherwise.
        ("odk/makefile/included.rs", 3),
        ("odk/planner.rs", 4),
        // `update_repo`, which writes the repository's files, reads them first, and
        // each component to tell a placeholder. Under the `odk-1.5` standard build it asks
        // whether there is a catalog, which it writes only where there is none.
        ("odk/update.rs", 8),
        // The workflows and the wrapper that name the releases a build runs.
        ("odk/workflows.rs", 3),
    ];
    let src = src_root();
    let mut files = vec![src.join("odk.rs")];
    rust_files(&src.join("odk"), &mut files);
    let mut wrong = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let readings: usize = text
            .lines()
            .take_while(|l| !l.starts_with("#[cfg(test)]"))
            .filter(|l| !l.trim_start().starts_with("//"))
            .map(|l| READINGS.iter().map(|r| l.matches(r).count()).sum::<usize>())
            .sum();
        let name = file.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        let counted = COUNTED.iter().find(|(f, _)| *f == name).map_or(0, |(_, n)| *n);
        if readings != counted {
            wrong.push(format!("{name}: {readings} reading(s) of the tree, {counted} counted"));
        }
    }
    assert!(
        wrong.is_empty(),
        "ingest reads the tree in places nobody has counted. A plan is written from the build \
         configuration; what the build reads is a path the plan names, read when the build runs:\n  {}",
        wrong.join("\n  ")
    );
}

/// **A step's shell is started in one place.** A command line of a step — a
/// recipe line, a captured command, the test of a branch — is run by `sh`, and
/// the shell `build::recipe::step_shell` makes is the one that has owlmake's
/// commands under the names a line and the scripts it starts call them by: the
/// ontology command under any path, the shim directory first on its `PATH`,
/// the run's assignments in its environment. A shell started anywhere else has
/// the machine's programs under those names, and a build would run them.
#[test]
fn a_steps_shell_is_started_in_one_place() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut shells = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") || !programs_started(code).iter().any(|p| names_a_shell(p)) {
                continue;
            }
            let within = lines[..n].iter().rev().find(|l| l.contains("fn ")).copied().unwrap_or("").trim();
            shells.push(format!("{}:{}: in `{within}`", file.strip_prefix(&src).unwrap().display(), n + 1));
        }
    }
    assert!(
        shells.len() == 1 && shells[0].starts_with("build/recipe.rs:") && shells[0].contains("in `fn step_shell("),
        "a shell is started outside `build::recipe::step_shell`, where the programs a command line \
         names are the machine's and not owlmake's:\n  {}",
        shells.join("\n  ")
    );
}

/// **Owlmake is told of every program a step starts.** A program called `robot` or `owltools` is
/// owlmake's however a step reaches it, and a script reaches one by ways its text does not
/// show. A step's shell therefore runs where the system says what is started
/// (`build::started::StepShell`), and that is the one place a process is started in, but for
/// two that no recipe has a word in: an owlmake command, which is started by the path of this
/// binary, and the clock that dates an output.
#[test]
fn a_process_is_started_where_owlmake_is_told_what_it_starts() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut places = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut in_tests = false;
        for (n, line) in lines.iter().enumerate() {
            in_tests = *line == "#[cfg(test)]" || in_tests && *line != "}";
            let code = line.split("//").next().filter(|_| !in_tests).unwrap_or("");
            // A process is started by one of these of a `Command`. What a `Response` or a
            // shell of a step has under the name is no process.
            let starts = [".spawn()", ".status()", ".output()"].iter().any(|starts| code.contains(starts));
            let is_a_process = !["resp.", "answer.", "shell.status()", "shell.output()", "?.status()"].iter().any(|other| code.contains(other));
            if starts && is_a_process {
                let within = lines[..n].iter().rev().find_map(|line| line.trim_start().split_once("fn ")).map_or("", |(_, name)| name);
                places.push(format!("{} in {}", file.strip_prefix(&src).unwrap().display(), within.split(['(', '<']).next().unwrap()));
            }
        }
    }
    places.sort();
    let expected = [
        "build/started.rs in run",
        "build/unfinished.rs in status",
        "build/watch.rs in tells",
        "cmd/reason.rs in log_stamp",
    ];
    assert_eq!(places, expected, "a process is started where owlmake may not be told of what it starts");
    // Every process and thread of a step is one more to be told of.
    let watch = std::fs::read_to_string(src.join("build/watch.rs")).unwrap();
    for made in ["TRACEFORK", "TRACEVFORK", "TRACECLONE", "TRACEEXEC"] {
        assert!(watch.contains(&format!("libc::PTRACE_O_{made}")), "{made}");
    }
    let of_a_step = std::fs::read_to_string(src.join("build/recipe.rs")).unwrap();
    assert_eq!(of_a_step.matches("unfinished::status(").count(), 1, "`run_tool` alone starts an owlmake command");
}

/// The program each `Command::new(…)` of a line starts, as the source names it.
fn programs_started(line: &str) -> Vec<&str> {
    line.match_indices("Command::new(").filter_map(|(at, call)| line[at + call.len()..].split(')').next()).collect()
}

/// Whether the source names a shell so: as the one a build's lines run in, or by its
/// name or a path.
fn names_a_shell(program: &str) -> bool {
    let name = program.trim_matches('"').rsplit('/').next().unwrap_or("");
    matches!(program, "SHELL" | "shell") || matches!(name, "sh" | "bash" | "dash" | "zsh")
}

/// **No process is started by copying this one.** Each thread of a build reserves
/// gigabytes for its stack, and a system refuses to copy a process that has a
/// mapping larger than its memory, as stacks beside each other can be. The standard
/// library copies the process where a command has something to do between the copy
/// and the program (`pre_exec`, another user or group), and where its program is a
/// bare name while its environment is changed, since that name is then looked up on
/// the `PATH` it is given. A program named by its path is started without a copy,
/// and so is a bare name with the environment as it is.
#[test]
fn no_process_is_started_by_copying_this_one() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let (mut started, mut copied) = (0, Vec::new());
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let place = |n: usize| format!("{}:{}: {}", file.strip_prefix(&src).unwrap().display(), n + 1, lines[n].trim());
        for (n, line) in lines.iter().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            // This process may become a program (`exec`), which starts none.
            let extended = code.contains("CommandExt") && !text.contains(").exec();");
            if extended || [".pre_exec(", "libc::fork"].iter().any(|copies| code.contains(copies)) {
                copied.push(place(n));
            }
            if code.contains(").exec();") {
                continue;
            }
            for program in programs_started(code) {
                started += 1;
                // The function that starts it, down to the brace that closes it.
                let indent = |l: &str| l.len() - l.trim_start().len();
                let head = (0..n).rev().find(|&i| lines[i].contains("fn ") && indent(lines[i]) < indent(line)).unwrap_or(0);
                let tail = (n..lines.len()).find(|&i| lines[i].trim() == "}" && indent(lines[i]) == indent(lines[head]));
                let body = lines[head..tail.unwrap_or(lines.len())].join("\n");
                let environment_changed = [".env(", ".envs(", ".env_clear("].iter().any(|changes| body.contains(changes));
                // Named by a literal, by a constant of the file, `exe`: this binary, by its path,
                // or `shell`: the one a build's lines run in, by its path or the one it is found at.
                let found = program == "shell"
                    && body.contains("[] => (PathBuf::from(SHELL),")
                    && body.contains("(program_on(")
                    && text.contains("const SHELL: &str = \"/");
                let constant = format!("const {program}: &str = \"");
                assert!(program.starts_with('"') || program == "exe" || found || text.contains(&constant), "what program is it? {}", place(n));
                let by_path = program == "exe" || found || program.starts_with("\"/") || text.contains(&format!("{constant}/"));
                if environment_changed && !by_path {
                    copied.push(place(n));
                }
            }
        }
    }
    assert!(started >= 3, "{started} processes are started in `src`: this looks for them the wrong way");
    assert!(copied.is_empty(), "started by copying this process; name the program by its path:\n  {}", copied.join("\n  "));
}

/// **What a step's processes are given.** A process a step starts has the
/// variables the plan exports in its environment and the run's assignments over
/// them: `Repo::with_what_the_run_gives` puts the two together, and `Repo::environment`
/// is what a step asks for. A command whose output the build takes has less in some builds,
/// and `Repo::captured` is the one place that says so and runs one. A step that starts a
/// process with an environment made anywhere else would leave out what the build exports,
/// and say nothing.
#[test]
fn a_process_a_step_starts_is_given_what_the_plan_exports() {
    let mut files = Vec::new();
    rust_files(&src_root().join("build"), &mut files);
    let mut places = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        // What the file's own tests start is no step's.
        let lines: Vec<&str> = text.lines().take_while(|line| *line != "#[cfg(test)]").collect();
        for (n, line) in lines.iter().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let found = ["recipe::Environment {", "recipe::capture_command("].into_iter().find(|made| code.contains(made));
            let Some(found) = found.filter(|_| !code.trim_start().starts_with(") ->")) else { continue };
            let within = lines[..n].iter().rev().find_map(|line| line.trim_start().strip_prefix("fn ")).unwrap_or("");
            places.push(format!("{found} in {}", within.split('(').next().unwrap_or("")));
        }
    }
    places.sort();
    let expected = [
        "recipe::Environment { in captured",
        "recipe::Environment { in with_what_the_run_gives",
        "recipe::capture_command( in captured",
    ];
    assert_eq!(places, expected, "an environment is made, or a command run for what it prints, in another place");
}

/// **A file the build dates "now" is dated by `date_now`.** The clock a program reads is
/// finer than the one the system dates files with and runs ahead of it, so a file given the
/// program's time can be newer than one written after it, and what is made from it at once
/// is made again by the next build.
#[test]
fn a_file_is_dated_now_in_one_place() {
    let mut files = Vec::new();
    rust_files(&src_root().join("build"), &mut files);
    let mut dated = Vec::new();
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        for (n, line) in std::fs::read_to_string(&file).unwrap().lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if (code.contains("set_modified(") || code.contains("set_times(")) && name != "recipe.rs" {
                dated.push(format!("{name}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(dated.is_empty(), "call `recipe::date_now`, or `set_file_mtime` for a time that is given:\n{}", dated.join("\n"));
}

/// **A dry run is the build's own walk.** `om make -n` prints a recipe where a build
/// would carry it out and takes its target for made, so a question whether a file is
/// there or how old it is has two answers: the disk's, and that of what the run has
/// said it would make. What decides which recipes run asks [`Repo::there`],
/// [`Repo::is_file`] and [`Repo::modified`], which know both.
///
/// The functions named here ask the disk itself, because they run only once a recipe is
/// being carried out or a file is being read, which a dry run never comes to. One that
/// decides what is built does not belong among them.
#[test]
fn the_walk_of_a_build_asks_after_files_in_one_way() {
    const CARRIES_OUT_A_RECIPE: [&str; 21] = [
        "build_seed",
        "cached_module",
        "edit_file",
        "eval_condition",
        "import_closure",
        "install_staged_mirror",
        "leave_also_at",
        "other_src",
        "read_catalog",
        "resolve_import",
        "resolve_published_targets",
        "resolve_published_token",
        "resolve_term_files",
        "run_cli_robot_step",
        "run_file_op",
        "run_mirror_pipeline",
        "run_shell_step_in_pipeline",
        "run_shell_step_of",
        "surface_produced",
        "sweep_transients",
        "write_sharded_merged_import",
    ];
    let text = std::fs::read_to_string(src_root().join("build/mod.rs")).unwrap();
    let code = &text[..text.find("\n#[cfg(test)]\nmod ").unwrap_or(text.len())];
    let mut function = String::new();
    let mut asks: std::collections::BTreeMap<String, usize> = Default::default();
    for (n, line) in code.lines().enumerate() {
        let line = line.split("//").next().unwrap_or("");
        let indent = line.len() - line.trim_start().len();
        if let Some(at) = line.find("fn ").filter(|_| indent <= 4 && !line.trim_start().starts_with("let ")) {
            function = line[at + 3..].split(['(', '<']).next().unwrap().to_string();
        }
        let asked = [".exists()", ".is_file()", ".is_dir()", "fs::metadata(", "symlink_metadata("];
        if asked.iter().any(|ask| line.contains(ask)) {
            asks.entry(function.clone()).or_insert(n + 1);
        }
    }
    let idle: Vec<_> = CARRIES_OUT_A_RECIPE.iter().filter(|function| !asks.contains_key(**function)).collect();
    assert!(idle.is_empty(), "named in this test and asking nothing of the disk: {idle:?}");
    let new: Vec<String> = asks
        .iter()
        .filter(|(function, _)| !CARRIES_OUT_A_RECIPE.contains(&function.as_str()))
        .map(|(function, line)| format!("  {function} (src/build/mod.rs:{line})"))
        .collect();
    assert!(
        new.is_empty(),
        "these ask the disk after a file, where a dry run holds what it has said it would make: ask \
         `repo.there`, `repo.is_file` or `repo.modified`, or, where the function runs only as a recipe \
         is carried out, name it in this test:\n{}",
        new.join("\n")
    );
    let gone: Vec<&&str> = CARRIES_OUT_A_RECIPE.iter().filter(|f| !asks.contains_key(**f)).collect();
    assert!(gone.is_empty(), "these no longer ask the disk after a file: {gone:?}");
}

/// Under `pipefail` a pipeline fails when a command of it does, and one whose reader
/// closes it early (`head`, `grep -q`) is a command that may be writing yet: it fails
/// or not as the two are scheduled. A script that sets `pipefail` reads each pipeline
/// to its end (`sed -n 1p`).
#[test]
fn a_script_under_pipefail_reads_each_pipeline_to_its_end() {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
    let closes_early = |command: &str| {
        let mut words = command.split_whitespace();
        match words.next() {
            Some("head") => true,
            Some("grep") => words.take_while(|w| w.starts_with('-')).any(|w| !w.starts_with("--") && w.contains('q')),
            _ => false,
        }
    };
    let mut read = 0;
    let mut early: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&scripts).unwrap().flatten() {
        let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
        if !text.lines().any(|line| line.starts_with("set ") && line.contains("pipefail")) {
            continue;
        }
        read += 1;
        for (n, line) in text.lines().enumerate().filter(|(_, line)| !line.trim_start().starts_with('#')) {
            if line.replace("||", " ").split('|').skip(1).any(closes_early) {
                early.push(format!("  scripts/{}:{}: {}", entry.file_name().to_string_lossy(), n + 1, line.trim()));
            }
        }
    }
    assert!(read > 0, "no script sets pipefail");
    assert!(early.is_empty(), "these close a pipeline before its end:\n{}", early.join("\n"));
}

/// A test keeps its working files in the folder `scratch::dir` gives it, which goes
/// when the test ends, passed or failed. One that names the system's temporary
/// directory itself leaves there what it does not come to remove.
#[test]
fn a_test_makes_its_working_files_in_a_folder_of_its_own() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("tests"), &mut files);
    let in_src = files.len();
    rust_files(&src_root(), &mut files);
    let mut elsewhere: Vec<String> = Vec::new();
    for (at, file) in files.iter().enumerate() {
        let name = file.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        if ["tests/scratch/mod.rs", "tests/architecture.rs"].contains(&name.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(file).unwrap();
        // In src/, the tests are the module that ends the file.
        let tests = if at < in_src { Some(0) } else { text.find("\n#[cfg(test)]\nmod ") };
        let Some(tests) = tests else { continue };
        let before = text[..tests].lines().count();
        for (n, line) in text[tests..].lines().enumerate() {
            if line.split("//").next().unwrap_or("").contains("temp_dir()") {
                elsewhere.push(format!("  {name}:{}: {}", before + n + 1, line.trim()));
            }
        }
    }
    assert!(elsewhere.is_empty(), "take the folder from `scratch::dir()` here:\n{}", elsewhere.join("\n"));
}

/// The repository holds what is named here at its top and nothing else. A test that
/// writes into the directory it runs in leaves a file there, which `git add -A` takes
/// with the change.
#[test]
fn the_repository_holds_no_stray_file() {
    const AT_THE_TOP: &[&str] = &[
        ".cargo",
        ".dockerignore",
        ".gitattributes",
        ".github",
        ".gitignore",
        "CLAUDE.md",
        "Cargo.lock",
        "Cargo.toml",
        "Dockerfile",
        "LICENSE",
        "README.md",
        "crates",
        "deps",
        "docs",
        "measurements",
        "rust-toolchain.toml",
        "scripts",
        "src",
        "tests",
    ];
    let listed = std::process::Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("git lists the files of the repository");
    assert!(listed.status.success(), "git ls-files: {}", String::from_utf8_lossy(&listed.stderr));
    let files = String::from_utf8_lossy(&listed.stdout).into_owned();
    assert!(files.split('\0').any(|file| file == "Cargo.toml"), "git lists none of the repository's files");
    let stray: Vec<&str> = files
        .split('\0')
        .filter(|file| !file.is_empty() && !AT_THE_TOP.contains(&file.split('/').next().unwrap_or(file)))
        .collect();
    assert!(
        stray.is_empty(),
        "tracked, and in none of the repository's own entries: remove them, or name the entry in this test:\n  {}",
        stray.join("\n  ")
    );
}

/// **A plan is planned on a copy.** The planner notes what it finds in the resolution of the
/// configuration it plans, and other resolutions of the same configuration read some of that.
/// A repository is planned on a copy of what was read of it, so that nothing one planning notes
/// is there for the next. A copy of a cell behind an `Rc` is the same cell, so what the
/// resolutions have in common is a `Shared`, whose copy is a cell of its own.
#[test]
fn a_copy_of_a_configuration_shares_no_cell_with_it() {
    let text = std::fs::read_to_string(src_root().join("odk/makefile.rs")).unwrap();
    let (_, model) = text.split_once("pub struct MakeModel {").expect("the model of a configuration");
    let fields = model.split("\n}\n").next().unwrap();
    let code = || fields.lines().filter(|line| !line.trim_start().starts_with("//"));
    let offenders: Vec<&str> = code().filter(|line| line.contains("Rc<") || line.contains("Arc<") || line.contains('&')).collect();
    assert!(code().any(|line| line.contains(": Shared<")), "no field of `MakeModel` is a `Shared`");
    assert!(offenders.is_empty(), "a copy of a `MakeModel` shares these with it (use `Shared`):\n{}", offenders.join("\n"));
}

/// The names a program goes by that owlmake answers: those its command line takes ahead of
/// its own commands, those a recipe's first word is read as, and those of its commands that
/// a program of the ODK's image has too (`scripts/gen_odk_mapping_fixture.sh`).
fn programs_owlmake_answers() -> std::collections::BTreeSet<String> {
    let source = |file: &str| std::fs::read_to_string(src_root().join(file)).unwrap();
    let between = |text: String, from: &str, to: &str| {
        let start = text.find(from).unwrap_or_else(|| panic!("`{from}` is in none of the code"));
        let end = text[start..].find(to).map_or(text.len(), |end| start + end);
        text[start..end].to_string()
    };
    let quoted = |text: &str, patterns: &[&str]| -> Vec<String> {
        let patterns = patterns.iter().flat_map(|pattern| text.match_indices(pattern).map(|(at, _)| at + pattern.len()));
        patterns.map(|at| text[at..].split('"').next().unwrap().trim_start_matches('/').to_string()).collect()
    };
    let answered = between(source("cli.rs"), "pub fn run_argv(", "\n}\n");
    let mut names = quoted(&answered, &["Some(\""]);
    let first_words = source("odk/robot.rs");
    names.extend(quoted(&first_words, &["toks[0] == \"", "toks[0].ends_with(\""]));
    names.extend(quoted(&between(first_words, "fn is_make(", "\n}\n"), &["matches!(tok, \"", " | \"", "ends_with(\""]));
    let spec = std::process::Command::new(env!("CARGO_BIN_EXE_om")).arg("__cli-spec").output().unwrap();
    let spec: serde_json::Value = serde_json::from_slice(&spec.stdout).unwrap();
    let programs = include_str!("fixtures/odk-mapping/odk-1.7/programs.txt");
    let of_a_command = spec["commands"].as_array().unwrap().iter().flat_map(|command| {
        let aliases = command["aliases"].as_array().into_iter().flatten();
        std::iter::once(&command["name"]).chain(aliases).map(|name| name.as_str().unwrap().to_string())
    });
    names.extend(of_a_command.filter(|name| programs.lines().any(|program| program == name)));
    // Commands of `om` for an ontology, with the names of programs for text, and the wrapper
    // of a repository, which is no program but a file of it.
    const ANOTHER_THING: &[&str] = &["diff", "expand", "test", "run.sh"];
    names.retain(|name| !name.starts_with("__") && !ANOTHER_THING.contains(&name.as_str()));
    names.into_iter().collect()
}

/// **A program owlmake answers is owlmake's however a recipe starts it.** A line that is one
/// command names its program where owlmake reads it. A loop, a script, `sh -c`, `xargs` and
/// a pipe have it started by a shell or by another program, which look it up on their
/// `PATH`: on a machine with none of the ODK's programs, a name that is not served there
/// (`build::recipe::PROGRAMS`) is `command not found`.
#[test]
#[cfg(unix)]
fn a_program_owlmake_answers_is_found_by_whatever_starts_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch::dir().join("programs");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // The machine has a shell and `xargs`, and no other program.
    let of_the_machine = |name: &str| {
        let folders = std::env::var_os("PATH").unwrap();
        std::env::split_paths(&folders).map(|folder| folder.join(name)).find(|program| program.is_file()).unwrap()
    };
    for name in ["sh", "xargs"] {
        std::os::unix::fs::symlink(of_the_machine(name), bin.join(name)).unwrap();
    }
    // An `om` that says what it is given.
    let om = dir.join("om");
    std::fs::write(&om, "#!/bin/sh\necho \"om $*\"\n").unwrap();
    std::fs::set_permissions(&om, std::fs::Permissions::from_mode(0o755)).unwrap();
    let environment = owlmake::build::recipe::Environment {
        variables: vec![("PATH".to_string(), Some(bin.display().to_string()))],
        ..Default::default()
    };
    let names = programs_owlmake_answers();
    for known in ["robot", "babelon", "gmake", "sssom", "sed", "curl", "dicer-cli", "update_repo"] {
        assert!(names.contains(known), "`{known}` is not among the names read from the code: {names:?}");
    }
    let mut not_found = Vec::new();
    for name in &names {
        std::fs::write(dir.join("script.sh"), format!("{name} given\n")).unwrap();
        for (starts_it, line) in [
            ("a loop", format!("for f in 1; do {name} given; done > out.txt")),
            ("a script", "sh script.sh > out.txt".to_string()),
            ("sh -c", format!("sh -c '{name} given' > out.txt")),
            ("xargs", format!("echo given | xargs {name} > out.txt")),
            ("a pipe", format!("echo x | {name} given > out.txt")),
        ] {
            // What a fetch prints is held until it is all there, which this `om` never says.
            let _ = owlmake::build::recipe::run_line(&line, &dir, &om, "robot", &environment);
            let said = std::fs::read_to_string(dir.join("out.txt")).unwrap_or_default();
            if !said.starts_with("om ") || !said.trim_end().ends_with("given") {
                not_found.push(format!("{name}, started by {starts_it}: {said:?}"));
            }
        }
    }
    assert!(not_found.is_empty(), "a recipe on a machine without the ODK does not find:\n  {}", not_found.join("\n  "));
}

/// **What a build does otherwise for the release it emulates is one list.** Code asks
/// `emulation::Behaviour`, whose entry says whose behaviour it is, in which releases, and
/// what owlmake does without emulation. Code that compared a release itself would do
/// something for one that the list, and the page made from it, say nothing of. The releases
/// a plan states are private to `src/emulation`, so what is left to guard is the two fields
/// that carry them there: the lines that name a field and decide nothing are listed here.
#[test]
fn a_release_is_compared_in_the_list_alone() {
    /// Where a plan and its file hold the two fields, hand them on, and refuse two that
    /// disagree.
    const CARRIED: &[(&str, &[&str])] = &[
        (
            "plan/mod.rs",
            &[
                "pub emulate_robot_version: Option<(u32, u32, u32)>,",
                "pub emulate_odk_version: Option<(u32, u32, u32)>,",
                "Emulation::of(self.emulate_odk_version, self.emulate_robot_version)",
            ],
        ),
        (
            "odk.rs",
            &[
                ".map(|config| config.emulating(spec.emulated_odk_release()));",
                "spec.emulate_odk_version = full",
                ".emulate_odk_version",
                "let stated = || crate::spec::load(&crate::spec::find_in(top).ok()??).ok()?.emulated_releases().0;",
            ],
        ),
        ("odk/elsewhere.rs", &["Some(plan.emulated_releases()).filter(|(odk, robot)| odk.is_some() || robot.is_some())"]),
        (
            "odk/planner.rs",
            &[
                "let (emulate_odk_version, emulate_robot_version) = declared_releases(repo, make);",
                "emulate_odk_version,",
                "emulate_robot_version,",
                "emulate_odk_version: None,",
                "emulate_robot_version: None,",
            ],
        ),
        // A repository is told from a file that is none by what its plan file states.
        ("cmd/diff.rs", &["plan.lines().any(|l| l.starts_with(\"emulate_odk_version:\")).then(|| root.to_path_buf())"]),
        (
            "spec.rs",
            &[
                "pub emulate_odk_version: Option<String>,",
                "pub emulate_robot_version: Option<String>,",
                "emulate_odk_version: plan.emulate_odk_version.map(format_version),",
                "emulate_robot_version: plan",
                ".emulate_robot_version",
                ".filter(|_| plan.emulate_robot_version != implied_robot_version(plan.emulate_odk_version))",
                "let emulate_odk_version = self.emulate_odk_version.as_deref().and_then(parse_version);",
                "emulate_odk_version,",
                "emulate_robot_version: self",
                ".or_else(|| implied_robot_version(emulate_odk_version)),",
                "plan.emulate_odk_version = self.emulate_odk_version.as_deref().and_then(parse_version);",
                "plan.emulate_robot_version = self",
                ".or_else(|| implied_robot_version(plan.emulate_odk_version));",
                "pub fn emulated_odk_release(&self) -> Option<(u32, u32, u32)> {",
                "self.emulate_odk_version.as_deref().and_then(parse_version)",
                "pub(crate) fn emulated_releases(&self) -> (Option<(u32, u32, u32)>, Option<(u32, u32, u32)>) {",
                "let odk = self.emulated_odk_release();",
                "let stated = self.emulate_robot_version.as_deref().and_then(parse_version);",
                "(self.emulate_odk_version.as_deref(), self.emulate_robot_version.as_deref())",
                "\"emulate_odk_version {odk} and emulate_robot_version {robot} disagree: \\",
                "self.emulate_odk_version = mine.emulate_odk_version.map(format_version);",
                "self.emulate_robot_version = mine",
                ".filter(|_| mine.emulate_robot_version != implied_robot_version(mine.emulate_odk_version))",
            ],
        ),
    ];
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut offenders = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        if rel.starts_with("emulation/") {
            continue;
        }
        let carried = CARRIED.iter().find(|(file, _)| *file == rel).map_or(&[][..], |(_, lines)| lines);
        let text = std::fs::read_to_string(&f).unwrap();
        // A module of tests states releases to be held to.
        let (mut of_tests, mut last) = (false, "");
        for (n, line) in text.lines().enumerate() {
            of_tests |= last == "#[cfg(test)]" && line.starts_with("mod ");
            last = line;
            if of_tests {
                of_tests = line != "}";
                continue;
            }
            let line = line.trim();
            let names = ["emulate_odk_version", "emulate_robot_version", "emulated_odk_release", "emulated_releases"];
            if !line.starts_with("//") && names.iter().any(|name| line.contains(name)) && !carried.contains(&line) {
                offenders.push(format!("{rel}:{}: {line}", n + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a release a build emulates is read outside src/emulation. Give what depends on it an entry in \
         src/emulation/list.rs and ask `Behaviour::NAME.is_reproduced()`; a line that only carries the \
         field goes on the list of this test.\n{}",
        offenders.join("\n")
    );
}

/// **Every entry of the list is asked for.** One no code asks for says that a build does
/// something it does not.
#[test]
fn every_behaviour_of_the_list_is_asked_for() {
    let src = src_root();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let code: String = files
        .iter()
        .filter(|f| !f.starts_with(src.join("emulation")))
        .map(|f| std::fs::read_to_string(f).unwrap())
        .collect();
    let asked: std::collections::HashSet<&str> = code.split(|c: char| !(c.is_alphanumeric() || c == '_')).collect();
    let idle: Vec<String> = owlmake::emulation::LIST
        .iter()
        .map(|entry| format!("{:?}", entry.behaviour))
        .filter(|name| !asked.contains(name.as_str()))
        .collect();
    assert!(idle.is_empty(), "no code asks for {idle:?} of src/emulation/list.rs");
}

/// The page a person reads is the list as it stands.
#[test]
fn the_page_of_emulated_behaviours_is_current() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/emulation.md");
    assert!(
        std::fs::read_to_string(&page).unwrap() == owlmake::emulation::page(),
        "docs/emulation.md is not what src/emulation/list.rs says: write it with `om __emulation-page > docs/emulation.md`"
    );
}
