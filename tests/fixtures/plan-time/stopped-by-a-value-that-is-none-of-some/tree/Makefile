# A build in a mode that is neither of two stops, and one that names no mode is slow.
MODE ?= slow

ifneq ($(MODE),fast)
ifneq ($(MODE),slow)
$(error MODE is fast or slow, and not $(MODE))
endif
endif

ifeq ($(MODE),fast)
HOW = at once
out.txt: a.txt
else
HOW = in turn
out.txt: a.txt b.txt
endif

out.txt:
	echo "$(MODE), $(HOW)" > $@
	cat $^ >> $@

%.txt: %.in
	cp $< $@
