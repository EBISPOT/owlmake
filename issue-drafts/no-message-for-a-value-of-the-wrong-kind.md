# No message says that a property has a value of the wrong kind, where ROBOT logs an error

Suggested priority: low

Found while fixing #801.

## What happens

An object property has a text as its value, or a data property has a link to another thing. Both tools keep the statement as an annotation, and the files they write are the same. ROBOT 1.9.11 also logs an error for each such statement, and owlmake says nothing:

```
ERROR org.semanticweb.owlapi.util.OWLAnnotationPropertyTransformer - Attempt to transform an axiom to correct misuse of properties failed. Property replacement: {<http://example.org/p>=<http://example.org/p>}, axiom: AnnotationAssertion(<http://example.org/p> <http://example.org/x> "a text"^^xsd:string), error: class uk.ac.manchester.cs.owl.owlapi.OWLLiteralImplString cannot be cast to class org.semanticweb.owlapi.model.IRI (…)
```

## What should happen

The statement is most likely a mistake in the file, so a message helps. It could be a plainer one than ROBOT's: which property, about what, and that the value is not of the property's kind.

## Who is affected

Anyone who relies on the log to find such mistakes. The output files are not affected.

## How to reproduce

Save as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:o a owl:Ontology .
ex:p a owl:ObjectProperty .
ex:x ex:p "a text" .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
