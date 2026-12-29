#!/usr/bin/env bash
# Record what ROBOT answers of documents that name one unnamed node from several axioms:
# general axioms about it, with those of the entities that hold it too, and rules. The
# graph that a query runs over has it as one node, and goes on having it so while a
# command leaves the axioms that hold it as they are.
#
#   scripts/gen_shared_nodes_queried_fixture.sh
#
# It writes robot/<document>.<case>.<query>.csv in tests/fixtures/shared-nodes-queried, for
# each document there, each line of commands.tsv (a case, and the commands ahead of the
# query) and each query. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/shared-nodes-queried:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
mkdir -p robot
for document in *.ttl; do
  while IFS=$'\t' read -r name commands; do
    for query in *.sparql; do
      robot ${commands/INPUT/$document} --query "$query" "robot/${document%.ttl}.$name.${query%.sparql}.csv" < /dev/null
    done
  done < commands.tsv
done
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
