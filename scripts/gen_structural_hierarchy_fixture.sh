#!/usr/bin/env bash
# Record what ROBOT's `reason --reasoner structural` infers: every superclass, over chains
# and cycles, and what it infers of an ontology that `--create-new-ontology` made over
# imports, after some of that ontology's axioms are removed.
#
#   scripts/gen_structural_hierarchy_fixture.sh
#
# It writes robot/<case> in tests/fixtures/structural-hierarchy, over chain.ofn, over
# cycles.ofn and over edit.ofn, which imports part.ofn. Needs docker, for the ROBOT 1.9.11
# of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/structural-hierarchy:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
structural="reason --reasoner structural"
indirect="--include-indirect true"
new="--create-new-ontology true"
robot $structural -i chain.ofn $indirect -o robot/chain-indirect.ofn
robot $structural -i cycles.ofn $new -o robot/cycles.ofn
robot $structural -i edit.ofn $indirect -o robot/edit-indirect.ofn

term="--term http://example.org"
only="--trim false --axioms subclass --preserve-structure false"
# What is left tells no parent of C and C2, of X and Y, or of N.
robot reason -i edit.ofn $new --exclude-owl-thing true remove $term/D $structural -o robot/untold-class.ofn
robot reason -i edit.ofn $new remove $term/X $term/Y $term/E $only $structural -o robot/untold-cycle.ofn
robot reason -i edit.ofn $new remove $term/N $term/N2 $term/E $only $structural $indirect -o robot/untold-parts.ofn
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
