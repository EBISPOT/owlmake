ROBOT = robot
V = http://purl.obolibrary.org/obo/x/releases/2026-01-01/x.owl

x.owl tmp/x.owl.ofn: in.owl
	$(ROBOT) merge -i $< \
		annotate -V $(V) -o $@ \
		convert \
			--add-prefixes prefixes.jsonld \
			-f ofn -o tmp/x.owl.ofn

x.obo: tmp/x.owl.ofn
	$(ROBOT) annotate -i $< \
			-V $(V) \
			--ontology-iri http://purl.obolibrary.org/obo/x.owl \
		convert --check false -f obo -o $@.tmp.obo &&\
		grep -v ^owl-axioms $@.tmp.obo > $@ && rm $@.tmp.obo
