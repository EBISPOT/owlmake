#!/usr/bin/env bash
# Record what ROBOT's report calls the subjects, properties and values that the
# rules of tests/fixtures/report-names find in names.ofn and what it imports.
#
#   scripts/gen_report_names_fixture.sh
#
# For the profile `entities.txt` it writes entities.LABELS.FORMAT, LABELS being
# `labels` or `curies` and FORMAT each of tsv, html, yaml and json. For
# `anything.txt`, whose subjects do not all name an entity, it writes the two
# tables alone, as ROBOT fails to write the others. printed.txt is what the command
# prints of an HTML report, less what it says of the rules' variables.
# Needs docker, for the ROBOT of the ODK image. tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/report-names:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
report() { robot --catalog catalog-v001.xml report -i names.ofn --fail-on none "$@"; }
for format in tsv html yaml json; do
  report --profile entities.txt --labels true -o "entities.labels.$format" > /dev/null
  report --profile entities.txt -o "entities.curies.$format" > /dev/null
done
for format in tsv html; do
  report --profile anything.txt --labels true -o "anything.labels.$format" > /dev/null
  report --profile anything.txt -o "anything.curies.$format" > /dev/null
done
report --profile entities.txt --print 7 -o printed.html | grep -v "^WARN: '" > printed.txt
rm printed.html
IN_IMAGE
