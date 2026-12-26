# Inputs and recorded answers for the open query, template and rule issues

Not part of owlmake. Each folder has made-up inputs and what ROBOT 1.9.11 (Java 21)
writes for them. Every recorded answer was the same in at least two runs of ROBOT, but
for `queries/109*`, `111*`, `121*`, `124*` and `125*`, which were run once.

- `run.sh OM`: runs the binary `OM` over `queries`, `rules` and `sets`, and counts what
  is identical to ROBOT.
- `queries`: #109, #111, #121 (no longer reproduce), #124, #125, #301, #358, and the
  queries of #123, which is about `om arq --results tsv` and has no recorded answer.
- `template`: tables for #252, over `in.ofn`, without recorded answers. ROBOT refuses
  `q1.tsv`, `q3.tsv`, `g1.*` and `g3.*`, which owlmake builds.
- `rules`: #642. `kNa` and `kNb` hold the same rules with their atoms in other orders.
  `kN` imports both. ROBOT keeps the first input's copy. `see.py` shows which is kept.
- `sets`: axioms whose members are a set, in documents that state the members in other
  orders. `sNNt` is one document that states some axioms twice.
- `definitions`: the generators used for #691. `two/gen.py` writes a node with each pair
  of forms, `random/gen.py` nodes with several definitions.
