PARTS = $(shell ls parts/*.txt)

out.txt:
	cat $(filter-out parts/skip.txt,$(PARTS)) > $@
