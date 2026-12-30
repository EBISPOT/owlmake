#!/usr/bin/env bash
# Record what OWLTools writes for each command line of
# tests/fixtures/owltools-operations/commands.txt.
#
#   scripts/gen_owltools_operations_fixture.sh
#
# A line is the name of a file, a tab, and what follows `owltools` on a shell's line,
# where OUT is the file: NAME.EXT is recorded as NAME.owltools.EXT, over edit.ofn, which
# imports imported.ofn, and the files beside it. Needs docker, for the OWLTools of the
# ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/owltools-operations:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export JAVA_OPTS=-Xmx1G
owltools --version | sed -n 1p
log() { owltools "$@" 2>> /tmp/log; }
while IFS=$'\t' read -r name args; do
  file="${name%.*}.owltools.${name##*.}"
  : > /tmp/log
  eval "log ${args//OUT/$file}" >> /tmp/log < /dev/null || true
  [ -e "$file" ] || { echo "$name: no file"; tail -3 /tmp/log; }
  chmod a+rw "$file" || true
done < commands.txt
rm -rf ./*.d
rm -f assert-equivalent-classes-module.owl assert-unsatisfiable-module.owl
IN_IMAGE
