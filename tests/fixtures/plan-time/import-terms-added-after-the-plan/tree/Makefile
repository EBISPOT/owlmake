ROBOT = robot
IMPORTS = hp

out.txt: imports/hp_import.owl
	grep -o 'HP_[0-9]*' $< | sort -u > $@

# There is no mirror to cut the module from, so it stands as it is committed.
imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@
