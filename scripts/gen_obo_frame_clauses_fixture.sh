#!/usr/bin/env bash
# Record how ROBOT writes what tests/cli.rs says of an OBO frame: an annotation whose property
# has a tag that no frame, or no [Term], has a place for, the id of an entity with a shorthand
# and of a class that is a property too, the name of two properties that have one id, an
# intersection whose operands differ in no value, texts that differ in their language, and
# the terms merged into others. two-replacements.robot.obo has less than owlmake writes.
#
#   scripts/gen_obo_frame_clauses_fixture.sh
#
# It writes <input>.robot.obo in tests/fixtures/obo-frame-clauses, over each document there,
# twice, and the two have to be the same. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/obo-frame-clauses:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
for input in *.ofn; do
  robot convert --check false -i "$input" -o "${input%.ofn}.robot.obo"
  robot convert --check false -i "$input" -o /tmp/again.obo
  cmp "${input%.ofn}.robot.obo" /tmp/again.obo
done
chown "$(stat -c %u:%g .)" ./*.robot.obo
IN_IMAGE
