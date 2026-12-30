#!/usr/bin/env bash
# Record which of two entities ROBOT takes for a label that both have.
#
#   scripts/gen_template_labels_fixture.sh
#
# It writes rows.robot.ofn in tests/fixtures/template-labels from rows.tsv over edit.ofn and
# y.ofn, which that imports, twice, and the two have to be the same. Every label of the rows is
# one of a class or a property of edit.ofn and of another of y.ofn. Needs docker, for the
# ROBOT 1.9.10 of the ODK image.
#
# tests/cli.rs holds owlmake to it.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/template-labels:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
for out in rows.robot.ofn /tmp/again.ofn; do
  robot --catalog catalog-v001.xml template -i edit.ofn --template rows.tsv \
    --ontology-iri http://purl.obolibrary.org/obo/z.owl -o "$out"
done
cmp rows.robot.ofn /tmp/again.ofn
chown "$(stat -c %u:%g rows.tsv)" rows.robot.ofn
IN_IMAGE
