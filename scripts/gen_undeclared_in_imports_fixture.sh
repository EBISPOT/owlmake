#!/usr/bin/env bash
# Record what ROBOT writes of an ontology whose imports name entities that no ontology
# declares: some on their terms, and some only in the annotations of the import itself. It
# records too what becomes of the imports after a command that makes a new ontology.
#
#   scripts/gen_undeclared_in_imports_fixture.sh
#
# It writes robot/<case> in tests/fixtures/undeclared-in-imports, over edit.ofn, which
# imports part.ofn, which imports below.ofn, over both.ofn, which states some of what
# part.ofn does, and over named.ofn, which imports names.ofn. Needs docker, for the ROBOT
# 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/undeclared-in-imports:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
for format in owl ttl ofn; do
    robot convert -i edit.ofn -o "robot/kept.$format"
done
robot reason -i edit.ofn -o robot/reasoned.owl
robot query -i edit.ofn --update insert.ru -o robot/updated.owl
robot reason -i edit.ofn merge -o robot/reasoned-merged.owl
robot reduce -i edit.ofn merge -o robot/reduced-merged.ttl
robot materialize -i edit.ofn merge --annotate-defined-by true -o robot/materialized-merged.owl
robot query -i edit.ofn --update insert.ru merge -i other.ofn -o robot/updated-merged.owl
robot materialize -i edit.ofn merge -i other.ofn --collapse-import-closure false merge -o robot/kept-then-merged.owl

# A filter makes an ontology that has read none of the imports.
for format in owl ttl ofn; do
    robot filter -i edit.ofn --term http://example.org/A --trim false -o "robot/filtered.$format"
    robot filter -i edit.ofn --term http://example.org/A --select imports --select self --trim false -o "robot/filtered-imports.$format"
done
robot reason -i edit.ofn filter --term http://example.org/A --trim false -o robot/reasoned-filtered.owl

# The ontology of the inferences imports nothing and still has the closure, for a merge
# or a module to find.
new="reason -i edit.ofn --create-new-ontology true"
robot $new merge -o robot/new-merged.owl
robot $new reduce annotate --annotation http://example.org/own new merge -i other.ofn -o robot/new-annotated-merged.ofn
robot $new remove --select imports merge -o robot/new-removed-merged.ofn
robot $new extract --method BOT --term http://example.org/A -o robot/new-module.ofn
robot reason -i edit.ofn --create-new-ontology-with-annotations true relax \
    merge -i other.ofn --collapse-import-closure false merge -o robot/new-kept-merged.ofn
# What an import states is still in it where the ontology stated the same.
robot reason -i both.ofn --create-new-ontology true merge -o robot/new-of-both.ofn
robot reason -i both.ofn --create-new-ontology-with-annotations true -o robot/new-of-both-annotated.ofn
robot reason -i both.ofn --create-new-ontology true --exclude-duplicate-axioms true -o robot/new-without-duplicates.ofn
# The closure gives a type to what it declares, and to no entity it only names. A merge
# attributes nothing to its ontologies.
for named in "new --create-new-ontology" "annotated --create-new-ontology-with-annotations"; do
    read -r name option <<< "$named"
    new_named="reason -i named.ofn $option true"
    for format in owl ttl ofn; do
        robot $new_named -o "robot/$name-names.$format"
        robot $new_named remove --select imports -o "robot/$name-names-removed.$format"
    done
    robot $new_named merge --annotate-defined-by true -o "robot/$name-names-defined.ofn"
    robot $new_named merge -i other.ofn --annotate-derived-from true --annotate-defined-by true -o "robot/$name-names-attributed.ofn"
    robot $new_named merge --annotate-derived-from true --annotate-defined-by true --collapse-import-closure false \
        merge -o "robot/$name-names-kept.ofn"
done
# These end that closure.
robot $new reason merge -o robot/new-reasoned.ofn
robot $new materialize merge -o robot/new-materialized.ofn
robot $new repair merge -o robot/new-repaired.ofn
robot $new query --update insert.ru merge -o robot/new-updated.ofn
robot $new annotate --ontology-iri http://example.org/new.owl merge -o robot/new-named.ofn
robot $new filter --term http://example.org/A --trim false merge -o robot/new-filtered.ofn
IN_IMAGE
