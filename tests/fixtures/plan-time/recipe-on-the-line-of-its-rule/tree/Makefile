# What follows a `;` on a rule's own line is the first line of its recipe, and
# the lines under the rule come after it.
all: out.txt none.txt close.txt x.out listed.txt brought.txt noted.txt quoted.txt ; cat out.txt none.txt > all.txt
	cat close.txt x.out listed.txt brought.txt noted.txt quoted.txt >> $@.txt
.PHONY: all
out.txt: in.txt other.txt | made ; cat $^ > $@
	echo "a;b" >> $@
none.txt: ; echo "a # b" > $@ # this comment is the shell's
close.txt:;echo close > $@
made: ; mkdir made
%.out: %.in ; cp $< $@

# A `;` in a function's arguments is the function's.
listed.txt: $(filter-out ;,in.txt ; other.txt) ; cat $^ > $@

# A variable may bring the `;` and the recipe with it.
BROUGHT = in.txt ; cat $$< > $$@
brought.txt: $(BROUGHT)
	echo brought >> $@

# This rule's `;` is in a comment, and its recipe is the line under it.
noted.txt: in.txt # not; this
	cp $< $@

# The recipe goes on over the lines a backslash joins.
quoted.txt: in.txt ; cat $< > $@ && \
	echo "one  two" \
	  three >> $@
