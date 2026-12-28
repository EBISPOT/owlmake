#!/usr/bin/env bash
# Record the property assertions ROBOT's `reason` makes with the reasoners that infer
# none (elk and emr) and with the structural one, which makes those it is told.
#
#   scripts/gen_property_assertions_fixture.sh
#
# It writes robot/<case> in tests/fixtures/property-assertions, over values.ofn and over
# edit.ofn, which imports it. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/property-assertions:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
reason() { robot reason -i "$1" --reasoner "$2" --axiom-generators PropertyAssertion "${@:4}" -o "robot/$3.ofn"; }
for reasoner in elk emr structural; do
    reason values.ofn $reasoner $reasoner
    reason values.ofn $reasoner $reasoner-new --create-new-ontology true
done
reason edit.ofn elk elk-imports
# elk makes no assertion, so there is none that cannot be annotated.
reason values.ofn elk elk-annotated --annotate-inferred-axioms true
reason edit.ofn structural structural-imports
reason edit.ofn structural structural-unstated --exclude-duplicate-axioms true
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
