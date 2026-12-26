# A `define` block that ends in `endef # comment` swallows the rest of the Makefile

Suggested priority: low

## What happens

owlmake ends a `define` block only at a line that is exactly `endef`. If a comment follows the word, the block goes on to the end of the file: every rule below it is lost, and the build says "no rule to make target". A `define` block inside another one ends the outer block too early, so the outer variable loses its last lines.

## What should happen

A comment after `endef` is ignored, and each `endef` ends the block opened last.

## Who is affected

Makefiles with a comment after `endef`, and ones that define a block inside a block. None of the 36 OBO Makefiles I looked at has either.

## How to reproduce

```make
define V
abc
endef # said
x:
	echo "[$(V)]" > $@
```

`make x` (GNU Make 4.3) writes `[abc]`. `om make x` fails with "no rule to make target `x`".

```make
define V
a
define W
b
endef
c
endef
x:
	echo "[$(words $(V))]" > $@
```

`make x` writes `[6]`. `om make x` writes `[4]`.
