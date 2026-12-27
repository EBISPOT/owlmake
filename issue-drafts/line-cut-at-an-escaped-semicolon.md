# A recipe line is cut in two at a `;` behind a backslash, or after an escaped quote

Suggested priority: medium

Found while fixing #874.

## What happens

When owlmake writes the plan, it splits a recipe line into its commands at each `;`, `&&` and `||` outside quotes. It does not read a backslash while doing so. An escaped separator (`\;`) splits the line, and an escaped quote (`\"`) ends the quoted text early, so a `;` later in that text splits the line too.

The halves then run as separate commands. Some fail. `find … -exec … \; > file` does not: it writes an empty file and the build succeeds.

## What should happen

A character behind a backslash separates nothing and closes no double quotes, as in the shell.

## Who is affected

Any recipe with `find … -exec … \;`, or with an escaped quote inside a message or a `sed` script that also has a `;`.

## How to reproduce

```make
a:
	find . -name in.txt -exec echo {} \; > $@
b:
	echo "a \"b; c\"" > $@
c:
	echo a\; b > $@
d:
	sed "s/x/a \"b; c\"/" in.txt > $@
```

With `in.txt` holding `x`, GNU Make 4.3 writes `./in.txt`, `a "b; c"`, `a; b` and `a "b; c"`. With `om make`, `a` is empty and `b`, `c` and `d` fail.

The splitting is done by `split_shell_line` in `src/odk/robot.rs`. `split_pipe` in `src/build/recipe.rs` reads quotes the same way.
