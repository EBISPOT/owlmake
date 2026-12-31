Three small places left after #1242: a line `:p a rdf:Property` is dropped in silence, `om owltools -f omn` drops general axioms, and JSON under ODK 1.5 lists terms ROBOT 1.9.5 leaves out

Found while fixing #1242. No repository is known to have any of the three.

## What happens

**1. A property that is only an `rdf:Property` vanishes without a message.** Over a Turtle file with `:p a rdf:Property .`, `om convert -i x.ttl -o x.ofn` writes nothing about `:p` and says nothing. A class that is only an `rdfs:Class` is declared a class in the same run. Under `--strict` the line is now named and the command fails, so only a run without `--strict` loses it. ROBOT does the same.

**2. `om owltools x.ofn -o -f omn x.omn` leaves out an axiom about an unnamed class, and what annotates a declaration.** Over

```
SubClassOf(ObjectIntersectionOf(:X_2 ObjectSomeValuesFrom(:R_1 :X_3)) :X_1)
Declaration(Annotation(rdfs:comment "d") Class(:Y_1))
```

it prints that Manchester syntax cannot hold them. It can: `om convert -i x.ofn -o x.omn` writes both. The loss is OWLTools' own.

**3. A build that emulates ODK 1.5.0 has more terms in its JSON than ROBOT 1.9.5 writes.** That ROBOT leaves a term out of `nodes` where it has no label and no other annotation, though an edge names it; owlmake lists it, as ROBOT 1.9.7 of ODK 1.5.4 and later ones do. This belongs with the differences listed in #1255.

## What should happen

1. The line is read as far as it can be, or named in a message.
2. `om owltools` writes what `om convert` writes, and OWLTools' file only in a build that emulates an ODK release, as an entry of `src/emulation/list.rs`.
3. Under ODK 1.5.0 the JSON has the terms ROBOT 1.9.5 lists.

## Who is affected

1. A repository that takes in RDF files which are not written as OWL. 2. Nobody known. 3. The two repositories on ODK 1.5.0 itself, gallont and xpo, if they release JSON.

Suggested priority: low

Compared with: ROBOT 1.9.11 and OWLTools of `obolibrary/odkfull:v1.7` for 1 and 2 (same files as owlmake), ROBOT 1.9.5 of v1.5 and 1.9.7 of v1.5.4 for 3.
