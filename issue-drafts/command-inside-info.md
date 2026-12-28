# A command inside `$(info …)` or `$(warning …)` is never run

Suggested priority: low

Found while fixing #924.

## What happens

A Makefile line that prints a message can hold a command: `$(info $(shell echo hi > log.txt))`. GNU Make runs the
command when it reads the line. owlmake drops the line, so the command never runs, and nothing says so. It is so with
the Makefile in the tree and from `owlmake.yaml` alone, for `$(info …)` and for `$(warning …)`.

## What should happen

The command runs once as the build starts, as it does for a line that is only `$(shell …)`, and the message is printed
with what the command printed.

## Who is affected

Repositories whose Makefile prints something it computes, and whose command also writes a file or makes a folder. Where
the command only prints, the message is missing and the build is right. I know of no repository with this.

## How to reproduce

    $(info $(shell echo hi > log.txt))
    x: f.a
    	cp $< $@

With a file `f.a`, `make x` leaves `log.txt` with `hi` in it (GNU Make 4.3 and 4.4.1). `om make x` leaves no `log.txt`.
