# A variable the recipe of a mirror reads is a run's to name, as it is in any other recipe:
# where it is part of an address, where its default is made of another one, and where a
# conditional tests it, so that the mirror has another recipe.
ROBOT = robot
IMPORTS = ro
DAY ?= monday
KEEPER ?= $(DAY)-keeper
MODE ?= slow
SITE = http://x.org

out.txt: imports/ro_import.owl
	grep -h 'IRI' mirror/ro.owl imports/ro_import.owl | sort -u > $@
	cat mirror/log.txt >> $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@

mirror/%-download.owl: up/%.ofn
	mkdir -p mirror && $(ROBOT) convert -i $< -o $@

ifeq ($(MODE),fast)
mirror/%.owl: mirror/%-download.owl
	cp $< $@
	echo "fast, kept by $(KEEPER)" > mirror/log.txt
else
mirror/%.owl: mirror/%-download.owl
	$(ROBOT) annotate -i $< --version-iri http://x.org/$(DAY) --ontology-iri http://x.org/a-$(MODE) -o $@
	echo "$(DAY), kept by $(KEEPER), from $(SITE)" > mirror/log.txt
endif
