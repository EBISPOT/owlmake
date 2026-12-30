# The folder of a target is the same for each file a pattern names, and of what it is made from.
MADE = $(patsubst in/%.tsv,made/%.txt,$(wildcard in/*.tsv))

out.txt: $(MADE)
	cat $^ > $@

made/%.txt: in/%.tsv
	mkdir -p $(@D)
	echo $(@F) in $(@D) from $(<F) in $(<D) and $(dir $<) > $@
	cat $< >> $@
