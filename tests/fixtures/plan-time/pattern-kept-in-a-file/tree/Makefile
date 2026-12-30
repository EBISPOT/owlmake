# The pattern of the files a target is made from, or the folder of it, is what a data file holds:
# a plan states a pattern, and would have to hold what the file does.
out.txt: $(wildcard $(shell cat pattern.txt)) $(wildcard $(shell cat folder.txt)/*.md)
	cat $^ > $@
