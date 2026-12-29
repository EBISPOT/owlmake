W=/home/user/uberon-work; S=/tmp/claude-0/s/102283877135/scratchpad
until [ -f $S/last.bin ]; do sleep 5; done; export OM_BIN=$(cat $S/last.bin); [ -x "$OM_BIN" ] || exit 1
rm -rf "$W/plan-last"; cp -a $W/pristine $W/plan-last; (cd $W/plan-last/src/ontology && $OM_BIN make --regenerate --plan-only > /dev/null 2> $W/results/plan-last.err)
cmp $W/plan-last/owlmake.yaml $W/pristine-om/owlmake.yaml > $W/results/plan-last.cmp && echo same >> $W/results/plan-last.cmp
rm -f $W/results/diffs.om.*; $W/bin/run_line.sh om diffs --on $W/trees/release.om --prep $W/preps/diffs.sh "om make release-diff"; python3 $W/bin/strip.py diffs.om
P="mkdir -p tmp reports mirror &&"
one() { $W/bin/run_line.sh om $1L "$2"; python3 $W/bin/compare.py $1L $1.odk $1L.om > $S/cmp-$1L.txt 2>&1; umount $W/trees/$1L.om; rm -rf "$W/trees/${1:?}L.om" "$W/trees/${1:?}L.om.up" "$W/trees/${1:?}L.om.wk"; }
one base "om make BRI=false MIR=false PAT=false IMP=false COMP=true uberon-base.owl"
one allocate "om make allocate-definitive-ids"
one plugins "om make all_robot_plugins"
one subsets "$P om make BRI=false MIR=false PAT=false IMP=false subsets/human-view.owl subsets/mouse-view.owl > TESTLOG.log"
one qc "$P om make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' GH_ACTION=true BRI=true MIR=false IMP=false test > TESTLOG.log"
rm -rf "$W/plan-last"; echo done > $S/last_lines.done
