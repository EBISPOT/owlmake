#!/bin/bash
# catchup.sh: om for every case make has finished, then every comparison; prints only what is not explained
exec 9>/home/user/small-odk/catchup.lock; flock -n 9 || exit 0
W=/home/user/small-odk; cd $W
for m in results/*/*.odk.meta; do r=$(basename $(dirname $m)); c=$(basename $m .odk.meta); [ -e results/$r/$c.om.meta ] && continue
  [ -d prist-om/$r ] || bin/prep.sh $r; [ -d prist-om/$r ] || continue
  l=$(awk -F'\t' -v r=$r -v c=$c '$1==r&&$2==c{print $3}' lines.tsv); bin/run.sh $r om $c "om make $l" </dev/null >/dev/null; done
for d in results/*/; do r=$(basename $d); ls $d | grep -q "odk.meta" && ls $d | grep -q "om.meta" && python3 -I bin/compare.py $r; done > compare.log
grep -vE "^    (only_odk \S*tmp/plugins/|differs_as_reference_2|differs_reference_too_lines_same|differs\S*_label|differs\S*_time)| only \[" compare.log
