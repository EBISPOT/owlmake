`om owltools` loses the note on an axiom that says individuals are different, in RDF/XML and Turtle

## What happens

```
DifferentIndividuals(Annotation(rdfs:comment "checked by hand") :i :j :k)
```

`om owltools in.ofn -o -f owl out.owl` writes the axiom without the comment, and says nothing. So does `-f ttl`. It is so for any number of individuals that have names. The other formats keep it. `om convert` keeps it in every format.

## What should happen

The comment is written, as `om convert` writes it. OWLTools loses it too, and by the rule in #1220 owlmake copies such a loss only where a file emulates the ODK release whose tool has it, and the loss is on the list of what is copied.

## Who is affected

A build that runs `owltools` over an ontology with a comment on such an axiom and writes RDF/XML or Turtle. None is known.

Suggested priority: low

## Compared with

The OWLTools of ODK 1.7. Its RDF/XML and Turtle have no comment either; its functional syntax, OWL/XML, Manchester syntax and OBO have it. A related question about a comment that has a comment of its own was closed in #1053, where owlmake keeps it.
