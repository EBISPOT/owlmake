# In a rule for several files made together, `$@` is the first file and not the one asked for

Suggested priority: low

Found while fixing #921.

## What happens

A rule with `&:` makes several files with one run of its recipe. In GNU Make `$@` is then the file that made the recipe
run. owlmake always uses the first file of the rule, with the Makefile in the tree and from `owlmake.yaml` alone.

## What should happen

`$@` is the file make would give: the one the run came to first.

## Who is affected

Repositories with a `&:` rule whose recipe uses `$@`, when somebody asks for a file that is not the rule's first. Most
such recipes name their files, because `$@` can be any of them. I know of no repository with this.

## How to reproduce

    a.txt b.txt &: c.txt
    	echo $@ > a.txt
    	echo $@ > b.txt

With a file `c.txt`, `make b.txt` writes `b.txt` into both files (GNU Make 4.3 and 4.4.1). `om make b.txt` writes
`a.txt` into both.
