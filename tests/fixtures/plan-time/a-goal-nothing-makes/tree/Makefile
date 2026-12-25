# `none.txt` is no target and no file. What a command line or `all` names before
# it is made, and what comes after it is made under `-k` alone.
out.txt:
	$(MAKE) a.txt none.txt b.txt; echo "a none b: $$?" > $@
	$(MAKE) -k none.txt c.txt; echo "-k none c: $$?" >> $@
	$(MAKE) d.txt beside-d.txt; echo "d beside-d: $$?" >> $@
	$(MAKE) data.txt e.txt; echo "data e: $$?" >> $@
	$(MAKE) all; echo "all: $$?" >> $@
	$(MAKE) none.txt g.txt; echo "none g: $$?" >> $@

all: f.txt none.txt h.txt

a.txt b.txt c.txt e.txt f.txt g.txt h.txt: data.txt
	cp $< $@

d.txt: data.txt
	cp $< $@
	echo beside > beside-d.txt
