PIECES = $(shell ls pieces/*.owl | grep -v skip.owl)

all.txt: $(PIECES)
	cat $^ > $@
