#!/usr/bin/env bash
# Record the values ROBOT's `reason` gives individuals of data properties with hermit,
# and that it gives none with jfact.
#
#   scripts/gen_data_values_fixture.sh
#
# It writes robot/<case> in tests/fixtures/data-values, over edit.ofn, which imports
# part.ofn. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/data-values:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
reason() { robot reason -i edit.ofn --reasoner "$2" --axiom-generators PropertyAssertion "${@:3}" -o "robot/$1.ofn"; }
reason hermit hermit
reason hermit-new hermit --create-new-ontology true
reason hermit-unstated hermit --exclude-duplicate-axioms true
reason jfact jfact
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
