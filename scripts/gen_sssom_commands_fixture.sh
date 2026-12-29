#!/usr/bin/env bash
# Record what the sssom commands write of the mapping sets of
# tests/fixtures/sssom-commands: one file for each line of its commands.tsv, which gives the
# name of the file and the command, under a directory named for the ODK release.
#
#   scripts/gen_sssom_commands_fixture.sh [RELEASE...]
#
# The set a command makes has a random identifier where its input has none, which is
# recorded as the one owlmake gives. `diff` writes its rows in the order of a hash with a
# random seed: they are recorded sorted. Needs docker, for the images of the releases.
#
# tests/sssom.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
for release in "${@:-1.7}"; do
    docker run --rm -i -v "$here/tests/fixtures/sssom-commands:/files" -w /files \
        -e release="$release" -e owner="$(id -u):$(id -g)" --entrypoint bash "obolibrary/odkfull:v$release" -s <<'IN_IMAGE'
set -euo pipefail
into="odk-$release"
rm -rf "$into"
mkdir "$into"
record() {
    local name="${1%%$'\t'*}" command="${1#*$'\t'}" to
    case "$name" in
        split-*) mkdir "odk-$release/$name" && to="-d odk-$release/$name" ;;
        *) to="-o odk-$release/$name.tsv" ;;
    esac
    sssom $command $to < /dev/null 2> /tmp/"$name".log || { cat /tmp/"$name".log >&2; return 1; }
}
export -f record
xargs -P "$(nproc)" -d '\n' -I '{}' bash -c 'record "$1"' _ '{}' < commands.tsv
find "$into" -name '*.tsv' -exec sed -i -E \
    's#^(\# mapping_set_id: https://w3id.org/sssom/mappings/)[0-9a-f-]{36}$#\1owlmake#' {} +
for file in "$into"/diff-*.tsv; do
    { grep '^#' "$file"; grep -v '^#' "$file" | head -1; grep -v '^#' "$file" | tail -n +2 | LC_ALL=C sort; } > /tmp/sorted
    cat /tmp/sorted > "$file"
done
chown -R "$owner" "$into"
IN_IMAGE
done
