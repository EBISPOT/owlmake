#!/usr/bin/env bash
# Record the solutions ROBOT gives the queries of two folders of tests/fixtures: for each
# line of queries.txt, after a line `==> N <==` in answers.out, the header and then the
# solutions in the order of their text.
#
#   scripts/gen_query_joins_fixture.sh
#
# - query-joins, over values.ttl, whose numbers are `1`, `01` and `1.0` and whose labels are
#   in `en-gb` and `en-GB`. Which of two terms join is what they show: where one side is
#   looked up in the graph a literal finds the others of its value, and where two finished
#   sides are compared it is itself alone. A plain subquery after a pattern is looked up too
#   (tests/fixtures/query-parts has one).
# - query-sizes, over terms.ttl, in which some terms are in few triples and some in most:
#   joins of triple patterns, alone, with a VALUES, and in an EXISTS, an OPTIONAL, a UNION
#   and a MINUS. The order of the solutions is left out, since for some of the queries it
#   follows the labels ROBOT gives blank nodes, which are others in every run.
#
# Needs docker. tests/cli.rs holds owlmake to the solutions.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ROBOT_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G made=/tmp/made
mkdir -p "$made"
answer() {
  local folder=$1 document=$2 line=$3
  local at="$made/$folder-$line"
  { cat "$folder/prefixes.sparql"; sed -n "${line}p" "$folder/queries.txt"; } > "$at.sparql"
  robot query -i "$folder/$document" --query "$at.sparql" "$at.tsv" > "$at.log" 2>&1
}
export -f answer
record() {
  local folder=$1
  local lines=$(seq "$(wc -l < "$folder/queries.txt")")
  xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer $1 $2 {}" <<< "$lines"
  for line in $lines; do
    echo "==> $line <=="
    head -n 1 "$made/$folder-$line.tsv"
    tail -n +2 "$made/$folder-$line.tsv" | LC_ALL=C sort
  done > "$folder/answers.out"
}
record query-joins values.ttl
record query-sizes terms.ttl
IN_IMAGE
