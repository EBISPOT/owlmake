# What the environment of a run gives the variable goes with it.
undefine V
undefine AGAIN
AGAIN ?= a default
undefine OWN
undefine SAID
export SAID = said
out.txt: OWN ?= its own
out.txt:
	echo "[$(V)] $(AGAIN) $(OWN) $$SAID" > $@
