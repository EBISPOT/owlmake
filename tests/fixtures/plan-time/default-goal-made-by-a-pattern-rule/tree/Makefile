first.txt:
	echo first > $@
.DEFAULT_GOAL += notes.up
.DEFAULT_GOAL := $(lastword $(.DEFAULT_GOAL))
%.up: %.txt
	tr a-z A-Z < $< > $@
