#!/usr/bin/env bash
# Record what ROBOT writes of tests/fixtures/clean-obo/axioms.ofn when a chain
# starts with a `convert --clean-obo`.
#
#   scripts/gen_clean_obo_fixture.sh
#
# For each option it writes three files: OPTION.obo, the cleaned document;
# OPTION.next.ofn, the ontology the next command of the chain has; and
# OPTION.next.obo, that ontology as OBO, written by a command given no option.
# Needs docker, for the ROBOT of the ODK image.
#
# tests/cli.rs holds the command line to them, and tests/recipe.rs a recipe.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/clean-obo:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
for option in drop-untranslatable-axioms simple; do
  robot convert -i axioms.ofn --check false --clean-obo "$option" -o "$option.obo" \
    convert -o "$option.next.ofn" \
    convert --check false -o "$option.next.obo"
done
IN_IMAGE
