#!/bin/sh
# usage: ref.sh <tree> <image> <log> <make args...>
tree=$1; img=$2; log=$3; shift 3
docker run --rm --network none -e ROBOT_JAVA_ARGS=-Xmx6G -e JAVA_OPTS=-Xmx6G -v "$tree":/work -w /work "$img" /usr/bin/time -v make "$@" > "$log" 2>&1
echo "REF rc=$?" >> "$log"
