# Terms that only an import uses are not declared once an axiom's members are out of order

Suggested priority: medium

Found while fixing #801.

## What happens

An ontology imports another one, and the import uses a term it never declares. When ROBOT writes the importing ontology in functional syntax or OWL/XML, it adds a declaration for that term. owlmake does so too, but not when the importing file has an axiom whose members are not in alphabetical order, such as "`b` is the inverse of `a`". Then the declarations are missing, and no message is given.

It happens with inverse, equivalent, disjoint and same-as axioms, and with "A and B" inside a class expression.

## What should happen

For the files below, ROBOT 1.9.11 writes these two lines and owlmake leaves them out:

```
Declaration(Class(ex:Undeclared))
Declaration(NamedIndividual(ex:x))
```

With the last line of `in.ttl` turned round (`ex:a owl:inverseOf ex:b`), both tools write them.

RDF/XML, Turtle and Manchester syntax come out the same as ROBOT's.

## Who is affected

Any ontology that is written in functional syntax, as many edit files are, and imports a file with undeclared terms. No real one was looked for.

## The cause

The declarations are left out once a command has changed the ontology. `io::as_read` in `src/io/mod.rs` records what the ontology held when it was read; `normalize_set_operands` then sorts the members, and `Model::root_changed` takes that for a change.

## How to reproduce

Save as `imported.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://example.org/imported> a owl:Ontology .
ex:x a ex:Undeclared .
```

as `catalog-v001.xml`:

```xml
<?xml version="1.0"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
<uri name="http://example.org/imported" uri="imported.ttl"/>
</catalog>
```

and as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:o a owl:Ontology ; owl:imports <http://example.org/imported> .
ex:a a owl:ObjectProperty .
ex:b a owl:ObjectProperty ; owl:inverseOf ex:a .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
