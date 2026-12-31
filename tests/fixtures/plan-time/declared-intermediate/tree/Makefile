# A file declared an intermediate is made on the way to another and goes once
# that is done. Its absence is no reason to make again what needed it.
.INTERMEDIATE: mid.txt low.txt high.txt words.txt part-b.txt

all: kept.txt chained.txt forced.txt absent.txt listed.txt named.txt

# Up to date: nothing it is made from is newer, and `mid.txt` is not there.
kept.txt: mid.txt
	cat $< > $@
mid.txt:
	echo mid > $@
	echo $@ >> run.log

# The same by way of two of them.
chained.txt: high.txt
	cat $< > $@
high.txt: low.txt
	cat $< > $@
	echo $@ >> run.log
low.txt:
	echo low > $@
	echo $@ >> run.log

# Out of date for another reason, or not there: what it needs is made first.
forced.txt: words.txt again
	cat $< > $@
.PHONY: again all
again:
words.txt:
	echo words > $@
	echo $@ >> run.log
absent.txt: words.txt
	cat $< > $@

# An intermediate a pattern rule makes, and the configuration names.
named.txt: part-b.txt
	cat $^ > $@
part-%.txt:
	echo $* > $@
	echo $@ >> run.log

# A file no rule calls an intermediate is made where it is missing, and what
# needs it is then made again.
listed.txt: plain.txt
	cat $< > $@
plain.txt:
	echo plain > $@
	echo $@ >> run.log
