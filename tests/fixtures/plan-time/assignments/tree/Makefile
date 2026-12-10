ONCE := $(shell head -1 v.txt)
EACH = $(shell head -1 v.txt)
DERIVED := <$(ONCE)>

a.txt:
	echo changed > v.txt
	touch $@

out.txt: a.txt
	echo $(ONCE) "$(DERIVED)" $(EACH) > $@
