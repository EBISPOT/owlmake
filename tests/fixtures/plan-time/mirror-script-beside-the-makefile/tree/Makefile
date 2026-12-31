# No rule makes the mirror: a person fetches it with `get_mirrors.sh`, and the
# module cut from it is committed.
ONT = t
IMPORTS = hp

out.txt: imports/hp_import.owl
	grep -o 'HP_[0-9]*' $< | sort -u > $@

imports/%_import.owl: mirror/%.owl
	cp $< $@
