#!/usr/bin/env bash
# Record what ROBOT reads from RDF whose axiom nodes and lists have IRIs, or that says a
# thing of a node another way than an OWL ontology's own graph does, and how it writes two
# restrictions that look alike.
#
#   scripts/gen_rdf_nodes_fixture.sh
#
# It writes robot/<input>.<format> in tests/fixtures/rdf-nodes, over the documents there.
# Each is converted twice, since ROBOT names the blank nodes of Turtle anew each time and
# reads some documents by the order of the names; a document it reads two ways has no place
# here. equal-lists.ttl is what ROBOT writes of annotated axioms of two properties and of
# two classes that have equal lists. shared-annotation-nodes.owl is what OWLTools writes of
# axioms whose annotations are annotated alike. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to them. Two are not among them: ROBOT drops the literals of
# literal-definitions.ttl and the statements of undeclared-equivalents.ttl, and the .ofn
# beside each is what owlmake reads.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/rdf-nodes:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
for input in named-blocks.ttl named-blocks-xml.owl named-lists.ttl shared-lists.ttl equal-lists.ttl \
             named-definitions.ttl equivalent-kinds.ttl lists-with-an-inverse.ttl copied-inverses.ttl twins-with-a-repeated-structure.ofn \
             blocks-without-parts.ttl shared-annotation-nodes.owl written-alike.ofn; do
  for format in ofn owl ttl; do
    out="robot/${input%.*}.$format"
    robot convert -i "$input" -o "$out"
    robot convert -i "$input" -o "/tmp/again.$format"
    cmp "$out" "/tmp/again.$format"
  done
done
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
