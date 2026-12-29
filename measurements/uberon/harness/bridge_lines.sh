# bridge_lines.sh SIDE TAG PROG: the lines that make bridges and mapping sets, UBERON's and CL's
W=/home/user/uberon-work; S=$1; T=$2; M=$3
U=$W/pristine; C=$W/cl; [ $S = om ] && { U=$W/pristine-om-$T; C=$W/cl-om-$T; }
P="mkdir -p tmp reports mirror &&"
$W/bin/run_line.sh $S u1-$T --on $U "$P $M MIR=false IMP=false PAT=false BRI=true tmp/bridges components/mappings.owl tmp/xao-ls-bridged.owl"
$W/bin/run_line.sh $S u2-$T --on $U "$P $M MIR=true IMP=false PAT=false BRI=true refresh-mappings"
export ODK_IMG=odk161ca
$W/bin/run_line.sh $S c1-$T --on $C "$P $M MIR=false IMP=false PAT=false ../mappings/cl.sssom.tsv components/mappings.owl"
$W/bin/run_line.sh $S c2-$T --on $C "$P $M MIR=true IMP=false PAT=false ../mappings/zfa.sssom.tsv ../mappings/fbbt.sssom.tsv"
