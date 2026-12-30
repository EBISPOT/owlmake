After a rename makes two properties one, a query finds a comment on a nameless thing

## What happens

An ontology says that two properties are equivalent, with a comment on that axiom. `om rename` then gives both the same name, so the axiom says nothing and is written in no RDF file. A query that follows in the same command still finds the comment, on a nameless thing that has nothing else:

```
EquivalentObjectProperties(Annotation(rdfs:comment "o") :p :q)
```

`om rename -i in.ofn --mapping :q :p query --query comments.rq out.csv`, with the names in full, gives `_:b0,o`. Followed by `query --update`, the comment ends up in the file that is written, as a statement about a nameless thing.

It is so for two equivalent object properties and for two data properties. Equivalent classes and individuals that are the same leave nothing behind.

## What should happen

The comment is gone with the axiom it was on.

## Who is affected

Someone who merges two properties with `rename` and queries or updates the result in the same command. None is known.

Suggested priority: low

## Compared with

ROBOT 1.9.11 in the image of ODK 1.7. Its query finds no such comment.
