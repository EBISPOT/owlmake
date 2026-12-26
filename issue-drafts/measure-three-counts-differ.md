# `measure` gives another number than ROBOT for three metrics

Suggested priority: low

## What happens

Three metrics of `om measure` differ from ROBOT 1.9.11 on small, ordinary inputs. They have separate causes.

1. `signature_entity_count` and `namespace_entity_count`, for an ontology with imports. ROBOT counts what the imports name too, although these two are meant to be about the ontology alone (the `_incl` metrics are the ones about its imports). owlmake counts the ontology alone.
2. `most_freq_concept` (with `--metrics all`). It should be the class named most often on the right of the subclass axioms. ROBOT means to add a class's uses up over all the axioms, but looks the running total up under the wrong text, so each axiom replaces the total of the one before. owlmake adds them up.
3. `tautology_count` (with `--metrics all`). `ClassAssertion(ObjectOneOf(:i :k) :i)` is always true. owlmake counts it as a tautology; ROBOT does not.

## What should happen

The same numbers as ROBOT, if the aim is the same file. In all three owlmake's number is the more sensible one, so this needs a decision: copy ROBOT, or keep the number and write down that it differs.

## Who is affected

A repository that compares or commits the output of `measure`. The first difference touches every ontology with imports that is measured without merging them first. The other two need `--metrics all`.

## How to reproduce

1. `om measure -i root.ofn --metrics extended -o out.tsv` with a catalog that maps the import to `below.ofn`:

       Prefix(:=<http://ex.org/>)
       Ontology(<http://ex.org/root.owl>
       Import(<http://ex.org/below.owl>)
       Declaration(Class(:A))
       Declaration(Class(:B))
       SubClassOf(:A :B)
       )

   and `below.ofn`:

       Prefix(:=<http://ex.org/>)
       Ontology(<http://ex.org/below.owl>
       Declaration(DataProperty(:e))
       SubClassOf(:Q :B)
       )

   `signature_entity_count` is 4 from ROBOT and 2 from owlmake.

2. `om measure -i freq.ofn --metrics all -o out.tsv`:

       Prefix(:=<http://ex.org/>)
       Ontology(<http://ex.org/freq.owl>
       SubClassOf(:F :D)
       SubClassOf(:G :H)
       SubClassOf(:K :H)
       )

   `most_freq_concept` is `http://ex.org/D` from ROBOT and `http://ex.org/H` from owlmake.

3. The same command over an ontology holding only `ClassAssertion(ObjectOneOf(:i :k) :i)`. `tautology_count` is 0 from ROBOT and 1 from owlmake.

All three were found while working on #708 and are not caused by the order of a set's members.
