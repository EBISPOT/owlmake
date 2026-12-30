#!/usr/bin/env bash
# Record what ROBOT and Jena's `arq` answer to the calls of tests/fixtures/query-functions: for
# each line of calls.txt, an expression, a line of robot.txt and one of arq.txt with the term it
# gives, or with nothing where the call is an error. Many of the calls are given a text that is
# no value of what they take, which is where the two differ.
#
#   scripts/gen_query_functions_fixture.sh
#
# Needs docker, for the ROBOT and the Jena 6.2.0 of the ODK image. tests/cli.rs holds `om query`
# to the one and `om arq` to the other.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/query-functions:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
made=$(mktemp -d)
{
  echo "PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>"
  echo "SELECT"
  awk '{ print "  (" $0 " AS ?x" NR ")" }' calls.txt
  echo "{}"
} > "$made/calls.sparql"
echo '<http://ex/o> a <http://www.w3.org/2002/07/owl#Ontology> .' > "$made/empty.ttl"
export ROBOT_JAVA_ARGS=-Xmx1G
robot query -i "$made/empty.ttl" --query "$made/calls.sparql" "$made/robot.tsv" > "$made/log" 2>&1 || { cat "$made/log"; exit 1; }
arq --data "$made/empty.ttl" --query "$made/calls.sparql" --results tsv > "$made/arq.tsv" 2> "$made/log" || { cat "$made/log"; exit 1; }
for tool in robot arq; do
  tail -n 1 "$made/$tool.tsv" | tr -d '\r' | tr '\t' '\n' > "$tool.txt"
  [ "$(wc -l < "$tool.txt")" = "$(wc -l < calls.txt)" ]
done
IN_IMAGE
