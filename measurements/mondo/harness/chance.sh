#!/bin/bash
# chance.sh DIR N 'COMMAND writing OUT': runs the reference command N times over one input; OUT is replaced by run1, run2…
set -e; d=$1; n=$2; c=$3
docker run --rm --cpu-shares 128 -v $d:/w -w /w odk16 bash -e -c "for i in \$(seq 1 $n); do ${c//OUT/run\$i}; done"
cd $d; ls run* > /dev/null; md5sum run*
