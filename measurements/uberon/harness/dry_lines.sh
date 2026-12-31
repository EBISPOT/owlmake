# dry_lines.sh PROG LIST OUTDIR FROM STEP: each line of LIST is the arguments of a dry run
P=$1; L=$2; O=$3; F=$4; S=$5
i=0; while IFS= read -r t; do i=$((i+1)); [ $((i % S)) -eq $F ] || continue; n=$(printf %04d $i); { $P -n $t; echo "EXIT $?"; } > $O/$n.txt 2> $O/$n.err < /dev/null; done < $L
