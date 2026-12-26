#!/usr/bin/env bash
# Record what dicer-cli says of the ID-range files under tests/fixtures/id-ranges.
#
#   scripts/gen_id_ranges_fixture.sh
#
# Writes tests/fixtures/id-ranges/verdicts, one line a file, tab-separated: its
# name, `pass` or `fail` as `dicer-cli policy --assume-manchester` exits, and what
# it lists of a file that passes — `owner [first..after last)` for each range — or
# what it says of one that fails. Needs docker, for the dicer-cli of the ODK image.
#
# src/idpolicy.rs holds owlmake to the verdicts and the ranges.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"
dir="$here/tests/fixtures/id-ranges"

docker run --rm -i -v "$dir:/files:ro" -w /files "$image" bash -s > "$dir/verdicts.new" <<'IN_IMAGE'
one() {
  if said="$(dicer-cli policy --assume-manchester --list --min-size=0 "$1" 2>&1)"; then
    printf '%s\tpass\t%s\n' "$1" "$(sed 's/: \[/ [/' <<< "$said" | paste -sd ';' | sed 's/;/; /g')"
  else
    printf '%s\tfail\t%s\n' "$1" "$(head -1 <<< "${said#dicer-cli: }")"
  fi
}
export -f one
ls *.owl | xargs -P 4 -I{} bash -c 'one {}' | LC_ALL=C sort
IN_IMAGE
mv "$dir/verdicts.new" "$dir/verdicts"
