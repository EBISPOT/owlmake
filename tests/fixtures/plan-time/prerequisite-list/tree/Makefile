PIECES = $(shell ls pieces/*.txt | grep -v skip.txt)

out.txt: $(PIECES)
	cat $^ > $@
