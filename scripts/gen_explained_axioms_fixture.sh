#!/usr/bin/env bash
# Record how ROBOT explains axioms other than that one named class is below another:
# equivalences, disjointness, and class expressions on either side.
#
#   scripts/gen_explained_axioms_fixture.sh
#
# It writes robot/<case>.<reasoner>.md in tests/fixtures/explained-axioms, for each line
# of axioms.tsv: a case, its axiom, and the reasoners. Needs docker, for the ROBOT 1.9.11
# of the ODK image. Every axiom has one explanation, so ROBOT gives it in every run.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/explained-axioms:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
mkdir -p robot
while IFS=$'\t' read -r name axiom reasoners; do
  for reasoner in $reasoners; do
    robot explain -i terms.ofn --reasoner "$reasoner" --axiom "$axiom" --explanation "robot/$name.$reasoner.md" < /dev/null
  done
done < axioms.tsv
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
