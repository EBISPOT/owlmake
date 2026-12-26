# A switch with only a default (`DEEP ?= false`) that another switch's block tests is refused, even where make never looks at it

Suggested priority: low

## What happens

A Makefile gives `DEEP` a default at the top, and tests it only inside the block for `FAST=true`. A run that gives
`DEEP` any value but the default is refused: "`DEEP=true`, from the command line, asks for a build this plan does not
describe: the plan was written with `DEEP` as `false`, and part of its shape was decided under that". That is so with
`FAST=true`, and also without it, where make never comes to the test and `DEEP` changes nothing.

The same happens where the block itself gives the default (`DEEP ?= false` inside it), and where nothing assigns
`DEEP` at all. A value from the environment is refused in the same way.

If the test of `DEEP` stands outside any block, `DEEP=true` works. If `DEEP` is assigned with `=` it works too, since
#806 was fixed.

## What should happen

The run builds what make builds: `DEEP=true` alone changes nothing, and `FAST=true DEEP=true` builds the deep half.
The plan states both halves of `DEEP` under `FAST=true`, as it does for a variable the Makefile assigns.

## Who is affected

I know of no repository with this shape, and I have not searched for one. The build stops with an error, so nothing
wrong is written.

## How to reproduce

    FAST = false
    DEEP ?= false
    MODE = plain
    ifeq ($(FAST),true)
    ifeq ($(DEEP),true)
    MODE = deep
    endif
    endif
    out.txt:
    	echo $(MODE) > $@

| run | GNU Make 4.3 writes | owlmake |
|---|---|---|
| `DEEP=true` | `plain` | refused, exit 2 |
| `FAST=true DEEP=true` | `deep` | refused, exit 2 |
| `FAST=true DEEP=no` | `plain` | refused, exit 2 |
| `FAST=true DEEP=false` | `plain` | `plain` |

#166 is about the same part of the reader: variables that only matter when a switch is flipped. It asks that such a
variable is recorded, and refused by name. Here it is recorded, and the refusal is what is wrong.
