#!/bin/bash
# up-odk.sh: uPheno's workflow lines with GNU Make, from a clean checkout with the import the workflow downloads
cd /home/user/measure; rm -rf up-odk2-tree; git clone -q upheno-src up-odk2-tree
gunzip -c upheno-in/merged_import.owl.gz > up-odk2-tree/src/ontology/imports/merged_import.owl
find up-odk2-tree -path up-odk2-tree/.git -prune -o -print0 | xargs -0 touch -h -d '2026-12-10 12:00:00'
touch -d '2026-12-10 12:05:00' up-odk2-tree/src/ontology/imports/merged_import.owl
export ENVS="-e ROBOT_JAVA_ARGS=-Xmx12G -e DEFAULT_BRANCH=master"
./run.sh odk up-odk2-tree up.prepare2.odk 'make prepare_dosdp_patterns_for_generation'
./run.sh odk up-odk2-tree up.test2.odk 'make IMP=false MIR=false test'
echo finished
