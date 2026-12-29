#!/usr/bin/env bash
# Record the solutions ROBOT gives the queries of tests/fixtures/query-joins over
# values.ttl, whose numbers are `1`, `01` and `1.0` and whose labels are in `en-gb` and
# `en-GB`: for each line of queries.txt, after a line `==> N <==` in answers.out, the
# header and then the solutions in the order of their text.
#
#   scripts/gen_query_joins_fixture.sh
#
# Needs docker. tests/cli.rs holds owlmake to the solutions. Which of two terms join is
# what they show: where one side is looked up in the graph a literal finds the others of
# its value, and where two finished sides are compared it is itself alone. ROBOT also
# looks a plain subquery up after a pattern, which gives solutions SPARQL does not have;
# no query here is one of those.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ROBOT_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/query-joins:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G made=/tmp/made
mkdir -p "$made"
answer() {
  { cat prefixes.sparql; sed -n "$1p" queries.txt; } > "$made/$1.sparql"
  robot query -i values.ttl --query "$made/$1.sparql" "$made/$1.tsv" > "$made/$1.log" 2>&1
}
export -f answer
seq "$(wc -l < queries.txt)" | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer {}"
for line in $(seq "$(wc -l < queries.txt)"); do
  echo "==> $line <=="
  head -n 1 "$made/$line.tsv"
  tail -n +2 "$made/$line.tsv" | LC_ALL=C sort
done > answers.out
IN_IMAGE
