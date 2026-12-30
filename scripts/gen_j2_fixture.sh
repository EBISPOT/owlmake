#!/usr/bin/env bash
# Record the text `j2` of the ODK makes of tests/fixtures/j2/metrics.md.jinja2 and
# metrics.yml, as metrics.odk-1.6.md and metrics.odk-1.7.md beside them:
#
#   scripts/gen_j2_fixture.sh
#
# tests/cli.rs holds `om j2` to it. Needs docker.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
for release in 1.6 1.7; do
  docker run --rm -v "$here/tests/fixtures/j2:/files:ro" -w /files "obolibrary/odkfull:v$release" \
    j2 metrics.md.jinja2 metrics.yml > "$here/tests/fixtures/j2/metrics.odk-$release.md" 2> /dev/null
  wc -c "$here/tests/fixtures/j2/metrics.odk-$release.md"
done
