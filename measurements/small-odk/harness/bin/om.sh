#!/bin/bash
# om.sh REPO...: write the plan, take the Makefiles out, and run the same lines with om make; then compare
W=/home/user/small-odk; cd $W
for r in "$@"; do [ -s plans/$r.yaml ] && [ -d prist-om/$r ] || bin/prep.sh $r; [ -d prist-om/$r ] || continue
  awk -F'\t' -v r=$r '$1==r{print $2"\t"$3}' lines.tsv | while IFS=$'\t' read -r c l; do [ -n "${ONLY:-}" ] && [[ " $ONLY " != *" $c "* ]] && continue; bin/run.sh $r om $c "om make $l" </dev/null; done; python3 -I bin/compare.py $r; done
