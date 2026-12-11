# dev does not compile since "Read a `:=` variable as assigned" (f481e41)

## What happens

A clean checkout of `dev` at f481e41, and at e532973 after it, fails to build.
`cargo check` stops with four errors, all in `src/odk/makefile.rs`:

- line 4379: no method `contains` on `&&makefile::Variable`
- line 4381: no method `trim` on `&makefile::Variable`
- line 4394: `references(value)` expects `&str`, found `&&Variable`
- line 4409: `self.vars.insert(name.clone(), mark(name))` expects `Variable`, found `String`

The code around those lines still treats a variable's value as a string, while
`self.vars` now holds `Variable`. The commit before, 5737c25, builds.

## What should happen

`dev` builds at every commit, and `cargo test` can run on it.

## Who is affected

Anyone who builds or tests owlmake from `dev` at f481e41 or later, and every
branch that merges `dev` from there: its tests cannot be run until this is
fixed.
