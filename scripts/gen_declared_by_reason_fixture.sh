#!/usr/bin/env bash
# Record which entities that only an import names ROBOT declares after `reason` and
# `materialize`: all of them where the command changed nothing, and none where it did.
#
#   scripts/gen_declared_by_reason_fixture.sh
#
# It writes robot/<case> in tests/fixtures/declared-by-reason, over edit.ofn, which
# imports part.ofn, edit-related.ofn, which imports related.ofn and with it an object
# property, and mutual.ofn, whose classes A and B are equivalent. Needs docker, for the
# ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/declared-by-reason:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
equivalent="--axiom-generators EquivalentClass"
unstated="--exclude-duplicate-axioms true"
for reasoner in elk emr whelk hermit; do
    robot reason -i edit.ofn --reasoner $reasoner $equivalent -o robot/$reasoner.ofn
    # elk and whelk state a probe of the property while they classify, and take it back.
    robot reason -i edit-related.ofn --reasoner $reasoner $equivalent -o robot/$reasoner-related.ofn
done
robot reason -i edit.ofn $unstated -o robot/unstated.ofn
robot reason -i edit.ofn -o robot/asserted.ofn
robot reason -i edit.ofn $equivalent annotate --version-iri http://example.org/v1 -o robot/annotated.ofn
robot materialize -i edit-related.ofn --reasoner whelk --term http://example.org/none -o robot/materialized.ofn
robot reason -i mutual.ofn --reasoner hermit $unstated -o robot/mutual.ofn
robot reason -i mutual.ofn --reasoner hermit --annotate-inferred-axioms true -o robot/mutual-annotated.ofn
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
