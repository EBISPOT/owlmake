#!/usr/bin/env bash
# Record what `sssom:xref-extract --drop-duplicates` says of the cross-references several
# classes have, in tests/fixtures/sssom-duplicates: `<release>.log` holds the message of
# each line, with the plugin of ODK 1.6, 1.6.1 and 1.7. The classes a line names stand in
# the order of a hash of the whole record of a mapping, whose fields differ by release.
#
#   scripts/gen_sssom_duplicates_fixture.sh
#
# Needs Docker and the network, for the plugins.
set -euo pipefail
dir="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/sssom-duplicates"
plugins=$(mktemp -d)
trap 'rm -r "${plugins:?}"' EXIT
for of in odk-1.6:1.5.1 odk-1.6.1:1.10.0 odk-1.7:1.13.5; do
  release=${of%:*} version=${of#*:}
  mkdir "$plugins/$release"
  curl -sSfL -o "$plugins/$release/sssom.jar" \
    "https://github.com/gouttegd/sssom-java/releases/download/sssom-java-$version/sssom-robot-plugin-$version.jar"
  docker run --rm -v "$dir":/work -v "$plugins/$release":/plugins:ro -w /work \
    -e ROBOT_PLUGINS_DIRECTORY=/plugins obolibrary/odkfull:v1.7 \
    robot sssom:xref-extract -i xrefs.ofn --mapping-file /tmp/out.tsv --drop-duplicates -v \
    --prefix 'FMA: http://purl.org/sig/ont/fma/fma' |
    sed -n 's/^.* - \(Cross-reference ignored: .*\)$/\1/p' > "$dir/$release.log"
  echo "$release: $(wc -l < "$dir/$release.log") lines"
done
