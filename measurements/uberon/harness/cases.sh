# cases.sh SIDE MAKE [ONLY…]: the curation and switch cases, each from a clean tree
W=/home/user/uberon-work; S=$1; M=$2; shift 2; ONLY=" $* "; P="mkdir -p tmp reports mirror &&"
c() { n=$1; p=$2; l=$3; [ "$ONLY" = "  " ] || case "$ONLY" in *" $n "*) ;; *) return;; esac; [ -e $W/trees/$n${SUF:-}.$S ] && return
  if [ -n "$p" ]; then $W/bin/run_line.sh $S $n${SUF:-} --prep $W/preps/$p.sh "$l"; else $W/bin/run_line.sh $S $n${SUF:-} "$l"; fi; }
c cur_map mapping "$P $M MIR=false IMP=false PAT=false BRI=true tmp/bridges"
c cur_taxa taxa "$P $M MIR=false IMP=false PAT=false tmp/tax-merges.tsv tmp/bridges"
c cur_tmpl template "$P $M IMP=false MIR=false PAT=false components/hra_skeleton.owl reports/uberon-edit-measured.csv"
c cur_edit edit "$P $M BRI=false MIR=false PAT=false IMP=false COMP=true uberon-base.owl uberon-base.obo"
c cur_bad bad "$P $M IMP=false MIR=false PAT=false -k test_obsolete obocheck test_owlaxioms test_obo_serialisation roundtrip_obo reports/uberon-edit.obo-obo-report.tsv"
c cur_pat pattern "$P $M IMP=false MIR=false BRI=false ../patterns/definitions.owl uberon-base.owl"
c sw_comp "" "$P $M COMP=false IMP=false MIR=false PAT=true uberon-base.owl"
c sw_bri "" "$P $M BRI=false MIR=true IMP=false PAT=false components/mappings.owl uberon-base.obo"
c sw_pat "" "$P $M PAT=true MIR=false IMP=false BRI=false COMP=false uberon-base.json"
c local "" "$P $M MIR=true IMP=true all_local_imports"
c refresh "" "$P $M refresh-imports"
c cur_pat2 pattern2 "$P $M IMP=false MIR=false BRI=false ../patterns/definitions.owl uberon-base.owl"
c sw_comp2 "" "$P $M COMP=false IMP=false MIR=false PAT=false BRI=true tmp/bridges ../mappings/uberon.sssom.tsv tmp/uberon-edit.owl"
c cur_imp import "$P $M refresh-merged"
