# A backslash in an `echo` line of a recipe is written as it stands, where the shell make uses reads it

Suggested priority: medium

## What happens

Make runs a recipe line in `/bin/sh`. Where that is `dash`, as on Debian and Ubuntu and so in the ODK image, `echo "a\tb"` writes a tab, `\n` a line break, and `\c` ends the output. owlmake writes such an `echo` line itself and writes the backslash and the letter. The same holds where the text comes from a command or a variable: `echo "$(shell cat f)"`. Nothing is reported.

## What should happen

The file or the message is what `make` gives with the same `/bin/sh`.

## Who is affected

A recipe that writes a table's header line with `echo "id\tlabel" > $@` gets a file without tabs. Among 36 OBO Makefiles looked at, MONDO's has a dozen or so such lines and all of them only print a message (`@echo "\n** Report saved to: …\n"`), so there the difference is on the screen. `echo -e`, which DOID uses for its messages, differs in the same way.

## How to reproduce

```make
x:
	echo "[a\tb]" > $@
```

`make x` (GNU Make 4.3, `/bin/sh` is `dash`) writes `[a`, a tab, `b]`. `om make x` writes `[a\tb]`. The plan states the step as `op: print` with the text as it is in the Makefile.

Issue #793 is about the opposite case, an `echo` inside `$(shell …)`.
