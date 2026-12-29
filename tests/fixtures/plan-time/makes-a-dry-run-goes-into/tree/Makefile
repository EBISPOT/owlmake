# `make -n` goes into the makes of a line that names `$(MAKE)` itself, or that opens with a
# `+`, and prints any other line alone.
FAST = $(MAKE) X=1
PLUS = +
DEEP = $(FAST) QUICK=yes


out.txt: a.txt b.txt c.txt d.txt e.txt f.txt g.txt h.txt i.txt k.txt
	cat $^ > $@

# Names it by a variable's value, by a variable made of another, and by its own name.
a.txt:
	$(FAST) sub-a.txt
	cp sub-a.txt $@
b.txt:
	@$(DEEP) sub-b.txt
	cp sub-b.txt $@
c.txt:
	make sub-c.txt
	cp sub-c.txt $@
# Plain make, in each place a step holds one.
d.txt:
	-make sub-d.txt
	if [ -n "$(X)" ]; then echo named; else make sub-e.txt; fi
	cat sub-d.txt sub-e.txt > $@
# By `$(MAKE)`, in either brackets.
e.txt:
	$(MAKE) sub-f.txt
	cp sub-f.txt $@
f.txt:
	@${MAKE} X=2 sub-g.txt
	cp sub-g.txt $@
# Opens with a `+`, as it is written or as a variable gives it.
g.txt:
	+make sub-h.txt
	cp sub-h.txt $@
h.txt:
	@$(PLUS)make sub-i.txt
	cp sub-i.txt $@
# Nothing but makes: the target is made by them, or taken for made.
i.txt:
	make i-by-its-name
k.txt:
	$(MAKE) k-by-its-name

.PHONY: i-by-its-name k-by-its-name
i-by-its-name:
	echo i > i.txt
k-by-its-name:
	echo k > k.txt

sub-%.txt:
	echo $* $(X) $(QUICK) > $@
