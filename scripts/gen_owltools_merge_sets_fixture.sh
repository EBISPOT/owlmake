#!/usr/bin/env bash
# Record what OWLTools' `--merge-equivalence-sets` makes of an ontology whose import
# annotates a class of a set, where priorities say whose annotations a merged class has.
#
#   scripts/gen_owltools_merge_sets_fixture.sh
#
# It writes imports-*.owltools.owl in tests/fixtures/owltools-merge-sets, over edit.ofn,
# which imports leaf.ofn. Needs docker, for the OWLTools of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/owltools-merge-sets:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export JAVA_OPTS=-Xmx1G
merge="owltools --use-catalog edit.ofn --reasoner elk --merge-equivalence-sets -s AA 10"
$merge -o file:///files/imports-all.owltools.owl
$merge -l BB 3 -o file:///files/imports-labels.owltools.owl
$merge -l BB 3 -d BB 3 -c BB 3 -o file:///files/imports-each.owltools.owl
IN_IMAGE
