#!/usr/bin/env bash
# Record what Jena's `arq` answers to the queries of tests/fixtures/arq-tables over data.ttl:
# for each line of queries.txt, after a line `==> N <==`, the table or the graph as it is
# written. The rows of the tables and the subjects of the graphs are in the order its tables in
# memory have them in.
#
#   scripts/gen_arq_tables_fixture.sh                            # answers.out, ODK 1.7's
#   ODK_FIXTURE_VERSION=1.6 scripts/gen_arq_tables_fixture.sh    # answers-odk-1.6.out
#
# Needs docker, for the Jena of the ODK image: 6.2.0 in ODK 1.7, 4.9.0 in ODK 1.6 and 1.6.1.
# tests/cli.rs holds owlmake to the answers. Each query is asked three times, and the script
# fails where the answers differ: `arq` names the blank nodes of a file anew each time, and has
# no order for them. The one of ODK 1.6 has none for the blank nodes of a graph it makes either,
# so the queries that make a block for a blank node (LOOSE) are left out there, and it writes no
# graph where `--results` names the form of a table. For ODK 1.6 it also records, in
# tests/fixtures/arq-results and arq-order, NAME.odk-1.6.FORM where the answer to a query there
# is not the one of NAME.jena.FORM. It leaves a language tag as it is written, where owlmake
# spells it as it usually is: such a table is left out, and in kinds.sparql `@EN` is `@en`.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
version="${ODK_FIXTURE_VERSION:-1.7}"
case "$version" in
  1.7) answers=answers.out loose="" graphs="--results tsv" ;;
  1.6) answers=answers-odk-1.6.out loose="10 12 19" graphs="" ;;
  *) echo "no answers are recorded for ODK $version" >&2; exit 1 ;;
esac
image="${ODK_IMAGE:-obolibrary/odkfull:v$version}"

docker run --rm -i -e answers="$answers" -e loose="$loose" -e graphs="$graphs" \
  -v "$here/tests/fixtures/arq-tables:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export made=/tmp/made
mkdir -p "$made"
answer() {
  { cat prefixes.sparql; sed -n "$1p" queries.txt; } > "$made/$1.sparql"
  results="--results tsv"
  if grep -qE 'CONSTRUCT|DESCRIBE' "$made/$1.sparql"; then results="$graphs"; fi
  for run in 1 2 3; do
    arq --data data.ttl --query "$made/$1.sparql" $results > "$made/$1.$run"
    cmp "$made/$1.1" "$made/$1.$run"
  done
}
export -f answer
asked=$(seq "$(wc -l < queries.txt)" | grep -vxF "$(printf '%s\n' ${loose:-none})")
echo "$asked" | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer {}"
for line in $asked; do
  echo "==> $line <=="
  cat "$made/$line.1"
done > "$answers"
IN_IMAGE

[ "$version" = 1.6 ] || exit 0
docker run --rm -i -v "$here/tests/fixtures:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
answer() {
  form="${1##*.}" name="${1%.jena.*}"
  arq --data "$(dirname "$1")/data.ttl" --query "$name.sparql" --results "$form" > "/tmp/$(basename "$name").$form"
  case "$name.$form" in
    arq-results/terms.count) ;;
    arq-results/tags.*|arq-results/terms.*) return ;;
  esac
  sed -i 's/"@EN$/"@en/' "/tmp/$(basename "$name").$form"
  cmp -s "$1" "/tmp/$(basename "$name").$form" || cp "/tmp/$(basename "$name").$form" "$name.odk-1.6.$form"
}
export -f answer
rm -f arq-results/*.odk-1.6.* arq-order/*.odk-1.6.*
ls arq-results/*.jena.* arq-order/*.jena.* | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer {}"
IN_IMAGE
