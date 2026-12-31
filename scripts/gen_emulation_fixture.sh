#!/usr/bin/env bash
# Record what the tools of an ODK release make of the inputs they spoil, in
# tests/fixtures/emulation/odk-RELEASE: for each line of commands.txt that names the
# release, `RELEASES|FILE|COMMAND`, the FILE its COMMAND writes, and nothing where the
# command fails. A line that names `-` is held to no tool: which of two synonyms with one
# text `remove synonym` leaves is another in every other run, of `obo-merged.ofn` the tool
# writes what owlmake does, and of `obo-metadata-tag.ofn` a frame that owlmake leaves out. The
# line of `denied-one.ttl` names no ODK 1.6, whose two nodes with no name have another order
# in every other run.
#
#   PLUGINS=FOLDER scripts/gen_emulation_fixture.sh [RELEASE...]
#
# FOLDER has the plugins of ROBOT that are in no image: uberon.jar, of
# obophenotype/uberon-robot-plugin at uberon-robot-plugin-0.5.1, and upheno.jar, of
# monarch-initiative/monarch-robot-plugins at v0.0.3, each as `mvn package` makes it. ROBOT
# loads them beside those of the release. The IRI `sssom merge` gives a set, another in every
# run, is recorded as https://w3id.org/sssom/mappings/owlmake.
#
# Needs docker, for the images. tests/emulation.rs holds owlmake to these files where it
# emulates the release, and to those of tests/fixtures/emulation/owlmake, which are no
# tool's, where it emulates none.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
: "${PLUGINS:?a folder with uberon.jar and upheno.jar}"
[ -e "$PLUGINS/uberon.jar" ] && [ -e "$PLUGINS/upheno.jar" ]
[ $# -gt 0 ] || set -- 1.6 1.6.1 1.7
for release in "$@"; do
plugins=/tools/robot-plugins
[ "$release" != 1.7 ] || plugins=/odk/resources/robot/plugins
rm -rf "$here/tests/fixtures/emulation/odk-$release"
mkdir -p "$here/tests/fixtures/emulation/odk-$release"
docker run --rm -i -v "$here/tests/fixtures/emulation:/files" -v "$PLUGINS:/plugins:ro" -w /files -e plugins="$plugins" \
  -e release="$release" "obolibrary/odkfull:v$release" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G ROBOT_PLUGINS_DIRECTORY=/tmp/plugins
mkdir "$ROBOT_PLUGINS_DIRECTORY"
cp "$plugins"/*.jar /plugins/uberon.jar /plugins/upheno.jar "$ROBOT_PLUGINS_DIRECTORY"
record() {
  IFS='|' read -r releases file command <<< "$(sed -n "$1p" commands.txt)"
  [[ " $releases " == *" $release "* ]] || return 0
  local made="/tmp/made/$1"
  mkdir -p "$made"
  cp inputs/* "$made"
  if (cd "$made" && rm -f "$file" && eval "$command") > "$made.log" 2>&1; then
    mkdir -p "$(dirname "odk-$release/$file")"
    sed -E 's#^(\# mapping_set_id: https://w3id.org/sssom/mappings/)[0-9a-f-]{36}$#\1owlmake#' "$made/$file" > "odk-$release/$file"
  fi
}
export -f record
seq "$(wc -l < commands.txt)" | xargs -P 4 -I{} bash -euo pipefail -c "record {}"
IN_IMAGE
done
