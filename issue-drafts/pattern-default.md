# A default for one pattern of targets replaces the value another pattern gives

Suggested priority: low

Found while fixing #889.

## What happens

Two lines may give a variable to targets by pattern: `%.txt: MODE = own`, and below it `o%.txt: MODE ?= later`. Both fit `out.txt`. In GNU Make the variable has a value by the time the second line is read, so `?=` changes nothing and the recipe gets `own`. owlmake gives it `later`, without a message.

## What should happen

`?=` on a pattern line gives a value only where no other pattern line that fits the target has given one.

## Who is affected

A Makefile that sets the same variable for two overlapping patterns, the second with `?=`. I know of none.

## How to reproduce

```make
%.txt: MODE = own
o%.txt: MODE ?= later
out.txt:
	echo $(MODE) > $@
```

`make out.txt` (GNU Make 4.3) writes `own`. `om make out.txt` writes `later`.
