#!/usr/bin/env bash
# Record what `runoak diff` says of the two documents under tests/fixtures/runoak-diff.
#
#   scripts/gen_runoak_diff_fixture.sh
#
# Writes report.<type> for each output type, and counts.<type> for the types that
# count (`--statistics --group-by-property oio:hasOBONamespace`). runoak takes the
# terms, the rows of a table and the sections in an order that differs from run to
# run, and gives each change a random id: the seed fixes the first, and the ids are
# written as `uuid:`. Needs docker, for the runoak of the ODK image.
#
# src/cmd/runoak_diff.rs holds owlmake to them, in whichever order.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6}"
dir="$here/tests/fixtures/runoak-diff"

docker run --rm -i -v "$dir:/files" -w /files -e PYTHONHASHSEED=0 "$image" bash -s <<'IN_IMAGE'
set -e
report() { runoak -i simpleobo:before.obo diff -X simpleobo:after.obo -o "$@" 2> said || { cat said; exit 1; }; }
for type in yaml kgcl csv md; do report "report.$type" --output-type "$type"; done
for type in yaml csv; do
  report "counts.$type" --output-type "$type" --statistics --group-by-property oio:hasOBONamespace
done
rm said
sed -i -E 's/uuid:[0-9a-f-]+/uuid:/' report.yaml report.csv
IN_IMAGE
