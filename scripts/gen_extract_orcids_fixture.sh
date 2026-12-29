#!/usr/bin/env bash
# Record what ODK's ROBOT plugin writes of the people an ontology names.
#
#   scripts/gen_extract_orcids_fixture.sh
#
# It writes robot/<case> in tests/fixtures/extract-orcids: edit.ofn, which imports
# part.ofn, names people, and orcidio.ofn, which imports more.ofn, describes some of
# them. Needs docker, for the ROBOT 1.9.11 and the plugin of the ODK 1.7 image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/extract-orcids:/files" -w /files \
  -e ROBOT_PLUGINS_DIRECTORY=/odk/resources/robot/plugins "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
extract="robot odk:extract-orcids -i edit.ofn --orcid-file orcidio.ofn"
$extract -o robot/any.ofn
$extract -o robot/any.owl
$extract --property dc:creator -o robot/creators.ofn
$extract --property http://purl.org/dc/terms/contributor --property rdfs:seeAlso -o robot/two-properties.ofn
$extract --property dc:publisher -o robot/nobody.ofn
$extract annotate --ontology-iri http://example.org/people.owl -o robot/named.ofn
robot merge -i edit.ofn odk:extract-orcids --orcid-file orcidio.ofn --property dc:creator -o robot/after-a-merge.ofn
IN_IMAGE
