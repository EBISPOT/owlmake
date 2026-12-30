#!/bin/bash
# snapres.sh: snapres/, the results as they stand: for a case the last pass has not reached, owlmake's newest earlier run
cd /home/user/small-odk; rm -rf /home/user/small-odk/snapres; cp -a results snapres
awk -F'\t' '{print $1"/"$2}' lines.tsv | while read x; do [ -e snapres/$x.om.meta ] && continue
  o=$(ls -t old/om-68667692/$x.om.meta old/mixed/$x.om.meta 2>/dev/null | head -1); [ -n "$o" ] && cp -a ${o%meta}* snapres/$(dirname $x)/; done
