#!/bin/bash
# onlychance.sh: for each file of the release that differs, how many lines still do once what the reference itself varies is taken out
A=/home/user/mondo/runs/release/odk/keep/1/src/ontology; B=/home/user/mondo/runs/release/om/keep/1/src/ontology
f(){ [ -e $1 ] && cat $1 || zcat $1.gz; }; export LC_ALL=C
c(){ n=$(diff <(f $A/$1 | bash -c "$2") <(f $B/$1 | bash -c "$2") | grep -c '^[<>]'); echo "$n  $1  ($3)"; }
words='python3 -I -c "
import sys
for l in sys.stdin:
    c=l.rstrip(chr(10)).split(chr(9)); c[-1]=chr(32).join(sorted(c[-1].strip(chr(34)).split(chr(32)))); print(chr(9).join(c))" | sort'
for x in imports/seed.txt.tmp reports/synonyms.tsv reports/synonyms.tmp.tsv reports/xrefs.tsv reports/xrefs.tmp.tsv tmp/mondo_classes.txt tmp/rare-seed-entities.txt tmp/should-conform-to-omimps-tags.ttl reports/difference_release_base.md; do c $x sort "lines sorted"; done
for x in mondo_edges.tsv subsets/mondo-rare_edges.tsv subsets/mondo-clingen_edges.tsv; do c $x 'cut -f2-' "without the id column"; done
for x in reports/edges.tsv reports/edges.tmp.tsv; do c $x "sed -E 's/_:[A-Za-z0-9]+/_:b/g' | sort" "blank node names out, sorted"; done
for x in reports/basic-report.tsv reports/basic-report.tmp.tsv; do c $x "$words" "words of the last cell sorted"; done
for x in tmp/mondo-extracted.sssom.tsv tmp/mondo-with-object-labels.sssom.tsv; do c $x "grep -v '^# *mapping_set_id'" "without mapping_set_id"; done
c reports/difference_release_base.yaml "sed 's/uuid:[0-9a-f-]*/uuid/' | sort" "without uuids, sorted"
c reports/difference_release_base.tsv "tr '\t' '\n' | tr -d '\r' | sort" "cells sorted"
c imports/equivalencies.owl.tmp.ttl "tr -s ' ,;.' '\n' | sort" "words sorted"
c disjoint_sibs.owl "sed -E 's/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/U/g' | sort" "without uuids, sorted"
c mondo.obo "sed 's/ ! .*//'" "without comments"
c mondo-international.obo "sed 's/ ! .*//' | sort" "without comments, sorted"
