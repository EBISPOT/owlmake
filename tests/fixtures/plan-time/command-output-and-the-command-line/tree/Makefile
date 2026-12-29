# A command whose output the configuration takes runs in the environment make was started
# with. What the command line assigns and what the configuration exports is not in it. A
# command between backticks is part of its line, whose shell has both.
WHO = nobody
export TAG = exported
AT_THE_START := $(shell echo "who=$$WHO tag=$$TAG")
AT_THE_START_TOO != echo "who=$$WHO tag=$$TAG"

out.txt:
	$(MAKE) WHO=ann said.txt
	mv said.txt first.txt
	WHO=bob $(MAKE) said.txt
	mv said.txt second.txt
	WHO=bob $(MAKE) WHO=ann said.txt
	cat first.txt second.txt said.txt > $@

said.txt:
	echo "start: $(AT_THE_START)" > $@
	echo "start: $(AT_THE_START_TOO)" >> $@
	echo "recipe: $(shell echo "who=$$WHO tag=$$TAG")" >> $@
	echo "backticks: `echo "who=$$WHO tag=$$TAG"`" >> $@
	echo "line: who=$$WHO tag=$$TAG" >> $@
	echo "text: $(WHO)" >> $@
