#!/bin/bash
# timed.sh: the cases that hold the time of a build or a download and whose copies by make are gone: REPO CASE a line
cd /home/user/small-odk; for t in results/*/*.tsv; do r=$(basename $(dirname $t)); c=$(basename $t .tsv)
  awk -F'\t' '$1~/_time$/{print $2}' $t | while read f; do [ -e "trees/$r/$c.odk.up/$f" ] || { echo "$r $c"; break; }; done; done
