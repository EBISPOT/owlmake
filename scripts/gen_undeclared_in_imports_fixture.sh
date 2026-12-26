#!/usr/bin/env bash
# Record what ROBOT writes of an ontology whose imports name entities that no ontology
# declares: some on their terms, and some only in the annotations of the import itself. It
# records too what becomes of the imports after a command that makes a new ontology.
#
#   scripts/gen_undeclared_in_imports_fixture.sh
#
# It writes robot/<case> in tests/fixtures/undeclared-in-imports, over edit.ofn, which
# imports part.ofn, which imports below.ofn. Needs docker, for the ROBOT 1.9.11 of the ODK
# image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/undeclared-in-imports:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
for format in owl ttl ofn; do
    robot convert -i edit.ofn -o "robot/kept.$format"
done
robot reason -i edit.ofn -o robot/reasoned.owl
robot query -i edit.ofn --update insert.ru -o robot/updated.owl
robot reason -i edit.ofn merge -o robot/reasoned-merged.owl
robot reduce -i edit.ofn merge -o robot/reduced-merged.ttl
robot materialize -i edit.ofn merge --annotate-defined-by true -o robot/materialized-merged.owl
robot query -i edit.ofn --update insert.ru merge -i other.ofn -o robot/updated-merged.owl
robot materialize -i edit.ofn merge -i other.ofn --collapse-import-closure false merge -o robot/kept-then-merged.owl

# A filter makes an ontology that has read none of the imports.
for format in owl ttl ofn; do
    robot filter -i edit.ofn --term http://example.org/A --trim false -o "robot/filtered.$format"
    robot filter -i edit.ofn --term http://example.org/A --select imports --select self --trim false -o "robot/filtered-imports.$format"
done
robot reason -i edit.ofn filter --term http://example.org/A --trim false -o robot/reasoned-filtered.owl
IN_IMAGE
