# A conditional on what a file holds, and a function of it: the plan would have to say what
# the file holds to state either.
ifeq ($(shell cat mode.txt),fast)
out.txt:
	echo fast > $@
else
out.txt:
	echo slow > $@
endif

word.txt:
	echo $(word 2,$(shell cat words.txt)) > $@
