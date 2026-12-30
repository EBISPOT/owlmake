#!/bin/bash
# builds om from the committed HEAD beside the one that measures, proves it, and writes the plan files of MONDO with it; swap.sh puts them in place between two cases
M=/home/user/mondo; T=$M/tools; cd /home/user/owlmake
[ -z "$(git status --porcelain -- src crates Cargo.toml Cargo.lock)" ] || { echo "source not committed"; exit 1; }
h=$(git rev-parse HEAD); bash -c 'echo 900 > /proc/self/oom_score_adj; export CARGO_INCREMENTAL=0; exec cargo build --profile fast -j 4' > $M/fast.log 2>&1 || { echo build failed; tail -n 5 $M/fast.log; exit 1; }
[ "$h" = "$(git rev-parse HEAD)" ] && [ -z "$(git status --porcelain -- src)" ] || { echo "HEAD or source moved during the build"; exit 1; }
cp target/fast/om $M/next/om; sha256sum $M/next/om > $M/next/om.sha; echo "$h" > $M/next/om.commit
S=/home/user/mondo/scratch
# what only this head's binary does: Turtle from babelon, and a capture given by the command line
$M/next/om babelon convert tests/fixtures/babelon-turtle/table.babelon.tsv --output-format owl -o $S/p.owl 2>/dev/null; grep -q '^\[\] a owl:Axiom' $S/p.owl || { echo "the binary lacks the Turtle writer"; exit 1; }
for x in nodes.ttl kinds.ttl; do $M/next/om convert -i tests/fixtures/bare-axiom-nodes/$x -o $S/p.ofn 2>/dev/null; cmp $S/p.ofn tests/fixtures/bare-axiom-nodes/$x.ofn || { echo "the binary lacks the reader fix"; exit 1; }; done
$T/onefix.sh $M/next/om directory-that-pwd-prints command-output-given-by-the-command-line one-file-a-run-names-beside-others text-that-closes-its-quotes-given-by-the-command-line | grep -v ': ok$' && { echo "the binary lacks a fix"; exit 1; }
d=$S/p.fails; rm -rf $d; mkdir $d; echo a > $d/a.src; printf 'ASSETS = one.owl\none.owl: a.mid\n\tfalse\n%%.mid: %%.tmp\n\tcp $< $@\n%%.tmp: %%.src\n\tcp $< $@\n' > $d/Makefile; (cd $d; $M/next/om make one.owl > /dev/null 2>&1); [ -e $d/a.mid ] && [ ! -e $d/a.tmp ] || { echo "the binary keeps what a failed release made on the way"; exit 1; }
d=$S/p.nested; rm -rf $d; mkdir -p $d/sub; printf 'all:\n\tcd sub && $(MAKE) all\n' > $d/Makefile; printf 'all:\n\tperl -e "print 7" > made.txt\n' > $d/sub/Makefile  # nested perl
(cd $d; timeout 60 $M/next/om make all > /dev/null 2>&1); [ "$(cat $d/sub/made.txt)" = 7 ] || { echo "the binary runs no perl in a make of another folder"; exit 1; }
[ "$($M/next/om __emulate-robot-version=1.9.8 __emulate-odk-version=1.6.0 arq --data tests/fixtures/arq-results/data.ttl --query tests/fixtures/arq-results/holds.sparql)" = "Ask => Yes" ] || { echo "the binary lacks the arq of ODK 1.6"; exit 1; }
echo "proved: the binary is of $h ($(cut -c1-12 $M/next/om.sha))"
rm -rf $S/pl && cp -a $M/base/co $S/pl && (cd $S/pl/src/ontology && $M/next/om make --regenerate --plan-only 2>&1 | tail -n 1)
(cd $S/pl && find . -name owlmake.yaml | xargs wc -l); diff $M/base/om/owlmake.yaml $S/pl/owlmake.yaml | grep -c '^[<>]'
# the plan files are kept beside the binary until the next case may take them (swap.sh)
rm -rf $M/next/plans; mkdir -p $M/next/plans; (cd $S/pl && find . -name owlmake.yaml | while read -r f; do mkdir -p $M/next/plans/$(dirname $f); cp $f $M/next/plans/$f; done); rm -rf $S/pl; echo "ready: $M/next"
