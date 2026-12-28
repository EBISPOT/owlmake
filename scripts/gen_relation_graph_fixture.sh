#!/usr/bin/env bash
# Record the relation graph the `relation-graph` program writes for each ontology of
# tests/fixtures/relation-graph, with the options Ubergraph's own build gives it:
#
#   scripts/gen_relation_graph_fixture.sh
#
# writes NAME.nt for each NAME.ofn, its lines sorted, and NAME.ic.tsv, what the rules of
# Ubergraph's own build (ic.dl) make of that graph: a line for each term, with its
# reference count, its information content and that of its subclass links alone, to six
# digits. tests/cli.rs holds the redundant graph and the information content of
# `om ubergraph` to them. nothing.ofn has its graph recorded alone.
#
# Needs docker, for the ROBOT, the relation-graph and the souffle of the ODK image, and
# the network, for ic.dl.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:latest}"
ubergraph=https://raw.githubusercontent.com/INCATools/ubergraph/39a8201dc223b238648cfab9029d0977dadd537f
rules="$(mktemp -d)"
trap 'rm -rf "$rules"' EXIT
curl -fsSL --remote-name-all --output-dir "$rules" "$ubergraph/ic.dl" "$ubergraph/functors.cpp"

docker run --rm -i -v "$here/tests/fixtures/relation-graph:/files" -v "$rules:/rules:ro" -w /files \
  "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export LC_ALL=C
relation-graph --version
mkdir /tmp/ic
g++ -shared -fPIC -o /tmp/ic/libfunctors.so /rules/functors.cpp
for file in *.ofn; do
  name="${file%.ofn}"
  robot convert -i "$file" -f ttl -o "/tmp/$name.ttl"
  relation-graph --ontology-file "/tmp/$name.ttl" --output-subclasses true --disable-owl-nothing true \
    --output-file "/tmp/$name.nt" > /dev/null 2>&1
  sort -u "/tmp/$name.nt" > "$name.nt"
  echo "$name.nt: $(wc -l < "$name.nt") links, $(awk '$1 == $3' "$name.nt" | wc -l) of a class to itself"
  [ "$name" = nothing ] && continue
  sed 's/ /\t/; s/ /\t/; s/ \.$//' "$name.nt" > /tmp/ic/rdf.facts
  souffle -L/tmp/ic -lfunctors -F /tmp/ic -D /tmp/ic /rules/ic.dl
  paste <(sort /tmp/ic/scRDF.csv) <(sort /tmp/ic/icRDF.csv) <(sort /tmp/ic/subClassOfICRDF.csv) |
    awk -F'\t' -v OFS='\t' '$1 != $5 || $1 != $9 { exit 1 } { print $1, $3, sprintf("%.6g", $7), sprintf("%.6g", $11) }' \
      > "$name.ic.tsv"
done
IN_IMAGE
