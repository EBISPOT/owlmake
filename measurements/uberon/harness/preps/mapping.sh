f=src/mappings/fbbt.sssom.tsv
grep -m1 'UBERON:0000948' $f || true
printf 'FBbt:00009999\tmeasured structure\tsemapv:crossSpeciesExactMatch\tUBERON:0002107\tliver\tsemapv:ManualMappingCuration\t\n' >> $f
tail -2 $f
