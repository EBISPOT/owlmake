IMPORTS = hp

out.txt: imports/hp_import.owl
	grep -o 'HP_[0-9]*' $< | sort -u > $@
