out.txt: again.two
	$(MAKE) own.one HIDDEN=given
	$(MAKE) both.env SEEN=given
	$(MAKE) told.own TOLD=given
	cat own.one both.env told.own again.two > $@

# A value a make has on its command line is the target's own where a line for a pattern gives
# the target the variable, so the default that keeps it from the targets keeps it from none
# of those.
%.one: HIDDEN = pattern
own.one: private HIDDEN ?= own
%.one:
	echo "[$(HIDDEN)][$$HIDDEN]" > $@

# The run gives SEEN on its command line, so the make below has it in its environment as well
# as on its own command line, and no shell of a recipe has it.
both.env: SEEN ?= own
%.env:
	echo "[$(SEEN)][$$SEEN]" > $@

# The run gives TOLD as well, and a line for a pattern has it in no shell. A target a line of
# its own gives it has it there: the value of its make's command line.
TOLD ?= build
%.own: TOLD ?= pattern
told.own: TOLD = own
%.own:
	echo "[$(TOLD)][$$TOLD]" > $@

# A default below one that keeps the variable from the targets finds no value.
AGAIN = build
again.two: private AGAIN ?= first
again.two: AGAIN ?= second
%.two:
	echo "[$(AGAIN)][$$AGAIN]" > $@
