# A recipe line that belongs to no rule is dropped, where make stops

Suggested priority: low

## What happens

A line that starts with a tab but follows no rule is an error in make. owlmake drops the line and builds the
rest, with exit 0.

## What should happen

owlmake refuses the Makefile and shows the line, as make does.

## Who is affected

Someone who breaks a Makefile while editing it and only runs owlmake: a recipe line silently stops running. A
Makefile that works with make cannot have such a line.

## How to reproduce

    X = a
    	echo stray
    out.txt:
    	echo hi > $@

`make` (GNU Make 4.3): "Makefile:2: *** recipe commences before first target.  Stop.", exit 2. `om make` writes
`out.txt` and exits 0.
