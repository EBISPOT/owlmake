# The blank before a comment is part of the value, and so is one a line ends with.
SIMPLE := a # note
RECURSIVE = a # note
DEFAULT ?= a # note
ADDED = a # note
ADDED += b # note
ADDED_TO_SIMPLE := a # note
ADDED_TO_SIMPLE += b # note
export EXPORTED = a # note
export EXPORTED_SIMPLE := a # note
TABS := a		# note
NO_COMMENT := a  
CONTINUED = a \
  b # note
HASH := a \# b # note
# A line with no text adds nothing, and a blank is text.
EMPTY = # note
NOTHING_ADDED = a
NOTHING_ADDED += # note
NOTHING_ADDED_TO_SIMPLE := a
NOTHING_ADDED_TO_SIMPLE += $(EMPTY) # note
NOTHING_ADDED_TO_SIMPLE += $(EMPTY)
# The run's environment gives these two a value.
NOTHING_ADDED_TO_THE_RUNS += # note
ADDED_TO_THE_RUNS += b # note
Y := b

out.txt:
	printf '[%s]\n' "$(SIMPLE)" "$(RECURSIVE)" "$(DEFAULT)" "$(ADDED)" "$(ADDED_TO_SIMPLE)" > $@
	printf '[%s]\n' "$(EXPORTED)" "$(EXPORTED_SIMPLE)" "$$EXPORTED" "$$EXPORTED_SIMPLE" >> $@
	printf '[%s]\n' "$(TABS)" "$(NO_COMMENT)" "$(CONTINUED)" "$(HASH)" >> $@
	printf '[%s]\n' "$(EMPTY)" "$(NOTHING_ADDED)" "$(NOTHING_ADDED_TO_SIMPLE)" >> $@
	printf '[%s]\n' "$(NOTHING_ADDED_TO_THE_RUNS)" "$(ADDED_TO_THE_RUNS)" >> $@

# Outside quotes the blank parts two words.
words.txt:
	echo $(SIMPLE)$(Y) $(RECURSIVE)$(Y) $(DEFAULT)$(Y) $(EXPORTED)$(Y) $(EXPORTED_SIMPLE)$(Y) > $@
	echo $(ADDED)$(Y) $(ADDED_TO_SIMPLE)$(Y) $(EMPTY)$(Y) $(NOTHING_ADDED)$(Y) >> $@

# A target's own variables.
own.txt: OWN = a # note
own.txt: OWN_SIMPLE := a # note
own.txt: OWN_DEFAULT ?= a # note
own.txt: OWN_ADDED = a # note
own.txt: OWN_ADDED += b # note
own.txt: OWN_ADDED += # note
own.txt: SIMPLE += b # note
own.txt: NOTHING_ADDED += # note
own.txt: OWN_COMMANDS = a; b # part of the value
own.txt: export OWN_EXPORTED = a # note
own.txt:
	printf '[%s]\n' "$(OWN)" "$(OWN_SIMPLE)" "$(OWN_DEFAULT)" "$(OWN_ADDED)" "$(SIMPLE)" > $@
	printf '[%s]\n' "$(NOTHING_ADDED)" "$(OWN_COMMANDS)" "$(OWN_EXPORTED)" "$$OWN_EXPORTED" >> $@
	echo $(OWN)$(Y) $(OWN_SIMPLE)$(Y) $(OWN_DEFAULT)$(Y) $(OWN_EXPORTED)$(Y) >> $@

# A variable a recipe assigns.
recipe.txt:
	$(eval GIVEN := a # note)
	$(eval GIVEN += b # note)
	$(eval GIVEN += # note)
	printf '[%s]\n' "$(GIVEN)" $(GIVEN)$(Y) > $@
