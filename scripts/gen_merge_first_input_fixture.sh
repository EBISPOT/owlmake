#!/usr/bin/env bash
# Record what ROBOT's merge makes of its first input: the result has its identity and
# is written with its prefixes, and an empty file is an ontology with neither.
#
#   scripts/gen_merge_first_input_fixture.sh
#
# It writes robot/<first>.<format> in tests/fixtures/merge-first-input: `merge` of
# <first> and second.ttl, for each first input and format. Needs docker, for the ROBOT
# of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/merge-first-input:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
for first in empty.ttl bare.ofn; do
    for format in ttl ofn owl obo owx; do
        robot merge -i "$first" -i second.ttl -o "robot/$first.$format"
    done
done
# One name after another: the same, whatever an empty file is called.
for first in stamp blank.ofn; do
    robot merge -i "$first" -i second.ttl -o /tmp/other.ttl
    cmp /tmp/other.ttl robot/empty.ttl.ttl
done
robot merge -i empty.ttl -i stamp -o robot/nothing.ttl
if robot merge -i empty.json -i second.ttl -o /tmp/none.ttl; then exit 1; fi
IN_IMAGE
