# An axiom that an RDF file states once plainly and once with an annotation stays twice for two kinds of axiom

Suggested priority: low

## What happens

Where an RDF file states an axiom plainly and annotates it over another blank node, ROBOT reads one axiom, the annotated one. owlmake does the same for most kinds, but keeps the plain axiom beside the annotated one for these two:

- a datatype defined by a data range that the file holds on two nodes:

  ```
  :D a rdfs:Datatype ; owl:equivalentClass [ a rdfs:Datatype ; owl:oneOf ( "a" ) ] , _:y .
  _:y a rdfs:Datatype ; owl:oneOf ( "a" ) .
  [ a owl:Axiom ; owl:annotatedSource :D ; owl:annotatedProperty owl:equivalentClass ; owl:annotatedTarget _:y ; rdfs:comment "a" ] .
  ```

- two classes stated disjoint by an `owl:AllDisjointClasses` without annotations and by an annotated `owl:disjointWith`:

  ```
  [ a owl:AllDisjointClasses ; owl:members ( :A :B ) ] .
  [ a owl:Axiom ; owl:annotatedSource :A ; owl:annotatedProperty owl:disjointWith ; owl:annotatedTarget :B ; rdfs:comment "a" ] .
  ```

Converted to functional syntax, owlmake writes `DatatypeDefinition(:D DataOneOf("a"))` and `DisjointClasses(:A :B)` besides the annotated axioms. ROBOT writes the annotated ones alone.

## What should happen

One axiom, the annotated one, as for the other kinds.

## Who is affected

An ontology written by a tool that states an axiom both ways. None is known. No statement is lost: there is one too many.

## Compared with

ROBOT 1.9.11, `convert` to functional syntax. Of 22 small Turtle files, one for each kind of axiom stated both ways, 20 are the same and these two are not.
