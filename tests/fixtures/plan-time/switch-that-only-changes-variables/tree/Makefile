# No rule stands inside the conditional.
QUICK = false
ifeq ($(QUICK),true)
OPTS = -u
export LEVEL = 1
else
OPTS = -r
export LEVEL = 2
endif

out.txt: in.txt
	sort $(OPTS) $< > $@
	echo "$$LEVEL" >> $@
