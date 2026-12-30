# MONDO's Orphanet folder still needs its Makefile, because that Makefile asks for the current directory

Suggested priority: medium

## What happens

MONDO has a folder for each of its outside sources, and `om make build-orphanet`
starts a build in one of them (`cd sources/orphanet && make all -B`). For the OMIM
folder owlmake writes a plan file beside its Makefile, so that Makefile can be deleted.
For the Orphanet folder it cannot: `om make --regenerate --plan-only` ends with a
warning that no plan file states the build of `sources/orphanet`.

As long as the Makefiles are there, the build runs. Once they are deleted,
`om make build-orphanet` fails with "no plan states a build of
…/sources/orphanet".

The lines that stop it are these, in `src/ontology/sources/orphanet/Makefile`:

    PWD := $(shell pwd)
    ONT_DIR := $(realpath $(PWD)/../../)

    obo_orphanet_0.owl: ordo_orphanet.owl
    	robot unmerge -i ordo_orphanet.owl -i $(ONT_DIR)/tmp/unmerge.owl -o $@

A path is made from what a command prints, and it is the input of an ontology command.
A plan file has to name every path, and writing one runs no command.

## What should happen

`pwd` in a Makefile always gives the folder the build runs in, so no command has to be
run to state it. `$(realpath $(PWD)/../../)/tmp/unmerge.owl` is the file
`../../tmp/unmerge.owl` of that folder, and the plan file can say so. The Orphanet
folder then gets a plan file as the OMIM folder does, and MONDO can delete that Makefile
too.

## Who is affected

MONDO, for the target `build-orphanet`. Any other Makefile that takes a path from
`$(shell pwd)` and gives it to an ontology command is refused the same way.

## What it was compared with

MONDO at `fb49f93`. `make -n obo_orphanet_0.owl` in the folder prints
`robot unmerge -i ordo_orphanet.owl -i <repository>/src/ontology/tmp/unmerge.owl -o
obo_orphanet_0.owl`. In a copy of the repository whose Makefiles were deleted after the
plan files were written, `om make build-orphanet` exits 1 with the message above.
