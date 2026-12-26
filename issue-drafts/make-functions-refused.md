# A Makefile that uses `$(if …)`, `$(or …)`, `$(join …)` or eleven other functions of make is refused whole

Suggested priority: medium

## What happens

If any recipe owlmake plans uses one of these functions, no plan is written and nothing in the repository can be built: `if`, `or`, `and`, `join`, `findstring`, `suffix`, `origin`, `flavor`, `value`, `realpath`, `abspath`, `info`, `warning`, `file`.

The message is clear (`unimplemented Makefile function(s): if — each expands to nothing, so the plan would silently omit whatever they compute`), so nothing is built wrongly.

## What should happen

owlmake reads these functions as GNU Make does. Where a plan cannot say what one of them gives (`file` writes a file, for example), only the target that uses it is refused.

## Who is affected

Any repository whose own Makefile uses one of them. `$(if …)`, `$(or …)` and `$(join …)` are common in hand-written Makefiles. Which of the test repositories use them was not checked.

## How to reproduce

```make
V = 1
x:
	echo "$(if $(V),yes,no)" > $@
```

`make x` (GNU Make 4.3) writes `yes`. `om make x` ends with the message above. Each of the other functions was tried in the same recipe with the same result.
