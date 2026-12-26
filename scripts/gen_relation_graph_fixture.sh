#!/usr/bin/env bash
# Record the relation graph the `relation-graph` program writes for each ontology of
# tests/fixtures/relation-graph, with the options Ubergraph's own build gives it:
#
#   scripts/gen_relation_graph_fixture.sh
#
# writes NAME.nt for each NAME.ofn, its lines sorted. tests/cli.rs holds the redundant
# graph of `om ubergraph` to them.
#
# Needs docker, for the ROBOT and the relation-graph of the ODK image.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:latest}"

docker run --rm -i -v "$here/tests/fixtures/relation-graph:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export LC_ALL=C
relation-graph --version
for file in *.ofn; do
  name="${file%.ofn}"
  robot convert -i "$file" -f ttl -o "/tmp/$name.ttl"
  relation-graph --ontology-file "/tmp/$name.ttl" --output-subclasses true --disable-owl-nothing true \
    --output-file "/tmp/$name.nt" > /dev/null 2>&1
  sort -u "/tmp/$name.nt" > "$name.nt"
  echo "$name.nt: $(wc -l < "$name.nt") links, $(awk '$1 == $3' "$name.nt" | wc -l) of a class to itself"
done
IN_IMAGE
