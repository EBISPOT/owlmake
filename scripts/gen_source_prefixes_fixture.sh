#!/usr/bin/env bash
# Record the RDF/XML that ROBOT writes of the documents of
# tests/fixtures/source-prefixes, each of which binds prefixes of its own to the
# namespaces the layout and its annotations are written with: FILE.out.owl for each
# FILE.ofn and FILE.owl.
#
#   scripts/gen_source_prefixes_fixture.sh
#
# Needs docker, for the ROBOT of the ODK image. tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/source-prefixes:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
rm -f *.out.owl
for file in *.ofn *.owl; do
  robot convert -i "$file" -o "${file%.*}.out.owl"
done
IN_IMAGE
