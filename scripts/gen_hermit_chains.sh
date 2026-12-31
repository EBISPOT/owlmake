#!/usr/bin/env bash
# Record what ROBOT's HermiT finds of the ontologies in tests/fixtures/hermit-chains/ontologies,
# each of which has a relation it loses, in the folder `robot` beside them.
#
#   scripts/gen_hermit_chains.sh
#
# Needs docker, for the ROBOT 1.9.10 of the ODK image.
#
# tests/emulation.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/hermit-chains:/files" -w /files/ontologies "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
ls | xargs -P 4 -I{} robot reason -i {} -r hermit \
  --axiom-generators "SubClass EquivalentClass ClassAssertion PropertyAssertion" -o ../robot/{}
chown -R "$(stat -c %u:%g ..)" ../robot
IN_IMAGE
