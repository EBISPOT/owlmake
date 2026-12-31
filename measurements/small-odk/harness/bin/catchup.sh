#!/bin/bash
# catchup.sh: om for every case make has finished, then every comparison; prints only what is not explained
exec 9>/home/user/small-odk/catchup.lock; flock -n 9 || exit 0
W=/home/user/small-odk; cd $W
for m in results/*/*.odk.meta; do r=$(basename $(dirname $m)); c=$(basename $m .odk.meta); [ -e results/$r/$c.om.meta ] && continue
  # the plan file is of the binary that reads it
  [ "$(cat plans/$r.binary 2>/dev/null)" = "$(sha256sum om/om | cut -c1-12)" ] || { bin/prep.sh $r && sha256sum om/om | cut -c1-12 > plans/$r.binary; }; [ -s plans/$r.yaml ] || continue
  l=$(awk -F'\t' -v r=$r -v c=$c '$1==r&&$2==c{print $3}' lines.tsv); bin/run.sh $r om $c "om make ${l//"&& make "/"&& om make "}" </dev/null >/dev/null; done
# a case is compared when a run of it is newer than its last comparison
mkdir -p compared; : > compare.log; for m in results/*/*.om.meta; do r=$(basename $(dirname $m)); c=$(basename $m .om.meta); t=results/$r/$c.tsv
  [ -e results/$r/$c.odk.meta ] || continue; [ -e $t ] && [ -z "$(find results/$r -name "$c.*.meta" -newer $t)" ] && continue
  python3 -I bin/compare.py $r $c > compared/$r.$c.log; cat compared/$r.$c.log >> compare.log; done
grep -vE "^    (only_odk \S*tmp/plugins/|differs_as_reference_2|differs_reference_too_lines_same|differs\S*_label|differs\S*_time|differs_as_a_repeat)| only \[" compare.log
