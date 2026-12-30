# `om owltools --merge-equivalence-sets` leaves a class that is equivalent to `owl:Thing` alone, and OWLTools merges it

Suggested priority: low.

## What happens

Where `:A` is equivalent to `owl:Thing`, OWLTools takes the two for a set to merge and gives the result a cross-reference to `http://www.w3.org/2002/07/owl#Thing`. On an ontology of three classes it stopped with an exception instead. owlmake leaves `:A` and its axiom as they are.

## What should happen

Probably what owlmake does: a class merged into `owl:Thing`, or the other way round, is no use to anyone. This is written down so that nobody has to find it again.

## Who is affected

Nobody known.

## Compared with

The OWLTools of `obolibrary/odkfull:v1.7`, on small ontologies.
