S=${S:?the scratch folder}
until grep -q "^done" $S/log/fast; do sleep 5; done
bash $S/bin/timed.sh $S/timed.tsv > $S/out/timed.tsv 2>&1
python3 $S/bin/reports.py $S/out/reports 3 om-dev om-head3 > $S/out/reports.tsv 2>&1
bash $S/bin/quiet.sh > $S/out/quiet.tsv 2>&1
python3 $S/bin/all.py $S/bin/om-head3 $S/out/after3 3 6500 150
echo done > $S/out/chain3.done
