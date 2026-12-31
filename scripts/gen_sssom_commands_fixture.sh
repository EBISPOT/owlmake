#!/usr/bin/env bash
# Record what the sssom commands of an ODK release write of the mapping sets of
# tests/fixtures/sssom-commands, in a directory named for the release: one file for each line
# of its commands-odk-RELEASE.tsv, or of commands.tsv where it has none of its own. A line
# gives the name of the file and the command. The lists of the releases before the last have
# the commands that do not write in them what they write in the last.
#
#   scripts/gen_sssom_commands_fixture.sh [RELEASE...]
#
# The set a command makes has a random identifier where its input has none, which is
# recorded as the one owlmake gives. `diff` writes its rows in the order of a hash with a
# random seed: they are recorded sorted. So are the mappings of a set in Turtle, which are
# in the order of random identifiers. Needs docker, for the images of the releases.
#
# tests/sssom.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -gt 0 ] || set -- 1.6 1.6.1 1.7
for release in "$@"; do
    docker run --rm -i -v "$here/tests/fixtures/sssom-commands:/files" -w /files \
        -e release="$release" -e owner="$(id -u):$(id -g)" --entrypoint bash "obolibrary/odkfull:v$release" -s <<'IN_IMAGE'
set -euo pipefail
into="odk-$release"
rm -rf "$into"
mkdir "$into"
commands="commands-$into.tsv"
[ -e "$commands" ] || commands=commands.tsv
record() {
    local name="${1%%$'\t'*}" command="${1#*$'\t'}" to
    case "$name" in
        split-* | partition-*) mkdir "odk-$release/$name" && to="-d odk-$release/$name" ;;
        ttl-* | owl-*) to="-o odk-$release/$name.ttl" ;;
        json-* | fhir-* | ontoportal-*) to="-o odk-$release/$name.json" ;;
        *) to="-o odk-$release/$name.tsv" ;;
    esac
    sssom $command $to < /dev/null 2> /tmp/"$name".log || { cat /tmp/"$name".log >&2; return 1; }
}
export -f record
xargs -P "$(nproc)" -d '\n' -I '{}' bash -c 'record "$1"' _ '{}' < "$commands"
find "$into" -name '*.tsv' -exec sed -i -E \
    's#^(\# mapping_set_id: https://w3id.org/sssom/mappings/)[0-9a-f-]{36}$#\1owlmake#' {} +
for file in "$into"/diff-*.tsv; do
    [ -e "$file" ] || continue
    awk '/^#/ || !columns++ { print; fflush(); next } { print | "LC_ALL=C sort" }' "$file" > /tmp/sorted
    cat /tmp/sorted > "$file"
done
python3 - "$into"/*.ttl <<'IN_PYTHON'
import re, sys
for path in sys.argv[1:]:
    text = open(path, encoding="utf-8").read()
    # The mappings with no IRI: those a set lists, and those of an ontology.
    for one in (r"\[ a owl:Axiom ;.*?(?= \](?:,\n| ;\n| \.\n))", r"(?m)^\[\] a owl:(?:Axiom|Ontology) ;.*?(?= \.\n\n)"):
        ordered = iter(sorted(re.findall(one, text, re.S)))
        text = re.sub(one, lambda _: next(ordered), text, flags=re.S)
    open(path, "w", encoding="utf-8").write(text)
IN_PYTHON
chown -R "$owner" "$into"
IN_IMAGE
done
