# The version stands for the `%` of a rule, which is some text: a run that gives it none asks
# for a file no rule makes.
VERSION ?= 3

out.txt: r/$(VERSION).txt
	cat $< > $@

r/%.txt:
	mkdir -p r
	echo "[$*]" > $@
