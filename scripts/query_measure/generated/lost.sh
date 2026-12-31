for f in d?/q*.rq; do if cmp -s $f.r1 $f.dev.tsv && ! cmp -s $f.r1 $f.$1.tsv; then echo "LOST $f"; fi; done
