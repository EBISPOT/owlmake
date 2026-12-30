A class that is the disjoint union of no classes makes a file owlmake cannot read back

## What happens

An ontology in RDF/XML, Turtle or OWL/XML can say that a class is the disjoint union of an empty list of classes. `om convert` writes that in functional syntax as

```
DisjointUnion(:U )
```

Functional syntax asks for two classes or more there, so the file is refused, by owlmake too:

```
Error: parsing none.ofn
Functional Syntax parse error
```

The OBO file of the same ontology has the line inside its `owl-axioms:` header and is refused as well, all of it: `the owl-axioms header clause is not an ontology in functional syntax`. Manchester syntax has no way to say it, and owlmake names the axiom it leaves out.

To see it: `om convert -i tests/fixtures/robot-1.9.11/disjoint-union-of-none.owl -o none.ofn`, then `om convert -i none.ofn -o none.owl`.

## What should happen

A file that owlmake writes is one it reads. Either owlmake reads `DisjointUnion(:U )` for what it says, or it writes the axiom in another way that means the same (the class is equivalent to `owl:Nothing`) and says so, or it leaves it out with a warning that names it.

## Who is affected

Nobody known. An empty list there is nearly always a mistake in a script that makes the ontology.

Suggested priority: low

## Compared with

ROBOT 1.9.11 in the image of ODK 1.7. It writes the same two lines and refuses both files too.
