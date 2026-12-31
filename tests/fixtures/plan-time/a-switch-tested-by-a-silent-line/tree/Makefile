# A line that is not printed (`@`) tests a variable, and what it does then is two ontology
# commands.
LARGE = true # whether the large files are made

out.txt: a.ofn
	@if [ $(LARGE) = true ]; then robot convert -i $< -o large.owl && \
		robot convert -i large.owl -o large.obo && echo large > $@; else echo small > $@; fi
