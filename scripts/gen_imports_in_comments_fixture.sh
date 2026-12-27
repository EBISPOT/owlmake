#!/usr/bin/env bash
# Record what ROBOT makes of an ontology whose import names two imports of its own among
# others that are commented out or quoted, in each syntax an import may be written in.
#
#   scripts/gen_imports_in_comments_fixture.sh
#
# It writes robot/<syntax>.ofn in tests/fixtures/imports-in-comments, over edit.ofn, whose
# import catalog-<syntax>.xml finds at part.<syntax>. Nothing is at the addresses in the
# comments and the quoted text. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/imports-in-comments:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
for syntax in owl ofn ttl owx omn obo; do
    robot --catalog "catalog-$syntax.xml" merge -i edit.ofn reason -o "robot/$syntax.ofn"
done
IN_IMAGE
