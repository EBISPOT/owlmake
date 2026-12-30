#!/usr/bin/env bash
# Record what OWLTools' `--remove-subset`, `--remove-dangling` and `--bpvo` write.
#
#   scripts/gen_owltools_view_fixture.sh
#
# It writes one file for each line of tests/fixtures/owltools-view/cases.txt, in
# owltools/ beside it: the file the line begins with, which the rest of the line, an
# `owltools` command line, ends in the name of. The sources are the *.ofn there: edit.ofn
# imports leaf.ofn. Needs docker, for the OWLTools of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/owltools-view:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export JAVA_OPTS="-Xmx1G -XX:TieredStopAtLevel=1"
rm -rf owltools
mkdir owltools
while read -r name line; do
  eval "owltools $line owltools/$name" > /dev/null < /dev/null
done < cases.txt
chown -R "$(stat -c %u:%g .)" owltools
IN_IMAGE
