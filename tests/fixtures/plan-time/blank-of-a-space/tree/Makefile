# This one is a blank and nothing else, which a run cannot give it.
EMPTY :=
SPACE := $(EMPTY) # a space
LIST = a b c
out.txt:
	echo "[$(subst $(SPACE),-,$(LIST))]" > $@
