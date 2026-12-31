export NAME = value
WHO = me
export GREETING = hello $(WHO)
OTHER = hidden
LATER = later
export LATER
export override FORCED = forced
export DEFAULTED ?= default
ONCE = once
export NOW := now-$(ONCE)
UNDONE = undone
export UNDONE
unexport UNDONE
export NEVER
export ADDED = a
ADDED += b
export LEFT = left $(TO_THE_RUN)
out.txt:
	echo "$$NAME/$$GREETING/$$OTHER/$$LATER/$$FORCED/$$DEFAULTED/$$NOW/$$UNDONE/$$NEVER/$$ADDED/$$LEFT" > $@
	sh said.sh >> $@
	if [ "$$NAME" = value ]; then echo yes >> $@; else echo no >> $@; fi
	$(MAKE) inner.txt
	cat inner.txt >> $@
inner.txt:
	echo "inner $$NAME $(NAME) $$WHO" > $@
