#!/bin/bash
# Record what `odk-helper apply-patches` makes of the patches under
# tests/fixtures/odk-helper/apply-patches, in the two formats it writes the
# ontology back in: expect.ofn and expect.obo (tests/cli.rs,
# `odk_helper_applies_the_patches_of_a_folder`).
# Needs Docker; the fixture is committed, so the test does not.
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/odk-helper/apply-patches
docker run --rm -v "$here:/fixture" obolibrary/odkfull:v1.7 bash -ec '
  for format in ofn obo; do
    work=$(mktemp -d); cp -r /fixture/patches "$work"; cd "$work"
    robot convert --input /fixture/edit.owl --format "$format" --output "edit.$format"
    odk-helper apply-patches --format "$format" "edit.$format" patches
    test "$(ls patches | tr "\n" " ")" = "c-fails.tsv e-fails.kgcl e-fails.kgcl.rej "
    cp patches/e-fails.kgcl.rej /fixture/expect.rej
    cp "edit.$format" "/fixture/expect.$format"
  done'
