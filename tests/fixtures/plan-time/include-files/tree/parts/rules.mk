ifndef RULES_MK
RULES_MK := 1
# A name is read from the folder the build runs in, and not from this file's.
include ./parts/deeper.mk
include $(CURDIR)/parts/rules.mk
from-it.txt: Y = its own
from-it.txt: data.txt
	echo "$(Y) $(DEEP)" > $@
	cat $< >> $@
%.up: %.txt
	tr a-z A-Z < $< > $@
endif
