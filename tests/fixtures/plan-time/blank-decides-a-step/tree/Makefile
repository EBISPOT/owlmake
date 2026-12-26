# What these two make depends on the blank after the value: a test in a recipe, and the
# files a target needs, which are `part` and `.txt` with it and `part.txt` without.
TESTED = yes # note
PART = part # note
out.txt: $(PART).txt
	cat $^ > $@
	if [ "$(subst x,y,$(TESTED))" = yes ]; then echo "is yes" >> $@; else echo "is [$(TESTED)]" >> $@; fi
	echo "[$(PART)]" >> $@
