#!/bin/bash
# Record the order `java.util.HashMap` gives its keys back in, for keys that crowd into
# few slots, in tests/fixtures/hash-table/orders.tsv: a name, the hashes in the order they
# were put in, and their places in the order they come out. src/hash_table.rs is held to it.
#
#   scripts/gen_hash_table.sh
#
# Needs Java 21.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/tests/fixtures/hash-table"
env -u JAVA_TOOL_OPTIONS java "$root/scripts/gen_hash_table.java" > "$root/tests/fixtures/hash-table/orders.tsv"
