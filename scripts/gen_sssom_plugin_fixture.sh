#!/usr/bin/env bash
# Record what the SSSOM plugin for ROBOT of an ODK release makes of its commands and of the
# rules a ruleset is written in, in tests/fixtures/sssom-plugin/odk-RELEASE:
#
#   rules.out         for each line of rules.txt, a ruleset, what `sssom:inject` adds to
#                     terms.ofn by it: what the first ruleset, which makes nothing, does
#                     not write
#   inject.out        the ontology `sssom:inject` writes with the options on each line of
#                     inject.txt
#   bridge.out        the one it writes to its --bridge-file with those of bridge.txt
#   rename.out        the one `sssom:rename` makes of renamed.ofn with those of rename.txt
#   chain/            the files that chains of commands write: `sssom:inject` with
#                     dispatch.table and an output of its own ahead of another command,
#                     without the axioms going on, and with an ontology that imports one,
#                     and `sssom:rename` likewise
#   xref-extract.out  the mapping set `sssom:xref-extract` writes with those of
#                     xref-extract.txt; --append and --replace find old.sssom.tsv there
#
# Each answer follows a line `==> N <==`, and is `refused` where the command fails, or
# where it logs that it cannot read the ruleset, whose rules it then leaves out.
#
#   scripts/gen_sssom_plugin_fixture.sh [RELEASE...]
#
# Needs docker, for the plugins of the images. tests/sssom.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -gt 0 ] || set -- 1.6 1.6.1 1.7
for release in "$@"; do
plugins=/tools/robot-plugins
[ "$release" != 1.7 ] || plugins=/odk/resources/robot/plugins
mkdir -p "$here/tests/fixtures/sssom-plugin/odk-$release"
docker run --rm -i -v "$here/tests/fixtures/sssom-plugin:/files" -w /files -e ROBOT_PLUGINS_DIRECTORY="$plugins" \
  -e into="odk-$release" "obolibrary/odkfull:v$release" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
export made=/tmp/made
mkdir -p "$made"

# answer NAME LINE COMMAND…: run the command, which writes $made/NAME.LINE.ofn
answer() {
  local file="$made/$1.$2.ofn"
  shift 2
  if ! "$@" > "$file.log" 2>&1 || grep "Error when parsing" "$file.log" > /dev/null; then
    echo refused > "$file"
  fi
}
rules() {
  { cat prefixes.rules; sed -n "$1p" rules.txt; } > "$made/$1.rules"
  answer rules "$1" robot sssom:inject -i terms.ofn --sssom set.sssom.tsv --ruleset "$made/$1.rules" \
    -o "$made/rules.$1.ofn"
}
inject() {
  eval "answer inject $1 robot sssom:inject $(sed -n "$1p" inject.txt) -o $made/inject.$1.ofn"
}
bridge() {
  eval "answer bridge $1 robot sssom:inject $(sed -n "$1p" bridge.txt) --bridge-file $made/bridge.$1.ofn"
}
rename() {
  eval "answer rename $1 robot sssom:rename -i renamed.ofn $(sed -n "$1p" rename.txt) -o $made/rename.$1.ofn"
}
xref-extract() {
  cp old.sssom.tsv "$made/xref-extract.$1.ofn"
  eval "answer xref-extract $1 robot sssom:xref-extract --mapping-file $made/xref-extract.$1.ofn $(sed -n "$1p" xref-extract.txt)"
}
export -f answer rules inject bridge rename xref-extract

for name in rules inject bridge rename xref-extract; do
  seq "$(wc -l < $name.txt)" | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "$name {}"
  for line in $(seq "$(wc -l < $name.txt)"); do
    echo "==> $line <=="
    if [ $name = rules ] && [ "$line" != 1 ]; then
      grep -vxF -f "$made/rules.1.ofn" "$made/rules.$line.ofn" || true
    else
      # With an end to its last line, which functional syntax has not.
      sed '$a\' "$made/$name.$line.ofn"
    fi
  done > "$into/$name.out"
done

mkdir -p "$made/chain" "$made/apart"
cp dispatch.table "$made/chain"
cp dispatch.table "$made/apart"
note="annotate --annotation rdfs:comment noted"
of_small="-s small.sssom.tsv --ruleset tagged.rules --use-input-prefix-map"
robot sssom:inject -i crossed.ofn $of_small --dispatch-table "$made/chain/dispatch.table" \
  -o "$made/chain/injected.ofn" $note -o "$made/chain/injected-noted.ofn"
robot sssom:inject -i crossed.ofn $of_small --dispatch-table "$made/apart/dispatch.table" --no-merge \
  $note -o "$made/chain/apart-noted.ofn"
robot sssom:inject -i importing.ofn $of_small -o "$made/chain/importing.ofn" $note -o "$made/chain/importing-noted.ofn"
robot sssom:rename -i renamed.ofn -s replaced.sssom.tsv -o "$made/chain/renamed.ofn" $note -o "$made/chain/renamed-noted.ofn"
robot sssom:rename -i importing.ofn -s replaced.sssom.tsv -o "$made/chain/renamed-importing.ofn"
cmp "$made/chain/a.ofn" "$made/apart/a.ofn"
rm -rf "$into/chain" "$made/chain/dispatch.table"
cp -r "$made/chain" "$into/chain"
IN_IMAGE
done
