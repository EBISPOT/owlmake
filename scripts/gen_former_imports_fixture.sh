#!/usr/bin/env bash
# Record what ROBOT's `diff` and `measure` make of an ontology another command of the
# same command line hands them: one whose imports are read, and one `reason
# --create-new-ontology true` has taken the imports out of.
#
#   scripts/gen_former_imports_fixture.sh
#
# It writes robot/<case> in tests/fixtures/former-imports. Needs docker, for the
# ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/former-imports:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
new="reason -i edit.ofn --reasoner ELK --create-new-ontology true"
robot $new diff --right edit.ofn -o robot/new.txt
robot $new diff --right edit.ofn --labels true -o robot/new-labels.txt
robot reason -i edit.ofn --reasoner ELK diff --right edit.ofn -o robot/reasoned.txt
robot merge -i edit.ofn --collapse-import-closure false diff --right edit.ofn -o robot/merged.txt
robot $new measure --metrics all -o robot/new.tsv
robot reason -i edit.ofn --reasoner ELK measure --metrics all -o robot/reasoned.tsv
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
