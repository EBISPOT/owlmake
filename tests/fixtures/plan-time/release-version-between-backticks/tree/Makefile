# A release version that has the shell of a line run a command is one in that line. An ontology
# command that takes it as text is refused by name, and a run may name another.
VERSION ?= `echo 7`

out.txt: b.ofn
	echo "$(VERSION)" > $@

b.ofn: a.ofn
	robot annotate -i $< --version-iri http://example.org/$(VERSION)/a.ofn -o $@
