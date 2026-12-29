#!/bin/bash
cd /home/user/measure; P="-e GIT_CONFIG_COUNT=1 -e GIT_CONFIG_KEY_0=safe.directory -e GIT_CONFIG_VALUE_0=*"
for d in dry-final dry2-final; do docker run --rm $P -v $PWD/hpo-dry-om:/work -v $PWD/$d:/out -v $PWD/final:/opt/om -v $PWD/dryrun2.sh:/dryrun.sh om-bare /dryrun.sh om > $d/om.log 2>&1; python3 -I drycmp2.py $d > $d.result; done; echo finished >> dry2-final.result
