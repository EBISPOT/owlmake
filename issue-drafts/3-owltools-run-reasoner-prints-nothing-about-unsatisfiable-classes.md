# `om owltools --run-reasoner` prints nothing about unsatisfiable classes unless `-u` is given

Suggested priority: low.

## What happens

With an ontology in which `:A` and `:B` are unsatisfiable, `om owltools x.ofn --reasoner elk --run-reasoner` prints `Consistent? true` and no line about either. OWLTools prints that each is equivalent to `Nothing` and to the other: `INFERENCE: A A EquivalentTo Nothing Nothing`. In the same way, for a class equivalent to `owl:Thing`, OWLTools prints `INFERENCE: A A EquivalentTo Thing Thing`, and owlmake prints no such line.

With `-u` both list the classes as `UNSAT:` and stop. OWLTools lists them in the order of a hash table, owlmake by name.

## What should happen

The lines OWLTools prints. A person reading owlmake's log now takes the ontology for a coherent one.

## Who is affected

A repository that runs `owltools --run-reasoner` without `-u` and reads the log. None is known.

## Compared with

The OWLTools of `obolibrary/odkfull:v1.7`, on ontologies of three to eight classes.
