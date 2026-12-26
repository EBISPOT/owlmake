fast := true
ifeq ($(fast),true)
OPTS = quick
out.txt:
	echo $(OPTS) > $@
else
OPTS = slow
out.txt:
	echo $(OPTS) and careful > $@
endif

kept.txt:
	echo $(OPTS) $(fast) > $@
