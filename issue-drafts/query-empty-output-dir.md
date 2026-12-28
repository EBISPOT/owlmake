# `query --output-dir ""` is refused, where ROBOT writes into the current folder

Suggested priority: low

Found while fixing #843.

## What happens

`om query --queries classes.rq --output-dir ""` stops with "a value is required for
'--output-dir <OUTPUT_DIR>' but none was supplied". ROBOT 1.9.11 takes the empty name as the
current folder and writes `classes.csv` there.

`om verify` takes an empty name since #843.

## What should happen

`om query` takes an empty `--output-dir` as the current folder, as ROBOT does.

## Who is affected

A Makefile whose recipe says `--output-dir "$(SOME_FOLDER)"` with a variable that is empty.
None of the repositories compared so far has one.

## How to reproduce

`q.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/q.owl>
Declaration(Class(:a))
)
```

`classes.rq`:

```
SELECT ?c WHERE { ?c a <http://www.w3.org/2002/07/owl#Class> }
```

```
om query -i q.ofn --queries classes.rq --output-dir ""
robot query -i q.ofn --queries classes.rq --output-dir ""
```
