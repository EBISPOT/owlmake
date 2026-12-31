ifdef DEEP
FILES := $(shell ls *.in | sort -r)
out.txt: $(FILES)
	cat $^ > $@
else
out.txt:
	echo plain > $@
endif
