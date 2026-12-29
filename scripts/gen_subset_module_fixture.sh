#!/usr/bin/env bash
# Record the modules ROBOT makes with `extract --method subset`, and the sections it
# writes built-in entities with annotations in.
#
#   scripts/gen_subset_module_fixture.sh
#
# It writes robot/<case>.<format> in tests/fixtures/subset-module, over root.ofn, which
# imports library.ofn, which imports deep.ofn; individuals.ofn; unions.ofn; itself.ofn,
# where classes are linked to themselves; unread.ofn, whose axioms entail nothing by a part
# of them; only.ofn, where classes share an `only` restriction; nested.ofn, where a union is
# followed to what the ontology asks about; denied.ofn, where a "not" asks, and where classes
# contradict themselves; nothing.ofn, whose axioms name owl:Nothing; left-out.ofn, whose module leaves
# out what stands between its terms; everything.ofn, where every class is below one;
# reflexive.ofn, where every class is linked to itself; and built-in.ofn. Each
# .txt lists the terms of a module. Needs docker, for the ROBOT of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures/subset-module:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
for name in root individuals unions itself unread only nested denied nothing left-out everything reflexive; do
    robot extract -i $name.ofn --method subset --term-file $name.txt -o robot/$name.ofn
done
robot extract -i root.ofn --method subset --term-file property.txt -o robot/property.ofn
robot extract -i root.ofn --method subset --term-file property.txt --imports exclude \
    -o robot/property-excluded.ofn
robot extract -i root.ofn --method subset --term-file root.txt --annotate-with-source true \
    -o robot/sources.owl
for format in ttl owl; do
    robot convert -i built-in.ofn -o robot/built-in.$format
done
IN_IMAGE
