# What a recipe assigns, the recipes run after it read. The value is the run's: it is
# made of what the caller names, what a file holds when the recipe starts and what the
# recipes before it assigned.
WHO ?= nobody
L = base

out.txt: before.txt gives.txt after.txt
	echo "$(L); $(SAID)" > $@

before.txt:
	echo "$(L); $(SAID)" > $@
	$(eval SAID += before)

gives.txt: in.txt
	$(eval L := given to $(WHO), who has $(shell cat in.txt))
	$(eval SAID += gives)
	touch $@

after.txt:
	echo "$(L); $(SAID)" > $@
	$(eval SAID += after)
