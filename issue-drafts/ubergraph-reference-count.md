# The reference counts and information content of `om ubergraph` count one class several times

Suggested priority: medium

## What happens

`om ubergraph` gives every term a reference count, and works out the term's information
content from it. It counts links. When one class is linked to a term by several
properties, that class is counted once for each of them.

Ubergraph's own build (its `ic.dl`) counts the classes that refer to a term, each once,
whatever the number of properties. A property usually has properties above it, and the
graph holds a link for each, so the difference is common.

Running `ic.dl` over the graph `relation-graph` writes for the published files, against
`om ubergraph` over the same files, the terms whose reference count is the same are:

- `ro.owl`: 42 of 58
- `po.owl` (its imports taken out): 1,910 of 2,001
- `cl-base.owl`: 5,005 of 5,688

For the other terms the count is too high, and the information content comes out lower
than Ubergraph's.

## What should happen

The reference count of a term is the number of classes that refer to it, each counted
once. The information content follows from that.

## Who is affected

Anyone who compares the `normalizedInformationContent` or `referenceCount` that owlmake
writes with those of the published Ubergraph, or who ranks terms by them.
`om information-content --relations`, which says it gives Ubergraph's numbers, counts the
same way.

## How to reproduce

`count.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/count.owl>
Declaration(Class(:finger))
Declaration(Class(:hand))
Declaration(Class(:arm))
Declaration(ObjectProperty(:part_of))
Declaration(ObjectProperty(:overlaps))
SubObjectPropertyOf(:part_of :overlaps)
SubClassOf(:finger ObjectSomeValuesFrom(:part_of :hand))
)
```

```
om ubergraph --offline -i count.ofn -o out
grep hand out/information-content.nt
```

Two classes refer to the hand: the finger, and the hand itself. owlmake writes a reference
count of 3 and an information content of 0. Ubergraph's `ic.dl` gives 2 and 36.907.

In `src/ubergraph/ic.rs`, counting distinct pairs of subject and object would also replace
the line there that skips a class's links to itself.
