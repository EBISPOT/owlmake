#!/usr/bin/env bash
# Record what ROBOT's `query --use-graphs true` answers over
# tests/fixtures/query-use-graphs: root.ofn and the two ontologies it imports.
#
#   scripts/gen_query_use_graphs_fixture.sh
#
# It writes NAME.tsv for each NAME.sparql. Needs docker, for the ROBOT of the ODK
# image. tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/query-use-graphs:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
select=()
for q in *.sparql; do select+=(--select "$q" "${q%.sparql}.tsv"); done
robot --catalog catalog-v001.xml query -f tsv --use-graphs true -i root.ofn "${select[@]}"
IN_IMAGE
