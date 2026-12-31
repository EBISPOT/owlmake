#!/bin/bash
# base.sh TAG: the tree om.TAG builds: the plan written by bin/om-TAG in the bare image, and the Makefile taken out
M=/home/user/go; t=$1; B=$M/base/om-$t; rm -rf "${B:?}"; cp -a --reflink=auto $M/base/co $B
docker run --rm -v $B:/work -v $M/bin/om-$t:/usr/local/bin/om:ro goom sh -c 'cd /work/src/ontology && om make --plan-only --regenerate' > $M/base/om-$t.log 2>&1; echo "plan exit $?"
wc -l < $B/owlmake.yaml; mkdir -p $M/base/taken; rm -f "${B:?}"/src/ontology/Makefile "${B:?}"/src/ontology/run.sh "${B:?}"/src/ontology/subsets/Makefile "${B:?}"/src/design_patterns/Makefile
# the plan file carries the one time of every other file
touch -d @$(cat $M/base/time) $B/owlmake.yaml
