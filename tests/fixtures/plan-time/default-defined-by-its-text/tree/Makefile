MODE ?= $(EMPTY)
ifdef MODE
out.txt: defined.txt
else
out.txt: undefined.txt
endif
out.txt:
	cat $^ > $@
	echo "[$(MODE)]" >> $@
%.txt:
	echo $* > $@
