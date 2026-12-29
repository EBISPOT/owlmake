#!/usr/bin/env bash
# Record what ODK's SSSOM plugin for ROBOT makes of its commands and of the rules a
# ruleset is written in, in tests/fixtures/sssom-commands:
#
#   rules.out         for each line of rules.txt, a ruleset, what `sssom:inject` adds to
#                     terms.ofn by it: what the first ruleset, which makes nothing, does
#                     not write
#   inject.out        the ontology `sssom:inject` writes with the options on each line of
#                     inject.txt
#   rename.out        the one `sssom:rename` makes of renamed.ofn with those of rename.txt
#   xref-extract.out  the mapping set `sssom:xref-extract` writes of xrefs.ofn with those
#                     of xref-extract.txt; --append and --replace find old.sssom.tsv there
#
# Each answer follows a line `==> N <==`, and is `refused` where the command fails, or
# where it logs that it cannot read the ruleset, whose rules it then leaves out.
#
#   scripts/gen_sssom_commands_fixture.sh
#
# Needs docker, for the plugins of the ODK image. tests/sssom.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/sssom-commands:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_PLUGINS_DIRECTORY=/odk/resources/robot/plugins ROBOT_JAVA_ARGS=-Xmx1G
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
rename() {
  eval "answer rename $1 robot sssom:rename -i renamed.ofn $(sed -n "$1p" rename.txt) -o $made/rename.$1.ofn"
}
xref-extract() {
  cp old.sssom.tsv "$made/xref-extract.$1.ofn"
  eval "answer xref-extract $1 robot sssom:xref-extract -i xrefs.ofn --mapping-file $made/xref-extract.$1.ofn $(sed -n "$1p" xref-extract.txt)"
}
export -f answer rules inject rename xref-extract

for name in rules inject rename xref-extract; do
  seq "$(wc -l < $name.txt)" | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "$name {}"
  for line in $(seq "$(wc -l < $name.txt)"); do
    echo "==> $line <=="
    if [ $name = rules ] && [ "$line" != 1 ]; then
      grep -vxF -f "$made/rules.1.ofn" "$made/rules.$line.ofn" || true
    else
      # With an end to its last line, which functional syntax has not.
      sed '$a\' "$made/$name.$line.ofn"
    fi
  done > "$name.out"
done
IN_IMAGE
