# A build fails because it looks for an import that is commented out

Suggested priority: medium

Found while fixing #800.

## What happens

An ontology names the files it imports, and people often comment such a line out rather than delete it. When `om make` works out which files a target reads, it goes through the text of each imported file and takes a commented-out import for a real one. If the file it names is gone, the target fails:

```
import: owl:imports <http://example.org/gone.owl> (network — not in the catalog)
make: [FAIL] x.owl: … could not be fetched: HTTP GET http://example.org/gone.owl: status code 404
```

This happens in RDF/XML, in functional syntax and in Turtle.

It concerns files that are themselves imported. A commented-out import in the file the target starts from does no harm here.

## What should happen

What is in a comment is no import. With `make` and ROBOT 1.9.11 the target below is made.

## Who is affected

Any repository where an imported file has an import commented out that no longer exists. No real one is known.

## How to reproduce

In an empty folder, save this as `a.owl`:

```xml
<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:owl="http://www.w3.org/2002/07/owl#">
  <owl:Ontology rdf:about="http://example.org/a">
    <!-- <owl:imports rdf:resource="http://example.org/gone.owl"/> -->
  </owl:Ontology>
</rdf:RDF>
```

this as `edit.ofn`:

```
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/x>
Import(<http://example.org/a.owl>)
Declaration(Class(<http://example.org/x#X>))
)
```

this as `catalog-v001.xml`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://example.org/a.owl" uri="a.owl"/>
</catalog>
```

and this as `Makefile` (the second line starts with a tab):

```make
x.owl: edit.ofn
	robot merge --catalog catalog-v001.xml -i edit.ofn reason --reasoner ELK -o x.owl
```

```bash
om make x.owl
```

```bash
make x.owl
```
