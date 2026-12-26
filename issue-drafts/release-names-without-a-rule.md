# `om make all` and `om make prepare_release` build something in a repository that has no such target, where make refuses

Suggested priority: low

## What happens

A repository can have a build with no `all` or `prepare_release` target. This
happens where the Makefile is written by hand, or where `owlmake.yaml` states
every target itself (`use_builtin_rules: false`).

make refuses both names there:

    make: *** No rule to make target 'all'.  Stop.

owlmake accepts them. `om make all`, `om all` and `om make prepare_release` (and
`prepare_release_fast`) all build every release file, copy each to the root of
the repository, and end with exit code 0.

A test expects the copy for `all` (`a_dry_run_says_what_is_left_to_do` in
`tests/dry_run.rs`), so it is there on purpose.

## What should happen

This needs a decision. Either:

- owlmake refuses the name as make does, as it already does for
  `refresh-imports` (#134); or
- owlmake keeps the names as a convenience, and the README says so. For a
  repository that wrote its own plan and no release target, they are the short
  way to put the release files at the root. It would then have to be decided
  whether `all` should copy as well, since in a repository that has an `all`,
  neither make nor owlmake copies anything to the root unless a rule says so.

The decision on #394 says owlmake must still be able to use the root for an
owner's own plans, so #394 left this as it was.

## Who is affected

Only repositories whose build has no target of that name. Every repository made
with ODK has both. The harm is a workflow line that names a target the build has
lost or never had: it fails under make and passes under owlmake.

## How to reproduce

In `src/ontology/Makefile`:

    ONT = x
    release: x.owl
    .PHONY: release
    x.owl: x-edit.ofn
    	robot convert -i $< -o $@

In `src/ontology/x-edit.ofn`:

    Ontology(<http://example.org/x.owl>
    Declaration(Class(<http://example.org/X_1>))
    )

| Command, in `src/ontology` | Exit code | Files made |
|---|---|---|
| `make all` | 2 | none |
| `om make all` | 0 | `src/ontology/x.owl`, `x.owl` |
| `make prepare_release` | 2 | none |
| `om make prepare_release` | 0 | `src/ontology/x.owl`, `x.owl` |

Measured with GNU Make 4.3 from the ODK 1.6.1 image. owlmake does the same with
the Makefile in the tree and from `owlmake.yaml` alone.
