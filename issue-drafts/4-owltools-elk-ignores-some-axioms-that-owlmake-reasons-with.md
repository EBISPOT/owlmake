# `om owltools` draws conclusions from property ranges, which the ELK inside OWLTools does not

Suggested priority: low. It needs a decision: the difference is that owlmake finds more, and what it finds is right.

## What happens

`uberon-partview.owl` and `uberon-exprview.owl`, made with `--bpvo`, each have nine superclasses that OWLTools' files don't have. All nine come from the range that RO states for "lumen of" (`RO_0002571`). OWLTools has ELK 0.4.3 inside, which ignores ranges and says so in its log. Without the ranges the nine are the same in both.

That ELK also ignores disjoint unions, "has self" restrictions and lists of individuals, and takes `owl:topObjectProperty` for a property like any other. `--run-reasoner` and `--merge-equivalence-sets` differ in the same way.

## What should happen

To be decided. Either owlmake keeps the conclusions, which are correct, or `om owltools` leaves these axioms out when it reasons, and its files are then the same as OWLTools' but say less.

## Who is affected

UBERON, in these two files: nine lines of about 176,000 in each.

## Compared with

The OWLTools of `obolibrary/odkfull:v1.7`, on UBERON's latest release and on small ontologies, one for each kind of axiom.
