#!/usr/bin/env bash
# Record the rows ROBOT gives the queries of tests/fixtures/query-parts over classes.ttl:
# for each line of queries.txt, after a line `==> N <==` in answers.out, the table as it
# is written.
#
#   scripts/gen_query_parts_fixture.sh
#
# Needs docker. tests/cli.rs holds owlmake to the rows and to their order. The queries are
# those with a part after an OPTIONAL that reads a variable the OPTIONAL leaves unbound in
# some rows, those with a REDUCED, and those with a subquery on numbers. Each is asked three times, and the script fails where
# the answers differ.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ROBOT_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/query-parts:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G made=/tmp/made
mkdir -p "$made"
answer() {
  { cat prefixes.sparql; sed -n "$1p" queries.txt; } > "$made/$1.sparql"
  for run in 1 2 3; do
    robot query -i classes.ttl --query "$made/$1.sparql" "$made/$1.$run.tsv" > "$made/$1.log" 2>&1
    cmp "$made/$1.1.tsv" "$made/$1.$run.tsv"
  done
}
export -f answer
seq "$(wc -l < queries.txt)" | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer {}"
for line in $(seq "$(wc -l < queries.txt)"); do
  echo "==> $line <=="
  cat "$made/$line.1.tsv"
done > answers.out
IN_IMAGE
