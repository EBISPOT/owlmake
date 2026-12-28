# The functions of a file the configuration includes are read as its own are: those of
# its variables, of its rules and of the recipes, and the name of the file itself.

WORDS := c a b a
include $(or $(NOT_SET),names.mk) $(foreach part,choices rules,$(part).mk)

out.txt: made.txt $(join data/,one.txt)
	cat $^ > $@
	echo "$(PAIRS) $(call tag,q) $(call tag,q,r)" >> $@
	echo "$(CHOSEN) $(LAZY) $(LISTED)" >> $@
