ifdef DEEP
FILES := $(shell cat list.txt)
out.txt: $(FILES)
	cat $^ > $@
else
out.txt:
	echo plain > $@
endif
