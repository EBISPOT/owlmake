#!/usr/bin/env bash
# Record what ROBOT's whelk finds about unions that have an expression among their members:
# what the union is below, and that it has no members where none of its parts has any.
#
#   scripts/gen_whelk_unions_fixture.sh
#
# It writes above.robot.ofn and without-members.robot.txt in tests/fixtures/whelk-unions.
# Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/whelk-unions:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
robot reason -i above.ofn --reasoner whelk -o above.robot.ofn
if robot reason -i without-members.ofn --reasoner whelk -o /dev/null > said.txt 2>&1; then exit 1; fi
sed -n 's/.* unsatisfiable: //p' said.txt > without-members.robot.txt
rm said.txt
chown "$(stat -c %u:%g .)" above.robot.ofn without-members.robot.txt
IN_IMAGE
