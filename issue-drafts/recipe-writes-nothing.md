# A recipe that writes an ontology to a file named `.txt` or `.tmp` writes nothing, and the build says it succeeded

Suggested priority: medium

Found while fixing #861.

## What happens

A recipe whose ROBOT command writes the target itself makes no file when the target's name does not end like an ontology's: `o.txt`, `o.tmp`, `o.dat`, or a name with no ending. The build prints a line in passing and ends with success:

```
make: `o.txt` was run and left no file of that name
```

It makes no difference that the line names the format (`-f ofn`). The same command typed by hand writes the file. It is the same with the Makefile in the tree and from `owlmake.yaml` alone.

Where the line names no format, ROBOT itself fails, and owlmake still says that it succeeded.

## What should happen

`convert -f ofn -o o.txt` writes the file, as ROBOT 1.9.11 does. Without a format, the target fails.

## Who is affected

Repositories with a rule for an ontology under a name of another kind. Of 13 small recipes tried, 7 differ: `.txt`, `.tmp`, `.dat`, `.foo`, no ending, and `.txt` after `merge` and after `reason` with no format. Names that end in `.owl`, `.obo`, `.json`, `.ttl` and `.omn` are written.

## How to reproduce

Makefile:

```
o.txt: a.ofn
	robot convert -i a.ofn -f ofn -o o.txt
```

`om make o.txt` with any ontology as `a.ofn`, then look for `o.txt`.
