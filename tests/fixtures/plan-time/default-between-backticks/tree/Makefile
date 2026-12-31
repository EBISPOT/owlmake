# A default whose text has the shell of a line run a command: the line of a shell reads it as
# its own, and the text of an ontology command is given what the command prints as the line runs.
DAY ?= `sed -n 1p day.txt`
IRI = http://example.org/$(DAY)

all: out.ofn named.ofn said.txt

out.ofn: a.ofn
	robot annotate -i $< --version-iri $(IRI)/a.ofn -o $@

said.txt:
	echo "$(DAY)" '$(DAY)' $(IRI) > $@

named.ofn: a.ofn
	$(MAKE) of-a-day.ofn DAY=friday
	cp of-a-day.ofn $@

of-a-day.ofn: a.ofn
	robot annotate -i $< --version-iri $(IRI)/b.ofn -o $@
