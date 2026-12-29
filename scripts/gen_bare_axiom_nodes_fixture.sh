#!/usr/bin/env bash
# Record what ROBOT reads of `owl:Axiom` nodes that annotate a statement with nothing: in a
# document, and in the graph an update leaves.
#
#   scripts/gen_bare_axiom_nodes_fixture.sh
#
# It writes nodes.ttl.ofn, nodes.owl.ofn, kinds.ttl.ofn and unflagged.obo in
# tests/fixtures/bare-axiom-nodes.
# Needs docker, for the ROBOT 1.9.8 of the ODK image. tests/cli.rs holds owlmake to them.
set -euo pipefail
fixture="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/bare-axiom-nodes"
docker run --rm -v "$fixture:/files" -w /files "${ODK_IMAGE:-obolibrary/odkfull:v1.6}" bash -euc '
  robot convert -i nodes.ttl -o nodes.ttl.ofn
  robot convert -i nodes.owl -o nodes.owl.ofn
  robot convert -i kinds.ttl -o kinds.ttl.ofn
  robot query -i edit.obo --update unflag.ru -o unflagged.obo'
