# Each command of a chain that has an output writes it, one that a later command writes over
# too. A chain that stops between the two leaves the first.
out.txt: whole.ofn
	-$(MAKE) stopped.ofn
	cat stopped.ofn whole.ofn > $@

whole.ofn: a.ofn
	robot annotate -i $< --ontology-iri http://example.org/first.owl -o $@ \
	  annotate --ontology-iri http://example.org/second.owl -o $@

stopped.ofn: a.ofn
	robot annotate -i $< --ontology-iri http://example.org/first.owl -o $@ \
	  merge -i missing.ofn -o $@
