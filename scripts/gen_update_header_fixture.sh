#!/usr/bin/env bash
# Record what ROBOT writes after an update that deletes, inserts or changes a part of the
# ontology's own header: its IRI, its version IRI, its imports and its annotations. Each line of
# tests/fixtures/update-header/updates.txt is a name and an update, and each is run over the
# documents plain, full, imports, unnamed and none. answers.out has, after a line
# `==> document update <==`, the ontology in functional syntax.
#
#   scripts/gen_update_header_fixture.sh
#
# Needs docker. tests/cli.rs holds `om query --update` to the answers. Each is run three times,
# and the script fails where they differ. One pair is left out, since ROBOT gives the document
# without an ontology an IRI by the update that inserts one in 22 runs of 24, and in the others
# writes no ontology IRI.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ROBOT_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/update-header:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G made=/tmp/made
mkdir -p "$made"
while read -r name update; do
  { cat prefixes.sparql; echo "$update"; } > "$made/$name.ru"
done < updates.txt
answer() {
  for run in 1 2 3; do
    robot query -i "$1.ttl" --update "$made/$2.ru" -o "$made/$1-$2.$run.ofn" > "$made/$1-$2.log" 2>&1 \
      || { echo "$1 $2 failed:"; cat "$made/$1-$2.log"; return 1; }
    cmp "$made/$1-$2.1.ofn" "$made/$1-$2.$run.ofn" || return 1
  done
}
export -f answer
names=$(cut -d ' ' -f 1 updates.txt)
for document in plain full imports unnamed none; do
  for name in $names; do echo "$document $name"; done
done | grep -vx 'none add-first' > "$made/all"
xargs -P "$(nproc)" -L 1 bash -euo pipefail -c 'answer "$0" "$1"' < "$made/all"
while read -r document name; do
  echo "==> $document $name <=="
  cat "$made/$document-$name.1.ofn"
done < "$made/all" > answers.out
IN_IMAGE
