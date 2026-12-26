#!/usr/bin/env bash
# Record what ROBOT takes out of an ontology where the one it subtracts has imports: the
# axioms of those too, at any depth.
#
#   scripts/gen_unmerge_imports_fixture.sh
#
# It writes robot/<case>.ofn in tests/fixtures/unmerge-imports, over base.ofn, the
# ontology subtracted from; part.ofn, which imports below.ofn, which imports deep.ofn;
# and back.ofn, which imports base.ofn itself. Needs docker, for the ROBOT 1.9.11 of the
# ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/unmerge-imports:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
robot unmerge -i base.ofn -i part.ofn -o robot/nested.ofn
robot unmerge -i base.ofn -i deep.ofn -i part.ofn -o robot/both.ofn
robot unmerge -i base.ofn -i back.ofn -o robot/back.ofn
robot unmerge -i base.ofn --catalog catalog-v001.xml -I http://example.org/part.owl -o robot/iri.ofn
robot merge -i base.ofn --collapse-import-closure false unmerge -i part.ofn -o robot/chain.ofn
robot unmerge -i base.ofn -i part.ofn merge -o robot/after.ofn
IN_IMAGE
