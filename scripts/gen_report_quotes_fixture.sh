#!/usr/bin/env bash
# Record what ROBOT's report writes of quotes, line breaks and backslashes in
# tests/fixtures/report-quotes/quotes.ofn.
#
#   scripts/gen_report_quotes_fixture.sh
#
# It writes labels.tsv (the report under `--labels true`), curies.csv and
# curies.html (without), and printed.txt, what the command prints given no output
# file. Needs docker, for the ROBOT of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/report-quotes:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
report() { robot report -i quotes.ofn --profile profile.txt --fail-on none "$@"; }
report --labels true -o labels.tsv > /dev/null
report -o curies.csv > /dev/null
report -o curies.html > /dev/null
report > printed.txt
IN_IMAGE
