# `vpath` and `VPATH` are ignored

Suggested priority: low

Found while fixing #822.

## What happens

`vpath %.in src` and `VPATH = src` tell GNU Make to look for files in another folder as well. owlmake ignores both, without a message when it reads them. A target that needs such a file then fails with "no rule to make target".

## What should happen

owlmake finds the file where GNU Make finds it, or refuses the line and names it.

## Who is affected

A repository that uses `vpath` or `VPATH`. I know of none.

## How to reproduce

```make
vpath %.in src
out.txt: x.in
	cat $< > $@
```

With a file `src/x.in`, `make out.txt` (GNU Make 4.3) writes `out.txt`. `om make out.txt` fails: "no rule to make target `x.in`, needed by `out.txt`". It is the same with `VPATH = src` in place of the first line.
