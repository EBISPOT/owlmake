#!/usr/bin/env bash
# Whether ROBOT reads the OBO files of a folder, those `obo_corpus.py run --out DIR` kept for one.
#
#   robot_reads.sh DIR [ODK RELEASE]      (default 1.7; needs docker, for the image)
#
# It says `read NAME` or `NOT READ NAME` and why. The `import:` lines are left out, so nothing is fetched.
set -euo pipefail
docker run --rm -i --network none -v "$(cd "$1" && pwd)":/files:ro -e ROBOT_JAVA_ARGS=-Xmx3G "obolibrary/odkfull:v${2:-1.7}" bash -s <<'IN_IMAGE'
one() {
  local name; name="$(basename "$1")"
  grep -av '^import: ' "$1" > "/tmp/$name"
  if robot convert -i "/tmp/$name" -o "/tmp/$name.ofn" > "/tmp/$name.log" 2>&1; then echo "read $name"
  else echo "NOT READ $name: $(grep -v '^Use\|^For' "/tmp/$name.log" | head -2 | tr '\n' ' ' | cut -c1-250)"; fi
  rm -f "/tmp/$name"*
}
export -f one
ls -Sr /files/*.obo | xargs -P 3 -I{} bash -c 'one {}'
IN_IMAGE
