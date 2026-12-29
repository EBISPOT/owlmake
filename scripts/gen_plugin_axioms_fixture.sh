#!/usr/bin/env bash
# Record what ODK's ROBOT plugins make of the Manchester syntax they are given:
#
#   tests/fixtures/plugin-axioms/axioms.out.ofn
#                    the ontology `sssom:inject` puts the axioms of axioms.rules in
#   tests/fixtures/plugin-axioms/refused.txt
#                    axioms it refuses, one to a line: `create_axiom` with one of them
#                    is no rule. A line it reads fails this script.
#   tests/fixtures/plugin-axioms/subsets/N.ofn
#                    the subset `odk:subset` makes of terms.ofn with the options on line
#                    N of subsets.txt, or no file for a line it refuses
#
#   scripts/gen_plugin_axioms_fixture.sh
#
# Needs docker, for the plugins of the ODK image. tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/plugin-axioms:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_PLUGINS_DIRECTORY=/odk/resources/robot/plugins ROBOT_JAVA_ARGS=-Xmx1G
robot sssom:inject -i terms.ofn --sssom terms.sssom.tsv --ruleset axioms.rules -o axioms.out.ofn
while IFS= read -r axiom; do
  { grep '^prefix' axioms.rules; printf 'predicate==* -> create_axiom("%s");\n' "$axiom"; } > /tmp/refused.rules
  if ! robot sssom:inject -i terms.ofn --sssom terms.sssom.tsv --ruleset /tmp/refused.rules -o /tmp/refused.ofn 2>&1 | grep "Cannot parse" > /dev/null; then
    echo "it reads: $axiom" >&2
    exit 1
  fi
done < refused.txt
mkdir -p subsets
line=0
while IFS= read -r options; do
  line=$((line + 1))
  eval "robot odk:subset -i terms.ofn $options -o subsets/$line.ofn" > /dev/null 2>&1 || echo "line $line is refused"
done < subsets.txt
IN_IMAGE
