#!/usr/bin/env bash
# Record the order GNU Make builds the targets of a generated Makefile in.
#
#   scripts/gen_make_order.sh <release>/<name> ...     (odk-1.6.1/coho)
#
# writes tests/fixtures/<release>/<name>/make-order: every target `make all`
# remakes with IMP, MIR and PAT off, one a line, in the order it remakes them.
# Nothing is built (`make -n -B`); a source file a rule lacks is created empty,
# in a copy, so that make goes past it. tests/builtin_rules.rs holds the release
# to that order.
#
# Needs Docker: the Makefile is read by the GNU Make of the ODK image
# (`ODK_IMAGE`, obolibrary/odklite:v1.6.1 by default), where the tools it looks
# for at start-up are.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"
for name in "$@"; do
  fixture="$here/tests/fixtures/$name"
  id="$(sed -n 's/^id: *//p' "$fixture/config.yaml")"
  repo="$(mktemp -d)"
  mkdir -p "$repo/src/ontology"
  if [ -d "$fixture/tree" ]; then cp -r "$fixture/tree/." "$repo/"; fi
  cp "$fixture/Makefile" "$repo/src/ontology/"
  cp "$fixture/config.yaml" "$repo/src/ontology/$id-odk.yaml"
  if [ -f "$fixture/own.Makefile" ]; then
    cp "$fixture/own.Makefile" "$repo/src/ontology/$id.Makefile"
  else
    : > "$repo/src/ontology/$id.Makefile"
  fi
  docker run --rm -i --network none -v "$repo:/work" -w /work/src/ontology "$image" bash -s > "$fixture/make-order" <<'INSIDE'
while :; do
  said="$(make -n -B --debug=b IMP=false MIR=false PAT=false all 2>&1)"
  lacks="$(sed -n "s/.*No rule to make target '\([^']*\)'.*/\1/p" <<< "$said" | sed -n 1p)"
  [ -n "$lacks" ] && [ ! -e "$lacks" ] || break
  mkdir -p "$(dirname "$lacks")" && : > "$lacks"
done
sed -n "s/.*Must remake target '\([^']*\)'.*/\1/p" <<< "$said"
INSIDE
  docker run --rm -v "$repo:/work" "$image" chown -R "$(id -u):$(id -g)" /work
  rm -rf "$repo"
  echo "wrote $fixture/make-order ($(wc -l < "$fixture/make-order") targets)"
done
