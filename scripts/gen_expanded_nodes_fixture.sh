#!/usr/bin/env bash
# Record what ROBOT writes of a macro whose query makes blank nodes that stay blank nodes.
#
#   scripts/gen_expanded_nodes_fixture.sh
#
# It writes robot/ in tests/fixtures/expanded-nodes, over nodes.ofn: a value that is a text
# leaves the restriction the macro makes unreadable, so its node is an anonymous individual.
# ROBOT numbers those by chance. The command is run 40 times, and each file it wrote is kept
# once. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to one of them, the same each time.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/expanded-nodes:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx700m
rm -rf robot
mkdir -p robot /tmp/runs
for i in $(seq 40); do robot expand -i nodes.ofn -o "/tmp/runs/$i.ofn" >/dev/null 2>&1; done
n=0
for sum in $(sha256sum /tmp/runs/*.ofn | cut -d ' ' -f 1 | sort -u); do
  n=$((n + 1))
  cp "$(sha256sum /tmp/runs/*.ofn | awk -v s="$sum" '$1 == s { print $2; exit }')" "robot/$n.ofn"
done
IN_IMAGE
