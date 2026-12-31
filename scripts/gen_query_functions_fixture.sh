#!/usr/bin/env bash
# Record what ROBOT and Jena's `arq` answer to the calls of tests/fixtures/query-functions: for
# each line of calls.txt, an expression, a line of robot.txt and one of arq.txt with the term it
# gives, or with nothing where the call is an error. Many of the calls are given a text that is
# no value of what they take, which is where the tools differ.
#
#   scripts/gen_query_functions_fixture.sh                            # robot.txt and arq.txt, ODK 1.7's
#   ODK_FIXTURE_VERSION=1.6.1 scripts/gen_query_functions_fixture.sh  # those of the same names and -odk-1.6
#
# Needs docker, for the tools of the ODK image: ROBOT 1.9.11 and Jena 6.2.0 in ODK 1.7, Jena
# 4.9.0 in ODK 1.6.1, whose ROBOT has the Jena of the later one and prints a number as Java 11
# does. tests/cli.rs holds `om query` to the files of ROBOT and `om arq` to the others.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
version="${ODK_FIXTURE_VERSION:-1.7}"
case "$version" in
  1.7) recorded="robot:robot.txt arq:arq.txt" ;;
  1.6.1) recorded="robot:robot-odk-1.6.txt arq:arq-odk-1.6.txt" ;;
  *) echo "no answers are recorded for ODK $version" >&2; exit 1 ;;
esac
image="${ODK_IMAGE:-obolibrary/odkfull:v$version}"

docker run --rm -i -e recorded="$recorded" -v "$here/tests/fixtures/query-functions:/files" -w /files "$image" bash -s <<'IN_IMAGE'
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
for file in $recorded; do
  tail -n 1 "$made/${file%%:*}.tsv" | tr -d '\r' | tr '\t' '\n' > "${file#*:}"
  [ "$(wc -l < "${file#*:}")" = "$(wc -l < calls.txt)" ]
done
IN_IMAGE
