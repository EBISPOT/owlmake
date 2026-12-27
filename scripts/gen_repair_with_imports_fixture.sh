#!/usr/bin/env bash
# Record what ROBOT's repair writes of an ontology whose imports deprecate the terms it
# uses, and state some of what the repair makes of its axioms.
#
#   scripts/gen_repair_with_imports_fixture.sh
#
# It writes robot/<case> in tests/fixtures/repair-with-imports, over edit.ofn, which
# imports part.ofn. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/repair-with-imports:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
both="--invalid-references true --merge-axiom-annotations true"
robot repair -i edit.ofn -o robot/references.ofn
robot repair -i edit.ofn -o robot/references.ttl
robot repair -i edit.ofn --merge-axiom-annotations true -o robot/annotations.ofn
robot repair -i edit.ofn $both -o robot/both.ofn
robot repair -i edit.ofn $both remove --select imports -o robot/without-imports.ofn
IN_IMAGE
