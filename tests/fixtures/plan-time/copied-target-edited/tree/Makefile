ROBOT = robot

copied.owl:
	cp x.owl $@
	sed -i "s/comment/remark/" $@

moved.owl:
	cp x.owl $@.tmp
	mv $@.tmp $@
	sed -i "s/comment/remark/" $@

copied-input.owl: x.owl
	cp $< $@
	sed -i 's/a thing/a changed thing/' $@
	sed -i 's/comment/remark/' $@

annotated.owl: x.owl
	cp $< $@
	sed -i 's/a thing/a changed thing/' $@
	$(ROBOT) annotate --input $@ --ontology-iri http://example.org/annotated.owl --output $@

staged.owl: x.owl
	sed 's/a thing/a changed thing/' $< > $@.tmp && mv $@.tmp $@
	$(ROBOT) annotate --input $@ --ontology-iri http://example.org/staged.owl --output $@

queried.owl: x.owl
	cp $< $@
	$(ROBOT) query --input $@ --query labels.rq labels.txt
	sed -i 's/a thing/a changed thing/' $@

replaced.owl: x.owl
	$(ROBOT) annotate --input $< --ontology-iri http://example.org/side.owl --output side.owl
	cp $< $@

converted.owl: x.owl
	$(ROBOT) convert --input $< --format owl --output $@
	cp $@ kept.owl
