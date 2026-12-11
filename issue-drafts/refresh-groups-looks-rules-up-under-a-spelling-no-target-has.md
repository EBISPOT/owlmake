`planner::refresh_groups` and `switch_groups` look rules up under a `src/…` spelling that no plan target has

A plan names every path from the ontology directory (`../mappings/x.sssom.tsv`, `mirror/ro.owl`). `refresh_groups` still treats a target as if it could be spelled from the repository root, and derives a second name to look its rule up under.

## Where

`src/odk/planner.rs` at `24de85b` on `claude/issue-157-file-alone`:

- lines 1813–1815 (`tests_mir`) and 1867–1869 (the `mir_guarded` sweep): `name.strip_prefix("src/ontology/")`, else `name.strip_prefix("src/").map(|rest| format!("../{rest}"))`, then `make.rule_for` under both names;
- line 1966 (`build_fetches_mirrors`) and line 2125 (`switch_groups`): `strip_prefix("src/ontology/").unwrap_or(..)`.

The comments beside them say "Plan targets are repo-rooted (`src/mappings/…`); rules are keyed as the Makefile names them".

## Why it matters

No target in a resolved plan begins `src/ontology/` or `src/` in the six repositories compared for #157–#159 (CL, ECTO, EFO, MONDO, OBA, UBERON), on any route, so the second lookup never differs from the first. But a repository that really has a directory `src/ontology/src/` would have its target `src/x.owl` looked up as the rule `../x.owl`, another file's rule, and grouped under MIR by that rule's guard.

## Expected

One spelling: a target is looked up under the name the plan gives it. The same was true of the natively built products, which were registered under three spellings until the commit for #155.

## Measured

Read from the code; the claim that no target has such a spelling is from the plan dumps of the six repositories (with the build files and from the file alone). The mis-grouping case was not constructed.
