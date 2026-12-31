Two small things left in `om reason` and `om extract` after #1243: stated subclass lines marked as inferred, and a branch with a cycle below it refused

What happens

1. `om reason --annotate-inferred-axioms true` is to mark what the reasoner adds with `is_inferred "true"`. A line that a person had stated is marked too, where the reasoner finds it again: `X_1` below `X_2`, stated, comes out marked as inferred, and the unmarked line is gone. After that nobody can tell which lines a person wrote.

2. `om extract --method MIREOT --branch-from-term` refuses a term that has a cycle below it, such as `R_1` below `R_2` and `R_2` below `R_1`. It says "the hierarchy below … makes a cycle", and writes nothing.

What should happen

1. A stated line stays as it was stated, and only lines the reasoner adds are marked.
2. Each term of the cycle is brought once, and the module is written.

Who is affected

Few people. The first is reached only with that option, which the standard ODK build does not use. The second needs two terms that are each below the other, which most ontologies avoid.

Suggested priority: low

Compared with

ROBOT 1.9.11 (image odkfull v1.7). It marks stated lines in the same way, and it fails on the cycle after running out of stack, so owlmake would keep the first only for a repository that follows an ODK release. Found while fixing #1243.
