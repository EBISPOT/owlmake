# A conditional on what a file holds, and functions of it that a plan states for no word alone: one
# word by its place, the words in another order, the last part of each.
ifeq ($(shell cat mode.txt),fast)
out.txt:
	echo fast > $@
else
out.txt:
	echo slow > $@
endif

word.txt:
	echo $(word 2,$(shell cat words.txt)) > $@

sorted.txt:
	echo $(sort $(shell cat words.txt)) > $@

named.txt:
	echo $(notdir $(shell cat words.txt)) > $@
