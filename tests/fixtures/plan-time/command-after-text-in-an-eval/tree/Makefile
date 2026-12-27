# A command an `$(eval …)` gives a variable is one the build runs as it is written, with
# text before it as without: the `$$2` is its own program's to read.

second = $(shell awk '{print $$2}' words.txt)

out.txt:
	$(eval ALONE := $(shell awk '{print $$2}' words.txt))
	$(eval AFTER := a $(shell awk '{print $$2}' words.txt))
	$(eval TWICE := $(second)-$(second))
	$(eval LAZY = <$(second)>)
	echo "$(ALONE) $(AFTER) $(TWICE) $(LAZY)" > $@
