#!/usr/bin/env bash
# Record what ROBOT reads from a functional and a Manchester document whose prefixes have
# names that SPARQL has none of, as `_n:` and `a+b:`.
#
#   scripts/gen_prefix_names_fixture.sh
#
# It writes robot/names.<format> and robot/frames.<format> in tests/fixtures/prefix-names,
# over the two documents there. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/prefix-names:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export JAVA_OPTS=-Xmx1G LC_ALL=C.UTF-8
mkdir -p robot
for format in ofn ttl; do
  robot convert -i names.ofn -o "robot/names.$format"
done
for format in ofn omn; do
  robot convert -i frames.omn -o "robot/frames.$format"
done
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
