#!/usr/bin/env bash
# Record what ROBOT makes of axioms that differ only in the order they state the
# members of a set in: they are one axiom, and where that is a rule, one copy's order
# is the one written.
#
#   scripts/gen_set_order_fixture.sh
#
# It writes robot/<case>.<format> in tests/fixtures/set-order, over left.ofn and
# right.ofn, which state the same axioms in two orders and one more each; twice.ofn,
# which states each of its axioms in two orders; and edit.ofn, whose two imports state
# one rule in two orders. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/set-order:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
for format in ofn owl; do
    robot merge -i left.ofn -i right.ofn -o "robot/merged.$format"
    robot convert -i twice.ofn -o "robot/twice.$format"
done
robot merge -i right.ofn -i left.ofn -o robot/merged-right.ofn
robot merge -i left.ofn -i right.ofn measure --metrics extended -o robot/merged.tsv
robot measure -i twice.ofn --metrics extended -o robot/twice.tsv
robot unmerge -i left.ofn -i right.ofn -o robot/left-only.ofn
robot unmerge -i right.ofn -i left.ofn -o robot/right-only.ofn
robot diff --left left.ofn --right right.ofn -o robot/diff.txt
robot merge -i edit.ofn -o robot/closure.ofn
robot merge -i twice.ofn -i edit.ofn -o robot/closure-second.ofn
robot merge -i edit.ofn -i twice.ofn --collapse-import-closure false -o robot/closure-kept.ofn
robot extract -i edit.ofn --method STAR --term http://example.org/A -o robot/module.ofn
IN_IMAGE
