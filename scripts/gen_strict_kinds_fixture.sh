#!/usr/bin/env bash
# Record what ROBOT says under --strict of documents that use a name as something they do
# not declare it to be, and what it writes of one that needs no declaration.
#
#   scripts/gen_strict_kinds_fixture.sh
#
# It writes robot/<name>.txt in tests/fixtures/strict-kinds, the statements ROBOT could not
# read of <name>.ttl, and robot/named-definition.ofn. Needs docker, for the ROBOT 1.9.11 of
# the ODK image.
#
# Three documents have nothing recorded. ROBOT refuses two-ontologies.ttl too, and names no
# statement; of negative-assertion.ttl it names another statement than the one at fault; and
# it refuses declared.ttl, in which everything is declared: its --strict takes no class for
# a subclass of a restriction.
#
# tests/cli.rs holds owlmake to it.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/strict-kinds:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
refused() { ! robot --strict convert -i "$1.ttl" -o /tmp/refused.ofn 2>&1 && [ ! -e /tmp/refused.ofn ]; }
for name in domain literal literal-of-object-property ontology-annotation superclass \
    superclass-annotated rdfs-class disjoint inverse subproperty; do
  refused "$name" | sed -n '/^UNPARSED TRIPLES ERROR/,/^For details/p' | sed '$d' > "robot/$name.txt"
done
for name in two-ontologies negative-assertion declared; do
  refused "$name" > /dev/null
done
robot --strict convert -i named-definition.ttl -o robot/named-definition.ofn
IN_IMAGE
