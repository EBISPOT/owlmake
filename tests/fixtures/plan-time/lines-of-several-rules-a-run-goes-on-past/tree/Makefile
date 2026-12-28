# Each of the rules a target has is a recipe of its own: with -i a line of one that
# fails is left where it failed, and the next line of that rule runs.
out.txt: a.txt
	$(MAKE) -i each.txt log.txt art.owl
	-$(MAKE) stops.txt
	cat each.txt log.txt art.owl > $@

each.txt:: a.txt
	cp nowhere.txt left.txt && cp a.txt each-left.txt
	cat a.txt >> $@
each.txt:: b.txt
	cp nowhere.txt left.txt
	cat b.txt >> $@
	cp nowhere.txt $@.last
	cp b.txt each-after.txt

# Neither rule needs anything, so both are run.
log.txt::
	cp nowhere.txt $@
	echo one >> $@
log.txt::
	cp nowhere.txt $@
	echo two >> $@

art.owl:: a.txt
	cp nowhere.owl $@
	cp a.txt $@
art.owl:: b.txt
	cp nowhere.owl $@
	cat b.txt >> $@

# Without it the first line that fails ends the target, and the rule after it.
stops.txt:: a.txt
	cp a.txt stops-before.txt
	cp nowhere.txt left.txt
	cp a.txt stops-after.txt
stops.txt:: b.txt
	cp b.txt stops-second.txt
