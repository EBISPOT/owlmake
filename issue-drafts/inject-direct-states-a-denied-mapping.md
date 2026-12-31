`sssom:inject --direct` states a mapping that says "not" as if it said "yes"

## What happens

A mapping set can deny a mapping: the row has `Not` in the column `predicate_modifier`. `sssom:inject --direct` puts the mappings of a set into an ontology as axioms, and does so with a denied one too. This row

```
X:0000003	owl:equivalentClass	Not	Y:0000003	semapv:ManualMappingCuration
```

becomes

```
EquivalentClasses(Annotation(… mapping_justification …) Annotation(sssom:predicate_modifier sssom:NegatedPredicate) X:0000003 Y:0000003)
```

The note "NegatedPredicate" is only an annotation. A reasoner does not read it, so it takes the two classes for equal, and everything below one of them for a part of the other. A denied `rdfs:subClassOf` becomes a `SubClassOf` in the same way.

This is what #1245 found and changed in `sssom convert -O owl`; the ROBOT command `sssom:inject` is another program and was not part of it.

## What should happen

Without emulation, `--direct` states no axiom for a mapping that is denied. The mapping should not vanish silently either: owlmake could keep it as an annotation, as it does for a mapping with a predicate that is no axiom, or name it in a warning.

A build that emulates ODK 1.6, 1.6.1 or 1.7 keeps the plugin's `SubClassOf`, by an entry in `src/emulation/list.rs`. (The plugin loses every `owl:equivalentClass`, denied or not. That is on the list already, as `DirectEquivalenceIsLost`, so only owlmake without emulation states the denied one.)

## Who is affected

A repository that runs `sssom:inject --direct` on a set with denied mappings and an `owl:equivalentClass` or `rdfs:subClassOf` among them. Of the mapping sets of MONDO, UBERON and uPheno only UBERON's `src/mappings/biomappings.sssom.tsv` has denied mappings: 14 of its 603 rows, all `skos:exactMatch`, which `--direct` writes as an annotation. So no file of these three changes today.

Suggested priority: medium

Compared with: `sssom:inject --direct` of ROBOT 1.9.8 in the image of ODK 1.6 and of ROBOT 1.9.11 in that of ODK 1.7, on a set with one denied `rdfs:subClassOf` and one denied `owl:equivalentClass`. Both write the `SubClassOf`, and owlmake writes the bytes of 1.7 when it emulates it.
