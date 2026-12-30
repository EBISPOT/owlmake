# A Manchester syntax file that annotates the declaration of a property or an individual can't be read

Suggested priority: low.

## What happens

owlmake writes the annotations of a declaration as ROBOT does, ahead of the name:

```
Individual: 
    Annotations: ex:s "a"
  ex:i
```

Reading that back fails with `Manchester syntax parse error: … expected SPARQL_PnLocal`. It does so for `ObjectProperty:`, `DataProperty:`, `AnnotationProperty:`, `Datatype:` and `Individual:`. `Class:` is read. So owlmake can't read a file that it wrote itself.

## What should happen

The declaration is read with its annotations, as for a class.

## Who is affected

Whoever keeps an ontology in Manchester syntax and annotates a declaration. ROBOT writes such files, and reads them.

## Compared with

ROBOT 1.9.11 (`obolibrary/odkfull:v1.7`), one document for each kind. The parser is in the horned-owl fork.
