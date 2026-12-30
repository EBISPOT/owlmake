#!/usr/bin/env bash
# Record which prefixes of a document ROBOT declares in OBO with an `idspace:` line.
#
#   scripts/gen_obo_idspaces_fixture.sh
#
# It writes prefixes.robot.obo in tests/fixtures/obo-idspaces, over prefixes.ofn, whose
# prefixes are the namespaces of OWL, RDF, RDFS, XSD, XML and OBO, ones that go on from
# each and ones that enclose it. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to it.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/obo-idspaces:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
robot convert -i prefixes.ofn -o prefixes.robot.obo
chown "$(stat -c %u:%g .)" prefixes.robot.obo
IN_IMAGE
