# A file the build does not keep goes at the end of the run that made it on the way to
# another. One that a make started by a recipe of the run made on purpose is there when
# the run comes to it, and stays, but where only patterns name it and the run makes
# something from it.
.PHONY: early all
.INTERMEDIATE: named.mid own.txt left.txt right.txt first.txt second.txt

early:
	$(MAKE) kept.mid kept.end used.mid named.mid own.txt left.txt right.txt

all: kept.end used.end named.end plain.end from-own.txt from-two.txt from-both.txt

%.mid: %.src
	cat $< > $@
%.end: %.mid
	cat $< > $@

# A file with a rule of its own stays where it was there, whatever is made from it.
own.txt: kept.src
	cat $< > $@
from-own.txt: own.txt
	cat $< > $@

# Two that one recipe makes: there when the run comes to them, and made by the run.
left.txt right.txt &: kept.src
	cat $< > left.txt
	cat $< > right.txt
from-two.txt: left.txt right.txt
	cat $^ > $@
first.txt second.txt &: kept.src
	cat $< > first.txt
	cat $< > second.txt
from-both.txt: first.txt second.txt
	cat $^ > $@
