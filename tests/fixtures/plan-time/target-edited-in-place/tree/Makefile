# A recipe reads its own target as the repository holds it, and writes it back. `made.txt`
# is made first, so each target is older than what it needs.
made.txt:
	echo made > $@

annotated.ofn: made.txt
	robot annotate -i $@ --ontology-iri http://example.org/x.owl -o $@

# The first prerequisite is an ontology, and is not what the recipe opens.
beside-another.ofn: b.ofn made.txt
	robot annotate -i $@ --ontology-iri http://example.org/x.owl -o $@

merged.ofn: made.txt
	robot merge -i $@ -i b.ofn -o $@

twice.ofn: made.txt
	robot annotate -i $@ --ontology-iri http://example.org/x.owl -o $@
	robot annotate -i $@ --version-iri http://example.org/y.owl -o $@

staged.ofn: made.txt
	robot merge -i $@ -i b.ofn -o staged.tmp.ofn
	mv staged.tmp.ofn $@

tolerated.ofn: made.txt
	robot annotate -i $@ --ontology-iri http://example.org/x.owl -o $@ || true

# Read, and left as it is.
queried.ofn: made.txt
	robot query -i $@ --query classes.rq queried.csv

verified.ofn: made.txt
	robot verify -i $@ --queries nothing.rq -O .

# Not there to read.
absent.ofn: made.txt
	robot annotate -i $@ --ontology-iri http://example.org/x.owl -o $@ || echo absent > absent.txt
