# `merge --annotate-derived-from true` drops the annotations of a SWRL rule in ROBOT, and keeps them in owlmake

Suggested priority: low

## What happens

With `--annotate-derived-from true`, a merge notes on each axiom which ontology it came from. On an ordinary axiom that note is added to the annotations the axiom has. On a SWRL rule ROBOT puts the note in place of them, so a rule with a comment loses the comment. owlmake keeps the comment and adds the note.

## What should happen

This needs a decision. ROBOT's result loses information, and it comes from a flaw in the library ROBOT uses. owlmake's output is the better one, but it is not ROBOT's.

## Who is affected

Only an ontology that has SWRL rules with annotations and is merged with this option. No repository is known to do that.

## How to reproduce

`rule.ofn`:

    Prefix(:=<http://ex.org/>)
    Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
    Ontology(<http://ex.org/rule.owl>
    Declaration(Class(:A))
    Declaration(Class(:B))
    DLSafeRule(Annotation(rdfs:comment "why") Body(ClassAtom(:A Variable(<urn:swrl:var#x>))) Head(ClassAtom(:B Variable(<urn:swrl:var#x>))))
    )

Then:

    om merge -i rule.ofn --annotate-derived-from true -o out.ofn

The rule ROBOT 1.9.11 writes has only `prov:wasDerivedFrom`. The one owlmake writes has `rdfs:comment` as well.
