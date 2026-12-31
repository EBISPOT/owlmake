ifeq ($(KIND),full)
out.txt: full.txt extra.txt
	cat $^ > $@
full.txt:
	echo full > $@
extra.txt:
	echo extra > $@
else
out.txt: basic.txt
	cat $< > $@
basic.txt:
	echo basic > $@
endif
