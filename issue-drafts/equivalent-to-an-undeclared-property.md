# A statement that an object property is equivalent to an undeclared property is kept, and also reported as not read

Suggested priority: low

## What happens

An RDF file says that `p` is equivalent to `q` with `owl:equivalentProperty`. `p` is declared an object property and `q` is declared nowhere. owlmake takes `q` for an object property too and writes

```
Declaration(ObjectProperty(:q))
EquivalentObjectProperties(:p :q)
```

At the same time it reports on the console that this statement "could not be parsed", which is not what it did. `owl:propertyDisjointWith` behaves the same way.

## What should happen

This is the owner's decision. ROBOT 1.9.11 cannot tell what kind of property `q` is, so it leaves the statement out and reports it. Following ROBOT loses what the file says; keeping the statement should at least mean not reporting it as unread.

#515 is the neighbouring case where neither property is declared. With today's `dev`, owlmake leaves that statement out as ROBOT does, so #515 may be ready to close.

## Who is affected

RDF files that relate one of their own object properties to a property of another vocabulary without declaring that one.

## How to reproduce

`om convert -i in.ttl -o out.ofn` and the same with `robot`, for:

```turtle
@prefix : <http://ex.org/#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://ex.org/o> a owl:Ontology .
:p a owl:ObjectProperty ; owl:equivalentProperty :q .
```
