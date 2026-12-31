#!/usr/bin/env bash
# Record what ROBOT's relax makes of superclasses that are conjunctions, restrictions and
# cardinalities, and which expression is then one node of two axioms.
#
#   scripts/gen_relaxed_superclasses_fixture.sh
#
# It writes relaxed.robot.ofn and relaxed.robot.owl in tests/fixtures/relaxed-superclasses,
# over superclasses.ofn. After each class of that document comes one with an annotated
# superclass, whose node RDF/XML writes with its number, so a node more or less in a class
# moves the number after it. Each file is written twice, and has to come out the same. Needs
# docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/relaxed-superclasses:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
for format in ofn owl; do
  robot relax -i superclasses.ofn --include-subclass-of true -o "relaxed.robot.$format"
  robot relax -i superclasses.ofn --include-subclass-of true -o "/tmp/again.$format"
  cmp "relaxed.robot.$format" "/tmp/again.$format"
done
chown -R "$(stat -c %u:%g .)" relaxed.robot.*
IN_IMAGE
