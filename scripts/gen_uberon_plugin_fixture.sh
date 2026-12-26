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
robot uberon:merge-equivalent-sets -i equivalent-sets.ofn \
  -s UBERON=10 -s CL=9 -s CARO=5 -l UBERON=10 -l CL=9 -d UBERON=10 -d CL=9 \
  -o equivalent-sets.scored.robot.owl
robot uberon:merge-equivalent-sets -i equivalent-sets.ofn -s CL=9 \
  -o equivalent-sets.leader-only.robot.owl
robot uberon:merge-equivalent-sets -i prefixes.owl -s CL=9 -l CL=9 \
  -o prefixes.robot.owl
