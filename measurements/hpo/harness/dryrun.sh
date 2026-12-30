#!/bin/bash
# dryrun.sh SIDE: -n for every concrete target name, from a clean checkout; one file per target
cd /work/src/ontology; mkdir -p /out/$1; rm -f /out/$1.status; i=0
while read -r t; do i=$((i+1)); f=/out/$1/$(printf %04d $i)
  if [ $1 = odk ]; then make -n "$t" > $f 2> $f.err; else /opt/om/om make -n "$t" > $f 2> $f.err; fi; echo "$t	$?" >> /out/$1.status
done < /out/targets.txt
