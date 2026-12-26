#!/bin/bash
# run.sh OM : what the binary OM writes against the recorded answers of ROBOT
om=$(realpath "$1"); cd "$(dirname "$0")" || exit 1; out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
check(){ # check NAME EXPECTED FILE
  if [ -s "$3" ] && cmp -s "$2" "$3"; then echo "$1 same"; else echo "$1 DIFF"; fi; }
{
for r in queries/*.r queries/*.r1; do
  k=$(basename "$r"); k=${k%.r1}; k=${k%.r}
  case $k in 109*) i=g.ttl;; 111*) i=five.ofn;; 301*|358*) i=h.ttl;; *) i=in.ttl;; esac
  case $k in 301*|358*) q=$k; x=ttl; grep -q SELECT "queries/$q.rq" && x=tsv;; *) q=${k%.*}; x=${k##*.};; esac
  [ -s "$r" ] || continue
  "$om" query -i "queries/$i" --query "queries/$q.rq" "$out/a.$x" >/dev/null 2>&1; check "#${k%%.*}" "$r" "$out/a.$x"; rm -f "$out/a.$x"
done
for r in rules/w.*.r1.ofn; do
  IFS=. read -r _ x k m _ <<<"$(basename "$r")"
  if [ "$m" = imp ]; then a=(--catalog "rules/cat-$x.xml" -i "rules/k$k.ofn"); else a=(-i "rules/k${k}a.$x" -i "rules/k${k}b.$x"); fi
  "$om" merge "${a[@]}" -o "$out/a.ofn" >/dev/null 2>&1; check "rules $m $x" "$r" "$out/a.ofn"; rm -f "$out/a.ofn"
done
for r in sets/*.r1.*; do
  IFS=. read -r k n _ x <<<"$(basename "$r")"; s=sets/$k; ab=(-i "${s}a.ofn" -i "${s}b.ofn"); abc=("${ab[@]}" -i "${s}c.ofn")
  case $n in
    convert) a=(convert -i "${s}t.ofn");; merge|mergeowl) a=(merge "${abc[@]}");; unmerge) a=(unmerge "${ab[@]}");;
    diff) a=(diff --left "${s}a.ofn" --right "${s}b.ofn");; mt) a=(measure -i "${s}t.ofn");; mm) a=(merge "${abc[@]}" measure);;
    um) a=(merge "${ab[@]}" unmerge -i "${s}c.ofn");; json|omn|owx|ttl) a=(merge "${abc[@]}" convert);;
    ren) a=(merge "${ab[@]}" rename --mapping http://e.org/s#B http://e.org/s#C --mapping http://e.org/s#i http://e.org/s#z --allow-duplicates true --allow-missing-entities true);;
    flt) a=(merge "${ab[@]}" filter --term http://e.org/s#A --term http://e.org/s#B --select "self parents equivalents" --axioms all);;
  esac
  "$om" "${a[@]}" -o "$out/a.$x" >/dev/null 2>&1; check "sets $n" "$r" "$out/a.$x"; rm -f "$out/a.$x"
done
} | sort | uniq -c
