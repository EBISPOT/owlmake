#!/bin/bash
# Generate an oracle fixture for the built-in rules (tests/builtin_rules.rs):
# the Makefile that ODK itself generates for a configuration.
#
#   scripts/gen_odk_fixture.sh <name> <config.yaml> [<own-rules.Makefile>]
#
# writes tests/fixtures/odk-<version>/<name>/{config.yaml,Makefile[,own.Makefile]}.
# The release is 1.6.1, the one the `odk-1.6` standard build follows;
# ODK_FIXTURE_VERSION names another (as its tag is spelled, without the `v`):
# 1.6, which that build covers as well, 1.7, which the `odk-1.7` one follows, or
# one the built-in rules do not underlie (1.5.4) and whose build is therefore all
# its own.
# Needs `uv` and network access the first time (it fetches ODK's generator and
# template at the pinned tag), or Docker from 1.7 on, whose generator is a
# package of its image; the fixtures it writes are committed, so the test itself
# needs none of them.
set -euo pipefail
VERSION=${ODK_FIXTURE_VERSION:-1.6.1}
name=$1; config=$2; own=${3:-}
root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/tests/fixtures/odk-$VERSION/$name"
case $VERSION in
1.[0-6]|1.[0-6].*) ;;
*)
  mkdir -p "$out"
  cp "$config" "$out/config.yaml"
  [ -n "$own" ] && cp "$own" "$out/own.Makefile"
  docker run --rm -v "$out:/fixture:ro" "obolibrary/odkfull:v$VERSION" \
    odk generate-file -C /fixture/config.yaml > "$out/Makefile"
  grep -q "^# ODK Version: v$VERSION" "$out/Makefile" || {
    echo "ODK generated nothing for $config" >&2; rm -rf "$out"; exit 1; }
  echo "wrote $out ($(wc -l < "$out/Makefile") lines)"
  exit ;;
esac
cache="${TMPDIR:-/tmp}/owlmake-odk-$VERSION"
base="https://raw.githubusercontent.com/INCATools/ontology-development-kit/v$VERSION"
mkdir -p "$cache/template/src/ontology"
[ -s "$cache/odk.py" ] || curl -sfL "$base/odk/odk.py" -o "$cache/odk.py"
[ -s "$cache/template/src/ontology/Makefile.jinja2" ] || \
  curl -sfL "$base/template/src/ontology/Makefile.jinja2" -o "$cache/template/src/ontology/Makefile.jinja2"
mkdir -p "$out"
cp "$config" "$out/config.yaml"
[ -n "$own" ] && cp "$own" "$out/own.Makefile"
(cd "$cache" && ODK_VERSION="v$VERSION" uv run --quiet \
    --with click --with jinja2 --with dacite --with pyyaml --with dataclasses-json \
    --with dataclasses-jsonschema --with defusedxml \
    python odk.py create-makefile -C "$out/config.yaml" -T template \
    -i template/src/ontology/Makefile.jinja2) > "$out/Makefile"
# The generator reports a configuration it cannot handle on stderr and still
# exits 0, leaving an empty file: that is not a fixture.
grep -q "^ODK_VERSION_MAKEFILE" "$out/Makefile" || {
  echo "ODK generated nothing for $config (rerun its generator by hand to see why)" >&2
  rm -rf "$out"; exit 1; }
echo "wrote $out ($(wc -l < "$out/Makefile") lines)"
