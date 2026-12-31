#!/usr/bin/env bash
# Record the automata HermiT makes of the role boxes in tests/fixtures/role-automata/boxes.txt,
# one to a line, in automata.txt beside it: for each box how many automata there are, and a
# line for each with its role, how many states it has, which is the first and which the last,
# and its steps. `refused` stands for a box HermiT refuses, and `endless` for one it runs out
# of memory or stack with.
#
#   scripts/gen_role_automata.sh
#
# Needs docker, for the HermiT of the ROBOT 1.9.10 of the ODK image.
#
# src/reason/chains/automata.rs holds owlmake to them, and says how a box is written.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.6.1}"
fixture="$here/tests/fixtures/role-automata"

docker run --rm -i -v "$fixture:/files:ro" -v "$here/scripts:/scripts:ro" "$image" bash -s <<'IN_IMAGE' > "$fixture/automata.txt"
set -euo pipefail
javac -nowarn -cp /tools/robot.jar -d /tmp /scripts/gen_role_automata.java 2> /dev/null
java -Xmx700M -XX:+UseSerialGC -cp /tmp:/tools/robot.jar org.semanticweb.HermiT.structural.GenRoleAutomata \
  < /files/boxes.txt 2> /dev/null
IN_IMAGE
