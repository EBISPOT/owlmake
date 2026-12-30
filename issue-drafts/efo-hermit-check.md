EFO's `hermit_check` fails with owlmake and passes with make: ROBOT 1.9.7's HermiT misses 15 subclass relations, and owlmake finds them also in a build that emulates ROBOT 1.9.7

## What happens

EFO has a target, `make hermit_check`, that its editors run after they change logical definitions. It builds the release twice, once with ELK and once with HermiT, and fails if the two differ.

With make it passes. With `om make hermit_check` it always fails:

```
hermit_check: the HermiT and ELK releases differ - see build/hermit-vs-elk.txt and build/hermit-check/
```

The cause is a fault of the HermiT inside ROBOT. It misses 15 subclass relations that follow from EFO, such as "labyrinthitis is a head and neck disorder". EFO knows this: it lists the 15 in `src/templates/elk_pruned.csv` and takes them out of its ELK release, so that both releases agree. owlmake's `reason -r hermit` finds the 15, so its HermiT release has them and its ELK release does not.

Six axioms show it:

```
Prefix(:=<http://x/>)
Prefix(obo:=<http://purl.obolibrary.org/obo/>)
Prefix(efo:=<http://www.ebi.ac.uk/efo/>)
Ontology(<http://x/chain.owl>
SubObjectPropertyOf(obo:RO_0004027 efo:EFO_0000784)
SubObjectPropertyOf(ObjectPropertyChain(obo:RO_0004027 obo:BFO_0000050) obo:RO_0004027)
InverseObjectProperties(efo:EFO_0000784 efo:EFO_0000785)
EquivalentClasses(:HeadDisorder ObjectSomeValuesFrom(efo:EFO_0000784 :Head))
SubClassOf(:Blepharitis ObjectSomeValuesFrom(obo:RO_0004027 :Eyelid))
SubClassOf(:Eyelid ObjectSomeValuesFrom(obo:BFO_0000050 :Head))
)
```

`reason -r hermit` should say that `:Blepharitis` is a `:HeadDisorder`:

| | says so |
|---|---|
| ROBOT 1.9.6, 1.9.7 and 1.9.8 | no (1.9.7 in three runs of three) |
| the same, with `efo:EFO_0000784` written as `:disease_location` | yes (1.9.7 in three runs of three) |
| ROBOT 1.9.7 with `-r ELK` | yes |
| owlmake, in a build whose plan says `emulate_robot_version: 1.9.7` | yes |

So ROBOT's answer depends on how a property is named. It is the same on every run.

## What should happen

EFO's plan says `emulate_robot_version: 1.9.7`. By the rule in `CLAUDE.md` ("What a tool gets wrong"), a build that emulates a release gets that release's faults. So `om make hermit_check` should pass on EFO, and `build/efo-hermit.owl` should be the file ROBOT 1.9.7 writes.

Without emulation nothing should change: owlmake's answer is the correct one.

The fault needs an entry in `src/emulation/list.rs`. `measurements/efo.md` (25 December, item 7) says where HermiT loses the relations: it drops a property chain from the automaton of a property that has a declared inverse, and whether it does depends on the order of a hash table over the property IRIs.

This was #284. It was closed on 25 December, before that rule was written, with the decision to keep owlmake's complete answer.

Until it is done, EFO can only make the check pass by changing its own files: it would have to stop taking the 15 rows of `elk_pruned.csv` out of its release.

## Who is affected

EFO's editors, whenever they run `make hermit_check`. No GitHub workflow of EFO runs it, and the release itself is built with ELK and is identical. Whether another repository that emulates a ROBOT release reasons with HermiT over such axioms was not checked.

Suggested priority: medium

## What it was compared with

EBISPOT/efo 00dd3dc2, `make hermit_check` in `obolibrary/odkfull:v1.5.1` with EFO's own ROBOT 1.9.7, against `om make hermit_check` from the plan alone, on dev 6d541234.

| file in `src/ontology/build` | make | owlmake |
|---|---:|---:|
| `efo.owl` (ELK) | 376,337,090 | 376,337,090, identical |
| `efo-hermit.owl` | 376,337,090 | 376,338,275 |
| `hermit-check/only_in_efo-hermit.tsv` | 52 (header only) | 1,017 (15 rows, those of `elk_pruned.csv`) |
| `hermit-check/only_in_efo.tsv` | 52 | 52, identical |
| `hermit-vs-elk.txt` | 13,897 | 15,397 |

On 25 December make gave files of the same sizes.
