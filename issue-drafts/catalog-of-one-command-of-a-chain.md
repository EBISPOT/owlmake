# A catalog given to one ROBOT command of a chain is also used by the command after it, and one given to a later command is refused

Suggested priority: low

## What happens

In a chain of ROBOT commands, `--catalog FILE` after a command's name belongs to that command alone. In a recipe, owlmake gets this wrong in two ways:

- `robot merge --catalog there.xml -i a.ofn merge -i b.ofn …`: the second `merge` finds the imports of `b.ofn` by `there.xml`, where ROBOT goes back to `catalog-v001.xml`. Where both catalogs have the import, the output is made from the wrong file and the run succeeds. Where the folder has no `catalog-v001.xml`, ROBOT fails and owlmake succeeds.
- `robot merge -i a.ofn merge --catalog there.xml -i b.ofn …`: owlmake refuses the target with "unsupported option `merge --catalog there.xml`". ROBOT reads `b.ofn` by `there.xml`.

It is the same with the Makefile in the tree and from the plan alone.

## What should happen

Each command that opens a file finds that file's imports by its own `--catalog`, and by `catalog-v001.xml` where it has none. A catalog named ahead of the first command (`robot --catalog there.xml merge …`) still holds for all of them, as it does since #760.

## Who is affected

A repository whose recipe opens files in two commands of one chain and names a catalog on one of them. Not seen in a repository's own Makefile; found while fixing #760. #729 is about a chain given to `om` directly.

## How to reproduce

Compared with GNU Make 4.3 and ROBOT 1.9.11.

`Makefile`:

```make
one.ofn: a.ofn b.ofn
	robot merge --catalog there.xml -i a.ofn merge -i b.ofn -o $@
two.ofn: a.ofn b.ofn
	robot merge -i a.ofn merge --catalog there.xml -i b.ofn -o $@
```

`a.ofn`:

```
Ontology(<http://x.org/a.owl>
Declaration(Class(<http://x.org/A>))
)
```

`b.ofn`:

```
Ontology(<http://x.org/b.owl>
Import(<http://x.org/imp.owl>)
)
```

`usual.ofn`, and `there.ofn` with `there` in place of `usual`:

```
Ontology(<http://x.org/imp.owl>
Declaration(Class(<http://x.org/usual>))
)
```

`catalog-v001.xml`, and `there.xml` with `there.ofn` in place of `usual.ofn`:

```xml
<?xml version="1.0"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://x.org/imp.owl" uri="usual.ofn"/>
</catalog>
```

`make one.ofn` writes a file with the class `http://x.org/usual`, and `om make one.ofn` one with `http://x.org/there`; both exit 0. `make two.ofn` writes one with `http://x.org/there`, and `om make two.ofn` fails.

## Where to look

`parse_robot_chain` in `src/odk/robot.rs`. The step that opens a chain's file states a catalog, which holds until the next line; a `merge` or `unmerge` further on has no place to state one of its own.
