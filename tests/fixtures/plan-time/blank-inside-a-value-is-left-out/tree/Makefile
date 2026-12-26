# A blank before a comment stands inside each of these: a value made of another one, one
# that a line adds to, and one that a line adds to for the target alone.
LABEL = a # note
MADE = $(LABEL) x
ADDED = a # note
ADDED += b
out.txt: OWN = own # note
out.txt: OWN += more
# Whatever a run gives this one, the target has it with its blank.
out.txt: override FIXED = f # note
# A test of a recipe reads these two together.
FIRST = a # note
SECOND = b # note
out.txt:
	echo "[$(MADE)] [$(subst x,y,$(MADE))]" > $@
	echo "[$(ADDED)] [$(subst b,c,$(ADDED))]" >> $@
	echo "[$(OWN)] [$(subst more,less,$(OWN))]" >> $@
	echo "[$(FIXED)] [$(subst f,F,$(FIXED))]" >> $@
	if [ "$(subst x,y,$(FIRST))" = a ] && [ "$(subst x,y,$(SECOND))" = b ]; then echo both >> $@; else echo "[$(FIRST)] [$(SECOND)]" >> $@; fi
