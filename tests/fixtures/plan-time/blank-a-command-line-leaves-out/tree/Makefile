# A step reads this one as a word, so the blank after it changes nothing.
SOURCE = src.txt # note
# Each recipe that reads this one is given the run's value.
MODE = slow # note
# A function reads this one, and its blank shows in the text.
LABEL = a # note
# This one is made of it, and has its blank.
NAME = $(LABEL)
# Only what is built for the target has this one.
out.txt: OWN = own # note
# No run names this one, which keeps its blank.
KEPT = k # note
out.txt: $(SOURCE)
	cp $(SOURCE) $@
	echo "[$(MODE)] [$(subst b,c,$(LABEL))] [$(NAME)]" >> $@
	echo "[$(OWN)] [$(subst b,c,$(OWN))] [$(subst b,c,$(KEPT))]" >> $@
