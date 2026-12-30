#!/bin/bash
# cmp.sh: compare every case both sides have run since its last comparison, then drop the files that are explained
cd /home/user/small-odk; exec 8>cmp.lock; flock 8
for m in results/*/*.om.meta; do r=$(basename $(dirname $m)); c=$(basename $m .om.meta); t=results/$r/$c.tsv
  [ -e results/$r/$c.odk.meta ] || continue; [ -e $t ] && [ -z "$(find results/$r -name "$c.*.meta" -newer $t)" ] && continue
  ls trees/$r/$c.*.wk >/dev/null 2>&1 && continue
  python3 -I bin/compare.py $r $c > compared/$r.$c.log; cat compared/$r.$c.log; done | grep -vE "^    (only_odk \S*tmp/plugins/|differs_as_reference_2|differs_reference_too_lines_same|differs\S*_label|differs\S*_time|differs_as_a_repeat)| only \["
python3 -I bin/slim.py; df -h / | tail -1
