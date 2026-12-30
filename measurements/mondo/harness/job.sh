#!/bin/bash
# job.sh SIDE CASE: runs tools/jobs/CASE.lines (one line each; "! " ahead: run on although the line before failed;
# "$ " ahead: a preparation, run on both sides as it stands and not measured) over a clean copy of the side's base.
# SIDE is odk, odk2 (a second run), om, or om.TAG for another binary. Result: runs/CASE/SIDE
side=$1; c=$2; M=/home/user/mondo; T=$M/tools; R=$M/runs/$c/$side
[ -e $R/done ] && exit 0
# a run of owlmake has a copy of the binary: one that is replaced on disk is no longer there for the commands a run starts
rm -rf $R; mkdir -p $R/out $R/keep
case $side in odk*) base=$M/base/co; img=$(cat $T/jobs/$c.image 2>/dev/null || echo odk16);; om*) base=$M/base/om; img=ombare;; esac
cp -a $base $R/tree
P="--network host"; for v in http_proxy https_proxy HTTP_PROXY HTTPS_PROXY; do P="$P -e $v=http://127.0.0.1:8099"; done
[ -e $T/jobs/$c.docker ] && case $side in odk*) P="$P $(cat $T/jobs/$c.docker)";; esac
B=""; case $side in om*) t=${side#om}; t=${t#.}; b=$M/bin/om${t:+-$t}; cp $b $R/om.bin; sha256sum $R/om.bin > $R/out/binary; B="-v $R/om.bin:/usr/local/bin/om:ro";; esac
n=0; ok=0
while IFS= read -r line; do
  [ -z "$line" ] && continue
  case $line in '! '*) line=${line#??}; ok=0;; esac
  if [ "${line:0:2}" = '$ ' ]; then (cd $R/tree/src/ontology && bash -e -c "${line:2}") > $R/out/prep.log 2>&1 || echo "prep failed: $line" >> $R/out/prep.log; continue; fi
  n=$((n+1)); [ $ok != 0 ] && { echo skipped > $R/out/$n.exit; continue; }
  case $side in om*) line=$(sed -E 's/(^|[;&|] *|timeout [0-9]+ )make /\1om make /g' <<<"$line");; esac
  echo "$line" > $R/out/$n.line; sleep 0.05; touch $R/out/$n.stamp; sleep 0.05
  docker run --rm --name mondo-$c-${side//./-} $P $B -v $R/tree:/work -v $R/out:/out -v $T/inside.sh:/inside.sh:ro $img bash /inside.sh $n "$line" >> $R/out/docker.log 2>&1
  ok=$(cat $R/out/$n.exit 2>/dev/null || echo killed); mkdir -p $R/keep/$n
  python3 $T/manifest.py $R/tree $R/out/$n.stamp $R/out/$n.files $R/keep/$n
done < $T/jobs/$c.lines
rm -rf $R/tree $R/om.bin; find $R/keep -type f -size +1M ! -name '*.gz' -print0 | xargs -0 -r nice gzip -1; touch $R/done
