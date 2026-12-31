CI fails on every branch since 31 December 2026: a test holds the date of the day its answers were recorded

## What happens

`what_a_line_of_the_mapping_runs_does_what_the_odk_does` in `tests/odk_mapping.rs` runs `om ontology-release-runner` and compares the files with those of ODK 1.7 in `tests/fixtures/odk-mapping/odk-1.7/answers/ontology-release-runner`. The release runner writes the day into them, as `releases/2026-12-30`. The recorded files have the day they were made, so the test passed on 30 December (UTC) and fails on every other day:

```
ontology-release-runner: … makes other files: ["x.json", "x.obo", "x.owl", "x.owx", …]
```

owlmake is not wrong. With the date replaced the four files are the same, byte for byte.

A second test may fail for one moment of a day. `a_release_built_into_a_directory_is_what_a_build_in_place_leaves` in `tests/builtin_rules.rs` makes a release several times and compares the results. When midnight UTC falls between two of them they have different dates. That happened in the CI of `e59a2117`, at 00:00:02.

## What should happen

Both tests give the same answer on any day. The first can compare the files with the day left out, as its function `alike` already does for `out.ofn`, or give the release runner a date if it takes one. The second can give `make` a `TODAY=`.

## Who is affected

Everyone who works on owlmake: the job `test (others)` fails on `dev` and on every branch made from it.

Suggested priority: high

Compared with: the CI of `dev` at `aa345d68`, which fails at 00:15 UTC on 31 December with this test alone in that job. On another machine the test passed at 23:38 UTC the evening before, and the `om` it ran writes the new day into the same files after midnight.
