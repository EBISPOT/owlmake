#!/bin/bash
# sweep.sh: put aside every result of owlmake's that is not of the binary om/om, so that catchup.sh runs it again
cd /home/user/small-odk; N=$(sha256sum om/om | cut -c1-12); n=0
for m in results/*/*.om.meta; do r=$(basename $(dirname $m)); c=$(basename $m .om.meta); [ "$(cut -c1-12 results/$r/$c.om.binary)" = $N ] && continue
  mkdir -p old/mixed/$r; mv results/$r/$c.om.* old/mixed/$r/; n=$((n+1)); done; echo "set aside $n"
