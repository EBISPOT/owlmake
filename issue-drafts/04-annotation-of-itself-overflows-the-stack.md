# An RDF file in which an annotation annotates itself ends owlmake with a stack overflow and no message

Suggested priority: low. Such a file says nothing sensible, and ROBOT fails on it too.

Compared with: ROBOT 1.9.11 (`obolibrary/odkfull:v1.7`). dev (dcf6d6d) and this branch do the
same.

## What happens

```turtle
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix ex: <http://example.org/> .
<http://example.org/o> a owl:Ontology .
ex:p a owl:AnnotationProperty .
ex:a a owl:Class ; ex:p "x" .
_:n a owl:Axiom ; owl:annotatedSource _:n ; owl:annotatedProperty ex:p ;
    owl:annotatedTarget "x" ; ex:p "y" .
_:m a owl:Axiom ; owl:annotatedSource _:n ; owl:annotatedProperty ex:p ;
    owl:annotatedTarget "y" ; ex:p "x" .
```

`om convert -i self.ttl -o out.owl` prints `thread '<unknown>' has overflowed its stack` and
ends with exit code 134. It is the same for two axiom nodes that annotate each other. ROBOT
prints a Java `StackOverflowError` and ends with exit code 1.

## What should happen

owlmake should refuse the file with a message that names the annotation, and exit code 1.

## Who is affected

Whoever has a file that a faulty program wrote. In the Python and npm packages it matters more:
the overflow ends the whole process, not only the command.
