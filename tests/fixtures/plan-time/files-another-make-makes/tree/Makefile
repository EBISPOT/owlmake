# A file whose recipe only starts another make is made where it is not there, or is older
# than what it needs, and is otherwise left as it is.

out.txt: kept.txt made.txt old.txt parts/kept.txt parts/made.txt north.txt joined.txt
	cat $^ > $@

kept.txt made.txt:
	$(MAKE) fetch-$(basename $@)

old.txt: source.txt
	$(MAKE) again
	$(MAKE) once-more

parts/%.txt:
	$(MAKE) fetch-part-$*

# What the recipe of this one holds is told by the name it is made for.
north.txt:
	$(MAKE) take-north
WORDS_north = far away
take-%:
	echo $(WORDS_$*) > $*.txt

# The rule that makes this one's goal fits the names of what it needs as well.
joined.txt:
	$(MAKE) coast.both
	cp coast.both $@
%.both: east/%.both west/%.both
	cat $^ > $@

.PHONY: again once-more
fetch-part-%:
	echo "fetched part $*" > parts/$*.txt
fetch-%:
	echo "fetched $*" > $*.txt
again:
	cat source.txt > old.txt
once-more:
	echo again >> old.txt

# A target that is no file has its recipe run whenever it is asked for.
.PHONY: all
all:
	$(MAKE) out.txt
	$(MAKE) kept.txt
