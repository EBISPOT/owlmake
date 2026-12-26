# An entity that is commented out in the DOCTYPE of an RDF/XML file is used all the same

Suggested priority: high

Found while fixing #756.

## What happens

An RDF/XML file can define abbreviations for its addresses at the top, in its `DOCTYPE`. Where an old definition is left there in a comment, ahead of the current one, owlmake takes the old one. Every address in the file that uses the abbreviation comes out wrong, and nothing is printed.

The Ontology of Units of Measure (OM 2) is such a file. Its old address is commented out above the present one:

```
<!-- <!ENTITY om      "http://www.wurvoc.org/vocabularies/om-2.0/"> -->
<!ENTITY om      "http://www.ontology-of-units-of-measure.org/resource/om-2/">
```

In the RDF/XML owlmake writes for OM, 21,456 lines hold the old address and none the present one. In what ROBOT 1.9.11 writes, none holds the old one.

## What should happen

What is in a comment is no definition. ROBOT reads `http://example.org/new#A` from the file below, and owlmake reads `http://example.org/old#A`.

## Who is affected

Anyone who builds with OM 2, or with any RDF/XML file that keeps an earlier `ENTITY` in a comment. The terms get addresses that do not exist, so they match nothing in another file.

## How to reproduce

Save this as `in.owl`:

```xml
<?xml version="1.0"?>
<!DOCTYPE rdf:RDF [
  <!-- <!ENTITY ex "http://example.org/old#"> -->
  <!ENTITY ex "http://example.org/new#">
]>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:ex="&ex;">
  <owl:Ontology rdf:about="http://example.org/o"/>
  <owl:Class rdf:about="&ex;A"/>
</rdf:RDF>
```

```
om convert -i in.owl -o out.owl
robot convert -i in.owl -o out.owl
```

OM itself is at https://raw.githubusercontent.com/HajoRijgersberg/OM/master/om-2.0.rdf.
