#!/usr/bin/env bash
# Record what ROBOT materializes of an ontology that has imports: each import first, as an
# ontology of its own, so that what an import comes to state is not stated again.
#
#   scripts/gen_materialize_imports_fixture.sh
#
# It writes robot/<case> in tests/fixtures/materialize-imports, over edit.ofn, which imports
# part.ofn, which imports below.ofn, both under names that are not their ontology IRIs; and
# ring.ofn, which imports back.ofn, which imports ring.ofn itself. Needs docker, for the
# ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/materialize-imports:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
robot materialize -i edit.ofn -o robot/all.ofn
robot materialize -i edit.ofn --term http://example.org/r -o robot/one.ofn
robot materialize -i edit.ofn --reasoner hermit -o robot/hermit.ofn
robot materialize -i edit.ofn --create-new-ontology true -o robot/new.ofn
robot materialize -i ring.ofn -o robot/ring.ofn
robot materialize -i edit.ofn materialize -o robot/twice.ofn
robot materialize -i edit.ofn reduce -o robot/reduced.ofn
robot materialize -i edit.ofn merge -o robot/merged.owl
robot materialize -i edit.ofn merge --annotate-defined-by true -o robot/merged-defined-by.ofn
robot materialize -i edit.ofn measure -o robot/measured.tsv
IN_IMAGE
