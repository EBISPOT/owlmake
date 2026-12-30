#!/bin/bash
# plandiff.sh OLD NEW FIXTURE...: the plan each binary writes of a fixture's tree, where the two differ
old=$1; new=$2; shift 2; S=/home/user/mondo/scratch/pd; mkdir -p $S
for d in "$@"; do f=/home/user/owlmake/tests/fixtures/plan-time/$d; for b in old new; do rm -rf $S/$b-$d; cp -r $f/tree $S/$b-$d; (cd $S/$b-$d; ${!b} make --regenerate --plan-only > $S/$b-$d.log 2>&1 || rm -f owlmake.yaml); done
cmp -s $S/old-$d/owlmake.yaml $S/new-$d/owlmake.yaml || { [ -e $S/old-$d/owlmake.yaml ] || [ -e $S/new-$d/owlmake.yaml ]; } && ! cmp -s $S/old-$d/owlmake.yaml $S/new-$d/owlmake.yaml && { echo "== $d"; diff $S/old-$d/owlmake.yaml $S/new-$d/owlmake.yaml | grep '^[<>]' | cut -c1-150 | head -12; }; rm -rf $S/old-$d $S/new-$d; done
