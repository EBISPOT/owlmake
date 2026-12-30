#!/usr/bin/env bash
# Record what ROBOT leaves of the individuals of a module extracted with `--individuals exclude`:
# in what is written, and to a later command of the same chain.
#
#   scripts/gen_module_individuals_fixture.sh
#
# It writes robot/ in tests/fixtures/module-individuals, over members.ofn, whose classes list
# their members. module.* is the module in each format, removed.* the one with a class and what
# is below it taken out by a `remove` of the same chain, and included.ofn the same of a module
# that includes its individuals. Every command is run twice to show that ROBOT answers alike.
# Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/cli.rs holds owlmake to it.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/module-individuals:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
rm -rf robot
mkdir -p robot
module() {
  local out=$1 method=$2 individuals=$3
  shift 3
  for to in "robot/$out" "/tmp/$out"; do
    robot extract -i members.ofn --method "$method" --term http://example.org/m#Final \
      --term http://example.org/m#Report --individuals "$individuals" "$@" -o "$to" > /dev/null
  done
  cmp "robot/$out" "/tmp/$out"
}
gone=(remove --term http://example.org/m#Status --select "self descendants")
for format in ofn owl ttl owx omn obo; do module "module.$format" BOT exclude; done
module star.ofn STAR exclude
for format in ofn owl ttl obo; do module "removed.$format" BOT exclude "${gone[@]}"; done
module included.ofn BOT include "${gone[@]}"
IN_IMAGE
