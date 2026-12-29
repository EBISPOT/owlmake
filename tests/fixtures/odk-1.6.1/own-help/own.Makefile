# Its own help: the generated text, which the generated Makefile exports as `data`, and
# what this file adds to it. The rule replaces the generated one.
.PHONY: help
help:
	@echo "$$data"
	@echo "Commands of this repository:"
	@echo "* words:	List the words of the edit file"

.PHONY: words
words:
	cat hlp-edit.owl > $(TMPDIR)/words.txt
