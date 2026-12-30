#!/bin/bash
# up-prep.sh SIDE TREE [CASE]: a clean checkout of uPheno as its workflow has it before `test`: the released import, then the patterns assembled; the case is edited last
cd /home/user/measure; SIDE=$1 T=$2 CASE=${3:-}
[ -d $T ] || git clone -q upheno-src $T
git -C $T checkout -q -- . ; git -C $T clean -fdxq
if [ $SIDE = om ]; then cp ${PLAN:-up-owlmake.yaml} $T/owlmake.yaml; rm -f $T/src/ontology/{Makefile,upheno.Makefile,upheno-odk.yaml}; fi
P=$T/src/patterns/dosdp-patterns; rm -f $P/*.yaml; cp $T/src/curation/changed-patterns/*.yaml $P/; rm -f $P/*-modified.yaml; cp $T/src/patterns/dosdp-patterns-curated/*.yaml $P/
gunzip -c upheno-in/merged_import.owl.gz > $T/src/ontology/imports/merged_import.owl
find $T -path $T/.git -prune -o -print0 | xargs -0 touch -h -d '2026-12-10 12:00:00'
touch -d '2026-12-10 12:05:00' $T/src/ontology/imports/merged_import.owl; touch -d '2026-12-10 12:10:00' $P/*.yaml
[ -z "$CASE" ] || python3 -I cases/$CASE $T
