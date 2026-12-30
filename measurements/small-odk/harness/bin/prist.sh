#!/bin/bash
# prist.sh REPO...: prist/REPO, the clone with every file of one time, and the image its Makefile is stamped with
W=/home/user/small-odk; cd $W; mkdir -p prist
for r in "$@"; do [ -e prist/$r.image ] && continue
  c=clones/$r; IFS=$'\t' read -r repo rel v _ < <(awk -F'\t' -v r="$r" '{n=split($1,a,"/")} a[n]==r' survey.tsv); [ -n "$rel" ] || { echo "$r: not in the survey"; continue; }
  case $v in 1.6) i=odk16ca;; 1.6.1) i=odk161ca;; 1.7) i=odk17ca;; *) echo "$r: $v"; continue;; esac
  find $c -path $c/.git -prune -o -print0 | xargs -0 touch -h -d '2026-12-10 12:00:00'; ln -sfn ../$c prist/$r; echo "$rel" > prist/$r.dir; echo $i > prist/$r.image; done
