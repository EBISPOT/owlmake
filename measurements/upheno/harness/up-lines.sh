#!/bin/bash
# up-lines.sh SIDE TREE FILE [IMAGE]: each line of FILE (`tag<TAB>targets and values[<TAB>case]`) from a checkout up-prep.sh prepares
cd /home/user/measure; SIDE=$1 T=$2 FILE=$3 IMG=${4:-}; [ $SIDE = om ] && M='om make' || M=make
export ENVS="-e ROBOT_JAVA_ARGS=-Xmx12G -e DEFAULT_BRANCH=master -e OWLMAKE_MEM_FLOOR_GIB=1"
while IFS=$'\t' read -r tag line case; do
  [ -z "$tag" ] || [ -f out/$tag.$SIDE/manifest ] && continue
  ./up-prep.sh $SIDE $T $case; echo -n "$tag: "; ./run.sh $SIDE $T $tag.$SIDE "$M $line" $IMG | tr '\n' ' '; echo
done < $FILE; echo finished
