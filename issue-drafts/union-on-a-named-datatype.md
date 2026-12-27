# A named datatype that is a union by itself loses its definition

Suggested priority: low

Found while fixing #748.

## What happens

An RDF file can say `owl:unionOf` of a datatype that has a name, with no `owl:equivalentClass` between the two. owlmake drops the definition and says nothing. The same happens with `owl:oneOf`.

## What should happen

ROBOT 1.9.11 keeps it as two equivalent classes. For the file below it writes these lines, and owlmake writes none of them:

```
Declaration(Class(xsd:integer))
Declaration(Class(xsd:string))
EquivalentClasses(ex:N ObjectUnionOf(xsd:integer xsd:string))
```

With `owl:oneOf ( "a" "b" )` instead, ROBOT writes `EquivalentClasses(ex:N ObjectOneOf())` and so loses the two values. With `owl:onDatatype` neither tool reads the definition, and both say so.

## Who is affected

RDF written by hand or by a faulty program. The usual way to define a datatype, `ex:N owl:equivalentClass [ a rdfs:Datatype ; … ]`, is read as ROBOT reads it. No real ontology was looked for.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
ex:o a owl:Ontology .
ex:N a rdfs:Datatype ; owl:unionOf ( xsd:integer xsd:string ) .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
