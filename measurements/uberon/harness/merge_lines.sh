W=/home/user/uberon-work; S=/tmp/claude-0/s/102283877135/scratchpad
until [ -f $S/last.bin ]; do sleep 5; done; export OM_BIN=$(cat $S/last.bin); [ -x "$OM_BIN" ] || exit 1
for r in pristine:pristine-om-merge:uberon cl:cl-om-merge:cl; do IFS=: read from to id <<< $r; rm -rf "$W/${to:?}"; cp -a $W/$from $W/$to
  (cd $W/$to/src/ontology && $OM_BIN make --regenerate --plan-only > /dev/null 2> $W/results/plan-$to.err; rm -f Makefile $id.Makefile $id-odk.yaml diffs/Makefile); done
for f in owlmake.yaml src/ontology/diffs/owlmake.yaml; do cmp $W/pristine-om-merge/$f $W/pristine-om/$f && echo "$f same"; done > $W/results/plan-merge.cmp 2>&1
sed 's/^export ODK_IMG.*//' $W/bin/bridge_lines.sh > $W/bin/bridge_om.sh; bash $W/bin/bridge_om.sh om merge "om make"
$W/bin/run_line.sh om plugins-merge --on $W/pristine-om-merge "om make all_robot_plugins"
$W/bin/run_line.sh om base-merge --on $W/pristine-om-merge "om make BRI=false MIR=false PAT=false IMP=false COMP=true uberon-base.owl"
$W/bin/run_line.sh om cur_pat2-merge --on $W/pristine-om-merge --prep $W/preps/pattern2.sh "mkdir -p tmp reports mirror && om make IMP=false MIR=false BRI=false ../patterns/definitions.owl uberon-base.owl"
for c in u1:u1-ref u2:u2-ref c1:c1-ref c2:c2-ref plugins:plugins base:base cur_pat2:cur_pat2; do IFS=: read n o <<< $c; python3 $W/bin/compare.py $n-merge $o.odk $n-merge.om; umount $W/trees/$n-merge.om; rm -rf "$W/trees/${n:?}-merge.om" "$W/trees/${n:?}-merge.om.up" "$W/trees/${n:?}-merge.om.wk"; done > $W/results/merge-compare.txt 2>&1
echo done > $W/merge_lines.done
