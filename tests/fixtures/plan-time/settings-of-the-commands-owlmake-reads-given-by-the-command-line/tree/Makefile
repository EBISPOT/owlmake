FMT = ofn
SIDE = $(FMT)
REASONER = ELK
ALLOWED ?= all
KIND ?= csv
CLEAN = simple
MODE = minimal
THRESHOLD = 2
NAMED = ofn

out.txt: one.owl staged.owl reasoned.owl materialized.owl reduced.owl labels.txt one.obo module.owl collapsed.owl printed.owl
	cat $^ > $@

one.owl: in.ofn
	robot convert -i $< --format $(FMT) -o $@

staged.owl: in.ofn
	robot convert -i $< --format=$(SIDE) -o side.owl convert -f "$(FMT)" -o $@

reasoned.owl: in.ofn
	robot reason -i $< --reasoner $(REASONER) --equivalent-classes-allowed $(ALLOWED) -o $@

materialized.owl: in.ofn
	robot materialize -i $< --reasoner $(REASONER) annotate --ontology-iri http://example.org/m.owl -o $@

reduced.owl: in.ofn
	if [ -f $< ]; then robot reduce -i $< -r $(REASONER) -o $@; fi

labels.txt: in.ofn
	robot query -i $< --format $(KIND) --query q.rq $@

one.obo: in.ofn
	robot convert -i $< --clean-obo $(CLEAN) --format obo --check false -o $@

module.owl: in.ofn
	robot extract -i $< --method BOT --term http://example.org/B --intermediates $(MODE) -o $@

collapsed.owl: in.ofn
	robot collapse -i $< --threshold $(THRESHOLD) -o $@

printed.owl: in.ofn
	robot convert -i $< --format $(shell cat format.txt) -o $@

# The format is part of the name of the file the command writes.
named: in.ofn
	robot query -i $< --format $(NAMED) --queries q.rq --output-dir results
