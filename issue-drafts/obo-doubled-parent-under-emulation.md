A build that follows an ODK release writes a shared parent once where ROBOT writes it twice, for two classes with one short name

## What happens

`http://purl.obolibrary.org/obo/X_1` and `http://example.org/other/X_1` are two classes, and both are below `X_2`. ROBOT gives both the name `X:1`, so the file has one term with the parents of both, and the shared parent stands there twice:

```
[Term]
id: X:1
is_a: X:2
is_a: X:2
```

owlmake, in a build whose `owlmake.yaml` emulates ODK 1.7, writes `is_a: X:2` once. The same is true for ODK 1.6 and 1.6.1.

Without emulation this cannot happen since #1240: the second class has its address in full and a term of its own.

## What should happen

A build that emulates a release writes the bytes of its ROBOT, so the line stands there twice.

## Who is affected

No repository is known. It takes two classes that end in the same name, with the same parent.

Suggested priority: low

## Compared with

ROBOT 1.9.8, 1.9.10 and 1.9.11 of `obolibrary/odkfull:v1.6`, `v1.6.1` and `v1.7`.
