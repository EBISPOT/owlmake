EARLY := $(WHO)
ifeq ($(MODE),fast)
half.txt:
	echo "the fast half" > $@
else
half.txt:
	echo "the other half" > $@
endif
override WHO = kept
override MODE = plain
override LIST += more
ifeq ($(MODE),fast)
below.txt:
	echo "fast below" > $@
else
below.txt:
	echo "mode $(MODE) below, list [$(LIST)]" > $@
endif
out.txt: half.txt below.txt
	echo "early [$(EARLY)], now [$(WHO)], in a shell [$$WHO] [$$MODE]" > $@
	cat half.txt below.txt >> $@
	rm half.txt below.txt
	$(MAKE) half.txt below.txt
	cat half.txt below.txt >> $@
