# `merge --inputs` reads the files of its pattern when the command runs, those
# the build has just made among them.
all.ofn: a.ofn
	robot merge -i $< --inputs "parts/p*.ofn" -o $@

only.ofn: made/q1.ofn
	robot merge --inputs "made/*.ofn" annotate --ontology-iri http://example.org/only.owl -o $@

made/q1.ofn: a.ofn
	mkdir -p made
	cp a.ofn $@
