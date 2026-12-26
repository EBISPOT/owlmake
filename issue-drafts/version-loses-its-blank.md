# A release version with a comment after it loses its blank (`VERSION = 2026-01-01 # the release`)

Suggested priority: low

## What happens

GNU Make takes the blank before a comment as part of the value, so `$(VERSION)` is `2026-01-01` and a
blank. owlmake states the release version without the blanks at its ends, and every step that reads
`$(VERSION)` gets it without them. Every other variable keeps its blank (#498).

## What should happen

The text a recipe writes should be the one make writes. The version also goes into version IRIs and
folder names, where a blank is never wanted, so the better answer may be to leave this as it is and say
so.

## Who is affected

Only a Makefile that writes the version by hand with a comment on the same line, and reads it in quotes
or right beside other text. ODK writes `VERSION = $(TODAY)` with no comment. No repository is known to
be affected.

## How to reproduce

    VERSION = 2026-01-01 # the release
    out.txt:
    	echo "[$(VERSION)]" $(VERSION)b > $@

`make` (GNU Make 4.3) writes `[2026-01-01 ] 2026-01-01 b`. `om make` writes
`[2026-01-01] 2026-01-01b`.
