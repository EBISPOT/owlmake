#!/bin/bash
# ref.sh REPO...: each line of lines.tsv for the repository by make, twice, each from a clean tree
W=/home/user/small-odk
for r in "$@"; do $W/bin/prist.sh $r; for s in odk odk2; do
  awk -F'\t' -v r=$r '$1==r{print $2"\t"$3}' $W/lines.tsv | while IFS=$'\t' read -r c l; do [ -n "${ONLY:-}" ] && [[ " $ONLY " != *" $c "* ]] && continue; # where owlmake wrote every file as make did, a second run of make has nothing to show
    [ $s = odk2 ] && [ -e $W/results/$r/$c.tsv ] && ! tail -n +2 $W/results/$r/$c.tsv | grep -vE "^same|^only_odk\s\S*tmp/plugins/" | grep -q . && { echo "$r $c: all the same, make is not run again"; continue; }
    $W/bin/run.sh $r $s $c "make $l" </dev/null; done; done; done
