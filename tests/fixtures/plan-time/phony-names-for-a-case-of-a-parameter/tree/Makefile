# A line inside `ifdef FRESH` calls two names phony. In a run that names a value the recipe of
# the one runs though a file has its name, the other needs no file, and what needs either is
# made again. In any other run each is the name of a file.
out.txt:
	touch -d 2020-01-01 a.txt
	touch -d 2020-01-02 noted no-rule
	touch -d 2020-01-03 noted.end no-rule.end
	echo "without a value" >> runs.txt
	$(MAKE) noted.end no-rule.end
	echo "with one" >> runs.txt
	$(MAKE) noted.end no-rule.end FRESH=1
	rm no-rule
	echo "and no file" >> runs.txt
	$(MAKE) no-rule.end FRESH=1
	$(MAKE) no-rule.end || echo "nothing makes no-rule" >> runs.txt
	cat noted.end no-rule.end > $@

ifdef FRESH
.PHONY: noted no-rule
endif

noted: a.txt
	echo $@ >> runs.txt

noted.end: noted
no-rule.end: no-rule
noted.end no-rule.end:
	echo $@ >> runs.txt
	cp a.txt $@
