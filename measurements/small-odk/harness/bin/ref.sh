#!/bin/bash
# ref.sh REPO...: each line of lines.tsv for the repository by make, twice, each from a clean tree
W=/home/user/small-odk
for r in "$@"; do $W/bin/prist.sh $r; for s in odk odk2; do
  awk -F'\t' -v r=$r '$1==r{print $2"\t"$3}' $W/lines.tsv | while IFS=$'\t' read -r c l; do [ -n "${ONLY:-}" ] && [[ " $ONLY " != *" $c "* ]] && continue; $W/bin/run.sh $r $s $c "make $l" </dev/null; done; done; done
