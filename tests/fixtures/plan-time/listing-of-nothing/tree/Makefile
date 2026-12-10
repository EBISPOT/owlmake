PIECES = $(shell ls none/*.txt missing.txt pieces/*.none)

out.txt: v.txt $(PIECES)
	cat $^ > $@
