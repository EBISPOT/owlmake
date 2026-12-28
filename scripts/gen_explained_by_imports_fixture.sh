#!/usr/bin/env bash
# Record which ontologies ROBOT's `explain` says state each axiom of an explanation, for an
# ontology with imports: as it was read, after `reason` asserted in it what an import
# states too, and after `reason --create-new-ontology true`.
#
#   scripts/gen_explained_by_imports_fixture.sh
#
# It writes robot/<case>.md in tests/fixtures/explained-by-imports, over edit.ofn, which
# imports part.ofn and other.ofn. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/explained-by-imports:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
unsatisfiable="--mode unsatisfiability --unsatisfiable"
reasoned="reason -i edit.ofn --reasoner structural"
new="$reasoned --create-new-ontology true"
robot explain -i edit.ofn --reasoner hermit $unsatisfiable all --explanation robot/read.md
robot explain -i edit.ofn --reasoner hermit --axiom "A SubClassOf D" --explanation robot/read-entailed.md
for reasoner in hermit elk; do
    robot $reasoned explain --reasoner $reasoner $unsatisfiable root --explanation robot/$reasoner-root.md
    robot $reasoned explain --reasoner $reasoner $unsatisfiable all --explanation robot/$reasoner-all.md
    robot $reasoned explain --reasoner $reasoner --axiom "A SubClassOf D" --explanation robot/$reasoner-entailed.md
    robot $new explain --reasoner $reasoner $unsatisfiable root --explanation robot/$reasoner-new-root.md
    robot $new explain --reasoner $reasoner $unsatisfiable all --explanation robot/$reasoner-new-all.md
done
robot $new explain --reasoner emr $unsatisfiable all --explanation robot/emr-new-all.md
# Nothing is asserted here, so the new ontology names neither class.
if robot reason -i edit.ofn --reasoner structural --axiom-generators EquivalentClass --create-new-ontology true \
    explain --reasoner hermit --axiom "A SubClassOf D" --explanation robot/unnamed.md; then
    echo "robot names a class the ontology does not" >&2
    exit 1
fi
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
