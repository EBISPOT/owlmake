#!/usr/bin/env bash
# Record how ROBOT writes the ontology of a `query --update` that is given a format.
#
#   scripts/gen_updated_ontologies_fixture.sh
#
# It writes tests/fixtures/updated-ontologies/robot from edit.ofn and namespace.ru, each file
# twice, and the two have to be the same. Needs docker, for the ROBOT 1.9.10 of the ODK image.
#
# tests/recipe.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/updated-ontologies:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
update="query -i edit.ofn --update namespace.ru"
record() {
  local name=$1
  shift
  robot "$@" -o "robot/$name"
  robot "$@" -o "/tmp/$name"
  cmp "robot/$name" "/tmp/$name"
}
record functional.tmp $update --format ofn
record turtle.owl $update -f ttl
record tagged.txt $update --format obo
record goes-on.owl $update --format ofn -o /tmp/part-way.tmp annotate --ontology-iri http://purl.obolibrary.org/obo/y.owl
chown -R "$(stat -c %u:%g edit.ofn)" robot
IN_IMAGE
