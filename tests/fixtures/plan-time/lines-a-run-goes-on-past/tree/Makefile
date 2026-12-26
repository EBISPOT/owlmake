# With -i a line that fails is left where it failed and the next line runs. Two commands
# that && joins are one line, and as two lines they are two.
out.txt: a.txt
	$(MAKE) -i one-line.txt
	$(MAKE) --ignore-errors two-lines.txt
	$(MAKE) -i what-needs-it.txt
	-$(MAKE) stops.txt
	-$(MAKE) -i nothing-makes-it.txt
	cp a.txt $@

one-line.txt: a.txt
	cp nowhere left.txt && cp a.txt one-line-after.txt
	cp a.txt $@

two-lines.txt: a.txt
	cp nowhere left.txt
	cp a.txt two-lines-after.txt
	cp a.txt $@

what-needs-it.txt: begun.txt never.txt
	$(MAKE) handed-down.txt
	cp a.txt $@

begun.txt:
	echo begun > $@ && false && echo not this >> $@

never.txt handed-down.txt: a.txt
	test -f nowhere; cp a.txt $@.beside
	test -f nowhere

stops.txt: a.txt
	cp nowhere left.txt
	cp a.txt stops-after.txt

nothing-makes-it.txt: no-rule.txt
	cp a.txt $@
