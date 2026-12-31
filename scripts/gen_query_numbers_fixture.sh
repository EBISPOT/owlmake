#!/usr/bin/env bash
# Record what ROBOT answers the queries of tests/fixtures/query-numbers, which join numbers
# written in two ways, `2.5` and `2.50`: for each line of queries.txt, after a line
# `==> N <==`, the table as it is written.
#
#   scripts/gen_query_numbers_fixture.sh
#
# - answers.out: over numbers.ttl. ROBOT finds a number by its value.
# - as-written.out: over the same document with each number as a text, `"2.50"`, which joins
#   with the same text alone. The answers have the numbers again, and the rows are in the
#   order of their text.
#
# Needs docker. tests/cli.rs holds owlmake to the first where it emulates ROBOT and to the
# second where it does not. Each query is asked three times, and the script fails where the
# answers differ.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ROBOT_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/query-numbers:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
made=/tmp/made
mkdir -p "$made"
as_texts() { sed -E '/^@/!s/(^|[ (])([0-9]+(\.[0-9]+)?)\b/\1"\2"/g'; }
as_numbers() { sed -E 's/"([0-9]+(\.[0-9]+)?)"/\1/g'; }
as_texts < numbers.ttl > "$made/texts.ttl"
lines=$(seq "$(wc -l < queries.txt)")
for run in 1 2 3; do
  numbers= texts=
  for line in $lines; do
    { cat prefixes.sparql; sed -n "${line}p" queries.txt; } > "$made/$line.rq"
    { cat prefixes.sparql; sed -n "${line}p" queries.txt | as_texts; } > "$made/$line.texts.rq"
    numbers+=" --query $made/$line.rq $made/$line.$run.tsv"
    texts+=" --query $made/$line.texts.rq $made/$line.texts.$run.tsv"
  done
  robot query -i numbers.ttl $numbers
  robot query -i "$made/texts.ttl" $texts
  for line in $lines; do
    cmp "$made/$line.1.tsv" "$made/$line.$run.tsv"
    cmp "$made/$line.texts.1.tsv" "$made/$line.texts.$run.tsv"
  done
done
for line in $lines; do
  echo "==> $line <=="
  cat "$made/$line.1.tsv"
done > answers.out
for line in $lines; do
  echo "==> $line <=="
  as_numbers < "$made/$line.texts.1.tsv" > "$made/$line.tsv"
  head -n 1 "$made/$line.tsv"
  tail -n +2 "$made/$line.tsv" | LC_ALL=C sort
done > as-written.out
IN_IMAGE
