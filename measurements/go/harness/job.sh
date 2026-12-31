#!/bin/bash
# job.sh SIDE CASE: runs tools/jobs/CASE.lines (one line each; "! " ahead: run although the line before failed;
# "$ " ahead: a preparation, run on both sides as it stands and not measured) over a clean copy of the side's base.
# SIDE is odk, odk2 (a second run), or om.TAG for the binary bin/om-TAG. Result: runs/CASE/SIDE
side=$1; c=$2; M=/home/user/go; T=$M/tools; R=$M/runs/$c/$side
[ -e $R/done ] && exit 0
rm -rf "${R:?}"; mkdir -p $R/out $R/keep
case $side in odk*) base=$M/base/co; img=goodk;; om*) base=$M/base/${side/./-}; img=goom;; esac
cp -a --reflink=auto $base $R/tree
P="--network host"; for v in http_proxy https_proxy HTTP_PROXY HTTPS_PROXY; do P="$P -e $v=http://127.0.0.1:8099"; done
# the Scala programs' libraries are downloaded once for both sides, ahead of what is measured
P="$P -v $M/coursier:/tools/.coursier-cache -v $M/cache-home:/root/.cache"
B=""; case $side in om*) b=$M/bin/om-${side#om.}; cp $b $R/om.bin; sha256sum $R/om.bin | cut -c1-12 > $R/out/binary; B="-v $R/om.bin:/usr/local/bin/om:ro";; esac
n=0; ok=0
while IFS= read -r line; do
  [ -z "$line" ] && continue
  case $line in '! '*) line=${line#??}; ok=0;; esac
  if [ "${line:0:2}" = '$ ' ]; then (cd $R/tree && bash -e -c "${line:2}") > $R/out/prep.log 2>&1 || echo "prep failed: $line" >> $R/out/prep.log; continue; fi
  n=$((n+1)); [ $ok != 0 ] && { echo skipped > $R/out/$n.exit; continue; }
  case $side in om*) line=$(sed -E 's/(^|[;&|] *)make /\1om make /g' <<<"$line");; esac
  echo "$line" > $R/out/$n.line; sleep 0.05; touch $R/out/$n.stamp; sleep 0.05
  docker run --rm --name go-$c-${side//./-} $P $B -v $R/tree:/work -v $R/out:/out -v $T/inside.sh:/inside.sh:ro $img bash /inside.sh $n "$line" >> $R/out/docker.log 2>&1
  ok=$(cat $R/out/$n.exit 2>/dev/null || echo killed); mkdir -p $R/keep/$n
  python3 $T/manifest.py $R/tree $R/out/$n.stamp $R/out/$n.files $R/keep/$n
done < $T/jobs/$c.lines
rm -rf "${R:?}/tree" "${R:?}/om.bin"; touch $R/done
