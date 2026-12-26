# A build ignores the catalog a recipe names when it is not called catalog-v001.xml

Suggested priority: medium

## What happens

A recipe such as `robot --catalog there.xml merge -i b.owl -o one.ofn` is built without `there.xml`:

- where the folder has no `catalog-v001.xml`, the import is fetched from the web, and the target fails if it is not there;
- where the folder has a `catalog-v001.xml` that maps the import to another file, that file is used, and nothing says so. The output then has the wrong content.

The same command typed on its own (`om --catalog there.xml merge …`) reads `there.xml`.

## What should happen

As with `make` and ROBOT 1.9.11: the catalog named on the command line is the one that is read.

## Who is affected

A repository whose recipes use a catalog of another name, or one catalog for some targets and another for the rest. None is known yet. #549, now closed, was about `annotate --catalog other.xml` being refused.

## How to reproduce

In an empty folder, make these files.

`b.owl`:

```xml
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:owl="http://www.w3.org/2002/07/owl#">
  <owl:Ontology rdf:about="http://example.org/b"><owl:imports rdf:resource="http://example.org/imported"/></owl:Ontology>
</rdf:RDF>
```

`there/imported.owl`, and a copy in `other/imported.owl` with another label:

```xml
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:owl="http://www.w3.org/2002/07/owl#" xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
  <owl:Ontology rdf:about="http://example.org/imported"/>
  <owl:Class rdf:about="http://example.org/#I"><rdfs:label>from there</rdfs:label></owl:Class>
</rdf:RDF>
```

`there.xml`, and `catalog-v001.xml` the same but with `other/imported.owl`:

```xml
<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"><uri name="http://example.org/imported" uri="there/imported.owl"/></catalog>
```

`Makefile` (the second line starts with a tab):

```
one.ofn: b.owl
	robot --catalog there.xml merge -i b.owl -o one.ofn
```

`om make one.ofn` writes the label from `other/imported.owl`; `make one.ofn` writes the one from `there/imported.owl`. Without `catalog-v001.xml`, `om make one.ofn` fails.
