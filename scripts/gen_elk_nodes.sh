#!/usr/bin/env bash
# Record the nodes of the hierarchy ELK infers of tests/fixtures/elk-nodes/ontology.ofn: in
# nodes.txt each by its number, its class and the classes directly above it, and in below.txt
# the classes below X:root in the order the reasoner lists them.
#
#   scripts/gen_elk_nodes.sh
#
# ELK is asked with one thread. The numbers are other ones each time, and the order goes by
# them. Needs docker, for the ELK of the ROBOT 1.9.11 of the ODK image.
#
# src/reason/elk_order.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/elk-nodes:/files" -v "$here/scripts:/scripts:ro" -w /files "$image" \
  bash -s <<'IN_IMAGE'
set -euo pipefail
javac -cp /odk/tools/robot.jar -d /tmp /scripts/gen_elk_nodes.java
java -XX:ActiveProcessorCount=1 -cp /odk/tools/robot.jar:/tmp gen_elk_nodes \
  ontology.ofn http://purl.obolibrary.org/obo/X_root . 2> /dev/null
chown "$(stat -c %u:%g .)" nodes.txt below.txt
IN_IMAGE
