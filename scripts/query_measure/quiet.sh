S=${S:?the scratch folder}; mkdir -p $S/out/quiet; n=0
while IFS=$'\t' read -r o q; do n=$((n+1)); for b in om-dev om-head3; do
 f=$S/out/quiet/$n.$b.tsv; x=$(python3 $S/bin/run.py 12000 200 $S/bin/$b query -i $S/owl/$o.owl --query $q $f 2>/dev/null); echo -e "$o\t$n:$(basename $q)\t$b\t1\t$x\t$(sha256sum < $f | cut -c1-12)"; rm -f $f; done; done < $S/quiet.tsv
echo done > $S/out/quiet.done
