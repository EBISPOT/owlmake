#!/bin/bash
# dry.sh TAG: each line of jobs/workflow.lines as a dry run, make in the ODK image and om in the bare one
M=/home/user/go; t=$1; mkdir -p $M/runs/dry
n=0; while IFS= read -r line; do [ -z "$line" ] && continue; n=$((n+1))
 d=$(sed -E 's/(^|[;&|] *)make /\1make -n /g' <<<"$line"); o=${d//make -n /om make -n }
 for side in odk om; do
  [ $side = odk ] && [ -e $M/runs/dry/$n.odk.exit ] && continue
  if [ $side = odk ]; then b=$M/base/co; img=goodk; l=$d; B=""; else b=$M/base/om-$t; img=goom; l=$o; B="-v $M/bin/om-$t:/usr/local/bin/om:ro"; fi
  x=$(mktemp -d -p $M/runs); cp -a --reflink=auto $b $x/t
  docker run --rm --network none $B -v $x/t:/work -v $M/runs/dry:/out $img sh -c "cd /work; ($l) >/out/$n.$side.out 2>/out/$n.$side.err; echo \$? >/out/$n.$side.exit"; rm -rf "${x:?}"
 done
 echo "$n exit odk $(cat $M/runs/dry/$n.odk.exit) om $(cat $M/runs/dry/$n.om.exit) lines $(wc -l < $M/runs/dry/$n.odk.out) $(wc -l < $M/runs/dry/$n.om.out) :: $line"
done < $M/tools/jobs/workflow.lines
