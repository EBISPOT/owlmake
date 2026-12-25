.PHONY: all stopped kept check

all: stopped kept

# Without `-k` the goals after one that fails are not made; with it they are.
stopped:
	-$(MAKE) one.txt check two.txt
kept:
	-$(MAKE) -k three.txt bad.txt four.txt

check:
	echo checked >> check.log
	test -f nothing.txt
bad.txt:
	echo tried > bad.log
	test -f nothing.txt && echo bad > $@
%.txt: in.csv
	cp $< $@
