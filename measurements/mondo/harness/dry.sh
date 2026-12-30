#!/bin/bash
# in the container: dry.sh TARGETS OUTDIR CMD...: runs CMD -n TARGET for each target, four at a time
t=$1; o=$2; shift 2; mkdir -p $o; cd /work/src/ontology; export CMD="$*" O=$o
i=0; while IFS= read -r x; do i=$((i+1)); printf '%s\t%s\n' $i "$x"; done < $t > $o/index
xargs -P 3 -d '\n' -n 1 bash -c 'IFS=$(printf "\t") read -r i x <<<"$1"; timeout 120 $CMD -n "$x" > $O/$i.out 2> $O/$i.err; echo $? > $O/$i.exit' _ < $o/index
