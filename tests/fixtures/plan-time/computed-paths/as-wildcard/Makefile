PARTS = $(wildcard parts/*.txt)

out.txt:
	cat $(filter-out parts/skip.txt,$(PARTS)) > $@
