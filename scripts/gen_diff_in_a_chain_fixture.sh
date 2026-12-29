#!/usr/bin/env bash
# Record what ROBOT's `diff` calls the ontology that the command before it hands on: where
# it was loaded from, and what it is called where it has no IRI.
#
#   scripts/gen_diff_in_a_chain_fixture.sh
#
# It writes robot/<case> in tests/fixtures/diff-in-a-chain: a Markdown report for each
# command over edit.ofn, which imports part.ofn, and a plain one for each over an ontology
# with no IRI. Needs docker, for the ROBOT 1.9.11 of the ODK image.
#
# tests/recipe.rs holds owlmake to them, as commands and as a build's steps.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/diff-in-a-chain:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot
# markdown <case> <command…>, plain <case> <command…>
markdown() { local case=$1; shift; robot "$@" diff --right right.ofn --format markdown -o "robot/$case.md"; }
plain() { local case=$1; shift; robot "$@" diff --right right.ofn -o "robot/$case.txt"; }
markdown merge merge -i edit.ofn
markdown merge-two merge -i right.ofn -i edit.ofn
markdown annotate annotate -i edit.ofn --ontology-iri http://example.org/new.owl
markdown reason reason -i edit.ofn
markdown remove remove -i edit.ofn --term http://example.org/B
markdown extract extract -i edit.ofn --method BOT --term http://example.org/A
markdown extract-named extract -i edit.ofn --method BOT --term http://example.org/A --output-iri http://example.org/module.owl
markdown filter filter -i edit.ofn --term http://example.org/A
markdown filter-named filter -i edit.ofn --term http://example.org/A --ontology-iri http://example.org/kept.owl
markdown repair repair -i edit.ofn
markdown repair-named repair -i edit.ofn --output-iri http://example.org/repaired.owl
markdown repair-named-remove repair -i edit.ofn -O http://example.org/repaired.owl remove --term http://example.org/B
markdown climb extract -i edit.ofn --method MIREOT --lower-term http://example.org/A
markdown climb-named extract -i edit.ofn --method MIREOT --lower-term http://example.org/A -O http://example.org/module.owl
markdown descend extract -i edit.ofn --method MIREOT --branch-from-term http://example.org/A
markdown descend-named extract -i edit.ofn --method MIREOT --branch-from-term http://example.org/A -O module.owl
markdown update query -i edit.ofn --update update.ru
robot merge -i edit.ofn diff --right right.ofn --format html -o robot/merge.html
# A file is named by its path as it is given, a link by its own.
mkdir other
ln -s right.ofn link.ofn
cp right.ofn 'other/right[1].ofn'
robot merge -i edit.ofn diff --right ./other/../right.ofn --format markdown -o robot/dotted-right.md
robot merge -i edit.ofn diff --right link.ofn --format markdown -o robot/link-right.md
robot merge -i edit.ofn diff --right 'other/right[1].ofn' --format markdown -o robot/bracketed-right.md
rm -r other link.ofn
plain unnamed-ofn merge -i unnamed.ofn
plain unnamed-omn merge -i unnamed.omn
plain unnamed-two merge -i unnamed.ofn -i unnamed.omn
plain unnamed-filter filter -i unnamed.ofn --term http://example.org/A
plain unnamed-climb extract -i unnamed.ofn --method MIREOT --lower-term http://example.org/A
plain unnamed-climb-filter extract -i unnamed.ofn --method MIREOT --lower-term http://example.org/A filter --term http://example.org/A
plain descend extract -i edit.ofn --method MIREOT --branch-from-term http://example.org/A
plain unnamed-both extract -i unnamed.ofn --method MIREOT --lower-term http://example.org/A --branch-from-term http://example.org/B
plain unnamed-both-filter extract -i unnamed.ofn --method MIREOT --lower-term http://example.org/A --branch-from-term http://example.org/B filter --term http://example.org/A
plain unnamed-update query -i unnamed.ofn --update update.ru
plain unnamed-template template --template terms.tsv
plain unnamed-template-input template -i unnamed.ofn --template terms.tsv
robot merge -i edit.ofn diff --right unnamed.ofn -o robot/unnamed-right.txt
IN_IMAGE
