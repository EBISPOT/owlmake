PIECES = $(strip $(shell find pieces -name '*.txt'))

out.txt: $(PIECES)
	cat $^ > $@
