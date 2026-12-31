#!/bin/bash
# Generate the dosdp-tools fixtures for the query tests in tests/dosdp.rs: for
# each case in tests/fixtures/dosdp-query/cases.tsv the table dosdp-tools
# `query` writes for that ontology, pattern and options, into 0.19.3/. It also
# checks that dosdp-tools refuses each case refusals.tsv says it refuses.
#
#   scripts/gen_dosdp_query_fixtures.sh
#
# Needs Docker: the dosdp-tools that runs is 0.19.3, the one
# obolibrary/odkfull:v1.6 ships. The tables it writes are committed, so the
# test needs neither.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
dir="$root/tests/fixtures/dosdp-query"
image=obolibrary/odkfull:v1.6
docker run --rm -v "$dir":/work -w /work "$image" bash -c '
  set -eu
  # A tab is whitespace to `read`, which would join an empty field to the
  # next, so the fields are split on a unit separator instead.
  sep="$(printf "\037")"
  mkdir -p 0.19.3
  grep -v "^#" cases.tsv | tr "\t" "$sep" | while IFS="$sep" read -r expected ontology pattern options; do
    [ -n "$expected" ] || continue
    rm -f "0.19.3/$expected"
    # shellcheck disable=SC2086 # the options are a list of words
    if ! dosdp-tools query --obo-prefixes=true --ontology="$ontology" --template="patterns/$pattern" \
      $options --outfile="0.19.3/$expected" > /tmp/log 2>&1; then
      cat /tmp/log >&2
      echo "dosdp-tools refused $expected" >&2
      exit 1
    fi
    echo "wrote 0.19.3/$expected"
  done
  grep -v "^#" refusals.tsv | tr "\t" "$sep" | while IFS="$sep" read -r pattern options who message; do
    [ "$who" = both ] || continue
    # shellcheck disable=SC2086 # the options are a list of words
    if dosdp-tools query --obo-prefixes=true --ontology=probe.ofn --template="patterns/$pattern" \
      $options --outfile=/tmp/refused.tsv > /tmp/log 2>&1; then
      echo "dosdp-tools accepted $pattern $options" >&2
      exit 1
    fi
    echo "dosdp-tools refuses $pattern $options"
  done
'
