# The recipes of a mirror and of a module ask the switch of the large imports themselves.
IMP = true # Global parameter to bypass import generation
MIR = true
IMP_LARGE = true
ROBOT = robot
all: imports/pr_import.owl
all_imports: imports/pr_import.owl imports/go_import.owl
listed.txt: imports/pr_import.owl imports/go_import.owl
	ls imports > $@
root.txt: imports/go_import.owl
	cat $< > $@
.PHONY: all_imports mirror-pr all mirror-go
mirror-pr:
	if [ $(MIR) = true ] && [ $(IMP) = true ] && [ $(IMP_LARGE) = true ]; then $(ROBOT) convert -i src/pr.ofn -o $@.tmp.owl && \
		$(ROBOT) remove -i $@.tmp.owl --term http://x/B -o $@.tmp.owl && \
		mv $@.tmp.owl tmp/$@.owl; fi
mirror-go:
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then $(ROBOT) convert -i src/pr.ofn -o $@.tmp.owl && mv $@.tmp.owl tmp/$@.owl; fi
mirror/%.owl: mirror-%
	if [ $(IMP) = true ] && [ $(MIR) = true ] && [ -f tmp/mirror-$*.owl ]; then if cmp -s tmp/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp tmp/mirror-$*.owl $@; fi; fi
.PRECIOUS: mirror/%.owl
imports/pr_import.owl: mirror/pr.owl imports/pr_terms.txt
	if [ $(IMP) = true ] && [ $(IMP_LARGE) = true ]; then $(ROBOT) extract -i $< -T imports/pr_terms.txt --force true --method BOT \
		query -q q.sparql count.csv \
		convert --format ofn --output $@; fi
imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	if [ $(IMP) = true ]; then $(ROBOT) extract -i $< -T imports/$*_terms.txt --force true --method BOT \
		convert --format ofn --output $@.tmp.owl && mv $@.tmp.owl $@; fi
