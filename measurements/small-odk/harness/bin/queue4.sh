#!/bin/bash
# queue4.sh: once queue3.sh has ended, make's first run again for the cases of timed.sh
cd /home/user/small-odk; while pgrep -f "^/bin/bash bin/(queue|queue3).sh" >/dev/null; do sleep 10; done
bin/timed.sh > timed.txt; while read -r r c; do mkdir -p old/timed/$r; mv results/$r/$c.odk.* old/timed/$r/
  bin/run.sh $r odk $c "make $(awk -F'\t' -v r=$r -v c=$c '$1==r&&$2==c{print $3}' lines.tsv)" </dev/null; done < timed.txt
