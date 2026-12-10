# Hand-over: #151 (conditional on a parameter) and #150 (recursive-make assignment)

Where #145 left the code, for whoever takes these next.

## The mechanism to extend
- A read of a variable nothing assigns (or only `?=`) is held text, `HeldKind::Param`
  (`MakeModel::unassigned`, `eval_ref` in `src/odk/makefile.rs`). `settle` fixes it at
  its default (`fixed_parameter`), `carry`/`capture` write `{param:NAME}`
  (`carried_parameter`). The parameter impl block is at the end of `makefile.rs`.
- The plan field is `Plan::parameters` (`crate::plan::Parameter { default, fixed, word }`).
  Run values: `run_parameters` in `src/cmd/make.rs`; binding: `spec::bind_parameters`,
  called only from `bind_run_inputs` (guarded by `tests/architecture.rs`).
- The registry `MakeModel::params` is an `Rc` shared with every model
  `OdkRepo::configuration_under` builds, so a parameter read only in another switch
  branch is still declared.

## #151 — both branches of a conditional on a parameter
- Today `tested()` settles the operand, which marks the parameter `fixed`; `cond_vars`
  records it too (`gating_flags`). Both are written: `gating_flags` is what restores the
  conditional's value when a plan file is read (`OwnRules::Stated` in `src/odk.rs`),
  `parameters.NAME.fixed` is what makes the run check the environment as well as the
  command line.
- The switch machinery already records two branches for a boolean flag:
  `OdkRepo::configuration_under(flag, value)`, `ArtefactPlan::branches`,
  `spec::bind_switches`, `refresh_groups`. A conditional on a parameter is not boolean:
  `ifdef NAME` has two outcomes (unset / any value), `ifeq ($(NAME),lit)` has two
  (equal / not). The outcome, not the value, selects the branch, and inside the taken
  branch the value itself is usually carried (`--date "$(RELEASE_DATE)"`).
- So: resolve the configuration under a probe value for the other outcome (a value that
  is itself held as `{param:NAME}` so it is carried, not frozen), record differing
  targets as branches keyed by the outcome, and have `run_parameters` pick the outcome
  from the run's value instead of refusing. Minimum useful step: accept a value that
  selects the recorded outcome.
- Fixtures to start from: `tests/fixtures/plan-time/caller-variable-in-a-conditional`
  (its `refused-args` lines become `build-args` cases). Real case: EFO
  `make release_notes PREVIOUS_VERSION=… RELEASE_DATE=…`.

## #150 — `$(MAKE) … NAME=value` for a variable the configuration assigns
- The step is `Step::OwlmakeCli { name: "make", args }`; the sub-build refuses the
  assignment in `refuse_undeclared` (`src/cmd/make.rs`).
- The set of such assignments is known at ingest (scan the planned steps for `make`
  steps). For each (NAME, value): `configuration_under(NAME, value)` already binds an
  arbitrary name as a command-line variable (`MakeModel::with_flags`), so the variant
  plan can be resolved; what is missing is recording the differing targets under a key
  that is a (name, value) pair and selecting it when the sub-build is given exactly
  that pair. A value that holds a run input (`GHVERSION=v{version}`,
  `TSV="$^"` expanded to a file list) must match after binding.
- Targets holding such steps today: UBERON `uberon` (CLEANFILES, GHVERSION), CL `cl`
  (GHVERSION), `validate-all-tsv` of the standard build (TSV). None is reached from a
  default goal, `test`, `prepare_release`, `release` or `all`.

## Also open
- `issue-drafts/a-caller-overrides-a-variable-the-configuration-assigns.md`: MONDO's
  `GITHUB_ACTION = false`, overridden by all 25 of its CI lines.
- A fixed parameter refuses any environment value that differs from the default, even
  one that would select the same shape.
