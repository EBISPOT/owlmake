# Hand-over: listings recorded as what the plan depends on, re-read at build time, and one rule for a listing in a recipe (#143, #147)

This is a note for the session that continues the work, not an issue to file.
Branch `claude/issue-132-plan-time-execution`, tip `3d045c2` when this was
written. On dev (d2c8c95): everything up to and including `5abe188`. Not on
dev: `0a81f46`, `0e68610`, `3d045c2` (pick together, in order; the first is
red by itself).

## State of the code at 3d045c2 (measured: 1,032 passed, 0 failed, 1 ignored; six repositories plan)

Where things are, all in `src/odk/` unless said:

- `gate.rs` — no process is started under `src/odk/`. `gate::listing` answers
  `ls PATTERN… [| grep -v TEXT]` in-process; `gate::configuration_matches`
  hashes the configuration file; `gate::Structural` is the reason type;
  `gate::report_listing` prints "make: listed … while writing the plan" once
  per process.
- `makefile.rs`, the held-text mechanism: `HeldKind::{Expanded, Backticks,
  Named, Wildcard, Computed}`; `hold`/`pieces`; `MakeModel::substitution`
  (clock, file reference, or held command); `settle` (structural answers:
  listings only, anything else into `uncarried`); `listed_wildcard`;
  `eval_function` wraps a function's result over a listing as `Computed`
  (key prefixed `!` = `REDUCED` unless every function is in `ONE_FOR_EACH`);
  `park`/`park_with` (probe words for empty results); `Parked::misplaced` is
  the ONE place R1/R2 acceptance is decided; `park_line` (re-reads a line with
  wildcards listed when a step names paths with one, and runs the probe
  pass); `carry` (writes captures); `engine_steps` (mirror and pattern
  recipes through the same judge); `eval_cond` records a conditional's
  outcome with the listing it consulted; `glob_simple` + `glob_matches` is
  the one pattern reader (`?`, `[…]`, several `*`, last path part only).
- `planner.rs`: `plan_rule` and `import_pipeline` call `park_line`, `carry`,
  `refuse_computed_outside_names`; `refuse_uncarried`; the check that no held
  text survives into a plan (`unrun_commands`); `files_referred_to` refusal.
- `spec.rs`: `StepText`, `DATA_FIELDS`, `STATED_FIELDS`,
  `rewrite_step_strings`, `PlanCapture`, `PlanListing` (`command`,
  `decides`), `step_text_tests`. Schema digest `37fd2330ce6d58f4`.
- `plan/step.rs`: `Step::Capture`, `Capture`, `capture_ref`, `bind_captures`.
  `plan/mod.rs`: `Plan::captures`, `Plan::listings: Vec<(String, String)>`.
- `build/mod.rs`: `plan_captures` (run at build start), `steps_with_captures`
  (bound at `run_artefact` and for import modules).
- `builtin.rs`, `comparable`: `listings` is LEFT OUT of the built-in versus
  generated comparison (decision 1 below reverses this).
- Tests: `tests/plan_time.rs` (6 tests over every directory of
  `tests/fixtures/plan-time`, 37 fixtures; fixture files are described at the
  top of `scripts/gen_plan_time_fixture.sh`, which records GNU Make's
  output), `tests/architecture.rs::ingest_starts_no_process`,
  `tests/builtin_rules.rs::a_fixtures_plan_does_not_change_when_its_files_do`,
  fixture `tests/fixtures/odk-1.6.1/own-capture`.

## What the orchestrator asked for next (its message of 20:28Z), three commits, each green

### Commit 1 — reshape the record, restore the comparison
- `listings` becomes WHAT the plan depends on, in owlmake's words: the
  pattern(s) as paths from the plan's directory, what is excluded (`grep -v
  TEXT`), and the names it gave. One record per pattern set whichever
  spelling and however many expressions read it; deduplicated; fixed order.
  No Make expression, no `$(VAR)`, no "decides" prose.
- A listing whose result reaches nothing in the plan is not recorded (and not
  read if that can be told first): measured by the orchestrator,
  `$(wildcard /tools/robot-plugins/*.jar)` and `$(wildcard
  ../../plugins/*.jar)` are recorded with the Makefile present and decide
  nothing. An absolute path outside the repository must not reach a plan.
- Put `listings` back into `builtin::comparable` and report what still
  differs for ECTO and UBERON.
- Known today: `listed_wildcard` records at the moment a wildcard is
  settled, with the reason of whichever expansion asked first; that is why
  the record's wording differs between the Makefile route and the plan-alone
  route. Records are made in `settle` (for `ls`) and `listed_wildcard`.
  "Reaches nothing" is not tracked at all at present.

### Commit 2 — `Fixes #147`: a recorded listing is read again when the plan is built
- Before any step runs, a build reads each recorded listing with the same
  reader and compares with the recorded names; a difference fails the build
  by name (pattern, file new or gone). No "regenerate" in the message.
- One mechanism: the built-in rules' listings are re-read at every resolve
  and so agree by construction; do not write a second path that skips them.
- With this, the conditional's "which way it went" text added in `3d045c2`
  (`eval_cond`) is superseded: the record holds the names (none for
  `flag.txt`), and `touch flag.txt` fails the build by name. Remove the
  outcome prose when the names are recorded.
- A listing whose files a rule of the plan makes: measure first over the six
  repositories whether any recorded pattern matches a target of the plan or
  changes across a build; if none, refuse while the plan is written; if any,
  show the lines to the orchestrator first.
- Fixtures: every `grown/` fixture gets a plan-alone half (Makefile out, tree
  grown, build fails by name); one for a file removed; one for the
  conditional. See the guard fail by removing the check.
- The executor must not reach a Makefile: the reader has to be callable from
  `crate::build` on a `&Plan`. `glob_simple`/`glob_matches` and the `grep -v`
  matcher in `gate::listing` live under `src/odk/` today and will have to
  move (or be exposed) somewhere the executor may use.

### Commit 3 — `Fixes #143`: one rule for a listing in a recipe, both spellings
- `cat $(shell ls parts/*.txt) > $@` and `cat $(wildcard parts/*.txt) > $@`
  must plan the same. Today the first is a capture in a shell line and the
  second becomes `op: append` with the names fixed (`park_line` re-reads with
  wildcards listed when a step names paths with one;
  `Parked::needs_its_shell` sends the `ls` spelling to its shell).
- Direction given: fix into the plan only what the plan has to name
  (targets, prerequisites, a conditional, a field of one of owlmake's own
  steps, the result of a function over a listing); a listing a recipe line
  can carry unchanged is read when the step runs, as a capture, and not
  recorded. If `cat` → `op: append` forces the fixed form, the `ls` spelling
  takes the fixed form too. Say which was chosen and why.
- One reader: done in `3d045c2` for patterns (`gate::listing` now uses the
  same `glob_matches`); pin `[a-z]` in a prerequisite list in both spellings
  with a fixture.
- Engine recipes: `engine_steps` (in `3d045c2`) covers the two sites that
  read steps; `dosdp_generate_options` still reads option words from
  `expand_engine_line` text and only refuses a reduced result. The
  orchestrator wants every recipe through `Parked::misplaced`, and an
  architecture test stating it if one can be written.

## Things measured that the next session should not re-derive
- GNU Make 4.3 lists 8 of CL's 9 `dosdp-patterns/*.yaml` for `[a-z]*.yaml`;
  owlmake listed 0 before `0e68610` and 8 after. Against 5abe188's plan
  files, CL gains those 8 prerequisites of `matches` and two MONDO
  `dosdp-tools query` lines go from `--batch-patterns=""` to the names.
- Plan-file listing records at 3d045c2: CL 6, ECTO 1, EFO 0, MONDO 6, OBA 4,
  UBERON 2. Resolved-plan totals were never dumped.
- `fold_static_branches` already resolves `if [ "a b" ]; then …; fi` while
  the plan is written (to its steps, or to none for `[ "" ]`).
- MONDO `tmp/mondo-tags-dosdp.tsv: | dirs`; no rule of MONDO's Makefiles has
  a target under `../patterns/data/matches/` (grep, not a build).
- With `listings` compared in `builtin::comparable`, ECTO and UBERON were
  written as builds of their own ("DIFFERS: field listings"); that is the
  difference decision 1 wants shown rather than hidden.

## Not measured, so do not rely on it
- That `3d045c2` changes no plan line over `0e68610` (inferred).
- Any real repository build: only fixtures have been built from a plan.
- A ROBOT line with generic backticks, which goes to its shell.
- The refusal path of `engine_steps`, and the removal of the conditional
  record, were never seen failing.
