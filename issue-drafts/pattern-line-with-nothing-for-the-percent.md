A variable given to the targets of `c%.txt` also reaches a target called `c.txt`

## What happens

```make
NAME = plain
c%.txt: NAME = own
c.txt cc.txt:
	echo "$(NAME)" > $@
```

`om make c.txt cc.txt` writes `own` to both files and exits 0. GNU Make writes `plain` to `c.txt` and `own` to `cc.txt`: a `%` stands for at least one character, so `c%.txt` is no pattern of the name `c.txt`.

## What should happen

A line that gives a variable to a pattern of targets counts for the names in which something stands for the `%`, and for no others.

## Who is affected

A repository with such a line and a target whose name is the pattern with the `%` taken out. None is known. The file has another value and nothing is said.

Suggested priority: low

## Compared with

GNU Make 4.3, and GNU Make 4.4.1 from `obolibrary/odkfull:v1.7`, which agree, against `om make` from the plan alone, on dev at 680f4da7.
