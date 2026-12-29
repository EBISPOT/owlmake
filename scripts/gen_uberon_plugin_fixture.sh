#!/bin/bash
# Record what UBERON's ROBOT plugin writes for the inputs under
# tests/fixtures/uberon-plugin.
#
#   scripts/gen_uberon_plugin_fixture.sh
#
# Needs Docker and the network: it runs ROBOT 1.9.10 (odklite v1.6.1) with
# version 0.5.1 of the plugin.
set -euo pipefail
dir=$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/uberon-plugin
plugins=$(mktemp -d)
trap 'rm -rf "$plugins"' EXIT
curl -sSfL -o "$plugins/uberon.jar" \
  https://github.com/obophenotype/uberon-robot-plugin/releases/download/uberon-robot-plugin-0.5.1/uberon.jar
robot() {
  docker run --rm -v "$dir":/work -v "$plugins":/plugins:ro -w /work \
    -e ROBOT_PLUGINS_DIRECTORY=/plugins obolibrary/odklite:v1.6.1 robot "$@"
}
# merge <input> <name> <option…>: the sets of <input> merged, in <name>.robot.owl
merge() {
  local input=$1 name=$2
  shift 2
  robot uberon:merge-equivalent-sets -i "$input" "$@" -o "$name.robot.owl"
}
merge equivalent-sets.ofn equivalent-sets.scored \
  -s UBERON=10 -s CL=9 -s CARO=5 -l UBERON=10 -l CL=9 -d UBERON=10 -d CL=9
merge equivalent-sets.ofn equivalent-sets.leader-only -s CL=9
merge equivalent-sets.ofn equivalent-sets.in-order \
  -s UBERON -s CL -s ZFA -l UBERON -l CL -d CL -d ZFA -c ZFA -c MA
merge equivalent-sets.ofn equivalent-sets.overlapping \
  -s C=5 -s CL=9.5 -s U=7 -s UBERON=-3 -s Z=4 -s ZFA=1.1e1 -s http://purl.obolibrary.org/obo/M=8
merge equivalent-sets.ofn equivalent-sets.whelk -s CL=9 -r whelk
merge prefixes.owl prefixes -s CL=9 -l CL=9
merge imports.ofn imports -s UBERON=10 -s CL=9 -l UBERON=10 -l CL=9
merge imports.ofn imports.merged -s UBERON=10 -s CL=9 merge
merge imports.ofn imports.reasoned -s UBERON=10 -s CL=9 -l UBERON=10 reason -r ELK reduce relax
merge imports.ofn imports.module -s UBERON=10 -s CL=9 extract -m BOT --term http://purl.obolibrary.org/obo/UBERON_1
merge imports.ofn imports.climbed -s UBERON=10 -s CL=9 \
  extract -m MIREOT --lower-term http://purl.obolibrary.org/obo/UBERON_3
merge imports.ofn imports.options \
  --iri-priority UBERON --iri-priority CL --comment-priority CL --preserve ZFA --reasoner hermit
merge whelk-ties.ofn whelk-ties -s UBERON=2 -s CL=1 -r whelk
# The label a comment names a merged class by, and the numbers of an ontology and
# what it imports.
robot uberon:merge-equivalent-sets -i imports.ofn -s UBERON=10 -s CL=9 -o imports.comments.robot.ofn
robot uberon:merge-equivalent-sets -i imports.ofn -s UBERON=10 -s CL=9 merge -o imports.merged-comments.robot.ofn
robot uberon:merge-equivalent-sets -i renamed-labels.ofn -s ZFA=2 convert -f obo -o renamed-labels.robot.obo
robot uberon:merge-equivalent-sets -i imports.ofn -s UBERON=10 -s CL=9 \
  measure --metrics extended -o imports.measured.robot.csv
# The numbers of unnamed individuals after commands of the plugin: those of an ontology,
# of what it imports, and of what a later command reads.
subset="uberon:create-species-subset --taxon NCBITaxon:9606 --reasoner ELK --root http://example.org/Root"
apart="--collapse-import-closure false"
robot merge -i unnamed.ofn $apart $subset merge --input unnamed-more.ofn $apart convert -o unnamed.robot.ofn
robot merge -i unnamed.ofn $apart $subset merge --input unnamed-more.ofn \
  uberon:merge-equivalent-sets -s CL=9 merge --input unnamed-more.ofn convert -o unnamed.merged.robot.ofn
robot uberon:merge-equivalent-sets -i unnamed.ofn -s CL=9 \
  $subset merge --input unnamed-more.ofn convert -o unnamed.opened.robot.ofn
