#!/usr/bin/env bash
# Record how ROBOT and OWLTools write properties whose IRIs end in no name an XML element
# can have, or in one that is not all that follows the last slash, and which documents ROBOT
# refuses to write as RDF/XML for the want of a name.
#
#   scripts/gen_element_names_fixture.sh
#
# It writes robot/ and owltools/ in tests/fixtures/element-names, over the documents there:
# <document>.<format> for each that is written, robot/mirrored.owl for what `mirror` makes of
# default-namespace.owl, and robot/refused.txt, the message for each of refused/. Needs
# docker, for the ROBOT 1.9.11 and the OWLTools of the ODK image.
#
# tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odkfull:v1.7}"

docker run --rm -i -v "$here/tests/fixtures/element-names:/files" -w /files "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G LC_ALL=C.UTF-8
mkdir -p robot owltools
for document in names ampersand attributes; do
  robot convert -i "$document.ofn" -o "robot/$document.owl"
  owltools "$document.ofn" -o "owltools/$document.owl" > /dev/null
done
for document in names ampersand attributes reserved-prefixes; do
  robot convert -i "$document.ofn" -o "robot/$document.ttl"
  owltools "$document.ofn" -o -f ttl "owltools/$document.ttl" > /dev/null
done
robot mirror -i default-namespace.owl -d /tmp/mirror -o /tmp/mirror.xml
cp /tmp/mirror/example.org/o robot/mirrored.owl
: > robot/refused.txt
for document in refused/*; do
  if message="$(robot convert -i "$document" -o /tmp/refused.owl)"; then
    echo "$document is not refused" >&2
    exit 1
  fi
  printf '%s\t%s\n' "$(basename "$document")" "$(head -n 1 <<< "$message")" >> robot/refused.txt
  # Every other syntax states it.
  robot convert -i "$document" -o "robot/$(basename "${document%.*}").ttl"
done
chown -R "$(stat -c %u:%g .)" robot owltools
IN_IMAGE
