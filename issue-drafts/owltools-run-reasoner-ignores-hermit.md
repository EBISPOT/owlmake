`om owltools --reasoner hermit --run-reasoner` does not use HermiT and leaves out relations OWLTools finds

## What happens

`om owltools` takes `--reasoner hermit` (and `--run-reasoner -r hermit`) and then lists what its reasoner for the EL profile infers. That one does not read inverse properties, among other things, so relations are missing from the `INFERENCE:` lines and from what `--assert-implied` states. Nothing is said about it.

A small case:

```
Prefix(:=<http://x/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://x/o.owl>
SubObjectPropertyOf(:q :r)
InverseObjectProperties(:p :i)
InverseObjectProperties(:i :q)
SubClassOf(:D ObjectSomeValuesFrom(:p :E))
EquivalentClasses(:Def ObjectSomeValuesFrom(:r :E))
)
```

`:p` and `:q` are both the inverse of `:i`, so they are the same, and `:D` is below `:Def`. `om reason -r hermit` says so. `om owltools in.ofn --reasoner hermit --run-reasoner --assert-implied` does not.

Over 13 generated ontologies with chains and inverses, OWLTools printed 147 `INFERENCE:` lines and owlmake 59.

## What should happen

`--run-reasoner` uses the reasoner that was named, as `--reasoner-query` does.

## Who is affected

A repository that runs OWLTools with `--reasoner hermit --run-reasoner` over an ontology with inverse properties. No workflow is known that does; those that name a reasoner here name `elk`.

Suggested priority: medium

Compared with: OWLTools of `obolibrary/odkfull:v1.6.1` (HermiT 1.3.8.413).
