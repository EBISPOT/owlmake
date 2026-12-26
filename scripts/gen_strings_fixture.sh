#!/usr/bin/env bash
# Record what ROBOT makes of strings that have no datatype: a Turtle document's are
# xsd:string, a functional one's are rdf:PlainLiteral, and the order of literals tells
# them apart.
#
#   scripts/gen_strings_fixture.sh
#
# It writes robot/<case>.<format> in tests/fixtures/strings, over a.* and c.*, which
# state some of the same axioms; root.ofn, which imports c.ttl; twice.*, one document
# in both formats; and notes.ttl. Needs docker, for the ROBOT of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/strings:/files" -w /files "$image" bash -s <<'IN_IMAGE'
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
robot merge -i twice.ofn -i twice.ttl -o robot/twice-merged.ofn
robot unmerge -i twice.ofn -i twice.ttl -o robot/twice-plain-left.ofn
robot unmerge -i twice.ttl -i twice.ofn -o robot/twice-typed-left.ofn
robot filter -i notes.ttl --axioms annotation -o robot/filtered.ofn
robot filter -i notes.ttl --term http://example.org/B --trim false -o robot/filtered-term.ttl
robot extract -i notes.ttl --method subset --term http://example.org/B -o robot/subset.ofn
robot extract -i notes.ttl --method subset --term http://example.org/B \
    --copy-ontology-annotations true --output-iri http://example.org/part.owl -o robot/subset-header.ofn
robot extract -i notes.ttl --method subset --term http://example.org/B \
    --copy-ontology-annotations true --annotate-with-source true -o robot/subset-sources.ofn
robot extract -i notes.ttl --method MIREOT --lower-term http://example.org/C \
    --upper-term http://example.org/A -o robot/mireot.ofn
IN_IMAGE
