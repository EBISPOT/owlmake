#!/bin/bash
# Record the reports UBERON's ROBOT plugin writes for the inputs under
# tests/fixtures/inference-diff.
#
#   scripts/gen_inference_diff_fixture.sh
#
# Needs Docker and the network: it runs ROBOT 1.9.11 (odkfull v1.7) with version 0.5.1 of
# the plugin.
set -euo pipefail
dir=$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/inference-diff
plugins=$(mktemp -d)
trap 'rm -r "${plugins:?}"' EXIT
curl -sSfL -o "$plugins/uberon.jar" \
  https://github.com/obophenotype/uberon-robot-plugin/releases/download/uberon-robot-plugin-0.5.1/uberon.jar
docker run --rm -i -v "$dir":/work -v "$plugins":/plugins:ro -w /work \
  -e ROBOT_PLUGINS_DIRECTORY=/plugins obolibrary/odkfull:v1.7 bash -s "$(id -u):$(id -g)" <<'INSIDE'
set -euo pipefail
# diff <name> <head> <base> <option…>: what the change from <base> to <head> does.
diff() {
  local name=$1 head=$2 base=$3
  shift 3
  robot uberon:inference-diff --input "$head" --catalog catalog-v001.xml \
    --base-file "$base" --base-catalog catalog-v001.xml -d "$name.robot.md" "$@"
}
diff all head.ofn base.ofn
diff uberon head.ofn base.ofn --base-iri http://purl.obolibrary.org/obo/UBERON_
diff curies head.ofn base.ofn --base-iri CL: --base-iri UBERON:1
diff back base.ofn head.ofn
diff none head.ofn head.ofn
diff whelk head.ofn base.ofn --reasoner whelk
diff hermit head.ofn base.ofn -r HermiT
diff structural head.ofn base.ofn -r structural
diff unsatisfiable unsatisfiable.ofn satisfiable.ofn
diff satisfiable satisfiable.ofn unsatisfiable.ofn
diff unsatisfiable-hermit unsatisfiable.ofn satisfiable.ofn -r hermit
# The ontology goes on through the chain as it was.
robot uberon:inference-diff -i head.ofn -b base.ofn -B catalog-v001.xml -d chained.robot.md \
  annotate --annotation rdfs:comment later -o chained.robot.ofn
chown "$1" ./*.robot.*
INSIDE
