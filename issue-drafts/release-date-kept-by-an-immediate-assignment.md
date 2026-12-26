# A Makefile variable set with `:=` keeps the release date owlmake saw when it wrote the plan

Suggested priority: medium

## What happens

A Makefile can put the release version or the day into another variable with `:=`, for example a release folder: `FOLDER := releases/$(VERSION)`. owlmake works that variable out when it writes the plan and never again. A run that names another version or another day still gets the old folder, and nothing is said.

## What should happen

The variable holds the version and the day of the run, as it does when the same line is written with `=`. If a plan cannot say that, owlmake refuses the run and names the variable.

## Who is affected

Repositories that build a path or an address out of `$(VERSION)` or `$(TODAY)` with `:=` and make a release with `VERSION=` or `TODAY=` on the command line. The release is written under the wrong date. None of the 36 OBO Makefiles I looked at has such a line.

## How to reproduce

```make
TODAY ?= $(shell date +%Y-%m-%d)
VERSION ?= v$(TODAY)
FOLDER := releases/$(VERSION)

x:
	echo "$(FOLDER)" > $@
```

| Run | GNU Make 4.3 writes | owlmake writes |
| --- | --- | --- |
| `VERSION=1.2` | `releases/1.2` | `releases/v2026-12-26` (the day of the build) |
| `TODAY=2020-01-01` | `releases/v2020-01-01` | `releases/v2026-12-26` |

With `VERSION ?= 3` in place of the first two lines, `VERSION=1.2` gives `releases/3`. The result is the same with the Makefile in the tree and from the plan alone.
