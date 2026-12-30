# A conditional that compares two parameters together with one text: whichever part of it a run
# gives each of them.
A ?= 0
B ?= 0

.PHONY: all
all: out.txt

ifeq ($(A)$(B),11)
out.txt: in.txt
	cat in.txt > $@
else
out.txt:
	echo $(A) and $(B) > $@
endif
