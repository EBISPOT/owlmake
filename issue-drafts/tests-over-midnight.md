Five more tests fail when midnight UTC falls between two of their runs of `om`, as the one of #1278 did

## What happens

A build without `TODAY=` takes the day from the clock and writes it into what it makes. Five tests run `om` twice and compare the two, or compare a run with the day the test itself reads. When midnight UTC falls in between, the two have different days and the test fails, though nothing is wrong.

| Test | File | What has the two days |
|---|---|---|
| `a_release_built_with_jobs_is_the_same_bytes` | `tests/builtin_rules.rs` | the release built with `-j1` and the one built with `-j4` |
| `a_plan_has_the_targets_gnu_make_has` | `tests/builtin_rules.rs` | the targets `om` lists and those `make` lists, where a target's name has the day in it |
| `a_kept_plan_file_is_the_build_with_the_makefile_in_the_tree` | `tests/plan_only.rs` | the plan printed with the Makefile in the tree and the one printed without it |
| `an_assignment_a_plan_cannot_honour_is_refused_by_name` | `tests/plan_time.rs` | two messages that name the version |
| `a_release_is_the_real_runners_file_for_file` | `tests/release_runner.rs` | the files of a run, and the day the test looks for in them afterwards |

In the first, a second or more lies between the two runs. In the others it is less, so they fail more rarely.

## What should happen

Each passes at any time of day. The first can give both builds the same `TODAY=`, as the test of #1278 does. A test that needs the real day can accept either of the two, as `what_a_line_of_the_mapping_runs_does_what_the_odk_does` in `tests/odk_mapping.rs` does.

## Who is affected

Anyone whose job on GitHub runs over midnight UTC: it fails for a reason that has nothing to do with the change. No such failure of these five is on record. No repository that builds with owlmake notices anything.

Suggested priority: low

## Compared with

Every suite under `tests/`, of the branch that has the change for #1278, on dev b119568, run once with a small library loaded that gives each `om` a test starts a day of its own (what that `om` starts has the same day). 7 tests failed. The five above are read and confirmed: the messages of the first four show the two days or the files that hold them, and the fifth looks for the day after the run. The other two fail because of the library alone: the one in `tests/odk_mapping.rs` accepts either day but not a third, and `a_plan_alone_builds_what_make_builds_after_the_world_changed` in `tests/plan_time.rs` goes by the ages of files, which an `om` with a clock of its own sets wrongly.

The test of #1278 fails under this library without its change and passes with it.
