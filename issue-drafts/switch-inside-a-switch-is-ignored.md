# A switch that is only set and tested inside another switch's block is ignored without a word

Suggested priority: medium

## What happens

A Makefile has a block for `FAST=true`, and inside that block it sets and tests a second switch, `DEEP`. A run
that gives both, `om make FAST=true DEEP=true`, builds as if `DEEP` had not been given. There is no message, and
the exit code is 0. The plan does not mention either switch.

## What should happen

The run builds what make builds with both switches on. If the plan cannot state that, it refuses `DEEP=true` by
name.

## Who is affected

I know of no repository with this shape. The danger is that the result is wrong without any sign of it.

## How to reproduce

    FAST = false
    MODE = plain
    ifeq ($(FAST),true)
    DEEP = false
    ifeq ($(DEEP),true)
    MODE = deep
    endif
    endif
    out.txt:
    	echo $(MODE) > $@

`make FAST=true DEEP=true` (GNU Make 4.3) writes `deep`. `om make FAST=true DEEP=true` writes `plain`.

#166 is close to this but is about a variable the environment gives, not a second switch.
