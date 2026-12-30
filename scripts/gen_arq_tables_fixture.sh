#!/usr/bin/env bash
# Record what Jena's `arq` answers to the queries of tests/fixtures/arq-tables over data.ttl:
# for each line of queries.txt, after a line `==> N <==` in answers.out, the table or the graph
# as it is written. The rows of the tables and the subjects of the graphs are in the order its
# tables in memory have them in.
#
#   scripts/gen_arq_tables_fixture.sh
#
# Needs docker, for the Jena 6.2.0 of the ODK image. tests/cli.rs holds owlmake to the answers.
# Each query is asked three times, and the script fails where the answers differ: `arq` names
# the blank nodes of a file anew each time, and has no order for them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/arq-tables:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export made=/tmp/made
mkdir -p "$made"
answer() {
  { cat prefixes.sparql; sed -n "$1p" queries.txt; } > "$made/$1.sparql"
  for run in 1 2 3; do
    arq --data data.ttl --query "$made/$1.sparql" --results tsv > "$made/$1.$run"
    cmp "$made/$1.1" "$made/$1.$run"
  done
}
export -f answer
seq "$(wc -l < queries.txt)" | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer {}"
for line in $(seq "$(wc -l < queries.txt)"); do
  echo "==> $line <=="
  cat "$made/$line.1"
done > answers.out
IN_IMAGE
