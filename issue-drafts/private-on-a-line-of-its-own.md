# A variable set with `private` on a line of its own is silently left empty

Suggested priority: low

## What happens

`private V = 1` on a line of its own sets a variable that the rest of the Makefile can read and recipes cannot. owlmake skips the line, so a variable or a prerequisite made from `$(V)` comes out empty, and nothing is said. When a run names `V`, recipes see the value, which GNU Make hides from them.

## What should happen

The variable has its value outside recipes and none in them, or owlmake refuses the Makefile and names the line.

## Who is affected

Makefiles that use `private` outside a target's own variables. None of the 36 OBO Makefiles I looked at does. `x: private V = 1`, which is the usual form, is read correctly.

## How to reproduce

```make
private V = 1
W := $(V)
x:
	echo "[$(W)-$(V)]" > $@
```

| Run | GNU Make 4.3 writes | owlmake writes |
| --- | --- | --- |
| `make x` | `[1-]` | `[-]` |
| `make x V=q` | `[q-]` | `[q-q]` |

The result is the same with the Makefile in the tree and from the plan alone.
