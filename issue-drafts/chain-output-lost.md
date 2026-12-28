# When a later command of a ROBOT line fails, the file an earlier one wrote is not there

Suggested priority: low

Found while fixing #861.

## What happens

In a recipe such as `robot merge -i a.ofn -o o.ofn verify --queries some.rq`, where the check finds something, the target fails, as it should. But `o.ofn`, which `merge` wrote before the check, is not there.

## What should happen

GNU Make with ROBOT 1.9.11 leaves `o.ofn`, unless the Makefile has `.DELETE_ON_ERROR`. owlmake leaves it too when the two commands are on two recipe lines.

## Who is affected

Someone who opens the file to see what the check found. Whether the build succeeds is the same.

## How to reproduce

`some.rq`: `SELECT ?s WHERE { ?s ?p ?o }`. Makefile:

```
o.ofn: a.ofn
	robot merge -i a.ofn -o o.ofn verify --queries some.rq
```

`om make o.ofn`, then look for `o.ofn`.
