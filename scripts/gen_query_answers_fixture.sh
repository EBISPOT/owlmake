#!/usr/bin/env bash
# Record the rows ROBOT gives the queries of six folders of tests/fixtures: for each line
# of queries.txt, after a line `==> N <==` in answers.out, the table as it is written.
#
#   scripts/gen_query_answers_fixture.sh
#
# - query-parts, over classes.ttl: queries with a part after an OPTIONAL that reads a
#   variable the OPTIONAL leaves unbound in some rows, with a REDUCED, with a subquery on
#   numbers, and with aggregates of nothing.
# - query-optionals, over classes.ttl: queries with several patterns that read what one or
#   more OPTIONAL parts leave unbound in some rows, beside those parts, in a UNION and in
#   another OPTIONAL, and a REDUCED subquery that does; and with a subquery, or a UNION with
#   a pattern after it, in an OPTIONAL after another that may bind the same variable.
# - query-distinct, over classes.ttl: a SELECT DISTINCT subquery with solutions beside it that
#   are found twice, by a path, a UNION, a VALUES or a subquery, before it and after it.
# - query-sorts, over labels.ttl: an ORDER BY, a MIN and a MAX over values that compare in a
#   circle: texts with no language and in several, and numbers beside texts.
# - query-dataset, over document.owl, with `--tdb true`: the order a dataset on disk reads
#   its indexes in, and how it holds numbers and dates. construct.robot.ttl is what
#   construct.sparql makes.
# - query-ways, over terms.ttl: paths that lead from one term to another in several ways, as
#   `:label|:name` does where both properties have the value.
#
# Needs docker. tests/cli.rs holds owlmake to the rows and to their order. Each query is
# asked three times, and the script fails where the answers differ.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ROBOT_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G made=/tmp/made
answer() {
  local folder=$1 document=$2 line=$3 options=
  local at="$made/$folder-$line"
  # A folder for a dataset is a query on disk, whatever `--tdb` says.
  if [ "${4:-}" = on-disk ]; then options="--tdb true --tdb-directory $at.tdb"; fi
  { cat "$folder/prefixes.sparql"; sed -n "${line}p" "$folder/queries.txt"; } > "$at.sparql"
  for run in 1 2 3; do
    robot query -i "$folder/$document" $options --query "$at.sparql" "$at.$run.tsv" > "$at.log" 2>&1
    cmp "$at.1.tsv" "$at.$run.tsv"
  done
}
export -f answer
record() {
  local folder=$1
  local lines=$(seq "$(wc -l < "$folder/queries.txt")")
  xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer $1 $2 {} ${3:-}" <<< "$lines"
  for line in $lines; do
    echo "==> $line <=="
    cat "$made/$folder-$line.1.tsv"
  done > "$folder/answers.out"
}
mkdir -p "$made"
record query-parts classes.ttl
record query-optionals classes.ttl
record query-distinct classes.ttl
record query-sorts labels.ttl
record query-dataset document.owl on-disk
record query-ways terms.ttl
cd query-dataset
robot query -i document.owl --tdb true --tdb-directory "$made/construct" --query construct.sparql construct.robot.ttl
IN_IMAGE
