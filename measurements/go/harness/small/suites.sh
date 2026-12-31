#!/bin/bash
# suites.sh NAME... : run the built test binaries, each to tests/NAME.log
S=/tmp/claude-0/s/884828799779/scratchpad; cd /home/user/owlmake
for n in "$@"; do b=$(grep "/$n-" $S/tests/bins); s=$(date +%s); CARGO_MANIFEST_DIR=$PWD $b > $S/tests/$n.log 2>&1; echo "$n exit $? $(( $(date +%s) - s )) s $(grep '^test result' $S/tests/$n.log)" >> $S/tests/summary; done
