#!/usr/bin/env bash
# Record which label ROBOT names a class by, in functional syntax, after a merge whose
# second input imports ontologies that label the class too.
#
#   scripts/gen_merge_labels_fixture.sh
#
# It writes robot/merged.ofn in tests/fixtures/merge-labels, over first.ofn and second.ofn,
# which imports part.ofn, other.ofn and last.ofn. The classes are ones no two of whose
# labels share a slot of a hash table, for which ROBOT takes either. Needs docker, for the
# ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to it, as a command and as a build's step.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/merge-labels:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
robot merge -i first.ofn -i second.ofn -o robot/merged.ofn
robot merge -i first.ofn -i second.ofn -o /tmp/again.ofn
cmp robot/merged.ofn /tmp/again.ofn
IN_IMAGE
