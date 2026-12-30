#!/bin/bash
# lines.sh SIDE TREE FILE [IMAGE]: run each line of FILE (`tag<TAB>targets and values[<TAB>case script]`) from a clean checkout
# whose files all carry one time, and keep what each writes in out/TAG.SIDE.
cd /home/user/measure; SIDE=$1 TREE=$2 FILE=$3 IMG=${4:-}
[ $SIDE = om ] && M='om make' || M=make
while IFS=$'\t' read -r tag line case; do
  [ -z "$tag" ] && continue
  [ -f out/$tag.$SIDE/manifest ] && continue
  git -C $TREE checkout -q -- . ; git -C $TREE clean -fdxq
  if [ $SIDE = om ]; then cp ${PLAN:-hpo-owlmake.yaml} $TREE/owlmake.yaml; rm -f $TREE/src/ontology/{Makefile,hp.Makefile,hp-odk.yaml}; fi
  [ -n "${case:-}" ] && { case "$case" in *.py) python3 -I cases/$case $TREE;; *) cases/$case $TREE;; esac; }
  find $TREE -path $TREE/.git -prune -o -print0 | xargs -0 touch -h -d '2026-12-10 12:00:00'
  echo -n "$tag: "; ./run.sh $SIDE $TREE $tag.$SIDE "$M $line" $IMG | tr '\n' ' '; echo
done < $FILE
