PIECES = $(shell touch ran-for-prerequisites.txt; ls pieces/*.txt)

out.txt: $(PIECES)
	cat $^ > $@
