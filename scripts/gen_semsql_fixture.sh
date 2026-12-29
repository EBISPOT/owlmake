#!/usr/bin/env bash
# Record the database `semsql make` writes for each ontology of tests/fixtures/semsql:
#
#   scripts/gen_semsql_fixture.sh
#
# writes, for each NAME.ofn, NAME.owl (the ontology as RDF/XML, which the database is made
# from), NAME.entailed_edge.tsv and NAME.statements.tsv: the rows of those two tables,
# sorted, a blank node as `_:` alone. The order of the rows and the names of blank nodes
# are other ones in each run. tests/cli.rs holds the database of `om semsql make` to them.
#
# Needs docker, for the ROBOT and the SemSQL of the ODK image.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/semsql:/files" "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export LC_ALL=C
mkdir /tmp/made && cd /tmp/made
for file in /files/*.ofn; do
  name="$(basename "$file" .ofn)"
  robot convert -i "$file" -o "$name.owl"
  cp "$name.owl" "/files/$name.owl"
  semsql make "$name.db" > log 2>&1 || { cat log; exit 1; }
  for table in entailed_edge statements; do
    sqlite3 -separator $'\t' "$name.db" "select * from $table" | sed -E 's/_:[A-Za-z0-9]+/_:/g' | sort \
      > "/files/$name.$table.tsv"
    echo "$name.$table.tsv: $(wc -l < "/files/$name.$table.tsv") rows"
  done
done
chown "$(stat -c %u:%g /files)" /files/*
IN_IMAGE
