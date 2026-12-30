#!/usr/bin/env bash
# Record what `owltools --reasoner elk --run-reasoner` prints for each ontology of
# tests/fixtures/owltools-inferences, with the OWLTools of the ODK image. The lines of its
# log, which stand between the others with the time of the run, are left out. Each ontology
# is run three times: one whose lines come in another order each time is no fixture.
set -euo pipefail
cd "$(dirname "$0")/../tests/fixtures/owltools-inferences"
docker run --rm -i -v "$PWD:/work" -w /work "obolibrary/odkfull:${ODK_FIXTURE_VERSION:-v1.7}" bash -euo pipefail <<'IN_IMAGE'
mkdir -p owltools
for input in *.ofn; do
  for run in 1 2 3; do
    owltools "$input" --reasoner elk --run-reasoner 2> /dev/null | grep -v ' WARN  (' > "/tmp/$run.txt"
    cmp /tmp/1.txt "/tmp/$run.txt"
  done
  cp /tmp/1.txt "owltools/${input%.ofn}.txt"
done
chown -R "$(stat -c %u:%g .)" owltools
IN_IMAGE
