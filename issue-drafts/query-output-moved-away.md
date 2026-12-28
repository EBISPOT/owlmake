# A recipe that moves away the `-o` file of a `query` builds, where it fails under make

Suggested priority: low

Found while fixing #958.

## What happens

`query` writes no ontology to its `-o` file unless it runs an update. A recipe that then
moves that file stops under make, since there is no such file. owlmake builds the target
all the same, and writes the ontology to it.

## What should happen

The recipe should fail in owlmake as well, at the `mv`.

## Who is affected

Only a recipe that never worked under make, so probably nobody. It hides a mistake from
whoever writes a new recipe.

## How to reproduce

```
x.ofn: src.ofn
	robot query -i src.ofn --query q.rq q.tsv -o x.tmp.ofn && mv x.tmp.ofn $@
```

`make x.ofn` with ROBOT 1.9.11 fails: `mv: cannot stat 'x.tmp.ofn'`. `om make x.ofn`
succeeds and writes `x.ofn`.
