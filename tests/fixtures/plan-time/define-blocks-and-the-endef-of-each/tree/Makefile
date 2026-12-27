define SAID
abc
endef # what is said

define OUTER
one
define INNER
two
endef
	endef
three
 	endef

ifeq (a,b)
define SAID
define INNER
endef # of the block, for nothing here is read
SAID = nothing
endif

out.txt:
	echo "[$(SAID)] [$(words $(OUTER))]" > $@
