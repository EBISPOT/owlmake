# A Makefile variable set with `!=`, or under a computed or unusual name, is silently left empty

Suggested priority: medium

## What happens

Four ways of setting a variable in a Makefile are skipped without a word. Every place that reads the variable gets nothing (or, for `undefine`, the value the Makefile took away), and the build carries on and writes the wrong file:

- `V != cat f` (give `V` what a command prints);
- `$(N) = 1` or `$(N)_A = 1` (a name made of another variable);
- a name with a character outside letters, digits, `_`, `.` and `-`, such as `a/b = 1`, and a variable called `override` or `export` (`override = 1`);
- `undefine V`.

The same forms set for one target (`x: V != cat f`, `x: $(N) = 1`) are read correctly since the fix for #379. Only the ones on a line of their own are skipped.

## What should happen

The variable gets the value GNU Make gives it, or the plan is refused with a message that names the line.

## Who is affected

Anyone whose Makefile uses one of these forms. None was found in a real ontology repository, but that was not checked. The output is wrong and nothing says so.

## How to reproduce

With a file `f` that holds the word `data`:

```make
V != cat f
x:
	echo "$(V)" > $@
```

`make x` (GNU Make 4.3) writes `data`. `om make x` writes an empty line and exits 0.

Replace the first line with `N = V` and `$(N) = 1`: make writes `1`, owlmake an empty line. With `V = 0` and then `undefine V`, make writes an empty line and owlmake writes `0`.
