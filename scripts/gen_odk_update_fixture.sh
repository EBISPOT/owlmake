#!/bin/bash
# Generate an oracle fixture for `update_repo` (tests/update_repo.rs): what
# ODK's own `odk.py update` — `odk update`, from 1.7 on — does to a repository.
#
#   scripts/gen_odk_update_fixture.sh <name> <repository>
#
# <repository> is a directory laid out from the repository root, holding at
# least src/ontology/<id>-odk.yaml and the edit file. Writes
# tests/fixtures/odk-<version>-update/<name>/before (the repository, its
# configuration as an owlmake.yaml) and .../after (the files owlmake's
# update_repo is answerable for, as ODK left them).
#
# The release is 1.6.1; ODK_FIXTURE_VERSION names another. For 1.5.x and from 1.7 on
# ODK's own image runs it, which needs Docker and nothing else.
# Any other needs `uv`, network access the first time, and `robot` on the PATH with the
# ODK plugin in $ROBOT_PLUGINS_DIRECTORY: ODK edits the import declarations by
# running `robot odk:import`. Every import the edit file declares must resolve
# (through the catalog, to a file in <repository>), or that command fails.
set -euo pipefail
VERSION=${ODK_FIXTURE_VERSION:-1.6.1}
name=$1; repository=$(cd "$2" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
case $VERSION in
1.5|1.5.*) in_image=yes ; standard="standard_build: odk-1.5" ;;
1.[0-6]|1.[0-6].*) in_image= ; standard= ;;
*) in_image=yes ; standard="standard_build: odk-$VERSION" ;;
esac
# The release as a file states it: `1.7` alone would be a number.
case $VERSION in *.*.*) stated=$VERSION ;; *) stated=$VERSION.0 ;; esac
cache="${TMPDIR:-/tmp}/owlmake-odk-$VERSION-full"
[ -n "$in_image" ] || [ -d "$cache/template" ] || { mkdir -p "$cache" && curl -sfL \
  "https://github.com/INCATools/ontology-development-kit/archive/refs/tags/v$VERSION.tar.gz" \
  | tar -xz --strip-components=1 -C "$cache"; }
out="$root/tests/fixtures/odk-$VERSION-update/$name"
work=$(mktemp -d)
rm -rf "$out"; mkdir -p "$out/before" "$out/after"
cp -R "$repository/." "$work/"
# What updates a repository in 1.5 is a script of the repository's, which ODK writes with
# the rest of a new repository of that configuration.
case $VERSION in
1.5|1.5.*) update='set -e; config=$(ls *-odk.yaml); mkdir -p ../scripts
  /tools/odk.py seed -c -g -C "$config"; cp "target/${config%-odk.yaml}/src/scripts/update_repo.sh" ../scripts/
  sh ../scripts/update_repo.sh; rm -rf target ../scripts/update_repo.sh' ;;
*) update='odk update' ;;
esac
if [ -n "$in_image" ]; then
  docker run --rm -v "$work:/work" -w /work/src/ontology "obolibrary/odkfull:v$VERSION" \
    bash -c "$update" >"$work.log" 2>&1 || { echo "the update failed in $work: see $work.log" >&2; exit 1; }
else
(cd "$work/src/ontology" && ODK_VERSION="v$VERSION" uv run --quiet \
    --with click --with jinja2 --with dacite --with pyyaml --with dataclasses-json \
    --with dataclasses-jsonschema --with defusedxml \
    python "$cache/odk/odk.py" update -T "$cache/template/" >/dev/null 2>&1) \
  || { echo "odk.py update failed in $work" >&2; exit 1; }
fi
cp -R "$repository/src" "$out/before/"
config=$(ls "$out"/before/src/ontology/*-odk.yaml)
{ [ -z "$standard" ] || echo "$standard"; echo "emulate_odk_version: $stated"; sed -e 's/^robot_report:/report:/' -e 's/include_robot_template/include_template/' "$config"; } > "$out/before/owlmake.yaml"
rm "$config"
# What is about ODK itself is not update_repo's: see src/odk/update.rs.
(cd "$work" && find src -type f \
    | grep -v -e 'README' -e 'Makefile$' -e '/run\.' -e 'run-command' -e '^src/metadata/' \
              -e 'tmp/.gitkeep' -e '-odk\.yaml$' -e '/example\.' -e '/validate_id_ranges\.sc$' \
    | while read -r f; do mkdir -p "$out/after/$(dirname "$f")"; cp "$f" "$out/after/$f"; done)
rm -rf "$work" "$work.log"
echo "wrote $out ($(find "$out/after" -type f | wc -l | tr -d ' ') files after)"
