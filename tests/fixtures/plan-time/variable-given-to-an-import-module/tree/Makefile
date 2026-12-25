ROBOT = robot
IMPORTS = hp
METHOD = BOT

out.txt: in.txt
	cp $< $@

# The module is made by owlmake's own engine, which reads no variable of the
# target's.
imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	$(ROBOT) extract -i $< -T imports/$*_terms.txt --method $(METHOD) -o $@
imports/hp_import.owl: METHOD = TOP
