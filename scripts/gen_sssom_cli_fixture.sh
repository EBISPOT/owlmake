#!/usr/bin/env bash
# Record what ODK's `sssom-cli` makes of the mapping sets of tests/fixtures/sssom-cli:
#
#   cases.out   the set it writes with the arguments on each line of cases.txt. Each answer
#               follows a line `==> N <==`, and is `refused` where the command fails.
#
#   scripts/gen_sssom_cli_fixture.sh
#
# Needs docker, for the ODK image. tests/sssom.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/sssom-cli:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export made=/tmp/made
mkdir -p "$made"

answer() {
  eval "sssom-cli $(sed -n "$1p" cases.txt)" > "$made/$1" 2> "$made/$1.log" < /dev/null || echo refused > "$made/$1"
}
export -f answer

seq "$(wc -l < cases.txt)" | xargs -P "$(nproc)" -I{} bash -euo pipefail -c "answer {}"
for line in $(seq "$(wc -l < cases.txt)"); do
  echo "==> $line <=="
  cat "$made/$line"
done > cases.out
IN_IMAGE
