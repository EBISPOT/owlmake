.DELETE_ON_ERROR:
.PRECIOUS: kept.txt precious/%.txt
.PHONY: named always

HALF = new.txt touched.txt untouched.txt kept.txt beside.txt dir named precious/x.txt precious/own.txt a.g one.txt mid.txt several.txt later.txt

out.txt: in.txt
	-$(MAKE) -k $(HALF)
	for f in $(HALF) said.txt a.h two.txt; do if [ -e $$f ]; then echo "$$f is there"; else echo "$$f is not there"; fi; done > $@
	$(MAKE) new.txt && echo "made the second time" >> $@ || echo "fails the second time" >> $@
	cat $< >> $@

new.txt:
	echo start > $@
	false

touched.txt: always
	echo more >> $@
	false

untouched.txt: always
	false

kept.txt:
	echo start > $@
	false

beside.txt:
	echo said > said.txt
	echo start > $@; exit 3

dir:
	mkdir -p $@
	false

named:
	echo start > $@
	false

precious/%.txt: in.txt
	mkdir -p precious
	echo start > $@
	false

precious/own.txt: in.txt
	mkdir -p precious
	echo start > $@
	false

%.g %.h: in.txt
	echo start > $*.g
	echo start > $*.h
	false

one.txt two.txt &: in.txt
	echo start > one.txt
	echo start > two.txt
	false

mid.txt: first.txt
	cat $< > $@
	false

first.txt: in.txt
	-echo start > $@ && false

several.txt:: in.txt
	echo start > $@

several.txt:: in.txt
	false

later.txt:: in.txt
	false

later.txt:: in.txt
	echo start > $@
