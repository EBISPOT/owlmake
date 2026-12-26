# Below `undefine NAME` the variable has no value, whatever a line above gives it.
V = one
READ = $(V)
WAS := $(V)
undefine V
AGAIN = two
undefine AGAIN
AGAIN ?= three
MORE = four
undefine MORE
MORE += five
N = MADE
MADE_X = six
undefine $(N)_X # by its name
override KEPT = seven
undefine KEPT
override GONE = eight
override undefine GONE
NEEDS = none.txt
undefine NEEDS
ifdef V
HAS = has one
else
HAS = has none
endif
OWN = nine
undefine OWN
NEVER = ten
undefine NEVER ABOVE

all: out.txt
out.txt: part.txt $(NEEDS)
out.txt: OWN ?= eleven
out.txt:
	cat $^ > $@
	echo "[$(V)] [$(READ)] $(WAS) $(AGAIN) $(MORE) [$(MADE_X)] $(KEPT) [$(GONE)]" >> $@
	echo "$(HAS) $(OWN) $(NEVER)" >> $@
part.txt:
	echo "part" > $@
