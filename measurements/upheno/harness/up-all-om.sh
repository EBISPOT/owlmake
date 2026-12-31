#!/bin/bash
# up-all-om.sh BIN: with BIN/om, uPheno's plan, then every line, case and dry run of owlmake's side
cd /home/user/measure; B=$1; export PLAN=up-owlmake-$B.yaml OMBIN=$B; rm -f up-all-om.log
( [ -d up-plan-tree ] || git clone -q upheno-src up-plan-tree; cd up-plan-tree; git checkout -q .; git clean -fdxq; cd src/ontology
  s=$(date +%s); ../../../$B/om make --plan-only --regenerate > ../../../up-plan-$B.txt 2>&1; echo "plan exit $? $(( $(date +%s)-s ))s"; cp ../../owlmake.yaml ../../../$PLAN ) > up-plan-$B.log 2>&1
rm -rf out/up.*.om
./up-lines.sh om upown2-om-tree up-own-b.tsv om-java > up-own-b-$B.log 2>&1 & W=$!
./up-lines.sh om upown-om-tree up-light-java.tsv om-java > up-light-$B.log 2>&1
./up-lines.sh om upc-om-tree up-cases.tsv > up-cases-$B.log 2>&1
./up-lines.sh om upi-om-tree up-imports.tsv > up-imports-$B.log 2>&1; rm -rf upi-om-tree out/up.i.import.om/files
P="-e GIT_CONFIG_COUNT=1 -e GIT_CONFIG_KEY_0=safe.directory -e GIT_CONFIG_VALUE_0=*"
for d in updry:dryrun.sh updry2:dryrun2.sh; do D=${d%%:*}; rm -rf $D/om $D/om.status; ./up-prep.sh om updry-om-tree; docker run --rm $P -v $PWD/updry-om-tree:/work -v $PWD/$D:/out -v $PWD/$B:/opt/om -v $PWD/${d##*:}:/dryrun.sh om-bare /dryrun.sh om > $D/om.log 2>&1; done
wait $W  # `test` is timed alone, so it comes last
./up-om.sh $B $PLAN > up-test-$B.log 2>&1; rm -rf up-om-tree
echo finished > up-all-om.log
