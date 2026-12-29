W=/home/user/uberon-work; S=/tmp/claude-0/s/102283877135/scratchpad; R=$W/robotlines
until [ -f $S/last.bin ]; do sleep 5; done; export OM_BIN=$(cat $S/last.bin); [ -x "$OM_BIN" ] || exit 1
L="mkdir -p tmp reports mirror && om make BRI=false MIR=false PAT=false IMP=false uberon-base.owl subsets/human-view.owl subsets/mouse-view.owl"
$W/bin/run_line.sh om rl_head3 --prep $W/preps/rl_head.sh "$L" || exit 2
T=$W/trees/rl_head3.om; rm -rf "$R/in/head"; mkdir -p $R/in/head/src; cp -r $T/src/ontology $R/in/head/src/; cp -r $T/src/patterns $R/in/head/src/; [ -d $R/in/base/src/patterns ] || cp -r $W/pristine/src/patterns $R/in/base/src/
for f in uberon-base.owl subsets/human-view.owl subsets/mouse-view.owl; do cp $T/src/ontology/$f $R/in/head/; done; umount $T; rm -rf "$W/trees/rl_head3.om" "$W/trees/rl_head3.om.up" "$W/trees/rl_head3.om.wk"
sed -i 's#^\(.*\)B=\$(cat [^)]*)#\1B='$OM_BIN'#' $W/bin/robot_lines.sh; rm -f $R/times; bash $W/bin/robot_lines.sh om; bash $W/bin/robot_lines.sh odk
# the last step of the release again, with the plan the last binary writes for it
rm -rf "$W/plan-last"; cp -a $W/pristine $W/plan-last; (cd $W/plan-last/src/ontology && $OM_BIN make --regenerate --plan-only > /dev/null 2> $W/results/plan-last.err)
$W/bin/run_line.sh om diffs --on $W/trees/release.om --prep $W/preps/diffs.sh "om make release-diff"; python3 $W/bin/strip.py diffs.om
echo done > $R/done3
