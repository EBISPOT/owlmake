# A file with a colon or a dollar sign in its name cannot be built

Suggested priority: low

Found while fixing #822.

## What happens

In a Makefile, `a\:b.txt` names the file `a:b.txt`, and `b$$x.txt` names the file `b$x.txt`. owlmake has a rule for neither. It keeps the backslash in the first name, and stops with "no rule to make target" for both.

A line such as `a \: b` has no colon that separates anything, so GNU Make refuses it. owlmake reads it as a rule and says nothing.

## What should happen

Both files are built, and `a \: b` is refused.

## Who is affected

A Makefile that makes a file with such a name. I know of none.

## How to reproduce

```make
all.txt: a\:b.txt
	echo '$^' > $@
a\:b.txt:
	echo ab > '$@'
```

`make all.txt` (GNU Make 4.3) writes `a:b.txt` and `all.txt`. `om make all.txt` fails: "no rule to make target `a\:b.txt`, needed by `all.txt`". It is the same with `b$$x.txt` in place of `a\:b.txt`.
