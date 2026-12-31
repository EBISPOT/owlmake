#!/usr/bin/env bash
# Record what the commands of `runoak` that read an SQL database write in the ODK:
#
#   scripts/gen_runoak_fixture.sh
#
# writes tests/fixtures/runoak/{left,right}.owl from the .ofn files beside them, and
# tests/fixtures/runoak/odk-1.6/ and odk-1.7/ with the output of each command, by the lines
# OBA's own targets have. tests/cli.rs holds `om runoak` to them. Needs docker.
#
# `lexmatch` of either release stops at a database that `semsql make` wrote, since its table
# of prefixes gives `CHR` and `chr` one namespace. The row of `chr` is taken out first.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
for release in 1.6 1.7; do
  docker run --rm -i -e release="$release" -v "$here/tests/fixtures/runoak:/files" -w /files \
    "obolibrary/odkfull:v$release" bash -s <<'IN_IMAGE'
set -euo pipefail
out="/files/odk-$release"
mkdir -p "$out" /tmp/work
for name in left right; do
  [ "$release" = 1.7 ] || robot convert -i "$name.ofn" --format owl -o "$name.owl"
  cp "$name.owl" /tmp/work
done
cp terms.txt left-right.sssom.tsv /tmp/work
cd /tmp/work
for name in left right; do
  semsql make "$name.db" > /dev/null 2>&1
  python3 -c 'import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.execute("delete from prefix where prefix = ?", ("chr",))
db.commit()' "$name.db"
done
runoak -i left.db annotate --matches-whole-text --text-file terms.txt -O csv -o "$out/annotate.tsv"
runoak -i left.db lexmatch -o "$out/lexmatch.sssom.tsv" 2> /dev/null
PYTHONHASHSEED=0 runoak --input sqlite:left.owl diff-via-mappings -X sqlite:right.owl \
  --mapping-input left-right.sssom.tsv -o "$out/diff-via-mappings.yaml" 2> /dev/null
runoak -i left.db statistics --has-prefix OBA > "$out/statistics.yml"
wc -c "$out"/*
IN_IMAGE
done
