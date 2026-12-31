#!/usr/bin/env bash
# Record the order in which ROBOT and OWLTools write what a document holds, and where in the
# document: the values of a data range, the pairs of an equivalence, the declarations an
# ontology that imports others needs, annotations of annotations, anonymous individuals, the
# atoms of a rule, equivalences and samenesses that state a pair in common.
#
#   scripts/gen_written_order_fixture.sh
#
# It writes robot/<document>.<format> and owltools/<document>.<format> in
# tests/fixtures/written-order, over the documents there. Each is converted twice, since an
# order that differs from one run to the next has no place here. Needs docker, for the
# ROBOT 1.9.11 and the OWLTools of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/written-order:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
mkdir -p robot owltools
# robot DOCUMENT FORMAT…
by_robot() {
  local input="$1"
  shift
  for format in "$@"; do
    out="robot/${input%.*}.$format"
    robot convert -i "$input" -o "$out"
    robot convert -i "$input" -o "/tmp/again.$format"
    cmp "$out" "/tmp/again.$format"
  done
}
by_owltools() {
  local input="$1"
  shift
  for format in "$@"; do
    out="owltools/${input%.*}.$format"
    options=(-o -f "$format")
    [ "$format" = owl ] && options=(-o)
    owltools "$input" "${options[@]}" "$out" > /dev/null
    owltools "$input" "${options[@]}" "/tmp/again.$format" > /dev/null
    cmp "$out" "/tmp/again.$format"
  done
}
by_robot literals.ttl ofn owl omn
by_robot prefixes-alone.ofn ofn
by_robot annotated-chains.ofn owl ttl
by_robot general-classes.ofn omn
by_robot importing-kinds.ofn owl ttl
by_robot diamond-root.ofn owx ofn
by_robot rule-atoms.ofn owl ttl
by_robot shared-pairs.ofn owl ttl
by_robot shared-samenesses.ofn owl ttl
by_robot nodes-of-either-side.ttl owl ttl
by_robot nodes-of-one-text.ttl owl ttl
by_robot axioms-stated-twice.owl owl ttl ofn
by_robot plain-and-annotated.owl owl ttl ofn
by_robot nodes-inside-and-outside.owl owl ttl
by_robot annotations-of-the-ontology.ofn owl ttl
# Axioms that differ only in the annotations of their annotations. With up to three axioms
# of a kind ROBOT writes them as the document states them; with more, in an order that
# changes from run to run. In RDF/XML, Turtle and Manchester syntax it writes the first alone.
for twins in twins-named twins-anonymous twins-general; do
  by_robot $twins.ofn ofn owx owl ttl omn
done
robot rename -i twins-named.ofn --mapping http://example.org/t#A1 http://example.org/t#Z1 -o robot/twins-named.renamed.ofn
by_robot annotated-declarations.ofn omn
by_robot annotations-of-one-text.ofn ofn owx owl ttl
by_robot annotations-as-stated.ofn ofn owx owl ttl
by_robot annotated-facts.ofn ofn owx owl ttl omn
by_robot annotations-in-two-orders.ofn ofn owx owl ttl
by_robot annotated-frames.omn ofn omn
# What a command makes of a document, and of one in another syntax, twice.
made() {
  local out="$1"
  shift
  robot "$@" -o "robot/$out"
  robot "$@" -o /tmp/again.ofn
  cmp "robot/$out" /tmp/again.ofn
}
made annotations-as-stated.read-owx.ofn convert -i robot/annotations-as-stated.owx
made annotated-facts.read-omn.ofn convert -i robot/annotated-facts.omn
made annotated-frames.read-omn.ofn convert -i robot/annotated-frames.omn
made annotations-as-stated.renamed.ofn rename -i annotations-as-stated.ofn \
  --mapping http://example.org/t#A http://example.org/t#Z --mapping http://example.org/t#s http://example.org/t#a
made annotations-in-two-orders.read-owx.ofn convert -i robot/annotations-in-two-orders.owx
made annotations-in-two-orders.renamed.ofn rename -i annotations-in-two-orders.ofn \
  --mapping http://example.org/t#A http://example.org/t#Z --mapping http://example.org/t#s http://example.org/t#a
made frames-in-two-orders.ofn convert -i frames-in-two-orders.omn
for twins in superclasses assertions equivalences annotations; do
  made merged-$twins.ofn merge -i merged-$twins-first.ofn -i merged-$twins-second.ofn
done
by_owltools prefixes-alone.ofn ofn
by_owltools annotated-chains.ofn owl ttl
by_owltools annotated-annotations.ofn owl ttl
by_owltools anonymous-individuals.ofn owl ttl
by_owltools general-classes.ofn omn
by_owltools rule-atoms.ofn owl ttl
by_owltools shared-pairs.ofn owl ttl
chown -R "$(stat -c %u:%g .)" robot owltools
IN_IMAGE
