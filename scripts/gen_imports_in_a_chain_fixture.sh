#!/usr/bin/env bash
# Record what ROBOT writes at the end of a chain whose commands change an ontology that
# imports others: what the imports state is still in them for the last command to find.
#
#   scripts/gen_imports_in_a_chain_fixture.sh
#
# It writes robot/<case> in tests/fixtures/imports-in-a-chain, over edit.ofn, which imports
# part.ofn, which imports below.ofn. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/imports-in-a-chain:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
term="--term http://example.org"
# An axiom of an import that the ontology loses, or never had, is still the import's.
robot reason -i edit.ofn merge -o robot/reasoned.ofn
robot reason -i edit.ofn remove $term/B merge -o robot/reasoned-removed.ofn
robot reason -i edit.ofn rename --mapping http://example.org/B http://example.org/BB merge -o robot/reasoned-renamed.ofn
robot reason -i edit.ofn --reasoner emr remove $term/B merge -o robot/expressions-removed.ofn
robot remove -i edit.ofn $term/B merge -o robot/removed.ofn
IN_IMAGE
