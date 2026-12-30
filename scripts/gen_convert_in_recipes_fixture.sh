#!/usr/bin/env bash
# Record what ROBOT and OWLTools write, under GNU Make, for the rules of
# tests/fixtures/convert-in-recipes/Makefile: each file it makes, in made/.
#
#   scripts/gen_convert_in_recipes_fixture.sh
#
# Needs docker, for the Make, the ROBOT 1.9.11 and the OWLTools of the ODK image.
#
# tests/recipe.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/convert-in-recipes:/files" "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
mkdir /tmp/tree
cd /tmp/tree
cp /files/Makefile /files/*.ofn .
touch before
sleep 1
make all > /tmp/log 2>&1 || { tail -20 /tmp/log; exit 1; }
find . -type f -newer before -exec cp {} /files/made/ \;
chown -R "$(stat -c %u:%g /files)" /files/made
IN_IMAGE
