# Decide: keep the names of classes that a file puts in a data range, where ROBOT replaces them

Suggested priority: low

Found while fixing #748.

## What happens

An RDF file can type a union of classes `rdfs:Datatype` and use it where the values of a property are listed. Both tools then read a union of datatypes. owlmake keeps the names of the classes in it. ROBOT 1.9.11 puts a made-up datatype in the place of each and logs an error that names it.

| ROBOT | owlmake |
|---|---|
| `DataPropertyRange(ex:p DataUnionOf(<http://org.semanticweb.owlapi/error#Error1> <http://org.semanticweb.owlapi/error#Error2>))` | `DataPropertyRange(ex:p DataUnionOf(ex:B ex:C))` |

The same happens in a restriction, as in `ex:p some (ex:B or ex:C)`.

## What should happen

This is the owner's decision, as for #734 and #867. owlmake keeps the names the file gives; ROBOT loses them. At the least, owlmake could say that a class stands where a datatype is wanted.

## Who is affected

RDF written by hand or by a faulty program. No real ontology was looked for.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:o a owl:Ontology .
ex:p a owl:ObjectProperty .
ex:B a owl:Class .
ex:C a owl:Class .
ex:p rdfs:range [ a rdfs:Datatype ; owl:unionOf ( ex:B ex:C ) ] .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
