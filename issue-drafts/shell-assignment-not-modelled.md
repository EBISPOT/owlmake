A configuration's `SHELL = …` is not honoured: `ODK_DEBUG=yes` writes no `debug.log`

## Reproduce

Every Makefile ODK generates holds

```make
ifeq ($(ODK_DEBUG),yes)
ODK_DEBUG_FILE = debug.log
SHELL = $(SCRIPTSDIR)/run-command.sh
endif
```

so `ODK_DEBUG=yes make …` hands every recipe line to `run-command.sh`, which
times the command and appends to `debug.log`. Small tree:

```make
SHELL = ./wrap.sh
out.txt:
	echo built > $@
```

with an executable `wrap.sh` that appends its arguments to `log.txt` and then
runs `/bin/sh "$@"`. `make out.txt` (GNU Make 4.3) writes `out.txt` and
`log.txt`.

## Expected

The plan names the shell a recipe line is handed to where the configuration
names one (it is information the build uses, so it flows through the plan), and
a shell step is run by it — or the assignment is refused by name. Under
`ODK_DEBUG=yes` the standard build then writes `debug.log` as ODK does.

## Measured

owlmake on the branch `claude/issue-151-parameter-branches` (based on `dev`
c0cc4e7). CL 6f1366a, OBA 0a8b7d8, ECTO 1578d5e, UBERON c2b056a: the
`owlmake.yaml` written with `ODK_DEBUG = yes` prepended to the build
configuration differs from the one written without it in no target (190, 132,
64 and 196 stated targets compared), and in nothing else but the record of
`ODK_DEBUG` itself. Nothing in a plan carries `SHELL`: `MakeModel::with_flags`
binds it to `/bin/sh` and only a recipe's own `$(SHELL)` reads it.

Not measured: the small tree above under owlmake (the expected `log.txt` is from
GNU Make only); whether any of the six repositories assigns `SHELL` outside the
`ODK_DEBUG` block.

## Why it surfaced

#151 makes `ODK_DEBUG=yes` an accepted value, since both outcomes of the
conditional give the same plan. They give the same plan only because the one
thing the conditional changes is not modelled.
