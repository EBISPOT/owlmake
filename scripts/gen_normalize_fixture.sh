#!/usr/bin/env bash
# Record what the ODK's `odk:normalize` writes: which normalizations a command makes, with
# and without its options, over an ontology of its own and over one that imports another.
#
#   scripts/gen_normalize_fixture.sh
#
# It writes robot/<case>.ofn in tests/fixtures/normalize, one for each line of lines.txt
# (the case, a tab, the command), over edit.ofn, and importing.ofn, which is the same and
# imports part.ofn. Needs docker, for the ROBOT 1.9.10 and the plugin of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/normalize:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G ROBOT_PLUGINS_DIRECTORY=/tools/robot-plugins
mkdir -p robot
while IFS=$'\t' read -r name command; do
  robot $command -o "robot/$name.ofn" < /dev/null
done < lines.txt
IN_IMAGE
