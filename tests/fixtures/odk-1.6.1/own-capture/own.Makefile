## Customize Makefile settings

# What a build computes with a command: a count taken once for the whole
# build, a list pasted out of a file the repository holds, and a line read
# from a file another rule writes.
NOTED := $(shell wc -l < notes.txt | tr -d ' ')

$(TMPDIR)/noted.txt: notes.txt | $(TMPDIR)
	echo "$(shell paste -sd' ' notes.txt) ($(NOTED))" > $@

$(TMPDIR)/again.txt: $(TMPDIR)/noted.txt
	echo "$(shell head -1 $(TMPDIR)/noted.txt)" > $@

.PHONY: noted
noted: $(TMPDIR)/again.txt
