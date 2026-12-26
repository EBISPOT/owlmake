# A catalog given ahead of the first command is lost by the second command of a chain

Suggested priority: medium

## What happens

`om --catalog catalog.xml merge -i a.owl merge -i b.owl -o out.ofn`, where `b.owl` imports a document that only the catalog places, stops with "unresolved import". The same option ahead of a single command works: `om --catalog catalog.xml merge -i b.owl -o out.ofn` finds the import.

#477 fixed the neighbouring case, where the first command of the chain is the one given the catalog.

## What should happen

ROBOT 1.9.11 writes `out.ofn`: a catalog given ahead of the commands holds for all of them.

## Who is affected

Anyone who runs a chain of commands with `--catalog` in front. Not yet seen in a repository's own Makefile; found while writing a test for #704.

## How to reproduce

`imported.owl`: any ontology with the IRI `http://example.org/imported`. `b.owl`: an ontology that imports `http://example.org/imported`. `catalog.xml`, in another folder or under another name than `catalog-v001.xml`:

```xml
<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://example.org/imported" uri="imported.owl"/>
</catalog>
```

```
om --catalog catalog.xml merge -i imported.owl merge -i b.owl -o out.ofn      # fails
robot --catalog catalog.xml merge -i imported.owl merge -i b.owl -o out.ofn   # writes out.ofn
```
