# `measure` counts a class differently when its IRI has characters such as `.` or `(` in it

Suggested priority: low

Found while fixing #719.

## What happens

Two of the numbers `measure` writes are made by looking for a class's IRI in the text of an
axiom: the longest axiom (`axiom_length_max`) and the most frequent class
(`most_freq_concept`). ROBOT reads the IRI as a search pattern there, in which `.` stands
for any character and brackets group. owlmake looks for the IRI as it is written.

So an IRI with such a character in it can be counted differently:

- With the classes `a.b` and `a_b`, ROBOT finds `a.b` wherever `a_b` is. In the example
  below it says that `a.b` is the most frequent class, and owlmake says `a_b`.
- With a class `part(d)`, ROBOT never finds the class. In the second example it gives 2 as
  the length of the longest axiom, and owlmake gives 3.

ROBOT gave the same numbers in each of three to five runs.

## What should happen

This needs a decision. What ROBOT does looks like a mistake in ROBOT. If the table is to be
the same as ROBOT's, owlmake has to read the IRI as a pattern too.

## Who is affected

An ontology with two classes whose IRIs are the same but for a character that a pattern
reads as "any character", or with a class that has a bracket, `?`, `*` or `+` in its IRI.
OBO identifiers have none of these characters after the host name.

## How to reproduce

`m.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/m.owl>
Declaration(Class(<http://example.org/(d)>))
Declaration(Class(:a.b))
Declaration(Class(:a_b))
Declaration(ObjectProperty(:p))
SubClassOf(<http://example.org/(d)> ObjectSomeValuesFrom(:p <http://example.org/(d)>))
SubClassOf(:a.b :a_b)
)
```

`m2.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/m2.owl>
Declaration(Class(<http://example.org/part(d)>))
Declaration(Class(:whole))
Declaration(Class(:thing))
Declaration(ObjectProperty(:in))
SubClassOf(<http://example.org/part(d)> ObjectSomeValuesFrom(:in <http://example.org/part(d)>))
SubClassOf(:whole :thing)
)
```

```
om measure -i m.ofn --metrics all -f tsv -o m.tsv
om measure -i m2.ofn --metrics all -f tsv -o m2.tsv
grep most_freq_concept m.tsv
grep axiom_length_max m2.tsv
```

and the same with `robot` (1.9.11) in place of `om`.
