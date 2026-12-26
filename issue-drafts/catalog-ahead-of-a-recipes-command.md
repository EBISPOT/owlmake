# A recipe that names a catalog ahead of its first ROBOT command is built with the repository's default catalog instead

Suggested priority: medium

## What happens

A recipe can name the catalog in two places: ahead of the command (`robot --catalog other.xml merge -i edit.ofn …`) or after it (`robot merge --catalog other.xml -i edit.ofn …`). ROBOT takes both. owlmake keeps the second and drops the first without a word: the plan does not mention `other.xml`, and the recipe is run with `catalog-v001.xml`.

- Where `catalog-v001.xml` also has the import, the output is made from the wrong file and the run succeeds.
- Where it has not, the run stops trying to download the import. The same happens when the command opens an address with `-I` that only the named catalog places.

It is the same with the Makefile in the tree and from the plan alone.

## What should happen

The catalog named ahead of the command holds for the command, as it does when it is named after it.

## Who is affected

Repositories whose recipes name a catalog other than their usual one ahead of the ROBOT command. ODK's own recipes name the usual catalog there, so they are not affected. Not yet seen in a repository's own Makefile; found while testing #700. It is not #729, which is about a chain of commands given to `om` directly and its second command.

## How to reproduce

Compared with GNU Make 4.3 and ROBOT 1.9.11, on dev at 28f8849.

`Makefile`:

```make
out.ofn: edit.ofn
	robot --catalog other.xml merge -i $< -o $@
```

`edit.ofn`:

```
Ontology(<http://x.org/edit.owl>
Import(<http://x.org/imp.owl>)
)
```

`one.ofn`, and `two.ofn` with `two` in place of `one`:

```
Ontology(<http://x.org/imp.owl>
Declaration(Class(<http://x.org/one>))
)
```

`catalog-v001.xml`, and `other.xml` with `two.ofn` in place of `one.ofn`:

```xml
<?xml version="1.0"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://x.org/imp.owl" uri="one.ofn"/>
</catalog>
```

`make out.ofn` writes a file with the class `http://x.org/two`. `om make out.ofn` writes one with `http://x.org/one`, and both exit 0. With `--catalog other.xml` after `merge`, both write `two`.
