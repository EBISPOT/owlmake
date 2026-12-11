The `patterns` switch group holds every target whose name contains "pattern"

`planner::refresh_groups` decides which targets `PAT` covers by their names:

```rust
let pattern_targets: Vec<String> = prerequisites
    .iter()
    .map(|a| a.target.clone())
    .filter(|t| t.contains("pattern") || t.ends_with("definitions.owl"))
    .collect();
```

(`src/odk/planner.rs` line 1927 at `24de85b` on `claude/issue-157-file-alone`.) The other groups are decided by what a rule tests or reads: `mirrors` by a rule's `MIR` guard, `imports` by a prerequisite in the mirror directory.

## What it gives

Members of `patterns` in the plans resolved from the build configuration:

- CL: `download_patterns`, `pattern_clean`, `pattern_docs`, `pattern_schema_checks`, `patterns`, `tmp/pattern_schema_checks`, `update_patterns`
- OBA: those and `check_pattern_tsvs`, `validate_dosdp_patterns`
- ECTO: 52 members, among them all of `../patterns/data/old_modules/*.{omn,rdf,owl}` — files a rule of ECTO's own makes with `apply-pattern.py` and `owltools`, inside `src/patterns/` because of where they live
- MONDO: 17, among them `../patterns/dosdp-patterns/README.md`, `../patterns/imports/ro_import.owl`, `../patterns/imports/seed.txt`, `pattern_docs`, `pattern_mkdocs`, `pattern_readmes`

So `PAT=false` (`--keep patterns`) pins a README, an import module of the pattern ontology and a cleaning target, and a repository's own target is in or out of the group by what it happens to be called: a file `reports/pattern-coverage.tsv` would be pinned, one the pattern pipeline writes under another name would not.

## Expected

Membership follows from the rules, as for the other groups: the targets whose rule stands inside the `PAT` conditional (the rule's guard), and what is made from them. What GNU Make does under `PAT=false` for each of the members above is the reference, and was not measured.

## Measured

The member lists are from plan dumps of the five repositories at the commits named in #157, with `om` built from the branch `claude/issue-157-file-alone`. Nothing was built with `PAT=false`.
