#!/usr/bin/env bash
# Record which class ROBOT's whelk names of several that are equivalent: the direct
# superclass of a class with few superclasses, in a small ontology and in one of a few
# axioms, the member of owl:Thing's node it names, and what `reduce --named-classes-only true` leaves above a class with few subclasses.
#
#   scripts/gen_whelk_small_sets_fixture.sh
#
# It writes robot/<case>.ofn in tests/fixtures/whelk-small-sets. Needs docker, for the
# ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/whelk-small-sets:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
mkdir -p robot
for name in cliques thing thing-among-many; do
  robot reason -i "$name.ofn" --reasoner whelk -o "robot/$name.ofn"
  robot reason -i "$name.ofn" --reasoner whelk --include-indirect true -o "robot/$name.indirect.ofn"
done
for name in three-axioms three-other-axioms with-an-inverse with-a-functional-property with-a-range; do
  robot reason -i "$name.ofn" --reasoner whelk -o "robot/$name.ofn"
  robot reduce -i "$name.ofn" --reasoner whelk --named-classes-only true -o "robot/$name.reduced.ofn"
done
robot reduce -i subclasses.ofn --reasoner whelk --named-classes-only true -o robot/subclasses.ofn
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
