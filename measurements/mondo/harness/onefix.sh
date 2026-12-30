#!/bin/bash
# onefix.sh OM FIXTURE...: plans each plan-time fixture with OM, takes its Makefile out, builds it and holds it to make's files
om=$1; shift; S=/home/user/mondo/scratch/onefix; mkdir -p $S
for d in "$@"; do f=/home/user/owlmake/tests/fixtures/plan-time/$d; w=$S/$d; rm -rf $w $w.*; cp -r $f/tree $w; cd $w
  $om make --regenerate --plan-only > $w.plan 2>&1 || { echo "$d: NO PLAN $(tail -n 1 $w.plan | cut -c1-300)"; continue; }
  while IFS= read -r t; do [ -z "$t" ] || grep -qF -- "$t" owlmake.yaml || echo "$d: plan lacks: $t"; done < <(cat $f/plan-holds 2>/dev/null)
  mkdir -p $w.moved; find . -name '?akefile*' -o -name '*.mk' | xargs -I{} mv {} $w.moved/; [ -d $f/world ] && cp -r $f/world/. .
  [ -e $f/no-build ] && { echo "$d: planned"; continue; }
  e=(); a=(); while IFS= read -r l; do case $l in 'env '*) e+=("${l#env }");; ?*) a+=("$l");; esac; done < <(cat $f/build-args 2>/dev/null)
  env "${e[@]}" $om make $(cat $f/targets 2>/dev/null || echo out.txt) "${a[@]}" > $w.log 2>&1; x=$?; bad=0
  for p in $(cd $f/expect; find . -type f); do cmp -s "$p" "$f/expect/$p" || { echo "$d: DIFF $p (exit $x) $(grep -m1 Error $w.log | cut -c1-260)"; bad=1; }; done
  [ $bad = 0 ] && echo "$d: ok"; done
