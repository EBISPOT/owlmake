# The shell of a line gives an ontology command the file it opens, on any line of a recipe.
substituted.ofn:
	touch substituted.txt
	robot convert -i $$(cat name.txt) -o $@

backticks.ofn:
	echo a.ofn > $@.txt
	robot convert -i `sed s/a/b/ $@.txt` -o $@

first-line.ofn:
	robot convert -i $$(cat name.txt) -o $@

variable.ofn: b.ofn
	touch variable.txt
	F=a.ofn; robot convert -i $$F -o $@

pattern.ofn: b.ofn
	mkdir -p found && cp a.ofn found/x.ofn
	robot convert -i found/*.ofn -o $@

second-input.ofn: a.ofn
	touch second-input.txt
	robot merge -i a.ofn -i $$(echo b.ofn) -o $@

chained.ofn: b.ofn
	touch chained.txt
	touch chained.too.txt && robot convert -i $$(cat name.txt) -o $@

# The file is one an ontology command before it wrote, the target among them.
after-a-command.ofn: a.ofn
	robot convert -i a.ofn -o after-a-command.side.ofn
	robot merge -i $$(echo after-a-command.side.ofn) -i b.ofn -o $@

before-a-command.ofn: a.ofn
	robot convert -i $$(cat name.txt) -o before-a-command.side.ofn
	robot merge -i before-a-command.side.ofn -i b.ofn -o $@

itself.ofn: a.ofn
	robot convert -i a.ofn -o $@
	robot annotate -i $$(echo $@) --ontology-iri http://example.org/x.owl -o $@
	robot annotate -i $@ --version-iri http://example.org/y.owl -o $@

tolerated.ofn: a.ofn
	robot convert -i a.ofn -o $@
	robot annotate -i $$(echo $@) --ontology-iri http://example.org/x.owl -o $@ || true

not-there.ofn: a.ofn
	robot convert -i a.ofn -o $@
	robot merge -i $$(echo nosuch.ofn) -i b.ofn -o $@ || touch not-there.txt
