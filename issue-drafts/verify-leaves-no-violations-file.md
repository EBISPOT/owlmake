# `verify` leaves no file of what it found when it is given no output folder

Suggested priority: low

Found while fixing #794.

## What happens

`robot verify` writes what each failing query found to a CSV file named after the query. Without `--output-dir` it writes the file in the folder it runs in. owlmake writes the file only when `--output-dir` is given, so without it there is none.

## What should happen

`verify --queries parents.rq` with a violation leaves `parents.csv` in the current folder, whether or not the violation fails the command.

## Who is affected

A repository whose recipe or script reads that file after a check has failed. What the check found is on the console in either case.

## How to reproduce

With an ontology that holds one subclass statement, and `parents.rq`:

```sparql
SELECT ?s ?o WHERE { ?s <http://www.w3.org/2000/01/rdf-schema#subClassOf> ?o }
```

`robot verify -i edit.ofn --queries parents.rq` (ROBOT 1.9.11) fails and leaves `parents.csv` with two lines. `om verify` with the same arguments fails too and leaves nothing.
