PIECES = $(shell ls pieces)

all.txt: $(addprefix pieces/,$(PIECES))
	cat $^ > $@
