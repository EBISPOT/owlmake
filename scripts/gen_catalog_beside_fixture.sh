#!/usr/bin/env bash
# Record what GNU Make and ROBOT write of documents in and outside the folder a build runs
# in, where a line names a catalog and where it names none.
#
#   scripts/gen_catalog_beside_fixture.sh
#
# It writes robot/<target> in tests/fixtures/catalog-beside for each target of the Makefile
# there, and none for one that fails. Needs docker, for GNU Make 4.3 and the ROBOT 1.9.8 of
# the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6}"

docker run --rm -i -v "$here/tests/fixtures/catalog-beside:/files" "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
rm -rf /files/robot /built
mkdir -p /files/robot
cp -r /files /built
cd /built
make -k all || true
for made in *.ofn *.tsv; do
  [ -e "/files/$made" ] || cp "$made" /files/robot/
done
IN_IMAGE
