#!/bin/bash
# up-om.sh BIN PLAN [IMAGE]: uPheno's workflow lines with owlmake, from a clean checkout with the import the workflow downloads
cd /home/user/measure; export OMBIN=$1 ENVS="-e ROBOT_JAVA_ARGS=-Xmx12G -e DEFAULT_BRANCH=master -e OWLMAKE_MEM_FLOOR_GIB=1"; T=up-om-tree
rm -rf $T; git clone -q upheno-src $T; cp $2 $T/owlmake.yaml; rm $T/src/ontology/{Makefile,upheno.Makefile,upheno-odk.yaml}
gunzip -c upheno-in/merged_import.owl.gz > $T/src/ontology/imports/merged_import.owl
find $T -path $T/.git -prune -o -print0 | xargs -0 touch -h -d '2026-12-10 12:00:00'
touch -d '2026-12-10 12:05:00' $T/src/ontology/imports/merged_import.owl
./run.sh om $T up.prepare.om 'om make prepare_dosdp_patterns_for_generation' ${3:-}
./run.sh om $T up.test.om 'om make IMP=false MIR=false test' ${3:-}
echo finished
