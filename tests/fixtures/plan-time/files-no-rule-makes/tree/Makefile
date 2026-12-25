# A goal may be a file no rule makes, or a folder: there is nothing to be done for it. A
# name is the same with a `./` in front of it, as a goal, a target or a prerequisite.
out.txt: made/one.txt ././src/two.txt
	echo "$@ of $^" > $@
	$(MAKE) src/two.txt ./made/one.txt again.txt

./made/one.txt: .//src/one.txt
	mkdir -p $(@D)
	cat $< > $@

again.txt: src/one.txt | src
	echo "$@ of $< after $|" > $@

%.copy: ./%.txt
	echo "$@ of $<" > $@
