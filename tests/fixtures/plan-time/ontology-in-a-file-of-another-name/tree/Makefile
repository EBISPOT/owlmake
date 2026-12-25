# The file an ontology command names with `-i` is an ontology, whatever its
# extension says.
converted.ofn: b.src
	robot convert -i $< -o $@

named.ofn: a.ofn
	robot convert -i b.src -o $@

staged.ofn: a.ofn
	robot convert -i b.src -o staged.tmp.ofn
	robot merge -i staged.tmp.ofn -i a.ofn -o $@

queried.csv:
	robot query -i b.src -q classes.rq $@

tolerated.ofn:
	robot convert -i b.src -o $@ || true

made.ofn: made.src
	robot convert -i $< -o $@

made.src: a.ofn
	cp $< $@

copied.ofn: a.ofn
	cp $< copied.src && robot convert -i copied.src -o $@
