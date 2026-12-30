#!/usr/bin/env bash
# Record the database `semsql make` writes for each ontology of tests/fixtures/semsql:
#
#   scripts/gen_semsql_fixture.sh
#
# writes, for each NAME.ofn, NAME.owl (the ontology as RDF/XML, which the database is made
# from), NAME.entailed_edge.tsv and NAME.statements.tsv: the rows of those two tables in
# ODK 1.6.1, sorted, a blank node as `_:` alone. NAME.entailed_edge.odk-1.6.tsv has the
# rows of ODK 1.6. The order of the rows and the names of blank nodes are other ones in
# each run. A run may lose rows of `entailed_edge` as well, so each table has the rows of
# three runs. tests/cli.rs holds the database of `om semsql make` to them.
#
# Needs docker, for the ROBOT and the SemSQL of the two ODK images.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"

record() { # RELEASE SUFFIX TABLE...
  local release="$1" suffix="$2"
  shift 2
  docker run --rm -i -v "$here/tests/fixtures/semsql:/files" "obolibrary/odkfull:$release" bash -s "$suffix" "$@" <<'IN_IMAGE'
set -euo pipefail
export LC_ALL=C
suffix="$1"
shift
mkdir /tmp/made && cd /tmp/made
for file in /files/*.ofn; do
  name="$(basename "$file" .ofn)"
  if [ -z "$suffix" ]; then
    robot convert -i "$file" -o "/files/$name.owl"
  fi
  cp "/files/$name.owl" "$name.owl"
  for run in 1 2 3; do
    rm -f "$name.db" "$name"-*
    semsql make "$name.db" > log 2>&1 || { cat log; exit 1; }
    for table in "$@"; do
      sqlite3 -separator $'\t' "$name.db" "select * from $table" | sed -E 's/_:[A-Za-z0-9]+/_:/g' | sort > "$table.$run"
    done
  done
  for table in "$@"; do
    # A row that stands twice in a table of one run does in what is recorded.
    cp "$table.1" "$table.all"
    for run in 2 3; do
      comm -13 "$table.all" "$table.$run" | sort -m - "$table.all" > "$table.more"
      mv "$table.more" "$table.all"
    done
    cp "$table.all" "/files/$name.$table$suffix.tsv"
    echo "$name.$table$suffix.tsv: $(wc -l < "/files/$name.$table$suffix.tsv") rows"
  done
done
chown "$(stat -c %u:%g /files)" /files/*
IN_IMAGE
}

record v1.6.1 "" entailed_edge statements
record v1.6 .odk-1.6 entailed_edge
