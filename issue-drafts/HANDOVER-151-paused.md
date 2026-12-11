# #151 paused — state of `claude/issue-151-parameter-branches`

The tree of this branch's tip is the #151 work placed on the integration tree
ceacafa (dev 3760d97 + #149 + #147 follow-up + #157 + #158), with dev 6b16d77's
`CLAUDE.md` and one sentence of its P3 parameter paragraph corrected. History on
the branch is WIP commits and is not meant to land as it is; land by tree.

## Finished and measured
- A conditional on a parameter records every outcome: `parameters.NAME.cases`,
  per-target `branches` with `given`, `default_target_cases`,
  `parameters.NAME.assigned_given`; `spec::bind_cases` in `bind_run_inputs`.
  Planner: `record_parameter_cases` (cap `MOST_CASE_COMBINATIONS` = 32).
- Built-in rules test `ODK_DEBUG` (`odk::builtin::variables`), so both routes
  declare it.
- `tests/plan_time.rs`: 9 passed. 30-odd fixtures recorded from GNU Make 4.3,
  one refusal fixture per limit; `make-refused` records make's own answer.
- Reintroducing the defect (`MakeModel::compared` settling its parameter) fails
  4 plan-time tests naming the conditional fixtures; restored.
- Full `cargo test --no-fail-fast` on the tree before the digest fix: 1051
  passed, 2 failed (schema digest, binding count), 1 ignored. Both fixed
  (digest e388f0ddf253c228; four bindings) and their targets re-run green
  (lib 434, architecture 13, plan_only 23, builtin_rules 31, plan_time 9).
  The whole suite was NOT re-run after those two fixes.
- Real repositories, release binary of this tree, build files moved out:
  EFO `release_notes PREVIOUS_VERSION=3.93.0 RELEASE_DATE="15th September 2026"`
  hands python3 `--date [15th September 2026]`, as `make -n` prints, and no
  `--date` without it; `RELEASE_DATE_ARG=y` with `RELEASE_DATE` is refused by
  name. `ODK_DEBUG=yes` (command line and environment) exits 0 with
  `--plan-only` on CL, OBA, ECTO, UBERON, on both routes; `NOSUCH=1` refused on
  both. UBERON `GH_ACTION=true|false|maybe --plan-only` exit 0.
- Six repositories `--plan-only --regenerate`: exit 0 each (lines: CL 4317,
  ECTO 972, EFO 2226, MONDO 11386, OBA 3285, UBERON 3975).

## Mid-flight when paused
- The before/after diff of the six plan files against a baseline binary of
  ceacafa: the baseline was built (scratch worktree) but the comparison was not
  run, so no changed line is explained yet on this base. (On the old base
  c0cc4e7 the changes were: EFO +11 `release_notes` branch, UBERON +21
  `tmp/uberon.owl` branch, `order_only` in 6 switch branches of CL/OBA,
  `ODK_DEBUG: {}` and no parameter in `gating_flags`.)
- The first EFO plan-alone run exited non-zero before the second succeeded;
  the cause was not looked at (it had built `build/` and `mirror/` files).

## Remains
- Re-run the whole suite; six-repo diff on this base; UBERON `GH_ACTION=true`
  was not built, only planned; final commit message with the table.
- #150 not started. Design note: record each recipe's `$(MAKE) … NAME=value`
  as a case (`Case::Is(value)`) of the assigned variable, with the same
  `branches`; the sub-build given exactly that pair selects it.
- #153 not started.
