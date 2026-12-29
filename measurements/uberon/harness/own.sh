# own.sh SIDE MAKE: UBERON's own targets that no line above builds, each group on a copy of the finished release tree
W=/home/user/uberon-work; S=$1; M=$2; shift 2; ONLY=" $* "; B=$W/trees/release.$S; F="IMP=false MIR=false PAT=false"
g() { case "$ONLY" in "  "|*" $1 "*) ;; *) return;; esac; [ -e $W/results/$1.$S.meta ] && return; $W/bin/run_line.sh $S $1 --on $B "$2"; python3 $W/bin/strip.py $1.$S; }
g own_text "$M -k $F uberon-names.txt uberon-basic-names.txt uberon-xf.obo uberon-noext.obo reports/uberon-orphans reports/uberon-basic-cycles reports/uberon-basic-xp-check reports/uberon-obscheck.txt reports/uberon-basic.obo-gocheck reports/uberon-basic.obo-iconv reports/uberon.obo-OWL-check uberon.json.gz reports/uberon-orcids.csv reports/uberon-edit-orcids.csv reports/uberon-object-properties.csv reports/uberon-class-count-by-prefix.csv reports/life-cycle-xrefs.txt tmp/uberon-taxon-constraints.obo tmp/uberon-taxon-constraints.owl select_uberon_two_constraints"
g own_parents "$M -k $F reports/uberon-part-of-parents.tsv reports/uberon-has-part-parents.tsv reports/uberon-dev-parents.tsv reports/uberon-tax-parents.tsv reports/uberon-stage-parents.tsv reports/uberon-function-parents.tsv reports/stages reports/parts"
g own_subsets "$M -k $F subsets/musculoskeletal-full.obo subsets/vertebrate-head.obo subsets/life-stages-mammal.owl subsets/immaterial.obo subsets/zebrafish-view.owl subsets/drosophila-view.owl"
g own_composite "$M -k $F composite-drosophila.owl composite-worm.obo nh-metazoan.obo"
g own_views "$M -k $F uberon-partview.owl uberon-exprview.owl templates markdown"
g own_edit "$M $F normalise_robot && $M $F remove_uberon_two_constraints && $M $F normalize && $M $F recreate-components"
g own_diff "$M -k $F reports/robot_main_diff.md reports/robot_release_diff.md cl_mondo_merged.owl docs/releases.md"
g own_qc "$M -k $F uberon-qc"
g own_clean "$M $F clean"
