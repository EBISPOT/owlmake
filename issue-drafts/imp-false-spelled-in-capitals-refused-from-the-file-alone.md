# `IMP=FALSE` is refused once `owlmake.yaml` is written in a repository that imports nothing and tests `IMP` in its own rules

Suggested priority: medium

## What happens

A repository has no imports, and its `<id>.Makefile` has a rule inside `ifeq ($(IMP),true)`. While it has no
`owlmake.yaml`, `om make other.txt IMP=FALSE` builds what make builds. A build from the `owlmake.yaml` owlmake writes
for it is refused, with the Makefile in the folder or without it: "`IMP=FALSE`, from the command line, asks for a build this plan does not describe: the build
writes the value of `IMP` into its steps, beside comparing it with `true`". `IMP=no`, `IMP=yes` and `IMP=TRUE`
are refused as well. `IMP=true` and `IMP=false` work.

## What should happen

The run builds the same from the Makefile and from the file. No step of the repository has the value of `IMP` in it.
The plan made from the file alone has a `switch_words` entry that the plan made from the Makefile does not have.

## Who is affected

Repositories whose workflow spells the switches in capitals (`IMP=FALSE PAT=FALSE MIR=FALSE`), if they have no
imports and a test of `IMP` of their own. I have not looked for one. The build stops with an error, so nothing wrong
is written.

## How to reproduce

An ODK 1.6.1 repository with these settings, and the Makefile the ODK generates for them:

    id: split
    title: A test of IMP of its own
    release_artefacts: [base, full]
    export_formats: [owl, obo]

`split.Makefile`:

    ifeq ($(IMP),true)
    extra.txt:
    	echo extra > $@
    endif
    other.txt:
    	echo other > $@

Then:

    om make other.txt IMP=FALSE              # writes other.txt, as GNU Make 4.3 does
    om make --regenerate --plan-only         # writes owlmake.yaml
    rm other.txt
    om make other.txt IMP=FALSE              # refused, exit 2
