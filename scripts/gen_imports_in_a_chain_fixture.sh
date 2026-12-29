#!/usr/bin/env bash
# Record what ROBOT writes at the end of a chain whose commands change an ontology that
# imports others: what the imports state is still in them for the last command to find.
#
#   scripts/gen_imports_in_a_chain_fixture.sh
#
# It writes robot/<case> in tests/fixtures/imports-in-a-chain, over edit.ofn, which imports
# part.ofn, which imports below.ofn; and over labelled.ofn, whose four imports state
# each label they share in two ways. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/imports-in-a-chain:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
term="--term http://example.org"
# An axiom of an import that the ontology loses, or never had, is still the import's.
robot reason -i edit.ofn merge -o robot/reasoned.ofn
robot reason -i edit.ofn remove $term/B merge -o robot/reasoned-removed.ofn
robot reason -i edit.ofn rename --mapping http://example.org/B http://example.org/BB merge -o robot/reasoned-renamed.ofn
robot reason -i edit.ofn --reasoner emr remove $term/B merge -o robot/expressions-removed.ofn
robot remove -i edit.ofn $term/B merge -o robot/removed.ofn

# Of an axiom two imports state in two ways, a merge has the copy of the one whose IRI is
# first, whatever command read them.
robot merge -i labelled.ofn -o robot/labels.owl
robot materialize -i labelled.ofn --create-new-ontology true merge -o robot/labels-materialized.owl
robot reason -i labelled.ofn merge -o robot/labels-reasoned.owl

# An ontology keeps the imports a command before a merge has read.
robot annotate -i edit.ofn --annotation rdfs:comment x merge -i other.ofn --collapse-import-closure false \
    -o robot/kept.json
robot annotate -i edit.ofn --annotation rdfs:comment x merge -i other.ofn --collapse-import-closure false \
    -o robot/kept.ofn

# The ontology of the inferences imports nothing, and states what a command asserts in it
# though an import states the same. A reasoner still reads the closure it was made over,
# and infers of what the ontology itself names.
new="reason -i edit.ofn --reasoner hermit --create-new-ontology true"
robot $new remove $term/C -o robot/new-bridged.ofn
robot $new remove $term/D reason -o robot/new-class.ofn
robot $new remove $term/B $term/C $term/C2 reason --axiom-generators EquivalentClass -o robot/new-equivalents.ofn
robot $new --axiom-generators ClassAssertion remove $term/j reason --reasoner structural --axiom-generators ClassAssertion -o robot/new-individual.ofn
robot $new --axiom-generators ClassAssertion reason --reasoner hermit --axiom-generators PropertyAssertion -o robot/new-property.ofn
robot $new remove $term/C reason --exclude-duplicate-axioms true --axiom-generators EquivalentClass -o robot/new-duplicates.ofn
robot $new remove $term/C reason --reasoner structural -o robot/new-structural-equivalent.ofn
robot $new remove $term/K reason --reasoner structural -o robot/new-structural.ofn
# These two read what the ontology states alone.
robot $new remove $term/C reason --reasoner emr -o robot/new-expressions.ofn
robot $new remove $term/C materialize -o robot/new-materialized.ofn
IN_IMAGE
