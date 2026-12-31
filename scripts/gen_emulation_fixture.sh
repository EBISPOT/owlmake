#!/usr/bin/env bash
# Record what the tools of an ODK release make of the inputs they spoil, in
# tests/fixtures/emulation/odk-RELEASE: for each line of commands.txt that names the
# release, `RELEASES|FILE|COMMAND`, the FILE its COMMAND writes, and nothing where the
# command fails. A line that names `-` is held to no tool: which of two synonyms with one
# text `remove synonym` leaves is another in every other run, of `obo-merged.ofn` the tool
# writes what owlmake does, and of `obo-metadata-tag.ofn` a frame that owlmake leaves out.
#
#   scripts/gen_emulation_fixture.sh [RELEASE...]
#
# Needs docker, for the images. tests/emulation.rs holds owlmake to these files where it
# emulates the release, and to those of tests/fixtures/emulation/owlmake, which are no
# tool's, where it emulates none.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -gt 0 ] || set -- 1.6 1.6.1 1.7
for release in "$@"; do
plugins=/tools/robot-plugins
[ "$release" != 1.7 ] || plugins=/odk/resources/robot/plugins
rm -rf "$here/tests/fixtures/emulation/odk-$release"
mkdir -p "$here/tests/fixtures/emulation/odk-$release"
docker run --rm -i -v "$here/tests/fixtures/emulation:/files" -w /files -e ROBOT_PLUGINS_DIRECTORY="$plugins" \
  -e release="$release" "obolibrary/odkfull:v$release" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
record() {
  IFS='|' read -r releases file command <<< "$(sed -n "$1p" commands.txt)"
  [[ " $releases " == *" $release "* ]] || return 0
  local made="/tmp/made/$1"
  mkdir -p "$made"
  cp inputs/* "$made"
  if (cd "$made" && rm -f "$file" && eval "$command") > "$made.log" 2>&1; then
    mkdir -p "$(dirname "odk-$release/$file")"
    cp "$made/$file" "odk-$release/$file"
  fi
}
export -f record
seq "$(wc -l < commands.txt)" | xargs -P 4 -I{} bash -euo pipefail -c "record {}"
IN_IMAGE
done
