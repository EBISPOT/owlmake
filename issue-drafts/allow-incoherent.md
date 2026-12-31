`om reason --allow-incoherent` drops the parents of a class that contradicts itself, and with them the contradiction

What happens

`--allow-incoherent` is an option of owlmake's own: go on although a class can have no members. An ontology says that `X_1` is below `X_2`, `X_3` and `X_4`, and that nothing is both an `X_2` and an `X_3`. So `X_1` contradicts itself.

`om reason -r ELK --allow-incoherent` names `X_1` in an error line and writes the ontology. In the file `X_1` is below `owl:Thing` and nothing else: all three parents are gone. Read again, the ontology has no contradiction left, so the next check passes.

What should happen

The three parents stay. They were stated, nothing else in the file says them, and they are what a person needs to find the mistake.

Who is affected

Anyone who uses the option to look at an ontology that has such a class. No repository looked at for this work uses it.

Suggested priority: medium

Compared with

Nothing: ROBOT 1.9.11 has no such option and stops at such an ontology. `om reduce` over the same file keeps the three parents, as ROBOT's `reduce` does. Seen on owlmake's `dev` of 30 December 2026. Found while fixing #1243.
