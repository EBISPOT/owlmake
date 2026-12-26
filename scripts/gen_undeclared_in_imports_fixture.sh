#!/usr/bin/env bash
# Record what ROBOT writes of an ontology whose imports name entities that no ontology
# declares: some on their terms, and some only in the annotations of the import itself.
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
IN_IMAGE
