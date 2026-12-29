#!/usr/bin/env bash
# Record what ROBOT reads in OBO documents: the address of a bare name that a document
# uses both as an id and as a tag or a qualifier (obo-first-uses), the escapes of a
# quoted text (obo-escapes), and a synonym whose scope names a property
# (obo-synonym-scopes).
#
#   scripts/gen_obo_reading_fixture.sh
#
# It writes <name>.robot.ofn beside every <name>.obo of the three directories in
# tests/fixtures. Needs docker, for the ROBOT of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
for file in obo-first-uses/*.obo obo-escapes/*.obo obo-synonym-scopes/*.obo; do
    robot convert -i "$file" -o "${file%.obo}.robot.ofn"
done
IN_IMAGE
