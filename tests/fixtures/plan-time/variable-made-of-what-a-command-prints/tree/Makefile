# `NAME != COMMAND` runs the command once, when the build starts, and the variable is
# read where it is used.
STAMP != cat stamp.txt; echo ran >> runs.txt
MORE != cat stamp.txt
MORE += and $(LATER)
LATER = later
FILE = stamp.txt
READ != sed 's/^/read: /' $(FILE)
FILE = none.txt
ENDS != printf 'a\n\nb\n\n'
TEXT := $(shell printf 'a\n\nb\n\n')
define HEAD !=
sed -n 1p lines.txt
endef
PARTS != ls parts/*.txt
export SAID != cat stamp.txt
WAS := <$(STAMP)>
GIVEN = a default
GIVEN != cat stamp.txt
KEPT != cat stamp.txt
KEPT ?= a default

all: out.txt
out.txt: $(PARTS) again.txt
	cat $^ > $@
	echo "$(STAMP), $(MORE), $(READ), [$(ENDS)], [$(TEXT)], $(HEAD), $(WAS), $(GIVEN), $(KEPT)" >> $@
	echo "$$SAID" >> $@
again.txt:
	echo "$(STAMP)" > $@
