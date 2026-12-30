#!/bin/bash
# prep.sh REPO...: from clones/REPO make prist/REPO (every file of one time) and prist-om/REPO: the same files with
# owlmake.yaml, which om writes in a bare container, and without the Makefiles, the ODK configuration and run.sh.
W=/home/user/small-odk; cd $W; mkdir -p prist prist-om plans results out-of-tree
for r in "$@"; do
  c=clones/$r; IFS=$'\t' read -r repo rel v y _ < <(awk -F'\t' -v r="$r" '{n=split($1,a,"/")} a[n]==r' survey.tsv)
  [ -n "$rel" ] || { echo "$r: not in the survey"; continue; }
  bin/prist.sh $r; [ -e prist/$r.image ] || continue
  rm -f plans/$r.yaml plans/$r.binary; T=trees/$r/plan; mkdir -p $T $T.up $T.wk results/$r; mount -t overlay overlay -o lowerdir=$W/$c,upperdir=$W/$T.up,workdir=$W/$T.wk $W/$T || continue
  t0=$(date +%s.%N)
  docker run --rm -v ${OM_BIN:-$W/om/om}:/usr/local/bin/om:ro -v $W/$T:/work -w /work/$rel --network none ombare om make --regenerate --plan-only > plans/$r.out 2> results/$r/plan.err; x=$?
  t1=$(date +%s.%N)
  umount $W/$T; f=$(find $T.up -name owlmake.yaml | head -n 1); at=${f#$T.up/}; [ -n "$f" ] && [ -s "$f" ] || { echo "$repo: no plan, exit $x: $(tail -n 2 results/$r/plan.err | cut -c1-300)"; rm -rf $T $T.up $T.wk; continue; }
  cp $f plans/$r.yaml; (cd $T.up && find . -type f | grep -v owlmake.yaml) > results/$r/plan.other-writes
  mountpoint -q $W/prist-om/$r && umount $W/prist-om/$r; rm -rf prist-om/$r; cp -al $c prist-om/$r; o=prist-om/$r/$rel; mkdir -p out-of-tree/$r
  (cd $o; for m in Makefile *.Makefile *-odk.y*ml run.sh run.bat; do [ -e "$m" ] && cp "$m" $W/out-of-tree/$r/ && rm -f "$m" && echo "$m"; done) | tr '\n' ' ' > results/$r/taken-out
  cp plans/$r.yaml prist-om/$r/$at; find prist-om/$r -path prist-om/$r/.git -prune -o -type d -print0 | xargs -0 touch -h -d '2026-12-10 12:00:00'; touch -d '2026-12-10 12:00:00' prist-om/$r/$at; rm -f results/$r/pristine.om
  echo "$repo $(git -C $c rev-parse --short=8 HEAD) $v plan $(wc -l < plans/$r.yaml) lines in $(echo "$t1 $t0" | awk '{printf "%.1f",$1-$2}') s, exit $x, at $at; taken out: $(cat results/$r/taken-out); warnings $(grep -c . results/$r/plan.err)"
  rm -rf $T $T.up $T.wk
done
