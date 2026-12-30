OWLTools' HermiT also misses relations that follow from property chains, and not the same ones as ROBOT's

## What happens

#1262 is about the HermiT in ROBOT. OWLTools has an older one of its own, 1.3.8.413, with the same kind of fault. For `tests/fixtures/emulation/inputs/chain-numbered.ofn`, OWLTools with `--reasoner hermit --run-reasoner` infers nothing, though `Blepharitis` is a `HeadDisorder`. With the property called `http://x/disease_location` it says so.

It is not always the same relations. In one of 13 generated ontologies OWLTools finds a relation that ROBOT's HermiT misses.

owlmake reproduces only ROBOT's losses. The commands of OWLTools that owlmake answers with HermiT find everything, also in a build that emulates an ODK release. That is the release runner (`ontology-release-runner --reasoner hermit`); `--run-reasoner` does not use HermiT at all yet, which is an issue of its own.

## What should happen

In a build that emulates an ODK release, these commands miss what the OWLTools of that release misses. Without emulation nothing changes.

## Who is affected

A repository that emulates a release and asks OWLTools for HermiT. None is known.

Suggested priority: low

Compared with: OWLTools of `obolibrary/odkfull:v1.6.1`. The release runner itself was not run.
