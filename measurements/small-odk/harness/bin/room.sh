#!/bin/bash
# room.sh PID REPO SIDE CASE: wait until the memory this run may take is free beside the runs that hold theirs, in order of arrival.
# A run holds its share (GB) as long as PID lives. The shares are the peaks measured, or guessed for what was not run yet.
cd /home/user/small-odk/room; P=$1 R=$2 S=$3 C=$4; ALL=13
case $R in build) o=5 m=5;;
  bio-attribute-ontology) o=7 m=6;; cell-ontology) o=7 m=13;; zebrafish-phenotype-ontology) o=7 m=7;; vertebrate-breed-ontology) o=5 m=2;;
  fypo|mammalian-phenotype-ontology) o=5 m=3;; *) o=7 m=3;; esac
case $C in imports|definitions|patternised) case $R in fypo|mammalian-phenotype-ontology|pato) o=8 m=5;; esac;; esac
[ $S = om ] && w=$m || w=$o
T=wait.$(date +%s%N).$P; echo $w > $T
while :; do
  for f in hold.* wait.*; do [ -e "$f" ] && { kill -0 ${f##*.} 2>/dev/null || rm -f "./$f"; }; done
  if [ "$(ls | grep '^wait\.' | sort | head -n 1)" = $T ]; then
    s=$(cat hold.* 2>/dev/null | awk '{s+=$1} END{print s+0}'); { [ $s = 0 ] || [ $((s+w)) -le $ALL ]; } && { mv $T hold.$P; exit 0; }
  fi; sleep 3
done
