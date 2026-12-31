#!/usr/bin/env bash
# Record the links the `relation-graph` of the ODK writes for one property, by the line OBA's
# `phenotype_mappings` has:
#
#   scripts/gen_relation_graph_links_fixture.sh
#
# writes tests/fixtures/relation-graph/links/NAME.PROPERTY.odk-1.6.nt and .odk-1.7.nt, their
# lines sorted, since the program writes them in another order each time it runs. The
# ontologies are links/NAME.ofn or, where there is none, NAME.ofn beside that folder.
# tests/cli.rs holds `om relation-graph` to them. Needs docker.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
for release in 1.6 1.7; do
  docker run --rm -i -e release="$release" -v "$here/tests/fixtures/relation-graph:/files" -w /files \
    "obolibrary/odkfull:v$release" bash -s <<'IN_IMAGE'
set -euo pipefail
export LC_ALL=C
while read -r name property; do
  file="links/$name.ofn"
  [ -f "$file" ] || file="$name.ofn"
  relation-graph --ontology-file "$file" --property "http://example.org/$property" \
    --output-file /tmp/links.nt --mode rdf > /dev/null 2>&1
  sort /tmp/links.nt > "links/$name.$property.odk-$release.nt"
  echo "links/$name.$property.odk-$release.nt: $(wc -l < /tmp/links.nt) links"
done <<'LINES'
contradiction visits
counts overlaps
nothing has_guest
only good_for
only-asks next_to
range p
reflexive overlaps
unions part_of
LINES
IN_IMAGE
done
