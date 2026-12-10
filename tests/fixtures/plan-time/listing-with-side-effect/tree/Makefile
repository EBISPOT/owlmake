PIECES = $(shell touch ran-at-plan.txt; ls pieces/*.owl)

all.txt: $(PIECES)
	cat $^ > $@
