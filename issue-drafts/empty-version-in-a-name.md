# With an empty release version, owlmake builds a file that `make` says has no rule

Suggested priority: low

Found while fixing #817.

## What happens

A pattern rule can make files whose name holds the release version (`r/%.txt` for `r/$(VERSION).txt`). If a run gives an empty version, the name is `r/.txt`. owlmake builds that file and succeeds.

## What should happen

`%` stands for at least one character, so no rule makes `r/.txt`. `make` stops with "No rule to make target 'r/.txt'". owlmake should fail too, as it does when any other variable leaves the name empty.

## Who is affected

A repository whose workflow passes an empty version by accident (`om make VERSION=$TAG` with `TAG` unset). The release goes out under a file name without a version, and nothing fails.

## How to reproduce

```make
VERSION ?= 3

x: r/$(VERSION).txt
	cat $< > $@

r/%.txt:
	mkdir -p r
	echo "[$*]" > $@
```

`make x VERSION=` fails (GNU Make 4.3). `om make x VERSION=` writes `r/.txt` and `x`.
