cd src/patterns/data/default
echo >> left_teeth.tsv; head -2 left_teeth.tsv | tail -1 | sed 's/UBERON:8490026/UBERON:8999992/; s/UBERON:0001709/UBERON:0001710/; s/FMA:55701/FMA:99999/' >> left_teeth.tsv
printf 'defined_class\tjaw\ndefined\n' > /dev/null
printf 'defined_class\tjaw\nUBERON:8999993\tUBERON:0012360\n' > lower_tooth_pattern.tsv
tail -1 left_teeth.tsv
