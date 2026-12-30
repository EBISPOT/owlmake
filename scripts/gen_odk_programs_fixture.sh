#!/usr/bin/env bash
# Record the names of the programs on the `PATH` of the ODK images, those of every release
# in one list: tests/fixtures/odk-programs.txt, which tests/architecture.rs reads.
#
#   scripts/gen_odk_programs_fixture.sh
#
# Needs docker.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
for release in 1.6 1.6.1 1.7; do
  docker run --rm -i "obolibrary/odkfull:v$release" sh -s <<'IN_IMAGE'
IFS=:
for folder in $PATH; do
  for program in "$folder"/*; do
    [ -f "$program" ] && [ -x "$program" ] && echo "${program##*/}"
  done
done
IN_IMAGE
done | LC_ALL=C sort -u > "$here/tests/fixtures/odk-programs.txt"
