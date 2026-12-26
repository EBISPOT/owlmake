#!/usr/bin/env bash
# Record what ROBOT makes of the strings of a merge whose inputs type them
# differently: a Turtle document's are xsd:string, a functional one's are
# rdf:PlainLiteral, and the order of literals tells them apart.
#
#   scripts/gen_merge_strings_fixture.sh
#
# It writes robot/<case>.<format> in tests/fixtures/merge-strings, over a.* and c.*,
# which state some of the same axioms, and root.ofn, which imports c.ttl. Needs
# docker, for the ROBOT of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/merge-strings:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
for format in ttl ofn owl omn; do
    robot merge -i a.ofn -i c.ttl -o "robot/typed-second.$format"
    robot merge -i a.ttl -i c.ofn -o "robot/typed-first.$format"
done
for format in ttl ofn; do
    robot reason -i root.ofn -o "robot/typed-import.$format"
done
robot merge -i a.ofn -i c.ttl unmerge -i c.ttl -o robot/unmerged.ofn
robot merge -i a.ofn -i c.ttl --annotate-derived-from true -o robot/derived.ofn
IN_IMAGE
