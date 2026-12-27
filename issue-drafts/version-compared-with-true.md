# If a Makefile compares `VERSION` with the word `true`, owlmake builds the same half whatever version the run gives

Suggested priority: low

Found while fixing #816.

## What happens

A Makefile tests `ifeq ($(VERSION),true)`. owlmake writes its plan under the version the Makefile gives, and then takes that half of the test in every run. `VERSION=1.2` on the command line does not change it, and owlmake says nothing.

## What should happen

The run gets the half `make` takes for the version it gives, or owlmake refuses the run by the name of `VERSION`. It already refuses when the Makefile compares `VERSION` with any other text (`ifeq ($(VERSION),1.2)`).

## Who is affected

Almost nobody: a version is seldom compared with `true`. A repository that does so gets the wrong files without a message.

## How to reproduce

```make
VERSION ?= true
ifeq ($(VERSION),true)
G = yes
else
G = no
endif

x:
	echo "$(G) $(VERSION)" > $@
```

`make x VERSION=1.2` writes `no 1.2` (GNU Make 4.3). `om make x VERSION=1.2` writes `yes 1.2`, with the Makefile in the tree and from the plan alone.
