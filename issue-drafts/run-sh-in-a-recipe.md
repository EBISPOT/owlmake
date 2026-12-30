OBA's `oba_reports` still needs the ODK's `run.sh`, because a recipe line starts its command through that script

## What happens

A repository that moves to owlmake deletes its Makefile and the files the ODK put there, and `run.sh` is one of those files: it starts the ODK's Docker image and runs a command in it. OBA has a target of its own whose recipe goes through it:

```
oba_reports: $(CHECK_SPARQL)
	sh run.sh robot query -i $< --query ../sparql/oba-pato-report.sparql reports/oba-pato.csv --query ../sparql/oba-grouping-report.sparql reports/oba-grouping.csv
```

`om make --regenerate` writes the line into `owlmake.yaml` as it is: `sh run.sh robot query …`, with `requires: [sh]`. The plan says nothing of `run.sh`.
With `run.sh` deleted the step stops:

```
sh: 0: cannot open run.sh: No such file
```

## What should happen

`run.sh COMMAND` means "run COMMAND with the ODK's tools", and those are owlmake's own. The plan should have the command that `run.sh` was given (`robot query …`), so that the target runs without the script, without Docker and without the ODK. If the plan cannot do that for a line, it should refuse the target by name when it is written and say that the line needs `run.sh`.

## Who is affected

OBA (obophenotype/bio-attribute-ontology), for one target that a person runs by hand; neither its release nor its workflows use it. Any other repository with a recipe line that starts with `run.sh` has the same problem. None was looked for.

Suggested priority: low

Compared with: nothing was run in the ODK, since `run.sh` starts Docker and the image has none. The plan is of OBA at commit e316892c. The failure was seen in a repository of one rule with such a line, planned by owlmake and built without its Makefile.
