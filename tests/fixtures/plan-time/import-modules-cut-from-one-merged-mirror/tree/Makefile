# The rule for a module opens every mirror in one, so what a module holds is what any
# mirror says of its terms: `shared` has a label in each.
ROBOT = robot
IMPORTS = a b

out.txt: imports/a_import.owl b-labels.txt
	grep '<rdfs:label>' $< | sort > $@
	cat b-labels.txt >> $@

%-labels.txt: imports/%_import.owl
	grep '<rdfs:label>' $< | sort > $@

imports/%_import.owl: mirror/merged.owl terms/%.txt
	mkdir -p imports && $(ROBOT) filter -i $< -T terms/$*.txt --select "self annotations" --axioms all -o $@

mirror/merged.owl: mirror/a.owl mirror/b.owl
	$(ROBOT) merge -i mirror/a.owl -i mirror/b.owl -o $@

mirror/%.owl: upstream/%.ofn
	mkdir -p mirror && $(ROBOT) convert -i $< -o $@
