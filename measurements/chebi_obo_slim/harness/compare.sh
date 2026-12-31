#!/bin/sh
# usage: compare.sh <refTree> <refCheckoutInstant> <omTree> <omCheckoutInstant> <file>...
# For each file: size and sha256 on each side, whether each side rebuilt it
# (mtime after its own tree's checkout instant) or carried it, and the verdict.
rt=$1; ri=$(cat "$2"); ot=$3; oi=$(cat "$4"); shift 4
printf '%-22s %12s %12s %-9s %-9s %s\n' file ref-bytes om-bytes ref om verdict
for f in "$@"; do
  rs=-; os=-; rr=absent; orr=absent; v=
  if [ -f "$rt/$f" ]; then rs=$(stat -c %s "$rt/$f"); m=$(stat -c %.9Y "$rt/$f"); rr=$(awk -v m="$m" -v c="$ri" 'BEGIN{print (m>c)?"rebuilt":"carried"}'); fi
  if [ -f "$ot/$f" ]; then os=$(stat -c %s "$ot/$f"); m=$(stat -c %.9Y "$ot/$f"); orr=$(awk -v m="$m" -v c="$oi" 'BEGIN{print (m>c)?"rebuilt":"carried"}'); fi
  if [ -f "$rt/$f" ] && [ -f "$ot/$f" ]; then
    if cmp -s "$rt/$f" "$ot/$f"; then v=identical; else v=DIFFER; fi
    [ "$rr" = carried ] && [ "$orr" = carried ] && v="$v (vacuous: both carried)"
  else v="absent on a side"; fi
  printf '%-22s %12s %12s %-9s %-9s %s\n' "$f" "$rs" "$os" "$rr" "$orr" "$v"
done
