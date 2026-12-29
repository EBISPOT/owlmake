# The version stands for the `%` of a rule, which is some text: in a run that gives it none no
# rule makes the file.
VERSION ?= 3

out.txt:
	-$(MAKE) part.txt
	if [ -f part.txt ]; then cat part.txt > $@; else echo "nothing makes r/$(VERSION).txt" > $@; fi

part.txt: r/$(VERSION).txt
	cat $< > $@

r/%.txt:
	mkdir -p r
	echo "[$*]" > $@
