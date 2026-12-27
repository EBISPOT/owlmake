# A recipe that gives a prefix as `robot -p …` or `robot -P …` ahead of the command stops the build

Suggested priority: low

## What happens

ROBOT takes `-p` for `--prefix`, `-P` for `--prefixes` and `-x` for `--xml-entities` ahead of the first command of a line. owlmake reads only the long names there. A line with a short one stops, by hand and in a recipe:

```
`-p` is no ontology command (`om robot help` lists them)
```

## What should happen

The short names mean what the long ones do ahead of a command, and reach every command of the line, as `--prefix` does (#795). After a command's name they keep the meaning that command gives them: `-p` of `remove` is `--preserve-structure`.

## Who is affected

A repository that wrote the short names into its own recipes. The Makefile the ODK generates uses the long ones. The build says which line it cannot run, so nothing wrong is written.

## How to reproduce

Compared with GNU Make 4.3 and ROBOT 1.9.11. `Makefile`:

```make
out.ofn: edit.ofn
	robot -p "ex: http://example.org/" annotate -i $< --annotation ex:p v -o $@
```

`edit.ofn`:

```
Ontology(<http://example.org/edit.owl>
Declaration(Class(<http://example.org/A>))
)
```

`make out.ofn` writes the annotation. `om make out.ofn` stops with the message above. With `--prefix` in place of `-p` both write it. `robot -P p.json …` and `robot -x convert …` stop the same way.

Found while fixing #795.
