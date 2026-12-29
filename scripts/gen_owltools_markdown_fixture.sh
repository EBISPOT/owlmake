#!/usr/bin/env bash
# Record the pages `owltools --ontology-to-markdown` writes of an ontology with an axiom of
# every kind, at each of its levels.
#
#   scripts/gen_owltools_markdown_fixture.sh
#
# It writes level-0, level-1 and level-2 in tests/fixtures/owltools-markdown, over
# every.ofn. Needs docker, for the OWLTools of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6}"

docker run --rm -i -v "$here/tests/fixtures/owltools-markdown:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
rm -rf level-*
for level in 0 1; do
  owltools every.ofn --ontology-to-markdown -l "$level" "level-$level" > /dev/null 2>&1 < /dev/null
done
owltools every.ofn --ontology-to-markdown level-2 > /dev/null 2>&1 < /dev/null
IN_IMAGE
