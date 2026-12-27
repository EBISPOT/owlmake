# `ifdef X` takes the wrong branch when `X` refers to a variable that is empty

Suggested priority: low

## What happens

`ifdef X` asks whether `X` has been given a value. Under `X = $(E)`, with `E` empty, owlmake answers no and
builds the other half of the conditional. It prints no error and exits 0. `ifndef` is wrong the other way
round. Both are so with the Makefile in the tree and from the plan alone.

## What should happen

GNU Make looks at the text `X` was written with, not at what it comes to. `$(E)` is text, so `X` counts as
defined and the first half is built.

## Who is affected

A Makefile that tests a variable with `ifdef` where its value is only a reference to another one, and the
other one is empty. No repository we build is known to do it.

## How to reproduce

    E =
    X = $(E)
    ifdef X
    out.txt:
    	echo if > $@
    else
    out.txt:
    	echo else > $@
    endif

`make out.txt` (GNU Make 4.3) writes `if`. `om make out.txt` writes `else`.

Found while fixing #723.
