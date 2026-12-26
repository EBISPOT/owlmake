# A function in a `:=` line sees a blank that the value a run gives does not have

Suggested priority: low

## What happens

GNU Make keeps the blank between a value and the comment after it: `V = a b # said` gives `V` the value `a b ` with a blank at its end. A value named on the command line, `V=a b`, has none. When a line with `:=` hands `$(V)` to a text function such as `$(subst …)` or `$(findstring …)`, owlmake works the result out once, with the blank, and uses it for the run that names the value too.

## What should happen

The run gets what the function gives for its own value, without the blank, or is refused by name.

## Who is affected

A Makefile with all of these at once: a comment on the line that sets a variable, a `:=` line that hands the variable to a function which looks for a blank, and a run that names the variable with the same words. None of the 36 OBO Makefiles I looked at has one.

## How to reproduce

```make
V = a b # said
I := $(subst b ,c,$(V))
x:
	echo "[$(I)]" > $@
```

| Run | GNU Make 4.3 writes | owlmake writes |
| --- | --- | --- |
| `make x` | `[a c]` | `[a c]` |
| `make x 'V=a b'` | `[a b]` | `[a c]` |

The result is the same with the Makefile in the tree and from the plan alone.
