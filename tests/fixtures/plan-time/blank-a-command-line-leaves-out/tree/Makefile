# A step reads this one as a word, so the blank after it changes nothing.
SOURCE = src.txt # note
# Each recipe that reads this one is given the run's value.
MODE = slow # note
# This one is read by a function, and its blank shows in the text.
LABEL = a # note
out.txt: $(SOURCE)
	cp $(SOURCE) $@
	echo "[$(MODE)] [$(subst b,c,$(LABEL))]" >> $@
