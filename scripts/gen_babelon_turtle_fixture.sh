#!/usr/bin/env bash
# Record what the ODK image's `babelon convert --output-format owl` writes of the table under
# tests/fixtures/babelon-turtle.
#
#   scripts/gen_babelon_turtle_fixture.sh        (needs docker and obolibrary/odkfull:v1.6)
#
# The `owl:Axiom` of each row is a blank node, and they come in another order each run. The
# test in src/cmd/babelon.rs compares them as a set, and all that stands before them as it is.
set -euo pipefail
fixture="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/babelon-turtle"
docker run --rm -v "$fixture:/work" -w /work "${ODK_IMAGE:-obolibrary/odkfull:v1.6}" \
  babelon convert table.babelon.tsv --output-format owl -o expect.owl
