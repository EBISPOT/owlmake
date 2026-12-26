# owlmake ignores a release version or date given in the environment

Suggested priority: medium

## What happens

`VERSION=1.2 om make` (the version set in the environment, not on the command line) builds with the version the Makefile gives, and says nothing. The same goes for `TODAY`. When the Makefile gives no version, owlmake uses the current day.

## What should happen

Where the Makefile sets the variable with `?=`, or does not set it, the value from the environment is used, as `make` does. owlmake already does this for every other variable of that kind.

## Who is affected

Anyone whose workflow sets `VERSION` or `TODAY` as an environment variable (`env:` in a GitHub workflow, or `export VERSION=…` in a script) in place of naming it after `make`. The files carry the wrong version.

## How to reproduce

```make
VERSION ?= 3

x:
	echo "$(VERSION)" > $@
```

`env VERSION=1.2 make x` writes `1.2` (GNU Make 4.3). `env VERSION=1.2 om make x` writes `3`, with the Makefile in the tree and from the plan alone. With `TODAY ?= 3` and `env TODAY=1.2`, make writes `1.2` and owlmake writes the current day.
