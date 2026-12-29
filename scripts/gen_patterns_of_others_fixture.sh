#!/usr/bin/env bash
# Record what GNU Make and the tools of the ODK 1.7 image do with the DOSDP patterns of
# tests/fixtures/odk-1.7/patterns-of-others, whose templates are kept by others:
#
#   goals     for each goal, the flags of the run and every file `make -n` would make again,
#             in a tree where nothing was built yet
#   first/    the definitions, the prototype and the term file, built in a clean tree
#   again/    the same after a template came by download (`tmp/dosdp/location.yaml`, which
#             the build copies to its place) and the day went on to 2026-01-03
#   spare/    the same after the template that has no table was edited, a day later still
#
#   scripts/gen_patterns_of_others_fixture.sh
#
# Needs Docker. The Makefile is `scripts/gen_odk_fixture.sh`'s, from the fixture's config.yaml
# and own.Makefile.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
fixture="$here/tests/fixtures/odk-1.7/patterns-of-others"
docker run --rm -i --network none -v "$fixture:/fixture" obolibrary/odkfull:v1.7 bash -s <<'INSIDE'
set -euo pipefail
mkdir -p /repo && cp -r /fixture/tree/. /repo/ && cd /repo/src/ontology
cp /fixture/Makefile Makefile
cp /fixture/own.Makefile pmap.Makefile
cp /fixture/config.yaml pmap-odk.yaml
mkdir -p tmp
: > /fixture/goals
goal() {
  echo "$* : $(make -n --debug=b "$@" 2>/dev/null | sed -n "s/.*Must remake target '\([^']*\)'.*/\1/p" | grep -v 'plugins\|^tmp$' | tr '\n' ' ')" |
    sed 's/ $//' >> /fixture/goals
}
goal IMP=false MIR=false ../mappings/hand.sssom.tsv
goal IMP=false MIR=false pmap.owl
goal IMP=false MIR=false pmap.obo
goal IMP=false MIR=false pmap-base.owl
goal IMP=false MIR=false ../patterns/pattern.owl
goal IMP=false MIR=true ../patterns/pattern.owl
goal IMP=false MIR=true ../patterns/data/default/part.txt
goal IMP=false MIR=true ../patterns/definitions.owl
build() {
  make IMP=false MIR=true VERSION=$2 TODAY=$2 ../patterns/definitions.owl ../patterns/pattern.owl \
    ../patterns/data/default/location.txt
  mkdir -p "/fixture/$1"
  cp ../patterns/definitions.owl ../patterns/pattern.owl ../patterns/data/default/location.txt "/fixture/$1/"
  sleep 1
}
build first 2026-01-02
mkdir -p tmp/dosdp
sed 's/A thing in a place/A thing in a place, as others say it/; s/PMAP:0000001/PMAP:0000004/' \
  ../patterns/dosdp-patterns/location.yaml > tmp/dosdp/location.yaml
build again 2026-01-03
rm tmp/dosdp/location.yaml
sed -i 's/with no table/with no table yet/' ../patterns/dosdp-patterns/spare.yaml
build spare 2026-01-04
INSIDE
docker run --rm -v "$fixture:/fixture" obolibrary/odkfull:v1.7 chown -R "$(id -u):$(id -g)" /fixture
