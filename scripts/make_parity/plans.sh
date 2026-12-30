#!/bin/bash
# plans.sh OM REPOS OUT [NAME…] — write the plan of each repository checked out in REPOS with OM, into OUT
om=$(realpath "$1"); repos=$(realpath "$2"); mkdir -p "$3"; out=$(realpath "$3"); shift 3
for r in ${@:-$(ls "$repos")}; do
  # a tree of links, so that nothing is written into the checkout
  w=$(mktemp -d); cp -as "$repos/$r/." "$w/"; s=$(date +%s.%N)
  (cd "$w/src/ontology" && "$om" make --regenerate --plan-only > "$out/$r.resolved" 2> "$out/$r.err"); rc=$?
  e=$(date +%s.%N); f=$(find "$w" -maxdepth 3 -name owlmake.yaml ! -type l | head -1)
  [ -n "$f" ] && cp "$f" "$out/$r.yaml"
  echo "$r exit $rc, $(echo "$e - $s" | bc) s"
done
