#!/bin/bash
# plan14.sh OM OUTDIR : write the plan of each repository with OM; sha and seconds
OM=$1; O=$2; mkdir -p $O
one() { r=$1; OM=$2; O=$3; d=/home/user/repos/$r; t=$(mktemp -d -p /home/user/repos); cp -a --reflink=auto $d $t/r; cd $t/r
 e=$(ls -d src/ontology 2>/dev/null || find . -name '*-odk.yaml' -printf '%h\n' | head -1); [ -z "$e" ] && e=.; cd $e
 s=$(date +%s.%N); $OM make --plan-only --regenerate >/dev/null 2>$O/$r.err; x=$?; f=$t/r/owlmake.yaml; [ -e $f ] || f=$(find $t/r -name owlmake.yaml | head -1)
 cp $f $O/$r.yaml 2>/dev/null; printf '%s\texit %s\t%s lines\t%s\t%.1f s\n' $r $x "$(wc -l < $O/$r.yaml 2>/dev/null)" "$(sha256sum $O/$r.yaml 2>/dev/null | cut -c1-12)" $(echo "$(date +%s.%N) - $s" | bc); rm -rf "${t:?}"; }
export -f one
ls /home/user/repos | grep -v "clone.log\|tmp" | xargs -P 3 -I{} bash -c "one {} $OM $O" | sort > $O/list.tsv; cat $O/list.tsv
