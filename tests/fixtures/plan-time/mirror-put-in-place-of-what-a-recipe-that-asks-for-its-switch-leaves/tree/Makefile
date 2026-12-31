# The recipe of `mirror-a` asks for `MIR`, and that of the mirror puts in place what the first
# leaves. Both rules stand whatever the switch is, so with it off each runs, leaves nothing, and
# goes to its end, and the mirror is not there.
IMP = true
MIR = true
IMPORTS = a
TMPDIR = tmp
MIRRORDIR = mirror

out.txt:
	$(MAKE) MIR=false mirror/a.owl
	echo went to its end >> runs.txt
	$(MAKE) MIR=false IMP=false mirror/a.owl
	ls mirror >> runs.txt
	$(MAKE) mirror/a.owl
	cat runs.txt mirror/a.owl > $@

imports/a_import.owl: mirror/a.owl
	cp $< $@

.PHONY: mirror-a
mirror-a:
	if [ $(MIR) = true ]; then cp up/a.ofn tmp/mirror-a.owl; fi
	echo asked for the mirror >> runs.txt
mirror/a.owl: mirror-a
	if [ -f tmp/mirror-a.owl ]; then cp tmp/mirror-a.owl $@; fi
