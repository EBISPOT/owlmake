#!/usr/bin/env bash
# Record what `om odk-mapping` is held to, in tests/fixtures/odk-mapping/odk-1.7:
#
#   programs.txt       the programs the ODK's image has of its own, of Python packages and
#                      of the machine that a repository's instructions name
#   robot.txt          the commands of ROBOT, those of the image's plugins among them
#   commands/PROGRAM   the commands of a program that has several
#   answers/NAME/      what line NAME of lines.txt does in the image, in a copy of
#                      src/ontology: what it prints (`stdout`), whether it fails (`failed`),
#                      and the files it makes
#
#   scripts/gen_odk_mapping_fixture.sh [NAME…]
#
# With names, only the answers of those lines are made anew.
#
# A line that starts a container is run without that: this is the container. Of a database
# only its name is kept. `obo-grep.pl`, which the image has not, is MONDO's copy. Needs
# docker, and the web in the container (`kgx` reads it as it starts); ODK_DOCKER_OPTIONS is
# given to docker, as run.sh gives it.
# tests/odk_mapping.rs holds owlmake to them.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/odk-mapping"
if [ $# -eq 0 ]; then rm -rf "$here/odk-1.7"; fi
for name in "$@"; do rm -rf "$here/odk-1.7/answers/$name"; done
mkdir -p "$here/odk-1.7/commands"
docker run ${ODK_DOCKER_OPTIONS:-} --rm -i -v "$here:/files" "obolibrary/odkfull:v1.7" bash -s "$@" <<'IN_IMAGE'
set -euo pipefail
export ROBOT_PLUGINS_DIRECTORY=/odk/resources/robot/plugins
export JAVA_OPTS="-Xmx1G -XX:+UseSerialGC -XX:TieredStopAtLevel=1"
into=/files/odk-1.7

record_names() {
{ ls /odk/bin; ls /usr/local/bin; ls /usr/bin; } | sort -u > /tmp/there
grep -v -x -F -f <(ls /usr/bin) /tmp/there | grep -v -E '^__|^gen-|^jupyter' > "$into/programs.txt"
for name in fastobo-validator rdftab jq gh python3 make sed grep egrep fgrep comm gzip gunzip zcat sha256sum curl wget; do
  [ -x "/usr/bin/$name" ] && echo "$name"
done >> "$into/programs.txt"
sort -u -o "$into/programs.txt" "$into/programs.txt"

robot help | sed -n '/^commands:/,$p' | awk 'NR > 1 && $1 != "help" { print $1 }' > "$into/robot.txt"
listed() { sed -n '/^Commands:/,$p' | grep -E '^  [a-z]' | awk '$1 != "help" { print $1 }'; }
sssom --help | listed > "$into/commands/sssom"
odk-helper --help | listed > "$into/commands/odk-helper"
semsql --help | listed > "$into/commands/semsql"
babelon --help | listed > "$into/commands/babelon"
runoak --help | listed > "$into/commands/runoak"
dicer-cli --help | listed > "$into/commands/dicer-cli"
dosdp-tools --help | sed -n 's/^Available commands: //p' | tr -d ' ' | tr , '\n' > "$into/commands/dosdp-tools"
dosdp --help | sed -n '/^positional/,$ s/^  {\(.*\)} .*$/\1/p' | tr , '\n' > "$into/commands/dosdp"
}
if [ $# -eq 0 ]; then record_names; fi

curl -sSf ${SSL_CERT_FILE:+--cacert "$SSL_CERT_FILE"} -o /usr/local/bin/obo-grep.pl \
  https://raw.githubusercontent.com/monarch-initiative/mondo/master/src/scripts/obo-grep.pl
chmod +x /usr/local/bin/obo-grep.pl

answer() {
  local name="$1" line="$2" dir="/tmp/made/$1" out="$into/answers/$1" status=0
  mkdir -p "$dir" "$out"
  cp -r /files/src/ontology/. "$dir"
  (cd "$dir" && eval "$line") > "$out/stdout" 2> "/tmp/made/$name.err" || status=$?
  [ "$status" = 0 ] || { touch "$out/failed"; echo "$name fails:"; tail -n 3 "/tmp/made/$name.err"; } >&2
  (cd "$dir" && find . -type f | sed 's/^\.\///' | sort) | while read -r file; do
    cmp -s "$dir/$file" "/files/src/ontology/$file" || { mkdir -p "$(dirname "$out/$file")"; cp "$dir/$file" "$out/$file"; }
  done
  [ -s "$out/stdout" ] || rm "$out/stdout"
  find "$out" -name '*.db' -exec truncate -s 0 {} +
}
while IFS=$'\t' read -r name line; do
  if [ $# -gt 0 ] && [[ " $* " != *" $name "* ]]; then continue; fi
  line="${line#sh run.sh }"
  line="${line#docker run *obolibrary/odkfull }"
  answer "$name" "$line" < /dev/null &
  while [ "$(jobs -r | wc -l)" -ge 4 ]; do wait -n || true; done
done < /files/lines.txt
wait
chown -R "$(stat -c %u:%g /files/lines.txt)" "$into"
IN_IMAGE
