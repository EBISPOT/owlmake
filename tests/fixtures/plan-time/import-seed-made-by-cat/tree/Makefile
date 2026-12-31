ROBOT = robot
IMPORTS = hp

imports/hp_terms.txt: iri_dependencies/hp_terms.txt iri_dependencies/relations.txt
	cat $^ | sort | uniq > $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@

%-classes.txt: imports/%_import.owl
	grep -o 'HP_[0-9]*' $< | sort -u > $@
