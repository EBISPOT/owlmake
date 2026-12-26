# A run that names a variable's last value gets its first value where a `:=` line reads it early

Suggested priority: low

## What happens

A Makefile may give a variable one value, read it in a `:=` line, and then give it another. A run may name the variable with its last value: owlmake accepts that as changing nothing. But a value from the command line replaces every assignment, so the early line should see it too. owlmake leaves the early line with the first value and says nothing.

## What should happen

The early line gets the value the run names, or the run is refused by name, as it already is for any other value.

## Who is affected

A Makefile that sets a variable twice with a `:=` line that reads it in between, and a run that names the variable with its last value.

## How to reproduce

```make
V = 0
W := $(V)
V = 2
x:
	echo "$(W)-$(V)" > $@
```

`make x V=2` (GNU Make 4.3) writes `2-2`. `om make x V=2` writes `0-2`. `om make x V=q` is refused by name. The result is the same with the Makefile in the tree and from the plan alone.

A last value that is empty does the same: with `V =`, or `undefine V`, in place of `V = 2`, `make x V=` writes `-` and `om make x V=` writes `0-`.
