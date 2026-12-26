# A text of several lines gains spaces each time it is written to RDF/XML, if it belongs to something without an address

Suggested priority: high

Found while fixing #790.

## What happens

In RDF a note can be a node of its own, without an address, holding for instance a date and a text. When owlmake writes such a node to RDF/XML, it puts spaces at the start of every line of the text but the first. They are not layout: they are inside the text, so the next program to read the file takes them for part of it. Reading the file and writing it again adds more: 16 spaces after one conversion, 24 after two, 32 after three.

No message is given. A text of one line is unharmed, and so is one that belongs to something with an address. Functional syntax is right.

## What should happen

The text should be written as it is. ROBOT 1.9.11 writes these two lines for the file below:

```
                <ex:text>First line
Second line</ex:text>
```

owlmake writes:

```
                <ex:text>First line
                Second line</ex:text>
```

## Who is affected

Any ontology with such notes that is saved as `.owl`, the usual format of a release. In Records in Contexts (RiC-O), the ontology of the International Council on Archives, it changes 1,284 lines of the 2,310 change notes. Its address: https://raw.githubusercontent.com/ICA-EGAD/RiC-O/master/ontology/current-version/RiC-O_1-1.rdf (the notes are only kept with the fix for #790).

## How to reproduce

Save this as `in.ttl`:

```
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:o a owl:Ontology .
ex:A a owl:Class ; ex:note [ ex:text "First line\nSecond line" ] .
```

```bash
om convert -i in.ttl -o out.owl
```

```bash
robot convert -i in.ttl -o out.owl
```
