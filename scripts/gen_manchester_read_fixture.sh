#!/usr/bin/env bash
# Record what ROBOT reads in the Manchester syntax of tests/fixtures/manchester-read:
#
#   facets.out.ofn   facets.omn, whose classes each bound a datatype or list literals
#   cells.out.ofn    the template cells.csv, whose cells do the same, over properties.ofn,
#                    and name datatypes by their IRIs. That of refused-cell.csv is
#                    refused, or nothing is recorded.
#   bare-classes.out.ofn
#                    bare-classes.omn, which uses `Thing` and `Nothing` on their own
#   other-sides.out.ofn
#                    other-sides.omn, whose frames list the individuals of a class, its
#                    subclasses and the subproperties of a property, and say `p some Self`
#   of-owltools.out.ofn
#                    owltools-profile/manchester.owltools.omn, which OWLTools wrote
#   names/read.txt   for each names/NAME.omn, a document that uses a name, `NAME read`
#                    or `NAME refused`. ROBOT tries every syntax it knows in turn, and
#                    a document it refuses as Manchester syntax may still give it an
#                    ontology of another, with annotations for the lines.
#
#   scripts/gen_manchester_read_fixture.sh
#
# Needs docker, for the ROBOT of the ODK image. tests/cli.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
image="${ODK_IMAGE:-obolibrary/odklite:v1.6.1}"

docker run --rm -i -v "$here/tests/fixtures:/fixtures" -w /fixtures/manchester-read "$image" bash -s <<'IN_IMAGE'
set -euo pipefail
export ROBOT_JAVA_ARGS=-Xmx1G
robot convert -i facets.omn -f ofn -o facets.out.ofn
robot --prefix "e: http://e.org/" template -i properties.ofn -t cells.csv -o cells.out.ofn
if robot --prefix "e: http://e.org/" template -i properties.ofn -t refused-cell.csv -o /tmp/cell.ofn > /dev/null 2>&1; then
  echo "refused-cell.csv is read" >&2
  exit 1
fi
robot convert -i bare-classes.omn -f ofn -o bare-classes.out.ofn
robot convert -i other-sides.omn -f ofn -o other-sides.out.ofn
robot convert -i expressions.omn -f ofn -o expressions.out.ofn
robot convert -i ../owltools-profile/manchester.owltools.omn -f ofn -o of-owltools.out.ofn
cd names
for file in *.omn; do
  name="${file%.omn}"
  if robot convert -i "$file" -f ofn -o /tmp/read.ofn > /dev/null 2>&1 && grep -q "Ontology(<http://e.org/o>" /tmp/read.ofn; then
    echo "$name read"
  else
    echo "$name refused"
  fi
done > read.txt
IN_IMAGE
