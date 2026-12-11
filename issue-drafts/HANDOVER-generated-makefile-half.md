Hand-over: the generated-Makefile half of #159 (commit 4), not started

Written by the session that did #157, #158, #155 and #162 on `claude/issue-157-file-alone`. Nothing of commit 4 is implemented. This says where each piece lives and what was measured.

## State of the branch

Base `ceacafa` (integration tree: dev 1970e0d + #147 follow-up + c085db3 + c3b23df), then

- `773578b` commit 3 (#155, #162, file half of #159)
- `aff696d` draft, filed as #167
- `53c3695` the explicit `imports` rebuild order; its body holds the full final message for the #158 commit
- `24de85b` real-repository test asserts the written-from plan, prints the configuration count; listing spelling held by the unit test
- `33442d2` three more drafts

Full suite at `24de85b`: 1,057 passed, 0 failed, 1 ignored.

## What commit 4 is for

`odk::builtin::differences_from_generated` (src/odk/builtin.rs) sets nothing aside for ECTO and UBERON, and `plain` is deleted. Then `a_file_alone_resolves_a_real_repository` (tests/builtin_rules.rs) can assert `OdkRepo::load(root)` against the file alone for standard files too — today it prints that count ("not asserted"): ECTO 10, UBERON 42 at `24de85b`.

## The set-asides, where each is made, and the agreed way to remove it

All in `differences_from_generated`: `plain` (blanks, `./`), `set_aside` (launcher, heap prefix), `where_to_state` (message), and the `gating_flags.retain`.

1. Launcher word. Generated: `ROBOT = robot --catalog …`; built-in rules (`builtin::model`) say `om`. Record `om` at ingest when the launcher's command word is the bare `robot`: `planner::exec_variables` (variables.ROBOT) and the `robot_prefix` each recipe is expanded with (`planner::build_from_rules`, `mirror_steps`). `drop_unspelled_robot_launcher` compares the launcher text with the serialized plan, so both must change together.
2. `OWLTOOLS_MEMORY=… ` prefix. Drop at ingest ONLY in front of one of owlmake's own tools (the words `robot::unvouched_tools` vouches for); in front of a repository's own script it stays. The step is built in `robot::shell_step` / `planner::recorded_steps`.
3. Runs of blanks in a command. Record an unquoted run as one, quote-aware, where the plan is built so both routes get it (same place as `spec::spell_paths` is called, `planner::build`, or in `robot::shell_step`). Leave byte for byte: here-documents, `$'…'`, backslash-newline, anything inside a capture; a line that cannot be made safe stays as written. `spec::shell_words` already splits quote-aware. The `prepare_release` message has its two blanks INSIDE quotes: fix the built-in rule's text in `builtin.rs` to say what the generated one says, do not collapse messages.
4. `gating_flags`. `SPARQL_EXPORTS_ARGS` and `SPARQL_VALIDATION_QUERIES` are emptiness tests of values the configuration assigns: resolve at ingest, do not record (`MakeModel::cond_vars`, filled in src/odk/makefile.rs when a conditional is read; `plan.gating_flags = make.cond_vars`). Do NOT touch `ODK_DEBUG`: the #151 session (`claude/issue-151-parameter-branches`) makes it a declared parameter on both routes; tell the orchestrator before pushing anything that changes `gating_flags` beyond the two SPARQL names.
5. The "needs to be overwritten in X.Makefile" message: record owlmake's wording at ingest (the built-in rules' text is in `builtin.rs`; `where_to_state` holds both regexes).

Not to change: `OdkRepo::load` (whether a repository with an `owlmake.yaml` is ever resolved from its generated Makefile is the owner's decision).

## Measured, and on what

A = `load`, C = `load_with_builtin_rules`, B = file alone; raw JSON dumps of `OwlmakeSpec::from_plan`.

On 70f0f2e + commits 1–3 (0a246c6), A-vs-C categorised value by value:
- ECTO 12: 7 commands and 1 message blanks only; gating_flags ODK_DEBUG, SPARQL_EXPORTS_ARGS, SPARQL_VALIDATION_QUERIES; listings.
- UBERON 44: 18 commands blanks only; 13 `OWLTOOLS_MEMORY=20G ` prefix; 7 launcher word; variables.ROBOT; 1 message; the same 3 gating_flags; listings.
- No `./` difference in either.

On the placed tree (`24de85b`), by the test's keyed count: ECTO 10 (gating_flags, parameters, 3 check_rdfxml_*, clean, dosdp-docs-default, prepare_release, show_assets, validate-tsv), UBERON 42. `parameters`, `clean`, `dosdp-docs-default`, `show_assets`, `validate-tsv` came with the stack and are NOT categorised value by value — do that first. C-vs-B is 0 for both.

Not measured anywhere: any build; whether `./` stripping in `plain` is needed by a fixture (remove it and run `builtin_rules_resolve_to_what_odk_generates`).

## How the measurements were made

A scratch example (`examples/dump_plan.rs`, not committed): load a repository with `OdkRepo::load` or `load_with_builtin_rules`, print `serde_json::to_string_pretty(&OwlmakeSpec::from_plan(&plan))`; set `owlmake::build::recipe::run_bundled_tools_as(<om>)` first. With `seq` it printed `build::artefact_sequence(&plan, &plan.default_targets)`. Copy the binary aside before measuring; never rebuild while a measurement runs.
