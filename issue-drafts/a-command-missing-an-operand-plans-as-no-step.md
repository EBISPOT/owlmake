# `cp` with one operand is planned as a target with no steps, and its build succeeds writing nothing

## Reproduce

```make
SRCFILE =
out.txt:
	cp $(SRCFILE) $@
```

`om make --plan-only --regenerate` writes

```yaml
targets:
- target: out.txt
  steps: []
```

and `om make out.txt` exits 0 saying "target `out.txt` has nothing to do (no
recipe, no prerequisites)". `out.txt` is not written.

GNU Make 4.3 runs `cp  out.txt`, which fails: "cp: missing destination file
operand after 'out.txt'", exit 2.

## Expected

The line is a command the build runs, so the plan holds a step for it and the
build fails where the command does. A recipe line that cannot be read as the
file operation it names is not an empty recipe.

## Measured on

owlmake `dev` c07e991 and `claude/issue-145-caller-variables`, GNU Make 4.3.
(With `SRCFILE` never assigned the line is a shell step since #145, and fails
as make does; the case above, the variable assigned empty, is unchanged.)
