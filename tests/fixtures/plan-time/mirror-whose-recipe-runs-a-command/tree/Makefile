# The recipe of a mirror runs commands whose output its lines take: once for the mirror at
# hand, when the recipe is about to run, and what they print is what the files hold then.
ROBOT = robot
IMPORTS = ro
STARTED := $(shell cat up/count.txt)

out.txt: imports/ro_import.owl
	grep -h 'IRI\|comment' mirror/ro.owl imports/ro_import.owl | sort -u > $@
	cat mirror/lines.txt >> $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT --copy-ontology-annotations true -o $@

mirror/%-download.owl: up/%.ofn
	mkdir -p mirror && $(ROBOT) convert -i $< -o $@
	echo downloaded > up/state.txt

mirror/%.owl: mirror/%-download.owl
	$(ROBOT) annotate -i $< --ontology-iri http://x.org/$(shell echo $* | tr '[:lower:]' '[:upper:]') --version-iri http://x.org/$(shell sort up/names.txt | head -1)/$(STARTED) --annotation rdfs:comment "$(shell cat up/state.txt up/names.txt)" -o $@
	echo "$(shell wc -l < up/names.txt | tr -d ' ') names of $*" > mirror/lines.txt
	echo $(shell cat up/names.txt) >> mirror/lines.txt
