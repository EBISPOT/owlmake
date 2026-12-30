#!/usr/bin/env bash
# Record what `kgx transform` of each ODK release makes of the OBO graphs under
# tests/fixtures/kgx, and write the tables of src/kgx_data that owlmake's own reads.
#
#   scripts/gen_kgx_fixture.sh [RELEASE...]
#
# commands.txt has a line for each run: the name its files get, then the graphs it reads.
# RELEASE/NAME_nodes.tsv and RELEASE/NAME_edges.tsv are what it writes, the UUID of an edge
# left out, since each run gives it another.
#
# Needs docker, for the kgx of the images, and the network, which kgx reads the Biolink model
# from. HTTPS_PROXY and CURL_CA_BUNDLE are handed on. tests/kgx.rs holds owlmake to the files.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -gt 0 ] || set -- 1.6 1.6.1 1.7
trust=()
[ -z "${CURL_CA_BUNDLE:-}" ] || trust=(-v "$CURL_CA_BUNDLE:/ca.crt:ro" -e REQUESTS_CA_BUNDLE=/ca.crt -e SSL_CERT_FILE=/ca.crt)
for release in "$@"; do
mkdir -p "$here/tests/fixtures/kgx/$release"
docker run --rm -i --network host -e HTTPS_PROXY -e https_proxy -e NO_PROXY -e no_proxy "${trust[@]}" \
  -v "$here/tests/fixtures/kgx:/files" -v "$here/src/kgx_data:/data" -w /files -e release="$release" \
  "obolibrary/odkfull:v$release" bash -s <<'IN_IMAGE'
set -euo pipefail
while read -r name graphs; do
  # What a set gives first is no part of an answer.
  for seed in 1 2; do
    PYTHONHASHSEED=$seed kgx transform --input-format obojson --output-format tsv --output "/tmp/$seed" $graphs > /tmp/log 2>&1 ||
      { cat /tmp/log; exit 1; }
    sed -i -E 's/^urn:uuid:[0-9a-f-]+/urn:uuid:/' "/tmp/${seed}_edges.tsv"
  done
  for kind in nodes edges; do
    cmp "/tmp/1_$kind.tsv" "/tmp/2_$kind.tsv"
    cp "/tmp/1_$kind.tsv" "$release/${name}_$kind.tsv"
  done
done < commands.txt

# The tables: one for ODK 1.7, one for the releases before it.
[ "$release" != 1.6 ] || exit 0
python3 - <<'TABLES'
import json, os
from kgx.prefix_manager import PrefixManager
from kgx.utils.kgx_utils import format_biolink_slots, get_biolink_element, get_toolkit

release = os.environ["release"]
toolkit = get_toolkit()

def predicate(curie):
    element = get_biolink_element(curie)
    if not element and release == "1.7":
        try:
            name = toolkit.get_element_by_mapping(curie)
        except IndexError:
            # The model maps the identifier to elements with nothing in common.
            return None
        element = name and toolkit.get_element(name)
    return format_biolink_slots(element.name.replace(",", "")) if element else None

names = ["biolink:" + name.replace(" ", "_") for name in toolkit.view.all_elements()]
table = {str(curie): predicate(str(curie)) for curie in [*toolkit.view.get_mapping_index(), *names]}
with open(f"/data/predicates-{release}.tsv", "w") as out:
    for curie, found in sorted(table.items()):
        if found:
            out.write(curie + ("" if found == curie else "\t" + found) + "\n")

# What `ObographSource` makes the category of a node from, for a namespace that names an
# element of the model, by its name or another, or an identifier the model maps to one.
import inflection, stringcase

def category(name):
    words = inflection.underscore(name) if "OBO" in name else stringcase.snakecase(name)
    return "biolink:" + inflection.camelize(words)

with open(f"/data/categories-{release}.tsv", "w") as out:
    for name in toolkit.view.all_elements():
        print("name", name, category(name), sep="\t", file=out)
    for name, aliases in toolkit.view.all_aliases().items():
        for alias in aliases:
            print("alias", alias, category(name), sep="\t", file=out)
    for identifier in sorted(map(str, toolkit.view.get_mapping_index())):
        try:
            name = toolkit.get_element_by_mapping(identifier)
        except IndexError:
            continue
        if name:
            print("id", identifier, category(name), sep="\t", file=out)
if release == "1.7":
    prefixes = {prefix: iri for prefix, iri in PrefixManager().prefix_map.items() if iri}
    with open("/data/runtime_prefix_map-1.7.json", "w") as out:
        json.dump(prefixes, out, indent=1, sort_keys=True)
TABLES
chown -R --reference=commands.txt "$release"
chown --reference=/data/obo_context.json /data/*
IN_IMAGE
done
