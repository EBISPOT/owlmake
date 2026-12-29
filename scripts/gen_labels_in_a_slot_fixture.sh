#!/usr/bin/env bash
# Record which label ROBOT names a class by, in functional syntax, where two labels of the
# class share a slot of its hash table and one of them came to the ontology after the other.
#
#   scripts/gen_labels_in_a_slot_fixture.sh
#
# It writes robot/ in tests/fixtures/labels-in-a-slot, over first.ofn, second.ofn,
# importing.ofn, which imports second.ofn, and template.tsv, and over base.ofn, both.ofn and
# root.ofn, which both import left.ofn and right.ofn. It writes first.owl too, which is
# first.ofn in RDF/XML. Every command is one ROBOT answers alike each time, and is run twice
# to show it. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to it, as a command and as a build's step.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/labels-in-a-slot:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
robot convert -i first.ofn -o first.owl
record() {
  local name=$1
  shift
  robot "$@" -o "robot/$name"
  robot "$@" -o /tmp/again.ofn
  cmp "robot/$name" /tmp/again.ofn
}
record rdf.ofn merge -i first.owl -i second.ofn
record written.ofn convert -i first.ofn -o /tmp/first.ofn merge -i second.ofn
record reasoned.ofn reason -i first.ofn merge -i second.ofn
record renamed.ofn rename -i first.ofn --mapping http://example.org/t#C60 http://example.org/t#D60 merge -i second.ofn
record template.ofn template -i first.owl --merge-before --template template.tsv
record imported.ofn convert -i importing.ofn -o /tmp/importing.ofn merge
record both.ofn convert -i base.ofn -o /tmp/base.ofn merge -i both.ofn
record root.ofn reason -i root.ofn merge
IN_IMAGE
