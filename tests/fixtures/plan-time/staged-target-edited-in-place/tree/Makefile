ROBOT = robot

staged.owl: x.owl
	sed 's/a thing/a changed thing/' x.owl > $@.tmp
	mv $@.tmp $@
	sed -i 's/changed/edited/' $@

redirected.owl: x.owl
	sed 's/a thing/a changed thing/' $< > $@
	sed -i 's/changed/edited/' $@

twice.owl: x.owl
	cat $< > $@
	sed -i 's/a thing/a changed thing/' $@
	sed -i 's/changed/edited/' $@

scripted.owl: x.owl
	sh copy.sh $< $@
	sed -i 's/a thing/a changed thing/' $@

branched.owl: x.owl
	if [ -f x.owl ]; then sed 's/a thing/a changed thing/' $< > $@; fi
	sed -i 's/changed/edited/' $@

linked.owl: x.owl
	ln $< $@

commanded.owl: x.owl
	$(ROBOT) annotate --input $< --ontology-iri http://example.org/commanded.owl --output $@.tmp.owl
	sed 's/a thing/a changed thing/' $@.tmp.owl > $@
	sed -i 's/changed/edited/' $@
	rm $@.tmp.owl
