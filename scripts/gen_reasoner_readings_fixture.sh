#!/usr/bin/env bash
# Record what ROBOT gives where a reasoner reads an ontology in a way of its own: the
# reasons `explain` finds for a statement about a class that has no members, what
# `materialize` makes of a term it cannot read, and what `reason` with jfact makes of
# owl:topDataProperty, of a key and of numbers.
#
#   scripts/gen_reasoner_readings_fixture.sh
#
# It writes robot/<case> in tests/fixtures/reasoner-readings. Needs docker, for the
# ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/reasoner-readings:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
explain() {
  robot explain -i "$1.ofn" --reasoner "$2" --axiom "http://example.org/C SubClassOf http://example.org/D" \
    --explanation "robot/$1.$2.md"
}
for reasoner in elk emr whelk; do
  for name in unsatisfiable disjoint above-thing; do explain "$name" "$reasoner"; done
done
materialize() { robot materialize -i properties.ofn --reasoner elk "${@:2}" -o "robot/$1.ofn"; }
materialize unread-term --term nope:x
materialize unread-terms --term-file unread-terms.txt
materialize read-term --term nope:x --term http://example.org/r
materialize other-term --term nope:x --term http://example.org/other
generators="SubClass EquivalentClass ClassAssertion PropertyAssertion"
for name in top-data numbers; do
  robot reason -i "$name.ofn" --reasoner jfact --axiom-generators "$generators" --include-indirect true \
    --equivalent-classes-allowed all -o "robot/$name.ofn"
done
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
