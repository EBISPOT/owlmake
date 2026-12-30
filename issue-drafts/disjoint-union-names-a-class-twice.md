A class that is the disjoint union of one class named twice is written with the class twice

## What happens

```
DisjointUnion(:A :B :B)
DisjointUnion(:C :D :E :D)
```

`om convert -i in.ofn -o out.ofn` writes the first line as it is. ROBOT writes `DisjointUnion(:A :B)`. Of the second line both write `:D` and `:E` once. So do both for `DisjointClasses(:F :G :F)` and `EquivalentClasses(:H :I :H)`: only a disjoint union of a single class is left with the class twice.

## What should happen

`om convert` writes each class of the union once, as it does for the other axioms.

## Who is affected

Anyone whose ontology says so, which only a mistake or a generated file does. The meaning is the same either way. The file differs from ROBOT's in that one line.

Suggested priority: low

Compared with: ROBOT 1.9.7 and 1.9.11, `convert` to functional syntax.
