S=${S:?the scratch folder}; mkdir -p $S/out/timed
while IFS=$'\t' read -r o q; do for r in 1 2 3; do for b in om-dev om-head3; do
 f=$S/out/timed/$(basename $q).$b; x=$(python3 $S/bin/run.py 12000 400 $S/bin/$b query -i $S/owl/$o.owl --query $q $f 2>/dev/null); echo -e "$o\t$(basename $q)\t$b\t$r\t$x\t$(sha256sum < $f | cut -c1-12)"; done; done; done < $1
