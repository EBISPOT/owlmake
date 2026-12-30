#!/usr/bin/env bash
# Record what ROBOT writes of an ontology that a chain updates with SPARQL over a dataset
# on disk (`query --temporary-file true --update`).
#
#   scripts/gen_update_on_disk_fixture.sh
#
# It writes robot/<file> in tests/fixtures/update-on-disk for each line of lines.txt there:
# the file, and the commands that make it. Needs docker, for the ROBOT 1.9.8 of the ODK
# image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6}"

docker run --rm -i -v "$here/tests/fixtures/update-on-disk:/files" "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
rm -rf /files/robot
cp -r /files /made
mkdir /files/robot
cd /made
while read -r made line; do
  robot $line < /dev/null
  cp "$made" /files/robot/
done < lines.txt
IN_IMAGE
