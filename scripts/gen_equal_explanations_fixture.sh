#!/usr/bin/env bash
# Record which of several equally short explanations ROBOT's `explain` gives, and in what
# order `reason` names eleven unsatisfiable classes.
#
#   scripts/gen_equal_explanations_fixture.sh
#
# It writes robot/<case> in tests/fixtures/equal-explanations. Needs docker, for the
# ROBOT 1.9.11 of the ODK image, on Java 21: other versions of Java order a set of twelve
# another way. Which explanation ROBOT gives also depends on the clock, so each is made
# fifteen times and the most common one kept.
#
# tests/recipe.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/equal-explanations:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
ex=http://example.org
usual() {
    for run in $(seq 15); do
        robot explain -i "$1.ofn" --reasoner ELK --axiom "$2" --explanation "/tmp/$1-$run.md"
    done
    read -r times _ file < <(md5sum /tmp/"$1"-*.md | sort | uniq -c -w 32 | sort -rn)
    echo "$1: $times of 15"
    cp "$file" "robot/$1.md"
}
usual two "$ex/C0 SubClassOf $ex/C2"
usual routes "$ex/S SubClassOf $ex/T"
{ robot reason -i unsatisfiable.ofn --reasoner ELK -o /tmp/reasoned.ofn || true; } |
    sed -n 's/.*    unsatisfiable: //p' > robot/unsatisfiable.txt
chown -R "$(stat -c %u:%g .)" robot
IN_IMAGE
