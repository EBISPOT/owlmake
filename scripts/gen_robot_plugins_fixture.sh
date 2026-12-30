#!/usr/bin/env bash
# Record what ROBOT's plugins `odk` and `kgcl` of an ODK release make of the command lines
# under tests/fixtures/robot-plugins, in odk-RELEASE there.
#
# COMMAND.txt has one command line of COMMAND a line, with the command and its output left
# out, and chain.txt whole ones, of several commands. COMMAND.out has the answers, each after
# a line `==> N <==`:
#
#   failed            the command failed
#   --- INPUT         what `diff` says of the ontology it wrote against INPUT as
#                     `robot convert` writes it, which is in base/ (/dev/null for none)
#   --- FILE          a file the options name, whole
#   log: …            what the plugin itself logged, sorted
#
# build/ has a Makefile that runs the commands, and odk-1.7/build the files GNU Make makes with
# it.
#
#   scripts/gen_robot_plugins_fixture.sh [RELEASE...]
#
# COMMANDS="check import" records those alone, and leaves the answers of the others; the one
# called "build" is the Makefile's.
#
# Needs docker, for the plugins of the images. tests/robot_plugins.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -gt 0 ] || set -- 1.6.1 1.7
for release in "$@"; do
plugins=/tools/robot-plugins
[ "$release" != 1.7 ] || plugins=/odk/resources/robot/plugins
into="$here/tests/fixtures/robot-plugins/odk-$release"
[ -n "${COMMANDS:-}" ] || rm -rf "$into"
mkdir -p "$into"
docker run --rm -i -v "$here/tests/fixtures/robot-plugins:/files" -w /files -e ROBOT_PLUGINS_DIRECTORY="$plugins" \
  -e into="/files/odk-$release" -e names="${COMMANDS:-import check obsolete-replace apply store extract mint chain build}" "obolibrary/odkfull:v$release" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS="-Xmx1G -XX:+UseSerialGC -XX:TieredStopAtLevel=1"
export made=/tmp/made
mkdir -p "$made" "$into/base"

declare -A plugin=([import]=odk [check]=odk [obsolete-replace]=odk [apply]=kgcl [store]=kgcl [extract]=kgcl [mint]=kgcl [chain]=)

# base INPUT: INPUT as `robot convert` writes it.
base() {
  robot convert -i "$1" -o "$into/base/$1.ofn" > "$made/base.log" 2>&1 || { cat "$made/base.log"; exit 1; }
}
# answer PLUGIN NAME N: run line N of NAME.txt in a copy of the inputs, and say what came of it.
answer() {
  local dir="$made/$2.$3" line input whole status=0
  line="$(sed -n "$3p" "$2.txt")"
  rm -rf "$dir"
  mkdir -p "$dir"
  whole="$1:$2 $line -o out.ofn"
  [ "$2" != chain ] || whole="$line"
  cp -- *.ofn *.owl *.obo *.kgcl *.yaml *.json *.xml "$dir"
  input="$(sed -n -E 's/^(.* )?-i ([^ ]+).*/\2/p' <<< "$line")"
  case "$2 $line " in "apply "*" -c "* | "apply "*" --create "*) input= ;; esac
  (cd "$dir" && eval "robot $whole") > "$made/$2.$3.log" 2>&1 || status=$?
  {
    [ "$status" = 0 ] || echo failed
    if [ -e "$dir/out.ofn" ]; then
      echo "--- ${input:-/dev/null}"
      if [ -n "$input" ]; then diff "$into/base/$input.ofn" "$dir/out.ofn" || true; else diff /dev/null "$dir/out.ofn" || true; fi
    fi
    for file in first.ofn out.owl out.obo out.ttl rejects.rej rejected.kgcl.rej changes.kgcl.rej extracted.kgcl extracted.yaml; do
      if [ -e "$dir/$file" ]; then echo "--- $file"; cat "$dir/$file"; fi
    done
    sed -n -E 's/^[0-9-]+ [0-9:,]+ (WARN|ERROR|INFO) +org\.incenp\.[^ ]+ - /log: /p' "$made/$2.$3.log" | LC_ALL=C sort
  } > "$made/$2.$3.answer"
}
export -f base answer

printf '%s\n' *.ofn *.obo nested.owl | xargs -P "$(nproc)" -I{} bash -euo pipefail -c 'base {}'
for name in $names; do
  if [ "$name" = build ]; then
    # The Makefile is written for the commands of 1.7.
    [ "${into##*-}" = 1.7 ] || continue
    mkdir -p "$made/build" "$into/build"
    cp -- *.ofn *.owl *.obo *.kgcl *.json *.xml build/* "$made/build"
    given="$(ls "$made/build")"
    make -C "$made/build" > "$made/build.log" 2>&1 || { cat "$made/build.log"; exit 1; }
    for file in $(comm -13 <(echo "$given") <(ls "$made/build")); do cp "$made/build/$file" "$into/build"; done
    continue
  fi
  # A release may have no such command.
  [ "$name" = chain ] || robot help 2>/dev/null | grep -E "^ +${plugin[$name]}:$name( |$)" > /dev/null || continue
  seq "$(wc -l < "$name.txt")" | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer '${plugin[$name]}' $name {}"
  for line in $(seq "$(wc -l < "$name.txt")"); do
    echo "==> $line <=="
    cat "$made/$name.$line.answer"
  done > "$into/$name.out"
done
chmod -R a+rwX "$into"
IN_IMAGE
done
