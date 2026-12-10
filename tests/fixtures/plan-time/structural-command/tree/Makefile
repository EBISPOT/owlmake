PIECES = $(shell touch ran-structural.txt; find pieces -name '*.txt')

out.txt: $(PIECES)
	cat $^ > $@
