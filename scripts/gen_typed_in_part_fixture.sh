#!/usr/bin/env bash
# Record which axioms ROBOT holds to be one where two documents type other strings of them.
#
#   scripts/gen_typed_in_part_fixture.sh
#
# It merges one.owl and other.owl of tests/fixtures/typed-in-part into merged.robot.owl and
# merged.robot.ofn, each twice, and the two have to be the same. The label of each class says
# what the two documents type. Needs docker, for the ROBOT 1.9.10 of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/typed-in-part:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
for format in owl ofn; do
  robot merge -i one.owl -i other.owl -o "merged.robot.$format"
  robot merge -i one.owl -i other.owl -o "/tmp/again.$format"
  cmp "merged.robot.$format" "/tmp/again.$format"
  chown "$(stat -c %u:%g one.owl)" "merged.robot.$format"
done
IN_IMAGE
