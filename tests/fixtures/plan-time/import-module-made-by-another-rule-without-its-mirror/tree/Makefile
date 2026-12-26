IMP = true
MIR = true

out.txt: imports/bfo_import.owl imports/ro_import.owl
	cat $^ > $@

seed.txt: edit.txt
	cat $< > $@

imports/%_combined.txt: seed.txt imports/%_terms.txt
	if [ $(IMP) = true ]; then cat $^ > $@; fi

imports/%_import.owl: mirror/%.owl imports/%_combined.txt
	if [ $(IMP) = true ]; then cat $^ > $@; fi

mirror/%.owl:
	echo "no mirror of $*"

imports/%_query.txt: edit.txt
	echo "query for $*" > $@
	cat $< >> $@

imports/%_import.owl: imports/%_query.txt
	cat $< > $@
	echo "answer" >> $@
