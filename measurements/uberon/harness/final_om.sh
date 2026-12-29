# every measured line again with the final binary, om's side, one after the other, each from a clean tree
W=/home/user/uberon-work; S=/tmp/claude-0/s/102283877135/scratchpad
until [ -f $S/plan.ready ]; do sleep 5; done
export OM_BIN=$(cat $S/final.bin) SUF=F
r() { [ -e $W/results/$1F.om.meta ] || $W/bin/run_line.sh om $1F "$2"; tidy $1; }
tidy() { [ -f $W/results/$1F.om.meta ] || return; python3 $W/bin/compare.py $1F $1.odk $1F.om > $S/cmp-$1F.txt 2>&1
  mkdir -p $W/kept/$1/omF; [ -f $W/results/$1F.tsv ] || return; awk -F'\t' '$1!="same"{print $2}' $W/results/$1F.tsv | while read f; do [ -f "$W/trees/$1F.om/$f" ] && [ $(stat -c %s "$W/trees/$1F.om/$f") -lt 300000000 ] && (cd $W/trees/$1F.om && cp --parents "$f" $W/kept/$1/omF/); done
  umount "$W/trees/${1:?}F.om"; rm -rf "$W/trees/${1:?}F.om" "$W/trees/${1:?}F.om.up" "$W/trees/${1:?}F.om.wk"; }
P="mkdir -p tmp reports mirror &&"
r base "om make BRI=false MIR=false PAT=false IMP=false COMP=true uberon-base.owl"
r allocate "om make allocate-definitive-ids"
r subsets "$P om make BRI=false MIR=false PAT=false IMP=false subsets/human-view.owl subsets/mouse-view.owl > TESTLOG.log"
r qc "$P om make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' GH_ACTION=true BRI=true MIR=false IMP=false test > TESTLOG.log"
for n in cur_map cur_taxa cur_tmpl cur_edit cur_bad cur_pat cur_pat2 sw_comp sw_comp2 sw_bri sw_pat local refresh; do
  [ -e $W/results/${n}F.om.meta ] || bash $W/bin/cases.sh om "om make" $n; tidy $n
done
echo done > $S/final_lines.done
$W/bin/run_line.sh om plugins "om make all_robot_plugins"; python3 $W/bin/strip.py plugins.om
$W/bin/run_line.sh om release "om make uberon DEPLOY_GH=false"
echo done > $S/final_om.done
