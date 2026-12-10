The release artefacts are built in another sequence than GNU make builds them in (ECTO: `.obo` before `.json`, and the OBO report last)

A build with one job runs a repository's recipe targets in the sequence GNU make runs them in: the goals in the order given, each after what it needs, depth-first in the order it lists them. The release artefacts are not built that way. They are taken out of the default goal and built together by the release pipeline, in the order `default_targets` lists them, and that list is the artefacts in the order the planner collected them — the release artefacts, the primary, the export formats — not the order the goal's prerequisites reach them in.

## Reproduce

ECTO at 1578d5e, in `src/ontology`, GNU Make 4.3:

```
make -n -B --debug=b IMP=false MIR=false PAT=false all | grep -o "Must remake target '[^']*'"
```

gives, for the eleven targets owlmake treats as release artefacts:

```
tmp/ecto-preprocess.owl ecto-base.owl reports/ecto-base.owl-obo-report.tsv ecto-full.owl ecto.owl
ecto.json ecto.obo ecto-base.json ecto-base.obo ecto-full.json ecto-full.obo
```

The sequence owlmake builds them in for the default goal (`build::artefact_sequence` over the plan resolved from the Makefile, and the same from the file alone):

```
tmp/ecto-preprocess.owl ecto-base.owl ecto-full.owl ecto.owl
ecto.obo ecto.json ecto-base.obo ecto-base.json ecto-full.obo ecto-full.json
reports/ecto-base.owl-obo-report.tsv
```

Two differences: each `.json` is made before its `.obo` by make and after it by owlmake, and make writes `reports/ecto-base.owl-obo-report.tsv` straight after `ecto-base.owl` (it is a prerequisite of `test`, which the goal names before the assets) where owlmake writes it last.

The targets that are not release artefacts are in make's order: `validate_idranges dosdp_validation reason_test … sparql_test robot_reports … test custom_reports … check_rdfxml_assets all_assets all_odk all` is the same sequence in both, restricted to the targets both have.

## Expected

Either the sequence is make's — the artefacts built where the goal's prerequisites reach them — or the plan says in so many words that the release is built as one group in a stated order, and what that order is taken from. Today the order is the planner's collection order, which no rule of the repository states.

## Not measured

Whether any artefact's bytes differ: nothing was built. In ECTO none of the eleven reads another's side output, so no difference is expected there; a repository whose test target writes a release file as a side effect (the case `default_targets` already orders `test` first for) is where it could matter. The other five repositories were not compared with make.

Measured on the branch `claude/issue-157-file-alone` (the sequence is the same before and after its changes for ECTO), repositories at the commits named in #157.
