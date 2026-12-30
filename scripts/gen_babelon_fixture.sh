#!/usr/bin/env bash
# Record what the `babelon` of ODK 1.7 writes for the command lines of
# tests/fixtures/babelon/commands.txt: for line N, recorded/N.txt is its standard output,
# and recorded/ holds each file it writes. It holds what `make` builds of the Makefile there,
# too, with that babelon and ROBOT.
#
#   scripts/gen_babelon_fixture.sh
#
# `translate` wants a key for its service, though none of these lines asks it for anything.
# The container has no network, which babelon looks for and does without.
# Needs docker. tests/babelon.rs holds owlmake to the files.
set -euo pipefail

files="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/babelon"
mkdir -p "$files/recorded"
docker run --rm -i --network none -v "$files:/files" obolibrary/odkfull:v1.7 bash -s <<'IN_IMAGE'
set -euo pipefail
export OPENAI_API_KEY=none
cp -r /files /tmp/files
cd /tmp/files
touch /tmp/before
n=0
while read -r line; do
  n=$((n + 1))
  # shellcheck disable=SC2086
  babelon $line > "/files/recorded/$n.txt" < /dev/null
done < commands.txt
make -j4 all
find . -maxdepth 1 -type f -newer /tmp/before -exec cp {} /files/recorded/ \;
chown -R --reference=/files/commands.txt /files/recorded
IN_IMAGE
