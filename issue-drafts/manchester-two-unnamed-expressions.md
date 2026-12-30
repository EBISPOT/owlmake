Manchester syntax leaves out an axiom between two expressions that have no name, though the syntax has a place for it

## What happens

```
DisjointClasses(ObjectSomeValuesFrom(:p :B) ObjectSomeValuesFrom(:p :C))
EquivalentClasses(ObjectSomeValuesFrom(:q :B) ObjectSomeValuesFrom(:q :C))
```

`om convert -o out.omn` writes neither, and warns: `Manchester syntax cannot hold 2 axiom(s); they are not written`.

The syntax can hold them. It has sections of its own for axioms that belong to no single class, and owlmake writes them for three classes or more, and reads them for two:

```
DisjointClasses: 
    :p some :B, :p some :C
EquivalentClasses: 
    :p some :B, :p some :C
```

owlmake reads this file and gets both axioms.

## What should happen

owlmake writes the two axioms in those sections, as it does for three classes or more, and gives no warning.

## Who is affected

Anyone who converts to Manchester syntax an ontology with such an axiom. They are rare, and the warning names the first of them.

Suggested priority: low

## Compared with

ROBOT 1.9.11 in the image of ODK 1.7. It leaves both axioms out of the Manchester file and says nothing. It reads the file above, with both axioms, as owlmake does.
