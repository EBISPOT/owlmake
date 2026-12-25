#!/bin/bash
# Write the automata an emulated `--reasoner hermit` is held to
# (tests/fixtures/hermit-roles/automata.txt): for each role box in boxes.txt
# beside it, the automaton HermiT builds for each role, made minimal and
# deterministic, which is the same whatever shape HermiT assembled it in.
#
#   scripts/gen_hermit_role_automata.sh path/to/robot.jar
#
# Needs Java 21 and ROBOT 1.9.7's jar or 1.9.11's, both of which carry HermiT
# 1.4.5.456. The output is committed, so the build and the tests need neither.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
jar=${1:?usage: gen_hermit_role_automata.sh path/to/robot.jar}
hermit=$(unzip -p "$jar" META-INF/maven/net.sourceforge.owlapi/org.semanticweb.hermit/pom.properties | sed -n 's/^version=//p')
if [ "$hermit" != 1.4.5.456 ]; then
  echo "gen_hermit_role_automata.sh: needs HermiT 1.4.5.456, found ${hermit:-none}" >&2
  exit 1
fi
fixtures=$root/tests/fixtures/hermit-roles
env -u JAVA_TOOL_OPTIONS -u _JAVA_OPTIONS java -cp "$jar" "$root/scripts/gen_hermit_role_automata.java" \
  < "$fixtures/boxes.txt" > "$fixtures/automata.txt"
