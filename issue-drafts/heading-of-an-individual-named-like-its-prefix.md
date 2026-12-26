# In functional syntax, the heading of an individual named exactly like its prefix spells out the address

Suggested priority: low

## What happens

The comment line above an individual whose address is exactly what a prefix stands for has the full address: `# Individual: <http://example.org/> (<http://example.org/>)`.

## What should happen

ROBOT 1.9.11 writes `# Individual: ex: (ex:)`. Only the comment differs. Classes are right already.

## Who is affected

Dublin Core terms, where it is the only difference left in functional syntax.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:A a owl:Class .
ex: a ex:A .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
