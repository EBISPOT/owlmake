# Which half of a conditional a run has is told by a value of its own and the release version
# it stamps, both of them the run's.
VERSION = 1
MODE ?= a

ifeq ($(MODE),v$(VERSION))
HOW = the release itself
else
HOW = another
endif

out.txt: src.txt
	$(MAKE) said.txt
	mv said.txt first.txt
	$(MAKE) said.txt MODE=v3
	cat first.txt said.txt > $@

said.txt: src.txt
	echo "$(MODE) of $(VERSION) is $(HOW): $$(cat $<)" > $@
