# The targets of a build are kept in a data file, a word for each: what they are named by, and
# what a function makes of them. The file is read when a build starts, so a name a curator adds
# to it is built with no plan written again.
NAMES := $(shell cat names.txt)
TABLES := $(NAMES:%=tables/%.tsv)
MORE = $(addsuffix .more,$(file <names.txt))

out.txt: $(TABLES) $(MORE) others
	cat $(TABLES) $(MORE) > $@
	echo "$< first" >> $@
	echo $(foreach n,$(NAMES),--name $(n)) >> $@

tables/%.tsv:
	mkdir -p tables
	echo "table $*" > $@

$(MORE):
	echo "more $@" > $@

.PHONY: others
others: $(shell cat others.txt)

%.other:
	echo "other $*" > $@
.PRECIOUS: %.other
