# `unmerge --inputs` removes the axioms of each file its pattern names when the command
# runs, those the build has just made among them.
out.ofn: a.ofn
	robot unmerge -i $< --inputs "parts/p*.ofn" -o $@

# An input is removed before the files of a pattern are.
both.ofn: a.ofn
	robot merge -i $< unmerge -i b.ofn --inputs "parts/p*.ofn" -o $@

# Where the command names no other ontology, a file of the pattern is the one it works on.
only.ofn: made/q1.ofn
	robot unmerge --inputs "made/*.ofn" annotate --ontology-iri http://example.org/only.owl -o $@

made/q1.ofn: a.ofn
	mkdir -p made
	cp $< $@
