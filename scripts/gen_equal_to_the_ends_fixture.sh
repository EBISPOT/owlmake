#!/usr/bin/env bash
# Record what ROBOT's structural reasoner makes of a class equal to owl:Thing or to
# owl:Nothing: what `reduce` and `materialize` write, and MIREOT extraction.
#
#   scripts/gen_equal_to_the_ends_fixture.sh
#
# It writes robot/<case> in tests/fixtures/equal-to-the-ends. Needs docker, for the
# ROBOT 1.9.11 of the ODK image. `materialize` of bottom.ofn and an extraction from
# below-nothing.ofn write nothing: the first reports an incoherent ontology, the second
# never ends and runs out of stack.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/equal-to-the-ends:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
ex=http://example.org
thing=http://www.w3.org/2002/07/owl#Thing
nothing=http://www.w3.org/2002/07/owl#Nothing
mireot() { robot extract -i "$1" --method MIREOT "${@:3}" -o "robot/$2.ofn"; }
robot reduce -i top.ofn --reasoner structural -o robot/top-reduced.ofn
mireot top.ofn top-lower --lower-term $ex/P
mireot top.ofn top-thing --lower-term $thing
mireot top.ofn top-both --lower-term $ex/R --lower-term $thing
mireot bottom.ofn bottom-lower --lower-term $ex/P
mireot bottom.ofn bottom-nothing --lower-term $nothing
robot materialize -i restricted.ofn --reasoner structural -o robot/restricted.ofn
refused() { if "$@" -o /tmp/refused.ofn; then echo "written: $*" >&2; exit 1; fi; }
refused robot materialize -i bottom.ofn --reasoner structural
refused robot extract -i below-nothing.ofn --method MIREOT --lower-term $ex/X
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
